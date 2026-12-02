using System.Windows.Threading;
using Microsoft.Win32;
using PeripheralHub.App.Native;
using PeripheralHub.Core.Interfaces;
using PeripheralHub.Core.Models;
using PeripheralHub.Core.Services;
using PeripheralHub.Core.Storage;
using PeripheralHub.Hardware.Providers;
using PeripheralHub.Hardware.Services;

namespace PeripheralHub.App.Services;

/// <summary>
/// Central application orchestrator linking Hardware providers, Aggregator, SQLite repository,
/// Battery Estimator, Smart Alerts, Tray Icon, Theme/Localization, and the 4 Fluent UI surfaces.
/// </summary>
internal sealed class DeviceMonitorCoordinator : IDisposable
{
    private readonly JsonSettingsStore _settingsStore;
    private readonly SqliteBatteryHistoryRepository _historyRepo;
    private readonly BatteryEstimatorService _estimator;
    private readonly DeviceAggregatorService _aggregator;
    private readonly AlertEvaluationService _alertEval;
    private readonly HardwareDiagnosticsService _diagnostics;
    private readonly HidTransport _hidTransport;
    private readonly Hid24GHzDongleProvider _hid24GHzProvider;
    private readonly List<IDeviceProvider> _providers;
    private readonly BluetoothConnectionService _btConnection;

    private readonly WindowsThemeService _themeService;
    private readonly LocalizationService _locService;
    private readonly TrayIconNative _trayNative;
    private readonly TrayIconService _trayService;
    private readonly NotificationService _notificationService;

    private readonly DispatcherTimer _pollTimer;
    private readonly DispatcherTimer _hotplugDebounceTimer;
    private readonly SemaphoreSlim _scanGate = new(1, 1);
    private readonly PowerModeChangedEventHandler _powerModeHandler;
    private readonly Dictionary<string, (int? Pct, ChargingState State, DateTimeOffset ComputedUtc, BatteryEstimateResult Estimate)> _estimateCache = new(StringComparer.OrdinalIgnoreCase);
    private int _scanCount;

    private AppSettings _settings;
    private IReadOnlyList<PeripheralDevice> _devices = Array.Empty<PeripheralDevice>();
    private DateTimeOffset? _lastScanUtc;
    private bool _isScanning;

    public AppSettings Settings => _settings;
    public IReadOnlyList<PeripheralDevice> Devices => _devices;
    public DateTimeOffset? LastScanUtc => _lastScanUtc;
    public bool IsScanning => _isScanning;
    public WindowsThemeService ThemeService => _themeService;
    public LocalizationService LocalizationService => _locService;
    public HardwareDiagnosticsService Diagnostics => _diagnostics;
    public SqliteBatteryHistoryRepository HistoryRepository => _historyRepo;
    public NotificationService Notifications => _notificationService;
    public TrayIconNative TrayNative => _trayNative;

    public event Action? DevicesUpdated;
    public event Action? ScanStateChanged;
    public event Action? SettingsChanged;
    public event Action? TrayLeftClicked;
    public event Action? TrayDoubleClicked;
    public event Action? TrayRightClicked;
    public event Action? OverlayHotkeyTriggered;

    public DeviceMonitorCoordinator()
    {
        _settingsStore = new JsonSettingsStore();
        _settings = _settingsStore.Load();

        _historyRepo = new SqliteBatteryHistoryRepository();
        _estimator = new BatteryEstimatorService();
        _aggregator = new DeviceAggregatorService();
        _alertEval = new AlertEvaluationService();
        _diagnostics = new HardwareDiagnosticsService();
        _hidTransport = new HidTransport();
        _btConnection = new BluetoothConnectionService(_diagnostics);

        _hid24GHzProvider = new Hid24GHzDongleProvider(_hidTransport, _diagnostics, () => _settings.Enable24GHzHidScan);
        _hid24GHzProvider.TelemetryUpdated += () => System.Windows.Application.Current?.Dispatcher.BeginInvoke(() =>
        {
            _hotplugDebounceTimer?.Stop();
            _hotplugDebounceTimer?.Start();
        });

        _providers =
        [
            _hid24GHzProvider,
            new GamepadBatteryProvider(_hidTransport, _diagnostics),
            new BleGattBatteryProvider(_diagnostics, () => _settings.EnableBleGattProbe),
            new BluetoothPnpBatteryProvider(_diagnostics),
            new DemoDeviceProvider(() => _settings.EnableDemoMode)
        ];

        _themeService = new WindowsThemeService();
        _locService = new LocalizationService();
        _trayNative = new TrayIconNative();
        _trayService = new TrayIconService(_trayNative);
        _notificationService = new NotificationService(_trayNative, _locService);

        _pollTimer = new DispatcherTimer
        {
            Interval = TimeSpan.FromSeconds(Math.Clamp(_settings.PollIntervalSeconds, 15, 300))
        };
        _pollTimer.Tick += async (_, _) => await ScanNowAsync();

        _hotplugDebounceTimer = new DispatcherTimer
        {
            Interval = TimeSpan.FromMilliseconds(900)
        };
        _hotplugDebounceTimer.Tick += async (_, _) =>
        {
            _hotplugDebounceTimer.Stop();
            await ScanNowAsync();
        };

        _trayNative.LeftClicked += () => System.Windows.Application.Current?.Dispatcher.BeginInvoke(() => TrayLeftClicked?.Invoke());
        _trayNative.DoubleClicked += () => System.Windows.Application.Current?.Dispatcher.BeginInvoke(() => TrayDoubleClicked?.Invoke());
        _trayNative.RightClicked += () => System.Windows.Application.Current?.Dispatcher.BeginInvoke(() => TrayRightClicked?.Invoke());
        _trayNative.OverlayHotkeyPressed += () => System.Windows.Application.Current?.Dispatcher.BeginInvoke(() => OverlayHotkeyTriggered?.Invoke());
        _trayNative.ThemeOrShellChanged += () => System.Windows.Application.Current?.Dispatcher.BeginInvoke(() =>
        {
            ShellPositioningService.InvalidateCache();
            _themeService.OnSystemSettingsChanged(_settings.Theme, _settings.Backdrop);
            RefreshTrayIconOnly();
        });
        _trayNative.DeviceTopologyChanged += () => System.Windows.Application.Current?.Dispatcher.BeginInvoke(() =>
        {
            _hotplugDebounceTimer.Stop();
            _hotplugDebounceTimer.Start();
        });

        _themeService.ThemeChanged += () =>
        {
            RefreshTrayIconOnly();
            SettingsChanged?.Invoke();
        };

        _notificationService.SnoozeRequested += async deviceId => await SnoozeDeviceAsync(deviceId);
        _notificationService.MuteRequested += async deviceId => await SetDeviceNotificationsAsync(deviceId, false);

        _powerModeHandler = (_, args) =>
        {
            if (args.Mode == PowerModes.Resume)
            {
                _hid24GHzProvider.ResetPassiveListeners();
                System.Windows.Application.Current?.Dispatcher.BeginInvoke(() =>
                {
                    _hotplugDebounceTimer.Stop();
                    _hotplugDebounceTimer.Start();
                });
            }
        };
        SystemEvents.PowerModeChanged += _powerModeHandler;
    }

    public async Task InitializeAsync()
    {
        await _historyRepo.InitializeAsync().ConfigureAwait(false);
        await _historyRepo.PruneOldLogsAsync(30).ConfigureAwait(false);

        await System.Windows.Application.Current.Dispatcher.InvokeAsync(() =>
        {
            _locService.ApplyLanguage(_settings.Language);
            _themeService.ApplyTheme(_settings.Theme, _settings.Backdrop);
            _trayNative.SetOverlayHotkey(_settings.OverlayEnabled, _settings.OverlayHotkeyModifiers, _settings.OverlayHotkeyVirtualKey);
            RefreshTrayIconOnly();
            _pollTimer.Start();
        });

        await ScanNowAsync().ConfigureAwait(false);
    }

    public async Task ScanNowAsync()
    {
        if (!await _scanGate.WaitAsync(0).ConfigureAwait(false))
            return;

        _isScanning = true;
        System.Windows.Application.Current?.Dispatcher.BeginInvoke(() => ScanStateChanged?.Invoke());

        try
        {
            var customizations = await _historyRepo.GetAllCustomizationsAsync().ConfigureAwait(false);
            var latestReadings = await _historyRepo.GetLatestReadingsMapAsync().ConfigureAwait(false);

            var tasks = _providers.Select(async p =>
            {
                try
                {
                    var items = await p.ScanAsync().ConfigureAwait(false);
                    return items.Select(d => (p.Priority, d)).ToList();
                }
                catch (Exception ex)
                {
                    _diagnostics.Log(p.Name, $"Scan error: {ex.Message}");
                    return new List<(int, PeripheralDevice)>();
                }
            });

            var results = await Task.WhenAll(tasks).ConfigureAwait(false);
            var allCandidates = results.SelectMany(x => x);

            var aggregated = _aggregator.Aggregate(allCandidates, customizations, _settings.PinnedDeviceId).ToList();

            // Hydrate last-known readings + 4-hour passive HID fallback + estimates
            for (int i = 0; i < aggregated.Count; i++)
            {
                var dev = aggregated[i];
                if (latestReadings.TryGetValue(dev.Id, out var latest))
                {
                    dev.LastKnownBatteryPercent = latest.BatteryPercent;
                    dev.LastKnownReadingUtc = latest.TimestampUtc;

                    if (dev.IsConnected && !dev.BatteryPercent.HasValue &&
                        dev.ProviderName == "2.4GHz Passive HID" &&
                        (DateTimeOffset.UtcNow - latest.TimestampUtc) <= TimeSpan.FromHours(4))
                    {
                        dev = dev.CloneWith(batteryPercent: latest.BatteryPercent, chargingState: latest.ChargingState);
                        dev.IsBatteryCached = true;
                        aggregated[i] = dev;
                    }
                }

                if (dev.IsConnected && dev.BatteryPercent.HasValue && !dev.IsDemo && !dev.IsBatteryCached)
                {
                    await _historyRepo.RecordReadingAsync(dev).ConfigureAwait(false);
                }

                if (!dev.IsDemo && dev.IsConnected && dev.BatteryPercent.HasValue)
                {
                    BatteryEstimateResult est;
                    DateTimeOffset nowUtc = DateTimeOffset.UtcNow;
                    if (_estimateCache.TryGetValue(dev.Id, out var cachedEst) &&
                        cachedEst.Pct == dev.BatteryPercent &&
                        cachedEst.State == dev.ChargingState &&
                        (nowUtc - cachedEst.ComputedUtc).TotalMinutes < 5)
                    {
                        est = cachedEst.Estimate;
                    }
                    else
                    {
                        var hist = await _historyRepo.GetHistoryAsync(dev.Id, TimeSpan.FromDays(7)).ConfigureAwait(false);
                        var sessions = await _historyRepo.GetChargeSessionsAsync(dev.Id, 10).ConfigureAwait(false);
                        est = _estimator.Estimate(hist, dev.BatteryPercent, dev.ChargingState, sessions);
                        _estimateCache[dev.Id] = (dev.BatteryPercent, dev.ChargingState, nowUtc, est);
                    }

                    dev.EstimatedRemaining = est.EstimatedRemaining;
                    dev.DrainRatePerHour = est.DrainRatePerHour;
                    dev.EstimateConfidence = est.Confidence;
                    dev.RechargeInsight = est.RechargeInsight;
                }
            }

            // Evaluate Smart Alerts (only on live, non-cached battery telemetry)
            var alerts = _alertEval.Evaluate(aggregated.Where(d => !d.IsBatteryCached), _settings);
            foreach (var alert in alerts)
            {
                _notificationService.SendBatteryAlert(alert, _settings.SnoozeMinutes, _settings.RespectQuietHours);
            }

            _devices = aggregated;
            _lastScanUtc = DateTimeOffset.UtcNow;
            _scanCount++;
        }
        finally
        {
            _isScanning = false;
            _scanGate.Release();
            System.Windows.Application.Current?.Dispatcher.BeginInvoke(() =>
            {
                RefreshTrayIconOnly();
                ScanStateChanged?.Invoke();
                NotifyDevicesUpdated();
                if (_scanCount == 1 || _scanCount % 10 == 0)
                {
                    bool anyWindowVisible = System.Windows.Application.Current?.Windows
                        .OfType<System.Windows.Window>()
                        .Any(w => w.ShowInTaskbar && w.IsVisible) ?? false;
                    if (!anyWindowVisible) DwmHelper.TrimWorkingSet();
                }
            });
        }
    }

    public PeripheralDevice? GetTrayTargetDevice()
    {
        var visibleConnected = _devices.Where(d => d.IsConnected && !d.IsHidden && d.BatteryPercent.HasValue).ToList();
        if (visibleConnected.Count == 0)
            return _devices.FirstOrDefault(d => d.IsConnected && !d.IsHidden);

        if (_settings.TrayTargetMode == TrayTargetMode.PinnedDevice && !string.IsNullOrWhiteSpace(_settings.PinnedDeviceId))
        {
            var pinned = visibleConnected.FirstOrDefault(d => string.Equals(d.Id, _settings.PinnedDeviceId, StringComparison.OrdinalIgnoreCase));
            if (pinned is not null) return pinned;
        }

        return visibleConnected.OrderBy(d => d.BatteryPercent!.Value).First();
    }

    public void RefreshTrayIconOnly()
    {
        var target = GetTrayTargetDevice();
        var connected = _devices.Where(d => d.IsConnected && !d.IsHidden).ToList();
        _trayService.UpdateTray(
            target,
            connected,
            _settings.TrayIconStyle,
            _settings.TrayContrastMode,
            _themeService.IsSystemTrayLight,
            _settings.LowBatteryThreshold,
            _settings.CriticalBatteryThreshold,
            _locService.IsVietnamese);
    }

    public async Task<ConnectionToggleResult> ToggleConnectionAsync(PeripheralDevice device)
    {
        bool targetConnect = !device.IsConnected;
        var result = await _btConnection.SetConnectedAsync(device, targetConnect).ConfigureAwait(false);
        if (result.Success)
        {
            await Task.Delay(700).ConfigureAwait(false);
            await ScanNowAsync().ConfigureAwait(false);
        }
        return result;
    }

    public async Task PinDeviceToTrayAsync(string deviceId)
    {
        bool unpin = string.Equals(_settings.PinnedDeviceId, deviceId, StringComparison.OrdinalIgnoreCase) &&
                     _settings.TrayTargetMode == TrayTargetMode.PinnedDevice;

        if (unpin)
        {
            _settings.PinnedDeviceId = null;
            _settings.TrayTargetMode = TrayTargetMode.LowestBattery;
        }
        else
        {
            _settings.PinnedDeviceId = deviceId;
            _settings.TrayTargetMode = TrayTargetMode.PinnedDevice;
        }

        var map = await _historyRepo.GetAllCustomizationsAsync().ConfigureAwait(false);
        foreach (var existing in map.Values.Where(c => c.IsPinned))
        {
            existing.IsPinned = false;
            await _historyRepo.SaveCustomizationAsync(existing).ConfigureAwait(false);
        }

        if (!unpin)
        {
            var cust = map.TryGetValue(deviceId, out var c) ? c : new DeviceCustomization { DeviceId = deviceId };
            cust.IsPinned = true;
            await _historyRepo.SaveCustomizationAsync(cust).ConfigureAwait(false);
        }

        SaveSettings();
        await ScanNowAsync().ConfigureAwait(false);
    }

    public async Task SaveDeviceCustomizationAsync(
        string deviceId,
        string? customName,
        DeviceKind? customKind,
        bool? isHidden = null,
        bool? notificationsEnabled = null,
        int? customLow = null,
        int? customCritical = null,
        bool clearCustomThresholds = false)
    {
        var map = await _historyRepo.GetAllCustomizationsAsync().ConfigureAwait(false);
        var cust = map.TryGetValue(deviceId, out var existing)
            ? existing
            : new DeviceCustomization { DeviceId = deviceId };

        cust.CustomName = string.IsNullOrWhiteSpace(customName) ? null : customName.Trim();
        cust.CustomKind = customKind;
        if (isHidden.HasValue) cust.IsHidden = isHidden.Value;
        if (notificationsEnabled.HasValue) cust.NotificationsEnabled = notificationsEnabled.Value;
        if (clearCustomThresholds)
        {
            cust.CustomLowThreshold = null;
            cust.CustomCriticalThreshold = null;
        }
        else
        {
            if (customLow.HasValue) cust.CustomLowThreshold = customLow.Value;
            if (customCritical.HasValue) cust.CustomCriticalThreshold = customCritical.Value;
        }

        await _historyRepo.SaveCustomizationAsync(cust).ConfigureAwait(false);
        await ScanNowAsync().ConfigureAwait(false);
    }

    public async Task SnoozeDeviceAsync(string deviceId)
    {
        var map = await _historyRepo.GetAllCustomizationsAsync().ConfigureAwait(false);
        var cust = map.TryGetValue(deviceId, out var existing)
            ? existing
            : new DeviceCustomization { DeviceId = deviceId };

        cust.SnoozeUntilUtc = DateTimeOffset.UtcNow.AddMinutes(_settings.SnoozeMinutes);
        await _historyRepo.SaveCustomizationAsync(cust).ConfigureAwait(false);
        _alertEval.ClearDeviceState(deviceId);
        await ScanNowAsync().ConfigureAwait(false);
    }

    public async Task ClearSnoozeAsync(string deviceId)
    {
        var map = await _historyRepo.GetAllCustomizationsAsync().ConfigureAwait(false);
        if (!map.TryGetValue(deviceId, out var existing)) return;
        existing.SnoozeUntilUtc = null;
        await _historyRepo.SaveCustomizationAsync(existing).ConfigureAwait(false);
        _alertEval.ClearDeviceState(deviceId);
        await ScanNowAsync().ConfigureAwait(false);
    }

    public async Task SetDeviceNotificationsAsync(string deviceId, bool enabled)
    {
        var map = await _historyRepo.GetAllCustomizationsAsync().ConfigureAwait(false);
        var cust = map.TryGetValue(deviceId, out var existing)
            ? existing
            : new DeviceCustomization { DeviceId = deviceId };
        cust.NotificationsEnabled = enabled;
        await _historyRepo.SaveCustomizationAsync(cust).ConfigureAwait(false);
        await ScanNowAsync().ConfigureAwait(false);
    }

    public void UpdateSettings(Action<AppSettings> mutator, bool rescan = false)
    {
        mutator(_settings);
        SaveSettings();

        _pollTimer.Interval = TimeSpan.FromSeconds(Math.Clamp(_settings.PollIntervalSeconds, 15, 300));
        _locService.ApplyLanguage(_settings.Language);
        _themeService.ApplyTheme(_settings.Theme, _settings.Backdrop);
        _trayNative.SetOverlayHotkey(_settings.OverlayEnabled, _settings.OverlayHotkeyModifiers, _settings.OverlayHotkeyVirtualKey);
        AppShortcutRegistrar.SetLaunchAtStartup(_settings.LaunchAtStartup);

        RefreshTrayIconOnly();
        SettingsChanged?.Invoke();

        if (rescan)
        {
            _ = ScanNowAsync();
        }
    }

    public void SaveSettings() => _settingsStore.Save(_settings);

    public async Task ClearBatteryHistoryAsync()
    {
        _estimateCache.Clear();
        await _historyRepo.ClearAllHistoryAsync().ConfigureAwait(false);
        await ScanNowAsync().ConfigureAwait(false);
    }

    public void ResetSettingsToDefaults()
    {
        _settings = new AppSettings();
        SaveSettings();

        _pollTimer.Interval = TimeSpan.FromSeconds(Math.Clamp(_settings.PollIntervalSeconds, 15, 300));
        _locService.ApplyLanguage(_settings.Language);
        _themeService.ApplyTheme(_settings.Theme, _settings.Backdrop);
        _trayNative.SetOverlayHotkey(_settings.OverlayEnabled, _settings.OverlayHotkeyModifiers, _settings.OverlayHotkeyVirtualKey);
        AppShortcutRegistrar.SetLaunchAtStartup(_settings.LaunchAtStartup);

        RefreshTrayIconOnly();
        SettingsChanged?.Invoke();
        _ = ScanNowAsync();
    }

    private void NotifyDevicesUpdated() =>
        System.Windows.Application.Current?.Dispatcher.BeginInvoke(() => DevicesUpdated?.Invoke());

    public void Dispose()
    {
        SystemEvents.PowerModeChanged -= _powerModeHandler;
        _pollTimer.Stop();
        _hotplugDebounceTimer.Stop();
        _hid24GHzProvider.Dispose();
        _trayService.Dispose();
        _trayNative.Dispose();
        _scanGate.Dispose();
    }
}
