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
        ItemsHost.Orientation = s.WidgetOrientation == WidgetOrientation.Vertical ? Orientation.Vertical : Orientation.Horizontal;
        ItemsHost.Children.Clear();

        var connected = _coordinator.Devices
            .Where(d => d.IsConnected && !d.IsHidden && d.BatteryPercent.HasValue)
            .Where(d => !s.WidgetShowOnlyLowBattery || d.BatteryPercent!.Value <= s.LowBatteryThreshold)
            .Take(5)
            .ToList();

        if (connected.Count == 0)
        {
            ItemsHost.Children.Add(new TextBlock
            {
                Text = _coordinator.LocalizationService.IsVietnamese ? "Tất cả pin ổn" : "All batteries OK",
                FontSize = 11.5,
                Foreground = (Brush)FindResource("TextSecondaryBrush"),
                Margin = new Thickness(4, 1, 4, 1)
            });
            return;
        }

        for (int i = 0; i < connected.Count; i++)
        {
            var dev = connected[i];
            int low = dev.CustomLowThreshold ?? s.LowBatteryThreshold;
            int crit = dev.CustomCriticalThreshold ?? s.CriticalBatteryThreshold;

            var pill = new StackPanel
            {
                Orientation = Orientation.Horizontal,
                Margin = s.WidgetOrientation == WidgetOrientation.Horizontal
                    ? new Thickness(i == 0 ? 2 : 8, 0, 2, 0)
                    : new Thickness(2, i == 0 ? 2 : 5, 2, 2)
            };

            pill.Children.Add(new TextBlock
            {
                Text = DeviceGlyphHelper.GetGlyph(dev.EffectiveKind),
                FontFamily = (FontFamily)FindResource("FluentIconFont"),
                FontSize = 13,
                Foreground = (Brush)FindResource("TextPrimaryBrush"),
                VerticalAlignment = VerticalAlignment.Center,
                Margin = new Thickness(0, 0, 5, 0)
            });

            pill.Children.Add(new TextBlock
            {
                Text = $"{dev.BatteryPercent}%{(dev.ChargingState == ChargingState.Charging ? "⚡" : "")}",
                FontSize = 12,
                FontWeight = FontWeights.SemiBold,
                Foreground = DeviceGlyphHelper.GetBatteryBrush(dev.BatteryPercent, dev.ChargingState, low, crit),
                VerticalAlignment = VerticalAlignment.Center
            });

            pill.ToolTip = $"{dev.DisplayName}: {dev.BatteryPercent}%";
            ItemsHost.Children.Add(pill);
        }
    }

    private void SetupContextMenu()
    {
        var menu = new ContextMenu();

        var orient = new MenuItem { Header = "Switch Horizontal / Vertical" };
        orient.Click += (_, _) => _coordinator.UpdateSettings(s =>
            s.WidgetOrientation = s.WidgetOrientation == WidgetOrientation.Horizontal
                ? WidgetOrientation.Vertical
                : WidgetOrientation.Horizontal);
        menu.Items.Add(orient);

        var lockItem = new MenuItem { Header = "Lock Click-Through" };
        lockItem.Click += (_, _) => _coordinator.UpdateSettings(s => s.WidgetLocked = !s.WidgetLocked);
        menu.Items.Add(lockItem);

        var openHub = new MenuItem { Header = "Open Device Hub" };
        openHub.Click += (_, _) => _openHubAction();
        menu.Items.Add(openHub);

        var hide = new MenuItem { Header = "Hide Widget" };
        hide.Click += (_, _) => _coordinator.UpdateSettings(s => s.WidgetEnabled = false);
        menu.Items.Add(hide);

        WidgetBorder.ContextMenu = menu;
    }

    private void OnDragStart(object sender, MouseButtonEventArgs e)
    {
        if (_coordinator.Settings.WidgetLocked || e.ChangedButton != MouseButton.Left) return;
        try { DragMove(); } catch { }
    }

    private void OnDragEnd(object sender, MouseButtonEventArgs e)
    {
        if (_coordinator.Settings.WidgetLocked) return;
        _coordinator.UpdateSettings(s =>
        {
            s.WidgetLeft = Left;
            s.WidgetTop = Top;
        });
    }
}
