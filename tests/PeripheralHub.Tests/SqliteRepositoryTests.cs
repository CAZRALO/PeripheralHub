using PeripheralHub.Core.Models;
using PeripheralHub.Core.Storage;
using Xunit;

namespace PeripheralHub.Tests;

public class SqliteRepositoryTests : IDisposable
{
    private readonly string _tempDir;
    private readonly SqliteBatteryHistoryRepository _repo;

    public SqliteRepositoryTests()
    {
        _tempDir = Path.Combine(Path.GetTempPath(), "PeripheralHubTests_" + Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(_tempDir);
        _repo = new SqliteBatteryHistoryRepository(Path.Combine(_tempDir, "test_history.db"));
    }

    [Fact]
    public async Task RecordsDeduplicatedReadings_ChargeSessions_AndCustomizations()
    {
        await _repo.InitializeAsync();
        DateTimeOffset t0 = DateTimeOffset.UtcNow.AddHours(-2);

        var d1 = new PeripheralDevice
        {
            Id = "hid:046D:C547:1",
            NativeName = "G PRO X",
            Kind = DeviceKind.Mouse,
            Transport = ConnectionTransport.Dongle24GHz,
            BatteryPercent = 50,
            ChargingState = ChargingState.Discharging,
            IsConnected = true,
            IsPaired = true,
            ProviderName = "Logitech HID++",
            LastUpdatedUtc = t0
        };

        // Record same reading twice within 15 min -> should deduplicate to 1 row
        await _repo.RecordReadingAsync(d1);
        await _repo.RecordReadingAsync(new PeripheralDevice
        {
            Id = d1.Id,
            NativeName = d1.NativeName,
            Kind = d1.Kind,
            Transport = d1.Transport,
            BatteryPercent = 50,
            ChargingState = ChargingState.Discharging,
            IsConnected = true,
            IsPaired = true,
            ProviderName = d1.ProviderName,
            LastUpdatedUtc = t0.AddMinutes(5)
        });

        // Transition to Charging -> starts charge session
        await _repo.RecordReadingAsync(new PeripheralDevice
        {
            Id = d1.Id,
            NativeName = d1.NativeName,
            Kind = d1.Kind,
            Transport = d1.Transport,
            BatteryPercent = 55,
            ChargingState = ChargingState.Charging,
            IsConnected = true,
            IsPaired = true,
            ProviderName = d1.ProviderName,
            LastUpdatedUtc = t0.AddMinutes(20)
        });

        // Transition back to Discharging -> closes charge session
        await _repo.RecordReadingAsync(new PeripheralDevice
        {
            Id = d1.Id,
            NativeName = d1.NativeName,
            Kind = d1.Kind,
            Transport = d1.Transport,
            BatteryPercent = 95,
            ChargingState = ChargingState.Discharging,
            IsConnected = true,
            IsPaired = true,
            ProviderName = d1.ProviderName,
            LastUpdatedUtc = t0.AddMinutes(60)
        });

        var history = await _repo.GetHistoryAsync(d1.Id, TimeSpan.FromDays(1));
        Assert.Equal(3, history.Count);

        var sessions = await _repo.GetChargeSessionsAsync(d1.Id);
        Assert.Single(sessions);
        Assert.Equal(55, sessions[0].StartPercent);
        Assert.Equal(95, sessions[0].EndPercent);
        Assert.NotNull(sessions[0].EndedUtc);

        await _repo.SaveCustomizationAsync(new DeviceCustomization
        {
            DeviceId = d1.Id,
            CustomName = "My Superlight",
            CustomKind = DeviceKind.Mouse,
            IsPinned = true
        });

        var custs = await _repo.GetAllCustomizationsAsync();
        Assert.Equal("My Superlight", custs[d1.Id].CustomName);
        Assert.True(custs[d1.Id].IsPinned);

        string csvPath = Path.Combine(_tempDir, "export.csv");
        await _repo.ExportHistoryCsvAsync(d1.Id, csvPath);
        string csv = await File.ReadAllTextAsync(csvPath);
        Assert.Contains("BatteryPercent", csv);
        Assert.Contains("95", csv);

        var latestMap = await _repo.GetLatestReadingsMapAsync();
        Assert.True(latestMap.TryGetValue(d1.Id, out var latest));
        Assert.Equal(95, latest.BatteryPercent);

        await _repo.ClearAllHistoryAsync();
        Assert.Empty(await _repo.GetHistoryAsync(d1.Id, TimeSpan.FromDays(1)));
        Assert.Empty(await _repo.GetChargeSessionsAsync(d1.Id));
        var custAfterClear = await _repo.GetAllCustomizationsAsync();
        Assert.Equal("My Superlight", custAfterClear[d1.Id].CustomName);
    }

    public void Dispose()
    {
        try { Directory.Delete(_tempDir, recursive: true); } catch { }
    }
}
