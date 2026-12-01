using System.Diagnostics;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Media;
using System.Windows.Media.Animation;
using PeripheralHub.App.Controls;
using PeripheralHub.App.Converters;
using PeripheralHub.App.Native;
using PeripheralHub.App.Services;
using PeripheralHub.Core.Models;

namespace PeripheralHub.App.Views;

public partial class FlyoutWindow : Window
{
    private readonly DeviceMonitorCoordinator _coordinator;
    private readonly Action<string?> _openHubAction;
    private readonly Action _toggleWidgetAction;
    private DateTime _lastHiddenUtc = DateTime.MinValue;
    private bool _suppressDeactivate;

    internal FlyoutWindow(
        DeviceMonitorCoordinator coordinator,
        Action<string?> openHubAction,
        Action toggleWidgetAction)
    {
        _coordinator = coordinator;
        _openHubAction = openHubAction;
        _toggleWidgetAction = toggleWidgetAction;
        InitializeComponent();

        SourceInitialized += (_, _) =>
        {
            DwmHelper.SetToolWindow(this);
            DwmHelper.ApplyFluentBackdrop(this, _coordinator.ThemeService.IsAppDarkMode, _coordinator.Settings.Backdrop, isTransientFlyout: true);
        };

        Deactivated += (_, _) =>
        {
            if (_suppressDeactivate || !IsVisible) return;
            HideWithDebounce();
        };

        _coordinator.DevicesUpdated += () =>
        {
            if (IsVisible) RebuildCards();
        };
        _coordinator.SettingsChanged += () =>
        {
            if (IsVisible)
            {
                DwmHelper.ApplyFluentBackdrop(this, _coordinator.ThemeService.IsAppDarkMode, _coordinator.Settings.Backdrop, isTransientFlyout: true);
                RebuildCards();
            }
        };
    }

    public void ToggleNearTrayOrTaskbar(bool fromTaskbarPin = false)
    {
        if (IsVisible)
        {
            HideWithDebounce();
            return;
        }

        // Prevent immediate reopen when user clicked tray icon to dismiss via Deactivated
        if ((DateTime.UtcNow - _lastHiddenUtc).TotalMilliseconds < 250)
            return;

        ShowAtSmartAnchor(fromTaskbarPin);
    }

    public void ShowAtSmartAnchor(bool fromTaskbarPin = false)
    {
        RebuildCards();
        UpdateLayout();
        Measure(new Size(Width, MaxHeight));
        double estHeight = Math.Clamp(DesiredSize.Height > 60 ? DesiredSize.Height : 320, 180, MaxHeight);

        var pref = fromTaskbarPin && _coordinator.Settings.FlyoutAnchorPreference == FlyoutAnchorPreference.AutoSmart
            ? FlyoutAnchorPreference.AutoSmart
            : _coordinator.Settings.FlyoutAnchorPreference;

        Point pos = ShellPositioningService.GetFlyoutPositionDips(
            _coordinator.TrayNative.Handle,
            TrayIconNative.IconId,
            Width,
            estHeight,
            pref,
            out TaskbarEdge edge);

        Left = pos.X;
        Top = pos.Y;

        Opacity = 0;
        Show();
        Activate();

        DwmHelper.ApplyFluentBackdrop(this, _coordinator.ThemeService.IsAppDarkMode, _coordinator.Settings.Backdrop, isTransientFlyout: true);

        // Smooth Windows 11 entrance animation from the taskbar edge
        double startX = edge == TaskbarEdge.Left ? -14 : edge == TaskbarEdge.Right ? 14 : 0;
        double startY = edge == TaskbarEdge.Top ? -14 : edge == TaskbarEdge.Bottom ? 14 : 10;

        SlideTransform.X = startX;
        SlideTransform.Y = startY;

        var dur = TimeSpan.FromMilliseconds(160);
        var ease = new CubicEase { EasingMode = EasingMode.EaseOut };

        SlideTransform.BeginAnimation(TranslateTransform.XProperty, new DoubleAnimation(startX, 0, dur) { EasingFunction = ease });
        SlideTransform.BeginAnimation(TranslateTransform.YProperty, new DoubleAnimation(startY, 0, dur) { EasingFunction = ease });
        BeginAnimation(OpacityProperty, new DoubleAnimation(0, 1, TimeSpan.FromMilliseconds(130)));
    }

    private void HideWithDebounce()
    {
        _lastHiddenUtc = DateTime.UtcNow;
        Hide();
        DwmHelper.TrimWorkingSet();
    }

    private void RebuildCards()
    {
        bool vi = _coordinator.LocalizationService.IsVietnamese;
        var visibleDevices = _coordinator.Devices.Where(d => !d.IsHidden).ToList();
        var connected = visibleDevices.Where(d => d.IsConnected).ToList();
        var offline = visibleDevices.Where(d => !d.IsConnected && d.IsPaired).ToList();

        DemoBanner.Visibility = _coordinator.Settings.EnableDemoMode ? Visibility.Visible : Visibility.Collapsed;
        SummaryText.Text = _coordinator.IsScanning
            ? (vi ? "Đang quét thiết bị..." : "Scanning peripherals...")
            : (vi ? $"{connected.Count} đang kết nối · {offline.Count} ngoại tuyến" : $"{connected.Count} connected · {offline.Count} offline");

        FooterStatusText.Text = _coordinator.LastScanUtc is { } ts
            ? (vi ? $"Cập nhật lúc {ts.ToLocalTime():HH:mm:ss}" : $"Updated {ts.ToLocalTime():HH:mm:ss}")
            : string.Empty;

        ConnectedPanel.Children.Clear();
        OfflinePanel.Children.Clear();

        EmptyStateCard.Visibility = (connected.Count == 0 && offline.Count == 0) ? Visibility.Visible : Visibility.Collapsed;

        foreach (var dev in connected)
            ConnectedPanel.Children.Add(BuildDeviceCard(dev, vi));

        if (offline.Count > 0)
        {
            OfflineExpander.Visibility = Visibility.Visible;
            OfflineHeaderText.Text = vi
                ? $"Đã ghép nối / Ngoại tuyến ({offline.Count})"
                : $"Paired / Offline ({offline.Count})";

            foreach (var dev in offline)
                OfflinePanel.Children.Add(BuildDeviceCard(dev, vi));
        }
        else
        {
            OfflineExpander.Visibility = Visibility.Collapsed;
        }
    }

    private Border BuildDeviceCard(PeripheralDevice dev, bool vi)
    {
        int low = dev.CustomLowThreshold ?? _coordinator.Settings.LowBatteryThreshold;
        int crit = dev.CustomCriticalThreshold ?? _coordinator.Settings.CriticalBatteryThreshold;

        var card = new Border
        {
            Style = (Style)FindResource("FluentCardStyle"),
            Margin = new Thickness(0, 0, 0, 7),
            Padding = new Thickness(12, 10, 12, 10),
            Opacity = dev.IsConnected ? 1.0 : 0.78
        };

        var root = new Grid();
        root.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        root.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });

        // Top row: Icon | Name + Badges | % + Actions
        var topGrid = new Grid();
        topGrid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        topGrid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        topGrid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });

        var icon = new DeviceIconBadge
        {
            DeviceKind = dev.EffectiveKind,
            IsConnected = dev.IsConnected,
            Margin = new Thickness(0, 0, 10, 0),
            VerticalAlignment = VerticalAlignment.Center
        };
        Grid.SetColumn(icon, 0);
        topGrid.Children.Add(icon);

        var infoStack = new StackPanel { VerticalAlignment = VerticalAlignment.Center };
        var nameRow = new StackPanel { Orientation = Orientation.Horizontal };
        nameRow.Children.Add(new TextBlock
        {
            Text = dev.DisplayName,
            FontWeight = FontWeights.SemiBold,
            FontSize = 13,
            TextTrimming = TextTrimming.CharacterEllipsis,
            MaxWidth = 175,
            Foreground = (Brush)FindResource("TextPrimaryBrush")
        });

        if (dev.IsPinned)
        {
            nameRow.Children.Add(new TextBlock
            {
                Text = " \uE718",
                FontFamily = (FontFamily)FindResource("FluentIconFont"),
                FontSize = 11,
                Foreground = (Brush)FindResource("AppAccentBrush"),
                VerticalAlignment = VerticalAlignment.Center,
                Margin = new Thickness(4, 0, 0, 0)
            });
        }
        infoStack.Children.Add(nameRow);

        var subRow = new StackPanel { Orientation = Orientation.Horizontal, Margin = new Thickness(0, 3, 0, 0) };
        subRow.Children.Add(new Border
        {
            Background = (Brush)FindResource("BadgeNeutralFillBrush"),
            CornerRadius = new CornerRadius(4),
            Padding = new Thickness(5, 1, 5, 1),
            Margin = new Thickness(0, 0, 6, 0),
            Child = new TextBlock
            {
                Text = dev.TransportBadge,
                FontSize = 10,
                FontWeight = FontWeights.SemiBold,
                Foreground = (Brush)FindResource("TextSecondaryBrush")
            }
        });

        if (dev.ChargingState == ChargingState.Charging)
        {
            subRow.Children.Add(new TextBlock
            {
                Text = vi ? "⚡ Đang sạc" : "⚡ Charging",
                FontSize = 11,
                Foreground = (Brush)FindResource("BatteryChargingBrush"),
                VerticalAlignment = VerticalAlignment.Center
            });
        }
        else if (dev.EstimatedRemaining is { } rem)
        {
            string remTxt = DeviceGlyphHelper.FormatRemaining(rem, vi);
            subRow.Children.Add(new TextBlock
            {
                Text = vi ? $"Còn {remTxt}" : $"{remTxt} left",
                FontSize = 11,
                Foreground = (Brush)FindResource("TextSecondaryBrush"),
                VerticalAlignment = VerticalAlignment.Center
            });
        }
        else if (!dev.IsConnected)
        {
            subRow.Children.Add(new TextBlock
            {
                Text = vi ? "Chưa kết nối" : "Offline",
                FontSize = 11,
                Foreground = (Brush)FindResource("TextTertiaryBrush"),
                VerticalAlignment = VerticalAlignment.Center
            });
        }

        infoStack.Children.Add(subRow);
        Grid.SetColumn(infoStack, 1);
        topGrid.Children.Add(infoStack);

        // Right column: % + Pin/Connect/More buttons
        var rightStack = new StackPanel { Orientation = Orientation.Horizontal, VerticalAlignment = VerticalAlignment.Center };

        if (dev.IsConnected && dev.BatteryPercent is { } pct)
        {
            rightStack.Children.Add(new TextBlock
            {
                Text = $"{pct}%",
                FontSize = 15,
                FontWeight = FontWeights.Bold,
                Foreground = DeviceGlyphHelper.GetBatteryBrush(pct, dev.ChargingState, low, crit),
                VerticalAlignment = VerticalAlignment.Center,
                Margin = new Thickness(4, 0, 4, 0)
            });
        }

        if (dev.CanToggleConnection)
        {
            var toggleBtn = new Button
            {
                Style = (Style)FindResource("FluentIconButtonStyle"),
                ToolTip = dev.IsConnected ? (vi ? "Ngắt kết nối" : "Disconnect") : (vi ? "Kết nối ngay" : "Connect"),
                Content = new TextBlock
                {
                    Text = dev.IsConnected ? "\uE8CD" : "\uE703",
                    FontFamily = (FontFamily)FindResource("FluentIconFont"),
                    FontSize = 12.5
                }
            };
            toggleBtn.Click += async (_, _) =>
            {
                toggleBtn.IsEnabled = false;
                var res = await _coordinator.ToggleConnectionAsync(dev);
                if (!res.Success && res.SuggestSettingsFallback)
                {
                    FooterStatusText.Text = res.Message;
                }
                toggleBtn.IsEnabled = true;
            };
            rightStack.Children.Add(toggleBtn);
        }

        var moreBtn = new Button
        {
            Style = (Style)FindResource("FluentIconButtonStyle"),
            Content = new TextBlock
            {
                Text = "\uE712",
                FontFamily = (FontFamily)FindResource("FluentIconFont"),
                FontSize = 12.5
            }
        };
        moreBtn.Click += (_, _) => OpenDeviceContextMenu(moreBtn, dev, vi);
        rightStack.Children.Add(moreBtn);

        Grid.SetColumn(rightStack, 2);
        topGrid.Children.Add(rightStack);
        Grid.SetRow(topGrid, 0);
        root.Children.Add(topGrid);

        // Bottom row: Battery Progress Bar (for connected devices with battery %)
        if (dev.IsConnected && dev.BatteryPercent.HasValue)
        {
            var bar = new BatteryBarControl
            {
                Percent = dev.BatteryPercent,
                ChargingState = dev.ChargingState,
                LowThreshold = low,
                CriticalThreshold = crit,
                Margin = new Thickness(0, 8, 0, 0)
            };
            Grid.SetRow(bar, 1);
            root.Children.Add(bar);
        }

        card.Child = root;
        return card;
    }

    private void OpenDeviceContextMenu(Button anchor, PeripheralDevice dev, bool vi)
    {
        var menu = new ContextMenu();
        var pinItem = new MenuItem { Header = dev.IsPinned ? (vi ? "Bỏ ghim khỏi khay" : "Unpin from tray") : (vi ? "Ghim lên khay hệ thống" : "Pin to tray icon") };
        pinItem.Click += async (_, _) => await _coordinator.PinDeviceToTrayAsync(dev.Id);
        menu.Items.Add(pinItem);

        var editItem = new MenuItem { Header = vi ? "Đổi tên / Đổi biểu tượng..." : "Rename / Icon..." };
        editItem.Click += async (_, _) =>
        {
            _suppressDeactivate = true;
            try
            {
                var dlg = new DeviceEditDialog(dev, _coordinator.ThemeService, _coordinator.Settings.Backdrop, vi) { Owner = this };
                if (dlg.ShowDialog() == true)
                {
                    await _coordinator.SaveDeviceCustomizationAsync(
                        dev.Id, dlg.ResultCustomName, dlg.ResultCustomKind, dlg.ResultIsHidden, dlg.ResultNotificationsEnabled);
                }
            }
            finally
            {
                _suppressDeactivate = false;
            }
        };
        menu.Items.Add(editItem);

        var histItem = new MenuItem { Header = vi ? "Xem lịch sử & ước lượng pin" : "View history & forecast" };
        histItem.Click += (_, _) =>
        {
            HideWithDebounce();
            _openHubAction(dev.Id);
        };
        menu.Items.Add(histItem);

        var muteItem = new MenuItem { Header = dev.NotificationsEnabled ? (vi ? "Tắt cảnh báo thiết bị này" : "Mute device alerts") : (vi ? "Bật lại cảnh báo" : "Unmute device alerts") };
        muteItem.Click += async (_, _) => await _coordinator.SetDeviceNotificationsAsync(dev.Id, !dev.NotificationsEnabled);
        menu.Items.Add(muteItem);

        menu.PlacementTarget = anchor;
        menu.IsOpen = true;
    }

    private async void OnRefreshClick(object sender, RoutedEventArgs e)
    {
        RefreshBtn.IsEnabled = false;
        await _coordinator.ScanNowAsync();
        RefreshBtn.IsEnabled = true;
    }

    private void OnToggleWidgetClick(object sender, RoutedEventArgs e) => _toggleWidgetAction();

    private void OnToggleTaskbarBarClick(object sender, RoutedEventArgs e)
        => _coordinator.UpdateSettings(s => s.TaskbarBarEnabled = !s.TaskbarBarEnabled);

    private void OnOpenHubClick(object sender, RoutedEventArgs e)
    {
        HideWithDebounce();
        _openHubAction(null);
    }

    private void OnEnableDemoClick(object sender, RoutedEventArgs e)
    {
        _coordinator.UpdateSettings(s => s.EnableDemoMode = true, rescan: true);
    }

    private void OnOpenWindowsBtClick(object sender, RoutedEventArgs e)
    {
        try { Process.Start(new ProcessStartInfo("ms-settings:bluetooth") { UseShellExecute = true }); } catch { }
    }
}
