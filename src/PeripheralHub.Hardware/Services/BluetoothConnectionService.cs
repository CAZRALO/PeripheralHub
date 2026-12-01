using PeripheralHub.Core.Interfaces;
using PeripheralHub.Core.Models;
using PeripheralHub.Hardware.Native;
using Windows.Devices.Enumeration;
using Windows.Media.Audio;

namespace PeripheralHub.Hardware.Services;

/// <summary>
/// Provides 1-click Connect / Disconnect for paired Bluetooth audio &amp; HID peripherals
/// using WinRT AudioPlaybackConnection + Win32 BluetoothSetServiceState.
/// </summary>
public sealed class BluetoothConnectionService : IBluetoothConnectionService
{
    private readonly HardwareDiagnosticsService _diag;

    public BluetoothConnectionService(HardwareDiagnosticsService diag)
    {
        _diag = diag;
    }

    public async Task<ConnectionToggleResult> SetConnectedAsync(
        PeripheralDevice device,
        bool connect,
        CancellationToken cancellationToken = default)
    {
        if (device.IsDemo)
        {
            return new ConnectionToggleResult(true, connect ? "Demo connected" : "Demo disconnected");
        }

        if (device.BluetoothAddress is not { } btAddress || btAddress == 0)
        {
            return new ConnectionToggleResult(false, "Bluetooth address unavailable for this device.", SuggestSettingsFallback: true);
        }

        try
        {
            // 1. Try WinRT AudioPlaybackConnection for audio endpoints when connecting
            if (device.IsAudioEndpoint && connect)
            {
                bool audioOk = await TryAudioPlaybackConnectAsync(device.NativeName, cancellationToken).ConfigureAwait(false);
                if (audioOk)
                {
                    _diag.Log("BT-Toggle", $"AudioPlaybackConnection succeeded for {device.DisplayName}");
                    return new ConnectionToggleResult(true, $"Connected {device.DisplayName}");
                }
            }

            // 2. Toggle Bluetooth profiles via Win32 BluetoothSetServiceState
            bool win32Ok = await Task.Run(() => ToggleWin32BluetoothServices(btAddress, device.IsAudioEndpoint, connect), cancellationToken)
                .ConfigureAwait(false);

            if (win32Ok)
            {
                _diag.Log("BT-Toggle", $"BluetoothSetServiceState({connect}) succeeded for {device.DisplayName}");
                return new ConnectionToggleResult(true, connect ? $"Connected {device.DisplayName}" : $"Disconnected {device.DisplayName}");
            }

            _diag.Log("BT-Toggle", $"BluetoothSetServiceState({connect}) did not succeed for {device.DisplayName}");
            return new ConnectionToggleResult(
                false,
                "Device did not respond or is out of range. You can open Windows Bluetooth Settings.",
                SuggestSettingsFallback: true);
        }
        catch (Exception ex)
        {
            _diag.Log("BT-Toggle", $"Error toggling {device.DisplayName}: {ex.Message}");
            return new ConnectionToggleResult(false, ex.Message, SuggestSettingsFallback: true);
        }
    }

    private static async Task<bool> TryAudioPlaybackConnectAsync(string deviceName, CancellationToken ct)
    {
        try
        {
            string selector = AudioPlaybackConnection.GetDeviceSelector();
            var endpoints = await DeviceInformation.FindAllAsync(selector).AsTask(ct).ConfigureAwait(false);
            var match = endpoints.FirstOrDefault(e =>
                e.Name.Contains(deviceName, StringComparison.OrdinalIgnoreCase) ||
                deviceName.Contains(e.Name, StringComparison.OrdinalIgnoreCase));

            if (match is null) return false;

            using var conn = AudioPlaybackConnection.TryCreateFromId(match.Id);
            if (conn is null) return false;

            await conn.StartAsync().AsTask(ct).ConfigureAwait(false);
            var res = await conn.OpenAsync().AsTask(ct).ConfigureAwait(false);
            return res.Status == AudioPlaybackConnectionOpenResultStatus.Success;
        }
        catch
        {
            return false;
        }
    }

    private static bool ToggleWin32BluetoothServices(ulong bluetoothAddress, bool isAudio, bool connect)
    {
        var findParams = new Win32BluetoothInterop.BLUETOOTH_FIND_RADIO_PARAMS
        {
            dwSize = (uint)System.Runtime.InteropServices.Marshal.SizeOf<Win32BluetoothInterop.BLUETOOTH_FIND_RADIO_PARAMS>()
        };

        IntPtr hFind = Win32BluetoothInterop.BluetoothFindFirstRadio(ref findParams, out IntPtr hRadio);
        if (hFind == IntPtr.Zero)
            return false;

        try
        {
            do
            {
                if (hRadio == IntPtr.Zero) continue;
                try
                {
                    var devInfo = new Win32BluetoothInterop.BLUETOOTH_DEVICE_INFO
                    {
                        dwSize = (uint)System.Runtime.InteropServices.Marshal.SizeOf<Win32BluetoothInterop.BLUETOOTH_DEVICE_INFO>(),
                        Address = new Win32BluetoothInterop.BLUETOOTH_ADDRESS { ullLong = bluetoothAddress }
                    };

                    if (Win32BluetoothInterop.BluetoothGetDeviceInfo(hRadio, ref devInfo) != 0)
                        continue;

                    Guid[] services = isAudio
                        ? [Win32BluetoothInterop.AudioSinkServiceUuid, Win32BluetoothInterop.HandsfreeServiceUuid, Win32BluetoothInterop.HeadsetServiceUuid]
                        : [Win32BluetoothInterop.HidServiceUuid];

                    bool anyOk = false;
                    uint flag = connect ? Win32BluetoothInterop.BLUETOOTH_SERVICE_ENABLE : Win32BluetoothInterop.BLUETOOTH_SERVICE_DISABLE;

                    foreach (Guid svc in services)
                    {
                        Guid g = svc;
                        if (connect)
                        {
                            // Windows 11 quirk: disable stale profile first before enabling
                            Win32BluetoothInterop.BluetoothSetServiceState(hRadio, ref devInfo, ref g, Win32BluetoothInterop.BLUETOOTH_SERVICE_DISABLE);
                        }

                        uint rc = Win32BluetoothInterop.BluetoothSetServiceState(hRadio, ref devInfo, ref g, flag);
                        if (rc == 0) anyOk = true;
                    }

                    if (anyOk) return true;
                }
                finally
                {
                    Win32BluetoothInterop.CloseHandle(hRadio);
                }
            }
            while (Win32BluetoothInterop.BluetoothFindNextRadio(hFind, out hRadio));
        }
        finally
        {
            Win32BluetoothInterop.BluetoothFindRadioClose(hFind);
        }

        return false;
    }
}
