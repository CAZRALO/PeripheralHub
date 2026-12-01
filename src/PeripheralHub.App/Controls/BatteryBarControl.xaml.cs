using System.Windows;
using System.Windows.Controls;
using System.Windows.Media.Animation;
using PeripheralHub.App.Converters;
using PeripheralHub.Core.Models;

namespace PeripheralHub.App.Controls;

public partial class BatteryBarControl : UserControl
{
    public static readonly DependencyProperty PercentProperty =
        DependencyProperty.Register(nameof(Percent), typeof(int?), typeof(BatteryBarControl),
            new PropertyMetadata(null, OnStateChanged));

    public static readonly DependencyProperty ChargingStateProperty =
        DependencyProperty.Register(nameof(ChargingState), typeof(ChargingState), typeof(BatteryBarControl),
            new PropertyMetadata(ChargingState.Unknown, OnStateChanged));

    public static readonly DependencyProperty LowThresholdProperty =
        DependencyProperty.Register(nameof(LowThreshold), typeof(int), typeof(BatteryBarControl),
            new PropertyMetadata(20, OnStateChanged));

    public static readonly DependencyProperty CriticalThresholdProperty =
        DependencyProperty.Register(nameof(CriticalThreshold), typeof(int), typeof(BatteryBarControl),
            new PropertyMetadata(10, OnStateChanged));

    public int? Percent
    {
        get => (int?)GetValue(PercentProperty);
        set => SetValue(PercentProperty, value);
    }

    public ChargingState ChargingState
    {
        get => (ChargingState)GetValue(ChargingStateProperty);
        set => SetValue(ChargingStateProperty, value);
    }

    public int LowThreshold
    {
        get => (int)GetValue(LowThresholdProperty);
        set => SetValue(LowThresholdProperty, value);
    }

    public int CriticalThreshold
    {
        get => (int)GetValue(CriticalThresholdProperty);
        set => SetValue(CriticalThresholdProperty, value);
    }

    public BatteryBarControl()
    {
        InitializeComponent();
        SizeChanged += (_, _) => UpdateBar(animate: false);
        Loaded += (_, _) => UpdateBar(animate: false);
    }

    private static void OnStateChanged(DependencyObject d, DependencyPropertyChangedEventArgs e)
    {
        if (d is BatteryBarControl bar) bar.UpdateBar(animate: true);
    }

    public void UpdateBar(bool animate)
    {
        double totalWidth = ActualWidth;
        if (totalWidth <= 0) return;

        double targetWidth = Percent.HasValue
            ? Math.Max(Percent.Value > 0 ? 6.0 : 0.0, totalWidth * Math.Clamp(Percent.Value, 0, 100) / 100.0)
            : 0.0;

        Fill.Background = DeviceGlyphHelper.GetBatteryBrush(Percent, ChargingState, LowThreshold, CriticalThreshold);

        if (animate && IsLoaded)
        {
            var anim = new DoubleAnimation(targetWidth, TimeSpan.FromMilliseconds(220))
            {
                EasingFunction = new CubicEase { EasingMode = EasingMode.EaseOut }
            };
            Fill.BeginAnimation(WidthProperty, anim);
        }
        else
        {
            Fill.BeginAnimation(WidthProperty, null);
            Fill.Width = targetWidth;
        }
    }
}
