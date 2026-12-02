using System.Runtime.InteropServices;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Interop;
using System.Windows.Media;
using System.Windows.Threading;
using PeripheralHub.App.Converters;
using PeripheralHub.App.Native;
using PeripheralHub.App.Services;
using PeripheralHub.Core.Models;
using PeripheralHub.Core.Protocols;

namespace PeripheralHub.App.Views;

/// <summary>
/// Ultra-slim live battery pill docked directly on the Windows 11 Taskbar (or above its inner edge,
/// or freely dragged onto Seelen UI FancyToolbar / Windhawk custom bars) with active Z-order enforcement.
/// </summary>
public partial class TaskbarBatteryBarWindow : Window
{
    private const uint EVENT_SYSTEM_FOREGROUND = 0x0003;
    private const uint WINEVENT_OUTOFCONTEXT = 0x0000;

    private delegate void WinEventDelegate(
        IntPtr hWinEventHook, uint eventType, IntPtr hwnd, int idObject, int idChild, uint dwEventThread, uint dwmsEventTime);

    [DllImport("user32.dll")]
    private static extern IntPtr SetWinEventHook(
        uint eventMin, uint eventMax, IntPtr hmodWinEventProc, WinEventDelegate lpfnWinEventProc,
        uint idProcess, uint idThread, uint dwFlags);

    [DllImport("user32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool UnhookWinEvent(IntPtr hWinEventHook);

    private readonly DeviceMonitorCoordinator _coordinator;
    private readonly Action<ScreenRect?> _toggleFlyoutAction;
    private readonly Action _openHubAction;
    private readonly Func<bool>? _isFlyoutVisible;
    private readonly DispatcherTimer _watchdogTimer;
    private readonly WinEventDelegate _winEventDelegate;
    private IntPtr _fgHook;

    private Point _dragStartScreen;
    private int _nudgeStartOffsetX;
    private bool _mouseDown;
    private bool _didDrag;
    private bool _isHovered;
    private bool _isFlashing;
    private string _lastRenderSignature = string.Empty;

    private static readonly SolidColorBrush DarkTextBrush = CreateFrozenBrush(Color.FromRgb(20, 20, 24));
    private static readonly SolidColorBrush LightTextBrush = CreateFrozenBrush(Colors.White);
    private static readonly SolidColorBrush DarkSubtleBrush = CreateFrozenBrush(Color.FromArgb(210, 20, 20, 24));
    private static readonly SolidColorBrush LightSubtleBrush = CreateFrozenBrush(Color.FromArgb(228, 255, 255, 255));
    private static readonly SolidColorBrush DarkDividerBrush = CreateFrozenBrush(Color.FromArgb(46, 0, 0, 0));
    private static readonly SolidColorBrush LightDividerBrush = CreateFrozenBrush(Color.FromArgb(56, 255, 255, 255));
    private static readonly SolidColorBrush DarkTrackBrush = CreateFrozenBrush(Color.FromArgb(38, 0, 0, 0));
    private static readonly SolidColorBrush LightTrackBrush = CreateFrozenBrush(Color.FromArgb(52, 255, 255, 255));
    private static readonly SolidColorBrush OnlineDotBrush = CreateFrozenBrush(Color.FromRgb(34, 197, 94));

    private static SolidColorBrush CreateFrozenBrush(Color c)
    {
        var b = new SolidColorBrush(c);
        b.Freeze();
        return b;
    }

    public string LastPlacementSummary { get; private set; } = string.Empty;

    internal TaskbarBatteryBarWindow(
        DeviceMonitorCoordinator coordinator,
        Action<ScreenRect?> toggleFlyoutAction,
        Action openHubAction,
        Func<bool>? isFlyoutVisible = null)
    {
        _coordinator = coordinator;
        _toggleFlyoutAction = toggleFlyoutAction;
        _openHubAction = openHubAction;
        _isFlyoutVisible = isFlyoutVisible;

        InitializeComponent();

        // Keep delegate alive on instance field so GC never collects callback passed to Win32
        _winEventDelegate = OnForegroundChanged;
        _watchdogTimer = new DispatcherTimer { Interval = TimeSpan.FromMilliseconds(1200) };
        _watchdogTimer.Tick += (_, _) => OnWatchdogTick();

        SizeChanged += (_, _) =>
        {
            if (IsLoaded) UpdatePosition();
        };

        SourceInitialized += (_, _) =>
        {
            DwmHelper.SetToolWindow(this, noActivate: true, clickThrough: false);
            DwmHelper.ForceTopmostOverTaskbar(this, force: true);
            if (_fgHook == IntPtr.Zero)
            {
                _fgHook = SetWinEventHook(
                    EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND,
                    IntPtr.Zero, _winEventDelegate, 0, 0, WINEVENT_OUTOFCONTEXT);
            }
        };

        Loaded += (_, _) =>
        {
            Rebuild();
            UpdatePosition();
            DwmHelper.ForceTopmostOverTaskbar(this, force: true);
        };

        Closed += (_, _) =>
        {
            _watchdogTimer.Stop();
            if (_fgHook != IntPtr.Zero)
            {
                UnhookWinEvent(_fgHook);
                _fgHook = IntPtr.Zero;
            }
        };

        _coordinator.DevicesUpdated += () =>
        {
            if (IsVisible) Rebuild();
        };
        _coordinator.SettingsChanged += SyncVisibility;

        SetupContextMenu();
    }

    private void OnForegroundChanged(IntPtr hWinEventHook, uint eventType, IntPtr hwnd, int idObject, int idChild, uint dwEventThread, uint dwmsEventTime)
    {
        if (!_coordinator.Settings.TaskbarBarEnabled) return;
        if (hwnd != IntPtr.Zero && DwmHelper.IsOwnProcessWindow(hwnd)) return;

        Dispatcher.BeginInvoke(() =>
        {
            if (!_coordinator.Settings.TaskbarBarEnabled || ShellPositioningService.IsFullscreenForegroundApp())
                return;
            if (_isFlyoutVisible?.Invoke() == true)
                return;
            if (!IsVisible) Show();
            DwmHelper.ForceTopmostOverTaskbar(this, force: true);
        });
    }

    public void SyncVisibility()
    {
        if (_coordinator.Settings.TaskbarBarEnabled && !ShellPositioningService.IsFullscreenForegroundApp())
        {
            if (!IsVisible) Show();
            DwmHelper.SetToolWindow(this, noActivate: true, clickThrough: false);
            Rebuild();
            UpdatePosition();
            DwmHelper.ForceTopmostOverTaskbar(this, force: true);
            if (!_watchdogTimer.IsEnabled) _watchdogTimer.Start();
        }
        else
        {
            if (!_coordinator.Settings.TaskbarBarEnabled)
                _watchdogTimer.Stop();
            else if (!_watchdogTimer.IsEnabled)
                _watchdogTimer.Start();

            if (IsVisible) Hide();
        }
    }

    public void FlashLocate()
    {
        _coordinator.UpdateSettings(s => s.TaskbarBarEnabled = true);
        if (!IsVisible) Show();
        Rebuild();
        UpdatePosition();
        DwmHelper.ForceTopmostOverTaskbar(this, force: true);

        _isFlashing = true;
        BarBorder.BorderThickness = new Thickness(2);
        BarBorder.SetResourceReference(Border.BorderBrushProperty, "AppAccentBrush");

        var timer = new DispatcherTimer { Interval = TimeSpan.FromMilliseconds(1600) };
        timer.Tick += (_, _) =>
        {
            timer.Stop();
            _isFlashing = false;
            BarBorder.BorderThickness = new Thickness(1);
            ApplyBarSurfaceStyle();
        };
        timer.Start();
    }

    private void OnWatchdogTick()
    {
        if (!_coordinator.Settings.TaskbarBarEnabled)
        {
            _watchdogTimer.Stop();
            if (IsVisible) Hide();
            return;
        }

        if (ShellPositioningService.IsFullscreenForegroundApp())
        {
            if (IsVisible) Hide();
            return;
        }

        if (!IsVisible)
        {
            Show();
            DwmHelper.SetToolWindow(this, noActivate: true, clickThrough: false);
            Rebuild();
        }

        var mode = ResolvePlacementMode(_coordinator.Settings);
        if (mode != TaskbarBarPlacementMode.FreeDrag)
        {
            UpdatePosition();
        }

        if (_isFlyoutVisible?.Invoke() != true)
        {
            DwmHelper.ForceTopmostOverTaskbar(this, force: false);
        }
    }

    private void UpdatePosition()
    {
        double w = ActualWidth > 10 ? ActualWidth : Math.Max(56, BarBorder.DesiredSize.Width + 2);

        var s = _coordinator.Settings;
        var mode = ResolvePlacementMode(s);
        IntPtr selfHwnd = new WindowInteropHelper(this).Handle;
        var info = ShellPositioningService.GetTaskbarBarPlacementInfo(
            w,
            Height,
            mode,
            s.TaskbarBarOffsetX,
            s.TaskbarBarCustomLeft,
            s.TaskbarBarCustomTop,
            selfHwnd);

        if (info.TaskbarAutoHidden && mode == TaskbarBarPlacementMode.OnTaskbar)
        {
            if (IsVisible) Hide();
            return;
        }
        else if (s.TaskbarBarEnabled && !IsVisible && !ShellPositioningService.IsFullscreenForegroundApp())
        {
            Show();
            DwmHelper.SetToolWindow(this, noActivate: true, clickThrough: false);
        }

        if (Math.Abs(Left - info.TopLeft.X) > 1.0) Left = info.TopLeft.X;
        if (Math.Abs(Top - info.TopLeft.Y) > 1.0) Top = info.TopLeft.Y;

        LastPlacementSummary = $"Mode={mode} · Pos=({info.TopLeft.X:F0},{info.TopLeft.Y:F0}) · W={w:F0} · Obstacles={info.OccupiedCount} · ShellTray={(info.ShellTrayVisible ? "Visible" : "Hidden/Custom")}";
    }

    private void ScheduleReposition() =>
        Dispatcher.BeginInvoke(DispatcherPriority.Loaded, UpdatePosition);

    private static TaskbarBarPlacementMode ResolvePlacementMode(AppSettings s)
    {
        if (!s.TaskbarBarAutoSnap && s.TaskbarBarPlacementMode == TaskbarBarPlacementMode.OnTaskbar)
            return TaskbarBarPlacementMode.FreeDrag;
        return s.TaskbarBarPlacementMode;
    }

    private void ApplyBarSurfaceStyle()
    {
        if (_isFlashing) return;
        var s = _coordinator.Settings;
        bool darkText = s.TrayContrastMode switch
        {
            TrayContrastMode.DarkText => true,
            TrayContrastMode.LightText => false,
            _ => _coordinator.ThemeService.IsSystemTrayLight
        };

        if (s.TaskbarBarTransparentBg)
        {
            byte bgAlpha = _isHovered ? (byte)(darkText ? 185 : 190) : (byte)(darkText ? 135 : 145);
            byte borderAlpha = _isHovered ? (byte)110 : (byte)64;
            BarBorder.Background = new SolidColorBrush(darkText
                ? Color.FromArgb(bgAlpha, 246, 246, 248)
                : Color.FromArgb(bgAlpha, 32, 32, 36));
            BarBorder.BorderBrush = new SolidColorBrush(darkText
                ? Color.FromArgb(borderAlpha, 0, 0, 0)
                : Color.FromArgb(borderAlpha, 255, 255, 255));
        }
        else
        {
            BarBorder.SetResourceReference(Border.BackgroundProperty, "WidgetSurfaceBrush");
            BarBorder.SetResourceReference(Border.BorderBrushProperty, "CardBorderBrush");
        }
    }

    private void Rebuild()
    {
        var s = _coordinator.Settings;
        bool vi = _coordinator.LocalizationService.IsVietnamese;

        bool darkText = s.TrayContrastMode switch
        {
            TrayContrastMode.DarkText => true,
            TrayContrastMode.LightText => false,
            _ => _coordinator.ThemeService.IsSystemTrayLight
        };

        Brush textBrush = darkText ? DarkTextBrush : LightTextBrush;
        Brush subtleBrush = darkText ? DarkSubtleBrush : LightSubtleBrush;
        Brush dividerBrush = darkText ? DarkDividerBrush : LightDividerBrush;
        Brush trackBrush = darkText ? DarkTrackBrush : LightTrackBrush;

        ApplyBarSurfaceStyle();

        int maxDevices = Math.Clamp(s.TaskbarBarMaxDevices, 1, 5);
        var connected = _coordinator.Devices
            .Where(d => d.IsConnected && !d.IsHidden)
            .ToList();
        var withBattery = connected.Where(d => d.BatteryPercent.HasValue).ToList();
        var withoutBattery = (s.TaskbarBarShowConnectedWithoutBattery &&
                              (!s.TaskbarBarHideNoBatteryWhenBatteryPresent || withBattery.Count == 0))
            ? connected.Where(d => !d.BatteryPercent.HasValue)
            : Enumerable.Empty<PeripheralDevice>();

        var displayDevices = withBattery
            .Concat(withoutBattery)
            .Take(maxDevices)
            .ToList();

        TaskbarBarDisplayMode displayMode = s.TaskbarBarDisplayMode;
        if (!s.TaskbarBarShowDeviceName && displayMode == TaskbarBarDisplayMode.CompactNameAndPercent)
            displayMode = TaskbarBarDisplayMode.IconAndPercent;

        var sigBuilder = new System.Text.StringBuilder(128);
        sigBuilder.Append(vi ? 'V' : 'E')
                  .Append(darkText ? 'D' : 'L')
                  .Append((int)displayMode)
                  .Append(s.TaskbarBarShowMiniBar ? 'M' : 'N')
                  .Append(s.LowBatteryThreshold).Append(':').Append(s.CriticalBatteryThreshold).Append('|');
        foreach (var d in displayDevices)
        {
            sigBuilder.Append(d.Id).Append('=').Append(d.DisplayName).Append(':')
                      .Append((int)d.EffectiveKind).Append(':')
                      .Append(d.BatteryPercent?.ToString() ?? "NA").Append(':')
                      .Append((int)d.ChargingState).Append(':')
                      .Append(d.IsBatteryCached ? 'C' : 'R').Append(';');
        }
        int pairedCountForSig = displayDevices.Count == 0 ? _coordinator.Devices.Count(d => !d.IsHidden && d.IsPaired) : 0;
        sigBuilder.Append('#').Append(pairedCountForSig);

        string signature = sigBuilder.ToString();
        if (signature == _lastRenderSignature && ItemsHost.Children.Count > 0)
            return;
        _lastRenderSignature = signature;

        ItemsHost.Children.Clear();

        string clickHint = vi
            ? "Bấm trái: Mở Quick Flyout · Nhấp đúp: Mở Device Hub · Bấm phải: Tùy chọn\nGiữ Shift + kéo: Dịch trái/phải"
            : "Left-click: Quick Flyout · Double-click: Device Hub · Right-click: Options\nShift + Drag: Nudge horizontally";

        if (displayDevices.Count == 0)
        {
            int pairedCount = pairedCountForSig;
            ItemsHost.Children.Add(new TextBlock
            {
                Text = "\uE83F",
                FontFamily = (FontFamily)FindResource("FluentIconFont"),
                FontSize = 14,
                Foreground = textBrush,
                VerticalAlignment = VerticalAlignment.Center,
                Margin = new Thickness(0, 0, 6, 0)
            });
            ItemsHost.Children.Add(new TextBlock
            {
                Text = pairedCount > 0
                    ? (vi ? $"0/{pairedCount} thiết bị" : $"0/{pairedCount} devices")
                    : (vi ? "Chưa có thiết bị" : "No devices"),
                FontSize = 12,
                FontWeight = FontWeights.SemiBold,
                Foreground = subtleBrush,
                VerticalAlignment = VerticalAlignment.Center
            });
            BarBorder.ToolTip = pairedCount > 0
                ? (vi ? $"Đã ghép nối {pairedCount} thiết bị (đang ngoại tuyến)\n{clickHint}" : $"{pairedCount} paired device(s) offline\n{clickHint}")
                : (vi ? $"Chưa phát hiện thiết bị đang kết nối\n{clickHint}" : $"No active peripherals detected\n{clickHint}");
            BarBorder.InvalidateMeasure();
            InvalidateMeasure();
            ScheduleReposition();
            return;
        }

        var tipParts = new List<string>();
        int compactMaxChars = displayDevices.Count == 1 ? 10 : 7;

        for (int i = 0; i < displayDevices.Count; i++)
        {
            var dev = displayDevices[i];
            int low = dev.CustomLowThreshold ?? s.LowBatteryThreshold;
            int crit = dev.CustomCriticalThreshold ?? s.CriticalBatteryThreshold;

            if (i > 0)
            {
                ItemsHost.Children.Add(new Border
                {
                    Width = 1,
                    Height = 14,
                    Background = dividerBrush,
                    Margin = new Thickness(7, 0, 7, 0),
                    VerticalAlignment = VerticalAlignment.Center
                });
            }

            var chipStack = new StackPanel
            {
                VerticalAlignment = VerticalAlignment.Center,
                MinWidth = displayMode == TaskbarBarDisplayMode.IconOnlyBar ? 22 : 0
            };

            var row = new StackPanel
            {
                Orientation = Orientation.Horizontal,
                VerticalAlignment = VerticalAlignment.Center,
                HorizontalAlignment = displayMode == TaskbarBarDisplayMode.IconOnlyBar ? HorizontalAlignment.Center : HorizontalAlignment.Left
            };

            row.Children.Add(new TextBlock
            {
                Text = DeviceGlyphHelper.GetGlyph(dev.EffectiveKind),
                FontFamily = (FontFamily)FindResource("FluentIconFont"),
                FontSize = 12.5,
                Foreground = textBrush,
                VerticalAlignment = VerticalAlignment.Center,
                Margin = displayMode == TaskbarBarDisplayMode.IconOnlyBar ? new Thickness(0) : new Thickness(0, 0, 4, 0)
            });

            if (displayMode == TaskbarBarDisplayMode.CompactNameAndPercent && s.TaskbarBarShowDeviceName)
            {
                string compactName = DeviceNameFormatter.FormatCompactTaskbarName(dev.DisplayName, dev.EffectiveKind, compactMaxChars);
                row.Children.Add(new TextBlock
                {
                    Text = compactName,
                    FontSize = 11.5,
                    FontWeight = FontWeights.SemiBold,
                    Foreground = textBrush,
                    VerticalAlignment = VerticalAlignment.Center,
                    Margin = new Thickness(0, 0, 5, 0)
                });
            }

            Brush statusBrush = dev.BatteryPercent.HasValue
                ? DeviceGlyphHelper.GetBatteryBrush(dev.BatteryPercent, dev.ChargingState, low, crit)
                : OnlineDotBrush;

            string badgeText = dev.IsDualMode ? $"{dev.TransportBadge} · Dual-Mode" : dev.TransportBadge;
            if (dev.BatteryPercent is { } pct)
            {
                if (displayMode != TaskbarBarDisplayMode.IconOnlyBar)
                {
                    row.Children.Add(new TextBlock
                    {
                        Text = $"{pct}%{(dev.ChargingState == ChargingState.Charging ? "⚡" : "")}",
                        FontSize = 12,
                        FontWeight = FontWeights.Bold,
                        Foreground = statusBrush,
                        VerticalAlignment = VerticalAlignment.Center
                    });
                }

                string rem = dev.EstimatedRemaining is { } est ? $" · {DeviceGlyphHelper.FormatRemaining(est, vi)}" : string.Empty;
                string rateStr = dev.DrainRatePerHour is { } dr ? $" ({dr:F1}%/h)" : string.Empty;
                string mvStr = dev.VoltageMillivolts is { } mv ? $" · {mv}mV" : string.Empty;
                string cacheTag = dev.IsBatteryCached ? (vi ? " (gần nhất)" : " (cached)") : string.Empty;
                tipParts.Add($"{dev.DisplayName} [{badgeText}]: {pct}%{cacheTag}{mvStr}{rem}{rateStr}");
            }
            else
            {
                if (displayMode != TaskbarBarDisplayMode.IconOnlyBar)
                {
                    row.Children.Add(new Border
                    {
                        Width = 6,
                        Height = 6,
                        CornerRadius = new CornerRadius(3),
                        Background = statusBrush,
                        VerticalAlignment = VerticalAlignment.Center,
                        Margin = new Thickness(0, 0, 4, 0)
                    });
                    row.Children.Add(new TextBlock
                    {
                        Text = dev.TransportBadge,
                        FontSize = 11,
                        FontWeight = FontWeights.SemiBold,
                        Foreground = subtleBrush,
                        VerticalAlignment = VerticalAlignment.Center
                    });
                }

                string onlineWord = vi ? "Đang kết nối" : "Connected";
                tipParts.Add($"{dev.DisplayName} [{badgeText}]: {onlineWord}");
            }

            chipStack.Children.Add(row);

            if ((s.TaskbarBarShowMiniBar || displayMode == TaskbarBarDisplayMode.IconOnlyBar) && dev.BatteryPercent is { } barPct)
            {
                int fillWeight = Math.Clamp(barPct, 4, 100);
                int restWeight = Math.Max(0, 100 - fillWeight);

                var barGrid = new Grid
                {
                    Height = displayMode == TaskbarBarDisplayMode.IconOnlyBar ? 3.0 : 2.5,
                    Margin = new Thickness(0, 2, 0, 0)
                };
                barGrid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(fillWeight, GridUnitType.Star) });
                barGrid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(restWeight, GridUnitType.Star) });

                barGrid.Children.Add(new Border
                {
                    CornerRadius = new CornerRadius(1.5),
                    Background = trackBrush
                });
                Grid.SetColumnSpan(barGrid.Children[0], 2);

                var fillBorder = new Border
                {
                    CornerRadius = new CornerRadius(1.5),
                    Background = statusBrush
                };
                Grid.SetColumn(fillBorder, 0);
                barGrid.Children.Add(fillBorder);

                chipStack.Children.Add(barGrid);
            }

            ItemsHost.Children.Add(chipStack);
        }

        string tsFooter = _coordinator.LastScanUtc is { } lsu ? $" · {lsu.ToLocalTime():HH:mm:ss}" : string.Empty;
        BarBorder.ToolTip = string.Join("\n", tipParts) + $"\n{clickHint}{tsFooter}";
        BarBorder.InvalidateMeasure();
        InvalidateMeasure();
        ScheduleReposition();
    }

    private void SetupContextMenu()
    {
        var menu = new ContextMenu();
        BarBorder.ContextMenu = menu;
        BarBorder.ContextMenuOpening += (_, _) => PopulateContextMenu(menu);
        PopulateContextMenu(menu);
    }

    private void PopulateContextMenu(ContextMenu menu)
    {
        menu.Items.Clear();
        bool vi = _coordinator.LocalizationService.IsVietnamese;
        var s = _coordinator.Settings;
        var mode = ResolvePlacementMode(s);

        var flyoutItem = new MenuItem { Header = vi ? "Mở bảng Quick Flyout" : "Open Quick Flyout" };
        flyoutItem.Click += (_, _) => InvokeToggleFlyout();
        menu.Items.Add(flyoutItem);

        var hubItem = new MenuItem { Header = vi ? "Mở Device Hub" : "Open Device Hub" };
        hubItem.Click += (_, _) => _openHubAction();
        menu.Items.Add(hubItem);

        var scanItem = new MenuItem { Header = vi ? "Quét lại thiết bị ngay" : "Scan Devices Now" };
        scanItem.Click += async (_, _) => await _coordinator.ScanNowAsync();
        menu.Items.Add(scanItem);

        var btCandidates = _coordinator.Devices.Where(d => !d.IsHidden && d.CanToggleConnection).Take(8).ToList();
        if (btCandidates.Count > 0)
        {
            var btMenu = new MenuItem { Header = vi ? "Kết nối nhanh Bluetooth" : "Quick Connect Bluetooth" };
            foreach (var btDev in btCandidates)
            {
                var captured = btDev;
                var btItem = new MenuItem
                {
                    Header = captured.IsConnected && captured.BatteryPercent.HasValue
                        ? $"{captured.DisplayName} ({captured.BatteryPercent}%)"
                        : captured.DisplayName,
                    IsCheckable = true,
                    IsChecked = captured.IsConnected
                };
                btItem.Click += async (_, _) => await _coordinator.ToggleConnectionAsync(captured);
                btMenu.Items.Add(btItem);
            }
            menu.Items.Add(btMenu);
        }

        menu.Items.Add(new Separator());

        var dispMenu = new MenuItem { Header = vi ? "Kiểu hiển thị" : "Display Mode" };
        var dMode1 = new MenuItem
        {
            Header = vi ? "Tiêu chuẩn: Icon + Tên ngắn + %" : "Standard: Icon + Short Name + %",
            IsCheckable = true,
            IsChecked = s.TaskbarBarDisplayMode == TaskbarBarDisplayMode.CompactNameAndPercent
        };
        dMode1.Click += (_, _) => _coordinator.UpdateSettings(cfg =>
        {
            cfg.TaskbarBarDisplayMode = TaskbarBarDisplayMode.CompactNameAndPercent;
            cfg.TaskbarBarShowDeviceName = true;
        });
        dispMenu.Items.Add(dMode1);

        var dMode2 = new MenuItem
        {
            Header = vi ? "Gọn: Icon + %" : "Compact: Icon + %",
            IsCheckable = true,
            IsChecked = s.TaskbarBarDisplayMode == TaskbarBarDisplayMode.IconAndPercent
        };
        dMode2.Click += (_, _) => _coordinator.UpdateSettings(cfg =>
        {
            cfg.TaskbarBarDisplayMode = TaskbarBarDisplayMode.IconAndPercent;
            cfg.TaskbarBarShowDeviceName = false;
        });
        dispMenu.Items.Add(dMode2);

        var dMode3 = new MenuItem
        {
            Header = vi ? "Tối giản: Chỉ Icon + Thanh pin" : "Minimal: Icon + Mini Bar Only",
            IsCheckable = true,
            IsChecked = s.TaskbarBarDisplayMode == TaskbarBarDisplayMode.IconOnlyBar
        };
        dMode3.Click += (_, _) => _coordinator.UpdateSettings(cfg =>
        {
            cfg.TaskbarBarDisplayMode = TaskbarBarDisplayMode.IconOnlyBar;
            cfg.TaskbarBarShowDeviceName = false;
        });
        dispMenu.Items.Add(dMode3);
        menu.Items.Add(dispMenu);

        var onlyBatItem = new MenuItem
        {
            Header = vi ? "Chỉ hiện thiết bị có % pin" : "Only Show Devices with Battery %",
            IsCheckable = true,
            IsChecked = s.TaskbarBarHideNoBatteryWhenBatteryPresent
        };
        onlyBatItem.Click += (_, _) => _coordinator.UpdateSettings(cfg => cfg.TaskbarBarHideNoBatteryWhenBatteryPresent = !cfg.TaskbarBarHideNoBatteryWhenBatteryPresent);
        menu.Items.Add(onlyBatItem);

        var miniBarItem = new MenuItem
        {
            Header = vi ? "Hiện thanh pin mini" : "Show Mini Battery Bar",
            IsCheckable = true,
            IsChecked = s.TaskbarBarShowMiniBar
        };
        miniBarItem.Click += (_, _) => _coordinator.UpdateSettings(cfg => cfg.TaskbarBarShowMiniBar = !cfg.TaskbarBarShowMiniBar);
        menu.Items.Add(miniBarItem);

        var bgItem = new MenuItem
        {
            Header = vi ? "Nền trong suốt theo Taskbar" : "Transparent Background",
            IsCheckable = true,
            IsChecked = s.TaskbarBarTransparentBg
        };
        bgItem.Click += (_, _) => _coordinator.UpdateSettings(cfg => cfg.TaskbarBarTransparentBg = !cfg.TaskbarBarTransparentBg);
        menu.Items.Add(bgItem);

        menu.Items.Add(new Separator());

        var onBar = new MenuItem
        {
            Header = vi ? "Vị trí: Nằm trên Taskbar" : "Mode: On Taskbar",
            IsCheckable = true,
            IsChecked = mode == TaskbarBarPlacementMode.OnTaskbar
        };
        onBar.Click += (_, _) => _coordinator.UpdateSettings(cfg =>
        {
            cfg.TaskbarBarPlacementMode = TaskbarBarPlacementMode.OnTaskbar;
            cfg.TaskbarBarAutoSnap = true;
        });
        menu.Items.Add(onBar);

        var edgeBar = new MenuItem
        {
            Header = vi ? "Vị trí: Sát cạnh trên Taskbar" : "Mode: Above Taskbar Edge",
            IsCheckable = true,
            IsChecked = mode == TaskbarBarPlacementMode.AboveTaskbarEdge
        };
        edgeBar.Click += (_, _) => _coordinator.UpdateSettings(cfg =>
        {
            cfg.TaskbarBarPlacementMode = TaskbarBarPlacementMode.AboveTaskbarEdge;
            cfg.TaskbarBarAutoSnap = true;
        });
        menu.Items.Add(edgeBar);

        var freeDrag = new MenuItem
        {
            Header = vi ? "Vị trí: Kéo thả tự do (Seelen UI / Windhawk)" : "Mode: Free Drag (Seelen UI / Windhawk)",
            IsCheckable = true,
            IsChecked = mode == TaskbarBarPlacementMode.FreeDrag
        };
        freeDrag.Click += (_, _) => _coordinator.UpdateSettings(cfg =>
        {
            cfg.TaskbarBarPlacementMode = TaskbarBarPlacementMode.FreeDrag;
            cfg.TaskbarBarAutoSnap = false;
        });
        menu.Items.Add(freeDrag);

        menu.Items.Add(new Separator());

        var hideItem = new MenuItem { Header = vi ? "Ẩn khỏi Taskbar" : "Hide from Taskbar" };
        hideItem.Click += (_, _) => _coordinator.UpdateSettings(cfg => cfg.TaskbarBarEnabled = false);
        menu.Items.Add(hideItem);
    }

    private void InvokeToggleFlyout()
    {
        double w = Math.Max(ActualWidth, 80);
        double h = Math.Max(ActualHeight, Height);
        _toggleFlyoutAction(new ScreenRect(Left, Top, Left + w, Top + h));
    }

    private void OnMouseEnter(object sender, MouseEventArgs e)
    {
        _isHovered = true;
        ApplyBarSurfaceStyle();
    }

    private void OnMouseLeave(object sender, MouseEventArgs e)
    {
        _isHovered = false;
        _mouseDown = false;
        ApplyBarSurfaceStyle();
    }

    private void OnMouseLeftDown(object sender, MouseButtonEventArgs e)
    {
        if (e.ClickCount == 2)
        {
            _mouseDown = false;
            _didDrag = false;
            _openHubAction();
            e.Handled = true;
            return;
        }

        _mouseDown = true;
        _didDrag = false;
        _dragStartScreen = PointToScreen(e.GetPosition(this));
        _nudgeStartOffsetX = _coordinator.Settings.TaskbarBarOffsetX;
    }

    private void OnMouseMove(object sender, MouseEventArgs e)
    {
        if (!_mouseDown || e.LeftButton != MouseButtonState.Pressed) return;

        Point currentScreen = PointToScreen(e.GetPosition(this));
        double dxPx = currentScreen.X - _dragStartScreen.X;
        double dyPx = currentScreen.Y - _dragStartScreen.Y;
        if (Math.Abs(dxPx) <= 5 && Math.Abs(dyPx) <= 5)
            return;

        var mode = ResolvePlacementMode(_coordinator.Settings);
        if (mode == TaskbarBarPlacementMode.FreeDrag)
        {
            _didDrag = true;
            _mouseDown = false;
            try
            {
                DragMove();
                _coordinator.UpdateSettings(s =>
                {
                    s.TaskbarBarCustomLeft = Left;
                    s.TaskbarBarCustomTop = Top;
                });
            }
            catch { }
        }
        else if ((Keyboard.Modifiers & ModifierKeys.Shift) != 0)
        {
            _didDrag = true;
            double dpiScaleX = Math.Max(1.0, VisualTreeHelper.GetDpi(this).DpiScaleX);
            int deltaDips = (int)Math.Round(dxPx / dpiScaleX);
            _coordinator.Settings.TaskbarBarOffsetX = Math.Clamp(_nudgeStartOffsetX + deltaDips, -250, 250);
            UpdatePosition();
        }
    }

    private void OnMouseLeftUp(object sender, MouseButtonEventArgs e)
    {
        bool wasShiftNudge = _didDrag && ResolvePlacementMode(_coordinator.Settings) != TaskbarBarPlacementMode.FreeDrag;
        bool shouldToggle = _mouseDown && !_didDrag;
        _mouseDown = false;
        _didDrag = false;

        if (wasShiftNudge)
            _coordinator.SaveSettings();
        else if (shouldToggle)
            InvokeToggleFlyout();
    }
}
