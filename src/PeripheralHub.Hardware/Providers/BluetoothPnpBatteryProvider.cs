using System.Runtime.InteropServices;
using PeripheralHub.Core.Interfaces;
using PeripheralHub.Core.Models;
using PeripheralHub.Core.Protocols;
using PeripheralHub.Hardware.Native;
using PeripheralHub.Hardware.Services;
using Windows.Devices.Enumeration;

namespace PeripheralHub.Hardware.Providers;

/// <summary>
/// Discovers all paired Bluetooth Classic and BLE devices via WinRT DeviceInformation AQS
/// and correlates DEVPKEY_Bluetooth_Battery from SetupDi PnP nodes by ContainerId and Address.
/// </summary>
public sealed class BluetoothPnpBatteryProvider : IDeviceProvider
{
    private readonly HardwareDiagnosticsService _diag;

    public BluetoothPnpBatteryProvider(HardwareDiagnosticsService diag)
    {
        _diag = diag;
    }

    public string Name => "Bluetooth PnP";
    public int Priority => 20;

    public async Task<IReadOnlyList<PeripheralDevice>> ScanAsync(CancellationToken cancellationToken = default)
    {
        var results = new List<PeripheralDevice>();

        // 1. Fast SetupDi scan for DEVPKEY_Bluetooth_Battery across Bluetooth & System/HID PnP nodes
        var pnpBatteries = await Task.Run(ReadAllPnpBatteryNodes, cancellationToken).ConfigureAwait(false);

        // 2. Query paired Classic Bluetooth + BLE devices + authoritative connected status in parallel
        string[] extraProps =
        [
            "System.Devices.Aep.IsConnected",
            "System.Devices.Aep.DeviceAddress",
            "System.Devices.Aep.ContainerId",
            "System.Devices.ContainerId",
            "System.Devices.Aep.Category"
        ];

        var paired = new List<DeviceInformation>();
        var connectedIds = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        try
        {
            string classicSel = Windows.Devices.Bluetooth.BluetoothDevice.GetDeviceSelectorFromPairingState(true);
            string bleSel = Windows.Devices.Bluetooth.BluetoothLEDevice.GetDeviceSelectorFromPairingState(true);
            string classicConnSel = Windows.Devices.Bluetooth.BluetoothDevice.GetDeviceSelectorFromConnectionStatus(Windows.Devices.Bluetooth.BluetoothConnectionStatus.Connected);
            string bleConnSel = Windows.Devices.Bluetooth.BluetoothLEDevice.GetDeviceSelectorFromConnectionStatus(Windows.Devices.Bluetooth.BluetoothConnectionStatus.Connected);

            var classicTask = DeviceInformation.FindAllAsync(classicSel, extraProps).AsTask(cancellationToken);
            var bleTask = DeviceInformation.FindAllAsync(bleSel, extraProps).AsTask(cancellationToken);
            var classicConnTask = DeviceInformation.FindAllAsync(classicConnSel).AsTask(cancellationToken);
            var bleConnTask = DeviceInformation.FindAllAsync(bleConnSel).AsTask(cancellationToken);

            await Task.WhenAll(classicTask, bleTask, classicConnTask, bleConnTask).ConfigureAwait(false);

            paired.AddRange(classicTask.Result);
            paired.AddRange(bleTask.Result);
            foreach (var c in classicConnTask.Result) connectedIds.Add(c.Id);
            foreach (var c in bleConnTask.Result) connectedIds.Add(c.Id);
        }
        catch (Exception ex)
        {
            _diag.Log(Name, $"WinRT BT query failed: {ex.Message}");
            return results;
        }

        foreach (var dev in paired)
        {
            if (string.IsNullOrWhiteSpace(dev.Name)) continue;

            bool isConnected = connectedIds.Contains(dev.Id) ||
                               (dev.Properties.TryGetValue("System.Devices.Aep.IsConnected", out object? connObj) && connObj is true);

            Guid? containerId = null;
            if (dev.Properties.TryGetValue("System.Devices.Aep.ContainerId", out object? cidObj) && cidObj is Guid g1)
                containerId = g1;
            else if (dev.Properties.TryGetValue("System.Devices.ContainerId", out object? cidObj2) && cidObj2 is Guid g2)
                containerId = g2;

            string? addressStr = dev.Properties.TryGetValue("System.Devices.Aep.DeviceAddress", out object? addrObj) ? addrObj?.ToString() : null;
            string? category = dev.Properties.TryGetValue("System.Devices.Aep.Category", out object? catObj)
                ? string.Join(",", (catObj as string[]) ?? Array.Empty<string>())
                : null;

            ulong? btAddress = ParseBtAddress(addressStr) ?? ExtractBtAddressFromId(dev.Id);
            bool isBle = dev.Id.Contains("BluetoothLE", StringComparison.OrdinalIgnoreCase);

            int? battery = null;
            uint? cod = null;

            if (containerId is { } cid && pnpBatteries.ByContainer.TryGetValue(cid, out var byCid))
            {
                battery = byCid.Battery;
                cod ??= byCid.ClassOfDevice;
            }
            if (battery is null && btAddress is { } addr && pnpBatteries.ByAddress.TryGetValue(addr, out var byAddr))
            {
                battery = byAddr.Battery;
                cod ??= byAddr.ClassOfDevice;
            }
            if (battery is null && pnpBatteries.ByName.TryGetValue(dev.Name.Trim(), out var byName))
            {
                battery = byName.Battery;
                cod ??= byName.ClassOfDevice;
            }

            DeviceKind kind = DeviceClassifier.ClassifyFromMetadata(
                dev.Name,
                bluetoothClassOfDevice: cod,
                aepCategory: category);

            bool isAudio = kind is DeviceKind.Headset or DeviceKind.Earbuds or DeviceKind.Speaker ||
                           (category?.Contains("Audio", StringComparison.OrdinalIgnoreCase) ?? false);

            results.Add(new PeripheralDevice
            {
                Id = btAddress is { } a and > 0 ? $"bt:{a:X12}" : $"aep:{dev.Id}",
                HardwareId = dev.Id,
                ContainerId = containerId,
                BluetoothAddress = btAddress,
                NativeName = dev.Name.Trim(),
                Kind = kind,
                Transport = isBle ? ConnectionTransport.BluetoothLE : ConnectionTransport.BluetoothClassic,
                BatteryPercent = isConnected ? battery : null,
                ChargingState = ChargingState.Unknown,
                IsConnected = isConnected,
                IsPaired = true,
                CanToggleConnection = btAddress is > 0,
                IsAudioEndpoint = isAudio,
                ProviderName = Name
            });
        }

        _diag.Log(Name, $"Found {results.Count} paired BT devices ({results.Count(r => r.IsConnected)} connected, {results.Count(r => r.BatteryPercent.HasValue)} with PnP battery)");
        return results;
    }

    private sealed record PnpBatteryInfo(int? Battery, uint? ClassOfDevice);

    private sealed class PnpBatteryIndex
    {
        public Dictionary<Guid, PnpBatteryInfo> ByContainer { get; } = new();
        public Dictionary<ulong, PnpBatteryInfo> ByAddress { get; } = new();
        public Dictionary<string, PnpBatteryInfo> ByName { get; } = new(StringComparer.OrdinalIgnoreCase);
    }

    private static PnpBatteryIndex ReadAllPnpBatteryNodes()
    {
        var index = new PnpBatteryIndex();
        // Enumerate present Bluetooth + HID/System PnP nodes; DEVPKEY_Bluetooth_Battery often lives on BTHENUM\... HFP/HID child nodes
        IntPtr devInfoSet = Win32SetupApi.SetupDiGetClassDevsW(
            IntPtr.Zero,
            "BTHENUM",
            IntPtr.Zero,
            Win32SetupApi.DIGCF_PRESENT | Win32SetupApi.DIGCF_ALLCLASSES);

        if (devInfoSet != IntPtr.Zero && devInfoSet != new IntPtr(-1))
        {
            ScanSet(devInfoSet, index);
            Win32SetupApi.SetupDiDestroyDeviceInfoList(devInfoSet);
        }

        IntPtr bthLeSet = Win32SetupApi.SetupDiGetClassDevsW(
            IntPtr.Zero,
            "BTHLEDEVICE",
            IntPtr.Zero,
            Win32SetupApi.DIGCF_PRESENT | Win32SetupApi.DIGCF_ALLCLASSES);

        if (bthLeSet != IntPtr.Zero && bthLeSet != new IntPtr(-1))
        {
            ScanSet(bthLeSet, index);
            Win32SetupApi.SetupDiDestroyDeviceInfoList(bthLeSet);
        }

        IntPtr bthLeRootSet = Win32SetupApi.SetupDiGetClassDevsW(
            IntPtr.Zero,
            "BTHLE",
            IntPtr.Zero,
            Win32SetupApi.DIGCF_PRESENT | Win32SetupApi.DIGCF_ALLCLASSES);

        if (bthLeRootSet != IntPtr.Zero && bthLeRootSet != new IntPtr(-1))
        {
            ScanSet(bthLeRootSet, index);
            Win32SetupApi.SetupDiDestroyDeviceInfoList(bthLeRootSet);
        }

        IntPtr hidSet = Win32SetupApi.SetupDiGetClassDevsW(
            IntPtr.Zero,
            "HID",
            IntPtr.Zero,
            Win32SetupApi.DIGCF_PRESENT | Win32SetupApi.DIGCF_ALLCLASSES);

        if (hidSet != IntPtr.Zero && hidSet != new IntPtr(-1))
        {
            ScanSet(hidSet, index);
            Win32SetupApi.SetupDiDestroyDeviceInfoList(hidSet);
        }

        return index;
    }

    private static ulong? ExtractBtAddressFromId(string deviceId)
    {
        if (string.IsNullOrWhiteSpace(deviceId)) return null;
        // e.g. "\\?\BTHENUM#Dev_7CE91348887A#..." or "Bluetooth#Bluetooth...-7c:e9:13:48:88:7a"
        int hashIdx = deviceId.IndexOf('#');
        foreach (string token in deviceId.Split('#', '_', '-', '&', '{', '}'))
        {
            string clean = token.Replace(":", "");
            if (clean.Length == 12 && ulong.TryParse(clean, System.Globalization.NumberStyles.HexNumber, null, out ulong val) && val > 0)
                return val;
        }
        _ = hashIdx;
        return null;
    }

    private static void ScanSet(IntPtr devInfoSet, PnpBatteryIndex index)
    {
        var devInfo = new Win32SetupApi.SP_DEVINFO_DATA
        {
            cbSize = (uint)Marshal.SizeOf<Win32SetupApi.SP_DEVINFO_DATA>()
        };

        uint i = 0;
        while (Win32SetupApi.SetupDiEnumDeviceInfo(devInfoSet, i++, ref devInfo))
        {
            byte? battery = Win32SetupApi.ReadBatteryByte(devInfoSet, ref devInfo);
            Guid? cid = Win32SetupApi.ReadContainerId(devInfoSet, ref devInfo);
            ulong? addr = Win32SetupApi.ReadBluetoothAddress(devInfoSet, ref devInfo);
            uint? cod = Win32SetupApi.ReadBluetoothClassOfDevice(devInfoSet, ref devInfo);
            string? name = Win32SetupApi.ReadStringProperty(devInfoSet, ref devInfo, Win32SetupApi.DEVPKEY_Device_FriendlyName);

            if (battery is null && cod is null) continue;
            if (battery is > 100) battery = null;

            var info = new PnpBatteryInfo(battery, cod);
            if (cid is { } g && g != Guid.Empty && (!index.ByContainer.TryGetValue(g, out var prev) || prev.Battery is null))
                index.ByContainer[g] = info;
            if (addr is > 0 && (!index.ByAddress.TryGetValue(addr.Value, out var prevA) || prevA.Battery is null))
                index.ByAddress[addr.Value] = info;
            if (!string.IsNullOrWhiteSpace(name) && (!index.ByName.TryGetValue(name, out var prevN) || prevN.Battery is null))
                index.ByName[name] = info;
        }
    }

    private static ulong? ParseBtAddress(string? addr)
    {
        if (string.IsNullOrWhiteSpace(addr)) return null;
        string clean = addr.Replace(":", "").Replace("-", "").Trim();
        return ulong.TryParse(clean, System.Globalization.NumberStyles.HexNumber, null, out ulong val) ? val : null;
    }
}
