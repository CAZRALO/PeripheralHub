using System.Runtime.InteropServices;
using System.Windows;
using System.Windows.Media;
using PeripheralHub.Core.Models;

namespace PeripheralHub.App.Native;

/// <summary>
/// Resolves monitor bounds, work area, DPI scaling, and tray icon / cursor anchor coordinates
/// with resilient fallbacks for Seelen UI (FancyToolbar / Floating Dock) and Windhawk mods.
/// </summary>
internal static class ShellPositioningService
{
    private const uint MONITOR_DEFAULTTONEAREST = 2;
    private const uint ABM_GETSTATE = 4;
    private const uint ABM_GETTASKBARPOS = 5;
    private const uint ABS_AUTOHIDE = 0x01;
    private const int MDT_EFFECTIVE_DPI = 0;

    [ThreadStatic]
    private static System.Text.StringBuilder? t_clsBuf;

    private static System.Text.StringBuilder BorrowClassBuffer()
    {
        var sb = t_clsBuf ??= new System.Text.StringBuilder(128);
        sb.Clear();
        return sb;
    }

    private sealed record CachedTaskbarLayout(
        DateTimeOffset TimestampUtc,
        bool TrayVisible,
        ScreenRect MonDips,
        ScreenRect WorkDips,
        ScreenRect TaskbarDips,
        ScreenRect? TrayNotifyDips,
        double Scale,
        List<ScreenRect> OccupiedRects,
        RECT MonitorPx);

    private static readonly object LayoutCacheLock = new();
    private static CachedTaskbarLayout? s_layoutCache;

    public static void InvalidateCache()
    {
        lock (LayoutCacheLock) { s_layoutCache = null; }
    }

    [StructLayout(LayoutKind.Sequential)]
    public struct POINT
    {
        public int X;
        public int Y;
    }

    [StructLayout(LayoutKind.Sequential)]
    public struct RECT
    {
        public int Left;
        public int Top;
        public int Right;
        public int Bottom;
    }

    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    private struct MONITORINFO
    {
        public uint cbSize;
        public RECT rcMonitor;
        public RECT rcWork;
        public uint dwFlags;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct APPBARDATA
    {
        public uint cbSize;
        public IntPtr hWnd;
        public uint uCallbackMessage;
        public uint uEdge;
        public RECT rc;
        public IntPtr lParam;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct NOTIFYICONIDENTIFIER
    {
        public uint cbSize;
        public IntPtr hWnd;
        public uint uID;
        public Guid guidItem;
    }

    [DllImport("user32.dll", SetLastError = true)]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool GetCursorPos(out POINT lpPoint);

    [DllImport("user32.dll")]
    private static extern IntPtr MonitorFromPoint(POINT pt, uint dwFlags);

    [DllImport("user32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool GetMonitorInfoW(IntPtr hMonitor, ref MONITORINFO lpmi);

    [DllImport("shcore.dll")]
    private static extern int GetDpiForMonitor(IntPtr hmonitor, int dpiType, out uint dpiX, out uint dpiY);

    [DllImport("shell32.dll")]
    private static extern uint SHAppBarMessage(uint dwMessage, ref APPBARDATA pData);

    [DllImport("shell32.dll")]
    private static extern int Shell_NotifyIconGetRect(ref NOTIFYICONIDENTIFIER identifier, out RECT iconLocation);

    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    private static extern IntPtr FindWindowW(string? lpClassName, string? lpWindowName);

    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    private static extern IntPtr FindWindowExW(IntPtr hWndParent, IntPtr hWndChildAfter, string? lpszClass, string? lpszWindow);

    [DllImport("user32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool GetWindowRect(IntPtr hWnd, out RECT lpRect);

    [DllImport("user32.dll")]
    private static extern IntPtr MonitorFromWindow(IntPtr hwnd, uint dwFlags);

    [DllImport("user32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool IsWindowVisible(IntPtr hWnd);

    [DllImport("user32.dll")]
    private static extern IntPtr GetForegroundWindow();

    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    private static extern int GetClassNameW(IntPtr hWnd, System.Text.StringBuilder lpClassName, int nMaxCount);

    [DllImport("shell32.dll")]
    private static extern int SHQueryUserNotificationState(out int pquns);

    private delegate bool EnumWindowsProc(IntPtr hWnd, IntPtr lParam);

    [DllImport("user32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool EnumWindows(EnumWindowsProc lpEnumFunc, IntPtr lParam);

    [DllImport("user32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool EnumChildWindows(IntPtr hWndParent, EnumWindowsProc lpEnumFunc, IntPtr lParam);

    public sealed record TaskbarBarPlacementInfo(
        Point TopLeft,
        bool ShellTrayVisible,
        ScreenRect TaskbarRectDips,
        ScreenRect? TrayNotifyRectDips,
        double Scale,
        int OccupiedCount = 0,
        bool TaskbarAutoHidden = false);

    public static bool IsFullscreenForegroundApp()
    {
        try
        {
            // 3 = QUNS_RUNNING_D3D_FULL_SCREEN (exclusive fullscreen game/video)
            if (SHQueryUserNotificationState(out int state) == 0 && state == 3)
                return true;

            IntPtr fg = GetForegroundWindow();
            if (fg == IntPtr.Zero || !IsWindowVisible(fg)) return false;

            var cls = BorrowClassBuffer();
            if (GetClassNameW(fg, cls, cls.Capacity) > 0)
            {
                string c = cls.ToString();
                if (c is "Progman" or "WorkerW" or "Shell_TrayWnd" or "Shell_SecondaryTrayWnd" or "Windows.UI.Core.CoreWindow")
                    return false;
            }

            if (!GetWindowRect(fg, out RECT fgRect)) return false;
            IntPtr hMon = MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST);
            var mi = new MONITORINFO { cbSize = (uint)Marshal.SizeOf<MONITORINFO>() };
            if (!GetMonitorInfoW(hMon, ref mi)) return false;

            return fgRect.Left <= mi.rcMonitor.Left &&
                   fgRect.Top <= mi.rcMonitor.Top &&
                   fgRect.Right >= mi.rcMonitor.Right &&
                   fgRect.Bottom >= mi.rcMonitor.Bottom;
        }
        catch { }
        return false;
    }

    public static TaskbarBarPlacementInfo GetTaskbarBarPlacementInfo(
        double barWidthDips,
        double barHeightDips,
        TaskbarBarPlacementMode placementMode,
        int offsetX,
        double? customLeft,
        double? customTop,
        IntPtr excludeSelfHwnd = default)
    {
        IntPtr trayWnd = FindWindowW("Shell_TrayWnd", null);
        bool trayVisible = trayWnd != IntPtr.Zero && IsWindowVisible(trayWnd);

        CachedTaskbarLayout? layout;
        lock (LayoutCacheLock)
        {
            layout = s_layoutCache;
            if (layout is not null &&
                (layout.TrayVisible != trayVisible ||
                 (DateTimeOffset.UtcNow - layout.TimestampUtc).TotalMilliseconds >= 2500))
            {
                layout = null;
            }
        }

        if (layout is null)
        {
            IntPtr hMonitor = trayVisible
                ? MonitorFromWindow(trayWnd, MONITOR_DEFAULTTONEAREST)
                : MonitorFromPoint(new POINT { X = 0, Y = 0 }, MONITOR_DEFAULTTONEAREST);

            var mi = new MONITORINFO { cbSize = (uint)Marshal.SizeOf<MONITORINFO>() };
            GetMonitorInfoW(hMonitor, ref mi);

            double scale = 1.0;
            if (GetDpiForMonitor(hMonitor, MDT_EFFECTIVE_DPI, out uint dpiX, out _) == 0 && dpiX > 0)
                scale = dpiX / 96.0;

            ScreenRect monDips = ToDips(mi.rcMonitor, scale);
            ScreenRect workDips = ToDips(mi.rcWork, scale);

            ScreenRect taskbarDips = default;
            if (trayVisible && GetWindowRect(trayWnd, out RECT tbPx))
            {
                var candidate = ToDips(tbPx, scale);
                if (!candidate.IsEmpty &&
                    candidate.Right > monDips.Left &&
                    candidate.Left < monDips.Right &&
                    candidate.Bottom > monDips.Top &&
                    candidate.Top < monDips.Bottom)
                {
                    taskbarDips = candidate;
                }
            }

            // Fallback if Explorer taskbar is hidden/replaced by Seelen UI or Windhawk: infer from monitor vs workArea
            if (taskbarDips.IsEmpty || taskbarDips.Width < 10 || taskbarDips.Height < 10)
            {
                if (workDips.Top - monDips.Top >= 20)
                    taskbarDips = new ScreenRect(monDips.Left, monDips.Top, monDips.Right, workDips.Top);
                else if (workDips.Left - monDips.Left >= 20)
                    taskbarDips = new ScreenRect(monDips.Left, monDips.Top, workDips.Left, monDips.Bottom);
                else if (monDips.Right - workDips.Right >= 20)
                    taskbarDips = new ScreenRect(workDips.Right, monDips.Top, monDips.Right, monDips.Bottom);
                else
                    taskbarDips = new ScreenRect(monDips.Left, workDips.Bottom, monDips.Right, monDips.Bottom);
            }

            ScreenRect? trayNotifyDips = null;
            if (trayVisible)
            {
                IntPtr notifyWnd = FindWindowExW(trayWnd, IntPtr.Zero, "TrayNotifyWnd", null);
                if (notifyWnd != IntPtr.Zero && IsWindowVisible(notifyWnd) && GetWindowRect(notifyWnd, out RECT notifyPx))
                {
                    var nr = ToDips(notifyPx, scale);
                    if (!nr.IsEmpty && nr.Width > 20 && nr.Height > 14)
                        trayNotifyDips = nr;
                }
            }

            var occupiedRects = CollectOccupiedTaskbarWidgetRects(
                trayWnd,
                trayVisible,
                taskbarDips,
                scale,
                excludeSelfHwnd,
                ref trayNotifyDips);

            layout = new CachedTaskbarLayout(
                DateTimeOffset.UtcNow,
                trayVisible,
                monDips,
                workDips,
                taskbarDips,
                trayNotifyDips,
                scale,
                occupiedRects,
                mi.rcMonitor);

            lock (LayoutCacheLock) { s_layoutCache = layout; }
        }

        bool autoHidden = IsTaskbarCurrentlyAutoHidden(trayWnd, trayVisible, layout.MonitorPx);

        ScreenPoint pt = TaskbarBarPlacementCalculator.CalculateBarTopLeft(
            layout.MonDips,
            layout.WorkDips,
            layout.TaskbarDips,
            layout.TrayNotifyDips,
            barWidthDips,
            barHeightDips,
            placementMode,
            offsetX,
            customLeft,
            customTop,
            layout.OccupiedRects);

        return new TaskbarBarPlacementInfo(
            new Point(pt.X, pt.Y),
            trayVisible,
            layout.TaskbarDips,
            layout.TrayNotifyDips,
            layout.Scale,
            layout.OccupiedRects.Count,
            autoHidden);
    }

    private static bool IsTaskbarCurrentlyAutoHidden(IntPtr trayWnd, bool trayVisible, RECT monitorPx)
    {
        if (!trayVisible || trayWnd == IntPtr.Zero) return false;
        try
        {
            var abd = new APPBARDATA { cbSize = (uint)Marshal.SizeOf<APPBARDATA>(), hWnd = trayWnd };
            if ((SHAppBarMessage(ABM_GETSTATE, ref abd) & ABS_AUTOHIDE) == 0)
                return false;

            if (!GetWindowRect(trayWnd, out RECT tb))
                return false;

            return tb.Top >= monitorPx.Bottom - 4 ||
                   tb.Bottom <= monitorPx.Top + 4 ||
                   tb.Left >= monitorPx.Right - 4 ||
                   tb.Right <= monitorPx.Left + 4;
        }
        catch
        {
            return false;
        }
    }

    private static List<ScreenRect> CollectOccupiedTaskbarWidgetRects(
        IntPtr trayWnd,
        bool trayVisible,
        ScreenRect taskbarDips,
        double scale,
        IntPtr excludeSelfHwnd,
        ref ScreenRect? trayNotifyDips)
    {
        var occupied = new List<ScreenRect>();
        double rightZoneStart = taskbarDips.Left + taskbarDips.Width * 0.35;

        // 1. Check Shell_TrayWnd children for Win11 XAML chevron/overflow area or embedded deskbands
        if (trayVisible && trayWnd != IntPtr.Zero)
        {
            ScreenRect? expandedTray = trayNotifyDips;
            EnumChildWindows(trayWnd, (child, _) =>
            {
                if (child == excludeSelfHwnd || !IsWindowVisible(child)) return true;
                if (!GetWindowRect(child, out RECT cPx)) return true;

                ScreenRect cr = ToDips(cPx, scale);
                if (cr.IsEmpty || cr.Left < rightZoneStart || cr.Width < 16 || cr.Width > taskbarDips.Width * 0.45 || cr.Height < 14)
                    return true;

                var cls = BorrowClassBuffer();
                GetClassNameW(child, cls, cls.Capacity);
                string cName = cls.ToString();

                if (cName is "MSTaskSwWClass" or "ReBarWindow32" or "MSTaskListWClass" or "Start" or "TrayNotifyWnd")
                    return true;

                if (expandedTray is { } tn && cr.Left < tn.Left && cr.Right >= tn.Left - 8 && (tn.Left - cr.Left) <= 80)
                {
                    expandedTray = new ScreenRect(cr.Left, tn.Top, tn.Right, tn.Bottom);
                }
                else if (!DwmHelper.IsOwnProcessWindow(child) && cr.Width <= 460 && cr.Height <= taskbarDips.Height + 12)
                {
                    occupied.Add(cr);
                }
                return true;
            }, IntPtr.Zero);
            trayNotifyDips = expandedTray;
        }

        // 2. Check visible top-level floating taskbar widgets (MusicBar, TrafficMonitor, Yasb, Seelen/Windhawk bars)
        EnumWindows((hwnd, _) =>
        {
            if (hwnd == excludeSelfHwnd || hwnd == trayWnd || !IsWindowVisible(hwnd))
                return true;
            if (DwmHelper.IsOwnProcessWindow(hwnd))
                return true;

            var cls = BorrowClassBuffer();
            if (GetClassNameW(hwnd, cls, cls.Capacity) > 0)
            {
                string c = cls.ToString();
                if (c is "Progman" or "WorkerW" or "Shell_TrayWnd" or "Shell_SecondaryTrayWnd" or "Windows.UI.Core.CoreWindow")
                    return true;
            }

            if (!GetWindowRect(hwnd, out RECT wPx))
                return true;

            ScreenRect wr = ToDips(wPx, scale);
            if (wr.IsEmpty || wr.Width < 24 || wr.Width > 600 || wr.Height < 16 || wr.Height > taskbarDips.Height + 28)
                return true;

            bool verticallyOverlapsTaskbar = wr.Bottom > taskbarDips.Top + 2 && wr.Top < taskbarDips.Bottom - 2;
            if (verticallyOverlapsTaskbar)
            {
                occupied.Add(wr);
            }
            return true;
        }, IntPtr.Zero);

        return occupied;
    }

    public static Point GetFlyoutPositionDips(
        IntPtr trayHwnd,
        uint trayIconId,
        double flyoutWidthDips,
        double flyoutHeightDips,
        FlyoutAnchorPreference preference,
        out TaskbarEdge detectedEdge,
        ScreenRect? customAnchorRectDips = null)
    {
        GetCursorPos(out POINT cursorPx);
        ScreenPoint? trayAnchorPx = null;
        ScreenRect? trayRectPx = customAnchorRectDips is { IsEmpty: false }
            ? null
            : TryGetTrayIconRect(trayHwnd, trayIconId);

        if (trayRectPx is { IsEmpty: false } r)
        {
            trayAnchorPx = new ScreenPoint((r.Left + r.Right) * 0.5, (r.Top + r.Bottom) * 0.5);
        }

        // Choose monitor containing tray icon if valid, else cursor monitor
        POINT targetPt = trayAnchorPx is { } ta
            ? new POINT { X = (int)ta.X, Y = (int)ta.Y }
            : cursorPx;

        IntPtr hMonitor = MonitorFromPoint(targetPt, MONITOR_DEFAULTTONEAREST);
        var mi = new MONITORINFO { cbSize = (uint)Marshal.SizeOf<MONITORINFO>() };
        GetMonitorInfoW(hMonitor, ref mi);

        double scale = 1.0;
        if (GetDpiForMonitor(hMonitor, MDT_EFFECTIVE_DPI, out uint dpiX, out _) == 0 && dpiX > 0)
        {
            scale = dpiX / 96.0;
        }

        ScreenRect monDips = ToDips(mi.rcMonitor, scale);
        ScreenRect workDips = ToDips(mi.rcWork, scale);
        ScreenRect? iconDips = customAnchorRectDips is { IsEmpty: false } customRect
            ? customRect
            : trayRectPx is { IsEmpty: false } tr
                ? new ScreenRect(tr.Left / scale, tr.Top / scale, tr.Right / scale, tr.Bottom / scale)
                : null;
        ScreenPoint cursorDips = new(cursorPx.X / scale, cursorPx.Y / scale);
        ScreenPoint? anchorDips = iconDips is { IsEmpty: false } ir
            ? new ScreenPoint((ir.Left + ir.Right) * 0.5, (ir.Top + ir.Bottom) * 0.5)
            : trayAnchorPx is { } ap
                ? new ScreenPoint(ap.X / scale, ap.Y / scale)
                : cursorDips;

        TaskbarEdge appBarEdge = GetAppBarEdge();
        detectedEdge = FlyoutPlacementCalculator.InferTaskbarEdge(monDips, workDips, anchorDips, appBarEdge);

        ScreenPoint topLeft = FlyoutPlacementCalculator.CalculateFlyoutTopLeft(
            monDips,
            workDips,
            flyoutWidthDips,
            flyoutHeightDips,
            iconDips,
            cursorDips,
            preference,
            appBarEdge,
            margin: 12.0);

        return new Point(topLeft.X, topLeft.Y);
    }

    public static Point GetCornerPositionDips(OverlayCorner corner, double widthDips, double heightDips, double margin = 18.0)
    {
        GetCursorPos(out POINT cursorPx);
        IntPtr hMonitor = MonitorFromPoint(cursorPx, MONITOR_DEFAULTTONEAREST);
        var mi = new MONITORINFO { cbSize = (uint)Marshal.SizeOf<MONITORINFO>() };
        GetMonitorInfoW(hMonitor, ref mi);

        double scale = 1.0;
        if (GetDpiForMonitor(hMonitor, MDT_EFFECTIVE_DPI, out uint dpiX, out _) == 0 && dpiX > 0)
            scale = dpiX / 96.0;

        ScreenRect work = ToDips(mi.rcWork, scale);
        return corner switch
        {
            OverlayCorner.TopLeft => new Point(work.Left + margin, work.Top + margin),
            OverlayCorner.BottomLeft => new Point(work.Left + margin, Math.Max(work.Top + margin, work.Bottom - heightDips - margin)),
            OverlayCorner.BottomRight => new Point(Math.Max(work.Left + margin, work.Right - widthDips - margin), Math.Max(work.Top + margin, work.Bottom - heightDips - margin)),
            _ => new Point(Math.Max(work.Left + margin, work.Right - widthDips - margin), work.Top + margin)
        };
    }

    private static ScreenRect? TryGetTrayIconRect(IntPtr hwnd, uint iconId)
    {
        if (hwnd == IntPtr.Zero) return null;
        try
        {
            var id = new NOTIFYICONIDENTIFIER
            {
                cbSize = (uint)Marshal.SizeOf<NOTIFYICONIDENTIFIER>(),
                hWnd = hwnd,
                uID = iconId,
                guidItem = Guid.Empty
            };
            int hr = Shell_NotifyIconGetRect(ref id, out RECT rect);
            if (hr != 0) return null;

            var sr = new ScreenRect(rect.Left, rect.Top, rect.Right, rect.Bottom);
            // Guard against Seelen UI / Windhawk transient (0,0,0,0) or absurd coordinates
            if (sr.IsEmpty || sr.Width > 200 || sr.Height > 200) return null;
            return sr;
        }
        catch
        {
            return null;
        }
    }

    private static TaskbarEdge GetAppBarEdge()
    {
        try
        {
            var abd = new APPBARDATA { cbSize = (uint)Marshal.SizeOf<APPBARDATA>() };
            if (SHAppBarMessage(ABM_GETTASKBARPOS, ref abd) == 0)
                return TaskbarEdge.Unknown;

            return abd.uEdge switch
            {
                0 => TaskbarEdge.Left,
                1 => TaskbarEdge.Top,
                2 => TaskbarEdge.Right,
                3 => TaskbarEdge.Bottom,
                _ => TaskbarEdge.Unknown
            };
        }
        catch
        {
            return TaskbarEdge.Unknown;
        }
    }

    private static ScreenRect ToDips(RECT rc, double scale) =>
        new(rc.Left / scale, rc.Top / scale, rc.Right / scale, rc.Bottom / scale);
}
