using System.Windows;
using System.Windows.Controls;
using System.Windows.Media;
using PeripheralHub.App.Converters;
using PeripheralHub.Core.Models;

namespace PeripheralHub.App.Controls;

public partial class DeviceIconBadge : UserControl
{
    public static readonly DependencyProperty DeviceKindProperty =
        DependencyProperty.Register(nameof(DeviceKind), typeof(DeviceKind), typeof(DeviceIconBadge),
            new PropertyMetadata(DeviceKind.Generic, OnVisualChanged));

    public static readonly DependencyProperty IsConnectedProperty =
        DependencyProperty.Register(nameof(IsConnected), typeof(bool), typeof(DeviceIconBadge),
            new PropertyMetadata(true, OnVisualChanged));

    public static readonly DependencyProperty AccentBrushOverrideProperty =
        DependencyProperty.Register(nameof(AccentBrushOverride), typeof(Brush), typeof(DeviceIconBadge),
            new PropertyMetadata(null, OnVisualChanged));

    public DeviceKind DeviceKind
    {
        get => (DeviceKind)GetValue(DeviceKindProperty);
        set => SetValue(DeviceKindProperty, value);
    }

    public bool IsConnected
    {
        get => (bool)GetValue(IsConnectedProperty);
        set => SetValue(IsConnectedProperty, value);
    }

    public Brush? AccentBrushOverride
    {
        get => (Brush?)GetValue(AccentBrushOverrideProperty);
        set => SetValue(AccentBrushOverrideProperty, value);
    }

    public DeviceIconBadge()
    {
        InitializeComponent();
        Loaded += (_, _) => UpdateVisuals();
    }

    private static void OnVisualChanged(DependencyObject d, DependencyPropertyChangedEventArgs e)
    {
        if (d is DeviceIconBadge ctrl) ctrl.UpdateVisuals();
    }

    public void UpdateVisuals()
    {
        GlyphText.Text = DeviceGlyphHelper.GetGlyph(DeviceKind);
        StatusDot.Visibility = IsConnected ? Visibility.Visible : Visibility.Collapsed;
        if (AccentBrushOverride is not null)
        {
            StatusDot.Fill = AccentBrushOverride;
        }
        else
        {
            StatusDot.SetResourceReference(System.Windows.Shapes.Shape.FillProperty, "BatteryGoodBrush");
        }
    }
}
