use crate::coordinator::Coordinator;
use crate::native::dwm::{self, TaskbarProgress};
use crate::native::shell_pos;
use crate::native::to_wide_null;
use crate::native::wide_to_string;
use crate::render::d2d::{D2DContext, HwndD2DSurface};
use crate::render::ui_kit::{self, UiRect};
use chrono::{DateTime, Duration, Local, Utc};
use peripheral_hub_core::i18n::{format_remaining, tr};
use peripheral_hub_core::protocols::DeviceNameFormatter;
use peripheral_hub_core::*;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HubPage {
    Devices = 0,
    History = 1,
    Widget = 2,
    Alerts = 3,
    Settings = 4,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeviceFilter {
    All = 0,
    Bluetooth = 1,
    Dongle = 2,
    Gamepad = 3,
    Offline = 4,
}

#[derive(Debug, Clone)]
pub enum HubAction {
    Nav(HubPage),
    Filter(DeviceFilter),
    ToggleShowHidden,
    Refresh,
    EnableDemo,
    OpenBtSettings,
    ToggleConnect(String),
    PinDevice(String),
    EditDevice(String),
    ViewHistory(String),
    DismissBanner,
    HistorySelectDevice,
    HistoryRange(i64), // hours: 24, 168, 720
    ExportCsv,
    ToggleSetting(u32),
    ComboSetting(u32),
    SliderSetting(u32, UiRect, f32, f32),
    LocateTaskbarBar,
    ResetTaskbarBarPos,
    PinAppToTaskbar,
    ResetWidgetPos,
    TestOverlay,
    TestToast,
    ClearSnooze(String),
    ToggleDeviceNotif(String),
    RegisterShortcut,
    CopyDiagLog,
    CheckUpdates,
    OpenUpdateUrl,
    ClearHistory,
    ResetDefaults,
}

pub struct MainHubWindow {
    pub hwnd: HWND,
    pub search_hwnd: HWND,
    surface: HwndD2DSurface,
    taskbar_prog: TaskbarProgress,
    pub active_page: HubPage,
    pub filter: DeviceFilter,
    pub show_hidden: bool,
    pub history_device_id: Option<String>,
    pub history_hours: i64,
    pub history_readings: Vec<BatteryReading>,
    pub history_sessions: Vec<ChargeSession>,
    pub action_banner: Option<(String, bool)>, // (text, show_bt_btn)
    pub taskbar_status: String,
    pub shortcut_status: String,
    pub update_status: String,
    pub pending_update_url: Option<String>,
    pub scroll_y: f32,
    pub max_scroll: f32,
    pub hover_pt: Option<(f32, f32)>,
    pub dragging_slider: Option<(u32, UiRect, f32, f32)>,
    pub hits: Vec<(UiRect, HubAction)>,
    pub scale: f64,
}

pub const SIDEBAR_W: f32 = 228.0;

impl MainHubWindow {
    pub fn create(wnd_proc: WNDPROC) -> Self {
        let h_inst = unsafe { GetModuleHandleW(None) }.unwrap_or_default();
        let cls = to_wide_null("PeripheralHubMainWindow");
        let wc = WNDCLASSW {
            lpfnWndProc: wnd_proc,
            hInstance: h_inst.into(),
            hCursor: unsafe { LoadCursorW(None, IDC_ARROW) }.unwrap_or_default(),
            hIcon: unsafe { LoadIconW(h_inst, PCWSTR(1 as *const u16)) }.unwrap_or_default(),
            lpszClassName: PCWSTR(cls.as_ptr()),
            ..Default::default()
        };
        unsafe {
            RegisterClassW(&wc);
        }

        let scale = shell_pos::get_cursor_monitor_scale();
        let w_px = (1040.0 * scale).round() as i32;
        let h_px = (700.0 * scale).round() as i32;
        let title = to_wide_null("Peripheral Battery & Device Hub");

        let hwnd = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                PCWSTR(cls.as_ptr()),
                PCWSTR(title.as_ptr()),
                WS_OVERLAPPEDWINDOW,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                w_px,
                h_px,
                None,
                None,
                h_inst,
                None,
            )
            .unwrap_or_default()
        };

        let edit_cls = to_wide_null("EDIT");
        let search_hwnd = unsafe {
            CreateWindowExW(
                WS_EX_CLIENTEDGE,
                PCWSTR(edit_cls.as_ptr()),
                PCWSTR::null(),
                WS_CHILD | WINDOW_STYLE(ES_AUTOHSCROLL as u32),
                ((SIDEBAR_W + 24.0) * scale as f32) as i32,
                (148.0 * scale as f32) as i32,
                (260.0 * scale as f32) as i32,
                (28.0 * scale as f32) as i32,
                hwnd,
                None,
                h_inst,
                None,
            )
            .unwrap_or_default()
        };

        Self {
            hwnd,
            search_hwnd,
            surface: HwndD2DSurface::new(),
            taskbar_prog: TaskbarProgress::new(),
            active_page: HubPage::Devices,
            filter: DeviceFilter::All,
            show_hidden: false,
            history_device_id: None,
            history_hours: 24,
            history_readings: Vec::new(),
            history_sessions: Vec::new(),
            action_banner: None,
            taskbar_status: String::new(),
            shortcut_status: String::new(),
            update_status: String::new(),
            pending_update_url: None,
            scroll_y: 0.0,
            max_scroll: 0.0,
            hover_pt: None,
            dragging_slider: None,
            hits: Vec::new(),
            scale,
        }
    }

    pub fn is_visible(&self) -> bool {
        !self.hwnd.0.is_null() && unsafe { IsWindowVisible(self.hwnd) }.as_bool()
    }

    pub fn show_and_select(&mut self, coord: &Coordinator, d2d: &D2DContext, device_id: Option<String>) {
        if !self.is_visible() {
            unsafe {
                let _ = ShowWindow(self.hwnd, SW_SHOW);
            }
        }
        unsafe {
            if IsIconic(self.hwnd).as_bool() {
                let _ = ShowWindow(self.hwnd, SW_RESTORE);
            }
            let _ = SetForegroundWindow(self.hwnd);
        }
        dwm::apply_fluent_backdrop(self.hwnd, coord.palette.is_dark, coord.settings.backdrop, false);

        if let Some(id) = device_id {
            self.active_page = HubPage::History;
            self.history_device_id = Some(id);
            self.scroll_y = 0.0;
        }
        self.reload_history(coord);
        self.update_taskbar_progress(coord);
        self.paint(coord, d2d);
    }

    pub fn hide_to_tray(&mut self) {
        if self.is_visible() {
            unsafe {
                let _ = ShowWindow(self.hwnd, SW_HIDE);
            }
            self.surface.release();
            dwm::trim_working_set();
        }
    }

    pub fn update_taskbar_progress(&self, coord: &Coordinator) {
        let pct = coord.get_tray_target_device().and_then(|d| d.battery_percent);
        self.taskbar_prog.update(
            self.hwnd,
            coord.settings.show_taskbar_progress_overlay,
            pct,
            coord.settings.low_battery_threshold,
            coord.settings.critical_battery_threshold,
        );
    }

    pub fn reload_history(&mut self, coord: &Coordinator) {
        if self.history_device_id.is_none() {
            self.history_device_id = coord.devices.first().map(|d| d.id.clone());
        }
        if let Some(ref id) = self.history_device_id {
            self.history_readings = coord.history_repo.get_history(id, Duration::hours(self.history_hours)).unwrap_or_default();
            self.history_sessions = coord.history_repo.get_charge_sessions(id, 10).unwrap_or_default();
        } else {
            self.history_readings.clear();
            self.history_sessions.clear();
        }
    }

    pub fn get_search_query(&self) -> String {
        if self.search_hwnd.0.is_null() {
            return String::new();
        }
        let mut buf = [0u16; 128];
        let len = unsafe { GetWindowTextW(self.search_hwnd, &mut buf) } as usize;
        wide_to_string(&buf[..len]).trim().to_string()
    }

    pub fn hit_test(&self, px: f32, py: f32) -> Option<(UiRect, HubAction)> {
        self.hits
            .iter()
            .rev()
            .find(|(r, _)| r.contains(px, py))
            .cloned()
    }

    pub fn sync_search_visibility(&self, show: bool, x: f32, y: f32, w: f32, h: f32) {
        if self.search_hwnd.0.is_null() {
            return;
        }
        unsafe {
            if show {
                let sc = self.scale as f32;
                let _ = MoveWindow(self.search_hwnd, (x * sc) as i32, (y * sc) as i32, (w * sc) as i32, (h * sc) as i32, true);
                let _ = ShowWindow(self.search_hwnd, SW_SHOW);
            } else {
                let _ = ShowWindow(self.search_hwnd, SW_HIDE);
            }
        }
    }

    pub fn paint(&mut self, coord: &Coordinator, d2d: &D2DContext) {
        if self.hwnd.0.is_null() {
            return;
        }
        let mut rc_px = RECT::default();
        unsafe {
            let _ = GetClientRect(self.hwnd, &mut rc_px);
        }
        let w_px = (rc_px.right - rc_px.left).max(1) as u32;
        let h_px = (rc_px.bottom - rc_px.top).max(1) as u32;
        let scale = self.scale.max(1.0);
        let pal = coord.palette;
        let vi = coord.is_vi;
        let solid = coord.settings.backdrop == BackdropPreference::Solid;
        let clear_col = if solid { pal.app_solid_surface } else { pal.app_surface.with_alpha(if pal.is_dark { 0.42 } else { 0.50 }) };

        let page = self.active_page;
        let filter = self.filter;
        let show_hidden = self.show_hidden;
        let search = self.get_search_query();
        let hover = self.hover_pt;
        let scroll = self.scroll_y;
        let hist_id = self.history_device_id.clone();
        let hist_hours = self.history_hours;
        let hist_readings = &self.history_readings;
        let hist_sessions = &self.history_sessions;
        let banner = self.action_banner.clone();
        let tb_status = &self.taskbar_status;
        let sc_status = &self.shortcut_status;
        let up_status = &self.update_status;
        let pending_url = self.pending_update_url.is_some();

        let mut hits = Vec::new();
        let mut max_scroll = 0.0f32;
        let mut search_pos: Option<(f32, f32, f32, f32)> = None;

        self.surface.draw(d2d, self.hwnd, w_px, h_px, scale, clear_col, |rt, w, h| {
            let is_hov = |r: UiRect| hover.map(|(x, y)| r.contains(x, y)).unwrap_or(false);

            // Sidebar background
            ui_kit::fill_round_rect(rt, UiRect::new(0.0, 0.0, SIDEBAR_W, h), 0.0, pal.sidebar_surface);
            ui_kit::fill_round_rect(rt, UiRect::new(SIDEBAR_W, 0.0, 1.0, h), 0.0, pal.divider);

            // App brand
            ui_kit::fill_round_rect(rt, UiRect::new(16.0, 18.0, 32.0, 32.0), 8.0, pal.accent);
            ui_kit::draw_icon(rt, d2d, "\u{E83F}", UiRect::new(16.0, 18.0, 32.0, 32.0), 16.0, pal.on_accent);
            ui_kit::draw_bold_text(rt, d2d, "Peripheral Hub", UiRect::new(56.0, 17.0, 160.0, 20.0), 14.0, pal.text_primary, DWRITE_TEXT_ALIGNMENT_LEADING);
            ui_kit::draw_text(rt, d2d, &format!("v{} Rust Native", env!("CARGO_PKG_VERSION")), UiRect::new(56.0, 35.0, 160.0, 16.0), 10.5, false, pal.text_tertiary, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, false);

            let nav_items = [
                (HubPage::Devices, "\u{E772}", tr("nav_devices", vi)),
                (HubPage::History, "\u{E9D2}", tr("nav_history", vi)),
                (HubPage::Widget, "\u{E740}", tr("nav_widget", vi)),
                (HubPage::Alerts, "\u{EA8F}", tr("nav_alerts", vi)),
                (HubPage::Settings, "\u{E713}", tr("nav_settings", vi)),
            ];
            let mut ny = 72.0f32;
            for (p, glyph, label) in nav_items {
                let nrc = UiRect::new(12.0, ny, SIDEBAR_W - 24.0, 36.0);
                let sel = p == page;
                if sel || is_hov(nrc) {
                    ui_kit::fill_round_rect(rt, nrc, 6.0, if sel { pal.nav_selected } else { pal.control_subtle });
                }
                if sel {
                    ui_kit::fill_round_rect(rt, UiRect::new(12.0, ny + 9.0, 3.0, 18.0), 1.5, pal.accent);
                }
                ui_kit::draw_icon(rt, d2d, glyph, UiRect::new(22.0, ny, 22.0, 36.0), 14.0, if sel { pal.accent } else { pal.text_secondary });
                ui_kit::draw_text(rt, d2d, label, UiRect::new(50.0, ny, 160.0, 36.0), 12.5, sel, pal.text_primary, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, false);
                hits.push((nrc, HubAction::Nav(p)));
                ny += 42.0;
            }

            // Sidebar health card
            let active_devs: Vec<&PeripheralDevice> = coord.devices.iter().filter(|d| d.is_connected && !d.is_hidden).collect();
            let low_n = active_devs.iter().filter(|d| d.battery_percent.map(|p| p <= coord.settings.low_battery_threshold).unwrap_or(false)).count();
            let hc = UiRect::new(12.0, h - 78.0, SIDEBAR_W - 24.0, 62.0);
            ui_kit::draw_card(rt, hc, 8.0, &pal, false);
            let h_title = if coord.is_scanning {
                if vi { "Đang quét thiết bị...".into() } else { "Scanning peripherals...".into() }
            } else if vi {
                format!("{} thiết bị đang bật", active_devs.len())
            } else {
                format!("{} active devices", active_devs.len())
            };
            let h_sub = if low_n > 0 {
                if vi { format!("{} thiết bị sắp hết pin", low_n) } else { format!("{} device(s) running low", low_n) }
            } else if vi {
                "Tất cả pin đều ở mức tốt".into()
            } else {
                "All peripherals healthy".into()
            };
            ui_kit::draw_bold_text(rt, d2d, &h_title, UiRect::new(24.0, h - 66.0, SIDEBAR_W - 48.0, 20.0), 12.0, pal.text_primary, DWRITE_TEXT_ALIGNMENT_LEADING);
            ui_kit::draw_text(rt, d2d, &h_sub, UiRect::new(24.0, h - 46.0, SIDEBAR_W - 48.0, 18.0), 11.0, false, if low_n > 0 { pal.battery_warning } else { pal.text_secondary }, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, false);

            // Main content area clip
            let cx = SIDEBAR_W + 24.0;
            let cw = (w - SIDEBAR_W - 48.0).max(300.0);
            unsafe {
                rt.PushAxisAlignedClip(
                    &UiRect::new(SIDEBAR_W + 1.0, 0.0, w - SIDEBAR_W - 1.0, h).to_d2d(),
                    windows::Win32::Graphics::Direct2D::D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                );
            }

            let mut cy = 20.0 - scroll;

            match page {
                HubPage::Devices => {
                    ui_kit::draw_bold_text(rt, d2d, tr("nav_devices", vi), UiRect::new(cx, cy, cw - 150.0, 28.0), 20.0, pal.text_primary, DWRITE_TEXT_ALIGNMENT_LEADING);
                    let ref_btn = UiRect::new(cx + cw - 130.0, cy, 130.0, 30.0);
                    ui_kit::draw_button(rt, d2d, ref_btn, tr("refresh", vi), &pal, true, is_hov(ref_btn));
                    hits.push((ref_btn, HubAction::Refresh));
                    cy += 36.0;

                    // 4 KPI Cards
                    let all_vis: Vec<&PeripheralDevice> = coord.devices.iter().filter(|d| !d.is_hidden).collect();
                    let lowest = active_devs.iter().filter(|d| d.battery_percent.is_some()).min_by_key(|d| d.battery_percent.unwrap());
                    let shortest = active_devs.iter().filter(|d| d.estimated_remaining_secs.is_some()).min_by_key(|d| d.estimated_remaining_secs.unwrap());
                    let kpi_w = (cw - 30.0) / 4.0;
                    let k1 = format!("{} / {}", active_devs.len(), all_vis.len());
                    let k2 = match lowest {
                        Some(d) => format!("{}% · {}", d.battery_percent.unwrap(), DeviceNameFormatter::format_compact_taskbar_name(d.display_name(), d.effective_kind(), 8)),
                        None => "--".into(),
                    };
                    let k3 = match shortest {
                        Some(d) => format_remaining(d.estimated_remaining_secs.unwrap(), vi),
                        None if !active_devs.is_empty() => if vi { "Đang học...".into() } else { "Learning...".into() },
                        None => "--".into(),
                    };
                    let k4 = if coord.settings.taskbar_bar_enabled {
                        if vi { "Đang bật".into() } else { "Active".into() }
                    } else if vi {
                        "Đang tắt".into()
                    } else {
                        "Disabled".into()
                    };
                    let k2_col = lowest.map(|d| pal.battery_color(d.battery_percent, d.charging_state, coord.settings.low_battery_threshold, coord.settings.critical_battery_threshold)).unwrap_or(pal.text_primary);
                    let kpis = [
                        (tr("hub_kpi_connected", vi), k1, pal.text_primary),
                        (tr("hub_kpi_lowest", vi), k2, k2_col),
                        (tr("hub_kpi_shortest", vi), k3, pal.text_primary),
                        (tr("hub_kpi_taskbar", vi), k4, pal.accent),
                    ];
                    for (i, (lbl, val, vcol)) in kpis.into_iter().enumerate() {
                        let kx = cx + i as f32 * (kpi_w + 10.0);
                        ui_kit::draw_card(rt, UiRect::new(kx, cy, kpi_w, 60.0), 8.0, &pal, false);
                        ui_kit::draw_text(rt, d2d, lbl, UiRect::new(kx + 12.0, cy + 8.0, kpi_w - 24.0, 16.0), 10.5, false, pal.text_secondary, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, false);
                        ui_kit::draw_bold_text(rt, d2d, &val, UiRect::new(kx + 12.0, cy + 28.0, kpi_w - 24.0, 22.0), 15.0, vcol, DWRITE_TEXT_ALIGNMENT_LEADING);
                    }
                    cy += 74.0;

                    // Action Banner
                    if let Some((ref btxt, show_bt)) = banner {
                        let brc = UiRect::new(cx, cy, cw, 36.0);
                        ui_kit::fill_round_rect(rt, brc, 6.0, pal.accent.with_alpha(0.18));
                        ui_kit::draw_text(rt, d2d, btxt, UiRect::new(cx + 12.0, cy, cw - 220.0, 36.0), 12.0, false, pal.text_primary, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, false);
                        if show_bt {
                            let bt_rc = UiRect::new(cx + cw - 196.0, cy + 5.0, 160.0, 26.0);
                            ui_kit::draw_button(rt, d2d, bt_rc, tr("open_bt_settings", vi), &pal, false, is_hov(bt_rc));
                            hits.push((bt_rc, HubAction::OpenBtSettings));
                        }
                        let dis_rc = UiRect::new(cx + cw - 30.0, cy + 5.0, 24.0, 26.0);
                        ui_kit::draw_icon_button(rt, d2d, dis_rc, "\u{E711}", &pal, is_hov(dis_rc));
                        hits.push((dis_rc, HubAction::DismissBanner));
                        cy += 44.0;
                    }

                    // Filter chips + Search box slot + Show hidden
                    let filters = [
                        (DeviceFilter::All, tr("filter_all", vi)),
                        (DeviceFilter::Bluetooth, tr("filter_bluetooth", vi)),
                        (DeviceFilter::Dongle, tr("filter_dongle", vi)),
                        (DeviceFilter::Gamepad, tr("filter_gamepad", vi)),
                        (DeviceFilter::Offline, tr("filter_offline", vi)),
                    ];
                    let mut fx = cx;
                    for (flt, lbl) in filters {
                        let fw = (d2d.measure_text_width(lbl, 12.0, 600) + 22.0).max(52.0);
                        let frc = UiRect::new(fx, cy, fw, 28.0);
                        ui_kit::draw_filter_chip(rt, d2d, frc, lbl, flt == filter, is_hov(frc), &pal);
                        hits.push((frc, HubAction::Filter(flt)));
                        fx += fw + 6.0;
                    }
                    let sx = (cx + cw - 220.0).max(fx + 10.0);
                    let sw = (cx + cw - sx).max(120.0);
                    if cy >= 0.0 && cy + 28.0 <= h {
                        search_pos = Some((sx, cy, sw, 28.0));
                    }
                    cy += 38.0;

                    let sh_rc = UiRect::new(cx, cy, 220.0, 24.0);
                    ui_kit::draw_toggle_switch(rt, UiRect::new(cx, cy, 40.0, 24.0), show_hidden, &pal);
                    ui_kit::draw_text(rt, d2d, tr("show_hidden", vi), UiRect::new(cx + 48.0, cy, 180.0, 24.0), 11.5, false, pal.text_secondary, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, false);
                    hits.push((sh_rc, HubAction::ToggleShowHidden));
                    cy += 34.0;

                    // Filtered device list
                    let search_l = search.to_lowercase();
                    let list: Vec<&PeripheralDevice> = coord
                        .devices
                        .iter()
                        .filter(|d| show_hidden || !d.is_hidden)
                        .filter(|d| match filter {
                            DeviceFilter::All => true,
                            DeviceFilter::Bluetooth => matches!(d.transport, ConnectionTransport::BluetoothClassic | ConnectionTransport::BluetoothLE),
                            DeviceFilter::Dongle => d.transport == ConnectionTransport::Dongle24GHz,
                            DeviceFilter::Gamepad => d.effective_kind() == DeviceKind::Gamepad,
                            DeviceFilter::Offline => !d.is_connected,
                        })
                        .filter(|d| {
                            search_l.is_empty()
                                || d.display_name().to_lowercase().contains(&search_l)
                                || d.native_name.to_lowercase().contains(&search_l)
                                || d.transport_badge().to_lowercase().contains(&search_l)
                                || d.provider_name.to_lowercase().contains(&search_l)
                        })
                        .collect();

                    if list.is_empty() {
                        let empty = UiRect::new(cx, cy, cw, 128.0);
                        ui_kit::draw_card(rt, empty, 8.0, &pal, false);
                        ui_kit::draw_bold_text(rt, d2d, tr("no_devices", vi), UiRect::new(cx + 20.0, cy + 20.0, cw - 40.0, 24.0), 14.0, pal.text_primary, DWRITE_TEXT_ALIGNMENT_CENTER);
                        ui_kit::draw_text(rt, d2d, tr("no_devices_hint", vi), UiRect::new(cx + 40.0, cy + 48.0, cw - 80.0, 28.0), 12.0, false, pal.text_secondary, DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, true);
                        let dbtn = UiRect::new(cx + (cw - 200.0) * 0.5, cy + 84.0, 200.0, 28.0);
                        ui_kit::draw_button(rt, d2d, dbtn, tr("enable_demo_now", vi), &pal, true, is_hov(dbtn));
                        hits.push((dbtn, HubAction::EnableDemo));
                        cy += 140.0;
                    } else {
                        let cols = if cw >= 660.0 { 2 } else { 1 };
                        let gap = 12.0;
                        let card_w = (cw - gap * (cols - 1) as f32) / cols as f32;
                        let card_h = 132.0;
                        for (idx, dev) in list.iter().enumerate() {
                            let col = (idx % cols) as f32;
                            let row = (idx / cols) as f32;
                            let dx = cx + col * (card_w + gap);
                            let dy = cy + row * (card_h + gap);
                            draw_hub_device_card(rt, d2d, UiRect::new(dx, dy, card_w, card_h), dev, coord, vi, &pal, hover, &mut hits);
                        }
                        let rows = (list.len() + cols - 1) / cols;
                        cy += rows as f32 * (card_h + gap) + 12.0;
                    }
                }
                HubPage::History => {
                    ui_kit::draw_bold_text(rt, d2d, tr("nav_history", vi), UiRect::new(cx, cy, cw, 28.0), 20.0, pal.text_primary, DWRITE_TEXT_ALIGNMENT_LEADING);
                    cy += 38.0;

                    let sel_dev = hist_id.as_deref().and_then(|id| coord.devices.iter().find(|d| d.id == id)).or_else(|| coord.devices.first());
                    let dev_label = sel_dev.map(|d| d.display_name()).unwrap_or("--");
                    let combo_rc = UiRect::new(cx, cy, 260.0, 32.0);
                    ui_kit::draw_combo_box(rt, d2d, combo_rc, dev_label, &pal, is_hov(combo_rc));
                    hits.push((combo_rc, HubAction::HistorySelectDevice));

                    let mut rx = cx + 276.0;
                    for (hrs, lbl) in [(24i64, "24H"), (168, "7D"), (720, "30D")] {
                        let rrc = UiRect::new(rx, cy + 2.0, 54.0, 28.0);
                        ui_kit::draw_filter_chip(rt, d2d, rrc, lbl, hrs == hist_hours, is_hov(rrc), &pal);
                        hits.push((rrc, HubAction::HistoryRange(hrs)));
                        rx += 60.0;
                    }
                    let exp_rc = UiRect::new(cx + cw - 110.0, cy + 1.0, 110.0, 30.0);
                    ui_kit::draw_button(rt, d2d, exp_rc, tr("export_csv", vi), &pal, false, is_hov(exp_rc));
                    hits.push((exp_rc, HubAction::ExportCsv));
                    cy += 44.0;

                    // KPI strip
                    let kpi_w = (cw - 30.0) / 4.0;
                    let bat_v = sel_dev.and_then(|d| d.battery_percent).map(|p| format!("{}%", p)).unwrap_or_else(|| "--".into());
                    let rem_v = sel_dev.and_then(|d| d.estimated_remaining_secs).map(|s| format_remaining(s, vi)).unwrap_or_else(|| if vi { "Đang học...".into() } else { "Learning...".into() });
                    let dr_v = sel_dev.and_then(|d| d.drain_rate_per_hour).map(|r| format!("{:.1}%/h", r)).unwrap_or_else(|| "--".into());
                    let cyc_v = sel_dev.and_then(|d| d.recharge_insight.clone()).unwrap_or_else(|| if hist_sessions.is_empty() { "--".into() } else { format!("{}x", hist_sessions.len()) });
                    for (i, (lbl, val)) in [
                        (tr("kpi_battery", vi), bat_v),
                        (tr("kpi_remaining", vi), rem_v),
                        (tr("kpi_drain_rate", vi), dr_v),
                        (tr("kpi_charge_cycle", vi), cyc_v),
                    ]
                    .into_iter()
                    .enumerate()
                    {
                        let kx = cx + i as f32 * (kpi_w + 10.0);
                        ui_kit::draw_card(rt, UiRect::new(kx, cy, kpi_w, 60.0), 8.0, &pal, false);
                        ui_kit::draw_text(rt, d2d, lbl, UiRect::new(kx + 12.0, cy + 8.0, kpi_w - 24.0, 16.0), 10.5, false, pal.text_secondary, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, false);
                        ui_kit::draw_bold_text(rt, d2d, &val, UiRect::new(kx + 12.0, cy + 28.0, kpi_w - 24.0, 22.0), 15.0, pal.text_primary, DWRITE_TEXT_ALIGNMENT_LEADING);
                    }
                    cy += 72.0;

                    let chart_rc = UiRect::new(cx, cy, cw, 260.0);
                    let empty_txt = if vi { "Chưa đủ dữ liệu lịch sử trong khung thời gian này." } else { "No history logged in this time window yet." };
                    let low_t = sel_dev.and_then(|d| d.custom_low_threshold).unwrap_or(coord.settings.low_battery_threshold);
                    ui_kit::draw_history_chart(rt, d2d, chart_rc, hist_readings, low_t, empty_txt, hover, &pal);
                    cy += 276.0;

                    ui_kit::draw_bold_text(rt, d2d, tr("recent_sessions", vi), UiRect::new(cx, cy, cw, 22.0), 13.5, pal.text_primary, DWRITE_TEXT_ALIGNMENT_LEADING);
                    cy += 28.0;
                    if hist_sessions.is_empty() {
                        let empty = UiRect::new(cx, cy, cw, 40.0);
                        ui_kit::draw_card(rt, empty, 8.0, &pal, false);
                        ui_kit::draw_text(rt, d2d, if vi { "Chưa ghi nhận phiên sạc nào." } else { "No charge sessions recorded yet." }, UiRect::new(cx + 14.0, cy, cw - 28.0, 40.0), 12.0, false, pal.text_secondary, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, false);
                        cy += 50.0;
                    } else {
                        for sess in hist_sessions {
                            let s_loc: DateTime<Local> = sess.started_utc.with_timezone(&Local);
                            let end_str = match sess.ended_utc {
                                Some(e) => e.with_timezone(&Local).format("%H:%M").to_string(),
                                None => if vi { "Đang sạc".into() } else { "Charging".into() },
                            };
                            let end_pct = sess.end_percent.map(|p| format!("{}%", p)).unwrap_or_else(|| "...".into());
                            let line = format!("{} → {}: {}% → {}", s_loc.format("%d/%m %H:%M"), end_str, sess.start_percent, end_pct);
                            ui_kit::draw_card(rt, UiRect::new(cx, cy, cw, 34.0), 6.0, &pal, false);
                            ui_kit::draw_text(rt, d2d, &line, UiRect::new(cx + 14.0, cy, cw - 28.0, 34.0), 12.0, false, pal.text_primary, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, false);
                            cy += 40.0;
                        }
                    }
                }
                HubPage::Widget => {
                    let s = &coord.settings;
                    ui_kit::draw_bold_text(rt, d2d, tr("nav_widget", vi), UiRect::new(cx, cy, cw, 28.0), 20.0, pal.text_primary, DWRITE_TEXT_ALIGNMENT_LEADING);
                    cy += 38.0;

                    draw_section_header(rt, d2d, cx, &mut cy, cw, tr("taskbar_section_title", vi), &pal);
                    draw_toggle_row(rt, d2d, cx, &mut cy, cw, tr("taskbar_bar_enable", vi), s.taskbar_bar_enabled, 1, &pal, &mut hits);
                    let mode_lbl = match crate::windows::taskbar_bar::TaskbarBarWindow::effective_mode(s) {
                        TaskbarBarPlacementMode::OnTaskbar => if vi { "Trực tiếp trên Taskbar" } else { "On Taskbar" },
                        TaskbarBarPlacementMode::AboveTaskbarEdge => if vi { "Sát mép trên/dưới Taskbar" } else { "Above Taskbar Edge" },
                        TaskbarBarPlacementMode::FreeDrag => if vi { "Kéo thả tự do (Seelen/Windhawk)" } else { "Free Drag (Seelen/Windhawk)" },
                    };
                    draw_combo_row(rt, d2d, cx, &mut cy, cw, tr("taskbar_bar_mode", vi), mode_lbl, 1, &pal, hover, &mut hits);
                    let disp_lbl = match s.taskbar_bar_display_mode {
                        TaskbarBarDisplayMode::CompactNameAndPercent => if vi { "Icon + Tên ngắn + %" } else { "Icon + Short Name + %" },
                        TaskbarBarDisplayMode::IconAndPercent => if vi { "Chỉ Icon + %" } else { "Icon + % Only" },
                        TaskbarBarDisplayMode::IconOnlyBar => if vi { "Chỉ Icon + Thanh pin" } else { "Icon + Mini Bar" },
                    };
                    draw_combo_row(rt, d2d, cx, &mut cy, cw, tr("taskbar_bar_display_mode", vi), disp_lbl, 2, &pal, hover, &mut hits);
                    let max_lbl = if vi { format!("{} thiết bị", s.taskbar_bar_max_devices) } else { format!("{} devices", s.taskbar_bar_max_devices) };
                    draw_combo_row(rt, d2d, cx, &mut cy, cw, tr("taskbar_bar_max_devices", vi), &max_lbl, 3, &pal, hover, &mut hits);
                    draw_toggle_row(rt, d2d, cx, &mut cy, cw, tr("taskbar_bar_transparent", vi), s.taskbar_bar_transparent_bg, 2, &pal, &mut hits);
                    draw_toggle_row(rt, d2d, cx, &mut cy, cw, tr("taskbar_bar_show_name", vi), s.taskbar_bar_show_device_name, 3, &pal, &mut hits);
                    draw_toggle_row(rt, d2d, cx, &mut cy, cw, tr("taskbar_bar_show_mini_bar", vi), s.taskbar_bar_show_mini_bar, 4, &pal, &mut hits);
                    draw_toggle_row(rt, d2d, cx, &mut cy, cw, tr("taskbar_bar_only_battery", vi), s.taskbar_bar_hide_no_battery_when_battery_present, 5, &pal, &mut hits);
                    let off_lbl = if vi { format!("Tinh chỉnh vị trí ngang: {:+} px", s.taskbar_bar_offset_x) } else { format!("Horizontal fine offset: {:+} px", s.taskbar_bar_offset_x) };
                    draw_slider_row(rt, d2d, cx, &mut cy, cw, &off_lbl, s.taskbar_bar_offset_x as f32, -250.0, 250.0, 1, &pal, &mut hits);

                    let b1 = UiRect::new(cx, cy, 180.0, 30.0);
                    let b2 = UiRect::new(cx + 188.0, cy, 130.0, 30.0);
                    let b3 = UiRect::new(cx + 326.0, cy, 190.0, 30.0);
                    ui_kit::draw_button(rt, d2d, b1, tr("locate_taskbar_bar", vi), &pal, true, is_hov(b1));
                    ui_kit::draw_button(rt, d2d, b2, tr("reset_taskbar_bar_pos", vi), &pal, false, is_hov(b2));
                    ui_kit::draw_button(rt, d2d, b3, tr("pin_app_to_taskbar", vi), &pal, false, is_hov(b3));
                    hits.push((b1, HubAction::LocateTaskbarBar));
                    hits.push((b2, HubAction::ResetTaskbarBarPos));
                    hits.push((b3, HubAction::PinAppToTaskbar));
                    cy += 38.0;
                    if !tb_status.is_empty() {
                        ui_kit::draw_text(rt, d2d, tb_status, UiRect::new(cx, cy, cw, 18.0), 11.0, false, pal.text_tertiary, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, false);
                        cy += 22.0;
                    }
                    cy += 10.0;

                    draw_section_header(rt, d2d, cx, &mut cy, cw, tr("widget_section_title", vi), &pal);
                    draw_toggle_row(rt, d2d, cx, &mut cy, cw, tr("widget_enable", vi), s.widget_enabled, 6, &pal, &mut hits);
                    draw_toggle_row(rt, d2d, cx, &mut cy, cw, tr("widget_lock", vi), s.widget_locked, 7, &pal, &mut hits);
                    draw_toggle_row(rt, d2d, cx, &mut cy, cw, tr("widget_low_only", vi), s.widget_show_only_low_battery, 8, &pal, &mut hits);
                    let olbl = if s.widget_orientation == WidgetOrientation::Vertical { if vi { "Dọc" } else { "Vertical" } } else if vi { "Ngang" } else { "Horizontal" };
                    draw_combo_row(rt, d2d, cx, &mut cy, cw, tr("widget_orient", vi), olbl, 4, &pal, hover, &mut hits);
                    let op_lbl = format!("{}: {:.0}%", tr("widget_opacity", vi), s.widget_opacity * 100.0);
                    draw_slider_row(rt, d2d, cx, &mut cy, cw, &op_lbl, s.widget_opacity as f32, 0.35, 1.0, 2, &pal, &mut hits);
                    let rw = UiRect::new(cx, cy, 170.0, 30.0);
                    ui_kit::draw_button(rt, d2d, rw, tr("reset_widget_pos", vi), &pal, false, is_hov(rw));
                    hits.push((rw, HubAction::ResetWidgetPos));
                    cy += 48.0;

                    draw_section_header(rt, d2d, cx, &mut cy, cw, tr("overlay_section_title", vi), &pal);
                    draw_toggle_row(rt, d2d, cx, &mut cy, cw, tr("overlay_enable", vi), s.overlay_enabled, 9, &pal, &mut hits);
                    let hk_lbl = match (s.overlay_hotkey_modifiers, s.overlay_hotkey_virtual_key) {
                        (0x0006, 0x42) => "Ctrl + Shift + B",
                        (0x0005, 0x42) => "Alt + Shift + B",
                        (0x0003, 0x50) => "Ctrl + Alt + P",
                        _ => "Ctrl + Alt + B",
                    };
                    draw_combo_row(rt, d2d, cx, &mut cy, cw, tr("overlay_hotkey", vi), hk_lbl, 5, &pal, hover, &mut hits);
                    let cr_lbl = match s.overlay_corner {
                        OverlayCorner::TopLeft => if vi { "Trên - Trái" } else { "Top Left" },
                        OverlayCorner::BottomRight => if vi { "Dưới - Phải" } else { "Bottom Right" },
                        OverlayCorner::BottomLeft => if vi { "Dưới - Trái" } else { "Bottom Left" },
                        OverlayCorner::TopRight => if vi { "Trên - Phải" } else { "Top Right" },
                    };
                    draw_combo_row(rt, d2d, cx, &mut cy, cw, tr("overlay_corner", vi), cr_lbl, 6, &pal, hover, &mut hits);
                    let dur_lbl = format!("{}s", s.overlay_duration_seconds);
                    draw_combo_row(rt, d2d, cx, &mut cy, cw, tr("overlay_duration", vi), &dur_lbl, 7, &pal, hover, &mut hits);
                    let to = UiRect::new(cx, cy, 180.0, 30.0);
                    ui_kit::draw_button(rt, d2d, to, tr("test_overlay", vi), &pal, true, is_hov(to));
                    hits.push((to, HubAction::TestOverlay));
                    cy += 44.0;
                }
                HubPage::Alerts => {
                    let s = &coord.settings;
                    ui_kit::draw_bold_text(rt, d2d, tr("nav_alerts", vi), UiRect::new(cx, cy, cw, 28.0), 20.0, pal.text_primary, DWRITE_TEXT_ALIGNMENT_LEADING);
                    cy += 38.0;

                    let l_lbl = if vi { format!("Ngưỡng cảnh báo pin yếu: {}%", s.low_battery_threshold) } else { format!("Low Battery Alert Threshold: {}%", s.low_battery_threshold) };
                    let c_lbl = if vi { format!("Ngưỡng cảnh báo cực yếu: {}%", s.critical_battery_threshold) } else { format!("Critical Battery Alert Threshold: {}%", s.critical_battery_threshold) };
                    draw_slider_row(rt, d2d, cx, &mut cy, cw, &l_lbl, s.low_battery_threshold as f32, 5.0, 50.0, 3, &pal, &mut hits);
                    draw_slider_row(rt, d2d, cx, &mut cy, cw, &c_lbl, s.critical_battery_threshold as f32, 3.0, 30.0, 4, &pal, &mut hits);
                    let sn_lbl = if vi { format!("{} phút", s.snooze_minutes) } else { format!("{} min", s.snooze_minutes) };
                    draw_combo_row(rt, d2d, cx, &mut cy, cw, tr("snooze_duration", vi), &sn_lbl, 8, &pal, hover, &mut hits);
                    draw_toggle_row(rt, d2d, cx, &mut cy, cw, tr("notify_full_charge", vi), s.notify_on_full_charge, 10, &pal, &mut hits);
                    draw_toggle_row(rt, d2d, cx, &mut cy, cw, tr("respect_quiet_hours", vi), s.respect_quiet_hours, 11, &pal, &mut hits);

                    let tb = UiRect::new(cx, cy, 200.0, 30.0);
                    ui_kit::draw_button(rt, d2d, tb, tr("send_test_toast", vi), &pal, true, is_hov(tb));
                    hits.push((tb, HubAction::TestToast));
                    cy += 48.0;

                    draw_section_header(rt, d2d, cx, &mut cy, cw, tr("per_device_alerts", vi), &pal);
                    let now = Utc::now();
                    for dev in &coord.devices {
                        let rrc = UiRect::new(cx, cy, cw, 38.0);
                        ui_kit::draw_card(rt, rrc, 6.0, &pal, false);
                        ui_kit::draw_text(rt, d2d, &format!("{} ({})", dev.display_name(), dev.transport_badge()), UiRect::new(cx + 12.0, cy, cw - 220.0, 38.0), 12.0, false, pal.text_primary, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, false);
                        if let Some(snz) = dev.snooze_until_utc.filter(|&dt| dt > now) {
                            let s_local: DateTime<Local> = snz.with_timezone(&Local);
                            let sl = if vi { format!("Tạm tắt đến {}", s_local.format("%H:%M")) } else { format!("Snoozed until {}", s_local.format("%H:%M")) };
                            let s_rc = UiRect::new(cx + cw - 200.0, cy + 6.0, 138.0, 26.0);
                            ui_kit::draw_button(rt, d2d, s_rc, &sl, &pal, false, is_hov(s_rc));
                            hits.push((s_rc, HubAction::ClearSnooze(dev.id.clone())));
                        }
                        let t_rc = UiRect::new(cx + cw - 52.0, cy + 5.0, 40.0, 28.0);
                        ui_kit::draw_toggle_switch(rt, t_rc, dev.notifications_enabled, &pal);
                        hits.push((t_rc, HubAction::ToggleDeviceNotif(dev.id.clone())));
                        cy += 44.0;
                    }
                }
                HubPage::Settings => {
                    let s = &coord.settings;
                    ui_kit::draw_bold_text(rt, d2d, tr("nav_settings", vi), UiRect::new(cx, cy, cw, 28.0), 20.0, pal.text_primary, DWRITE_TEXT_ALIGNMENT_LEADING);
                    cy += 38.0;

                    draw_section_header(rt, d2d, cx, &mut cy, cw, tr("appearance_header", vi), &pal);
                    let th_lbl = match s.theme {
                        AppThemePreference::System => if vi { "Đồng bộ Windows" } else { "System" },
                        AppThemePreference::Light => if vi { "Sáng (Light)" } else { "Light" },
                        AppThemePreference::Dark => if vi { "Tối (Dark)" } else { "Dark" },
                    };
                    draw_combo_row(rt, d2d, cx, &mut cy, cw, tr("app_theme", vi), th_lbl, 9, &pal, hover, &mut hits);
                    let bd_lbl = match s.backdrop {
                        BackdropPreference::Auto => if vi { "Tự động (Mica + Acrylic)" } else { "Auto (Mica + Acrylic)" },
                        BackdropPreference::Mica => "Mica",
                        BackdropPreference::Acrylic => "Acrylic",
                        BackdropPreference::Solid => if vi { "Nền đặc (Solid)" } else { "Solid" },
                    };
                    draw_combo_row(rt, d2d, cx, &mut cy, cw, tr("window_material", vi), bd_lbl, 10, &pal, hover, &mut hits);
                    let lg_lbl = match s.language.as_str() {
                        "vi" => "Tiếng Việt",
                        "en" => "English",
                        _ => if vi { "Tự động" } else { "Auto" },
                    };
                    draw_combo_row(rt, d2d, cx, &mut cy, cw, tr("language", vi), lg_lbl, 11, &pal, hover, &mut hits);
                    cy += 10.0;

                    draw_section_header(rt, d2d, cx, &mut cy, cw, tr("shell_header", vi), &pal);
                    let ts_lbl = match s.tray_icon_style {
                        TrayIconStyle::NumericPercent => if vi { "Số % + Thanh pin" } else { "Numeric % + Bar" },
                        TrayIconStyle::BatteryGauge => if vi { "Biểu tượng Pin" } else { "Battery Icon" },
                        TrayIconStyle::RingGauge => if vi { "Vòng tròn Gauge" } else { "Ring Gauge" },
                    };
                    draw_combo_row(rt, d2d, cx, &mut cy, cw, tr("tray_style", vi), ts_lbl, 12, &pal, hover, &mut hits);
                    let tt_lbl = match s.tray_target_mode {
                        TrayTargetMode::LowestBattery => if vi { "Pin thấp nhất" } else { "Lowest Battery" },
                        TrayTargetMode::PinnedDevice => if vi { "Thiết bị đang ghim" } else { "Pinned Device" },
                    };
                    draw_combo_row(rt, d2d, cx, &mut cy, cw, tr("tray_target", vi), tt_lbl, 13, &pal, hover, &mut hits);
                    let tc_lbl = match s.tray_contrast_mode {
                        TrayContrastMode::Auto => if vi { "Tự động theo Taskbar" } else { "Auto" },
                        TrayContrastMode::LightText => if vi { "Chữ sáng" } else { "Light Text" },
                        TrayContrastMode::DarkText => if vi { "Chữ tối" } else { "Dark Text" },
                    };
                    draw_combo_row(rt, d2d, cx, &mut cy, cw, tr("tray_contrast", vi), tc_lbl, 14, &pal, hover, &mut hits);
                    let an_lbl = match s.flyout_anchor_preference {
                        FlyoutAnchorPreference::AutoSmart => if vi { "Tự động thông minh" } else { "Auto Smart" },
                        FlyoutAnchorPreference::BottomRight => if vi { "Dưới - Phải" } else { "Bottom Right" },
                        FlyoutAnchorPreference::TopRight => if vi { "Trên - Phải" } else { "Top Right" },
                        FlyoutAnchorPreference::BottomLeft => if vi { "Dưới - Trái" } else { "Bottom Left" },
                        FlyoutAnchorPreference::TopLeft => if vi { "Trên - Trái" } else { "Top Left" },
                        FlyoutAnchorPreference::NearCursor => if vi { "Gần con trỏ chuột" } else { "Near Cursor" },
                    };
                    draw_combo_row(rt, d2d, cx, &mut cy, cw, tr("flyout_anchor", vi), an_lbl, 15, &pal, hover, &mut hits);
                    let pa_lbl = match s.taskbar_click_action {
                        TaskbarClickAction::ToggleFlyout => "Quick Flyout",
                        TaskbarClickAction::OpenHub => "Device Hub",
                    };
                    draw_combo_row(rt, d2d, cx, &mut cy, cw, tr("pin_action", vi), pa_lbl, 16, &pal, hover, &mut hits);
                    draw_toggle_row(rt, d2d, cx, &mut cy, cw, tr("taskbar_progress", vi), s.show_taskbar_progress_overlay, 12, &pal, &mut hits);
                    let sc_rc = UiRect::new(cx, cy, 200.0, 30.0);
                    ui_kit::draw_button(rt, d2d, sc_rc, tr("register_shortcut", vi), &pal, false, is_hov(sc_rc));
                    hits.push((sc_rc, HubAction::RegisterShortcut));
                    if !sc_status.is_empty() {
                        ui_kit::draw_text(rt, d2d, sc_status, UiRect::new(cx + 210.0, cy, cw - 210.0, 30.0), 11.0, false, pal.text_secondary, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, false);
                    }
                    cy += 44.0;

                    draw_section_header(rt, d2d, cx, &mut cy, cw, tr("sys_header", vi), &pal);
                    draw_toggle_row(rt, d2d, cx, &mut cy, cw, tr("launch_startup", vi), s.launch_at_startup, 13, &pal, &mut hits);
                    draw_toggle_row(rt, d2d, cx, &mut cy, cw, tr("enable_24ghz", vi), s.enable24_ghz_hid_scan, 14, &pal, &mut hits);
                    draw_toggle_row(rt, d2d, cx, &mut cy, cw, tr("enable_ble_gatt", vi), s.enable_ble_gatt_probe, 15, &pal, &mut hits);
                    draw_toggle_row(rt, d2d, cx, &mut cy, cw, tr("enable_demo", vi), s.enable_demo_mode, 16, &pal, &mut hits);
                    let pl_lbl = format!("{}s", s.poll_interval_seconds);
                    draw_combo_row(rt, d2d, cx, &mut cy, cw, tr("poll_interval", vi), &pl_lbl, 17, &pal, hover, &mut hits);
                    cy += 10.0;

                    draw_section_header(rt, d2d, cx, &mut cy, cw, tr("maintenance_header", vi), &pal);
                    let m1 = UiRect::new(cx, cy, 190.0, 30.0);
                    let m2 = UiRect::new(cx + 198.0, cy, 140.0, 30.0);
                    let m3 = UiRect::new(cx + 346.0, cy, 150.0, 30.0);
                    ui_kit::draw_button(rt, d2d, m1, tr("check_update", vi), &pal, true, is_hov(m1));
                    ui_kit::draw_button(rt, d2d, m2, tr("clear_history", vi), &pal, false, is_hov(m2));
                    ui_kit::draw_button(rt, d2d, m3, tr("reset_defaults", vi), &pal, false, is_hov(m3));
                    hits.push((m1, HubAction::CheckUpdates));
                    hits.push((m2, HubAction::ClearHistory));
                    hits.push((m3, HubAction::ResetDefaults));
                    if pending_url {
                        let dl = UiRect::new(cx + 504.0, cy, 120.0, 30.0);
                        ui_kit::draw_button(rt, d2d, dl, if vi { "Tải bản mới" } else { "Download" }, &pal, true, is_hov(dl));
                        hits.push((dl, HubAction::OpenUpdateUrl));
                    }
                    cy += 36.0;
                    if !up_status.is_empty() {
                        ui_kit::draw_text(rt, d2d, up_status, UiRect::new(cx, cy, cw, 20.0), 11.5, false, pal.text_secondary, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, false);
                        cy += 24.0;
                    }
                    cy += 8.0;

                    // Diagnostics log
                    ui_kit::draw_bold_text(rt, d2d, tr("diag_title", vi), UiRect::new(cx, cy, cw - 110.0, 24.0), 13.0, pal.text_primary, DWRITE_TEXT_ALIGNMENT_LEADING);
                    let cp_rc = UiRect::new(cx + cw - 100.0, cy - 2.0, 100.0, 26.0);
                    ui_kit::draw_button(rt, d2d, cp_rc, tr("copy_log", vi), &pal, false, is_hov(cp_rc));
                    hits.push((cp_rc, HubAction::CopyDiagLog));
                    cy += 30.0;

                    let log_txt = coord.diagnostics.export_text();
                    let log_rc = UiRect::new(cx, cy, cw, 160.0);
                    ui_kit::draw_card(rt, log_rc, 8.0, &pal, false);
                    let tail: String = log_txt.lines().rev().take(9).collect::<Vec<_>>().into_iter().rev().collect::<Vec<_>>().join("\n");
                    ui_kit::draw_text(rt, d2d, &tail, UiRect::new(cx + 12.0, cy + 10.0, cw - 24.0, 140.0), 10.5, false, pal.text_secondary, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_NEAR, true);
                    cy += 180.0;
                }
            }

            let total_h = (cy + scroll) + 12.0;
            max_scroll = (total_h - h).max(0.0);

            // Subtle scrollbar
            if max_scroll > 4.0 {
                let track_h = h - 16.0;
                let thumb_h = (track_h * (h / total_h)).max(32.0);
                let thumb_y = 8.0 + (track_h - thumb_h) * (scroll / max_scroll).clamp(0.0, 1.0);
                ui_kit::fill_round_rect(rt, UiRect::new(w - 7.0, thumb_y, 4.0, thumb_h), 2.0, pal.text_tertiary.with_alpha(0.45));
            }

            unsafe {
                rt.PopAxisAlignedClip();
            }
        });

        self.max_scroll = max_scroll;
        self.scroll_y = self.scroll_y.clamp(0.0, self.max_scroll);
        self.hits = hits;

        if let Some((sx, sy, sw, sh)) = search_pos {
            self.sync_search_visibility(true, sx, sy, sw, sh);
        } else {
            self.sync_search_visibility(false, 0.0, 0.0, 0.0, 0.0);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_hub_device_card(
    rt: &windows::Win32::Graphics::Direct2D::ID2D1RenderTarget,
    d2d: &D2DContext,
    rc: UiRect,
    dev: &PeripheralDevice,
    coord: &Coordinator,
    vi: bool,
    pal: &crate::native::theme::ThemePalette,
    hover: Option<(f32, f32)>,
    hits: &mut Vec<(UiRect, HubAction)>,
) {
    let is_hov = |r: UiRect| hover.map(|(x, y)| r.contains(x, y)).unwrap_or(false);
    let low = dev.custom_low_threshold.unwrap_or(coord.settings.low_battery_threshold);
    let crit = dev.custom_critical_threshold.unwrap_or(coord.settings.critical_battery_threshold);

    ui_kit::draw_card(rt, rc, 8.0, pal, false);
    ui_kit::draw_device_badge(rt, d2d, rc.x + 12.0, rc.y + 12.0, 36.0, dev.effective_kind(), dev.is_connected, pal);

    ui_kit::draw_bold_text(rt, d2d, dev.display_name(), UiRect::new(rc.x + 58.0, rc.y + 12.0, rc.w - 118.0, 20.0), 13.5, pal.text_primary, DWRITE_TEXT_ALIGNMENT_LEADING);
    let badge = if dev.is_dual_mode { format!("{} · Dual-Mode", dev.transport_badge()) } else { dev.transport_badge().to_string() };
    let mut sub = format!("{} · {}", badge, dev.provider_name);
    if let Some(mv) = dev.voltage_millivolts {
        sub.push_str(&format!(" · {}mV", mv));
    }
    if dev.is_battery_cached {
        sub.push_str(if vi { " · Gần nhất" } else { " · Cached" });
    }
    ui_kit::draw_text(rt, d2d, &sub, UiRect::new(rc.x + 58.0, rc.y + 32.0, rc.w - 118.0, 16.0), 10.5, false, pal.text_secondary, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, false);

    let pct_txt = if dev.is_connected && dev.battery_percent.is_some() {
        format!("{}%", dev.battery_percent.unwrap())
    } else {
        "--".into()
    };
    let pct_col = pal.battery_color(if dev.is_connected { dev.battery_percent } else { None }, dev.charging_state, low, crit);
    ui_kit::draw_bold_text(rt, d2d, &pct_txt, UiRect::new(rc.x + rc.w - 60.0, rc.y + 12.0, 48.0, 30.0), 17.0, pct_col, DWRITE_TEXT_ALIGNMENT_TRAILING);

    if dev.is_connected {
        if let Some(p) = dev.battery_percent {
            ui_kit::draw_battery_bar(rt, UiRect::new(rc.x + 12.0, rc.y + 58.0, rc.w - 24.0, 6.0), p, dev.charging_state, low, crit, pal);
        }
    }

    let status_line = if dev.charging_state == ChargingState::Charging {
        if vi { "⚡ Đang sạc".into() } else { "⚡ Charging".into() }
    } else if let Some(rem) = dev.estimated_remaining_secs {
        let rate = dev.drain_rate_per_hour.unwrap_or(0.0);
        if vi {
            format!("Ước tính còn {} ({:.1}%/giờ)", format_remaining(rem, true), rate)
        } else {
            format!("Est. {} left ({:.1}%/h)", format_remaining(rem, false), rate)
        }
    } else if dev.is_connected {
        if dev.battery_percent.is_none() {
            if dev.provider_name == "2.4GHz Passive HID" {
                if vi { "Di chuyển để nhận % pin".into() } else { "Move device to read %".into() }
            } else if vi {
                "Kết nối ổn định (không báo %)".into()
            } else {
                "Connected (no battery %)".into()
            }
        } else if vi {
            "Đang học tốc độ hao pin".into()
        } else {
            "Learning drain rate".into()
        }
    } else if let Some(last) = dev.last_known_battery_percent {
        if vi { format!("Ngoại tuyến · Pin gần nhất {}%", last) } else { format!("Offline · Last {}%", last) }
    } else if vi {
        "Đã ghép nối · Ngoại tuyến".into()
    } else {
        "Paired · Offline".into()
    };
    ui_kit::draw_text(rt, d2d, &status_line, UiRect::new(rc.x + 12.0, rc.y + 70.0, rc.w - 24.0, 18.0), 11.0, false, pal.text_secondary, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, false);

    let mut bx = rc.x + 12.0;
    let by = rc.y + 94.0;
    if dev.can_toggle_connection {
        let clbl = if dev.is_connected { tr("disconnect", vi) } else { tr("connect", vi) };
        let cw = (d2d.measure_text_width(clbl, 12.0, 400) + 18.0).max(70.0);
        let crc = UiRect::new(bx, by, cw, 26.0);
        ui_kit::draw_button(rt, d2d, crc, clbl, pal, false, is_hov(crc));
        hits.push((crc, HubAction::ToggleConnect(dev.id.clone())));
        bx += cw + 6.0;
    }

    let plbl = if dev.is_pinned { if vi { "Đã ghim ★" } else { "Pinned ★" } } else if vi { "Ghim" } else { "Pin" };
    let pw = (d2d.measure_text_width(plbl, 12.0, 400) + 18.0).max(56.0);
    let prc = UiRect::new(bx, by, pw, 26.0);
    ui_kit::draw_button(rt, d2d, prc, plbl, pal, false, is_hov(prc));
    hits.push((prc, HubAction::PinDevice(dev.id.clone())));
    bx += pw + 6.0;

    let elbl = if vi { "Sửa" } else { "Edit" };
    let erc = UiRect::new(bx, by, 48.0, 26.0);
    ui_kit::draw_button(rt, d2d, erc, elbl, pal, false, is_hov(erc));
    hits.push((erc, HubAction::EditDevice(dev.id.clone())));

    let hrc = UiRect::new(rc.x + rc.w - 38.0, by, 26.0, 26.0);
    ui_kit::draw_icon_button(rt, d2d, hrc, "\u{E9D2}", pal, is_hov(hrc));
    hits.push((hrc, HubAction::ViewHistory(dev.id.clone())));
}

fn draw_section_header(
    rt: &windows::Win32::Graphics::Direct2D::ID2D1RenderTarget,
    d2d: &D2DContext,
    x: f32,
    y: &mut f32,
    w: f32,
    title: &str,
    pal: &crate::native::theme::ThemePalette,
) {
    ui_kit::draw_bold_text(rt, d2d, title, UiRect::new(x, *y, w, 22.0), 13.5, pal.accent, DWRITE_TEXT_ALIGNMENT_LEADING);
    *y += 28.0;
}

#[allow(clippy::too_many_arguments)]
fn draw_toggle_row(
    rt: &windows::Win32::Graphics::Direct2D::ID2D1RenderTarget,
    d2d: &D2DContext,
    x: f32,
    y: &mut f32,
    w: f32,
    label: &str,
    on: bool,
    id: u32,
    pal: &crate::native::theme::ThemePalette,
    hits: &mut Vec<(UiRect, HubAction)>,
) {
    let rc = UiRect::new(x, *y, w, 34.0);
    ui_kit::draw_card(rt, rc, 6.0, pal, false);
    ui_kit::draw_text(rt, d2d, label, UiRect::new(x + 12.0, *y, w - 70.0, 34.0), 12.0, false, pal.text_primary, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, false);
    let sw = UiRect::new(x + w - 52.0, *y + 3.0, 40.0, 28.0);
    ui_kit::draw_toggle_switch(rt, sw, on, pal);
    hits.push((rc, HubAction::ToggleSetting(id)));
    *y += 40.0;
}

#[allow(clippy::too_many_arguments)]
fn draw_combo_row(
    rt: &windows::Win32::Graphics::Direct2D::ID2D1RenderTarget,
    d2d: &D2DContext,
    x: f32,
    y: &mut f32,
    w: f32,
    label: &str,
    val_label: &str,
    id: u32,
    pal: &crate::native::theme::ThemePalette,
    hover: Option<(f32, f32)>,
    hits: &mut Vec<(UiRect, HubAction)>,
) {
    let rc = UiRect::new(x, *y, w, 38.0);
    ui_kit::draw_card(rt, rc, 6.0, pal, false);
    ui_kit::draw_text(rt, d2d, label, UiRect::new(x + 12.0, *y, w - 250.0, 38.0), 12.0, false, pal.text_primary, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, false);
    let crc = UiRect::new(x + w - 230.0, *y + 5.0, 218.0, 28.0);
    let hov = hover.map(|(px, py)| crc.contains(px, py)).unwrap_or(false);
    ui_kit::draw_combo_box(rt, d2d, crc, val_label, pal, hov);
    hits.push((crc, HubAction::ComboSetting(id)));
    *y += 44.0;
}

#[allow(clippy::too_many_arguments)]
fn draw_slider_row(
    rt: &windows::Win32::Graphics::Direct2D::ID2D1RenderTarget,
    d2d: &D2DContext,
    x: f32,
    y: &mut f32,
    w: f32,
    label: &str,
    val: f32,
    min_v: f32,
    max_v: f32,
    id: u32,
    pal: &crate::native::theme::ThemePalette,
    hits: &mut Vec<(UiRect, HubAction)>,
) {
    let rc = UiRect::new(x, *y, w, 40.0);
    ui_kit::draw_card(rt, rc, 6.0, pal, false);
    ui_kit::draw_text(rt, d2d, label, UiRect::new(x + 12.0, *y, w - 260.0, 40.0), 12.0, false, pal.text_primary, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, false);
    let sl = UiRect::new(x + w - 240.0, *y + 9.0, 224.0, 22.0);
    ui_kit::draw_slider(rt, sl, val, min_v, max_v, pal);
    hits.push((sl, HubAction::SliderSetting(id, sl, min_v, max_v)));
    *y += 46.0;
}

impl Drop for MainHubWindow {
    fn drop(&mut self) {
        if !self.hwnd.0.is_null() {
            unsafe {
                let _ = DestroyWindow(self.hwnd);
            }
        }
    }
}
