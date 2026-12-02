namespace PeripheralHub.Core.Models;

public sealed class PeripheralDevice
{
    public required string Id { get; init; }
    public string? HardwareId { get; init; }
    public Guid? ContainerId { get; init; }
    public ulong? BluetoothAddress { get; init; }
    public ushort? VendorId { get; init; }
    public ushort? ProductId { get; init; }
    public string? SerialNumber { get; init; }

    public required string NativeName { get; init; }
    public string? CustomName { get; set; }
    public string DisplayName => string.IsNullOrWhiteSpace(CustomName) ? NativeName : CustomName!;

    public DeviceKind Kind { get; init; }
    public DeviceKind? CustomKind { get; set; }
    public DeviceKind EffectiveKind => CustomKind ?? Kind;

    public ConnectionTransport Transport { get; init; }
    public int? BatteryPercent { get; init; }
    public ChargingState ChargingState { get; init; }
    public int? VoltageMillivolts { get; init; }

    public bool IsConnected { get; init; }
    public bool IsPaired { get; init; }
    public bool CanToggleConnection { get; init; }
    public bool IsAudioEndpoint { get; init; }

    public bool IsPinned { get; set; }
    public bool IsHidden { get; set; }
    public bool IsDemo { get; init; }
    public bool IsDualMode { get; set; }
    public required string ProviderName { get; init; }

    public TimeSpan? EstimatedRemaining { get; set; }
    public EstimateConfidence EstimateConfidence { get; set; }
    public double? DrainRatePerHour { get; set; }
    public string? RechargeInsight { get; set; }

    public DateTimeOffset LastUpdatedUtc { get; init; } = DateTimeOffset.UtcNow;
    public DateTimeOffset? LastChargedUtc { get; set; }
    public int? LastKnownBatteryPercent { get; set; }
    public DateTimeOffset? LastKnownReadingUtc { get; set; }
    public bool IsBatteryCached { get; set; }

    public int? CustomLowThreshold { get; set; }
    public int? CustomCriticalThreshold { get; set; }
    public bool NotificationsEnabled { get; set; } = true;
    public DateTimeOffset? SnoozeUntilUtc { get; set; }

    public string TransportBadge => Transport switch
    {
        ConnectionTransport.BluetoothClassic => "BT",
        ConnectionTransport.BluetoothLE => "BLE",
        ConnectionTransport.Dongle24GHz => "2.4G",
        ConnectionTransport.Wired => "USB",
        ConnectionTransport.XboxWireless => "XBOX",
        _ => "HID"
    };

    public PeripheralDevice CloneWith(
        int? batteryPercent = null,
        ChargingState? chargingState = null,
        bool? isConnected = null,
        string? providerName = null,
        string? nativeName = null) => new()
    {
        Id = Id,
        HardwareId = HardwareId,
        ContainerId = ContainerId,
        BluetoothAddress = BluetoothAddress,
        VendorId = VendorId,
        ProductId = ProductId,
        SerialNumber = SerialNumber,
        NativeName = string.IsNullOrWhiteSpace(nativeName) ? NativeName : nativeName,
        CustomName = CustomName,
        Kind = Kind,
        CustomKind = CustomKind,
        Transport = Transport,
        BatteryPercent = batteryPercent ?? BatteryPercent,
        ChargingState = chargingState ?? ChargingState,
        VoltageMillivolts = VoltageMillivolts,
        IsConnected = isConnected ?? IsConnected,
        IsPaired = IsPaired,
        CanToggleConnection = CanToggleConnection,
        IsAudioEndpoint = IsAudioEndpoint,
        IsPinned = IsPinned,
        IsHidden = IsHidden,
        IsDemo = IsDemo,
        IsDualMode = IsDualMode,
        ProviderName = providerName ?? ProviderName,
        EstimatedRemaining = EstimatedRemaining,
        EstimateConfidence = EstimateConfidence,
        DrainRatePerHour = DrainRatePerHour,
        RechargeInsight = RechargeInsight,
        LastUpdatedUtc = LastUpdatedUtc,
        LastChargedUtc = LastChargedUtc,
        LastKnownBatteryPercent = LastKnownBatteryPercent,
        LastKnownReadingUtc = LastKnownReadingUtc,
        IsBatteryCached = IsBatteryCached,
        CustomLowThreshold = CustomLowThreshold,
        CustomCriticalThreshold = CustomCriticalThreshold,
        NotificationsEnabled = NotificationsEnabled,
        SnoozeUntilUtc = SnoozeUntilUtc
    };
}

public sealed record BatteryReading(
    string DeviceId,
    DateTimeOffset TimestampUtc,
    int BatteryPercent,
    ChargingState ChargingState,
    int? VoltageMillivolts = null);

public sealed record ChargeSession(
    long Id,
    string DeviceId,
    DateTimeOffset StartedUtc,
    DateTimeOffset? EndedUtc,
    int StartPercent,
    int? EndPercent);

public sealed class DeviceCustomization
{
    public required string DeviceId { get; set; }
    public string? CustomName { get; set; }
    public DeviceKind? CustomKind { get; set; }
    public bool IsPinned { get; set; }
    public bool IsHidden { get; set; }
    public bool NotificationsEnabled { get; set; } = true;
    public int? CustomLowThreshold { get; set; }
    public int? CustomCriticalThreshold { get; set; }
    public DateTimeOffset? SnoozeUntilUtc { get; set; }
    public DateTimeOffset? LastChargedUtc { get; set; }
}

public sealed record BatteryAlertEvent(
    string DeviceId,
    string DeviceName,
    int BatteryPercent,
    AlertSeverity Severity,
    DeviceKind DeviceKind);
