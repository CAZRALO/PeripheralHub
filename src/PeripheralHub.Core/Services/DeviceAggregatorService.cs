using PeripheralHub.Core.Models;

namespace PeripheralHub.Core.Services;

/// <summary>
/// Merges devices reported by multiple hardware providers (2.4GHz HID, BLE GATT, Gamepad, BT PnP),
/// deduplicates overlapping endpoints, and applies user customizations.
/// </summary>
public sealed class DeviceAggregatorService
{
    public IReadOnlyList<PeripheralDevice> Aggregate(
        IEnumerable<(int ProviderPriority, PeripheralDevice Device)> candidates,
        IReadOnlyDictionary<string, DeviceCustomization> customizations,
        string? pinnedDeviceId)
    {
        // Order by higher provider priority, connected first, having battery reading first
        var sorted = candidates
            .OrderByDescending(c => c.Device.IsConnected ? 1 : 0)
            .ThenByDescending(c => c.Device.BatteryPercent.HasValue ? 1 : 0)
            .ThenByDescending(c => c.ProviderPriority)
            .ToList();

        var merged = new List<PeripheralDevice>();

        foreach (var (_, candidate) in sorted)
        {
            int existingIdx = FindMatchIndex(merged, candidate);
            if (existingIdx < 0)
            {
                merged.Add(candidate);
            }
            else
            {
                merged[existingIdx] = MergePair(merged[existingIdx], candidate);
            }
        }

        // Apply persisted customizations
        foreach (var device in merged)
        {
            if (customizations.TryGetValue(device.Id, out var cust))
            {
                device.CustomName = cust.CustomName;
                device.CustomKind = cust.CustomKind;
                device.IsPinned = cust.IsPinned || string.Equals(device.Id, pinnedDeviceId, StringComparison.OrdinalIgnoreCase);
                device.IsHidden = cust.IsHidden;
                device.NotificationsEnabled = cust.NotificationsEnabled;
                device.CustomLowThreshold = cust.CustomLowThreshold;
                device.CustomCriticalThreshold = cust.CustomCriticalThreshold;
                device.SnoozeUntilUtc = cust.SnoozeUntilUtc;
                device.LastChargedUtc = cust.LastChargedUtc;
            }
            else if (string.Equals(device.Id, pinnedDeviceId, StringComparison.OrdinalIgnoreCase))
            {
                device.IsPinned = true;
            }
        }

        return merged
            .OrderByDescending(d => d.IsConnected)
            .ThenByDescending(d => d.IsPinned)
            .ThenBy(d => d.BatteryPercent ?? 999)
            .ThenBy(d => d.DisplayName, StringComparer.OrdinalIgnoreCase)
            .ToList();
    }

    private static int FindMatchIndex(List<PeripheralDevice> existing, PeripheralDevice candidate)
    {
        for (int i = 0; i < existing.Count; i++)
        {
            var e = existing[i];
            if (string.Equals(e.Id, candidate.Id, StringComparison.OrdinalIgnoreCase))
                return i;

            if (e.BluetoothAddress is { } bt1 && candidate.BluetoothAddress is { } bt2 && bt1 != 0 && bt1 == bt2)
                return i;

            if (e.ContainerId is { } c1 && candidate.ContainerId is { } c2 && c1 != Guid.Empty && c1 == c2)
                return i;

            if (e.VendorId is { } v1 && candidate.VendorId is { } v2 && v1 == v2 &&
                e.ProductId is { } p1 && candidate.ProductId is { } p2 && p1 == p2 &&
                !string.IsNullOrWhiteSpace(e.SerialNumber) &&
                string.Equals(e.SerialNumber, candidate.SerialNumber, StringComparison.OrdinalIgnoreCase))
                return i;

            // Collapse duplicate BLE/Classic paired records sharing identical name + transport when disconnected
            if (!e.IsConnected && !candidate.IsConnected &&
                e.Transport == candidate.Transport &&
                !string.IsNullOrWhiteSpace(e.NativeName) &&
                string.Equals(e.NativeName.Trim(), candidate.NativeName.Trim(), StringComparison.OrdinalIgnoreCase))
                return i;
        }
        return -1;
    }

    private static PeripheralDevice MergePair(PeripheralDevice primary, PeripheralDevice secondary)
    {
        // Preserve toggleability/BT metadata from secondary if primary is a GATT/HID sub-provider
        return new PeripheralDevice
        {
            Id = primary.Id.Length <= secondary.Id.Length ? primary.Id : secondary.Id,
            HardwareId = primary.HardwareId ?? secondary.HardwareId,
            ContainerId = primary.ContainerId ?? secondary.ContainerId,
            BluetoothAddress = primary.BluetoothAddress ?? secondary.BluetoothAddress,
            VendorId = primary.VendorId ?? secondary.VendorId,
            ProductId = primary.ProductId ?? secondary.ProductId,
            SerialNumber = primary.SerialNumber ?? secondary.SerialNumber,
            NativeName = !string.IsNullOrWhiteSpace(primary.NativeName) ? primary.NativeName : secondary.NativeName,
            Kind = primary.Kind != DeviceKind.Generic ? primary.Kind : secondary.Kind,
            Transport = primary.Transport != ConnectionTransport.Unknown ? primary.Transport : secondary.Transport,
            BatteryPercent = primary.BatteryPercent ?? secondary.BatteryPercent,
            ChargingState = primary.ChargingState != ChargingState.Unknown ? primary.ChargingState : secondary.ChargingState,
            VoltageMillivolts = primary.VoltageMillivolts ?? secondary.VoltageMillivolts,
            IsConnected = primary.IsConnected || secondary.IsConnected,
            IsPaired = primary.IsPaired || secondary.IsPaired,
            CanToggleConnection = primary.CanToggleConnection || secondary.CanToggleConnection,
            IsAudioEndpoint = primary.IsAudioEndpoint || secondary.IsAudioEndpoint,
            IsDemo = primary.IsDemo && secondary.IsDemo,
            ProviderName = primary.BatteryPercent.HasValue ? primary.ProviderName : secondary.ProviderName,
            LastUpdatedUtc = primary.LastUpdatedUtc > secondary.LastUpdatedUtc ? primary.LastUpdatedUtc : secondary.LastUpdatedUtc
        };
    }
}
