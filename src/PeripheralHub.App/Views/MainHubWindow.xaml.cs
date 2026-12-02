using System.Diagnostics;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Media;
using System.Windows.Media.Animation;
using System.Windows.Shell;
using Microsoft.Win32;
using PeripheralHub.App.Controls;
using PeripheralHub.App.Converters;
using PeripheralHub.App.Native;
using PeripheralHub.App.Services;
using PeripheralHub.Core.Models;

namespace PeripheralHub.App.Views;

public partial class MainHubWindow : Window
{
    private readonly DeviceMonitorCoordinator _coordinator;
    private readonly Action _testOverlayAction;
    private readonly Func<string> _locateTaskbarBarAction;
    private bool _loadingUi = true;
    private string? _pendingUpdateUrl;

    private sealed record ComboOpt<T>(T Value, string Label);

    internal MainHubWindow(
        DeviceMonitorCoordinator coordinator,
        Action testOverlayAction,
        Func<string>? locateTaskbarBarAction = null)
    {
        _coordinator = coordinator;
        _testOverlayAction = testOverlayAction;
        _locateTaskbarBarAction = locateTaskbarBarAction ?? (() => string.Empty);
        _loadingUi = true;

        InitializeComponent();

        SourceInitialized += (_, _) =>
        {
            DwmHelper.ApplyFluentBackdrop(this, _coordinator.ThemeService.IsAppDarkMode, _coordinator.Settings.Backdrop, isTransientFlyout: false);
        };

        Closing += (_, e) =>
        {
            // Close to system tray instead of terminating app
            e.Cancel = true;
            Hide();
            DwmHelper.TrimWorkingSet();
        };

        _coordinator.ScanStateChanged += () =>
        {
            if (IsVisible) UpdateSidebarHealth();
        };
        _coordinator.DevicesUpdated += () =>
        {
            if (IsVisible) RefreshAllVisibleViews();
            UpdateTaskbarProgress();
        };
        _coordinator.SettingsChanged += () =>
        {
            if (IsVisible)
            {
                DwmHelper.ApplyFluentBackdrop(this, _coordinator.ThemeService.IsAppDarkMode, _coordinator.Settings.Backdrop, isTransientFlyout: false);
                InitializeStaticCombos();
                LoadSettingsIntoUi();
                RefreshAllVisibleViews();
            }
            UpdateTaskbarProgress();
        };

        InitializeStaticCombos();
        LoadSettingsIntoUi();
        _loadingUi = false;
    }

    public void ShowAndSelectDevice(string? deviceId = null)
    {
        if (!IsVisible) Show();
        if (WindowState == WindowState.Minimized) WindowState = WindowState.Normal;
        Activate();

        DwmHelper.ApplyFluentBackdrop(this, _coordinator.ThemeService.IsAppDarkMode, _coordinator.Settings.Backdrop, isTransientFlyout: false);
        InitializeStaticCombos();
        LoadSettingsIntoUi();

        if (!string.IsNullOrWhiteSpace(deviceId))
        {
            NavHistory.IsChecked = true;
            RefreshHistoryCombo(deviceId);
        }
        else
        {
            RefreshAllVisibleViews();
        }
        UpdateTaskbarProgress();
    }

    private void InitializeStaticCombos()
    {
        bool prevLoading = _loadingUi;
        _loadingUi = true;
        bool vi = _coordinator.LocalizationService.IsVietnamese;

        TaskbarBarModeCombo.ItemsSource = new List<ComboOpt<TaskbarBarPlacementMode>>
        {
            new(TaskbarBarPlacementMode.OnTaskbar, vi ? "Trực tiếp trên thanh Taskbar" : "On Taskbar"),
            new(TaskbarBarPlacementMode.AboveTaskbarEdge, vi ? "Sát mép trên/dưới Taskbar (luôn thấy)" : "Above Taskbar Edge (Always Visible)"),
            new(TaskbarBarPlacementMode.FreeDrag, vi ? "Kéo thả tự do (Seelen UI / Windhawk)" : "Free Drag (Seelen UI / Windhawk)")
        };
        TaskbarBarModeCombo.DisplayMemberPath = nameof(ComboOpt<TaskbarBarPlacementMode>.Label);

        TaskbarBarDisplayModeCombo.ItemsSource = new List<ComboOpt<TaskbarBarDisplayMode>>
        {
            new(TaskbarBarDisplayMode.CompactNameAndPercent, vi ? "Tiêu chuẩn: Icon + Tên ngắn + %" : "Standard: Icon + Short Name + %"),
            new(TaskbarBarDisplayMode.IconAndPercent, vi ? "Gọn: Chỉ Icon + %" : "Compact: Icon + % Only"),
            new(TaskbarBarDisplayMode.IconOnlyBar, vi ? "Tối giản: Chỉ Icon + Thanh pin" : "Minimal: Icon + Mini Bar")
        };
        TaskbarBarDisplayModeCombo.DisplayMemberPath = nameof(ComboOpt<TaskbarBarDisplayMode>.Label);

        TaskbarBarMaxCombo.ItemsSource = new List<ComboOpt<int>>
        {
            new(1, vi ? "1 thiết bị" : "1 device"),
            new(2, vi ? "2 thiết bị" : "2 devices"),
            new(3, vi ? "3 thiết bị" : "3 devices"),
            new(4, vi ? "4 thiết bị" : "4 devices"),
            new(5, vi ? "5 thiết bị" : "5 devices")
        };
        TaskbarBarMaxCombo.DisplayMemberPath = nameof(ComboOpt<int>.Label);

        WidgetOrientCombo.ItemsSource = new List<ComboOpt<WidgetOrientation>>
        {
            new(WidgetOrientation.Horizontal, vi ? "Nằm ngang (Horizontal)" : "Horizontal"),
            new(WidgetOrientation.Vertical, vi ? "Dọc (Vertical)" : "Vertical")
        };
        WidgetOrientCombo.DisplayMemberPath = nameof(ComboOpt<WidgetOrientation>.Label);

        OverlayHotkeyCombo.ItemsSource = new List<ComboOpt<(uint Mod, uint Vk)>>
        {
            new((0x0003, 0x42), "Ctrl + Alt + B"),
            new((0x0006, 0x42), "Ctrl + Shift + B"),
            new((0x0005, 0x42), "Alt + Shift + B"),
            new((0x0003, 0x50), "Ctrl + Alt + P")
        };
        OverlayHotkeyCombo.DisplayMemberPath = nameof(ComboOpt<(uint, uint)>.Label);

        OverlayCornerCombo.ItemsSource = new List<ComboOpt<OverlayCorner>>
        {
            new(OverlayCorner.TopRight, vi ? "Góc trên bên phải" : "Top Right"),
            new(OverlayCorner.TopLeft, vi ? "Góc trên bên trái" : "Top Left"),
            new(OverlayCorner.BottomRight, vi ? "Góc dưới bên phải" : "Bottom Right"),
            new(OverlayCorner.BottomLeft, vi ? "Góc dưới bên trái" : "Bottom Left")
        };
        OverlayCornerCombo.DisplayMemberPath = nameof(ComboOpt<OverlayCorner>.Label);

        OverlayDurationCombo.ItemsSource = new List<ComboOpt<int>>
        {
            new(2, vi ? "2 giây" : "2s"),
            new(3, vi ? "3 giây" : "3s"),
            new(4, vi ? "4 giây" : "4s"),
            new(6, vi ? "6 giây" : "6s"),
            new(8, vi ? "8 giây" : "8s"),
            new(10, vi ? "10 giây" : "10s")
        };
        OverlayDurationCombo.DisplayMemberPath = nameof(ComboOpt<int>.Label);

        SnoozeDurCombo.ItemsSource = new List<ComboOpt<int>>
        {
            new(15, vi ? "15 phút" : "15 min"),
            new(30, vi ? "30 phút" : "30 min"),
            new(60, vi ? "60 phút" : "60 min"),
            new(120, vi ? "2 giờ" : "2 hours")
        };
        SnoozeDurCombo.DisplayMemberPath = nameof(ComboOpt<int>.Label);

        ThemeCombo.ItemsSource = new List<ComboOpt<AppThemePreference>>
        {
            new(AppThemePreference.System, vi ? "Đồng bộ Windows (System)" : "Sync with Windows (System)"),
            new(AppThemePreference.Light, vi ? "Giao diện Sáng (Light)" : "Light"),
            new(AppThemePreference.Dark, vi ? "Giao diện Tối (Dark)" : "Dark")
        };
        ThemeCombo.DisplayMemberPath = nameof(ComboOpt<AppThemePreference>.Label);

        BackdropCombo.ItemsSource = new List<ComboOpt<BackdropPreference>>
        {
            new(BackdropPreference.Auto, vi ? "Tự động (Mica + Acrylic)" : "Auto (Mica + Acrylic)"),
            new(BackdropPreference.Mica, "Mica"),
            new(BackdropPreference.Acrylic, "Acrylic"),
            new(BackdropPreference.Solid, vi ? "Nền đặc (Solid)" : "Solid")
        };
        BackdropCombo.DisplayMemberPath = nameof(ComboOpt<BackdropPreference>.Label);

        LangCombo.ItemsSource = new List<ComboOpt<string>>
        {
            new("auto", vi ? "Tự động theo Windows" : "Auto (Windows UI)"),
            new("vi", "Tiếng Việt"),
            new("en", "English")
        };
        LangCombo.DisplayMemberPath = nameof(ComboOpt<string>.Label);

        TrayStyleCombo.ItemsSource = new List<ComboOpt<TrayIconStyle>>
        {
            new(TrayIconStyle.NumericPercent, vi ? "Số % + Thanh pin" : "Numeric % + Bar"),
            new(TrayIconStyle.BatteryGauge, vi ? "Biểu tượng Pin" : "Battery Icon"),
            new(TrayIconStyle.RingGauge, vi ? "Vòng tròn Gauge" : "Ring Gauge")
        };
        TrayStyleCombo.DisplayMemberPath = nameof(ComboOpt<TrayIconStyle>.Label);

        TrayTargetCombo.ItemsSource = new List<ComboOpt<TrayTargetMode>>
        {
            new(TrayTargetMode.LowestBattery, vi ? "Tự động: Thiết bị pin thấp nhất" : "Auto: Lowest Battery"),
            new(TrayTargetMode.PinnedDevice, vi ? "Thiết bị đang ghim" : "Pinned Device")
        };
        TrayTargetCombo.DisplayMemberPath = nameof(ComboOpt<TrayTargetMode>.Label);

        TrayContrastCombo.ItemsSource = new List<ComboOpt<TrayContrastMode>>
        {
            new(TrayContrastMode.Auto, vi ? "Tự động theo Taskbar Windows" : "Auto (Windows Taskbar)"),
            new(TrayContrastMode.LightText, vi ? "Chữ sáng (Taskbar tối)" : "Light Text (Dark Bar)"),
            new(TrayContrastMode.DarkText, vi ? "Chữ tối (Taskbar sáng)" : "Dark Text (Light Bar)")
        };
        TrayContrastCombo.DisplayMemberPath = nameof(ComboOpt<TrayContrastMode>.Label);

        AnchorCombo.ItemsSource = new List<ComboOpt<FlyoutAnchorPreference>>
        {
            new(FlyoutAnchorPreference.AutoSmart, vi ? "Tự động thông minh (Explorer / Seelen / Windhawk)" : "Auto Smart (Explorer / Seelen / Windhawk)"),
            new(FlyoutAnchorPreference.BottomRight, vi ? "Dưới - Phải" : "Bottom Right"),
            new(FlyoutAnchorPreference.TopRight, vi ? "Trên - Phải (Seelen FancyToolbar)" : "Top Right (Seelen FancyToolbar)"),
            new(FlyoutAnchorPreference.BottomLeft, vi ? "Dưới - Trái" : "Bottom Left"),
            new(FlyoutAnchorPreference.TopLeft, vi ? "Trên - Trái" : "Top Left"),
            new(FlyoutAnchorPreference.NearCursor, vi ? "Gần con trỏ chuột" : "Near Mouse Cursor")
        };
        AnchorCombo.DisplayMemberPath = nameof(ComboOpt<FlyoutAnchorPreference>.Label);

        PinActionCombo.ItemsSource = new List<ComboOpt<TaskbarClickAction>>
        {
            new(TaskbarClickAction.ToggleFlyout, vi ? "Bật / tắt Quick Flyout" : "Toggle Quick Flyout"),
            new(TaskbarClickAction.OpenHub, vi ? "Mở Device Hub" : "Open Device Hub")
        };
        PinActionCombo.DisplayMemberPath = nameof(ComboOpt<TaskbarClickAction>.Label);

        PollCombo.ItemsSource = new List<ComboOpt<int>>
        {
            new(15, vi ? "15 giây (Nhanh)" : "15s (Fast)"),
            new(30, vi ? "30 giây" : "30s"),
            new(45, vi ? "45 giây (Cân bằng)" : "45s (Balanced)"),
            new(60, vi ? "60 giây" : "60s"),
            new(120, vi ? "120 giây (Siêu nhẹ)" : "120s (Ultra-Light)")
        };
        PollCombo.DisplayMemberPath = nameof(ComboOpt<int>.Label);

        _loadingUi = prevLoading;
    }

    private void LoadSettingsIntoUi()
    {
        bool prevLoading = _loadingUi;
        _loadingUi = true;
        var s = _coordinator.Settings;
        bool vi = _coordinator.LocalizationService.IsVietnamese;

        TaskbarBarEnableToggle.IsChecked = s.TaskbarBarEnabled;
        TaskbarBarTransparentToggle.IsChecked = s.TaskbarBarTransparentBg;
        TaskbarBarShowNameToggle.IsChecked = s.TaskbarBarShowDeviceName;
        TaskbarBarShowMiniBarToggle.IsChecked = s.TaskbarBarShowMiniBar;
        TaskbarBarOnlyBatteryToggle.IsChecked = s.TaskbarBarHideNoBatteryWhenBatteryPresent;
        TaskbarBarOffsetSlider.Value = s.TaskbarBarOffsetX;
        TaskbarBarOffsetLbl.Text = vi
            ? $"Tinh chỉnh vị trí ngang: {s.TaskbarBarOffsetX:+#;-#;0} px"
            : $"Horizontal fine offset: {s.TaskbarBarOffsetX:+#;-#;0} px";
        var effectiveMode = (!s.TaskbarBarAutoSnap && s.TaskbarBarPlacementMode == TaskbarBarPlacementMode.OnTaskbar)
            ? TaskbarBarPlacementMode.FreeDrag
            : s.TaskbarBarPlacementMode;
        SelectCombo(TaskbarBarModeCombo, effectiveMode);
        SelectCombo(TaskbarBarDisplayModeCombo, s.TaskbarBarDisplayMode);
        SelectCombo(TaskbarBarMaxCombo, s.TaskbarBarMaxDevices);

        WidgetEnableToggle.IsChecked = s.WidgetEnabled;
        WidgetLockToggle.IsChecked = s.WidgetLocked;
        WidgetLowOnlyToggle.IsChecked = s.WidgetShowOnlyLowBattery;
        WidgetOpacitySlider.Value = s.WidgetOpacity;
        SelectCombo(WidgetOrientCombo, s.WidgetOrientation);

        OverlayEnableToggle.IsChecked = s.OverlayEnabled;
        SelectCombo(OverlayHotkeyCombo, (s.OverlayHotkeyModifiers, s.OverlayHotkeyVirtualKey));
        SelectCombo(OverlayCornerCombo, s.OverlayCorner);
        SelectCombo(OverlayDurationCombo, s.OverlayDurationSeconds);

        LowThreshSlider.Value = s.LowBatteryThreshold;
        CritThreshSlider.Value = s.CriticalBatteryThreshold;
        LowThreshLbl.Text = vi ? $"Ngưỡng cảnh báo pin yếu: {s.LowBatteryThreshold}%" : $"Low Battery Alert Threshold: {s.LowBatteryThreshold}%";
        CritThreshLbl.Text = vi ? $"Ngưỡng cảnh báo pin cực yếu: {s.CriticalBatteryThreshold}%" : $"Critical Battery Alert Threshold: {s.CriticalBatteryThreshold}%";
        SelectCombo(SnoozeDurCombo, s.SnoozeMinutes);
        FullChargeToggle.IsChecked = s.NotifyOnFullCharge;
        QuietHoursToggle.IsChecked = s.RespectQuietHours;

        SelectCombo(ThemeCombo, s.Theme);
        SelectCombo(BackdropCombo, s.Backdrop);
        SelectCombo(LangCombo, s.Language);
        SelectCombo(TrayStyleCombo, s.TrayIconStyle);
        SelectCombo(TrayTargetCombo, s.TrayTargetMode);
        SelectCombo(TrayContrastCombo, s.TrayContrastMode);
        SelectCombo(AnchorCombo, s.FlyoutAnchorPreference);
        SelectCombo(PinActionCombo, s.TaskbarClickAction);
        TaskbarProgressToggle.IsChecked = s.ShowTaskbarProgressOverlay;

        StartupToggle.IsChecked = s.LaunchAtStartup;
        Hid24GHzToggle.IsChecked = s.Enable24GHzHidScan;
        BleGattToggle.IsChecked = s.EnableBleGattProbe;
        DemoToggle.IsChecked = s.EnableDemoMode;
        SelectCombo(PollCombo, s.PollIntervalSeconds);

        _loadingUi = prevLoading;
    }

    private static void SelectCombo<T>(ComboBox box, T value)
    {
        if (box.ItemsSource is not IEnumerable<ComboOpt<T>> list) return;
        box.SelectedItem = list.FirstOrDefault(i => EqualityComparer<T>.Default.Equals(i.Value, value)) ?? list.FirstOrDefault();
    }

    private void UpdateSidebarHealth()
    {
        if (_coordinator is null || SidebarHealthTitle is null) return;
        bool vi = _coordinator.LocalizationService.IsVietnamese;
        var connected = _coordinator.Devices.Where(d => d.IsConnected && !d.IsHidden).ToList();
        var low = connected.Count(d => d.BatteryPercent.HasValue && d.BatteryPercent.Value <= _coordinator.Settings.LowBatteryThreshold);

        SidebarHealthTitle.Text = _coordinator.IsScanning
            ? (vi ? "Đang quét thiết bị..." : "Scanning peripherals...")
            : (vi ? $"{connected.Count} thiết bị đang bật" : $"{connected.Count} active devices");
        SidebarHealthSub.Text = low > 0
            ? (vi ? $"{low} thiết bị sắp hết pin" : $"{low} device(s) running low")
            : (vi ? "Tất cả pin đều ở mức tốt" : "All connected peripherals healthy");
    }

    private void RefreshAllVisibleViews()
    {
        if (_coordinator is null || SidebarHealthTitle is null || PageDevices is null) return;

        UpdateSidebarHealth();

        if (PageDevices.Visibility == Visibility.Visible) RebuildDevicesGrid();
        if (PageHistory.Visibility == Visibility.Visible) RefreshHistoryCombo(null);
        if (PageAlerts.Visibility == Visibility.Visible) RebuildPerDeviceAlerts();
        if (PageSettings.Visibility == Visibility.Visible) DiagLogBox.Text = _coordinator.Diagnostics.ExportText();
    }

    private void UpdateTaskbarProgress()
    {
        if (_coordinator is null || WinTaskbarInfo is null) return;

        if (!_coordinator.Settings.ShowTaskbarProgressOverlay)
        {
            WinTaskbarInfo.ProgressState = TaskbarItemProgressState.None;
            return;
        }

        var target = _coordinator.GetTrayTargetDevice();
        if (target?.BatteryPercent is not { } pct)
        {
            WinTaskbarInfo.ProgressState = TaskbarItemProgressState.None;
            return;
        }

        WinTaskbarInfo.ProgressValue = Math.Clamp(pct / 100.0, 0.02, 1.0);
        if (pct <= _coordinator.Settings.CriticalBatteryThreshold)
            WinTaskbarInfo.ProgressState = TaskbarItemProgressState.Error;
        else if (pct <= _coordinator.Settings.LowBatteryThreshold)
            WinTaskbarInfo.ProgressState = TaskbarItemProgressState.Paused;
        else
            WinTaskbarInfo.ProgressState = TaskbarItemProgressState.Normal;
    }

    private void RebuildDevicesGrid()
    {
        if (_coordinator is null || HubDevicesWrap is null || FilterBt is null || ShowHiddenCheck is null) return;

        bool vi = _coordinator.LocalizationService.IsVietnamese;
        bool includeHidden = ShowHiddenCheck.IsChecked ?? false;

        IEnumerable<PeripheralDevice> query = _coordinator.Devices;
        if (!includeHidden) query = query.Where(d => !d.IsHidden);

        if (FilterBt.IsChecked == true)
            query = query.Where(d => d.Transport is ConnectionTransport.BluetoothClassic or ConnectionTransport.BluetoothLE);
        else if (FilterDongle.IsChecked == true)
            query = query.Where(d => d.Transport == ConnectionTransport.Dongle24GHz);
        else if (FilterGamepad.IsChecked == true)
            query = query.Where(d => d.EffectiveKind == DeviceKind.Gamepad);
        else if (FilterOffline.IsChecked == true)
            query = query.Where(d => !d.IsConnected);

        string search = DeviceSearchBox?.Text?.Trim() ?? string.Empty;
        if (SearchPlaceholderText is not null)
            SearchPlaceholderText.Visibility = string.IsNullOrEmpty(search) ? Visibility.Visible : Visibility.Collapsed;

        if (!string.IsNullOrWhiteSpace(search))
        {
            query = query.Where(d =>
                d.DisplayName.Contains(search, StringComparison.OrdinalIgnoreCase) ||
                d.NativeName.Contains(search, StringComparison.OrdinalIgnoreCase) ||
                d.TransportBadge.Contains(search, StringComparison.OrdinalIgnoreCase) ||
                d.ProviderName.Contains(search, StringComparison.OrdinalIgnoreCase));
        }

        var list = query.ToList();
        var allVisible = _coordinator.Devices.Where(d => !d.IsHidden).ToList();
        var active = allVisible.Where(d => d.IsConnected).ToList();
        var lowestBat = active.Where(d => d.BatteryPercent.HasValue).OrderBy(d => d.BatteryPercent!.Value).FirstOrDefault();
        var shortestRem = active.Where(d => d.EstimatedRemaining.HasValue).OrderBy(d => d.EstimatedRemaining!.Value).FirstOrDefault();

        HubKpiConnectedVal.Text = vi ? $"{active.Count} / {allVisible.Count}" : $"{active.Count} / {allVisible.Count}";
        if (lowestBat is { BatteryPercent: { } minPct })
        {
            HubKpiLowestVal.Text = $"{minPct}% · {PeripheralHub.Core.Protocols.DeviceNameFormatter.FormatCompactTaskbarName(lowestBat.DisplayName, lowestBat.EffectiveKind, 10)}";
            HubKpiLowestVal.Foreground = DeviceGlyphHelper.GetBatteryBrush(
                minPct, lowestBat.ChargingState,
                lowestBat.CustomLowThreshold ?? _coordinator.Settings.LowBatteryThreshold,
                lowestBat.CustomCriticalThreshold ?? _coordinator.Settings.CriticalBatteryThreshold);
        }
        else
        {
            HubKpiLowestVal.Text = "--";
            HubKpiLowestVal.Foreground = (Brush)FindResource("TextPrimaryBrush");
        }
        HubKpiShortestVal.Text = shortestRem?.EstimatedRemaining is { } sr
            ? DeviceGlyphHelper.FormatRemaining(sr, vi)
            : (active.Count > 0 ? (vi ? "Đang học..." : "Learning...") : "--");
        HubKpiTaskbarVal.Text = _coordinator.Settings.TaskbarBarEnabled
            ? (_coordinator.Settings.TaskbarBarDisplayMode switch
            {
                TaskbarBarDisplayMode.IconAndPercent => vi ? "Đang bật · Gọn" : "Active · Compact",
                TaskbarBarDisplayMode.IconOnlyBar => vi ? "Đang bật · Tối giản" : "Active · Minimal",
                _ => vi ? "Đang bật · Tiêu chuẩn" : "Active · Standard"
            })
            : (vi ? "Đang tắt" : "Disabled");

        DevicesPageSubtitle.Text = vi
            ? $"Hiển thị {list.Count} thiết bị · Nguồn dữ liệu: Bluetooth + BLE GATT + 2.4GHz HID + Tay cầm"
            : $"Showing {list.Count} device(s) · Sources: Bluetooth + BLE GATT + 2.4GHz HID + Gamepads";

        HubDevicesWrap.Children.Clear();
        HubEmptyCard.Visibility = list.Count == 0 ? Visibility.Visible : Visibility.Collapsed;

        foreach (var dev in list)
        {
            HubDevicesWrap.Children.Add(BuildHubDeviceCard(dev, vi));
        }
    }

    private Border BuildHubDeviceCard(PeripheralDevice dev, bool vi)
    {
        int low = dev.CustomLowThreshold ?? _coordinator.Settings.LowBatteryThreshold;
        int crit = dev.CustomCriticalThreshold ?? _coordinator.Settings.CriticalBatteryThreshold;

        var card = new Border
        {
            Style = (Style)FindResource("FluentCardStyle"),
            Width = 318,
            Margin = new Thickness(0, 0, 12, 12),
            Opacity = dev.IsConnected ? 1.0 : 0.78
        };

        var stack = new StackPanel();

        // Top header
        var top = new Grid();
        top.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        top.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        top.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });

        var icon = new DeviceIconBadge
        {
            DeviceKind = dev.EffectiveKind,
            IsConnected = dev.IsConnected,
            Margin = new Thickness(0, 0, 10, 0)
        };
        top.Children.Add(icon);

        var titleCol = new StackPanel { VerticalAlignment = VerticalAlignment.Center };
        titleCol.Children.Add(new TextBlock
        {
            Text = dev.DisplayName,
            FontWeight = FontWeights.SemiBold,
            FontSize = 14,
            TextTrimming = TextTrimming.CharacterEllipsis,
            Foreground = (Brush)FindResource("TextPrimaryBrush")
        });

        string badge = dev.IsDualMode ? $"{dev.TransportBadge} · Dual-Mode" : dev.TransportBadge;
        string sub = $"{badge} · {dev.ProviderName}";
        if (dev.VoltageMillivolts is { } mv) sub += $" · {mv}mV";
        if (dev.CustomLowThreshold.HasValue) sub += $" · ⚠ {low}%/{crit}%";
        if (dev.IsBatteryCached) sub += vi ? " · Gần nhất" : " · Cached";
        var subBlock = new TextBlock
        {
            Text = sub,
            FontSize = 11.5,
            TextTrimming = TextTrimming.CharacterEllipsis,
            Foreground = (Brush)FindResource("TextSecondaryBrush")
        };
        if (dev.VendorId is { } vid && dev.ProductId is { } pid)
            subBlock.ToolTip = $"USB VID:{vid:X4} PID:{pid:X4}" + (!string.IsNullOrWhiteSpace(dev.SerialNumber) ? $" · S/N: {dev.SerialNumber}" : "");
        titleCol.Children.Add(subBlock);
        Grid.SetColumn(titleCol, 1);
        top.Children.Add(titleCol);

        var pctText = new TextBlock
        {
            Text = dev.IsConnected && dev.BatteryPercent.HasValue ? $"{dev.BatteryPercent}%" : "--",
            FontSize = 18,
            FontWeight = FontWeights.Bold,
            Foreground = DeviceGlyphHelper.GetBatteryBrush(dev.IsConnected ? dev.BatteryPercent : null, dev.ChargingState, low, crit),
            VerticalAlignment = VerticalAlignment.Center
        };
        Grid.SetColumn(pctText, 2);
        top.Children.Add(pctText);
        stack.Children.Add(top);

        // Battery Bar
        if (dev.IsConnected && dev.BatteryPercent.HasValue)
        {
            stack.Children.Add(new BatteryBarControl
            {
                Percent = dev.BatteryPercent,
                ChargingState = dev.ChargingState,
                LowThreshold = low,
                CriticalThreshold = crit,
                Margin = new Thickness(0, 10, 0, 6)
            });
        }

        // Forecast / Status line
        string offlineLabel = dev.LastKnownBatteryPercent is { } lastPct
            ? (vi
                ? $"Đã ghép nối · Ngoại tuyến · Pin gần nhất {lastPct}% ({dev.LastKnownReadingUtc?.ToLocalTime():HH:mm})"
                : $"Paired · Offline · Last {lastPct}% ({dev.LastKnownReadingUtc?.ToLocalTime():HH:mm})")
            : (vi ? "Đã ghép nối · Đang ngoại tuyến" : "Paired · Offline");

        string connectedFallback = !dev.BatteryPercent.HasValue
            ? (dev.ProviderName == "2.4GHz Passive HID"
                ? (vi ? "Đang kết nối · Di chuyển thiết bị để nhận % pin" : "Connected · Move device to read battery %")
                : (vi ? "Đang kết nối ổn định (phần cứng không báo %)" : "Connected stably (hardware reports no %)"))
            : (vi ? "Đang kết nối · Đang học tốc độ hao pin" : "Connected · Learning drain rate");

        string statusLine = dev.ChargingState == ChargingState.Charging
            ? (vi ? "⚡ Đang sạc" : "⚡ Charging")
            : dev.EstimatedRemaining is { } rem
                ? (vi ? $"Ước tính còn {DeviceGlyphHelper.FormatRemaining(rem, true)} ({dev.DrainRatePerHour:F1}%/giờ)" : $"Est. {DeviceGlyphHelper.FormatRemaining(rem, false)} left ({dev.DrainRatePerHour:F1}%/h)")
                : dev.IsConnected
                    ? connectedFallback
                    : offlineLabel;

        stack.Children.Add(new TextBlock
        {
            Text = statusLine,
            FontSize = 11.5,
            Foreground = (Brush)FindResource("TextSecondaryBrush"),
            Margin = new Thickness(0, 4, 0, 10)
        });

        // Action row
        var actions = new WrapPanel();

        if (dev.CanToggleConnection)
        {
            var connBtn = new Button
            {
                Style = (Style)FindResource("FluentSubtleButtonStyle"),
                Content = dev.IsConnected ? (vi ? "Ngắt kết nối" : "Disconnect") : (vi ? "Kết nối" : "Connect"),
                Margin = new Thickness(0, 0, 6, 0)
            };
            connBtn.Click += async (_, _) =>
            {
                connBtn.IsEnabled = false;
                var res = await _coordinator.ToggleConnectionAsync(dev);
                DevicesActionBanner.Visibility = Visibility.Visible;
                DevicesActionBannerText.Text = res.Success
                    ? (vi ? (dev.IsConnected ? $"Đã ngắt kết nối {dev.DisplayName}." : $"Đã kết nối {dev.DisplayName}.") : res.Message)
                    : (vi ? $"{dev.DisplayName}: {res.Message}" : $"{dev.DisplayName}: {res.Message}");
                DevicesActionBtBtn.Visibility = !res.Success && res.SuggestSettingsFallback
                    ? Visibility.Visible
                    : Visibility.Collapsed;
                connBtn.IsEnabled = true;
            };
            actions.Children.Add(connBtn);
        }

        var pinBtn = new Button
        {
            Style = (Style)FindResource("FluentSubtleButtonStyle"),
            Content = dev.IsPinned ? (vi ? "Đã ghim ★" : "Pinned ★") : (vi ? "Ghim" : "Pin"),
            Margin = new Thickness(0, 0, 6, 0)
        };
        pinBtn.Click += async (_, _) => await _coordinator.PinDeviceToTrayAsync(dev.Id);
        actions.Children.Add(pinBtn);

        var editBtn = new Button
        {
            Style = (Style)FindResource("FluentSubtleButtonStyle"),
            Content = vi ? "Sửa" : "Edit",
            Margin = new Thickness(0, 0, 6, 0)
        };
        editBtn.Click += async (_, _) =>
        {
            var dlg = new DeviceEditDialog(dev, _coordinator.ThemeService, _coordinator.Settings.Backdrop, vi) { Owner = this };
            if (dlg.ShowDialog() == true)
            {
                await _coordinator.SaveDeviceCustomizationAsync(
                    dev.Id,
                    dlg.ResultCustomName,
                    dlg.ResultCustomKind,
                    dlg.ResultIsHidden,
                    dlg.ResultNotificationsEnabled,
                    dlg.ResultCustomLowThreshold,
                    dlg.ResultCustomCriticalThreshold,
                    dlg.ResultClearCustomThresholds);
            }
        };
        actions.Children.Add(editBtn);

        var histBtn = new Button
        {
            Style = (Style)FindResource("FluentIconButtonStyle"),
            ToolTip = vi ? "Lịch sử" : "History",
            Content = new TextBlock { Text = "\uE9D2", FontFamily = (FontFamily)FindResource("FluentIconFont"), FontSize = 13 }
        };
        histBtn.Click += (_, _) => ShowAndSelectDevice(dev.Id);
        actions.Children.Add(histBtn);

        stack.Children.Add(actions);
        card.Child = stack;
        return card;
    }

    private void RefreshHistoryCombo(string? preferredDeviceId)
    {
        var items = _coordinator.Devices.ToList();
        string? prevId = preferredDeviceId ?? (HistoryDeviceCombo.SelectedItem as PeripheralDevice)?.Id;
        HistoryDeviceCombo.ItemsSource = items;
        HistoryDeviceCombo.DisplayMemberPath = nameof(PeripheralDevice.DisplayName);
        HistoryDeviceCombo.SelectedItem = items.FirstOrDefault(d => d.Id == prevId) ?? items.FirstOrDefault();
        _ = LoadSelectedDeviceHistoryAsync();
    }

    private async Task LoadSelectedDeviceHistoryAsync()
    {
        bool vi = _coordinator.LocalizationService.IsVietnamese;
        if (HistoryDeviceCombo.SelectedItem is not PeripheralDevice dev)
        {
            HistoryChart.SetData(Array.Empty<BatteryReading>(), _coordinator.Settings.LowBatteryThreshold,
                vi ? "Chưa có thiết bị nào được chọn." : "No device selected.");
            return;
        }

        TimeSpan window = Range30d.IsChecked == true ? TimeSpan.FromDays(30)
            : Range7d.IsChecked == true ? TimeSpan.FromDays(7)
            : TimeSpan.FromHours(24);

        var readings = await _coordinator.HistoryRepository.GetHistoryAsync(dev.Id, window);
        var sessions = await _coordinator.HistoryRepository.GetChargeSessionsAsync(dev.Id, 10);

        Kpi1Value.Text = dev.BatteryPercent.HasValue ? $"{dev.BatteryPercent}%" : "--";
        Kpi2Value.Text = dev.EstimatedRemaining is { } rem
            ? DeviceGlyphHelper.FormatRemaining(rem, vi)
            : (vi ? "Đang học..." : "Learning...");
        Kpi3Value.Text = dev.DrainRatePerHour is { } rate ? $"{rate:F1}%/h" : "--";
        Kpi4Value.Text = dev.RechargeInsight ?? (sessions.Count > 0 ? $"{sessions.Count}x" : "--");

        HistoryChart.SetData(
            readings,
            dev.CustomLowThreshold ?? _coordinator.Settings.LowBatteryThreshold,
            vi ? "Chưa đủ dữ liệu lịch sử trong khung thời gian này." : "No history logged in this time window yet.");

        SessionsList.ItemsSource = sessions.Count == 0
            ? new[] { vi ? "Chưa ghi nhận phiên sạc nào." : "No charge sessions recorded yet." }
            : sessions.Select(s =>
            {
                string start = s.StartedUtc.ToLocalTime().ToString("dd/MM HH:mm");
                string end = s.EndedUtc.HasValue ? s.EndedUtc.Value.ToLocalTime().ToString("HH:mm") : (vi ? "Đang sạc" : "Charging");
                string endPct = s.EndPercent.HasValue ? $"{s.EndPercent}%" : "...";
                return $"{start} → {end}: {s.StartPercent}% → {endPct}";
            }).ToList();
    }

    private void RebuildPerDeviceAlerts()
    {
        bool vi = _coordinator.LocalizationService.IsVietnamese;
        PerDeviceAlertsList.Children.Clear();

        foreach (var dev in _coordinator.Devices)
        {
            var row = new Grid { Margin = new Thickness(0, 4, 0, 4) };
            row.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
            row.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });

            var name = new TextBlock
            {
                Text = $"{dev.DisplayName} ({dev.TransportBadge})",
                Foreground = (Brush)FindResource("TextPrimaryBrush"),
                VerticalAlignment = VerticalAlignment.Center
            };
            row.Children.Add(name);

            var right = new StackPanel { Orientation = Orientation.Horizontal };
            if (dev.SnoozeUntilUtc is { } snz && snz > DateTimeOffset.UtcNow)
            {
                var clearSnz = new Button
                {
                    Style = (Style)FindResource("FluentSubtleButtonStyle"),
                    Content = vi ? $"Đang tắt báo đến {snz.ToLocalTime():HH:mm}" : $"Snoozed until {snz.ToLocalTime():HH:mm}",
                    Margin = new Thickness(0, 0, 8, 0)
                };
                clearSnz.Click += async (_, _) => await _coordinator.ClearSnoozeAsync(dev.Id);
                right.Children.Add(clearSnz);
            }

            var toggle = new CheckBox
            {
                Style = (Style)FindResource("FluentToggleSwitchStyle"),
                IsChecked = dev.NotificationsEnabled
            };
            toggle.Checked += async (_, _) => await _coordinator.SetDeviceNotificationsAsync(dev.Id, true);
            toggle.Unchecked += async (_, _) => await _coordinator.SetDeviceNotificationsAsync(dev.Id, false);
            right.Children.Add(toggle);

            Grid.SetColumn(right, 1);
            row.Children.Add(right);
            PerDeviceAlertsList.Children.Add(row);
        }
    }

    private void OnNavChecked(object sender, RoutedEventArgs e)
    {
        if (_loadingUi || _coordinator is null || PageDevices is null) return;
        PageDevices.Visibility = NavDevices.IsChecked == true ? Visibility.Visible : Visibility.Collapsed;
        PageHistory.Visibility = NavHistory.IsChecked == true ? Visibility.Visible : Visibility.Collapsed;
        PageWidget.Visibility = NavWidget.IsChecked == true ? Visibility.Visible : Visibility.Collapsed;
        PageAlerts.Visibility = NavAlerts.IsChecked == true ? Visibility.Visible : Visibility.Collapsed;
        PageSettings.Visibility = NavSettings.IsChecked == true ? Visibility.Visible : Visibility.Collapsed;
        RefreshAllVisibleViews();

        if (PagesHostGrid is not null && PageSlideTransform is not null)
        {
            var ease = new CubicEase { EasingMode = EasingMode.EaseOut };
            PageSlideTransform.BeginAnimation(TranslateTransform.YProperty,
                new DoubleAnimation(8, 0, TimeSpan.FromMilliseconds(130)) { EasingFunction = ease, FillBehavior = FillBehavior.Stop });
            PagesHostGrid.BeginAnimation(OpacityProperty,
                new DoubleAnimation(0.55, 1, TimeSpan.FromMilliseconds(120)) { FillBehavior = FillBehavior.Stop });
        }
    }

    private void OnFilterChanged(object sender, RoutedEventArgs e)
    {
        if (_loadingUi || _coordinator is null || HubDevicesWrap is null || FilterBt is null) return;
        RebuildDevicesGrid();
    }

    private void OnSearchTextChanged(object sender, TextChangedEventArgs e)
    {
        if (_loadingUi || _coordinator is null || HubDevicesWrap is null) return;
        RebuildDevicesGrid();
    }

    private void OnDismissActionBannerClick(object sender, RoutedEventArgs e)
        => DevicesActionBanner.Visibility = Visibility.Collapsed;

    private async void OnHistorySelectionChanged(object sender, SelectionChangedEventArgs e)
    {
        if (_loadingUi || _coordinator is null || !IsLoaded) return;
        await LoadSelectedDeviceHistoryAsync();
    }

    private async void OnHistoryRangeChanged(object sender, RoutedEventArgs e)
    {
        if (_loadingUi || _coordinator is null || !IsLoaded) return;
        await LoadSelectedDeviceHistoryAsync();
    }

    private async void OnExportCsvClick(object sender, RoutedEventArgs e)
    {
        if (HistoryDeviceCombo.SelectedItem is not PeripheralDevice dev) return;
        var dlg = new SaveFileDialog
        {
            Filter = "CSV File (*.csv)|*.csv",
            FileName = $"{dev.DisplayName.Replace(' ', '_')}_battery.csv"
        };
        if (dlg.ShowDialog() == true)
        {
            await _coordinator.HistoryRepository.ExportHistoryCsvAsync(dev.Id, dlg.FileName);
        }
    }

    private void OnTaskbarBarToggleChanged(object sender, RoutedEventArgs e)
    {
        if (_loadingUi) return;
        _coordinator.UpdateSettings(s =>
        {
            s.TaskbarBarEnabled = TaskbarBarEnableToggle.IsChecked ?? true;
            s.TaskbarBarTransparentBg = TaskbarBarTransparentToggle.IsChecked ?? true;
            s.TaskbarBarShowDeviceName = TaskbarBarShowNameToggle.IsChecked ?? true;
            s.TaskbarBarShowMiniBar = TaskbarBarShowMiniBarToggle.IsChecked ?? true;
            s.TaskbarBarHideNoBatteryWhenBatteryPresent = TaskbarBarOnlyBatteryToggle.IsChecked ?? true;
            if (!s.TaskbarBarShowDeviceName && s.TaskbarBarDisplayMode == TaskbarBarDisplayMode.CompactNameAndPercent)
                s.TaskbarBarDisplayMode = TaskbarBarDisplayMode.IconAndPercent;
            else if (s.TaskbarBarShowDeviceName && s.TaskbarBarDisplayMode == TaskbarBarDisplayMode.IconAndPercent)
                s.TaskbarBarDisplayMode = TaskbarBarDisplayMode.CompactNameAndPercent;
        });
    }

    private void OnTaskbarBarComboChanged(object sender, SelectionChangedEventArgs e)
    {
        if (_loadingUi) return;
        _coordinator.UpdateSettings(s =>
        {
            if (TaskbarBarModeCombo.SelectedItem is ComboOpt<TaskbarBarPlacementMode> modeOpt)
            {
                s.TaskbarBarPlacementMode = modeOpt.Value;
                s.TaskbarBarAutoSnap = modeOpt.Value != TaskbarBarPlacementMode.FreeDrag;
            }
            if (TaskbarBarDisplayModeCombo.SelectedItem is ComboOpt<TaskbarBarDisplayMode> dispOpt)
            {
                s.TaskbarBarDisplayMode = dispOpt.Value;
                s.TaskbarBarShowDeviceName = dispOpt.Value == TaskbarBarDisplayMode.CompactNameAndPercent;
            }
            if (TaskbarBarMaxCombo.SelectedItem is ComboOpt<int> opt)
                s.TaskbarBarMaxDevices = opt.Value;
        });
    }

    private void OnTaskbarBarSliderChanged(object sender, RoutedPropertyChangedEventArgs<double> e)
    {
        if (_loadingUi) return;
        _coordinator.UpdateSettings(s => s.TaskbarBarOffsetX = (int)TaskbarBarOffsetSlider.Value);
    }

    private void OnLocateTaskbarBarClick(object sender, RoutedEventArgs e)
    {
        string info = _locateTaskbarBarAction();
        TaskbarBarStatusText.Text = string.IsNullOrWhiteSpace(info) ? "OK" : info;
    }

    private void OnResetTaskbarBarPosClick(object sender, RoutedEventArgs e)
    {
        _coordinator.UpdateSettings(s =>
        {
            s.TaskbarBarPlacementMode = TaskbarBarPlacementMode.OnTaskbar;
            s.TaskbarBarAutoSnap = true;
            s.TaskbarBarOffsetX = 0;
            s.TaskbarBarCustomLeft = null;
            s.TaskbarBarCustomTop = null;
        });
        TaskbarBarStatusText.Text = _locateTaskbarBarAction();
    }

    private void OnPinAppToTaskbarClick(object sender, RoutedEventArgs e)
    {
        AppShortcutRegistrar.EnsureStartMenuShortcut();
        AppShortcutRegistrar.ConfigureJumpList();
        string lnk = AppShortcutRegistrar.GetStartMenuShortcutPath();
        try
        {
            Process.Start(new ProcessStartInfo("explorer.exe", $"/select,\"{lnk}\"") { UseShellExecute = true });
        }
        catch { }
    }

    private void OnWidgetSettingsUiChanged(object sender, RoutedEventArgs e)
    {
        if (_loadingUi) return;
        _coordinator.UpdateSettings(s =>
        {
            s.WidgetEnabled = WidgetEnableToggle.IsChecked ?? false;
            s.WidgetLocked = WidgetLockToggle.IsChecked ?? false;
            s.WidgetShowOnlyLowBattery = WidgetLowOnlyToggle.IsChecked ?? false;
        });
    }

    private void OnWidgetComboChanged(object sender, SelectionChangedEventArgs e)
    {
        if (_loadingUi) return;
        if (WidgetOrientCombo.SelectedItem is ComboOpt<WidgetOrientation> opt)
            _coordinator.UpdateSettings(s => s.WidgetOrientation = opt.Value);
    }

    private void OnWidgetSliderChanged(object sender, RoutedPropertyChangedEventArgs<double> e)
    {
        if (_loadingUi) return;
        _coordinator.UpdateSettings(s => s.WidgetOpacity = WidgetOpacitySlider.Value);
    }

    private void OnResetWidgetPosClick(object sender, RoutedEventArgs e)
    {
        _coordinator.UpdateSettings(s =>
        {
            s.WidgetLeft = null;
            s.WidgetTop = null;
            s.WidgetLocked = false;
        });
    }

    private void OnOverlaySettingsUiChanged(object sender, RoutedEventArgs e)
    {
        if (_loadingUi) return;
        _coordinator.UpdateSettings(s => s.OverlayEnabled = OverlayEnableToggle.IsChecked ?? true);
    }

    private void OnOverlayComboChanged(object sender, SelectionChangedEventArgs e)
    {
        if (_loadingUi) return;
        _coordinator.UpdateSettings(s =>
        {
            if (OverlayHotkeyCombo.SelectedItem is ComboOpt<(uint Mod, uint Vk)> hk)
            {
                s.OverlayHotkeyModifiers = hk.Value.Mod;
                s.OverlayHotkeyVirtualKey = hk.Value.Vk;
            }
            if (OverlayCornerCombo.SelectedItem is ComboOpt<OverlayCorner> c)
                s.OverlayCorner = c.Value;
            if (OverlayDurationCombo.SelectedItem is ComboOpt<int> d)
                s.OverlayDurationSeconds = d.Value;
        });
    }

    private void OnTestOverlayClick(object sender, RoutedEventArgs e) => _testOverlayAction();

    private void OnAlertThresholdChanged(object sender, RoutedPropertyChangedEventArgs<double> e)
    {
        if (_loadingUi) return;
        int low = (int)LowThreshSlider.Value;
        int crit = Math.Min(low, (int)CritThreshSlider.Value);
        _coordinator.UpdateSettings(s =>
        {
            s.LowBatteryThreshold = low;
            s.CriticalBatteryThreshold = crit;
        });
    }

    private void OnAlertComboChanged(object sender, SelectionChangedEventArgs e)
    {
        if (_loadingUi) return;
        if (SnoozeDurCombo.SelectedItem is ComboOpt<int> opt)
            _coordinator.UpdateSettings(s => s.SnoozeMinutes = opt.Value);
    }

    private void OnAlertToggleChanged(object sender, RoutedEventArgs e)
    {
        if (_loadingUi) return;
        _coordinator.UpdateSettings(s =>
        {
            s.NotifyOnFullCharge = FullChargeToggle.IsChecked ?? false;
            s.RespectQuietHours = QuietHoursToggle.IsChecked ?? true;
        });
    }

    private void OnTestToastClick(object sender, RoutedEventArgs e)
        => _coordinator.Notifications.SendTestNotification(_coordinator.Settings.SnoozeMinutes);

    private void OnSettingsComboChanged(object sender, SelectionChangedEventArgs e)
    {
        if (_loadingUi) return;
        _coordinator.UpdateSettings(s =>
        {
            if (ThemeCombo.SelectedItem is ComboOpt<AppThemePreference> th) s.Theme = th.Value;
            if (BackdropCombo.SelectedItem is ComboOpt<BackdropPreference> bd) s.Backdrop = bd.Value;
            if (LangCombo.SelectedItem is ComboOpt<string> lg) s.Language = lg.Value;
            if (TrayStyleCombo.SelectedItem is ComboOpt<TrayIconStyle> ts) s.TrayIconStyle = ts.Value;
            if (TrayTargetCombo.SelectedItem is ComboOpt<TrayTargetMode> tt) s.TrayTargetMode = tt.Value;
            if (TrayContrastCombo.SelectedItem is ComboOpt<TrayContrastMode> tc) s.TrayContrastMode = tc.Value;
            if (AnchorCombo.SelectedItem is ComboOpt<FlyoutAnchorPreference> an) s.FlyoutAnchorPreference = an.Value;
            if (PinActionCombo.SelectedItem is ComboOpt<TaskbarClickAction> pa) s.TaskbarClickAction = pa.Value;
            if (PollCombo.SelectedItem is ComboOpt<int> pl) s.PollIntervalSeconds = pl.Value;
        });
    }

    private void OnSettingsToggleChanged(object sender, RoutedEventArgs e)
    {
        if (_loadingUi) return;
        bool needRescan =
            (_coordinator.Settings.Enable24GHzHidScan != (Hid24GHzToggle.IsChecked ?? true)) ||
            (_coordinator.Settings.EnableBleGattProbe != (BleGattToggle.IsChecked ?? true)) ||
            (_coordinator.Settings.EnableDemoMode != (DemoToggle.IsChecked ?? false));

        _coordinator.UpdateSettings(s =>
        {
            s.ShowTaskbarProgressOverlay = TaskbarProgressToggle.IsChecked ?? true;
            s.LaunchAtStartup = StartupToggle.IsChecked ?? false;
            s.Enable24GHzHidScan = Hid24GHzToggle.IsChecked ?? true;
            s.EnableBleGattProbe = BleGattToggle.IsChecked ?? true;
            s.EnableDemoMode = DemoToggle.IsChecked ?? false;
        }, rescan: needRescan);
    }

    private void OnRegisterShortcutClick(object sender, RoutedEventArgs e)
    {
        bool ok = AppShortcutRegistrar.EnsureStartMenuShortcut();
        AppShortcutRegistrar.ConfigureJumpList();
        ShortcutStatusText.Text = ok
            ? (_coordinator.LocalizationService.IsVietnamese
                ? "Đã đăng ký Start Menu! Bạn có thể chuột phải chọn Pin to taskbar."
                : "Registered in Start Menu! Right-click the app to Pin to taskbar.")
            : "Failed to create shortcut.";
    }

    private void OnCopyDiagClick(object sender, RoutedEventArgs e)
    {
        Clipboard.SetText(DiagLogBox.Text);
    }

    private async void OnCheckUpdatesClick(object sender, RoutedEventArgs e)
    {
        bool vi = _coordinator.LocalizationService.IsVietnamese;
        CheckUpdatesBtn.IsEnabled = false;
        DownloadUpdateBtn.Visibility = Visibility.Collapsed;
        UpdateStatusText.Text = vi ? "Đang kiểm tra bản phát hành mới trên GitHub..." : "Checking GitHub Releases...";

        var res = await UpdateCheckService.CheckLatestAsync();
        if (!res.Success)
        {
            UpdateStatusText.Text = vi
                ? $"Không thể kiểm tra cập nhật ({res.ErrorMessage}). Phiên bản hiện tại: v{res.CurrentVersion}."
                : $"Could not check updates ({res.ErrorMessage}). Current: v{res.CurrentVersion}.";
        }
        else if (res.HasUpdate && !string.IsNullOrWhiteSpace(res.ReleaseUrl))
        {
            _pendingUpdateUrl = res.ReleaseUrl;
            DownloadUpdateBtn.Content = vi ? $"Tải {res.LatestVersion}" : $"Download {res.LatestVersion}";
            DownloadUpdateBtn.Visibility = Visibility.Visible;
            UpdateStatusText.Text = vi
                ? $"Đã có bản mới {res.LatestVersion} (bản hiện tại: v{res.CurrentVersion})."
                : $"New release {res.LatestVersion} available (current: v{res.CurrentVersion}).";
        }
        else
        {
            _pendingUpdateUrl = null;
            UpdateStatusText.Text = vi
                ? $"Bạn đang dùng phiên bản mới nhất (v{res.CurrentVersion})."
                : $"You are on the latest version (v{res.CurrentVersion}).";
        }

        CheckUpdatesBtn.IsEnabled = true;
    }

    private void OnOpenUpdateReleaseClick(object sender, RoutedEventArgs e)
    {
        if (string.IsNullOrWhiteSpace(_pendingUpdateUrl)) return;
        try { Process.Start(new ProcessStartInfo(_pendingUpdateUrl) { UseShellExecute = true }); } catch { }
    }

    private async void OnClearHistoryClick(object sender, RoutedEventArgs e)
    {
        bool vi = _coordinator.LocalizationService.IsVietnamese;
        var res = MessageBox.Show(
            this,
            vi ? "Xóa toàn bộ lịch sử biểu đồ pin và phiên sạc? Tên tùy chỉnh và thiết lập cảnh báo riêng của từng thiết bị vẫn được giữ nguyên." : "Clear all recorded battery history and charge sessions? Custom device names and per-device thresholds will be kept.",
            vi ? "Xác nhận xóa lịch sử" : "Confirm Clear History",
            MessageBoxButton.YesNo,
            MessageBoxImage.Question);

        if (res != MessageBoxResult.Yes) return;
        await _coordinator.ClearBatteryHistoryAsync();
        UpdateStatusText.Text = vi ? "Đã xóa lịch sử pin thành công." : "Battery history cleared.";
    }

    private void OnResetDefaultsClick(object sender, RoutedEventArgs e)
    {
        bool vi = _coordinator.LocalizationService.IsVietnamese;
        var res = MessageBox.Show(
            this,
            vi ? "Khôi phục toàn bộ cài đặt giao diện, khay hệ thống, thanh Taskbar và ngưỡng cảnh báo về mặc định?" : "Reset all UI, tray, taskbar bar, and alert settings to defaults?",
            vi ? "Khôi phục mặc định" : "Reset Settings",
            MessageBoxButton.YesNo,
            MessageBoxImage.Warning);

        if (res != MessageBoxResult.Yes) return;
        _coordinator.ResetSettingsToDefaults();
        UpdateStatusText.Text = vi ? "Đã khôi phục cài đặt mặc định." : "Settings reset to defaults.";
    }

    private async void OnRefreshClick(object sender, RoutedEventArgs e) => await _coordinator.ScanNowAsync();
    private void OnEnableDemoClick(object sender, RoutedEventArgs e) => _coordinator.UpdateSettings(s => s.EnableDemoMode = true, rescan: true);
    private void OnOpenBtSettingsClick(object sender, RoutedEventArgs e)
    {
        try { Process.Start(new ProcessStartInfo("ms-settings:bluetooth") { UseShellExecute = true }); } catch { }
    }
}
