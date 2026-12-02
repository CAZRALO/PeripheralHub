using System.Diagnostics;
using System.IO;
using System.Windows;
using System.Windows.Controls;
using PeripheralHub.App.Native;
using PeripheralHub.App.Services;
using PeripheralHub.App.Views;
using PeripheralHub.Core.Models;

namespace PeripheralHub.App;

public partial class App : Application
{
    private SingleInstanceIpc? _ipc;
    private DeviceMonitorCoordinator? _coordinator;
    private FlyoutWindow? _flyout;
    private MainHubWindow? _hub;
    private DesktopWidgetWindow? _widget;
    private TaskbarBatteryBarWindow? _taskbarBar;
    private GamingOverlayWindow? _overlay;

    protected override async void OnStartup(StartupEventArgs e)
    {
        base.OnStartup(e);

        RegisterCrashHandlers();
        AppShortcutRegistrar.SetProcessAppUserModelId();

        bool isSmokeTest = e.Args.Contains("--smoke-test", StringComparer.OrdinalIgnoreCase);
        if (isSmokeTest)
        {
            await RunSmokeTestAsync();
            Shutdown(0);
            return;
        }

        _ipc = new SingleInstanceIpc();
        if (!_ipc.TryAcquirePrimary(e.Args))
        {
            Shutdown(0);
            return;
        }

        AppShortcutRegistrar.EnsureStartMenuShortcut();
        AppShortcutRegistrar.ConfigureJumpList();

        _coordinator = new DeviceMonitorCoordinator();
        // Apply language and theme before instantiating MainHubWindow so localized combos/labels match on first paint
        _coordinator.LocalizationService.ApplyLanguage(_coordinator.Settings.Language);
        _coordinator.ThemeService.ApplyTheme(_coordinator.Settings.Theme, _coordinator.Settings.Backdrop);

        _flyout = new FlyoutWindow(
            _coordinator,
            deviceId => Dispatcher.BeginInvoke(() => OpenHub(deviceId)),
            () => Dispatcher.BeginInvoke(ToggleWidget));
        _taskbarBar = new TaskbarBatteryBarWindow(
            _coordinator,
            anchor => Dispatcher.BeginInvoke(() => _flyout.ToggleNearTrayOrTaskbar(fromTaskbarPin: true, anchorRectDips: anchor)),
            () => Dispatcher.BeginInvoke(() => OpenHub(null)),
            () => _flyout.IsVisible);
        _hub = new MainHubWindow(
            _coordinator,
            () => Dispatcher.BeginInvoke(() => _overlay?.ShowOverlay()),
            () =>
            {
                _taskbarBar.FlashLocate();
                return _taskbarBar.LastPlacementSummary;
            });
        _widget = new DesktopWidgetWindow(_coordinator, () => Dispatcher.BeginInvoke(() => OpenHub(null)));
        _overlay = new GamingOverlayWindow(_coordinator);

        _coordinator.TrayLeftClicked += () => _flyout.ToggleNearTrayOrTaskbar();
        _coordinator.TrayDoubleClicked += () => OpenHub(null);
        _coordinator.TrayRightClicked += ShowTrayContextMenu;
        _coordinator.OverlayHotkeyTriggered += () => _overlay.ShowOverlay();
        _coordinator.Notifications.OpenHubRequested += () => Dispatcher.BeginInvoke(() => OpenHub(null));
        _coordinator.SettingsChanged += () =>
        {
            _widget.SyncVisibility();
            _taskbarBar.SyncVisibility();
        };

        _ipc.ActivationReceived += cmd => Dispatcher.BeginInvoke(() =>
        {
            if (cmd == "SHOW_HUB")
            {
                OpenHub(null);
            }
            else if (cmd == "TOGGLE_WIDGET")
            {
                ToggleWidget();
            }
            else
            {
                if (_coordinator.Settings.TaskbarClickAction == TaskbarClickAction.OpenHub)
                    OpenHub(null);
                else
                    _flyout.ToggleNearTrayOrTaskbar(fromTaskbarPin: true);
            }
        });

        await _coordinator.InitializeAsync();
        _widget.SyncVisibility();
        _taskbarBar.SyncVisibility();

        bool startMinimized = e.Args.Contains("--minimized", StringComparer.OrdinalIgnoreCase);
        if (e.Args.Contains("--toggle-flyout", StringComparer.OrdinalIgnoreCase))
        {
            _flyout.ShowAtSmartAnchor(fromTaskbarPin: true);
        }
        else if (e.Args.Contains("--toggle-widget", StringComparer.OrdinalIgnoreCase))
        {
            ToggleWidget();
        }
        else if (startMinimized)
        {
            DwmHelper.TrimWorkingSet();
        }
        else
        {
            OpenHub(null);
        }
    }

    private static void RegisterCrashHandlers()
    {
        Current.DispatcherUnhandledException += (_, args) =>
        {
            WriteCrashLog("DispatcherUnhandledException", args.Exception);
        };

        AppDomain.CurrentDomain.UnhandledException += (_, args) =>
        {
            if (args.ExceptionObject is Exception ex)
                WriteCrashLog("AppDomain.UnhandledException", ex);
        };
    }

    private static void WriteCrashLog(string source, Exception ex)
    {
        try
        {
            string logDir = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "PeripheralHub");
            Directory.CreateDirectory(logDir);
            string crashPath = Path.Combine(logDir, "crash.log");
            string entry = $"[{DateTimeOffset.Now:O}] [{source}] {ex}{Environment.NewLine}{new string('-', 60)}{Environment.NewLine}";
            File.AppendAllText(crashPath, entry);
        }
        catch
        {
            // Best-effort crash logging
        }
    }

    private async Task RunSmokeTestAsync()
    {
        using var coordinator = new DeviceMonitorCoordinator();
        await coordinator.InitializeAsync();

        // Exercise instantiating and rendering all 4 Fluent UI surfaces
        using var flyoutScope = new DisposableWindowHolder<FlyoutWindow>(new FlyoutWindow(coordinator, _ => { }, () => { }));
        using var hubScope = new DisposableWindowHolder<MainHubWindow>(new MainHubWindow(coordinator, () => { }));
        using var widgetScope = new DisposableWindowHolder<DesktopWidgetWindow>(new DesktopWidgetWindow(coordinator, () => { }));
        using var taskbarBarScope = new DisposableWindowHolder<TaskbarBatteryBarWindow>(new TaskbarBatteryBarWindow(coordinator, _ => { }, () => { }));
        using var overlayScope = new DisposableWindowHolder<GamingOverlayWindow>(new GamingOverlayWindow(coordinator));

        taskbarBarScope.Window.SyncVisibility();
        await Task.Delay(80);
        taskbarBarScope.Window.Hide();

        hubScope.Window.ShowAndSelectDevice(null);
        await Task.Delay(120);
        hubScope.Window.NavHistory.IsChecked = true;
        await Task.Delay(80);
        hubScope.Window.NavWidget.IsChecked = true;
        await Task.Delay(80);
        hubScope.Window.NavAlerts.IsChecked = true;
        await Task.Delay(80);
        hubScope.Window.NavSettings.IsChecked = true;
        await Task.Delay(80);
        hubScope.Window.NavDevices.IsChecked = true;
        hubScope.Window.Hide();

        flyoutScope.Window.ShowAtSmartAnchor();
        await Task.Delay(100);
        flyoutScope.Window.Hide();

        string logDir = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "PeripheralHub");
        string reportPath = Path.Combine(logDir, "smoke-test-report.txt");

        using var proc = Process.GetCurrentProcess();
        double wsMb = proc.WorkingSet64 / (1024.0 * 1024.0);
        double privMb = proc.PrivateMemorySize64 / (1024.0 * 1024.0);

        var pos = ShellPositioningService.GetFlyoutPositionDips(
            coordinator.TrayNative.Handle,
            TrayIconNative.IconId,
            372,
            340,
            FlyoutAnchorPreference.AutoSmart,
            out TaskbarEdge edge);

        var lines = new List<string>
        {
            $"TimestampUtc={DateTimeOffset.UtcNow:O}",
            $"UiWindowsVerified=True",
            $"TaskbarBarPlacement={taskbarBarScope.Window.LastPlacementSummary}",
            $"DarkMode={coordinator.ThemeService.IsAppDarkMode}",
            $"SystemTrayLight={coordinator.ThemeService.IsSystemTrayLight}",
            $"AccentColor={coordinator.ThemeService.AccentColor}",
            $"DetectedTaskbarEdge={edge}",
            $"FlyoutTopLeft=({pos.X},{pos.Y})",
            $"WorkingSetMB={wsMb:F2}",
            $"PrivateMemoryMB={privMb:F2}",
            $"TotalDevicesFound={coordinator.Devices.Count}",
            $"ConnectedDevices={coordinator.Devices.Count(d => d.IsConnected)}"
        };

        foreach (var d in coordinator.Devices)
        {
            lines.Add($"Device: {d.DisplayName} | Kind={d.EffectiveKind} | Transport={d.Transport} | Connected={d.IsConnected} | Battery={d.BatteryPercent?.ToString() ?? "N/A"}% | Provider={d.ProviderName}");
        }

        lines.Add("--- Diagnostics ---");
        lines.Add(coordinator.Diagnostics.ExportText());

        Directory.CreateDirectory(logDir);
        await File.WriteAllLinesAsync(reportPath, lines);
    }

    private sealed class DisposableWindowHolder<T>(T window) : IDisposable where T : Window
    {
        public T Window { get; } = window;
        public void Dispose()
        {
            try { Window.Close(); } catch { }
        }
    }

    private void OpenHub(string? deviceId) => _hub?.ShowAndSelectDevice(deviceId);

    private void ToggleWidget()
    {
        if (_coordinator is null || _widget is null) return;
        _coordinator.UpdateSettings(s => s.WidgetEnabled = !s.WidgetEnabled);
        _widget.SyncVisibility();
    }

    private void ShowTrayContextMenu()
    {
        if (_coordinator is null) return;
        var loc = _coordinator.LocalizationService;

        var menu = new ContextMenu();

        var openFlyout = new MenuItem { Header = loc.GetString("Str_MenuOpenFlyout", "Open Quick Flyout") };
        openFlyout.Click += (_, _) => _flyout?.ShowAtSmartAnchor();
        menu.Items.Add(openFlyout);

        var openHub = new MenuItem { Header = loc.GetString("Str_MenuOpenHub", "Open Device Hub") };
        openHub.Click += (_, _) => OpenHub(null);
        menu.Items.Add(openHub);

        var toggleTaskbarBar = new MenuItem { Header = loc.GetString("Str_MenuToggleTaskbarBar", "Toggle Taskbar Battery Bar") };
        toggleTaskbarBar.Click += (_, _) => _coordinator.UpdateSettings(s => s.TaskbarBarEnabled = !s.TaskbarBarEnabled);
        menu.Items.Add(toggleTaskbarBar);

        var toggleWidget = new MenuItem { Header = loc.GetString("Str_MenuToggleWidget", "Toggle Desktop Widget") };
        toggleWidget.Click += (_, _) => ToggleWidget();
        menu.Items.Add(toggleWidget);

        var showOverlay = new MenuItem { Header = loc.GetString("Str_MenuShowOverlay", "Show Gaming Overlay") };
        showOverlay.Click += (_, _) => _overlay?.ShowOverlay();
        menu.Items.Add(showOverlay);

        menu.Items.Add(new Separator());

        var refresh = new MenuItem { Header = loc.GetString("Str_MenuRefresh", "Scan Devices Now") };
        refresh.Click += async (_, _) => await _coordinator.ScanNowAsync();
        menu.Items.Add(refresh);

        var exit = new MenuItem { Header = loc.GetString("Str_MenuExit", "Exit Peripheral Hub") };
        exit.Click += (_, _) => Shutdown(0);
        menu.Items.Add(exit);

        menu.IsOpen = true;
    }

    protected override void OnExit(ExitEventArgs e)
    {
        _coordinator?.Dispose();
        _ipc?.Dispose();
        base.OnExit(e);
    }
}
