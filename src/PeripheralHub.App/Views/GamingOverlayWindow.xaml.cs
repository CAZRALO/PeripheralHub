using System.Windows;
using System.Windows.Controls;
using System.Windows.Media;
using System.Windows.Media.Animation;
using System.Windows.Threading;
using PeripheralHub.App.Controls;
using PeripheralHub.App.Converters;
using PeripheralHub.App.Native;
using PeripheralHub.App.Services;
using PeripheralHub.Core.Models;

namespace PeripheralHub.App.Views;

public partial class GamingOverlayWindow : Window
{
    private readonly DeviceMonitorCoordinator _coordinator;
    private readonly DispatcherTimer _autoHideTimer;
    private int _showSeq;

    internal GamingOverlayWindow(DeviceMonitorCoordinator coordinator)
    {
        _coordinator = coordinator;
        InitializeComponent();
        _autoHideTimer = new DispatcherTimer();
        _autoHideTimer.Tick += (_, _) =>
        {
            _autoHideTimer.Stop();
            FadeOutAndHide();
        };

        SourceInitialized += (_, _) =>
        {
            DwmHelper.SetToolWindow(this, noActivate: true, clickThrough: true);
        };
    }

    public void ShowOverlay()
    {
        _showSeq++;
        RebuildRows();
        UpdateLayout();
        Measure(new Size(Width, 400));
        double estH = Math.Max(90, DesiredSize.Height);

        Point corner = ShellPositioningService.GetCornerPositionDips(_coordinator.Settings.OverlayCorner, Width, estH, margin: 22);
        Left = corner.X;
        Top = corner.Y;

        _autoHideTimer.Stop();
        _autoHideTimer.Interval = TimeSpan.FromSeconds(Math.Clamp(_coordinator.Settings.OverlayDurationSeconds, 2, 12));
        _autoHideTimer.Start();

        BeginAnimation(OpacityProperty, null);
        Opacity = 1;
        Show();
        DwmHelper.SetToolWindow(this, noActivate: true, clickThrough: true);
        BeginAnimation(OpacityProperty, new DoubleAnimation(0.05, 1, TimeSpan.FromMilliseconds(160)) { FillBehavior = FillBehavior.Stop });
    }

    private void FadeOutAndHide()
    {
        int seq = _showSeq;
        var fade = new DoubleAnimation(1, 0, TimeSpan.FromMilliseconds(220)) { FillBehavior = FillBehavior.Stop };
        fade.Completed += (_, _) =>
        {
            if (seq == _showSeq)
            {
                Opacity = 0;
                Hide();
            }
        };
        BeginAnimation(OpacityProperty, fade);
    }

    private void RebuildRows()
    {
        RowsHost.Children.Clear();
        bool vi = _coordinator.LocalizationService.IsVietnamese;
        var connected = _coordinator.Devices.Where(d => d.IsConnected && !d.IsHidden && d.BatteryPercent.HasValue).Take(5).ToList();
        if (connected.Count == 0)
        {
            connected = _coordinator.Devices.Where(d => d.IsConnected && !d.IsHidden).Take(4).ToList();
        }

        if (connected.Count == 0)
        {
            RowsHost.Children.Add(new TextBlock
            {
                Text = vi ? "Không có thiết bị đang kết nối" : "No active peripherals connected",
                FontSize = 12,
                Foreground = (Brush)FindResource("TextSecondaryBrush")
            });
            return;
        }

        foreach (var dev in connected)
        {
            int low = dev.CustomLowThreshold ?? _coordinator.Settings.LowBatteryThreshold;
            int crit = dev.CustomCriticalThreshold ?? _coordinator.Settings.CriticalBatteryThreshold;

            var row = new Grid { Margin = new Thickness(0, 0, 0, 7) };
            row.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
            row.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });

            var top = new Grid();
            top.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
            top.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
            top.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });

            top.Children.Add(new TextBlock
            {
                Text = DeviceGlyphHelper.GetGlyph(dev.EffectiveKind),
                FontFamily = (FontFamily)FindResource("FluentIconFont"),
                FontSize = 13,
                Foreground = (Brush)FindResource("TextPrimaryBrush"),
                Margin = new Thickness(0, 0, 7, 0),
                VerticalAlignment = VerticalAlignment.Center
            });

            var nameTxt = new TextBlock
            {
                Text = dev.DisplayName,
                FontSize = 12.5,
                FontWeight = FontWeights.SemiBold,
                TextTrimming = TextTrimming.CharacterEllipsis,
                Foreground = (Brush)FindResource("TextPrimaryBrush"),
                VerticalAlignment = VerticalAlignment.Center
            };
            Grid.SetColumn(nameTxt, 1);
            top.Children.Add(nameTxt);

            string remStr = dev.EstimatedRemaining is { } est ? $" · {DeviceGlyphHelper.FormatRemaining(est, vi)}" : string.Empty;
            var pctTxt = new TextBlock
            {
                Text = dev.BatteryPercent.HasValue
                    ? $"{dev.BatteryPercent}%{(dev.ChargingState == ChargingState.Charging ? " ⚡" : "")}{remStr}"
                    : dev.TransportBadge,
                FontSize = 12.5,
                FontWeight = FontWeights.Bold,
                Foreground = dev.BatteryPercent.HasValue
                    ? DeviceGlyphHelper.GetBatteryBrush(dev.BatteryPercent, dev.ChargingState, low, crit)
                    : (Brush)FindResource("TextSecondaryBrush"),
                VerticalAlignment = VerticalAlignment.Center
            };
            Grid.SetColumn(pctTxt, 2);
            top.Children.Add(pctTxt);

            Grid.SetRow(top, 0);
            row.Children.Add(top);

            if (dev.BatteryPercent.HasValue)
            {
                var bar = new BatteryBarControl
                {
                    Percent = dev.BatteryPercent,
                    ChargingState = dev.ChargingState,
                    LowThreshold = low,
                    CriticalThreshold = crit,
                    Margin = new Thickness(0, 4, 0, 0)
                };
                Grid.SetRow(bar, 1);
                row.Children.Add(bar);
            }

            RowsHost.Children.Add(row);
        }
    }
}
