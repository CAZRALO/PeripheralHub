#![windows_subsystem = "windows"]

mod coordinator;
mod native;
mod render;
mod windows;

use crate::coordinator::Coordinator;
use crate::native::dwm;
use crate::native::shell_pos;
use crate::native::shortcut;
use crate::native::single_instance::{
    SingleInstanceIpc, IPC_CMD_SHOW_HUB, IPC_CMD_TOGGLE_WIDGET, WM_APP_IPC_CMD,
};
use crate::native::tray::*;
use crate::native::update_check::{self, UpdateCheckResult};
use crate::native::{to_wide_null, wide_to_string};
use crate::render::d2d::D2DContext;
use crate::windows::desktop_widget::DesktopWidgetWindow;
use crate::windows::device_edit_dialog::show_device_edit_dialog;
use crate::windows::flyout::{FlyoutHitAction, FlyoutWindow};
use crate::windows::gaming_overlay::GamingOverlayWindow;
use crate::windows::main_hub::{HubAction, HubPage, MainHubWindow};
use crate::windows::taskbar_bar::TaskbarBarWindow;
use chrono::Utc;
use peripheral_hub_core::i18n::tr;
use peripheral_hub_core::storage::default_app_data_dir;
use peripheral_hub_core::*;
use std::cell::RefCell;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use ::windows::core::PCWSTR;
use ::windows::Win32::Foundation::{COLORREF, HANDLE, HWND, LPARAM, LRESULT, POINT, WPARAM};
use ::windows::Win32::Graphics::Gdi::{
    CreateSolidBrush, DeleteObject, SetBkColor, SetTextColor, ValidateRect, HBRUSH, HDC,
};
use ::windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
use ::windows::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData};
use ::windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use ::windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
use ::windows::Win32::System::Threading::GetCurrentProcess;
use ::windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use ::windows::Win32::UI::Controls::Dialogs::{GetSaveFileNameW, OFN_OVERWRITEPROMPT, OPENFILENAMEW};
use ::windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, ReleaseCapture, SetCapture, VK_ESCAPE, VK_F5, VK_SHIFT};
use ::windows::Win32::UI::WindowsAndMessaging::*;

const TIMER_POLL: usize = 1;
const TIMER_HOTPLUG: usize = 2;
const TIMER_WATCHDOG: usize = 3;
const TIMER_OVERLAY_HIDE: usize = 4;

const EVENT_SYSTEM_FOREGROUND: u32 = 0x0003;
const WINEVENT_OUTOFCONTEXT: u32 = 0x0000;

struct AppRuntime {
    d2d: D2DContext,
    tray: TrayIconNative,
    coord: Coordinator,
    taskbar_bar: TaskbarBarWindow,
    flyout: FlyoutWindow,
    widget: DesktopWidgetWindow,
    overlay: GamingOverlayWindow,
    hub: MainHubWindow,
    pending_update: Arc<Mutex<Option<UpdateCheckResult>>>,
    fg_hook: HWINEVENTHOOK,
    edit_dark_brush: HBRUSH,
    edit_light_brush: HBRUSH,
}

thread_local! {
    static APP: RefCell<Option<AppRuntime>> = const { RefCell::new(None) };
}

fn main() {
    install_panic_hook();

    let args: Vec<String> = std::env::args().collect();
    let is_smoke_test = args.iter().any(|a| a.eq_ignore_ascii_case("--smoke-test"));

    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }

    shortcut::set_process_app_user_model_id();

    let d2d = match D2DContext::new() {
        Ok(c) => c,
        Err(e) => {
            write_crash_log("D2DContext::new", &format!("{}", e));
            unsafe { CoUninitialize() };
            return;
        }
    };

    if is_smoke_test {
        run_smoke_test(d2d);
        unsafe { CoUninitialize() };
        return;
    }

    let Some(ipc) = SingleInstanceIpc::try_acquire_primary(&args) else {
        unsafe { CoUninitialize() };
        return;
    };

    shortcut::ensure_start_menu_shortcut();

    let tray = TrayIconNative::create(Some(sink_wnd_proc));
    let sink_hwnd = tray.hwnd;
    ipc.start_server(sink_hwnd.0 as usize);

    let coord = Coordinator::new(sink_hwnd);
    let taskbar_bar = TaskbarBarWindow::create(Some(taskbar_wnd_proc));
    let flyout = FlyoutWindow::create(Some(flyout_wnd_proc));
    let widget = DesktopWidgetWindow::create(Some(widget_wnd_proc));
    let overlay = GamingOverlayWindow::create(Some(overlay_wnd_proc));
    let hub = MainHubWindow::create(Some(hub_wnd_proc));

    tray.set_overlay_hotkey(
        coord.settings.overlay_enabled,
        coord.settings.overlay_hotkey_modifiers,
        coord.settings.overlay_hotkey_virtual_key,
    );

    let fg_hook = unsafe {
        SetWinEventHook(
            EVENT_SYSTEM_FOREGROUND,
            EVENT_SYSTEM_FOREGROUND,
            None,
            Some(win_event_fg_proc),
            0,
            0,
            WINEVENT_OUTOFCONTEXT,
        )
    };

    let poll_ms = (coord.settings.poll_interval_seconds.clamp(15, 300) as u32) * 1000;
    let edit_dark_brush = unsafe { CreateSolidBrush(COLORREF(0x002D2D2D)) };
    let edit_light_brush = unsafe { CreateSolidBrush(COLORREF(0x00FFFFFF)) };
    let mut rt = AppRuntime {
        d2d,
        tray,
        coord,
        taskbar_bar,
        flyout,
        widget,
        overlay,
        hub,
        pending_update: Arc::new(Mutex::new(None)),
        fg_hook,
        edit_dark_brush,
        edit_light_brush,
    };

    rt.coord.refresh_tray_icon(&mut rt.tray, &rt.d2d);
    rt.taskbar_bar.sync(&rt.coord, &rt.d2d, true);
    rt.widget.sync(&rt.coord, &rt.d2d);
    rt.coord.trigger_scan();

    let start_minimized = args.iter().any(|a| a.eq_ignore_ascii_case("--minimized"));
    let toggle_flyout = args.iter().any(|a| a.eq_ignore_ascii_case("--toggle-flyout"));
    let toggle_widget = args.iter().any(|a| a.eq_ignore_ascii_case("--toggle-widget"));

    if toggle_flyout {
        rt.flyout.show_at_smart_anchor(&rt.coord, rt.tray.hwnd, &rt.d2d, None);
    } else if toggle_widget {
        rt.coord.apply_settings_update(&mut rt.tray, &rt.d2d, |s| s.widget_enabled = !s.widget_enabled, false);
        rt.widget.sync(&rt.coord, &rt.d2d);
    } else if !start_minimized {
        rt.hub.show_and_select(&rt.coord, &rt.d2d, None);
    } else {
        dwm::trim_working_set();
    }

    unsafe {
        let _ = SetTimer(sink_hwnd, TIMER_POLL, poll_ms, None);
        let _ = SetTimer(sink_hwnd, TIMER_WATCHDOG, 1200, None);
        let _ = SetTimer(sink_hwnd, TIMER_OVERLAY_HIDE, 200, None);
    }

    APP.with(|c| *c.borrow_mut() = Some(rt));

    let mut msg = MSG::default();
    while unsafe { GetMessageW(&mut msg, None, 0, 0) }.0 > 0 {
        unsafe {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }

    if let Some(rt) = APP.with(|c| c.borrow_mut().take()) {
        rt.coord.hid_24ghz.dispose();
        unsafe {
            if !rt.edit_dark_brush.0.is_null() {
                let _ = DeleteObject(rt.edit_dark_brush);
            }
            if !rt.edit_light_brush.0.is_null() {
                let _ = DeleteObject(rt.edit_light_brush);
            }
            if !rt.fg_hook.0.is_null() {
                let _ = UnhookWinEvent(rt.fg_hook);
            }
        }
    }
    drop(ipc);
    unsafe { CoUninitialize() };
}

fn run_smoke_test(d2d: D2DContext) {
    let mut tray = TrayIconNative::create(Some(sink_wnd_proc));
    let mut coord = Coordinator::new(tray.hwnd);
    coord.refresh_tray_icon(&mut tray, &d2d);
    coord.run_blocking_scan_for_smoke_test();

    // Enable TaskbarBar & Widget in-memory only (do not save) so smoke test verifies both surfaces
    coord.settings.taskbar_bar_enabled = true;
    coord.settings.widget_enabled = true;

    let mut taskbar_bar = TaskbarBarWindow::create(Some(taskbar_wnd_proc));
    let mut flyout = FlyoutWindow::create(Some(flyout_wnd_proc));
    let mut widget = DesktopWidgetWindow::create(Some(widget_wnd_proc));
    let mut overlay = GamingOverlayWindow::create(Some(overlay_wnd_proc));
    let mut hub = MainHubWindow::create(Some(hub_wnd_proc));

    taskbar_bar.sync(&coord, &d2d, true);
    std::thread::sleep(std::time::Duration::from_millis(60));
    taskbar_bar.hide();

    widget.sync(&coord, &d2d);
    widget.hide();

    overlay.show(&coord, &d2d);
    unsafe { let _ = ShowWindow(overlay.hwnd, SW_HIDE); }

    hub.show_and_select(&coord, &d2d, None);
    for p in [HubPage::History, HubPage::Widget, HubPage::Alerts, HubPage::Settings, HubPage::Devices] {
        hub.active_page = p;
        hub.paint(&coord, &d2d);
    }
    hub.hide_to_tray();

    flyout.show_at_smart_anchor(&coord, tray.hwnd, &d2d, None);
    flyout.hide_with_debounce();

    let (pos, edge, _scale) = shell_pos::get_flyout_position_dips(
        tray.hwnd,
        TRAY_ICON_ID,
        372.0,
        340.0,
        FlyoutAnchorPreference::AutoSmart,
        None,
    );

    let (ws_mb, priv_mb) = read_process_memory_mb();
    let conn_count = coord.devices.iter().filter(|d| d.is_connected).count();

    let mut lines = vec![
        format!("TimestampUtc={}", Utc::now().to_rfc3339()),
        "Runtime=RustNative-Win32-Direct2D".to_string(),
        "UiWindowsVerified=True".to_string(),
        format!("TaskbarBarPlacement={}", taskbar_bar.last_placement_summary),
        format!("DarkMode={}", coord.palette.is_dark),
        format!("SystemTrayLight={}", coord.palette.is_system_tray_light),
        format!("DetectedTaskbarEdge={:?}", edge),
        format!("FlyoutTopLeft=({:.0},{:.0})", pos.x, pos.y),
        format!("WorkingSetMB={:.2}", ws_mb),
        format!("PrivateMemoryMB={:.2}", priv_mb),
        format!("TotalDevicesFound={}", coord.devices.len()),
        format!("ConnectedDevices={}", conn_count),
    ];

    for d in &coord.devices {
        lines.push(format!(
            "Device: {} | Kind={:?} | Transport={:?} | Connected={} | Battery={}% | Provider={}",
            d.display_name(),
            d.effective_kind(),
            d.transport,
            d.is_connected,
            d.battery_percent.map(|p| p.to_string()).unwrap_or_else(|| "N/A".into()),
            d.provider_name
        ));
    }
    lines.push("--- Diagnostics ---".to_string());
    lines.push(coord.diagnostics.export_text());

    let log_dir = default_app_data_dir();
    let _ = fs::create_dir_all(&log_dir);
    let _ = fs::write(log_dir.join("smoke-test-report.txt"), lines.join("\r\n"));

    coord.hid_24ghz.dispose();
}

fn read_process_memory_mb() -> (f64, f64) {
    unsafe {
        let mut pmc = PROCESS_MEMORY_COUNTERS {
            cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
            ..Default::default()
        };
        if GetProcessMemoryInfo(GetCurrentProcess(), &mut pmc, pmc.cb).is_ok() {
            (
                pmc.WorkingSetSize as f64 / (1024.0 * 1024.0),
                pmc.PagefileUsage as f64 / (1024.0 * 1024.0),
            )
        } else {
            (0.0, 0.0)
        }
    }
}

fn with_app<F, R>(f: F) -> Option<R>
where
    F: FnOnce(&mut AppRuntime) -> R,
{
    APP.with(|cell| {
        let mut borrow = cell.try_borrow_mut().ok()?;
        borrow.as_mut().map(f)
    })
}

fn repaint_open_surfaces(rt: &mut AppRuntime) {
    rt.taskbar_bar.sync(&rt.coord, &rt.d2d, false);
    rt.widget.sync(&rt.coord, &rt.d2d);
    if rt.flyout.is_visible() {
        rt.flyout.paint(&rt.coord, &rt.d2d);
    }
    if rt.hub.is_visible() {
        rt.hub.reload_history(&rt.coord);
        rt.hub.paint(&rt.coord, &rt.d2d);
    }
    rt.hub.update_taskbar_progress(&rt.coord);
}

fn update_poll_timer(rt: &AppRuntime) {
    let ms = (rt.coord.settings.poll_interval_seconds.clamp(15, 300) as u32) * 1000;
    unsafe {
        let _ = SetTimer(rt.tray.hwnd, TIMER_POLL, ms, None);
    }
}

fn schedule_hotplug_debounce(rt: &AppRuntime) {
    unsafe {
        let _ = SetTimer(rt.tray.hwnd, TIMER_HOTPLUG, 900, None);
    }
}

unsafe extern "system" fn win_event_fg_proc(
    _hook: HWINEVENTHOOK,
    _event: u32,
    hwnd: HWND,
    _id_object: i32,
    _id_child: i32,
    _tid: u32,
    _time: u32,
) {
    if !hwnd.0.is_null() && dwm::is_own_process_window(hwnd) {
        return;
    }
    with_app(|rt| {
        if !rt.coord.settings.taskbar_bar_enabled || shell_pos::is_fullscreen_foreground_app() {
            return;
        }
        if rt.flyout.is_visible() {
            return;
        }
        if !rt.taskbar_bar.is_visible() {
            rt.taskbar_bar.sync(&rt.coord, &rt.d2d, true);
        } else {
            dwm::force_topmost_over_taskbar(rt.taskbar_bar.hwnd, true);
        }
    });
}

unsafe extern "system" fn sink_wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if let Some(res) = TrayIconNative::handle_tray_message(hwnd, msg, wparam, lparam) {
        return res;
    }

    match msg {
        WM_TIMER => {
            with_app(|rt| match wparam.0 {
                TIMER_POLL => rt.coord.trigger_scan(),
                TIMER_HOTPLUG => {
                    let _ = KillTimer(hwnd, TIMER_HOTPLUG);
                    rt.coord.trigger_scan();
                }
                TIMER_WATCHDOG => {
                    if rt.taskbar_bar.check_flash_expired() {
                        rt.taskbar_bar.sync(&rt.coord, &rt.d2d, true);
                    } else if rt.coord.settings.taskbar_bar_enabled {
                        if shell_pos::is_fullscreen_foreground_app() {
                            rt.taskbar_bar.hide();
                        } else if !rt.flyout.is_visible() {
                            rt.taskbar_bar.sync(&rt.coord, &rt.d2d, false);
                        }
                    }
                }
                TIMER_OVERLAY_HIDE => rt.overlay.tick_auto_hide(),
                _ => {}
            });
            LRESULT(0)
        }
        WM_APP_SCAN_DONE => {
            with_app(|rt| {
                if rt.coord.consume_scan_result(&mut rt.tray, &rt.d2d) {
                    repaint_open_surfaces(rt);
                    if (rt.coord.scan_count == 1 || rt.coord.scan_count % 10 == 0) && !rt.hub.is_visible() {
                        dwm::trim_working_set();
                    }
                }
            });
            LRESULT(0)
        }
        WM_APP_PASSIVE_HID | WM_APP_DEVICE_TOPOLOGY => {
            with_app(|rt| schedule_hotplug_debounce(rt));
            LRESULT(0)
        }
        WM_APP_POWER_RESUME => {
            with_app(|rt| {
                rt.coord.hid_24ghz.reset_passive_listeners();
                schedule_hotplug_debounce(rt);
            });
            LRESULT(0)
        }
        WM_APP_THEME_OR_SHELL => {
            with_app(|rt| {
                if wparam.0 == 1 {
                    rt.tray.on_taskbar_created();
                }
                shell_pos::invalidate_cache();
                rt.coord.refresh_theme_and_lang(&mut rt.tray, &rt.d2d);
                if rt.hub.is_visible() {
                    dwm::apply_fluent_backdrop(rt.hub.hwnd, rt.coord.palette.is_dark, rt.coord.settings.backdrop, false);
                }
                repaint_open_surfaces(rt);
            });
            LRESULT(0)
        }
        WM_APP_OVERLAY_HOTKEY => {
            with_app(|rt| rt.overlay.show(&rt.coord, &rt.d2d));
            LRESULT(0)
        }
        WM_APP_TRAY_LEFT => {
            with_app(|rt| rt.flyout.toggle(&rt.coord, rt.tray.hwnd, &rt.d2d, None));
            LRESULT(0)
        }
        WM_APP_TRAY_DOUBLE => {
            with_app(|rt| rt.hub.show_and_select(&rt.coord, &rt.d2d, None));
            LRESULT(0)
        }
        WM_APP_TRAY_RIGHT => {
            show_tray_context_menu(hwnd);
            LRESULT(0)
        }
        WM_APP_IPC_CMD => {
            with_app(|rt| match wparam.0 {
                IPC_CMD_SHOW_HUB => rt.hub.show_and_select(&rt.coord, &rt.d2d, None),
                IPC_CMD_TOGGLE_WIDGET => {
                    rt.coord.apply_settings_update(&mut rt.tray, &rt.d2d, |s| s.widget_enabled = !s.widget_enabled, false);
                    rt.widget.sync(&rt.coord, &rt.d2d);
                }
                _ => {
                    if rt.coord.settings.taskbar_click_action == TaskbarClickAction::OpenHub {
                        rt.hub.show_and_select(&rt.coord, &rt.d2d, None);
                    } else {
                        rt.flyout.toggle(&rt.coord, rt.tray.hwnd, &rt.d2d, None);
                    }
                }
            });
            LRESULT(0)
        }
        WM_APP_TOAST_ACTION => {
            with_app(|rt| {
                if rt.coord.handle_toast_actions() {
                    rt.hub.show_and_select(&rt.coord, &rt.d2d, None);
                }
            });
            LRESULT(0)
        }
        WM_APP_BT_TOGGLE_DONE => {
            with_app(|rt| {
                if let Some(ev) = rt.coord.consume_bt_result() {
                    let msg_txt = if ev.result.success {
                        if rt.coord.is_vi {
                            if ev.was_connected {
                                format!("Đã ngắt kết nối {}.", ev.device_name)
                            } else {
                                format!("Đã kết nối {}.", ev.device_name)
                            }
                        } else {
                            ev.result.message
                        }
                    } else {
                        format!("{}: {}", ev.device_name, ev.result.message)
                    };
                    rt.flyout.footer_status = msg_txt.clone();
                    rt.hub.action_banner = Some((msg_txt, !ev.result.success && ev.result.suggest_settings_fallback));
                    if ev.result.success {
                        rt.coord.trigger_scan();
                    }
                    repaint_open_surfaces(rt);
                }
            });
            LRESULT(0)
        }
        WM_APP_UPDATE_CHECK_DONE => {
            with_app(|rt| {
                if let Some(res) = rt.pending_update.lock().unwrap_or_else(|e| e.into_inner()).take() {
                    let vi = rt.coord.is_vi;
                    if !res.success {
                        rt.hub.update_status = if vi {
                            format!("Không thể kiểm tra ({}). Bản hiện tại: v{}", res.error_message.unwrap_or_default(), res.current_version)
                        } else {
                            format!("Could not check ({}). Current: v{}", res.error_message.unwrap_or_default(), res.current_version)
                        };
                        rt.hub.pending_update_url = None;
                    } else if res.has_update {
                        rt.hub.pending_update_url = res.release_url;
                        let lv = res.latest_version.unwrap_or_default();
                        rt.hub.update_status = if vi {
                            format!("Đã có bản mới {} (hiện tại: v{})", lv, res.current_version)
                        } else {
                            format!("New release {} available (current: v{})", lv, res.current_version)
                        };
                    } else {
                        rt.hub.pending_update_url = None;
                        rt.hub.update_status = if vi {
                            format!("Bạn đang dùng bản mới nhất (v{})", res.current_version)
                        } else {
                            format!("You are on the latest version (v{})", res.current_version)
                        };
                    }
                    if rt.hub.is_visible() {
                        rt.hub.paint(&rt.coord, &rt.d2d);
                    }
                }
            });
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

unsafe fn show_tray_context_menu(owner: HWND) {
    let vi = with_app(|rt| rt.coord.is_vi).unwrap_or(false);
    let Ok(menu) = CreatePopupMenu() else { return };
    for (id, key) in [
        (1usize, "menu_open_flyout"),
        (2, "menu_open_hub"),
        (3, "menu_toggle_taskbar_bar"),
        (4, "menu_toggle_widget"),
        (5, "menu_show_overlay"),
    ] {
        let w = to_wide_null(tr(key, vi));
        let _ = AppendMenuW(menu, MF_STRING, id, PCWSTR(w.as_ptr()));
    }
    let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
    let wr = to_wide_null(tr("menu_refresh", vi));
    let _ = AppendMenuW(menu, MF_STRING, 6, PCWSTR(wr.as_ptr()));
    let we = to_wide_null(tr("menu_exit", vi));
    let _ = AppendMenuW(menu, MF_STRING, 7, PCWSTR(we.as_ptr()));

    let mut pt = POINT::default();
    let _ = GetCursorPos(&mut pt);
    let _ = SetForegroundWindow(owner);
    let cmd = TrackPopupMenuEx(menu, (TPM_RETURNCMD | TPM_BOTTOMALIGN | TPM_RIGHTALIGN).0, pt.x, pt.y, owner, None).0 as usize;
    let _ = DestroyMenu(menu);

    match cmd {
        1 => { with_app(|rt| rt.flyout.show_at_smart_anchor(&rt.coord, rt.tray.hwnd, &rt.d2d, None)); }
        2 => { with_app(|rt| rt.hub.show_and_select(&rt.coord, &rt.d2d, None)); }
        3 => {
            with_app(|rt| {
                rt.coord.apply_settings_update(&mut rt.tray, &rt.d2d, |s| s.taskbar_bar_enabled = !s.taskbar_bar_enabled, false);
                repaint_open_surfaces(rt);
            });
        }
        4 => {
            with_app(|rt| {
                rt.coord.apply_settings_update(&mut rt.tray, &rt.d2d, |s| s.widget_enabled = !s.widget_enabled, false);
                repaint_open_surfaces(rt);
            });
        }
        5 => { with_app(|rt| rt.overlay.show(&rt.coord, &rt.d2d)); }
        6 => { with_app(|rt| rt.coord.trigger_scan()); }
        7 => PostQuitMessage(0),
        _ => {}
    }
}

unsafe extern "system" fn taskbar_wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_LBUTTONDOWN => {
            let mut pt = POINT::default();
            let _ = GetCursorPos(&mut pt);
            with_app(|rt| {
                rt.taskbar_bar.dragging = true;
                rt.taskbar_bar.drag_did_move = false;
                rt.taskbar_bar.drag_start_px = pt;
                rt.taskbar_bar.drag_start_left = rt.taskbar_bar.left_dips;
                rt.taskbar_bar.drag_start_top = rt.taskbar_bar.top_dips;
                rt.taskbar_bar.nudge_start_offset_x = rt.coord.settings.taskbar_bar_offset_x;
                let _ = SetCapture(hwnd);
            });
            LRESULT(0)
        }
        WM_LBUTTONDBLCLK => {
            with_app(|rt| {
                rt.taskbar_bar.dragging = false;
                let _ = ReleaseCapture();
                rt.hub.show_and_select(&rt.coord, &rt.d2d, None);
            });
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let mut pt = POINT::default();
            let _ = GetCursorPos(&mut pt);
            with_app(|rt| {
                if !rt.taskbar_bar.hovered {
                    rt.taskbar_bar.hovered = true;
                    rt.taskbar_bar.sync(&rt.coord, &rt.d2d, false);
                }
                if rt.taskbar_bar.dragging {
                    let dx = pt.x - rt.taskbar_bar.drag_start_px.x;
                    let dy = pt.y - rt.taskbar_bar.drag_start_px.y;
                    if dx.abs() > 4 || dy.abs() > 4 {
                        let mode = TaskbarBarWindow::effective_mode(&rt.coord.settings);
                        let sc = rt.taskbar_bar.scale.max(1.0);
                        if mode == TaskbarBarPlacementMode::FreeDrag {
                            rt.taskbar_bar.drag_did_move = true;
                            rt.taskbar_bar.left_dips = rt.taskbar_bar.drag_start_left + dx as f64 / sc;
                            rt.taskbar_bar.top_dips = rt.taskbar_bar.drag_start_top + dy as f64 / sc;
                            rt.taskbar_bar.sync(&rt.coord, &rt.d2d, false);
                        } else if (GetKeyState(VK_SHIFT.0 as i32) & 0x8000u16 as i16) != 0 {
                            rt.taskbar_bar.drag_did_move = true;
                            let delta = (dx as f64 / sc).round() as i32;
                            rt.coord.settings.taskbar_bar_offset_x = (rt.taskbar_bar.nudge_start_offset_x + delta).clamp(-250, 250);
                            rt.taskbar_bar.sync(&rt.coord, &rt.d2d, false);
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let _ = ReleaseCapture();
            with_app(|rt| {
                let was_drag = rt.taskbar_bar.drag_did_move;
                let was_down = rt.taskbar_bar.dragging;
                rt.taskbar_bar.dragging = false;
                rt.taskbar_bar.drag_did_move = false;
                if was_drag {
                    let mode = TaskbarBarWindow::effective_mode(&rt.coord.settings);
                    if mode == TaskbarBarPlacementMode::FreeDrag {
                        let l = rt.taskbar_bar.left_dips;
                        let t = rt.taskbar_bar.top_dips;
                        rt.coord.apply_settings_update(&mut rt.tray, &rt.d2d, |s| {
                            s.taskbar_bar_custom_left = Some(l);
                            s.taskbar_bar_custom_top = Some(t);
                        }, false);
                    } else {
                        rt.coord.settings_store.save(&rt.coord.settings);
                    }
                } else if was_down {
                    let anchor = rt.taskbar_bar.anchor_rect_dips();
                    rt.flyout.toggle(&rt.coord, rt.tray.hwnd, &rt.d2d, Some(anchor));
                }
            });
            LRESULT(0)
        }
        WM_RBUTTONUP => {
            show_taskbar_context_menu(hwnd);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

unsafe fn show_taskbar_context_menu(owner: HWND) {
    let snapshot = with_app(|rt| {
        let s = rt.coord.settings.clone();
        let vi = rt.coord.is_vi;
        let bt: Vec<(String, String, bool)> = rt
            .coord
            .devices
            .iter()
            .filter(|d| !d.is_hidden && d.can_toggle_connection)
            .take(8)
            .map(|d| {
                let lbl = match (d.is_connected, d.battery_percent) {
                    (true, Some(p)) => format!("{} ({}%)", d.display_name(), p),
                    _ => d.display_name().to_string(),
                };
                (d.id.clone(), lbl, d.is_connected)
            })
            .collect();
        (s, vi, bt)
    });
    let Some((s, vi, bt_list)) = snapshot else { return };
    let Ok(menu) = CreatePopupMenu() else { return };
    let mode = TaskbarBarWindow::effective_mode(&s);

    let add = |m: HMENU, id: usize, label: &str, checked: Option<bool>| {
        let w = to_wide_null(label);
        let flags = MF_STRING | match checked { Some(true) => MF_CHECKED, Some(false) => MF_UNCHECKED, None => MENU_ITEM_FLAGS(0) };
        let _ = AppendMenuW(m, flags, id, PCWSTR(w.as_ptr()));
    };

    add(menu, 1, if vi { "Mở bảng Quick Flyout" } else { "Open Quick Flyout" }, None);
    add(menu, 2, if vi { "Mở Device Hub" } else { "Open Device Hub" }, None);
    add(menu, 3, if vi { "Quét lại thiết bị ngay" } else { "Scan Devices Now" }, None);

    if !bt_list.is_empty() {
        if let Ok(sub) = CreatePopupMenu() {
            for (i, (_, lbl, conn)) in bt_list.iter().enumerate() {
                add(sub, 100 + i, lbl, Some(*conn));
            }
            let title = to_wide_null(if vi { "Kết nối nhanh Bluetooth" } else { "Quick Connect Bluetooth" });
            let _ = AppendMenuW(menu, MF_POPUP, sub.0 as usize, PCWSTR(title.as_ptr()));
        }
    }

    let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
    add(menu, 10, if vi { "Hiển thị: Icon + Tên ngắn + %" } else { "Display: Icon + Name + %" }, Some(s.taskbar_bar_display_mode == TaskbarBarDisplayMode::CompactNameAndPercent));
    add(menu, 11, if vi { "Hiển thị: Icon + %" } else { "Display: Icon + %" }, Some(s.taskbar_bar_display_mode == TaskbarBarDisplayMode::IconAndPercent));
    add(menu, 12, if vi { "Hiển thị: Chỉ Icon + Thanh pin" } else { "Display: Icon + Mini Bar" }, Some(s.taskbar_bar_display_mode == TaskbarBarDisplayMode::IconOnlyBar));
    add(menu, 13, if vi { "Chỉ hiện thiết bị có % pin" } else { "Only Show Battery %" }, Some(s.taskbar_bar_hide_no_battery_when_battery_present));
    add(menu, 14, if vi { "Hiện thanh pin mini" } else { "Show Mini Bar" }, Some(s.taskbar_bar_show_mini_bar));
    add(menu, 15, if vi { "Nền trong suốt theo Taskbar" } else { "Transparent Background" }, Some(s.taskbar_bar_transparent_bg));
    let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
    add(menu, 20, if vi { "Vị trí: Nằm trên Taskbar" } else { "Mode: On Taskbar" }, Some(mode == TaskbarBarPlacementMode::OnTaskbar));
    add(menu, 21, if vi { "Vị trí: Sát cạnh trên Taskbar" } else { "Mode: Above Taskbar Edge" }, Some(mode == TaskbarBarPlacementMode::AboveTaskbarEdge));
    add(menu, 22, if vi { "Vị trí: Kéo thả tự do (Seelen/Windhawk)" } else { "Mode: Free Drag (Seelen/Windhawk)" }, Some(mode == TaskbarBarPlacementMode::FreeDrag));
    let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
    add(menu, 30, if vi { "Ẩn khỏi Taskbar" } else { "Hide from Taskbar" }, None);

    let mut pt = POINT::default();
    let _ = GetCursorPos(&mut pt);
    let _ = SetForegroundWindow(owner);
    let cmd = TrackPopupMenuEx(menu, (TPM_RETURNCMD | TPM_LEFTALIGN).0, pt.x, pt.y, owner, None).0 as usize;
    let _ = DestroyMenu(menu);

    with_app(|rt| {
        match cmd {
            1 => {
                let anchor = rt.taskbar_bar.anchor_rect_dips();
                rt.flyout.toggle(&rt.coord, rt.tray.hwnd, &rt.d2d, Some(anchor));
            }
            2 => rt.hub.show_and_select(&rt.coord, &rt.d2d, None),
            3 => rt.coord.trigger_scan(),
            10 => rt.coord.apply_settings_update(&mut rt.tray, &rt.d2d, |c| { c.taskbar_bar_display_mode = TaskbarBarDisplayMode::CompactNameAndPercent; c.taskbar_bar_show_device_name = true; }, false),
            11 => rt.coord.apply_settings_update(&mut rt.tray, &rt.d2d, |c| { c.taskbar_bar_display_mode = TaskbarBarDisplayMode::IconAndPercent; c.taskbar_bar_show_device_name = false; }, false),
            12 => rt.coord.apply_settings_update(&mut rt.tray, &rt.d2d, |c| { c.taskbar_bar_display_mode = TaskbarBarDisplayMode::IconOnlyBar; c.taskbar_bar_show_device_name = false; }, false),
            13 => rt.coord.apply_settings_update(&mut rt.tray, &rt.d2d, |c| c.taskbar_bar_hide_no_battery_when_battery_present = !c.taskbar_bar_hide_no_battery_when_battery_present, false),
            14 => rt.coord.apply_settings_update(&mut rt.tray, &rt.d2d, |c| c.taskbar_bar_show_mini_bar = !c.taskbar_bar_show_mini_bar, false),
            15 => rt.coord.apply_settings_update(&mut rt.tray, &rt.d2d, |c| c.taskbar_bar_transparent_bg = !c.taskbar_bar_transparent_bg, false),
            20 => rt.coord.apply_settings_update(&mut rt.tray, &rt.d2d, |c| { c.taskbar_bar_placement_mode = TaskbarBarPlacementMode::OnTaskbar; c.taskbar_bar_auto_snap = true; }, false),
            21 => rt.coord.apply_settings_update(&mut rt.tray, &rt.d2d, |c| { c.taskbar_bar_placement_mode = TaskbarBarPlacementMode::AboveTaskbarEdge; c.taskbar_bar_auto_snap = true; }, false),
            22 => rt.coord.apply_settings_update(&mut rt.tray, &rt.d2d, |c| { c.taskbar_bar_placement_mode = TaskbarBarPlacementMode::FreeDrag; c.taskbar_bar_auto_snap = false; }, false),
            30 => rt.coord.apply_settings_update(&mut rt.tray, &rt.d2d, |c| c.taskbar_bar_enabled = false, false),
            n if n >= 100 && n < 100 + bt_list.len() => {
                let id = &bt_list[n - 100].0;
                if let Some(dev) = rt.coord.devices.iter().find(|d| &d.id == id).cloned() {
                    rt.coord.toggle_connection(dev);
                }
            }
            _ => {}
        }
        repaint_open_surfaces(rt);
    });
}

unsafe extern "system" fn widget_wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_LBUTTONDOWN => {
            let mut pt = POINT::default();
            let _ = GetCursorPos(&mut pt);
            with_app(|rt| {
                if !rt.coord.settings.widget_locked {
                    rt.widget.dragging = true;
                    rt.widget.drag_start_px = pt;
                    rt.widget.drag_start_left = rt.widget.left_dips;
                    rt.widget.drag_start_top = rt.widget.top_dips;
                    let _ = SetCapture(hwnd);
                }
            });
            LRESULT(0)
        }
        WM_LBUTTONDBLCLK => {
            with_app(|rt| rt.hub.show_and_select(&rt.coord, &rt.d2d, None));
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let mut pt = POINT::default();
            let _ = GetCursorPos(&mut pt);
            with_app(|rt| {
                if rt.widget.dragging {
                    let sc = rt.widget.scale.max(1.0);
                    rt.widget.left_dips = rt.widget.drag_start_left + (pt.x - rt.widget.drag_start_px.x) as f64 / sc;
                    rt.widget.top_dips = rt.widget.drag_start_top + (pt.y - rt.widget.drag_start_px.y) as f64 / sc;
                    rt.widget.sync(&rt.coord, &rt.d2d);
                }
            });
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let _ = ReleaseCapture();
            with_app(|rt| {
                if rt.widget.dragging {
                    rt.widget.dragging = false;
                    let l = rt.widget.left_dips;
                    let t = rt.widget.top_dips;
                    rt.coord.apply_settings_update(&mut rt.tray, &rt.d2d, |s| {
                        s.widget_left = Some(l);
                        s.widget_top = Some(t);
                    }, false);
                }
            });
            LRESULT(0)
        }
        WM_RBUTTONUP => {
            let snap = with_app(|rt| (rt.coord.settings.clone(), rt.coord.is_vi));
            if let Some((s, vi)) = snap {
                if let Ok(menu) = CreatePopupMenu() {
                    let add = |id: usize, lbl: &str, chk: Option<bool>| {
                        let w = to_wide_null(lbl);
                        let fl = MF_STRING | match chk { Some(true) => MF_CHECKED, Some(false) => MF_UNCHECKED, None => MENU_ITEM_FLAGS(0) };
                        let _ = AppendMenuW(menu, fl, id, PCWSTR(w.as_ptr()));
                    };
                    add(1, if s.widget_orientation == WidgetOrientation::Horizontal { if vi { "Chuyển sang dọc" } else { "Vertical Layout" } } else if vi { "Chuyển sang ngang" } else { "Horizontal Layout" }, None);
                    add(2, if vi { "Khóa vị trí (Xuyên chuột)" } else { "Lock Position (Click-Through)" }, Some(s.widget_locked));
                    add(3, if vi { "Chỉ hiện thiết bị pin yếu" } else { "Show Only Low-Battery" }, Some(s.widget_show_only_low_battery));
                    let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
                    add(4, if vi { "Mở Device Hub" } else { "Open Device Hub" }, None);
                    add(5, if vi { "Ẩn Widget" } else { "Hide Widget" }, None);
                    let mut pt = POINT::default();
                    let _ = GetCursorPos(&mut pt);
                    let cmd = TrackPopupMenuEx(menu, (TPM_RETURNCMD | TPM_LEFTALIGN).0, pt.x, pt.y, hwnd, None).0 as usize;
                    let _ = DestroyMenu(menu);
                    with_app(|rt| {
                        match cmd {
                            1 => rt.coord.apply_settings_update(&mut rt.tray, &rt.d2d, |c| {
                                c.widget_orientation = if c.widget_orientation == WidgetOrientation::Horizontal { WidgetOrientation::Vertical } else { WidgetOrientation::Horizontal };
                            }, false),
                            2 => rt.coord.apply_settings_update(&mut rt.tray, &rt.d2d, |c| c.widget_locked = !c.widget_locked, false),
                            3 => rt.coord.apply_settings_update(&mut rt.tray, &rt.d2d, |c| c.widget_show_only_low_battery = !c.widget_show_only_low_battery, false),
                            4 => rt.hub.show_and_select(&rt.coord, &rt.d2d, None),
                            5 => rt.coord.apply_settings_update(&mut rt.tray, &rt.d2d, |c| c.widget_enabled = false, false),
                            _ => {}
                        }
                        repaint_open_surfaces(rt);
                    });
                }
            }
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

unsafe extern "system" fn overlay_wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

unsafe extern "system" fn flyout_wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_ACTIVATE => {
            if (wparam.0 & 0xFFFF) == 0 /* WA_INACTIVE */ {
                with_app(|rt| rt.flyout.handle_deactivate());
            }
            LRESULT(0)
        }
        WM_KEYDOWN => {
            let vk = wparam.0 as u16;
            if vk == VK_ESCAPE.0 {
                with_app(|rt| rt.flyout.hide_with_debounce());
            } else if vk == VK_F5.0 {
                with_app(|rt| {
                    rt.coord.trigger_scan();
                    rt.flyout.paint(&rt.coord, &rt.d2d);
                });
            }
            LRESULT(0)
        }
        WM_PAINT => {
            with_app(|rt| rt.flyout.paint(&rt.coord, &rt.d2d));
            let _ = ValidateRect(hwnd, None);
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let x = (lparam.0 & 0xFFFF) as i16 as f32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
            with_app(|rt| {
                let sc = rt.flyout.scale.max(1.0) as f32;
                rt.flyout.hover_pt = Some((x / sc, y / sc));
                rt.flyout.paint(&rt.coord, &rt.d2d);
            });
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam.0 >> 16) as i16) as f32;
            with_app(|rt| {
                rt.flyout.scroll_y = (rt.flyout.scroll_y - delta * 0.4).clamp(0.0, rt.flyout.max_scroll);
                rt.flyout.paint(&rt.coord, &rt.d2d);
            });
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let x = (lparam.0 & 0xFFFF) as i16 as f32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
            let hit = with_app(|rt| {
                let sc = rt.flyout.scale.max(1.0) as f32;
                rt.flyout.hit_test(x / sc, y / sc)
            })
            .flatten();

            if let Some(act) = hit {
                match act {
                    FlyoutHitAction::Refresh => { with_app(|rt| { rt.coord.trigger_scan(); rt.flyout.paint(&rt.coord, &rt.d2d); }); }
                    FlyoutHitAction::ToggleTaskbarBar => {
                        with_app(|rt| {
                            rt.coord.apply_settings_update(&mut rt.tray, &rt.d2d, |s| s.taskbar_bar_enabled = !s.taskbar_bar_enabled, false);
                            repaint_open_surfaces(rt);
                        });
                    }
                    FlyoutHitAction::ToggleWidget => {
                        with_app(|rt| {
                            rt.coord.apply_settings_update(&mut rt.tray, &rt.d2d, |s| s.widget_enabled = !s.widget_enabled, false);
                            repaint_open_surfaces(rt);
                        });
                    }
                    FlyoutHitAction::OpenHub(id) => {
                        with_app(|rt| {
                            rt.flyout.hide_with_debounce();
                            rt.hub.show_and_select(&rt.coord, &rt.d2d, id);
                        });
                    }
                    FlyoutHitAction::EnableDemo => {
                        with_app(|rt| {
                            rt.coord.apply_settings_update(&mut rt.tray, &rt.d2d, |s| s.enable_demo_mode = true, true);
                            repaint_open_surfaces(rt);
                        });
                    }
                    FlyoutHitAction::ToggleOfflineExpanded => {
                        with_app(|rt| {
                            rt.flyout.offline_expanded = !rt.flyout.offline_expanded;
                            rt.flyout.paint(&rt.coord, &rt.d2d);
                        });
                    }
                    FlyoutHitAction::ToggleConnection(id) => {
                        with_app(|rt| {
                            if let Some(dev) = rt.coord.devices.iter().find(|d| d.id == id).cloned() {
                                rt.flyout.footer_status = if rt.coord.is_vi { "Đang xử lý kết nối...".into() } else { "Updating connection...".into() };
                                rt.coord.toggle_connection(dev);
                                rt.flyout.paint(&rt.coord, &rt.d2d);
                            }
                        });
                    }
                    FlyoutHitAction::DeviceMore(id) => show_device_more_menu(hwnd, &id),
                }
            }
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

unsafe fn show_device_more_menu(owner: HWND, dev_id: &str) {
    let info = with_app(|rt| {
        rt.flyout.suppress_deactivate = true;
        let d = rt.coord.devices.iter().find(|x| x.id == dev_id).cloned();
        (d, rt.coord.is_vi)
    });
    let Some((Some(dev), vi)) = info else {
        with_app(|rt| rt.flyout.suppress_deactivate = false);
        return;
    };

    if let Ok(menu) = CreatePopupMenu() {
        let add = |id: usize, lbl: &str| {
            let w = to_wide_null(lbl);
            let _ = AppendMenuW(menu, MF_STRING, id, PCWSTR(w.as_ptr()));
        };
        add(1, if dev.is_pinned { if vi { "Bỏ ghim khỏi khay" } else { "Unpin from tray" } } else if vi { "Ghim lên khay hệ thống" } else { "Pin to tray icon" });
        add(2, if vi { "Đổi tên / Đổi biểu tượng..." } else { "Rename / Icon..." });
        add(3, if vi { "Xem lịch sử & ước lượng pin" } else { "View history & forecast" });
        add(4, if dev.notifications_enabled { if vi { "Tắt cảnh báo thiết bị này" } else { "Mute device alerts" } } else if vi { "Bật lại cảnh báo" } else { "Unmute device alerts" });

        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        let cmd = TrackPopupMenuEx(menu, (TPM_RETURNCMD | TPM_LEFTALIGN).0, pt.x, pt.y, owner, None).0 as usize;
        let _ = DestroyMenu(menu);

        match cmd {
            1 => {
                with_app(|rt| {
                    rt.coord.pin_device_to_tray(&dev.id, &mut rt.tray, &rt.d2d);
                    repaint_open_surfaces(rt);
                });
            }
            2 => open_edit_dialog_for(owner, &dev.id),
            3 => {
                with_app(|rt| {
                    rt.flyout.hide_with_debounce();
                    rt.hub.show_and_select(&rt.coord, &rt.d2d, Some(dev.id.clone()));
                });
            }
            4 => {
                with_app(|rt| {
                    rt.coord.set_device_notifications(&dev.id, !dev.notifications_enabled);
                    repaint_open_surfaces(rt);
                });
            }
            _ => {}
        }
    }
    with_app(|rt| rt.flyout.suppress_deactivate = false);
}

fn open_edit_dialog_for(owner: HWND, dev_id: &str) {
    let data = with_app(|rt| {
        let d = rt.coord.devices.iter().find(|x| x.id == dev_id).cloned()?;
        Some((d, rt.coord.palette, rt.coord.settings.backdrop, rt.coord.is_vi, &rt.d2d as *const D2DContext))
    })
    .flatten();
    let Some((dev, pal, bd, vi, d2d_ptr)) = data else { return };
    let d2d_ref = unsafe { &*d2d_ptr };
    if let Some(res) = show_device_edit_dialog(owner, &dev, pal, bd, vi, d2d_ref) {
        with_app(|rt| {
            rt.coord.save_device_customization(
                &dev.id,
                res.custom_name,
                res.custom_kind,
                Some(res.is_hidden),
                Some(res.notifications_enabled),
                res.custom_low,
                res.custom_critical,
                res.clear_custom_thresholds,
            );
            repaint_open_surfaces(rt);
        });
    }
}

unsafe extern "system" fn hub_wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_CTLCOLOREDIT => {
            let hdc = HDC(wparam.0 as *mut _);
            let res = with_app(|rt| {
                let is_dark = rt.coord.palette.is_dark;
                let brush = if is_dark { rt.edit_dark_brush } else { rt.edit_light_brush };
                (is_dark, brush)
            });
            if let Some((is_dark, brush)) = res {
                SetTextColor(hdc, COLORREF(if is_dark { 0x00FFFFFF } else { 0x00181818 }));
                SetBkColor(hdc, COLORREF(if is_dark { 0x002D2D2D } else { 0x00FFFFFF }));
                return LRESULT(brush.0 as isize);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_CLOSE => {
            with_app(|rt| rt.hub.hide_to_tray());
            LRESULT(0)
        }
        WM_GETMINMAXINFO => {
            let mmi = &mut *(lparam.0 as *mut MINMAXINFO);
            mmi.ptMinTrackSize.x = 820;
            mmi.ptMinTrackSize.y = 560;
            LRESULT(0)
        }
        WM_SIZE => {
            with_app(|rt| {
                if rt.hub.is_visible() {
                    rt.hub.paint(&rt.coord, &rt.d2d);
                }
            });
            LRESULT(0)
        }
        WM_COMMAND => {
            // Live search box change (EN_CHANGE = 0x0300)
            let code = ((wparam.0 >> 16) & 0xFFFF) as u32;
            if code == 0x0300 {
                with_app(|rt| {
                    if rt.hub.is_visible() {
                        rt.hub.paint(&rt.coord, &rt.d2d);
                    }
                });
            }
            LRESULT(0)
        }
        WM_PAINT => {
            with_app(|rt| rt.hub.paint(&rt.coord, &rt.d2d));
            let _ = ValidateRect(hwnd, None);
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam.0 >> 16) as i16) as f32;
            with_app(|rt| {
                rt.hub.scroll_y = (rt.hub.scroll_y - delta * 0.45).clamp(0.0, rt.hub.max_scroll);
                rt.hub.paint(&rt.coord, &rt.d2d);
            });
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let x = (lparam.0 & 0xFFFF) as i16 as f32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
            with_app(|rt| {
                let sc = rt.hub.scale.max(1.0) as f32;
                let dx = x / sc;
                let dy = y / sc;
                rt.hub.hover_pt = Some((dx, dy));
                if let Some((sid, rc, min_v, max_v)) = rt.hub.dragging_slider {
                    apply_hub_slider(rt, sid, rc, min_v, max_v, dx);
                } else {
                    rt.hub.paint(&rt.coord, &rt.d2d);
                }
            });
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let _ = ReleaseCapture();
            with_app(|rt| {
                rt.hub.dragging_slider = None;
            });
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let x = (lparam.0 & 0xFFFF) as i16 as f32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
            let hit = with_app(|rt| {
                let sc = rt.hub.scale.max(1.0) as f32;
                (rt.hub.hit_test(x / sc, y / sc), x / sc)
            });
            if let Some((Some((_rc, act)), dx)) = hit {
                handle_hub_action(hwnd, act, dx);
            }
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

fn apply_hub_slider(rt: &mut AppRuntime, id: u32, rc: crate::render::ui_kit::UiRect, min_v: f32, max_v: f32, x: f32) {
    let f = ((x - rc.x - 8.0) / (rc.w - 16.0).max(1.0)).clamp(0.0, 1.0);
    let val = min_v + f * (max_v - min_v);
    match id {
        1 => rt.coord.apply_settings_update(&mut rt.tray, &rt.d2d, |s| s.taskbar_bar_offset_x = val.round() as i32, false),
        2 => rt.coord.apply_settings_update(&mut rt.tray, &rt.d2d, |s| s.widget_opacity = val as f64, false),
        3 => rt.coord.apply_settings_update(&mut rt.tray, &rt.d2d, |s| {
            s.low_battery_threshold = val.round() as i32;
            if s.critical_battery_threshold > s.low_battery_threshold {
                s.critical_battery_threshold = s.low_battery_threshold;
            }
        }, false),
        4 => rt.coord.apply_settings_update(&mut rt.tray, &rt.d2d, |s| {
            s.critical_battery_threshold = (val.round() as i32).min(s.low_battery_threshold);
        }, false),
        _ => {}
    }
    repaint_open_surfaces(rt);
}

unsafe fn handle_hub_action(owner: HWND, act: HubAction, click_x: f32) {
    match act {
        HubAction::Nav(p) => {
            with_app(|rt| {
                rt.hub.active_page = p;
                rt.hub.scroll_y = 0.0;
                if p == HubPage::History {
                    rt.hub.reload_history(&rt.coord);
                }
                rt.hub.paint(&rt.coord, &rt.d2d);
            });
        }
        HubAction::Filter(f) => {
            with_app(|rt| {
                rt.hub.filter = f;
                rt.hub.paint(&rt.coord, &rt.d2d);
            });
        }
        HubAction::ToggleShowHidden => {
            with_app(|rt| {
                rt.hub.show_hidden = !rt.hub.show_hidden;
                rt.hub.paint(&rt.coord, &rt.d2d);
            });
        }
        HubAction::Refresh => { with_app(|rt| { rt.coord.trigger_scan(); rt.hub.paint(&rt.coord, &rt.d2d); }); }
        HubAction::EnableDemo => {
            with_app(|rt| {
                rt.coord.apply_settings_update(&mut rt.tray, &rt.d2d, |s| s.enable_demo_mode = true, true);
                repaint_open_surfaces(rt);
            });
        }
        HubAction::OpenBtSettings => update_check::open_url_shell(owner, "ms-settings:bluetooth"),
        HubAction::ToggleConnect(id) => {
            with_app(|rt| {
                if let Some(d) = rt.coord.devices.iter().find(|x| x.id == id).cloned() {
                    rt.coord.toggle_connection(d);
                }
            });
        }
        HubAction::PinDevice(id) => {
            with_app(|rt| {
                rt.coord.pin_device_to_tray(&id, &mut rt.tray, &rt.d2d);
                repaint_open_surfaces(rt);
            });
        }
        HubAction::EditDevice(id) => open_edit_dialog_for(owner, &id),
        HubAction::ViewHistory(id) => {
            with_app(|rt| rt.hub.show_and_select(&rt.coord, &rt.d2d, Some(id)));
        }
        HubAction::DismissBanner => {
            with_app(|rt| {
                rt.hub.action_banner = None;
                rt.hub.paint(&rt.coord, &rt.d2d);
            });
        }
        HubAction::HistorySelectDevice => show_history_device_menu(owner),
        HubAction::HistoryRange(hrs) => {
            with_app(|rt| {
                rt.hub.history_hours = hrs;
                rt.hub.reload_history(&rt.coord);
                rt.hub.paint(&rt.coord, &rt.d2d);
            });
        }
        HubAction::ExportCsv => export_history_csv_dialog(owner),
        HubAction::SliderSetting(id, rc, min_v, max_v) => {
            with_app(|rt| {
                rt.hub.dragging_slider = Some((id, rc, min_v, max_v));
                let _ = SetCapture(owner);
                apply_hub_slider(rt, id, rc, min_v, max_v, click_x);
            });
        }
        HubAction::ToggleSetting(id) => {
            with_app(|rt| {
                let rescan = matches!(id, 14 | 15 | 16);
                rt.coord.apply_settings_update(&mut rt.tray, &rt.d2d, |s| match id {
                    1 => s.taskbar_bar_enabled = !s.taskbar_bar_enabled,
                    2 => s.taskbar_bar_transparent_bg = !s.taskbar_bar_transparent_bg,
                    3 => {
                        s.taskbar_bar_show_device_name = !s.taskbar_bar_show_device_name;
                        if !s.taskbar_bar_show_device_name && s.taskbar_bar_display_mode == TaskbarBarDisplayMode::CompactNameAndPercent {
                            s.taskbar_bar_display_mode = TaskbarBarDisplayMode::IconAndPercent;
                        } else if s.taskbar_bar_show_device_name && s.taskbar_bar_display_mode == TaskbarBarDisplayMode::IconAndPercent {
                            s.taskbar_bar_display_mode = TaskbarBarDisplayMode::CompactNameAndPercent;
                        }
                    }
                    4 => s.taskbar_bar_show_mini_bar = !s.taskbar_bar_show_mini_bar,
                    5 => s.taskbar_bar_hide_no_battery_when_battery_present = !s.taskbar_bar_hide_no_battery_when_battery_present,
                    6 => s.widget_enabled = !s.widget_enabled,
                    7 => s.widget_locked = !s.widget_locked,
                    8 => s.widget_show_only_low_battery = !s.widget_show_only_low_battery,
                    9 => s.overlay_enabled = !s.overlay_enabled,
                    10 => s.notify_on_full_charge = !s.notify_on_full_charge,
                    11 => s.respect_quiet_hours = !s.respect_quiet_hours,
                    12 => s.show_taskbar_progress_overlay = !s.show_taskbar_progress_overlay,
                    13 => s.launch_at_startup = !s.launch_at_startup,
                    14 => s.enable24_ghz_hid_scan = !s.enable24_ghz_hid_scan,
                    15 => s.enable_ble_gatt_probe = !s.enable_ble_gatt_probe,
                    16 => s.enable_demo_mode = !s.enable_demo_mode,
                    _ => {}
                }, rescan);
                dwm::apply_fluent_backdrop(rt.hub.hwnd, rt.coord.palette.is_dark, rt.coord.settings.backdrop, false);
                repaint_open_surfaces(rt);
            });
        }
        HubAction::ComboSetting(id) => show_hub_combo_menu(owner, id),
        HubAction::LocateTaskbarBar => {
            with_app(|rt| {
                rt.coord.apply_settings_update(&mut rt.tray, &rt.d2d, |s| s.taskbar_bar_enabled = true, false);
                rt.taskbar_bar.flash_locate(&rt.coord, &rt.d2d);
                rt.hub.taskbar_status = rt.taskbar_bar.last_placement_summary.clone();
                rt.hub.paint(&rt.coord, &rt.d2d);
            });
        }
        HubAction::ResetTaskbarBarPos => {
            with_app(|rt| {
                rt.coord.apply_settings_update(&mut rt.tray, &rt.d2d, |s| {
                    s.taskbar_bar_placement_mode = TaskbarBarPlacementMode::OnTaskbar;
                    s.taskbar_bar_auto_snap = true;
                    s.taskbar_bar_offset_x = 0;
                    s.taskbar_bar_custom_left = None;
                    s.taskbar_bar_custom_top = None;
                }, false);
                rt.taskbar_bar.flash_locate(&rt.coord, &rt.d2d);
                rt.hub.taskbar_status = rt.taskbar_bar.last_placement_summary.clone();
                rt.hub.paint(&rt.coord, &rt.d2d);
            });
        }
        HubAction::PinAppToTaskbar => {
            shortcut::ensure_start_menu_shortcut();
            let lnk = shortcut::get_start_menu_shortcut_path();
            let args = format!("/select,\"{}\"", lnk.to_string_lossy());
            let op = to_wide_null("open");
            let exe = to_wide_null("explorer.exe");
            let arg_w = to_wide_null(&args);
            ::windows::Win32::UI::Shell::ShellExecuteW(owner, PCWSTR(op.as_ptr()), PCWSTR(exe.as_ptr()), PCWSTR(arg_w.as_ptr()), PCWSTR::null(), SW_SHOWNORMAL);
        }
        HubAction::ResetWidgetPos => {
            with_app(|rt| {
                rt.coord.apply_settings_update(&mut rt.tray, &rt.d2d, |s| {
                    s.widget_left = None;
                    s.widget_top = None;
                    s.widget_locked = false;
                }, false);
                repaint_open_surfaces(rt);
            });
        }
        HubAction::TestOverlay => { with_app(|rt| rt.overlay.show(&rt.coord, &rt.d2d)); }
        HubAction::TestToast => {
            with_app(|rt| rt.coord.notifications.send_test_notification(&rt.tray, rt.coord.settings.snooze_minutes, rt.coord.is_vi));
        }
        HubAction::ClearSnooze(id) => {
            with_app(|rt| {
                rt.coord.clear_snooze(&id);
                rt.hub.paint(&rt.coord, &rt.d2d);
            });
        }
        HubAction::ToggleDeviceNotif(id) => {
            with_app(|rt| {
                if let Some(d) = rt.coord.devices.iter().find(|x| x.id == id) {
                    let next = !d.notifications_enabled;
                    rt.coord.set_device_notifications(&id, next);
                    rt.hub.paint(&rt.coord, &rt.d2d);
                }
            });
        }
        HubAction::RegisterShortcut => {
            let ok = shortcut::ensure_start_menu_shortcut();
            with_app(|rt| {
                rt.hub.shortcut_status = if ok {
                    if rt.coord.is_vi { "Đã tạo shortcut Start Menu! Chuột phải → Pin to taskbar.".into() } else { "Registered in Start Menu! Right-click → Pin to taskbar.".into() }
                } else {
                    "Failed to create shortcut.".into()
                };
                rt.hub.paint(&rt.coord, &rt.d2d);
            });
        }
        HubAction::CopyDiagLog => {
            if let Some(txt) = with_app(|rt| rt.coord.diagnostics.export_text()) {
                copy_text_to_clipboard(owner, &txt);
            }
        }
        HubAction::CheckUpdates => {
            let data = with_app(|rt| {
                rt.hub.update_status = if rt.coord.is_vi { "Đang kiểm tra bản mới trên GitHub...".into() } else { "Checking GitHub Releases...".into() };
                rt.hub.paint(&rt.coord, &rt.d2d);
                (rt.pending_update.clone(), rt.tray.hwnd.0 as usize)
            });
            if let Some((slot, sink_val)) = data {
                std::thread::Builder::new()
                    .name("update-check".into())
                    .spawn(move || {
                        let res = update_check::check_latest_blocking();
                        *slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(res);
                        let _ = PostMessageW(HWND(sink_val as *mut _), WM_APP_UPDATE_CHECK_DONE, WPARAM(0), LPARAM(0));
                    })
                    .ok();
            }
        }
        HubAction::OpenUpdateUrl => {
            if let Some(url) = with_app(|rt| rt.hub.pending_update_url.clone()).flatten() {
                update_check::open_url_shell(owner, &url);
            }
        }
        HubAction::ClearHistory => {
            let vi = with_app(|rt| rt.coord.is_vi).unwrap_or(false);
            let txt = to_wide_null(if vi { "Xóa toàn bộ lịch sử pin và phiên sạc?" } else { "Clear all battery history and charge sessions?" });
            let cap = to_wide_null(if vi { "Xác nhận" } else { "Confirm" });
            if MessageBoxW(owner, PCWSTR(txt.as_ptr()), PCWSTR(cap.as_ptr()), MB_YESNO | MB_ICONQUESTION) == IDYES {
                with_app(|rt| {
                    rt.coord.clear_battery_history();
                    rt.hub.update_status = if vi { "Đã xóa lịch sử pin.".into() } else { "Battery history cleared.".into() };
                    repaint_open_surfaces(rt);
                });
            }
        }
        HubAction::ResetDefaults => {
            let vi = with_app(|rt| rt.coord.is_vi).unwrap_or(false);
            let txt = to_wide_null(if vi { "Khôi phục toàn bộ cài đặt về mặc định?" } else { "Reset all settings to defaults?" });
            let cap = to_wide_null(if vi { "Khôi phục" } else { "Reset Settings" });
            if MessageBoxW(owner, PCWSTR(txt.as_ptr()), PCWSTR(cap.as_ptr()), MB_YESNO | MB_ICONWARNING) == IDYES {
                with_app(|rt| {
                    rt.coord.reset_defaults(&mut rt.tray, &rt.d2d);
                    update_poll_timer(rt);
                    dwm::apply_fluent_backdrop(rt.hub.hwnd, rt.coord.palette.is_dark, rt.coord.settings.backdrop, false);
                    rt.hub.update_status = if vi { "Đã khôi phục mặc định.".into() } else { "Settings reset to defaults.".into() };
                    repaint_open_surfaces(rt);
                });
            }
        }
    }
}

unsafe fn show_history_device_menu(owner: HWND) {
    let items: Vec<(String, String)> = with_app(|rt| {
        rt.coord.devices.iter().map(|d| (d.id.clone(), d.display_name().to_string())).collect()
    })
    .unwrap_or_default();
    if items.is_empty() {
        return;
    }
    let Ok(menu) = CreatePopupMenu() else { return };
    for (i, (_, name)) in items.iter().enumerate() {
        let w = to_wide_null(name);
        let _ = AppendMenuW(menu, MF_STRING, i + 1, PCWSTR(w.as_ptr()));
    }
    let mut pt = POINT::default();
    let _ = GetCursorPos(&mut pt);
    let cmd = TrackPopupMenuEx(menu, (TPM_RETURNCMD | TPM_LEFTALIGN).0, pt.x, pt.y, owner, None).0 as usize;
    let _ = DestroyMenu(menu);
    if cmd >= 1 && cmd <= items.len() {
        let id = items[cmd - 1].0.clone();
        with_app(|rt| {
            rt.hub.history_device_id = Some(id);
            rt.hub.reload_history(&rt.coord);
            rt.hub.paint(&rt.coord, &rt.d2d);
        });
    }
}

unsafe fn show_hub_combo_menu(owner: HWND, id: u32) {
    let vi = with_app(|rt| rt.coord.is_vi).unwrap_or(false);
    let options: Vec<&str> = match id {
        1 => if vi { vec!["Trên Taskbar", "Sát mép Taskbar", "Kéo thả tự do (Seelen/Windhawk)"] } else { vec!["On Taskbar", "Above Taskbar Edge", "Free Drag (Seelen/Windhawk)"] },
        2 => if vi { vec!["Icon + Tên ngắn + %", "Chỉ Icon + %", "Chỉ Icon + Thanh pin"] } else { vec!["Icon + Short Name + %", "Icon + % Only", "Icon + Mini Bar"] },
        3 => if vi { vec!["1 thiết bị", "2 thiết bị", "3 thiết bị", "4 thiết bị", "5 thiết bị"] } else { vec!["1 device", "2 devices", "3 devices", "4 devices", "5 devices"] },
        4 => if vi { vec!["Nằm ngang", "Dọc"] } else { vec!["Horizontal", "Vertical"] },
        5 => vec!["Ctrl + Alt + B", "Ctrl + Shift + B", "Alt + Shift + B", "Ctrl + Alt + P"],
        6 => if vi { vec!["Trên - Phải", "Trên - Trái", "Dưới - Phải", "Dưới - Trái"] } else { vec!["Top Right", "Top Left", "Bottom Right", "Bottom Left"] },
        7 => vec!["2s", "3s", "4s", "6s", "8s", "10s"],
        8 => if vi { vec!["15 phút", "30 phút", "60 phút", "2 giờ"] } else { vec!["15 min", "30 min", "60 min", "2 hours"] },
        9 => if vi { vec!["Đồng bộ Windows", "Sáng (Light)", "Tối (Dark)"] } else { vec!["System", "Light", "Dark"] },
        10 => if vi { vec!["Tự động", "Mica", "Acrylic", "Nền đặc (Solid)"] } else { vec!["Auto", "Mica", "Acrylic", "Solid"] },
        11 => if vi { vec!["Tự động", "Tiếng Việt", "English"] } else { vec!["Auto", "Tiếng Việt", "English"] },
        12 => if vi { vec!["Số % + Thanh pin", "Biểu tượng Pin", "Vòng tròn Gauge"] } else { vec!["Numeric % + Bar", "Battery Icon", "Ring Gauge"] },
        13 => if vi { vec!["Pin thấp nhất", "Thiết bị đang ghim"] } else { vec!["Lowest Battery", "Pinned Device"] },
        14 => if vi { vec!["Tự động", "Chữ sáng", "Chữ tối"] } else { vec!["Auto", "Light Text", "Dark Text"] },
        15 => if vi { vec!["Tự động thông minh", "Dưới - Phải", "Trên - Phải", "Dưới - Trái", "Trên - Trái", "Gần con trỏ"] } else { vec!["Auto Smart", "Bottom Right", "Top Right", "Bottom Left", "Top Left", "Near Cursor"] },
        16 => vec!["Quick Flyout", "Device Hub"],
        17 => vec!["15s", "30s", "45s", "60s", "120s"],
        _ => return,
    };

    let Ok(menu) = CreatePopupMenu() else { return };
    for (i, lbl) in options.iter().enumerate() {
        let w = to_wide_null(lbl);
        let _ = AppendMenuW(menu, MF_STRING, i + 1, PCWSTR(w.as_ptr()));
    }
    let mut pt = POINT::default();
    let _ = GetCursorPos(&mut pt);
    let cmd = TrackPopupMenuEx(menu, (TPM_RETURNCMD | TPM_LEFTALIGN).0, pt.x, pt.y, owner, None).0 as usize;
    let _ = DestroyMenu(menu);
    if cmd == 0 || cmd > options.len() {
        return;
    }
    let idx = cmd - 1;
    with_app(|rt| {
        rt.coord.apply_settings_update(&mut rt.tray, &rt.d2d, |s| match id {
            1 => {
                s.taskbar_bar_placement_mode = match idx { 1 => TaskbarBarPlacementMode::AboveTaskbarEdge, 2 => TaskbarBarPlacementMode::FreeDrag, _ => TaskbarBarPlacementMode::OnTaskbar };
                s.taskbar_bar_auto_snap = s.taskbar_bar_placement_mode != TaskbarBarPlacementMode::FreeDrag;
            }
            2 => {
                s.taskbar_bar_display_mode = match idx { 1 => TaskbarBarDisplayMode::IconAndPercent, 2 => TaskbarBarDisplayMode::IconOnlyBar, _ => TaskbarBarDisplayMode::CompactNameAndPercent };
                s.taskbar_bar_show_device_name = s.taskbar_bar_display_mode == TaskbarBarDisplayMode::CompactNameAndPercent;
            }
            3 => s.taskbar_bar_max_devices = (idx + 1) as i32,
            4 => s.widget_orientation = if idx == 1 { WidgetOrientation::Vertical } else { WidgetOrientation::Horizontal },
            5 => {
                let (m, k) = match idx { 1 => (0x0006, 0x42), 2 => (0x0005, 0x42), 3 => (0x0003, 0x50), _ => (0x0003, 0x42) };
                s.overlay_hotkey_modifiers = m;
                s.overlay_hotkey_virtual_key = k;
            }
            6 => s.overlay_corner = match idx { 1 => OverlayCorner::TopLeft, 2 => OverlayCorner::BottomRight, 3 => OverlayCorner::BottomLeft, _ => OverlayCorner::TopRight },
            7 => s.overlay_duration_seconds = [2, 3, 4, 6, 8, 10][idx],
            8 => s.snooze_minutes = [15, 30, 60, 120][idx],
            9 => s.theme = match idx { 1 => AppThemePreference::Light, 2 => AppThemePreference::Dark, _ => AppThemePreference::System },
            10 => s.backdrop = match idx { 1 => BackdropPreference::Mica, 2 => BackdropPreference::Acrylic, 3 => BackdropPreference::Solid, _ => BackdropPreference::Auto },
            11 => s.language = ["auto", "vi", "en"][idx].to_string(),
            12 => s.tray_icon_style = match idx { 1 => TrayIconStyle::BatteryGauge, 2 => TrayIconStyle::RingGauge, _ => TrayIconStyle::NumericPercent },
            13 => s.tray_target_mode = if idx == 1 { TrayTargetMode::PinnedDevice } else { TrayTargetMode::LowestBattery },
            14 => s.tray_contrast_mode = match idx { 1 => TrayContrastMode::LightText, 2 => TrayContrastMode::DarkText, _ => TrayContrastMode::Auto },
            15 => s.flyout_anchor_preference = match idx { 1 => FlyoutAnchorPreference::BottomRight, 2 => FlyoutAnchorPreference::TopRight, 3 => FlyoutAnchorPreference::BottomLeft, 4 => FlyoutAnchorPreference::TopLeft, 5 => FlyoutAnchorPreference::NearCursor, _ => FlyoutAnchorPreference::AutoSmart },
            16 => s.taskbar_click_action = if idx == 1 { TaskbarClickAction::OpenHub } else { TaskbarClickAction::ToggleFlyout },
            17 => s.poll_interval_seconds = [15, 30, 45, 60, 120][idx],
            _ => {}
        }, false);
        update_poll_timer(rt);
        dwm::apply_fluent_backdrop(rt.hub.hwnd, rt.coord.palette.is_dark, rt.coord.settings.backdrop, false);
        repaint_open_surfaces(rt);
    });
}

unsafe fn export_history_csv_dialog(owner: HWND) {
    let info = with_app(|rt| {
        let id = rt.hub.history_device_id.clone()?;
        let name = rt.coord.devices.iter().find(|d| d.id == id).map(|d| d.display_name().to_string()).unwrap_or_else(|| "device".into());
        Some((id, name, rt.coord.history_repo.clone()))
    })
    .flatten();
    let Some((dev_id, name, repo)) = info else { return };

    let mut file_buf = [0u16; 512];
    let suggested = to_wide_null(&format!("{}_battery.csv", name.replace(' ', "_")));
    let n = suggested.len().min(file_buf.len());
    file_buf[..n].copy_from_slice(&suggested[..n]);

    let filter = to_wide_null("CSV File (*.csv)\0*.csv\0\0");
    let def_ext = to_wide_null("csv");
    let mut ofn = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: owner,
        lpstrFilter: PCWSTR(filter.as_ptr()),
        lpstrFile: ::windows::core::PWSTR(file_buf.as_mut_ptr()),
        nMaxFile: file_buf.len() as u32,
        lpstrDefExt: PCWSTR(def_ext.as_ptr()),
        Flags: OFN_OVERWRITEPROMPT,
        ..Default::default()
    };
    if GetSaveFileNameW(&mut ofn).as_bool() {
        let path = PathBuf::from(wide_to_string(&file_buf));
        let _ = repo.export_history_csv(&dev_id, &path);
    }
}

unsafe fn copy_text_to_clipboard(hwnd: HWND, text: &str) {
    if OpenClipboard(hwnd).is_err() {
        return;
    }
    let _ = EmptyClipboard();
    let wide = to_wide_null(text);
    let bytes = wide.len() * 2;
    if let Ok(hmem) = GlobalAlloc(GMEM_MOVEABLE, bytes) {
        let ptr = GlobalLock(hmem) as *mut u16;
        if !ptr.is_null() {
            std::ptr::copy_nonoverlapping(wide.as_ptr(), ptr, wide.len());
            let _ = GlobalUnlock(hmem);
            let _ = SetClipboardData(13 /* CF_UNICODETEXT */, HANDLE(hmem.0));
        }
    }
    let _ = CloseClipboard();
}

fn install_panic_hook() {
    std::panic::set_hook(Box::new(|info| {
        write_crash_log("panic", &info.to_string());
    }));
}

fn write_crash_log(source: &str, msg: &str) {
    let dir = default_app_data_dir();
    let _ = fs::create_dir_all(&dir);
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(dir.join("crash.log")) {
        let _ = writeln!(f, "[{}] [{}] {}\n{}", Utc::now().to_rfc3339(), source, msg, "-".repeat(60));
    }
}
