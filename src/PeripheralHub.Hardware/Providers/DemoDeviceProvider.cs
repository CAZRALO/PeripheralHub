using PeripheralHub.Core.Interfaces;
using PeripheralHub.Core.Models;

namespace PeripheralHub.Hardware.Providers;

/// <summary>
/// Optional demo device provider (disabled by default) so users can preview every dashboard,
/// chart, tray icon, widget, and alert workflow even without wireless hardware attached.
/// </summary>
public sealed class DemoDeviceProvider : IDeviceProvider
{
    private readonly Func<bool> _isEnabled;
    private int _tick;

    public DemoDeviceProvider(Func<bool> isEnabled)
    {
        _isEnabled = isEnabled;
    }

    public string Name => "Demo Simulator";
    public int Priority => 1;

    public Task<IReadOnlyList<PeripheralDevice>> ScanAsync(CancellationToken cancellationToken = default)
    {
        if (!_isEnabled())
            return Task.FromResult<IReadOnlyList<PeripheralDevice>>(Array.Empty<PeripheralDevice>());

        _tick++;
        int mousePct = Math.Max(8, 74 - (_tick % 12));
        int kbPct = Math.Max(15, 42 - ((_tick / 2) % 8));
        int headsetPct = Math.Min(100, 18 + (_tick % 6) * 5);

        var list = new List<PeripheralDevice>
        {
            new()
            {
                Id = "demo:logitech-gpx",
                NativeName = "Logitech G PRO X SUPERLIGHT 2",
                Kind = DeviceKind.Mouse,
                Transport = ConnectionTransport.Dongle24GHz,
                BatteryPercent = mousePct,
                ChargingState = ChargingState.Discharging,
                IsConnected = true,
                IsPaired = true,
                IsDemo = true,
                EstimatedRemaining = TimeSpan.FromHours(48.5),
                DrainRatePerHour = 1.5,
                EstimateConfidence = EstimateConfidence.High,
                ProviderName = Name
            },
            new()
            {
                Id = "demo:keychron-q1-pro",
                NativeName = "Keychron Q1 Pro (QMK 2.4GHz)",
                Kind = DeviceKind.Keyboard,
                Transport = ConnectionTransport.Dongle24GHz,
                BatteryPercent = kbPct,
                ChargingState = ChargingState.Discharging,
                IsConnected = true,
                IsPaired = true,
                IsDemo = true,
                EstimatedRemaining = TimeSpan.FromHours(26.0),
                DrainRatePerHour = 1.6,
                EstimateConfidence = EstimateConfidence.Medium,
                ProviderName = Name
            },
            new()
            {
                Id = "demo:headset-bt",
                NativeName = "Sony WH-1000XM5 (Demo)",
                Kind = DeviceKind.Headset,
                Transport = ConnectionTransport.BluetoothClassic,
                BatteryPercent = headsetPct,
                ChargingState = headsetPct > 25 ? ChargingState.Charging : ChargingState.Discharging,
                IsConnected = true,
                IsPaired = true,
                CanToggleConnection = true,
                IsAudioEndpoint = true,
                IsDemo = true,
                EstimatedRemaining = TimeSpan.FromHours(5.2),
                DrainRatePerHour = 3.4,
                EstimateConfidence = EstimateConfidence.Medium,
                ProviderName = Name
            },
            new()
            {
                Id = "demo:xbox-offline",
                NativeName = "Xbox Wireless Controller (Demo)",
                Kind = DeviceKind.Gamepad,
                Transport = ConnectionTransport.BluetoothLE,
                BatteryPercent = null,
                ChargingState = ChargingState.Unknown,
                IsConnected = false,
                IsPaired = true,
                CanToggleConnection = true,
                IsDemo = true,
                ProviderName = Name
            }
        };

        return Task.FromResult<IReadOnlyList<PeripheralDevice>>(list);
    }
}
