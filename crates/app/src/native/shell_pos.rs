use crate::native::dwm::is_own_process_window;
use crate::native::to_wide_null;
use peripheral_hub_core::*;
use std::sync::Mutex;
use std::time::Instant;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{BOOL, HWND, LPARAM, POINT, RECT};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromPoint, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Shell::{
    SHAppBarMessage, SHQueryUserNotificationState, Shell_NotifyIconGetRect, ABM_GETSTATE,
    ABM_GETTASKBARPOS, ABS_AUTOHIDE, APPBARDATA, NOTIFYICONIDENTIFIER, QUNS_RUNNING_D3D_FULL_SCREEN,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumChildWindows, EnumWindows, FindWindowExW, FindWindowW, GetClassNameW, GetCursorPos,
    GetForegroundWindow, GetWindowRect, IsWindowVisible,
};

#[derive(Clone)]
struct CachedTaskbarLayout {
    timestamp: Instant,
    tray_visible: bool,
    mon_dips: ScreenRect,
    work_dips: ScreenRect,
    taskbar_dips: ScreenRect,
    tray_notify_dips: Option<ScreenRect>,
    scale: f64,
    occupied_rects: Vec<ScreenRect>,
    monitor_px: RECT,
}

static LAYOUT_CACHE: Mutex<Option<CachedTaskbarLayout>> = Mutex::new(None);

pub fn invalidate_cache() {
    *LAYOUT_CACHE.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

pub struct TaskbarBarPlacementInfo {
    pub top_left: ScreenPoint,
    pub shell_tray_visible: bool,
    pub scale: f64,
    pub occupied_count: usize,
    pub taskbar_auto_hidden: bool,
}

pub fn is_fullscreen_foreground_app() -> bool {
    unsafe {
        if let Ok(state) = SHQueryUserNotificationState() {
            if state == QUNS_RUNNING_D3D_FULL_SCREEN {
                return true;
            }
        }
        let fg = GetForegroundWindow();
        if fg.0.is_null() || !IsWindowVisible(fg).as_bool() {
            return false;
        }
        let cls = get_class_name(fg);
        if matches!(
            cls.as_str(),
            "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd" | "Windows.UI.Core.CoreWindow"
        ) {
            return false;
        }
        let mut fg_rect = RECT::default();
        if GetWindowRect(fg, &mut fg_rect).is_err() {
            return false;
        }
        let h_mon = MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if !GetMonitorInfoW(h_mon, &mut mi).as_bool() {
            return false;
        }
        fg_rect.left <= mi.rcMonitor.left
            && fg_rect.top <= mi.rcMonitor.top
            && fg_rect.right >= mi.rcMonitor.right
            && fg_rect.bottom >= mi.rcMonitor.bottom
    }
}

pub fn get_taskbar_bar_placement_info(
    bar_width_dips: f64,
    bar_height_dips: f64,
    placement_mode: TaskbarBarPlacementMode,
    offset_x: i32,
    custom_left: Option<f64>,
    custom_top: Option<f64>,
    exclude_self_hwnd: HWND,
) -> TaskbarBarPlacementInfo {
    let cls = to_wide_null("Shell_TrayWnd");
    let tray_wnd = unsafe { FindWindowW(PCWSTR(cls.as_ptr()), None) }.unwrap_or(HWND::default());
    let tray_visible = !tray_wnd.0.is_null() && unsafe { IsWindowVisible(tray_wnd) }.as_bool();

    let mut layout_opt = {
        let guard = LAYOUT_CACHE.lock().unwrap_or_else(|e| e.into_inner());
        guard.clone().filter(|l| {
            l.tray_visible == tray_visible && l.timestamp.elapsed().as_millis() < 2500
        })
    };

    if layout_opt.is_none() {
        let h_mon = unsafe {
            if tray_visible {
                MonitorFromWindow(tray_wnd, MONITOR_DEFAULTTONEAREST)
            } else {
                MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTONEAREST)
            }
        };
        let mut mi = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        unsafe {
            let _ = GetMonitorInfoW(h_mon, &mut mi);
        }
        let scale = get_monitor_scale(h_mon);
        let mon_dips = to_dips(mi.rcMonitor, scale);
        let work_dips = to_dips(mi.rcWork, scale);

        let mut taskbar_dips = ScreenRect::default();
        if tray_visible {
            let mut tb_px = RECT::default();
            if unsafe { GetWindowRect(tray_wnd, &mut tb_px) }.is_ok() {
                let c = to_dips(tb_px, scale);
                if !c.is_empty()
                    && c.right > mon_dips.left
                    && c.left < mon_dips.right
                    && c.bottom > mon_dips.top
                    && c.top < mon_dips.bottom
                {
                    taskbar_dips = c;
                }
            }
        }
        if taskbar_dips.is_empty() || taskbar_dips.width() < 10.0 || taskbar_dips.height() < 10.0 {
            taskbar_dips = if work_dips.top - mon_dips.top >= 20.0 {
                ScreenRect::new(mon_dips.left, mon_dips.top, mon_dips.right, work_dips.top)
            } else if work_dips.left - mon_dips.left >= 20.0 {
                ScreenRect::new(mon_dips.left, mon_dips.top, work_dips.left, mon_dips.bottom)
            } else if mon_dips.right - work_dips.right >= 20.0 {
                ScreenRect::new(work_dips.right, mon_dips.top, mon_dips.right, mon_dips.bottom)
            } else {
                ScreenRect::new(mon_dips.left, work_dips.bottom, mon_dips.right, mon_dips.bottom)
            };
        }

        let mut tray_notify_dips = None;
        if tray_visible {
            let tn_cls = to_wide_null("TrayNotifyWnd");
            let notify_wnd = unsafe { FindWindowExW(tray_wnd, None, PCWSTR(tn_cls.as_ptr()), None) }
                .unwrap_or(HWND::default());
            if !notify_wnd.0.is_null() && unsafe { IsWindowVisible(notify_wnd) }.as_bool() {
                let mut nr_px = RECT::default();
                if unsafe { GetWindowRect(notify_wnd, &mut nr_px) }.is_ok() {
                    let nr = to_dips(nr_px, scale);
                    if !nr.is_empty() && nr.width() > 20.0 && nr.height() > 14.0 {
                        tray_notify_dips = Some(nr);
                    }
                }
            }
        }

        let occupied = collect_occupied_rects(tray_wnd, tray_visible, taskbar_dips, scale, exclude_self_hwnd, &mut tray_notify_dips);

        let built = CachedTaskbarLayout {
            timestamp: Instant::now(),
            tray_visible,
            mon_dips,
            work_dips,
            taskbar_dips,
            tray_notify_dips,
            scale,
            occupied_rects: occupied,
            monitor_px: mi.rcMonitor,
        };
        *LAYOUT_CACHE.lock().unwrap_or_else(|e| e.into_inner()) = Some(built.clone());
        layout_opt = Some(built);
    }

    let layout = layout_opt.unwrap();
    let auto_hidden = is_taskbar_auto_hidden(tray_wnd, tray_visible, layout.monitor_px);

    let pt = TaskbarBarPlacementCalculator::calculate_bar_top_left(
        layout.mon_dips,
        layout.work_dips,
        layout.taskbar_dips,
        layout.tray_notify_dips,
        bar_width_dips,
        bar_height_dips,
        placement_mode,
        offset_x,
        custom_left,
        custom_top,
        &layout.occupied_rects,
    );

    TaskbarBarPlacementInfo {
        top_left: pt,
        shell_tray_visible: tray_visible,
        scale: layout.scale,
        occupied_count: layout.occupied_rects.len(),
        taskbar_auto_hidden: auto_hidden,
    }
}

pub fn get_flyout_position_dips(
    tray_hwnd: HWND,
    tray_icon_id: u32,
    flyout_width_dips: f64,
    flyout_height_dips: f64,
    preference: FlyoutAnchorPreference,
    custom_anchor_dips: Option<ScreenRect>,
) -> (ScreenPoint, TaskbarEdge, f64) {
    let mut cursor_px = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut cursor_px);
    }

    let tray_rect_px = if custom_anchor_dips.map(|r| !r.is_empty()).unwrap_or(false) {
        None
    } else {
        try_get_tray_icon_rect(tray_hwnd, tray_icon_id)
    };

    let target_pt = tray_rect_px
        .map(|r| POINT {
            x: ((r.left + r.right) * 0.5) as i32,
            y: ((r.top + r.bottom) * 0.5) as i32,
        })
        .unwrap_or(cursor_px);

    let h_mon = unsafe { MonitorFromPoint(target_pt, MONITOR_DEFAULTTONEAREST) };
    let mut mi = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    unsafe {
        let _ = GetMonitorInfoW(h_mon, &mut mi);
    }
    let scale = get_monitor_scale(h_mon);

    let mon_dips = to_dips(mi.rcMonitor, scale);
    let work_dips = to_dips(mi.rcWork, scale);
    let icon_dips = custom_anchor_dips
        .filter(|r| !r.is_empty())
        .or_else(|| tray_rect_px.map(|tr| ScreenRect::new(tr.left / scale, tr.top / scale, tr.right / scale, tr.bottom / scale)));
    let cursor_dips = ScreenPoint::new(cursor_px.x as f64 / scale, cursor_px.y as f64 / scale);
    let anchor_dips = icon_dips
        .map(|ir| ScreenPoint::new((ir.left + ir.right) * 0.5, (ir.top + ir.bottom) * 0.5))
        .unwrap_or(cursor_dips);

    let app_bar_edge = get_app_bar_edge();
    let detected_edge = FlyoutPlacementCalculator::infer_taskbar_edge(mon_dips, work_dips, Some(anchor_dips), app_bar_edge);
    let top_left = FlyoutPlacementCalculator::calculate_flyout_top_left(
        mon_dips,
        work_dips,
        flyout_width_dips,
        flyout_height_dips,
        icon_dips,
        Some(cursor_dips),
        preference,
        app_bar_edge,
        12.0,
    );

    (top_left, detected_edge, scale)
}

pub fn get_corner_position_dips(corner: OverlayCorner, width_dips: f64, height_dips: f64, margin: f64) -> (ScreenPoint, f64) {
    let mut cursor_px = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut cursor_px);
    }
    let h_mon = unsafe { MonitorFromPoint(cursor_px, MONITOR_DEFAULTTONEAREST) };
    let mut mi = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    unsafe {
        let _ = GetMonitorInfoW(h_mon, &mut mi);
    }
    let scale = get_monitor_scale(h_mon);
    let work = to_dips(mi.rcWork, scale);
    let pt = match corner {
        OverlayCorner::TopLeft => ScreenPoint::new(work.left + margin, work.top + margin),
        OverlayCorner::BottomLeft => ScreenPoint::new(work.left + margin, (work.bottom - height_dips - margin).max(work.top + margin)),
        OverlayCorner::BottomRight => ScreenPoint::new(
            (work.right - width_dips - margin).max(work.left + margin),
            (work.bottom - height_dips - margin).max(work.top + margin),
        ),
        OverlayCorner::TopRight => ScreenPoint::new((work.right - width_dips - margin).max(work.left + margin), work.top + margin),
    };
    (pt, scale)
}

pub fn get_cursor_monitor_scale() -> f64 {
    let mut cursor_px = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut cursor_px);
    }
    let h_mon = unsafe { MonitorFromPoint(cursor_px, MONITOR_DEFAULTTONEAREST) };
    get_monitor_scale(h_mon)
}

pub fn get_monitor_scale(h_mon: windows::Win32::Graphics::Gdi::HMONITOR) -> f64 {
    let mut dpi_x = 96u32;
    let mut dpi_y = 96u32;
    if unsafe { GetDpiForMonitor(h_mon, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y) }.is_ok() && dpi_x > 0 {
        dpi_x as f64 / 96.0
    } else {
        1.0
    }
}

fn is_taskbar_auto_hidden(tray_wnd: HWND, tray_visible: bool, monitor_px: RECT) -> bool {
    if !tray_visible || tray_wnd.0.is_null() {
        return false;
    }
    let mut abd = APPBARDATA {
        cbSize: std::mem::size_of::<APPBARDATA>() as u32,
        hWnd: tray_wnd,
        ..Default::default()
    };
    let state = unsafe { SHAppBarMessage(ABM_GETSTATE, &mut abd) } as u32;
    if (state & ABS_AUTOHIDE) == 0 {
        return false;
    }
    let mut tb = RECT::default();
    if unsafe { GetWindowRect(tray_wnd, &mut tb) }.is_err() {
        return false;
    }
    tb.top >= monitor_px.bottom - 4
        || tb.bottom <= monitor_px.top + 4
        || tb.left >= monitor_px.right - 4
        || tb.right <= monitor_px.left + 4
}

fn try_get_tray_icon_rect(hwnd: HWND, icon_id: u32) -> Option<ScreenRect> {
    if hwnd.0.is_null() {
        return None;
    }
    let id = NOTIFYICONIDENTIFIER {
        cbSize: std::mem::size_of::<NOTIFYICONIDENTIFIER>() as u32,
        hWnd: hwnd,
        uID: icon_id,
        guidItem: windows::core::GUID::zeroed(),
    };
    let rect = unsafe { Shell_NotifyIconGetRect(&id) }.ok()?;
    let sr = ScreenRect::new(rect.left as f64, rect.top as f64, rect.right as f64, rect.bottom as f64);
    if sr.is_empty() || sr.width() > 200.0 || sr.height() > 200.0 {
        None
    } else {
        Some(sr)
    }
}

fn get_app_bar_edge() -> TaskbarEdge {
    let mut abd = APPBARDATA {
        cbSize: std::mem::size_of::<APPBARDATA>() as u32,
        ..Default::default()
    };
    if unsafe { SHAppBarMessage(ABM_GETTASKBARPOS, &mut abd) } == 0 {
        return TaskbarEdge::Unknown;
    }
    match abd.uEdge {
        0 => TaskbarEdge::Left,
        1 => TaskbarEdge::Top,
        2 => TaskbarEdge::Right,
        3 => TaskbarEdge::Bottom,
        _ => TaskbarEdge::Unknown,
    }
}

struct ChildScanCtx {
    exclude_self: HWND,
    taskbar_dips: ScreenRect,
    right_zone_start: f64,
    scale: f64,
    expanded_tray: Option<ScreenRect>,
    occupied: Vec<ScreenRect>,
}

struct TopScanCtx {
    exclude_self: HWND,
    tray_wnd: HWND,
    taskbar_dips: ScreenRect,
    scale: f64,
    occupied: Vec<ScreenRect>,
}

fn collect_occupied_rects(
    tray_wnd: HWND,
    tray_visible: bool,
    taskbar_dips: ScreenRect,
    scale: f64,
    exclude_self: HWND,
    tray_notify_dips: &mut Option<ScreenRect>,
) -> Vec<ScreenRect> {
    let mut occupied = Vec::new();
    let right_zone_start = taskbar_dips.left + taskbar_dips.width() * 0.35;

    if tray_visible && !tray_wnd.0.is_null() {
        let mut ctx = ChildScanCtx {
            exclude_self,
            taskbar_dips,
            right_zone_start,
            scale,
            expanded_tray: *tray_notify_dips,
            occupied: Vec::new(),
        };
        unsafe {
            let _ = EnumChildWindows(tray_wnd, Some(enum_child_proc), LPARAM(&mut ctx as *mut _ as isize));
        }
        *tray_notify_dips = ctx.expanded_tray;
        occupied.extend(ctx.occupied);
    }

    let mut top_ctx = TopScanCtx {
        exclude_self,
        tray_wnd,
        taskbar_dips,
        scale,
        occupied,
    };
    unsafe {
        let _ = EnumWindows(Some(enum_top_proc), LPARAM(&mut top_ctx as *mut _ as isize));
    }
    top_ctx.occupied
}

unsafe extern "system" fn enum_child_proc(child: HWND, lparam: LPARAM) -> BOOL {
    let ctx = &mut *(lparam.0 as *mut ChildScanCtx);
    if child == ctx.exclude_self || !IsWindowVisible(child).as_bool() {
        return BOOL(1);
    }
    let mut c_px = RECT::default();
    if GetWindowRect(child, &mut c_px).is_err() {
        return BOOL(1);
    }
    let cr = to_dips(c_px, ctx.scale);
    if cr.is_empty()
        || cr.left < ctx.right_zone_start
        || cr.width() < 16.0
        || cr.width() > ctx.taskbar_dips.width() * 0.45
        || cr.height() < 14.0
    {
        return BOOL(1);
    }
    let cname = get_class_name(child);
    if matches!(
        cname.as_str(),
        "MSTaskSwWClass" | "ReBarWindow32" | "MSTaskListWClass" | "Start" | "TrayNotifyWnd"
    ) {
        return BOOL(1);
    }
    if let Some(tn) = ctx.expanded_tray {
        if cr.left < tn.left && cr.right >= tn.left - 8.0 && (tn.left - cr.left) <= 80.0 {
            ctx.expanded_tray = Some(ScreenRect::new(cr.left, tn.top, tn.right, tn.bottom));
            return BOOL(1);
        }
    }
    if !is_own_process_window(child) && cr.width() <= 460.0 && cr.height() <= ctx.taskbar_dips.height() + 12.0 {
        ctx.occupied.push(cr);
    }
    BOOL(1)
}

unsafe extern "system" fn enum_top_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let ctx = &mut *(lparam.0 as *mut TopScanCtx);
    if hwnd == ctx.exclude_self || hwnd == ctx.tray_wnd || !IsWindowVisible(hwnd).as_bool() {
        return BOOL(1);
    }
    if is_own_process_window(hwnd) {
        return BOOL(1);
    }
    let cname = get_class_name(hwnd);
    if matches!(
        cname.as_str(),
        "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd" | "Windows.UI.Core.CoreWindow"
    ) {
        return BOOL(1);
    }
    let mut w_px = RECT::default();
    if GetWindowRect(hwnd, &mut w_px).is_err() {
        return BOOL(1);
    }
    let wr = to_dips(w_px, ctx.scale);
    if wr.is_empty()
        || wr.width() < 24.0
        || wr.width() > 600.0
        || wr.height() < 16.0
        || wr.height() > ctx.taskbar_dips.height() + 28.0
    {
        return BOOL(1);
    }
    if wr.bottom > ctx.taskbar_dips.top + 2.0 && wr.top < ctx.taskbar_dips.bottom - 2.0 {
        ctx.occupied.push(wr);
    }
    BOOL(1)
}

fn get_class_name(hwnd: HWND) -> String {
    let mut buf = [0u16; 128];
    let len = unsafe { GetClassNameW(hwnd, &mut buf) } as usize;
    if len == 0 {
        String::new()
    } else {
        String::from_utf16_lossy(&buf[..len])
    }
}

fn to_dips(rc: RECT, scale: f64) -> ScreenRect {
    ScreenRect::new(
        rc.left as f64 / scale,
        rc.top as f64 / scale,
        rc.right as f64 / scale,
        rc.bottom as f64 / scale,
    )
}
