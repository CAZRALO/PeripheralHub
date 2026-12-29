use crate::models::{FlyoutAnchorPreference, TaskbarBarPlacementMode};

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ScreenRect {
    pub left: f64,
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
}

impl ScreenRect {
    pub const fn new(left: f64, top: f64, right: f64, bottom: f64) -> Self {
        Self { left, top, right, bottom }
    }

    pub fn width(self) -> f64 {
        self.right - self.left
    }

    pub fn height(self) -> f64 {
        self.bottom - self.top
    }

    pub fn is_empty(self) -> bool {
        self.width() <= 0.0 || self.height() <= 0.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ScreenPoint {
    pub x: f64,
    pub y: f64,
}

impl ScreenPoint {
    pub const fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TaskbarEdge {
    #[default]
    Unknown = 0,
    Bottom = 1,
    Top = 2,
    Left = 3,
    Right = 4,
}

pub struct FlyoutPlacementCalculator;

impl FlyoutPlacementCalculator {
    pub fn infer_taskbar_edge(
        monitor_bounds: ScreenRect,
        work_area: ScreenRect,
        anchor_center: Option<ScreenPoint>,
        reported_app_bar_edge: TaskbarEdge,
    ) -> TaskbarEdge {
        const THRESHOLD: f64 = 8.0;

        let top_inset = work_area.top - monitor_bounds.top;
        let bottom_inset = monitor_bounds.bottom - work_area.bottom;
        let left_inset = work_area.left - monitor_bounds.left;
        let right_inset = monitor_bounds.right - work_area.right;

        if let Some(pt) = anchor_center {
            if top_inset >= THRESHOLD && pt.y <= work_area.top + 16.0 {
                return TaskbarEdge::Top;
            }
            if bottom_inset >= THRESHOLD && pt.y >= work_area.bottom - 16.0 {
                return TaskbarEdge::Bottom;
            }
            if left_inset >= THRESHOLD && pt.x <= work_area.left + 16.0 {
                return TaskbarEdge::Left;
            }
            if right_inset >= THRESHOLD && pt.x >= work_area.right - 16.0 {
                return TaskbarEdge::Right;
            }
        }

        let max_inset = top_inset.max(bottom_inset).max(left_inset.max(right_inset));
        if max_inset >= THRESHOLD {
            if (max_inset - top_inset).abs() < 0.1 {
                return TaskbarEdge::Top;
            }
            if (max_inset - bottom_inset).abs() < 0.1 {
                return TaskbarEdge::Bottom;
            }
            if (max_inset - left_inset).abs() < 0.1 {
                return TaskbarEdge::Left;
            }
            if (max_inset - right_inset).abs() < 0.1 {
                return TaskbarEdge::Right;
            }
        }

        if reported_app_bar_edge != TaskbarEdge::Unknown {
            return reported_app_bar_edge;
        }

        if let Some(p) = anchor_center {
            if p.y - monitor_bounds.top < monitor_bounds.height() * 0.22 {
                return TaskbarEdge::Top;
            }
            if p.x - monitor_bounds.left < monitor_bounds.width() * 0.12 {
                return TaskbarEdge::Left;
            }
            if monitor_bounds.right - p.x < monitor_bounds.width() * 0.12 {
                return TaskbarEdge::Right;
            }
        }

        TaskbarEdge::Bottom
    }

    #[allow(clippy::too_many_arguments)]
    pub fn calculate_flyout_top_left(
        monitor_bounds: ScreenRect,
        work_area: ScreenRect,
        flyout_width: f64,
        flyout_height: f64,
        tray_icon_rect: Option<ScreenRect>,
        cursor_point: Option<ScreenPoint>,
        preference: FlyoutAnchorPreference,
        detected_edge: TaskbarEdge,
        mut margin: f64,
    ) -> ScreenPoint {
        let safe_work = if work_area.is_empty() { monitor_bounds } else { work_area };
        if safe_work.width() < flyout_width + margin * 2.0 {
            margin = (safe_work.width() - flyout_width).mul_add(0.5, 0.0).max(4.0);
        }

        let (mut x, mut y) = match preference {
            FlyoutAnchorPreference::BottomRight => (
                safe_work.right - flyout_width - margin,
                safe_work.bottom - flyout_height - margin,
            ),
            FlyoutAnchorPreference::TopRight => (
                safe_work.right - flyout_width - margin,
                safe_work.top + margin,
            ),
            FlyoutAnchorPreference::BottomLeft => (
                safe_work.left + margin,
                safe_work.bottom - flyout_height - margin,
            ),
            FlyoutAnchorPreference::TopLeft => (safe_work.left + margin, safe_work.top + margin),
            FlyoutAnchorPreference::NearCursor if cursor_point.is_some() => {
                let cp = cursor_point.unwrap();
                let cy = if cp.y < safe_work.top + safe_work.height() * 0.5 {
                    cp.y + margin
                } else {
                    cp.y - flyout_height - margin
                };
                (cp.x - flyout_width * 0.5, cy)
            }
            _ => {
                let valid_icon = tray_icon_rect.filter(|r| !r.is_empty());
                let anchor = valid_icon
                    .map(|icon| ScreenPoint::new((icon.left + icon.right) * 0.5, (icon.top + icon.bottom) * 0.5))
                    .or(cursor_point);

                let edge = Self::infer_taskbar_edge(monitor_bounds, safe_work, anchor, detected_edge);
                match edge {
                    TaskbarEdge::Top => {
                        let top_near = anchor.map(|p| p.y <= safe_work.top + 24.0).unwrap_or(false);
                        let px = if top_near {
                            anchor.unwrap().x - flyout_width * 0.5
                        } else {
                            safe_work.right - flyout_width - margin
                        };
                        let py = valid_icon
                            .map(|icon| (safe_work.top + margin).max(icon.bottom + 8.0))
                            .unwrap_or(safe_work.top + margin);
                        (px, py)
                    }
                    TaskbarEdge::Left => {
                        let left_near = anchor.map(|p| p.x <= safe_work.left + 24.0).unwrap_or(false);
                        let px = valid_icon
                            .map(|icon| (safe_work.left + margin).max(icon.right + 8.0))
                            .unwrap_or(safe_work.left + margin);
                        let py = if left_near {
                            anchor.unwrap().y - flyout_height * 0.5
                        } else {
                            safe_work.bottom - flyout_height - margin
                        };
                        (px, py)
                    }
                    TaskbarEdge::Right => {
                        let right_near = anchor.map(|p| p.x >= safe_work.right - 24.0).unwrap_or(false);
                        let px = valid_icon
                            .map(|icon| (safe_work.right - flyout_width - margin).min(icon.left - flyout_width - 8.0))
                            .unwrap_or(safe_work.right - flyout_width - margin);
                        let py = if right_near {
                            anchor.unwrap().y - flyout_height * 0.5
                        } else {
                            safe_work.bottom - flyout_height - margin
                        };
                        (px, py)
                    }
                    TaskbarEdge::Bottom | TaskbarEdge::Unknown => {
                        let bot_near = anchor.map(|p| p.y >= safe_work.bottom - 24.0).unwrap_or(false);
                        let px = if bot_near {
                            anchor.unwrap().x - flyout_width * 0.5
                        } else {
                            safe_work.right - flyout_width - margin
                        };
                        let py = valid_icon
                            .map(|icon| (safe_work.bottom - flyout_height - margin).min(icon.top - flyout_height - 8.0))
                            .unwrap_or(safe_work.bottom - flyout_height - margin);
                        (px, py)
                    }
                }
            }
        };

        let min_x = safe_work.left + margin;
        let max_x = (safe_work.right - flyout_width - margin).max(min_x);
        let min_y = safe_work.top + margin;
        let max_y = (safe_work.bottom - flyout_height - margin).max(min_y);

        x = x.clamp(min_x, max_x);
        y = y.clamp(min_y, max_y);

        ScreenPoint::new(x.round(), y.round())
    }
}

pub struct TaskbarBarPlacementCalculator;

impl TaskbarBarPlacementCalculator {
    #[allow(clippy::too_many_arguments)]
    pub fn calculate_bar_top_left(
        monitor_bounds: ScreenRect,
        work_area: ScreenRect,
        taskbar_rect: ScreenRect,
        tray_notify_rect: Option<ScreenRect>,
        bar_width: f64,
        bar_height: f64,
        placement_mode: TaskbarBarPlacementMode,
        offset_x: i32,
        custom_left: Option<f64>,
        custom_top: Option<f64>,
        occupied_rects: &[ScreenRect],
    ) -> ScreenPoint {
        let safe_work = if work_area.is_empty() { monitor_bounds } else { work_area };

        if placement_mode == TaskbarBarPlacementMode::FreeDrag {
            if let (Some(cl), Some(ct)) = (custom_left, custom_top) {
                let min_x = monitor_bounds.left;
                let max_x = (monitor_bounds.right - bar_width).max(min_x);
                let min_y = monitor_bounds.top;
                let max_y = (monitor_bounds.bottom - bar_height).max(min_y);
                return ScreenPoint::new(cl.clamp(min_x, max_x).round(), ct.clamp(min_y, max_y).round());
            }
            return ScreenPoint::new(
                (safe_work.right - bar_width - 16.0).max(safe_work.left + 8.0).round(),
                (safe_work.bottom - bar_height - 8.0).max(safe_work.top + 8.0).round(),
            );
        }

        let mut bar_bounds = if taskbar_rect.is_empty() {
            ScreenRect::new(monitor_bounds.left, safe_work.bottom, monitor_bounds.right, monitor_bounds.bottom)
        } else {
            taskbar_rect
        };

        if bar_bounds.height() <= 0.0 || bar_bounds.width() <= 0.0 {
            bar_bounds = ScreenRect::new(
                monitor_bounds.left,
                monitor_bounds.bottom - 48.0,
                monitor_bounds.right,
                monitor_bounds.bottom,
            );
        }

        let valid_tray = tray_notify_rect.filter(|tnr| {
            !tnr.is_empty()
                && tnr.width() > 20.0
                && tnr.height() > 14.0
                && tnr.left >= bar_bounds.left + 60.0
                && tnr.right <= bar_bounds.right + 8.0
                && tnr.width() < bar_bounds.width() * 0.55
        });

        let is_vertical = bar_bounds.height() > bar_bounds.width();

        if placement_mode == TaskbarBarPlacementMode::AboveTaskbarEdge {
            let edge = FlyoutPlacementCalculator::infer_taskbar_edge(
                monitor_bounds,
                safe_work,
                None,
                TaskbarEdge::Unknown,
            );
            let (x, y) = match edge {
                TaskbarEdge::Top => {
                    let y = safe_work.top + 4.0;
                    let mut x = valid_tray
                        .map(|vt| vt.left - bar_width - 8.0 + offset_x as f64)
                        .unwrap_or(safe_work.right - bar_width - 140.0 + offset_x as f64);
                    x = avoid_horizontal_collisions(x, bar_width, safe_work.left + 6.0, safe_work.right - bar_width - 6.0, occupied_rects);
                    (x, y)
                }
                TaskbarEdge::Left => (
                    safe_work.left + 4.0,
                    valid_tray.map(|vt| vt.top - bar_height - 8.0).unwrap_or(safe_work.bottom - bar_height - 40.0),
                ),
                TaskbarEdge::Right => (
                    safe_work.right - bar_width - 4.0,
                    valid_tray.map(|vt| vt.top - bar_height - 8.0).unwrap_or(safe_work.bottom - bar_height - 40.0),
                ),
                TaskbarEdge::Bottom | TaskbarEdge::Unknown => {
                    let y = safe_work.bottom - bar_height - 4.0;
                    let mut x = valid_tray
                        .map(|vt| vt.left - bar_width - 8.0 + offset_x as f64)
                        .unwrap_or(safe_work.right - bar_width - 140.0 + offset_x as f64);
                    x = avoid_horizontal_collisions(x, bar_width, safe_work.left + 6.0, safe_work.right - bar_width - 6.0, occupied_rects);
                    (x, y)
                }
            };

            let w_min_x = safe_work.left + 6.0;
            let w_max_x = (safe_work.right - bar_width - 6.0).max(w_min_x);
            let w_min_y = safe_work.top + 4.0;
            let w_max_y = (safe_work.bottom - bar_height - 4.0).max(w_min_y);
            return ScreenPoint::new(x.clamp(w_min_x, w_max_x).round(), y.clamp(w_min_y, w_max_y).round());
        }

        // OnTaskbar mode
        let (x, y) = if !is_vertical {
            let y = bar_bounds.top + (bar_bounds.height() - bar_height) * 0.5;
            let tray_gap = if occupied_rects.is_empty() { 8.0 } else { 10.0 };
            let mut x = valid_tray
                .map(|vt| vt.left - bar_width - tray_gap + offset_x as f64)
                .unwrap_or(bar_bounds.right - bar_width - 180.0 + offset_x as f64);
            let min_x = bar_bounds.left + 8.0;
            let max_x = (bar_bounds.right - bar_width - 8.0).max(min_x);
            x = avoid_horizontal_collisions(x, bar_width, min_x, max_x, occupied_rects);
            (x.clamp(min_x, max_x), y)
        } else {
            let x = bar_bounds.left + (bar_bounds.width() - bar_width) * 0.5 + offset_x as f64;
            let y = valid_tray
                .map(|vt| vt.top - bar_height - 8.0)
                .unwrap_or(bar_bounds.bottom - bar_height - 96.0);
            let min_y = bar_bounds.top + 8.0;
            let max_y = (bar_bounds.bottom - bar_height - 8.0).max(min_y);
            (x, y.clamp(min_y, max_y))
        };

        let clamp_min_x = monitor_bounds.left + 4.0;
        let clamp_max_x = (monitor_bounds.right - bar_width - 4.0).max(clamp_min_x);
        let clamp_min_y = monitor_bounds.top + 2.0;
        let clamp_max_y = (monitor_bounds.bottom - bar_height - 2.0).max(clamp_min_y);

        ScreenPoint::new(
            x.clamp(clamp_min_x, clamp_max_x).round(),
            y.clamp(clamp_min_y, clamp_max_y).round(),
        )
    }
}

fn avoid_horizontal_collisions(
    mut x: f64,
    bar_width: f64,
    min_x: f64,
    max_x: f64,
    occupied_rects: &[ScreenRect],
) -> f64 {
    if occupied_rects.is_empty() {
        return x;
    }
    x = x.clamp(min_x, max_x.max(min_x));
    for _ in 0..6 {
        let mut moved = false;
        for occ in occupied_rects {
            if occ.right > x - 6.0 && occ.left < x + bar_width + 6.0 {
                let shifted = occ.left - bar_width - 10.0;
                if shifted < x && shifted >= min_x {
                    x = shifted;
                    moved = true;
                }
            }
        }
        if !moved {
            break;
        }
    }
    x
}
