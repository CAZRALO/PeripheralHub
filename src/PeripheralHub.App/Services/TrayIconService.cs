using System.Globalization;
using System.Runtime.InteropServices;
using System.Windows;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using PeripheralHub.App.Native;
using PeripheralHub.Core.Models;

namespace PeripheralHub.App.Services;

/// <summary>
/// Renders DPI-sharp dynamic system tray icons (Numeric %, Battery Gauge, Ring Gauge)
/// using WPF DrawingVisual + RenderTargetBitmap -> Win32 CreateIconIndirect with zero GDI leaks.
/// </summary>
internal sealed class TrayIconService : IDisposable
{
    [StructLayout(LayoutKind.Sequential)]
    private struct ICONINFO
    {
        public bool fIcon;
        public int xHotspot;
        public int yHotspot;
        public IntPtr hbmMask;
        public IntPtr hbmColor;
    }

    [DllImport("user32.dll", SetLastError = true)]
    private static extern IntPtr CreateIconIndirect(ref ICONINFO piconinfo);

    [DllImport("user32.dll", SetLastError = true)]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool DestroyIcon(IntPtr hIcon);

    [DllImport("gdi32.dll", SetLastError = true)]
    private static extern IntPtr CreateBitmap(int nWidth, int nHeight, uint cPlanes, uint cBitsPerPel, IntPtr lpvBits);

    [DllImport("gdi32.dll", SetLastError = true)]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool DeleteObject(IntPtr hObject);

    [DllImport("gdi32.dll", SetLastError = true)]
    private static extern IntPtr CreateDIBSection(IntPtr hdc, ref BITMAPINFO pbmi, uint iUsage, out IntPtr ppvBits, IntPtr hSection, uint dwOffset);

    [StructLayout(LayoutKind.Sequential)]
    private struct BITMAPINFO
    {
        public uint biSize;
        public int biWidth;
        public int biHeight;
        public ushort biPlanes;
        public ushort biBitCount;
        public uint biCompression;
        public uint biSizeImage;
        public int biXPelsPerMeter;
        public int biYPelsPerMeter;
        public uint biClrUsed;
        public uint biClrImportant;
    }

    private readonly TrayIconNative _native;
    private IntPtr _currentHIcon;
    private (int? Pct, bool Charging, TrayIconStyle Style, bool DarkFg, int Low, int Crit, string Tooltip)? _lastRenderedState;

    public TrayIconService(TrayIconNative native)
    {
        _native = native;
    }

    public void UpdateTray(
        PeripheralDevice? targetDevice,
        IReadOnlyList<PeripheralDevice> allConnected,
        TrayIconStyle style,
        TrayContrastMode contrast,
        bool systemTrayIsLight,
        int lowThreshold,
        int criticalThreshold,
        bool isVietnamese = false)
    {
        bool darkForeground = contrast switch
        {
            TrayContrastMode.DarkText => true,
            TrayContrastMode.LightText => false,
            _ => systemTrayIsLight
        };

        int? percent = targetDevice?.BatteryPercent;
        bool isCharging = targetDevice?.ChargingState is ChargingState.Charging or ChargingState.Full;
        string tooltip = BuildTooltip(targetDevice, allConnected, isVietnamese);

        var nextState = (percent, isCharging, style, darkForeground, lowThreshold, criticalThreshold, tooltip);
        if (_currentHIcon != IntPtr.Zero && _lastRenderedState == nextState)
            return;

        _lastRenderedState = nextState;
        IntPtr newIcon = RenderIconHandle(percent, isCharging, style, darkForeground, lowThreshold, criticalThreshold);

        IntPtr oldIcon = _currentHIcon;
        _currentHIcon = newIcon;
        _native.SetIcon(newIcon, tooltip);

        if (oldIcon != IntPtr.Zero)
            DestroyIcon(oldIcon);
    }

    private static string BuildTooltip(PeripheralDevice? target, IReadOnlyList<PeripheralDevice> connected, bool vi)
    {
        if (connected.Count == 0)
            return vi ? "Peripheral Hub — Chưa có thiết bị đang kết nối" : "Peripheral Hub — No active battery devices";

        if (connected.Count == 1 && target is not null)
        {
            string pctStr = target.BatteryPercent.HasValue
                ? $"{target.BatteryPercent}%"
                : (vi ? "Đang kết nối" : "Online");
            string chg = target.ChargingState == ChargingState.Charging ? " ⚡" : "";
            string tipSingle = $"{target.DisplayName}: {pctStr}{chg}";
            return tipSingle.Length <= 125 ? tipSingle : tipSingle[..125];
        }

        var parts = connected
            .Where(d => d.BatteryPercent.HasValue)
            .Take(4)
            .Select(d => $"{ShortName(d.DisplayName)} {d.BatteryPercent}%{(d.ChargingState == ChargingState.Charging ? "⚡" : "")}");

        string joined = string.Join(" · ", parts);
        if (string.IsNullOrWhiteSpace(joined))
            joined = vi ? $"Peripheral Hub ({connected.Count} đang kết nối)" : $"Peripheral Hub ({connected.Count} connected)";

        return joined.Length <= 125 ? joined : joined[..125];
    }

    private static string ShortName(string name)
    {
        var words = name.Split(' ', StringSplitOptions.RemoveEmptyEntries);
        return words.Length <= 2 ? name : $"{words[0]} {words[1]}";
    }

    private static IntPtr RenderIconHandle(
        int? percent,
        bool isCharging,
        TrayIconStyle style,
        bool darkForeground,
        int lowThreshold,
        int criticalThreshold)
    {
        const int size = 32; // Crisp at 100%-200% DPI scaling
        var visual = new DrawingVisual();

        using (DrawingContext dc = visual.RenderOpen())
        {
            Color fgColor = darkForeground ? Color.FromRgb(24, 24, 28) : Colors.White;
            Color statusColor = !percent.HasValue
                ? Color.FromRgb(140, 145, 155)
                : isCharging
                    ? Color.FromRgb(40, 175, 255)
                    : percent.Value <= criticalThreshold
                        ? Color.FromRgb(255, 76, 88)
                        : percent.Value <= lowThreshold
                            ? Color.FromRgb(255, 185, 0)
                            : Color.FromRgb(76, 217, 100);

            if (style == TrayIconStyle.NumericPercent)
            {
                string text = percent.HasValue ? (percent.Value == 100 ? "100" : $"{percent.Value}") : "--";
                double fontSize = text.Length >= 3 ? 16.5 : 21.0;

                var ft = new FormattedText(
                    text,
                    CultureInfo.InvariantCulture,
                    FlowDirection.LeftToRight,
                    new Typeface(new FontFamily("Segoe UI Variable Text, Segoe UI"), FontStyles.Normal, FontWeights.Bold, FontStretches.Normal),
                    fontSize,
                    new SolidColorBrush(fgColor),
                    1.0);

                double x = (size - ft.Width) * 0.5;
                double y = (size - ft.Height) * 0.5 - 2.0;
                dc.DrawText(ft, new Point(x, y));

                // Status accent pill bar at bottom
                var trackBrush = new SolidColorBrush(Color.FromArgb(65, fgColor.R, fgColor.G, fgColor.B));
                dc.DrawRoundedRectangle(trackBrush, null, new Rect(3, 26.5, 26, 3.5), 1.75, 1.75);

                double fillW = percent.HasValue ? Math.Max(3.5, 26.0 * Math.Clamp(percent.Value, 0, 100) / 100.0) : 8.0;
                dc.DrawRoundedRectangle(new SolidColorBrush(statusColor), null, new Rect(3, 26.5, fillW, 3.5), 1.75, 1.75);
            }
            else if (style == TrayIconStyle.BatteryGauge)
            {
                var pen = new Pen(new SolidColorBrush(fgColor), 2.2);
                dc.DrawRoundedRectangle(null, pen, new Rect(3, 8, 23, 16), 3, 3);
                dc.DrawRoundedRectangle(new SolidColorBrush(fgColor), null, new Rect(27, 12.5, 2.5, 7), 1, 1);

                double ratio = percent.HasValue ? Math.Clamp(percent.Value, 0, 100) / 100.0 : 0.4;
                double fillW = Math.Max(2.5, 17.5 * ratio);
                dc.DrawRoundedRectangle(new SolidColorBrush(statusColor), null, new Rect(5.8, 10.8, fillW, 10.4), 1.5, 1.5);
            }
            else
            {
                // RingGauge
                var trackPen = new Pen(new SolidColorBrush(Color.FromArgb(70, fgColor.R, fgColor.G, fgColor.B)), 4.0);
                dc.DrawEllipse(null, trackPen, new Point(16, 16), 11.5, 11.5);

                double ratio = percent.HasValue ? Math.Clamp(percent.Value, 0, 100) / 100.0 : 0.0;
                if (ratio > 0)
                {
                    var arcGeo = CreateArcGeometry(new Point(16, 16), 11.5, -90, -90 + (ratio * 359.5));
                    var arcPen = new Pen(new SolidColorBrush(statusColor), 4.0)
                    {
                        StartLineCap = PenLineCap.Round,
                        EndLineCap = PenLineCap.Round
                    };
                    dc.DrawGeometry(null, arcPen, arcGeo);
                }

                string txt = percent.HasValue ? $"{percent.Value}" : "?";
                var ft = new FormattedText(
                    txt,
                    CultureInfo.InvariantCulture,
                    FlowDirection.LeftToRight,
                    new Typeface(new FontFamily("Segoe UI Variable Text, Segoe UI"), FontStyles.Normal, FontWeights.Bold, FontStretches.Normal),
                    txt.Length >= 3 ? 9.5 : 11.5,
                    new SolidColorBrush(fgColor),
                    1.0);
                dc.DrawText(ft, new Point((size - ft.Width) * 0.5, (size - ft.Height) * 0.5));
            }

            if (isCharging && style != TrayIconStyle.BatteryGauge)
            {
                dc.DrawEllipse(new SolidColorBrush(Color.FromRgb(40, 175, 255)), new Pen(new SolidColorBrush(fgColor), 1.0), new Point(26.5, 5.5), 3.5, 3.5);
            }
        }

        var rtb = new RenderTargetBitmap(size, size, 96, 96, PixelFormats.Pbgra32);
        rtb.Render(visual);

        byte[] pixels = new byte[size * size * 4];
        rtb.CopyPixels(pixels, size * 4, 0);

        return CreateIconFromBgra32(pixels, size, size);
    }

    private static Geometry CreateArcGeometry(Point center, double radius, double startAngleDeg, double endAngleDeg)
    {
        double startRad = startAngleDeg * Math.PI / 180.0;
        double endRad = endAngleDeg * Math.PI / 180.0;

        var startPt = new Point(center.X + radius * Math.Cos(startRad), center.Y + radius * Math.Sin(startRad));
        var endPt = new Point(center.X + radius * Math.Cos(endRad), center.Y + radius * Math.Sin(endRad));

        bool isLargeArc = (endAngleDeg - startAngleDeg) > 180.0;
        var seg = new ArcSegment(endPt, new Size(radius, radius), 0, isLargeArc, SweepDirection.Clockwise, true);
        var fig = new PathFigure(startPt, [seg], false);
        return new PathGeometry([fig]);
    }

    private static IntPtr CreateIconFromBgra32(byte[] bgraPixels, int width, int height)
    {
        var bmi = new BITMAPINFO
        {
            biSize = (uint)Marshal.SizeOf<BITMAPINFO>(),
            biWidth = width,
            biHeight = -height, // top-down DIB
            biPlanes = 1,
            biBitCount = 32,
            biCompression = 0 // BI_RGB
        };

        IntPtr hColorBmp = CreateDIBSection(IntPtr.Zero, ref bmi, 0, out IntPtr ppvBits, IntPtr.Zero, 0);
        if (hColorBmp == IntPtr.Zero) return IntPtr.Zero;

        IntPtr hMaskBmp = CreateBitmap(width, height, 1, 1, IntPtr.Zero);
        try
        {
            Marshal.Copy(bgraPixels, 0, ppvBits, bgraPixels.Length);
            var info = new ICONINFO
            {
                fIcon = true,
                xHotspot = 0,
                yHotspot = 0,
                hbmColor = hColorBmp,
                hbmMask = hMaskBmp
            };
            return CreateIconIndirect(ref info);
        }
        finally
        {
            DeleteObject(hColorBmp);
            if (hMaskBmp != IntPtr.Zero) DeleteObject(hMaskBmp);
        }
    }

    public void Dispose()
    {
        if (_currentHIcon != IntPtr.Zero)
        {
            DestroyIcon(_currentHIcon);
            _currentHIcon = IntPtr.Zero;
        }
    }
}
