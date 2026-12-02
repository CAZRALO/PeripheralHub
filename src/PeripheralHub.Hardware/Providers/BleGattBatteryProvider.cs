using System.Runtime.InteropServices.WindowsRuntime;
using PeripheralHub.Core.Interfaces;
using PeripheralHub.Core.Models;
using PeripheralHub.Core.Protocols;
using PeripheralHub.Hardware.Services;
using Windows.Devices.Bluetooth;
using Windows.Devices.Bluetooth.GenericAttributeProfile;
using Windows.Devices.Enumeration;

namespace PeripheralHub.Hardware.Providers;

/// <summary>
/// Queries connected Bluetooth Low Energy (BLE) devices directly over GATT Battery Service (0x180F)
/// -> Battery Level Characteristic (0x2A19). Ideal for BLE mice, keyboards, pens, and earbuds.
/// </summary>
public sealed class BleGattBatteryProvider : IDeviceProvider
{
    private readonly HardwareDiagnosticsService _diag;
    private readonly Func<bool> _isEnabled;

    public BleGattBatteryProvider(HardwareDiagnosticsService diag, Func<bool> isEnabled)
    {
        _diag = diag;
        _isEnabled = isEnabled;
    }

    public string Name => "BLE GATT";
    public int Priority => 35;

    public async Task<IReadOnlyList<PeripheralDevice>> ScanAsync(CancellationToken cancellationToken = default)
    {
        var results = new List<PeripheralDevice>();
        if (!_isEnabled()) return results;

        try
        {
            string selector = BluetoothLEDevice.GetDeviceSelectorFromConnectionStatus(BluetoothConnectionStatus.Connected);
            var devices = await DeviceInformation.FindAllAsync(selector).AsTask(cancellationToken).ConfigureAwait(false);

            foreach (var devInfo in devices)
            {
                if (cancellationToken.IsCancellationRequested) break;

                try
                {
                    using var timeoutCts = CancellationTokenSource.CreateLinkedTokenSource(cancellationToken);
                    timeoutCts.CancelAfter(TimeSpan.FromMilliseconds(1600));

                    using var bleDevice = await BluetoothLEDevice.FromIdAsync(devInfo.Id)
                        .AsTask(timeoutCts.Token).ConfigureAwait(false);
                    if (bleDevice is null) continue;

                    var gattRes = await bleDevice.GetGattServicesForUuidAsync(GattServiceUuids.Battery, BluetoothCacheMode.Cached)
                        .AsTask(timeoutCts.Token).ConfigureAwait(false);

                    if (gattRes.Status != GattCommunicationStatus.Success || gattRes.Services.Count == 0)
                        continue;

                    using var service = gattRes.Services[0];
                    var charsRes = await service.GetCharacteristicsForUuidAsync(GattCharacteristicUuids.BatteryLevel, BluetoothCacheMode.Cached)
                        .AsTask(timeoutCts.Token).ConfigureAwait(false);

                    if (charsRes.Status != GattCommunicationStatus.Success || charsRes.Characteristics.Count == 0)
                        continue;

                    var readRes = await charsRes.Characteristics[0].ReadValueAsync(BluetoothCacheMode.Uncached)
                        .AsTask(timeoutCts.Token).ConfigureAwait(false);

                    if (readRes.Status != GattCommunicationStatus.Success || readRes.Value is null || readRes.Value.Length == 0)
                    {
                        readRes = await charsRes.Characteristics[0].ReadValueAsync(BluetoothCacheMode.Cached)
                            .AsTask(timeoutCts.Token).ConfigureAwait(false);
                        if (readRes.Status != GattCommunicationStatus.Success || readRes.Value is null || readRes.Value.Length == 0)
                            continue;
                    }

                    byte[] bytes = readRes.Value.ToArray();
                    int pct = Math.Clamp((int)bytes[0], 0, 100);

                    string name = string.IsNullOrWhiteSpace(bleDevice.Name) ? devInfo.Name : bleDevice.Name;
                    DeviceKind kind = DeviceClassifier.ClassifyFromMetadata(name);

                    results.Add(new PeripheralDevice
                    {
                        Id = $"bt:{bleDevice.BluetoothAddress:X12}",
                        HardwareId = bleDevice.DeviceId,
                        BluetoothAddress = bleDevice.BluetoothAddress,
                        NativeName = name,
                        Kind = kind,
                        Transport = ConnectionTransport.BluetoothLE,
                        BatteryPercent = pct,
                        ChargingState = ChargingState.Unknown,
                        IsConnected = true,
                        IsPaired = true,
                        CanToggleConnection = true,
                        IsAudioEndpoint = kind is DeviceKind.Headset or DeviceKind.Earbuds or DeviceKind.Speaker,
                        ProviderName = Name
                    });
                }
                catch (OperationCanceledException)
                {
                    // Device timed out; skip gracefully
                }
                catch (Exception ex)
                {
                    _diag.Log(Name, $"BLE GATT probe skipped {devInfo.Name}: {ex.Message}");
                }
            }
        }
        catch (Exception ex)
        {
            _diag.Log(Name, $"BLE GATT scan failed: {ex.Message}");
        }

        return results;
    }
}
