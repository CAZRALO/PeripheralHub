using PeripheralHub.Core.Models;

namespace PeripheralHub.Core.Interfaces;

public interface IDeviceProvider
{
    string Name { get; }
    int Priority { get; }
    Task<IReadOnlyList<PeripheralDevice>> ScanAsync(CancellationToken cancellationToken = default);
}

public sealed record ConnectionToggleResult(bool Success, string Message, bool SuggestSettingsFallback = false);

public interface IBluetoothConnectionService
{
    Task<ConnectionToggleResult> SetConnectedAsync(PeripheralDevice device, bool connect, CancellationToken cancellationToken = default);
}

public interface IBatteryHistoryRepository
{
    Task InitializeAsync(CancellationToken cancellationToken = default);
    Task RecordReadingAsync(PeripheralDevice device, CancellationToken cancellationToken = default);
    Task<IReadOnlyList<BatteryReading>> GetHistoryAsync(string deviceId, TimeSpan window, CancellationToken cancellationToken = default);
    Task<IReadOnlyList<ChargeSession>> GetChargeSessionsAsync(string deviceId, int limit = 20, CancellationToken cancellationToken = default);
    Task<Dictionary<string, BatteryReading>> GetLatestReadingsMapAsync(CancellationToken cancellationToken = default);
    Task ClearAllHistoryAsync(CancellationToken cancellationToken = default);
    Task<Dictionary<string, DeviceCustomization>> GetAllCustomizationsAsync(CancellationToken cancellationToken = default);
    Task SaveCustomizationAsync(DeviceCustomization customization, CancellationToken cancellationToken = default);
    Task PruneOldLogsAsync(int retainDays = 30, CancellationToken cancellationToken = default);
    Task ExportHistoryCsvAsync(string deviceId, string filePath, CancellationToken cancellationToken = default);
}

public interface ISettingsStore
{
    AppSettings Load();
    void Save(AppSettings settings);
}
