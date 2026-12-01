using Microsoft.Win32.SafeHandles;
using PeripheralHub.Core.Interfaces;
using PeripheralHub.Core.Models;
using PeripheralHub.Core.Protocols;
using PeripheralHub.Hardware.Native;
using PeripheralHub.Hardware.Services;
using Windows.Devices.Power;
using Windows.Gaming.Input;

namespace PeripheralHub.Hardware.Providers;

/// <summary>
/// Reads battery status for Xbox Wireless/Bluetooth controllers (via Windows.Gaming.Input + XInput)
/// and Sony DualSense, DualShock 4, Nintendo Switch Pro controllers (via HID).
/// </summary>
public sealed class GamepadBatteryProvider : IDeviceProvider
{
    private readonly HidTransport _hid;
    private readonly HardwareDiagnosticsService _diag;

    public GamepadBatteryProvider(HidTransport hid, HardwareDiagnosticsService diag)
    {
        _hid = hid;
        _diag = diag;
    }

    public string Name => "Gamepad Telemetry";
    public int Priority => 40;

    public Task<IReadOnlyList<PeripheralDevice>> ScanAsync(CancellationToken cancellationToken = default)
        => Task.Run(() => ScanInternal(cancellationToken), cancellationToken);

    private IReadOnlyList<PeripheralDevice> ScanInternal(CancellationToken ct)
    {
        var results = new List<PeripheralDevice>();

        // 1. Windows.Gaming.Input (Xbox One / Series X|S via Xbox Wireless Adapter / BT / USB)
        try
        {
            var gamepads = Gamepad.Gamepads;
            for (int i = 0; i < gamepads.Count; i++)
            {
                var gp = gamepads[i];
                var report = gp.TryGetBatteryReport();
                int? percent = null;
                ChargingState charging = ChargingState.Unknown;

                if (report is not null &&
                    report.FullChargeCapacityInMilliwattHours is { } full && full > 0 &&
                    report.RemainingCapacityInMilliwattHours is { } rem)
                {
                    percent = Math.Clamp((int)Math.Round(rem * 100.0 / full), 0, 100);
                    charging = report.Status switch
                    {
                        Windows.System.Power.BatteryStatus.Charging => ChargingState.Charging,
                        Windows.System.Power.BatteryStatus.Discharging => ChargingState.Discharging,
                        Windows.System.Power.BatteryStatus.Idle => percent >= 99 ? ChargingState.Full : ChargingState.Discharging,
                        _ => ChargingState.Unknown
                    };
                }

                results.Add(new PeripheralDevice
                {
                    Id = $"gamepad:wgi:{i}",
                    NativeName = $"Xbox Wireless Controller #{i + 1}",
                    Kind = DeviceKind.Gamepad,
                    Transport = ConnectionTransport.XboxWireless,
                    BatteryPercent = percent,
                    ChargingState = charging,
                    IsConnected = true,
                    IsPaired = true,
                    ProviderName = "Windows.Gaming.Input"
                });
            }
        }
        catch (Exception ex)
        {
            _diag.Log(Name, $"WGI Gamepad query skipped: {ex.Message}");
        }

        // 2. XInput battery fallback if WGI returned none
        if (results.Count == 0)
        {
            for (uint user = 0; user < 4; user++)
            {
                if (Win32XInputInterop.XInputGetBatteryInformation(user, Win32XInputInterop.BATTERY_DEVTYPE_GAMEPAD, out var info) == 0 &&
                    info.BatteryType != Win32XInputInterop.BATTERY_TYPE_DISCONNECTED)
                {
                    int pct = info.BatteryLevel switch
                    {
                        Win32XInputInterop.BATTERY_LEVEL_FULL => 100,
                        Win32XInputInterop.BATTERY_LEVEL_MEDIUM => 65,
                        Win32XInputInterop.BATTERY_LEVEL_LOW => 25,
                        _ => 5
                    };
                    bool wired = info.BatteryType == Win32XInputInterop.BATTERY_TYPE_WIRED;

                    results.Add(new PeripheralDevice
                    {
                        Id = $"gamepad:xinput:{user}",
                        NativeName = $"Xbox Controller (Player {user + 1})",
                        Kind = DeviceKind.Gamepad,
                        Transport = wired ? ConnectionTransport.Wired : ConnectionTransport.XboxWireless,
                        BatteryPercent = wired ? 100 : pct,
                        ChargingState = wired ? ChargingState.Charging : ChargingState.Discharging,
                        IsConnected = true,
                        IsPaired = true,
                        ProviderName = "XInput"
                    });
                }
            }
        }

        // 3. Sony DualSense / DualShock 4 / Switch Pro over HID
        var hidEndpoints = _hid.EnumerateEndpoints()
            .Where(e =>
                (e.VendorId == GamepadHidProtocol.SonyVendorId && e.ProductId is
                    GamepadHidProtocol.DualSensePid or GamepadHidProtocol.DualSenseEdgePid or
                    GamepadHidProtocol.DualShock4V1Pid or GamepadHidProtocol.DualShock4V2Pid) ||
                (e.VendorId == GamepadHidProtocol.NintendoVendorId && e.ProductId == GamepadHidProtocol.SwitchProPid))
            .GroupBy(e => (e.VendorId, e.ProductId, e.ContainerId))
            .Select(g => g.First());

        foreach (var ep in hidEndpoints)
        {
            if (ct.IsCancellationRequested) break;
            if (ep.InputReportLength <= 0) continue;

            using SafeFileHandle handle = HidTransport.OpenReadOverlapped(ep.DevicePath);
            if (handle.IsInvalid) continue;

            byte[]? report = HidTransport.ReadInputReportOverlapped(handle, ep.InputReportLength, 250);
            if (report is null) continue;

            VendorBatteryResult? parsed = ep.VendorId == GamepadHidProtocol.NintendoVendorId
                ? GamepadHidProtocol.ParseSwitchProInputReport(report)
                : ep.ProductId is GamepadHidProtocol.DualSensePid or GamepadHidProtocol.DualSenseEdgePid
                    ? GamepadHidProtocol.ParseDualSenseInputReport(report)
                    : GamepadHidProtocol.ParseDualShock4InputReport(report);

            if (parsed is null) continue;

            string defaultName = ep.VendorId == GamepadHidProtocol.NintendoVendorId
                ? "Nintendo Switch Pro Controller"
                : ep.ProductId is GamepadHidProtocol.DualSensePid or GamepadHidProtocol.DualSenseEdgePid
                    ? "Sony DualSense Controller"
                    : "Sony DualShock 4 Controller";

            results.Add(new PeripheralDevice
            {
                Id = $"gamepad:{ep.VendorId:X4}:{ep.ProductId:X4}:{ep.SerialNumber ?? ep.ContainerId?.ToString() ?? "0"}",
                HardwareId = ep.DevicePath,
                ContainerId = ep.ContainerId,
                VendorId = ep.VendorId,
                ProductId = ep.ProductId,
                SerialNumber = ep.SerialNumber,
                NativeName = ep.ProductName ?? defaultName,
                Kind = DeviceKind.Gamepad,
                Transport = report[0] is 0x31 or 0x11 ? ConnectionTransport.BluetoothClassic : ConnectionTransport.Wired,
                BatteryPercent = parsed.Value.Percent,
                ChargingState = parsed.Value.ChargingState,
                IsConnected = true,
                IsPaired = true,
                ProviderName = "Gamepad HID"
            });
        }

        return results;
    }
}
