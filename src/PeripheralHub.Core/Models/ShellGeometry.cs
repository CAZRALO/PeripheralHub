namespace PeripheralHub.Core.Models;

public readonly record struct ScreenRect(double Left, double Top, double Right, double Bottom)
{
    public double Width => Right - Left;
    public double Height => Bottom - Top;
    public bool IsEmpty => Width <= 0 || Height <= 0;
}

public readonly record struct ScreenPoint(double X, double Y);

public enum TaskbarEdge
{
    Unknown = 0,
    Bottom = 1,
    Top = 2,
    Left = 3,
    Right = 4
}

/// <summary>
/// Pure geometry calculator for anchoring the Quick Flyout cleanly across standard Windows 11,
/// Seelen UI (top FancyToolbar / floating dock), and Windhawk (top / vertical / left / right / centered taskbar).
/// </summary>
public static class FlyoutPlacementCalculator
{
    public static TaskbarEdge InferTaskbarEdge(
        ScreenRect monitorBounds,
        ScreenRect workArea,
        ScreenPoint? anchorCenter = null,
        TaskbarEdge reportedAppBarEdge = TaskbarEdge.Unknown)
    {
        const double threshold = 8.0;

        double topInset = workArea.Top - monitorBounds.Top;
        double bottomInset = monitorBounds.Bottom - workArea.Bottom;
        double leftInset = workArea.Left - monitorBounds.Left;
        double rightInset = monitorBounds.Right - workArea.Right;

        // If cursor/tray icon clearly sits inside one of the reserved screen edges, trust that edge first
        if (anchorCenter is { } pt)
        {
            if (topInset >= threshold && pt.Y <= workArea.Top + 16) return TaskbarEdge.Top;
            if (bottomInset >= threshold && pt.Y >= workArea.Bottom - 16) return TaskbarEdge.Bottom;
            if (leftInset >= threshold && pt.X <= workArea.Left + 16) return TaskbarEdge.Left;
            if (rightInset >= threshold && pt.X >= workArea.Right - 16) return TaskbarEdge.Right;
        }

        // Compare work-area insets (Seelen UI top bar shrinks Top; Windhawk vertical shrinks Left/Right)
        double maxInset = Math.Max(Math.Max(topInset, bottomInset), Math.Max(leftInset, rightInset));
        if (maxInset >= threshold)
        {
            if (Math.Abs(maxInset - topInset) < 0.1) return TaskbarEdge.Top;
            if (Math.Abs(maxInset - bottomInset) < 0.1) return TaskbarEdge.Bottom;
            if (Math.Abs(maxInset - leftInset) < 0.1) return TaskbarEdge.Left;
            if (Math.Abs(maxInset - rightInset) < 0.1) return TaskbarEdge.Right;
        }

        if (reportedAppBarEdge != TaskbarEdge.Unknown)
        {
            return reportedAppBarEdge;
        }

        // Auto-hide or floating dock fallback: infer from anchor point relative to monitor quarters
        if (anchorCenter is { } p)
        {
            if (p.Y - monitorBounds.Top < monitorBounds.Height * 0.22) return TaskbarEdge.Top;
            if (p.X - monitorBounds.Left < monitorBounds.Width * 0.12) return TaskbarEdge.Left;
            if (monitorBounds.Right - p.X < monitorBounds.Width * 0.12) return TaskbarEdge.Right;
        }

        return TaskbarEdge.Bottom;
    }

    public static ScreenPoint CalculateFlyoutTopLeft(
        ScreenRect monitorBounds,
        ScreenRect workArea,
        double flyoutWidth,
        double flyoutHeight,
        ScreenRect? trayIconRect,
        ScreenPoint? cursorPoint,
        FlyoutAnchorPreference preference,
        TaskbarEdge detectedEdge,
        double margin = 12.0)
    {
        ScreenRect safeWork = workArea.IsEmpty ? monitorBounds : workArea;
        if (safeWork.Width < flyoutWidth + margin * 2)
        {
            margin = Math.Max(4.0, (safeWork.Width - flyoutWidth) * 0.5);
        }

        double x;
        double y;

        switch (preference)
        {
            case FlyoutAnchorPreference.BottomRight:
                x = safeWork.Right - flyoutWidth - margin;
                y = safeWork.Bottom - flyoutHeight - margin;
                break;

            case FlyoutAnchorPreference.TopRight:
                x = safeWork.Right - flyoutWidth - margin;
                y = safeWork.Top + margin;
                break;

            case FlyoutAnchorPreference.BottomLeft:
                x = safeWork.Left + margin;
                y = safeWork.Bottom - flyoutHeight - margin;
                break;

            case FlyoutAnchorPreference.TopLeft:
                x = safeWork.Left + margin;
                y = safeWork.Top + margin;
                break;

            case FlyoutAnchorPreference.NearCursor when cursorPoint is { } cp:
                x = cp.X - (flyoutWidth * 0.5);
                y = cp.Y < safeWork.Top + safeWork.Height * 0.5
                    ? cp.Y + margin
                    : cp.Y - flyoutHeight - margin;
                break;

            default:
            {
                ScreenPoint? anchor = trayIconRect is { IsEmpty: false } icon
                    ? new ScreenPoint((icon.Left + icon.Right) * 0.5, (icon.Top + icon.Bottom) * 0.5)
                    : cursorPoint;

                TaskbarEdge edge = InferTaskbarEdge(monitorBounds, safeWork, anchor, detectedEdge);

                switch (edge)
                {
                    case TaskbarEdge.Top:
                        bool topNear = anchor is { } tPt && tPt.Y <= safeWork.Top + 24;
                        x = topNear ? anchor!.Value.X - (flyoutWidth * 0.5) : safeWork.Right - flyoutWidth - margin;
                        y = trayIconRect is { IsEmpty: false } topIcon
                            ? Math.Max(safeWork.Top + margin, topIcon.Bottom + 8.0)
                            : safeWork.Top + margin;
                        break;

                    case TaskbarEdge.Left:
                        bool leftNear = anchor is { } lPt && lPt.X <= safeWork.Left + 24;
                        x = trayIconRect is { IsEmpty: false } leftIcon
                            ? Math.Max(safeWork.Left + margin, leftIcon.Right + 8.0)
                            : safeWork.Left + margin;
                        y = leftNear ? anchor!.Value.Y - (flyoutHeight * 0.5) : safeWork.Bottom - flyoutHeight - margin;
                        break;

                    case TaskbarEdge.Right:
                        bool rightNear = anchor is { } rPt && rPt.X >= safeWork.Right - 24;
                        x = trayIconRect is { IsEmpty: false } rightIcon
                            ? Math.Min(safeWork.Right - flyoutWidth - margin, rightIcon.Left - flyoutWidth - 8.0)
                            : safeWork.Right - flyoutWidth - margin;
                        y = rightNear ? anchor!.Value.Y - (flyoutHeight * 0.5) : safeWork.Bottom - flyoutHeight - margin;
                        break;

                    case TaskbarEdge.Bottom:
                    default:
                        bool botNear = anchor is { } bPt && bPt.Y >= safeWork.Bottom - 24;
                        x = botNear ? anchor!.Value.X - (flyoutWidth * 0.5) : safeWork.Right - flyoutWidth - margin;
                        y = trayIconRect is { IsEmpty: false } botIcon
                            ? Math.Min(safeWork.Bottom - flyoutHeight - margin, botIcon.Top - flyoutHeight - 8.0)
                            : safeWork.Bottom - flyoutHeight - margin;
                        break;
                }

                break;
            }
        }

        // Strict clamping inside safeWork so flyout never clips off-screen on any monitor or DPI
        double minX = safeWork.Left + margin;
        double maxX = Math.Max(minX, safeWork.Right - flyoutWidth - margin);
        double minY = safeWork.Top + margin;
        double maxY = Math.Max(minY, safeWork.Bottom - flyoutHeight - margin);

        x = Math.Clamp(x, minX, maxX);
        y = Math.Clamp(y, minY, maxY);

        return new ScreenPoint(Math.Round(x), Math.Round(y));
    }
}

/// <summary>
/// Calculates screen coordinates for the slim Taskbar Battery Bar across Windows 11 Explorer,
/// Seelen UI (top FancyToolbar / floating dock), and Windhawk (vertical / custom taskbars).
/// </summary>
public static class TaskbarBarPlacementCalculator
{
    public static ScreenPoint CalculateBarTopLeft(
        ScreenRect monitorBounds,
        ScreenRect workArea,
        ScreenRect taskbarRect,
        ScreenRect? trayNotifyRect,
        double barWidth,
        double barHeight,
        TaskbarBarPlacementMode placementMode,
        int offsetX,
        double? customLeft,
        double? customTop,
        IReadOnlyList<ScreenRect>? occupiedRects = null)
    {
        ScreenRect safeWork = workArea.IsEmpty ? monitorBounds : workArea;

        if (placementMode == TaskbarBarPlacementMode.FreeDrag)
        {
            if (customLeft is { } cl && customTop is { } ct)
            {
                double minX = monitorBounds.Left;
                double maxX = Math.Max(minX, monitorBounds.Right - barWidth);
                double minY = monitorBounds.Top;
                double maxY = Math.Max(minY, monitorBounds.Bottom - barHeight);
                return new ScreenPoint(Math.Round(Math.Clamp(cl, minX, maxX)), Math.Round(Math.Clamp(ct, minY, maxY)));
            }

            // Default initial position for FreeDrag: right above bottom-right work area
            return new ScreenPoint(
                Math.Round(Math.Max(safeWork.Left + 8, safeWork.Right - barWidth - 16)),
                Math.Round(Math.Max(safeWork.Top + 8, safeWork.Bottom - barHeight - 8)));
        }

        ScreenRect barBounds = taskbarRect.IsEmpty
            ? new ScreenRect(monitorBounds.Left, safeWork.Bottom, monitorBounds.Right, monitorBounds.Bottom)
            : taskbarRect;

        if (barBounds.Height <= 0 || barBounds.Width <= 0)
            barBounds = new ScreenRect(monitorBounds.Left, monitorBounds.Bottom - 48.0, monitorBounds.Right, monitorBounds.Bottom);

        // Validate trayNotifyRect sanity so stale XAML island / Win11 26H2 rects cannot push the bar off-screen
        ScreenRect? validTray = null;
        if (trayNotifyRect is { IsEmpty: false } tnr &&
            tnr.Width > 20 &&
            tnr.Height > 14 &&
            tnr.Left >= barBounds.Left + 60 &&
            tnr.Right <= barBounds.Right + 8 &&
            tnr.Width < barBounds.Width * 0.55)
        {
            validTray = tnr;
        }

        bool isVertical = barBounds.Height > barBounds.Width;
        double x;
        double y;

        if (placementMode == TaskbarBarPlacementMode.AboveTaskbarEdge)
        {
            TaskbarEdge edge = FlyoutPlacementCalculator.InferTaskbarEdge(monitorBounds, safeWork);
            switch (edge)
            {
                case TaskbarEdge.Top:
                    y = safeWork.Top + 4.0;
                    x = validTray is { } vtTop
                        ? vtTop.Left - barWidth - 8.0 + offsetX
                        : safeWork.Right - barWidth - 140.0 + offsetX;
                    x = AvoidHorizontalCollisions(x, barWidth, safeWork.Left + 6.0, safeWork.Right - barWidth - 6.0, occupiedRects);
                    break;
                case TaskbarEdge.Left:
                    x = safeWork.Left + 4.0;
                    y = validTray is { } vtLeft
                        ? vtLeft.Top - barHeight - 8.0
                        : safeWork.Bottom - barHeight - 40.0;
                    break;
                case TaskbarEdge.Right:
                    x = safeWork.Right - barWidth - 4.0;
                    y = validTray is { } vtRight
                        ? vtRight.Top - barHeight - 8.0
                        : safeWork.Bottom - barHeight - 40.0;
                    break;
                case TaskbarEdge.Bottom:
                default:
                    y = safeWork.Bottom - barHeight - 4.0;
                    x = validTray is { } vtBot
                        ? vtBot.Left - barWidth - 8.0 + offsetX
                        : safeWork.Right - barWidth - 140.0 + offsetX;
                    x = AvoidHorizontalCollisions(x, barWidth, safeWork.Left + 6.0, safeWork.Right - barWidth - 6.0, occupiedRects);
                    break;
            }

            double wMinX = safeWork.Left + 6.0;
            double wMaxX = Math.Max(wMinX, safeWork.Right - barWidth - 6.0);
            double wMinY = safeWork.Top + 4.0;
            double wMaxY = Math.Max(wMinY, safeWork.Bottom - barHeight - 4.0);
            return new ScreenPoint(Math.Round(Math.Clamp(x, wMinX, wMaxX)), Math.Round(Math.Clamp(y, wMinY, wMaxY)));
        }

        // OnTaskbar mode
        if (!isVertical)
        {
            y = barBounds.Top + (barBounds.Height - barHeight) * 0.5;
            double trayGap = occupiedRects is { Count: > 0 } ? 10.0 : 8.0;
            x = validTray is { } vt
                ? vt.Left - barWidth - trayGap + offsetX
                : barBounds.Right - barWidth - 180.0 + offsetX;

            double minX = barBounds.Left + 8.0;
            double maxX = Math.Max(minX, barBounds.Right - barWidth - 8.0);
            x = AvoidHorizontalCollisions(x, barWidth, minX, maxX, occupiedRects);
            x = Math.Clamp(x, minX, maxX);
        }
        else
        {
            x = barBounds.Left + (barBounds.Width - barWidth) * 0.5 + offsetX;
            y = validTray is { } vt
                ? vt.Top - barHeight - 8.0
                : barBounds.Bottom - barHeight - 96.0;

            double minY = barBounds.Top + 8.0;
            double maxY = Math.Max(minY, barBounds.Bottom - barHeight - 8.0);
            y = Math.Clamp(y, minY, maxY);
        }

        double clampMinX = monitorBounds.Left + 4.0;
        double clampMaxX = Math.Max(clampMinX, monitorBounds.Right - barWidth - 4.0);
        double clampMinY = monitorBounds.Top + 2.0;
        double clampMaxY = Math.Max(clampMinY, monitorBounds.Bottom - barHeight - 2.0);

        return new ScreenPoint(
            Math.Round(Math.Clamp(x, clampMinX, clampMaxX)),
            Math.Round(Math.Clamp(y, clampMinY, clampMaxY)));
    }

    private static double AvoidHorizontalCollisions(
        double x,
        double barWidth,
        double minX,
        double maxX,
        IReadOnlyList<ScreenRect>? occupiedRects)
    {
        if (occupiedRects is null || occupiedRects.Count == 0)
            return x;

        x = Math.Clamp(x, minX, maxX);
        for (int pass = 0; pass < 6; pass++)
        {
            bool moved = false;
            foreach (var occ in occupiedRects)
            {
                if (occ.Right > x - 6.0 && occ.Left < x + barWidth + 6.0)
                {
                    double shifted = occ.Left - barWidth - 10.0;
                    if (shifted < x && shifted >= minX)
                    {
                        x = shifted;
                        moved = true;
                    }
                }
            }
            if (!moved) break;
        }
        return x;
    }
}
