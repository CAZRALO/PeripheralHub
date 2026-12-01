using PeripheralHub.Core.Models;

namespace PeripheralHub.Core.Services;

public sealed record BatteryEstimateResult(
    TimeSpan? EstimatedRemaining,
    double? DrainRatePerHour,
    EstimateConfidence Confidence,
    string? RechargeInsight);

/// <summary>
/// Estimates remaining battery runtime & drain rate from historical SQLite logs.
/// Handles both smooth 1%-resolution devices (2.4GHz gaming mice) and coarse 10%/20%-step
/// reporting devices (Bluetooth headsets/earbuds) via step-transition interpolation.
/// </summary>
public sealed class BatteryEstimatorService
{
    private static readonly TimeSpan MaxSegmentGap = TimeSpan.FromHours(2);

    public BatteryEstimateResult Estimate(
        IReadOnlyList<BatteryReading> history,
        int? currentPercent,
        ChargingState currentChargingState,
        IReadOnlyList<ChargeSession>? chargeSessions = null,
        DateTimeOffset? nowUtc = null)
    {
        DateTimeOffset now = nowUtc ?? DateTimeOffset.UtcNow;
        string? insight = BuildRechargeInsight(chargeSessions);

        if (currentPercent is null or <= 0 || currentChargingState is ChargingState.Charging or ChargingState.Full)
        {
            return new BatteryEstimateResult(null, null, EstimateConfidence.None, insight);
        }

        if (history.Count < 2)
        {
            return new BatteryEstimateResult(null, null, EstimateConfidence.None, insight);
        }

        // Segment into contiguous active discharge runs
        var segments = ExtractDischargeSegments(history);
        if (segments.Count == 0)
        {
            return new BatteryEstimateResult(null, null, EstimateConfidence.None, insight);
        }

        var weightedRates = new List<(double RatePerHour, double Weight)>();

        for (int s = 0; s < segments.Count; s++)
        {
            var seg = segments[s];
            if (seg.Count < 2) continue;

            // Detect distinct downward step transitions (critical for 10%/20% step BT headsets)
            var transitions = new List<BatteryReading> { seg[0] };
            for (int i = 1; i < seg.Count; i++)
            {
                if (seg[i].BatteryPercent < transitions[^1].BatteryPercent)
                {
                    transitions.Add(seg[i]);
                }
            }

            if (transitions.Count < 2) continue;

            BatteryReading first = transitions[0];
            BatteryReading last = transitions[^1];
            double hours = (last.TimestampUtc - first.TimestampUtc).TotalHours;
            int drop = first.BatteryPercent - last.BatteryPercent;

            if (hours >= 0.08 && drop >= 2)
            {
                double rate = drop / hours;
                if (rate is > 0.05 and <= 80.0)
                {
                    // More recent segments & larger drops receive higher weight
                    double recencyWeight = s == segments.Count - 1 ? 2.0 : 1.0;
                    double weight = recencyWeight * Math.Min(4.0, Math.Sqrt(drop));
                    weightedRates.Add((rate, weight));
                }
            }
        }

        if (weightedRates.Count == 0)
        {
            return new BatteryEstimateResult(null, null, EstimateConfidence.None, insight);
        }

        double totalWeight = weightedRates.Sum(x => x.Weight);
        double avgRate = weightedRates.Sum(x => x.RatePerHour * x.Weight) / totalWeight;

        if (avgRate <= 0.05)
        {
            return new BatteryEstimateResult(null, null, EstimateConfidence.None, insight);
        }

        // For step-reporting devices, adjust current effective percent by time spent at current plateau
        double effectivePercent = currentPercent.Value;
        var latestSegment = segments[^1];
        if (latestSegment.Count >= 2)
        {
            int latestLevel = latestSegment[^1].BatteryPercent;
            BatteryReading? plateauStart = latestSegment.LastOrDefault(r => r.BatteryPercent == latestLevel);
            // Walk back while at same level
            for (int i = latestSegment.Count - 1; i >= 0; i--)
            {
                if (latestSegment[i].BatteryPercent == latestLevel)
                    plateauStart = latestSegment[i];
                else
                    break;
            }

            if (plateauStart is not null && now > plateauStart.TimestampUtc)
            {
                double plateauHours = (now - plateauStart.TimestampUtc).TotalHours;
                if (plateauHours > 0 && plateauHours <= 6.0)
                {
                    double estimatedSubDrop = Math.Min(9.0, plateauHours * avgRate * 0.65);
                    effectivePercent = Math.Max(1.0, effectivePercent - estimatedSubDrop);
                }
            }
        }

        double remainingHours = Math.Clamp(effectivePercent / avgRate, 0.05, 999.0);
        TimeSpan remaining = TimeSpan.FromHours(remainingHours);

        int totalDrops = segments.Sum(seg => seg.First().BatteryPercent - seg.Last().BatteryPercent);
        EstimateConfidence confidence = totalDrops switch
        {
            >= 20 when segments[^1].Count >= 4 => EstimateConfidence.High,
            >= 8 => EstimateConfidence.Medium,
            _ => EstimateConfidence.Low
        };

        return new BatteryEstimateResult(remaining, Math.Round(avgRate, 2), confidence, insight);
    }

    private static List<List<BatteryReading>> ExtractDischargeSegments(IReadOnlyList<BatteryReading> history)
    {
        var segments = new List<List<BatteryReading>>();
        var current = new List<BatteryReading>();

        foreach (var reading in history.OrderBy(r => r.TimestampUtc))
        {
            if (reading.ChargingState is ChargingState.Charging or ChargingState.Full)
            {
                if (current.Count >= 2) segments.Add(current);
                current = new List<BatteryReading>();
                continue;
            }

            if (current.Count > 0)
            {
                var prev = current[^1];
                bool gapTooLarge = (reading.TimestampUtc - prev.TimestampUtc) > MaxSegmentGap;
                bool rechargedJump = reading.BatteryPercent > prev.BatteryPercent + 2;

                if (gapTooLarge || rechargedJump)
                {
                    if (current.Count >= 2) segments.Add(current);
                    current = new List<BatteryReading>();
                }
            }

            current.Add(reading);
        }

        if (current.Count >= 2)
            segments.Add(current);

        return segments;
    }

    private static string? BuildRechargeInsight(IReadOnlyList<ChargeSession>? sessions)
    {
        if (sessions is null || sessions.Count < 2)
            return null;

        var ordered = sessions.OrderBy(s => s.StartedUtc).ToList();
        var intervals = new List<double>();
        for (int i = 1; i < ordered.Count; i++)
        {
            double hrs = (ordered[i].StartedUtc - ordered[i - 1].StartedUtc).TotalHours;
            if (hrs is >= 1.0 and <= 720.0)
                intervals.Add(hrs);
        }

        if (intervals.Count == 0)
            return null;

        double avgIntervalHours = intervals.Average();
        return avgIntervalHours >= 24
            ? $"~{avgIntervalHours / 24.0:F1}d"
            : $"~{avgIntervalHours:F0}h";
    }
}
