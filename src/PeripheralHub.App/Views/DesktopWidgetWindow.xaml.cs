using System.Windows;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Media;
using PeripheralHub.App.Converters;
using PeripheralHub.App.Native;
using PeripheralHub.App.Services;
using PeripheralHub.Core.Models;

namespace PeripheralHub.App.Views;

public partial class DesktopWidgetWindow : Window
{
    private readonly DeviceMonitorCoordinator _coordinator;
    private readonly Action _openHubAction;
    private Point _dragStartScreen;
    private bool _mouseDown;
    private string _lastWidgetSignature = string.Empty;

    internal DesktopWidgetWindow(DeviceMonitorCoordinator coordinator, Action openHubAction)
    {
        _coordinator = coordinator;
        _openHubAction = openHubAction;
        InitializeComponent();

        SourceInitialized += (_, _) => ApplyWindowFlags();
        Loaded += (_, _) =>
        {
            RestorePosition();
            Rebuild();
        };

        _coordinator.DevicesUpdated += () =>
        {
            if (IsVisible) Rebuild();
        };
        _coordinator.SettingsChanged += () =>
        {
            ApplyWindowFlags();
            if (IsVisible) Rebuild();
        };

        SetupContextMenu();
    }

    public void SyncVisibility()
    {
        if (_coordinator.Settings.WidgetEnabled)
        {
            if (!IsVisible)
            {
                Show();
                RestorePosition();
            }
            ApplyWindowFlags();
            Rebuild();
        }
        else if (IsVisible)
        {
            Hide();
        }
    }

    private void ApplyWindowFlags()
    {
        DwmHelper.SetToolWindow(this, noActivate: true, clickThrough: _coordinator.Settings.WidgetLocked);
        WidgetBorder.Opacity = Math.Clamp(_coordinator.Settings.WidgetOpacity, 0.35, 1.0);
    }

    private void RestorePosition()
    {
        if (_coordinator.Settings.WidgetLeft is { } l && _coordinator.Settings.WidgetTop is { } t)
        {
            double maxW = SystemParameters.VirtualScreenLeft + SystemParameters.VirtualScreenWidth - 120;
            double maxH = SystemParameters.VirtualScreenTop + SystemParameters.VirtualScreenHeight - 40;
            Left = Math.Clamp(l, SystemParameters.VirtualScreenLeft, maxW);
            Top = Math.Clamp(t, SystemParameters.VirtualScreenTop, maxH);
        }
        else
        {
            Point pt = ShellPositioningService.GetCornerPositionDips(OverlayCorner.TopRight, 260, 44, margin: 20);
            Left = pt.X;
            Top = pt.Y;
        }
    }

    private void Rebuild()
    {
        var s = _coordinator.Settings;
        bool vi = _coordinator.LocalizationService.IsVietnamese;
        ItemsHost.Orientation = s.WidgetOrientation == WidgetOrientation.Vertical ? Orientation.Vertical : Orientation.Horizontal;

        var connected = _coordinator.Devices
            .Where(d => d.IsConnected && !d.IsHidden && d.BatteryPercent.HasValue)
            .Where(d => !s.WidgetShowOnlyLowBattery || d.BatteryPercent!.Value <= s.LowBatteryThreshold)
            .Take(5)
            .ToList();

        if (connected.Count == 0 && !s.WidgetShowOnlyLowBattery)
        {
            connected = _coordinator.Devices
                .Where(d => d.IsConnected && !d.IsHidden)
                .Take(4)
                .ToList();
        }

        string sig = $"{vi}|{s.WidgetOrientation}|{s.WidgetShowOnlyLowBattery}|{s.TaskbarBarShowDeviceName}|{s.LowBatteryThreshold}|{s.CriticalBatteryThreshold}|" +
                     string.Join(';', connected.Select(d => $"{d.Id}={d.DisplayName}:{d.BatteryPercent}:{(int)d.ChargingState}"));
        if (sig == _lastWidgetSignature && ItemsHost.Children.Count > 0)
            return;
        _lastWidgetSignature = sig;

        ItemsHost.Children.Clear();

        if (connected.Count == 0)
        {
            ItemsHost.Children.Add(new TextBlock
            {
                Text = s.WidgetShowOnlyLowBattery
                    ? (vi ? "Tất cả pin ổn" : "All batteries OK")
                    : (vi ? "Chưa có thiết bị kết nối" : "No connected devices"),
                FontSize = 11.5,
                Foreground = (Brush)FindResource("TextSecondaryBrush"),
                Margin = new Thickness(4, 1, 4, 1)
            });
            return;
        }

        Brush primaryBrush = (Brush)FindResource("TextPrimaryBrush");
        Brush secondaryBrush = (Brush)FindResource("TextSecondaryBrush");
        Brush dividerBrush = (Brush)FindResource("DividerBrush");

        for (int i = 0; i < connected.Count; i++)
        {
            var dev = connected[i];
            int low = dev.CustomLowThreshold ?? s.LowBatteryThreshold;
            int crit = dev.CustomCriticalThreshold ?? s.CriticalBatteryThreshold;

            var chip = new StackPanel
            {
                Margin = s.WidgetOrientation == WidgetOrientation.Horizontal
                    ? new Thickness(i == 0 ? 2 : 9, 0, 2, 0)
                    : new Thickness(2, i == 0 ? 2 : 6, 2, 2)
            };

            var row = new StackPanel { Orientation = Orientation.Horizontal };
            row.Children.Add(new TextBlock
            {
                Text = DeviceGlyphHelper.GetGlyph(dev.EffectiveKind),
                FontFamily = (FontFamily)FindResource("FluentIconFont"),
                FontSize = 13,
                Foreground = primaryBrush,
                VerticalAlignment = VerticalAlignment.Center,
                Margin = new Thickness(0, 0, 5, 0)
            });

            if (s.TaskbarBarShowDeviceName)
            {
                row.Children.Add(new TextBlock
                {
                    Text = dev.DisplayName,
                    FontSize = 11.5,
                    FontWeight = FontWeights.SemiBold,
                    Foreground = primaryBrush,
                    MaxWidth = 88,
                    TextTrimming = TextTrimming.CharacterEllipsis,
                    VerticalAlignment = VerticalAlignment.Center,
                    Margin = new Thickness(0, 0, 5, 0)
                });
            }

            Brush statusBrush = dev.BatteryPercent.HasValue
                ? DeviceGlyphHelper.GetBatteryBrush(dev.BatteryPercent, dev.ChargingState, low, crit)
                : new SolidColorBrush(Color.FromRgb(34, 197, 94));

            if (dev.BatteryPercent is { } pct)
            {
                row.Children.Add(new TextBlock
                {
                    Text = $"{pct}%{(dev.ChargingState == ChargingState.Charging ? "⚡" : "")}",
                    FontSize = 12,
                    FontWeight = FontWeights.Bold,
                    Foreground = statusBrush,
                    VerticalAlignment = VerticalAlignment.Center
                });
                chip.Children.Add(row);

                var bar = new Grid { Height = 2, Margin = new Thickness(0, 2, 0, 0) };
                int fw = Math.Clamp(pct, 4, 100);
                bar.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(fw, GridUnitType.Star) });
                bar.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(Math.Max(0, 100 - fw), GridUnitType.Star) });
                var track = new Border { Background = dividerBrush, CornerRadius = new CornerRadius(1) };
                Grid.SetColumnSpan(track, 2);
                bar.Children.Add(track);
                var fill = new Border { Background = statusBrush, CornerRadius = new CornerRadius(1) };
                Grid.SetColumn(fill, 0);
                bar.Children.Add(fill);
                chip.Children.Add(bar);

                chip.ToolTip = $"{dev.DisplayName} [{dev.TransportBadge}]: {pct}%";
            }
            else
            {
                row.Children.Add(new TextBlock
                {
                    Text = dev.TransportBadge,
                    FontSize = 11,
                    FontWeight = FontWeights.SemiBold,
                    Foreground = secondaryBrush,
                    VerticalAlignment = VerticalAlignment.Center
                });
                chip.Children.Add(row);
                chip.ToolTip = $"{dev.DisplayName} [{dev.TransportBadge}]: {(vi ? "Đang kết nối" : "Connected")}";
            }

            ItemsHost.Children.Add(chip);
        }
    }

    private void SetupContextMenu()
    {
        var menu = new ContextMenu();
        WidgetBorder.ContextMenu = menu;
        WidgetBorder.ContextMenuOpening += (_, _) => PopulateContextMenu(menu);
        PopulateContextMenu(menu);
    }

    private void PopulateContextMenu(ContextMenu menu)
    {
        menu.Items.Clear();
        bool vi = _coordinator.LocalizationService.IsVietnamese;
        var s = _coordinator.Settings;

        var orient = new MenuItem
        {
            Header = s.WidgetOrientation == WidgetOrientation.Horizontal
                ? (vi ? "Chuyển sang bố cục Dọc" : "Switch to Vertical Layout")
                : (vi ? "Chuyển sang bố cục Ngang" : "Switch to Horizontal Layout")
        };
        orient.Click += (_, _) => _coordinator.UpdateSettings(cfg =>
            cfg.WidgetOrientation = cfg.WidgetOrientation == WidgetOrientation.Horizontal
                ? WidgetOrientation.Vertical
                : WidgetOrientation.Horizontal);
        menu.Items.Add(orient);

        var lockItem = new MenuItem
        {
            Header = vi ? "Khóa vị trí (Xuyên chuột)" : "Lock Position (Click-Through)",
            IsCheckable = true,
            IsChecked = s.WidgetLocked
        };
        lockItem.Click += (_, _) => _coordinator.UpdateSettings(cfg => cfg.WidgetLocked = !cfg.WidgetLocked);
        menu.Items.Add(lockItem);

        var lowOnlyItem = new MenuItem
        {
            Header = vi ? "Chỉ hiện thiết bị pin yếu" : "Show Only Low-Battery Devices",
            IsCheckable = true,
            IsChecked = s.WidgetShowOnlyLowBattery
        };
        lowOnlyItem.Click += (_, _) => _coordinator.UpdateSettings(cfg => cfg.WidgetShowOnlyLowBattery = !cfg.WidgetShowOnlyLowBattery);
        menu.Items.Add(lowOnlyItem);

        menu.Items.Add(new Separator());

        var openHub = new MenuItem { Header = vi ? "Mở Device Hub" : "Open Device Hub" };
        openHub.Click += (_, _) => _openHubAction();
        menu.Items.Add(openHub);

        var hide = new MenuItem { Header = vi ? "Ẩn Widget" : "Hide Widget" };
        hide.Click += (_, _) => _coordinator.UpdateSettings(cfg => cfg.WidgetEnabled = false);
        menu.Items.Add(hide);
    }

    private void OnDragStart(object sender, MouseButtonEventArgs e)
    {
        if (_coordinator.Settings.WidgetLocked || e.ChangedButton != MouseButton.Left) return;
        if (e.ClickCount == 2)
        {
            _mouseDown = false;
            _openHubAction();
            e.Handled = true;
            return;
        }

        _mouseDown = true;
        _dragStartScreen = PointToScreen(e.GetPosition(this));
    }

    private void OnMouseMove(object sender, MouseEventArgs e)
    {
        if (!_mouseDown || _coordinator.Settings.WidgetLocked || e.LeftButton != MouseButtonState.Pressed) return;
        Point now = PointToScreen(e.GetPosition(this));
        if (Math.Abs(now.X - _dragStartScreen.X) <= 5 && Math.Abs(now.Y - _dragStartScreen.Y) <= 5)
            return;

        _mouseDown = false;
        try
        {
            DragMove();
            _coordinator.UpdateSettings(s =>
            {
                s.WidgetLeft = Left;
                s.WidgetTop = Top;
            });
        }
        catch { }
    }

    private void OnDragEnd(object sender, MouseButtonEventArgs e)
    {
        _mouseDown = false;
    }
}
