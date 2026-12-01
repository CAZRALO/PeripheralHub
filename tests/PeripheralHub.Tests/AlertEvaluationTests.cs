using PeripheralHub.Core.Models;
using PeripheralHub.Core.Services;
using Xunit;

namespace PeripheralHub.Tests;

public class AlertEvaluationTests
{
    private static PeripheralDevice MakeDevice(string id, int pct, ChargingState state = ChargingState.Discharging) => new()
    {
        Id = id,
        NativeName = "Test Mouse",
        Kind = DeviceKind.Mouse,
        Transport = ConnectionTransport.Dongle24GHz,
        BatteryPercent = pct,
        ChargingState = state,
        IsConnected = true,
        IsPaired = true,
        ProviderName = "Test"
    };

    [Fact]
    public void LowAndCriticalThresholds_RespectHysteresisAndEscalation()
    {
        var svc = new AlertEvaluationService();
        var settings = new AppSettings { LowBatteryThreshold = 20, CriticalBatteryThreshold = 10 };

        // 20% -> Low alert
        var a1 = svc.Evaluate([MakeDevice("m1", 20)], settings);
        Assert.Single(a1);
        Assert.Equal(AlertSeverity.Low, a1[0].Severity);

        // 19% -> suppressed (already fired Low)
        Assert.Empty(svc.Evaluate([MakeDevice("m1", 19)], settings));

        // 10% -> escalates to Critical
        var a2 = svc.Evaluate([MakeDevice("m1", 10)], settings);
        Assert.Single(a2);
        Assert.Equal(AlertSeverity.Critical, a2[0].Severity);

        // 22% (within +5% hysteresis) -> still suppressed
        Assert.Empty(svc.Evaluate([MakeDevice("m1", 22)], settings));

        // 30% -> clears state; dropping back to 20% fires again
        Assert.Empty(svc.Evaluate([MakeDevice("m1", 30)], settings));
        var a3 = svc.Evaluate([MakeDevice("m1", 20)], settings);
        Assert.Single(a3);
    }

    [Fact]
    public void SnoozeAndMute_SuppressLowAlerts()
    {
        var svc = new AlertEvaluationService();
        var settings = new AppSettings { LowBatteryThreshold = 20, CriticalBatteryThreshold = 10 };
        var now = DateTimeOffset.UtcNow;

        var snoozed = MakeDevice("m1", 15);
        snoozed.SnoozeUntilUtc = now.AddMinutes(30);
        Assert.Empty(svc.Evaluate([snoozed], settings, now));

        // After snooze expires, fires
        Assert.Single(svc.Evaluate([snoozed], settings, now.AddMinutes(31)));

        var muted = MakeDevice("m2", 5);
        muted.NotificationsEnabled = false;
        Assert.Empty(svc.Evaluate([muted], settings, now));
    }

    [Fact]
    public void FullChargeAlert_FiresOnceWhenEnabled()
    {
        var svc = new AlertEvaluationService();
        var settings = new AppSettings { NotifyOnFullCharge = true };

        var dev = MakeDevice("hs1", 100, ChargingState.Full);
        var a1 = svc.Evaluate([dev], settings);
        Assert.Single(a1);
        Assert.Equal(AlertSeverity.Full, a1[0].Severity);

        Assert.Empty(svc.Evaluate([dev], settings));
    }
}
