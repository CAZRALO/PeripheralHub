using PeripheralHub.Core.Models;
using Xunit;

namespace PeripheralHub.Tests;

public class ShellPositioningTests
{
    private static readonly ScreenRect Monitor1080 = new(0, 0, 1920, 1080);

    [Fact]
    public void StandardWin11BottomTaskbar_AnchorsAboveTrayIcon()
    {
        var work = new ScreenRect(0, 0, 1920, 1032);
        var trayIcon = new ScreenRect(1740, 1038, 1772, 1074);

        var pos = FlyoutPlacementCalculator.CalculateFlyoutTopLeft(
            Monitor1080, work, 372, 420, trayIcon, null, FlyoutAnchorPreference.AutoSmart, TaskbarEdge.Bottom);

        Assert.Equal(1536, pos.X); // Clamped to right edge (1920 - 372 - 12)
        Assert.Equal(600, pos.Y);  // Clamped above workArea bottom (1032 - 420 - 12)
    }

    [Fact]
    public void SeelenUi_TopFancyToolbar_AnchorsBelowTopBarEvenIfNotifyRectFails()
    {
        // Seelen UI top bar reserves 44px at top of screen; Shell_NotifyIconGetRect often returns null/E_FAIL
        var work = new ScreenRect(0, 44, 1920, 1080);
        var cursorInSeelenTray = new ScreenPoint(1780, 22);

        TaskbarEdge edge = FlyoutPlacementCalculator.InferTaskbarEdge(Monitor1080, work, cursorInSeelenTray, TaskbarEdge.Unknown);
        Assert.Equal(TaskbarEdge.Top, edge);

        var pos = FlyoutPlacementCalculator.CalculateFlyoutTopLeft(
            Monitor1080, work, 372, 400, trayIconRect: null, cursorInSeelenTray, FlyoutAnchorPreference.AutoSmart, TaskbarEdge.Unknown);

        Assert.Equal(56, pos.Y); // work.Top (44) + margin (12)
        Assert.True(pos.X >= 12 && pos.X + 372 <= 1908);
    }

    [Fact]
    public void Windhawk_LeftVerticalTaskbar_AnchorsToRightOfBar()
    {
        var work = new ScreenRect(64, 0, 1920, 1080);
        var trayIcon = new ScreenRect(10, 960, 54, 1000);

        TaskbarEdge edge = FlyoutPlacementCalculator.InferTaskbarEdge(Monitor1080, work, new ScreenPoint(32, 980), TaskbarEdge.Unknown);
        Assert.Equal(TaskbarEdge.Left, edge);

        var pos = FlyoutPlacementCalculator.CalculateFlyoutTopLeft(
            Monitor1080, work, 372, 400, trayIcon, null, FlyoutAnchorPreference.AutoSmart, TaskbarEdge.Left);

        Assert.Equal(76, pos.X); // work.Left (64) + margin (12)
        Assert.Equal(668, pos.Y); // clamped inside bottom (1080 - 400 - 12)
    }

    [Fact]
    public void MultiMonitorNegativeLeft_ClampsCleanlyInsideWorkArea()
    {
        var leftMon = new ScreenRect(-1920, 0, 0, 1080);
        var leftWork = new ScreenRect(-1920, 0, 0, 1032);
        var cursor = new ScreenPoint(-100, 1050);

        var pos = FlyoutPlacementCalculator.CalculateFlyoutTopLeft(
            leftMon, leftWork, 372, 380, null, cursor, FlyoutAnchorPreference.AutoSmart, TaskbarEdge.Bottom);

        Assert.InRange(pos.X, -1908, -384);
        Assert.Equal(640, pos.Y);
    }

    [Fact]
    public void TaskbarBar_OnTaskbar_AboveEdge_FreeDrag_And_BadTrayReject_Work()
    {
        var workBottom = new ScreenRect(0, 0, 1920, 1032);
        var taskbarBottom = new ScreenRect(0, 1032, 1920, 1080);
        var trayNotify = new ScreenRect(1720, 1032, 1920, 1080);

        // 1. OnTaskbar mode
        var ptBottom = TaskbarBarPlacementCalculator.CalculateBarTopLeft(
            Monitor1080, workBottom, taskbarBottom, trayNotify, 160, 34, TaskbarBarPlacementMode.OnTaskbar, offsetX: 0, null, null);
        Assert.Equal(1552, ptBottom.X); // 1720 - 160 - 8
        Assert.Equal(1039, ptBottom.Y); // vertically centered inside 1032..1080

        // 2. AboveTaskbarEdge mode (immune to taskbar Z-order)
        var ptEdge = TaskbarBarPlacementCalculator.CalculateBarTopLeft(
            Monitor1080, workBottom, taskbarBottom, trayNotify, 160, 34, TaskbarBarPlacementMode.AboveTaskbarEdge, offsetX: 0, null, null);
        Assert.Equal(1552, ptEdge.X);
        Assert.Equal(994, ptEdge.Y); // 1032 - 34 - 4

        // 3. Reject bogus TrayNotifyWnd spanning from Left=0 (stale Win11 26H2 XAML rect)
        var bogusTray = new ScreenRect(0, 1032, 1920, 1080);
        var ptFallback = TaskbarBarPlacementCalculator.CalculateBarTopLeft(
            Monitor1080, workBottom, taskbarBottom, bogusTray, 160, 34, TaskbarBarPlacementMode.OnTaskbar, offsetX: 0, null, null);
        Assert.Equal(1580, ptFallback.X); // 1920 - 160 - 180

        // 4. Seelen UI top bar without TrayNotifyWnd
        var seelenWork = new ScreenRect(0, 44, 1920, 1080);
        var seelenTop = new ScreenRect(0, 0, 1920, 44);
        var ptSeelen = TaskbarBarPlacementCalculator.CalculateBarTopLeft(
            Monitor1080, seelenWork, seelenTop, trayNotifyRect: null, 160, 34, TaskbarBarPlacementMode.OnTaskbar, offsetX: -20, null, null);
        Assert.Equal(1560, ptSeelen.X); // 1920 - 160 - 180 - 20
        Assert.Equal(5, ptSeelen.Y);

        // 5. FreeDrag clamped inside monitor bounds
        var ptDrag = TaskbarBarPlacementCalculator.CalculateBarTopLeft(
            Monitor1080, workBottom, taskbarBottom, trayNotify, 160, 34, TaskbarBarPlacementMode.FreeDrag, offsetX: 0, customLeft: 2500, customTop: -50);
        Assert.Equal(1760, ptDrag.X);
        Assert.Equal(0, ptDrag.Y);
    }

    [Fact]
    public void TaskbarBar_AvoidsMusicBarAndSiblingWidgets_WithoutOverlap()
    {
        var workBottom = new ScreenRect(0, 0, 1920, 1032);
        var taskbarBottom = new ScreenRect(0, 1032, 1920, 1080);
        var trayNotify = new ScreenRect(1720, 1032, 1920, 1080);
        var musicBar = new ScreenRect(1540, 1038, 1710, 1074);

        var pt = TaskbarBarPlacementCalculator.CalculateBarTopLeft(
            Monitor1080,
            workBottom,
            taskbarBottom,
            trayNotify,
            barWidth: 104,
            barHeight: 32,
            TaskbarBarPlacementMode.OnTaskbar,
            offsetX: 0,
            customLeft: null,
            customTop: null,
            occupiedRects: [musicBar]);

        Assert.Equal(1426, pt.X); // 1540 - 104 - 10 = 1426
        Assert.True(pt.X + 104 <= musicBar.Left);

        // Chained multi-obstacle avoidance (MusicBar + second floating taskbar widget)
        var secondWidget = new ScreenRect(1400, 1038, 1520, 1074);
        var pt2 = TaskbarBarPlacementCalculator.CalculateBarTopLeft(
            Monitor1080,
            workBottom,
            taskbarBottom,
            trayNotify,
            barWidth: 104,
            barHeight: 32,
            TaskbarBarPlacementMode.OnTaskbar,
            offsetX: 0,
            customLeft: null,
            customTop: null,
            occupiedRects: [musicBar, secondWidget]);

        Assert.Equal(1286, pt2.X); // 1400 - 104 - 10 = 1286
        Assert.True(pt2.X + 104 <= secondWidget.Left);
    }
}
