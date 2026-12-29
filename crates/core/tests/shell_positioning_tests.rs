use peripheral_hub_core::*;

const MONITOR_1080: ScreenRect = ScreenRect::new(0.0, 0.0, 1920.0, 1080.0);

#[test]
fn standard_win11_bottom_taskbar_anchors_above_tray_icon() {
    let work = ScreenRect::new(0.0, 0.0, 1920.0, 1032.0);
    let tray_icon = ScreenRect::new(1740.0, 1038.0, 1772.0, 1074.0);
    let pos = FlyoutPlacementCalculator::calculate_flyout_top_left(
        MONITOR_1080, work, 372.0, 420.0, Some(tray_icon), None, FlyoutAnchorPreference::AutoSmart, TaskbarEdge::Bottom, 12.0,
    );
    assert_eq!(pos.x, 1536.0);
    assert_eq!(pos.y, 600.0);
}

#[test]
fn seelen_ui_top_fancy_toolbar_anchors_below_top_bar() {
    let work = ScreenRect::new(0.0, 44.0, 1920.0, 1080.0);
    let cursor = ScreenPoint::new(1780.0, 22.0);
    let edge = FlyoutPlacementCalculator::infer_taskbar_edge(MONITOR_1080, work, Some(cursor), TaskbarEdge::Unknown);
    assert_eq!(edge, TaskbarEdge::Top);

    let pos = FlyoutPlacementCalculator::calculate_flyout_top_left(
        MONITOR_1080, work, 372.0, 400.0, None, Some(cursor), FlyoutAnchorPreference::AutoSmart, TaskbarEdge::Unknown, 12.0,
    );
    assert_eq!(pos.y, 56.0);
    assert!(pos.x >= 12.0 && pos.x + 372.0 <= 1908.0);
}

#[test]
fn windhawk_left_vertical_taskbar_anchors_right_of_bar() {
    let work = ScreenRect::new(64.0, 0.0, 1920.0, 1080.0);
    let tray_icon = ScreenRect::new(10.0, 960.0, 54.0, 1000.0);
    let edge = FlyoutPlacementCalculator::infer_taskbar_edge(
        MONITOR_1080, work, Some(ScreenPoint::new(32.0, 980.0)), TaskbarEdge::Unknown,
    );
    assert_eq!(edge, TaskbarEdge::Left);

    let pos = FlyoutPlacementCalculator::calculate_flyout_top_left(
        MONITOR_1080, work, 372.0, 400.0, Some(tray_icon), None, FlyoutAnchorPreference::AutoSmart, TaskbarEdge::Left, 12.0,
    );
    assert_eq!(pos.x, 76.0);
    assert_eq!(pos.y, 668.0);
}

#[test]
fn multi_monitor_negative_left_clamps_cleanly() {
    let left_mon = ScreenRect::new(-1920.0, 0.0, 0.0, 1080.0);
    let left_work = ScreenRect::new(-1920.0, 0.0, 0.0, 1032.0);
    let cursor = ScreenPoint::new(-100.0, 1050.0);
    let pos = FlyoutPlacementCalculator::calculate_flyout_top_left(
        left_mon, left_work, 372.0, 380.0, None, Some(cursor), FlyoutAnchorPreference::AutoSmart, TaskbarEdge::Bottom, 12.0,
    );
    assert!((-1908.0..=-384.0).contains(&pos.x));
    assert_eq!(pos.y, 640.0);
}

#[test]
fn taskbar_bar_modes_and_bad_tray_reject() {
    let work = ScreenRect::new(0.0, 0.0, 1920.0, 1032.0);
    let tb = ScreenRect::new(0.0, 1032.0, 1920.0, 1080.0);
    let tray = ScreenRect::new(1720.0, 1032.0, 1920.0, 1080.0);

    let pt_bot = TaskbarBarPlacementCalculator::calculate_bar_top_left(
        MONITOR_1080, work, tb, Some(tray), 160.0, 34.0, TaskbarBarPlacementMode::OnTaskbar, 0, None, None, &[],
    );
    assert_eq!(pt_bot, ScreenPoint::new(1552.0, 1039.0));

    let pt_edge = TaskbarBarPlacementCalculator::calculate_bar_top_left(
        MONITOR_1080, work, tb, Some(tray), 160.0, 34.0, TaskbarBarPlacementMode::AboveTaskbarEdge, 0, None, None, &[],
    );
    assert_eq!(pt_edge, ScreenPoint::new(1552.0, 994.0));

    let bogus = ScreenRect::new(0.0, 1032.0, 1920.0, 1080.0);
    let pt_fallback = TaskbarBarPlacementCalculator::calculate_bar_top_left(
        MONITOR_1080, work, tb, Some(bogus), 160.0, 34.0, TaskbarBarPlacementMode::OnTaskbar, 0, None, None, &[],
    );
    assert_eq!(pt_fallback.x, 1580.0);

    let seelen_work = ScreenRect::new(0.0, 44.0, 1920.0, 1080.0);
    let seelen_top = ScreenRect::new(0.0, 0.0, 1920.0, 44.0);
    let pt_seelen = TaskbarBarPlacementCalculator::calculate_bar_top_left(
        MONITOR_1080, seelen_work, seelen_top, None, 160.0, 34.0, TaskbarBarPlacementMode::OnTaskbar, -20, None, None, &[],
    );
    assert_eq!(pt_seelen, ScreenPoint::new(1560.0, 5.0));

    let pt_drag = TaskbarBarPlacementCalculator::calculate_bar_top_left(
        MONITOR_1080, work, tb, Some(tray), 160.0, 34.0, TaskbarBarPlacementMode::FreeDrag, 0, Some(2500.0), Some(-50.0), &[],
    );
    assert_eq!(pt_drag, ScreenPoint::new(1760.0, 0.0));
}

#[test]
fn taskbar_bar_avoids_music_bar_and_sibling_widgets() {
    let work = ScreenRect::new(0.0, 0.0, 1920.0, 1032.0);
    let tb = ScreenRect::new(0.0, 1032.0, 1920.0, 1080.0);
    let tray = ScreenRect::new(1720.0, 1032.0, 1920.0, 1080.0);
    let music_bar = ScreenRect::new(1540.0, 1038.0, 1710.0, 1074.0);

    let pt = TaskbarBarPlacementCalculator::calculate_bar_top_left(
        MONITOR_1080, work, tb, Some(tray), 104.0, 32.0, TaskbarBarPlacementMode::OnTaskbar, 0, None, None, &[music_bar],
    );
    assert_eq!(pt.x, 1426.0);
    assert!(pt.x + 104.0 <= music_bar.left);

    let second = ScreenRect::new(1400.0, 1038.0, 1520.0, 1074.0);
    let pt2 = TaskbarBarPlacementCalculator::calculate_bar_top_left(
        MONITOR_1080, work, tb, Some(tray), 104.0, 32.0, TaskbarBarPlacementMode::OnTaskbar, 0, None, None, &[music_bar, second],
    );
    assert_eq!(pt2.x, 1286.0);
    assert!(pt2.x + 104.0 <= second.left);
}
