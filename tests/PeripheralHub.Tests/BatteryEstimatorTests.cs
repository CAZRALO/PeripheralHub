using PeripheralHub.Core.Models;
using PeripheralHub.Core.Services;
using Xunit;

namespace PeripheralHub.Tests;

public class BatteryEstimatorTests
{
    [Fact]
    public void LinearDrain_EstimatesAccurateRemainingTime()
    {
        var est = new BatteryEstimatorService();
        DateTimeOffset t0 = new(2026, 12, 1, 10, 0, 0, TimeSpan.Zero);

        // 5% drain per hour: 80 -> 75 -> 70 -> 65 over 3 hours
        var logs = new List<BatteryReading>
        {
            new("m1", t0, 80, ChargingState.Discharging),
            new("m1", t0.AddHours(1), 75, ChargingState.Discharging),
            new("m1", t0.AddHours(2), 70, ChargingState.Discharging),
            new("m1", t0.AddHours(3), 65, ChargingState.Discharging)
        };

        var result = est.Estimate(logs, 65, ChargingState.Discharging, nowUtc: t0.AddHours(3));
        Assert.NotNull(result.DrainRatePerHour);
        Assert.InRange(result.DrainRatePerHour.Value, 4.9, 5.1);
        Assert.NotNull(result.EstimatedRemaining);
        Assert.InRange(result.EstimatedRemaining.Value.TotalHours, 12.5, 13.5);
        Assert.Equal(EstimateConfidence.Medium, result.Confidence);
    }

    [Fact]
    public void CoarseStepHeadset_InterpolatesPlateauTime()
    {
        var est = new BatteryEstimatorService();
        DateTimeOffset t0 = new(2026, 12, 1, 8, 0, 0, TimeSpan.Zero);

        // 10%-step Bluetooth headset: drops 90->80->70->60 every 1 hour (10%/hr)
        var logs = new List<BatteryReading>
        {
            new("hs1", t0, 90, ChargingState.Discharging),
            new("hs1", t0.AddMinutes(30), 90, ChargingState.Discharging),
            new("hs1", t0.AddHours(1), 80, ChargingState.Discharging),
            new("hs1", t0.AddHours(2), 70, ChargingState.Discharging),
            new("hs1", t0.AddHours(3), 60, ChargingState.Discharging)
        };

        // 30 minutes into 60% plateau -> effective percent < 60 -> remaining < 6h
        var result = est.Estimate(logs, 60, ChargingState.Discharging, nowUtc: t0.AddHours(3.5));
        Assert.NotNull(result.EstimatedRemaining);
        Assert.InRange(result.EstimatedRemaining.Value.TotalHours, 5.2, 5.9);
        Assert.Equal(EstimateConfidence.High, result.Confidence);
    }

    [Fact]
    public void ChargingOrInsufficientHistory_ReturnsNullRemaining()
    {
        var est = new BatteryEstimatorService();
        DateTimeOffset t0 = DateTimeOffset.UtcNow;

        var logs = new List<BatteryReading>
        {
            new("d1", t0.AddHours(-2), 50, ChargingState.Discharging),
            new("d1", t0.AddHours(-1), 40, ChargingState.Discharging)
        };

        var whileCharging = est.Estimate(logs, 45, ChargingState.Charging, nowUtc: t0);
        Assert.Null(whileCharging.EstimatedRemaining);
        Assert.Equal(EstimateConfidence.None, whileCharging.Confidence);
    }
}
