using PeripheralHub.Core.Models;

namespace PeripheralHub.Core.Services;

/// <summary>
/// Evaluates low, critical, and full-charge thresholds with per-device overrides,
/// snooze timers, and +5% hysteresis so users aren't spammed at boundary fluctuations.
/// </summary>
public sealed class AlertEvaluationService
{
    private readonly Dictionary<string, AlertSeverity> _activeTriggeredTier = new(StringComparer.OrdinalIgnoreCase);
    private readonly HashSet<string> _fullChargeNotified = new(StringComparer.OrdinalIgnoreCase);

    public IReadOnlyList<BatteryAlertEvent> Evaluate(
        IEnumerable<PeripheralDevice> devices,
        AppSettings settings,
        DateTimeOffset? nowUtc = null)
    {
        DateTimeOffset now = nowUtc ?? DateTimeOffset.UtcNow;
        var alerts = new List<BatteryAlertEvent>();

        foreach (var device in devices)
        {
            if (!device.IsConnected || device.BatteryPercent is not { } pct || !device.NotificationsEnabled || device.IsHidden)
                continue;

            int lowThreshold = device.CustomLowThreshold ?? settings.LowBatteryThreshold;
            int criticalThreshold = Math.Min(lowThreshold, device.CustomCriticalThreshold ?? settings.CriticalBatteryThreshold);

            // Check full-charge notification
            if (device.ChargingState == ChargingState.Full || (device.ChargingState == ChargingState.Charging && pct >= 100))
            {
                _activeTriggeredTier.Remove(device.Id);
                if (settings.NotifyOnFullCharge && _fullChargeNotified.Add(device.Id))
                {
                    alerts.Add(new BatteryAlertEvent(device.Id, device.DisplayName, pct, AlertSeverity.Full, device.EffectiveKind));
                }
                continue;
            }
            else if (pct < 95)
            {
                _fullChargeNotified.Remove(device.Id);
            }

            // Do not fire low-battery alerts while charging
            if (device.ChargingState == ChargingState.Charging)
            {
                _activeTriggeredTier.Remove(device.Id);
                continue;
            }

            // Hysteresis recovery (+5% above low threshold clears alert memory)
            if (pct > lowThreshold + 5)
            {
                _activeTriggeredTier.Remove(device.Id);
                continue;
            }

            // Check snooze window
            if (device.SnoozeUntilUtc is { } snooze && snooze > now)
                continue;

            AlertSeverity? targetSeverity = null;
            if (pct <= criticalThreshold)
                targetSeverity = AlertSeverity.Critical;
            else if (pct <= lowThreshold)
                targetSeverity = AlertSeverity.Low;

            if (targetSeverity is null)
                continue;

            if (_activeTriggeredTier.TryGetValue(device.Id, out var prevSeverity))
            {
                // Only re-fire if escalating from Low -> Critical
                if (prevSeverity == targetSeverity || prevSeverity == AlertSeverity.Critical)
                    continue;
            }

            _activeTriggeredTier[device.Id] = targetSeverity.Value;
            alerts.Add(new BatteryAlertEvent(device.Id, device.DisplayName, pct, targetSeverity.Value, device.EffectiveKind));
        }

        return alerts;
    }

    public void ClearDeviceState(string deviceId)
    {
        _activeTriggeredTier.Remove(deviceId);
        _fullChargeNotified.Remove(deviceId);
    }
}
