using System.Windows;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Media;
using System.Windows.Shapes;
using PeripheralHub.Core.Models;

namespace PeripheralHub.App.Controls;

public partial class BatteryHistoryChartControl : UserControl
{
    private IReadOnlyList<BatteryReading> _readings = Array.Empty<BatteryReading>();
    private int _lowThreshold = 20;
    private readonly List<(Point Pt, BatteryReading Reading)> _plottedPoints = new();
    private Line? _hoverGuide;
    private Ellipse? _hoverDot;

    public BatteryHistoryChartControl()
    {
        InitializeComponent();
        SizeChanged += (_, _) => Redraw();
    }

    public void SetData(IReadOnlyList<BatteryReading> readings, int lowThreshold, string emptyText)
    {
        _readings = readings;
        _lowThreshold = lowThreshold;
        EmptyStateText.Text = emptyText;
        Redraw();
    }

    public void Redraw()
    {
        ChartCanvas.Children.Clear();
        _plottedPoints.Clear();
        HoverTooltip.Visibility = Visibility.Collapsed;

        double w = ChartCanvas.ActualWidth;
        double h = ChartCanvas.ActualHeight;
        if (w < 80 || h < 60) return;

        if (_readings.Count == 0)
        {
            EmptyStateText.Visibility = Visibility.Visible;
            return;
        }
        EmptyStateText.Visibility = Visibility.Collapsed;

        const double padLeft = 36;
        const double padRight = 14;
        const double padTop = 14;
        const double padBottom = 26;
        double plotW = w - padLeft - padRight;
        double plotH = h - padTop - padBottom;
        if (plotW <= 10 || plotH <= 10) return;

        Brush gridBrush = TryFindResource("DividerBrush") as Brush ?? Brushes.Gray;
        Brush textBrush = TryFindResource("TextTertiaryBrush") as Brush ?? Brushes.Gray;
        Brush accentBrush = TryFindResource("AppAccentBrush") as Brush ?? Brushes.DodgerBlue;
        Brush warnBrush = TryFindResource("BatteryCriticalBrush") as Brush ?? Brushes.Red;
        Brush chargeBrush = TryFindResource("BatteryGoodBrush") as Brush ?? Brushes.Green;

        // Horizontal grid lines (0, 25, 50, 75, 100%)
        foreach (int level in new[] { 0, 25, 50, 75, 100 })
        {
            double y = padTop + plotH * (1.0 - level / 100.0);
            ChartCanvas.Children.Add(new Line
            {
                X1 = padLeft,
                X2 = w - padRight,
                Y1 = y,
                Y2 = y,
                Stroke = gridBrush,
                StrokeThickness = 1
            });

            var lbl = new TextBlock
            {
                Text = $"{level}%",
                FontSize = 10.5,
                Foreground = textBrush
            };
            Canvas.SetLeft(lbl, 2);
            Canvas.SetTop(lbl, y - 7);
            ChartCanvas.Children.Add(lbl);
        }

        // Low-threshold dashed guide
        double lowY = padTop + plotH * (1.0 - Math.Clamp(_lowThreshold, 0, 100) / 100.0);
        ChartCanvas.Children.Add(new Line
        {
            X1 = padLeft,
            X2 = w - padRight,
            Y1 = lowY,
            Y2 = lowY,
            Stroke = warnBrush,
            StrokeThickness = 1,
            StrokeDashArray = new DoubleCollection { 4, 3 },
            Opacity = 0.65
        });

        DateTimeOffset minT = _readings[0].TimestampUtc;
        DateTimeOffset maxT = _readings[^1].TimestampUtc;
        double spanSec = Math.Max(60.0, (maxT - minT).TotalSeconds);

        // X-axis labels (start, mid, end)
        for (int i = 0; i < 3; i++)
        {
            double frac = i * 0.5;
            DateTimeOffset t = minT.AddSeconds(spanSec * frac).ToLocalTime();
            var lbl = new TextBlock
            {
                Text = spanSec > 86400 ? t.ToString("dd/MM HH:mm") : t.ToString("HH:mm"),
                FontSize = 10.5,
                Foreground = textBrush
            };
            double x = padLeft + plotW * frac;
            if (i == 2) x -= 42;
            else if (i == 1) x -= 20;
            Canvas.SetLeft(lbl, Math.Max(padLeft, x));
            Canvas.SetTop(lbl, h - padBottom + 5);
            ChartCanvas.Children.Add(lbl);
        }

        // Build points
        foreach (var r in _readings)
        {
            double x = _readings.Count == 1
                ? padLeft + plotW * 0.5
                : padLeft + plotW * ((r.TimestampUtc - minT).TotalSeconds / spanSec);
            double y = padTop + plotH * (1.0 - Math.Clamp(r.BatteryPercent, 0, 100) / 100.0);
            _plottedPoints.Add((new Point(x, y), r));
        }

        // Highlight charging spans
        for (int i = 0; i < _plottedPoints.Count - 1; i++)
        {
            if (_plottedPoints[i].Reading.ChargingState is ChargingState.Charging or ChargingState.Full)
            {
                double x1 = _plottedPoints[i].Pt.X;
                double x2 = _plottedPoints[i + 1].Pt.X;
                if (x2 > x1)
                {
                    var rect = new Rectangle
                    {
                        Width = Math.Max(2, x2 - x1),
                        Height = plotH,
                        Fill = chargeBrush,
                        Opacity = 0.10
                    };
                    Canvas.SetLeft(rect, x1);
                    Canvas.SetTop(rect, padTop);
                    ChartCanvas.Children.Add(rect);
                }
            }
        }

        if (_plottedPoints.Count >= 2)
        {
            // Area fill polygon
            var areaFig = new PathFigure { StartPoint = new Point(_plottedPoints[0].Pt.X, padTop + plotH) };
            foreach (var p in _plottedPoints)
                areaFig.Segments.Add(new LineSegment(p.Pt, true));
            areaFig.Segments.Add(new LineSegment(new Point(_plottedPoints[^1].Pt.X, padTop + plotH), true));
            areaFig.IsClosed = true;

            Color accentCol = (accentBrush as SolidColorBrush)?.Color ?? Color.FromRgb(0, 103, 192);
            var areaBrush = new LinearGradientBrush(
                Color.FromArgb(85, accentCol.R, accentCol.G, accentCol.B),
                Color.FromArgb(6, accentCol.R, accentCol.G, accentCol.B),
                90);

            ChartCanvas.Children.Add(new Path
            {
                Data = new PathGeometry([areaFig]),
                Fill = areaBrush
            });

            // Stroke polyline
            var poly = new Polyline
            {
                Stroke = accentBrush,
                StrokeThickness = 2.2,
                StrokeLineJoin = PenLineJoin.Round
            };
            foreach (var p in _plottedPoints)
                poly.Points.Add(p.Pt);
            ChartCanvas.Children.Add(poly);

            if (_plottedPoints.Count <= 40)
            {
                foreach (var p in _plottedPoints)
                {
                    var marker = new Ellipse { Width = 5, Height = 5, Fill = accentBrush };
                    Canvas.SetLeft(marker, p.Pt.X - 2.5);
                    Canvas.SetTop(marker, p.Pt.Y - 2.5);
                    ChartCanvas.Children.Add(marker);
                }
            }
        }
        else if (_plottedPoints.Count == 1)
        {
            var dot = new Ellipse { Width = 8, Height = 8, Fill = accentBrush };
            Canvas.SetLeft(dot, _plottedPoints[0].Pt.X - 4);
            Canvas.SetTop(dot, _plottedPoints[0].Pt.Y - 4);
            ChartCanvas.Children.Add(dot);
        }

        int minPct = _readings.Min(r => r.BatteryPercent);
        int maxPct = _readings.Max(r => r.BatteryPercent);
        var minMaxLbl = new TextBlock
        {
            Text = $"Min {minPct}% · Max {maxPct}%",
            FontSize = 10.5,
            FontWeight = FontWeights.SemiBold,
            Foreground = textBrush
        };
        Canvas.SetRight(minMaxLbl, padRight);
        Canvas.SetTop(minMaxLbl, 0);
        ChartCanvas.Children.Add(minMaxLbl);

        _hoverGuide = new Line
        {
            Y1 = padTop,
            Y2 = padTop + plotH,
            Stroke = textBrush,
            StrokeThickness = 1,
            StrokeDashArray = new DoubleCollection { 2, 2 },
            Visibility = Visibility.Collapsed
        };
        ChartCanvas.Children.Add(_hoverGuide);

        _hoverDot = new Ellipse
        {
            Width = 9,
            Height = 9,
            Fill = accentBrush,
            Stroke = Brushes.White,
            StrokeThickness = 1.5,
            Visibility = Visibility.Collapsed
        };
        ChartCanvas.Children.Add(_hoverDot);
    }

    private void OnMouseMove(object sender, MouseEventArgs e)
    {
        if (_plottedPoints.Count == 0 || _hoverGuide is null || _hoverDot is null) return;

        Point pos = e.GetPosition(ChartCanvas);
        var nearest = _plottedPoints.MinBy(p => Math.Abs(p.Pt.X - pos.X));

        _hoverGuide.X1 = nearest.Pt.X;
        _hoverGuide.X2 = nearest.Pt.X;
        _hoverGuide.Visibility = Visibility.Visible;

        Canvas.SetLeft(_hoverDot, nearest.Pt.X - 4.5);
        Canvas.SetTop(_hoverDot, nearest.Pt.Y - 4.5);
        _hoverDot.Visibility = Visibility.Visible;

        string stateTag = nearest.Reading.ChargingState == ChargingState.Charging ? " ⚡" : "";
        string mvTag = nearest.Reading.VoltageMillivolts is { } mv ? $" ({mv}mV)" : "";
        TooltipPercentText.Text = $"{nearest.Reading.BatteryPercent}%{stateTag}{mvTag}";
        TooltipTimeText.Text = nearest.Reading.TimestampUtc.ToLocalTime().ToString("dd/MM HH:mm");

        double tx = Math.Clamp(nearest.Pt.X + 10, 8, Math.Max(8, ChartCanvas.ActualWidth - 115));
        double ty = Math.Clamp(nearest.Pt.Y - 38, 4, Math.Max(4, ChartCanvas.ActualHeight - 48));
        HoverTooltip.Margin = new Thickness(tx, ty, 0, 0);
        HoverTooltip.Visibility = Visibility.Visible;
    }

    private void OnMouseLeave(object sender, MouseEventArgs e)
    {
        if (_hoverGuide is not null) _hoverGuide.Visibility = Visibility.Collapsed;
        if (_hoverDot is not null) _hoverDot.Visibility = Visibility.Collapsed;
        HoverTooltip.Visibility = Visibility.Collapsed;
    }
}
