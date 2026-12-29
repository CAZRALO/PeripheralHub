use crate::coordinator::Coordinator;
use crate::native::tray::TRAY_ICON_ID;
use crate::native::{dwm, shell_pos, to_wide_null};
use crate::render::d2d::{D2DContext, HwndD2DSurface};
use crate::render::ui_kit::{self, UiRect};
use chrono::{DateTime, Local};
use peripheral_hub_core::i18n::{format_remaining, tr};
use peripheral_hub_core::*;
use std::time::Instant;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Debug, Clone)]
pub enum FlyoutHitAction {
    Refresh,
    ToggleTaskbarBar,
    ToggleWidget,
    OpenHub(Option<String>),
    EnableDemo,
    ToggleOfflineExpanded,
    ToggleConnection(String),
    DeviceMore(String),
}

pub struct FlyoutWindow {
    pub hwnd: HWND,
    surface: HwndD2DSurface,
    pub last_hidden: Option<Instant>,
    pub last_opened: Option<Instant>,
    pub suppress_deactivate: bool,
    pub offline_expanded: bool,
    pub footer_status: String,
    pub scroll_y: f32,
    pub max_scroll: f32,
    pub hover_pt: Option<(f32, f32)>,
    pub hits: Vec<(UiRect, FlyoutHitAction)>,
    pub width_dips: f64,
    pub height_dips: f64,
    pub scale: f64,
}

impl FlyoutWindow {
    pub fn create(wnd_proc: WNDPROC) -> Self {
        let h_inst = unsafe { GetModuleHandleW(None) }.unwrap_or_default();
        let cls = to_wide_null("PeripheralHubFlyout");
        let wc = WNDCLASSW {
            lpfnWndProc: wnd_proc,
            hInstance: h_inst.into(),
            hCursor: unsafe { LoadCursorW(None, IDC_ARROW) }.unwrap_or_default(),
            lpszClassName: PCWSTR(cls.as_ptr()),
            ..Default::default()
        };
        unsafe {
            RegisterClassW(&wc);
        }

        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
                PCWSTR(cls.as_ptr()),
                PCWSTR(cls.as_ptr()),
                WS_POPUP | WS_THICKFRAME,
                0,
                0,
                372,
                360,
                None,
                None,
                h_inst,
                None,
            )
            .unwrap_or_default()
        };
        dwm::set_tool_window(hwnd, false, false);

        Self {
            hwnd,
            surface: HwndD2DSurface::new(),
            last_hidden: None,
            last_opened: None,
            suppress_deactivate: false,
            offline_expanded: false,
            footer_status: String::new(),
            scroll_y: 0.0,
            max_scroll: 0.0,
            hover_pt: None,
            hits: Vec::new(),
            width_dips: 372.0,
            height_dips: 360.0,
            scale: 1.0,
        }
    }

    pub fn is_visible(&self) -> bool {
        !self.hwnd.0.is_null() && unsafe { IsWindowVisible(self.hwnd) }.as_bool()
    }

    pub fn toggle(&mut self, coord: &Coordinator, tray_hwnd: HWND, d2d: &D2DContext, custom_anchor: Option<ScreenRect>) {
        if self.is_visible() {
            self.hide_with_debounce();
            return;
        }
        if let Some(lh) = self.last_hidden {
            if lh.elapsed().as_millis() < 250 {
                return;
            }
        }
        self.show_at_smart_anchor(coord, tray_hwnd, d2d, custom_anchor);
    }

    pub fn show_at_smart_anchor(&mut self, coord: &Coordinator, tray_hwnd: HWND, d2d: &D2DContext, custom_anchor: Option<ScreenRect>) {
        let visible: Vec<&PeripheralDevice> = coord.devices.iter().filter(|d| !d.is_hidden).collect();
        let connected_n = visible.iter().filter(|d| d.is_connected).count();
        let offline_n = visible.iter().filter(|d| !d.is_connected && d.is_paired).count();

        let demo_h = if coord.settings.enable_demo_mode { 30.0 } else { 0.0 };
        let conn_h = if connected_n == 0 && offline_n == 0 {
            116.0
        } else {
            connected_n as f64 * 82.0
        };
        let off_h = if offline_n > 0 {
            let expanded = self.offline_expanded || connected_n == 0;
            34.0 + if expanded { offline_n as f64 * 66.0 } else { 0.0 }
        } else {
            0.0
        };
        let est_h = (64.0 + demo_h + conn_h + off_h + 54.0).clamp(210.0, 560.0);
        self.height_dips = est_h;
        self.width_dips = 372.0;

        let (pt, _edge, scale) = shell_pos::get_flyout_position_dips(
            tray_hwnd,
            TRAY_ICON_ID,
            self.width_dips,
            self.height_dips,
            coord.settings.flyout_anchor_preference,
            custom_anchor,
        );
        self.scale = scale;

        let x_px = (pt.x * scale).round() as i32;
        let y_px = (pt.y * scale).round() as i32;
        let w_px = (self.width_dips * scale).round() as i32;
        let h_px = (self.height_dips * scale).round() as i32;

        self.suppress_deactivate = true;
        self.last_opened = Some(Instant::now());
        self.scroll_y = 0.0;

        dwm::apply_fluent_backdrop(self.hwnd, coord.palette.is_dark, coord.settings.backdrop, true);
        unsafe {
            let _ = SetWindowPos(self.hwnd, HWND_TOPMOST, x_px, y_px, w_px, h_px, SWP_SHOWWINDOW);
            let _ = ShowWindow(self.hwnd, SW_SHOW);
        }
        dwm::force_foreground_window(self.hwnd);
        self.paint(coord, d2d);
        self.suppress_deactivate = false;
    }

    pub fn hide_with_debounce(&mut self) {
        self.last_hidden = Some(Instant::now());
        if self.is_visible() {
            unsafe {
                let _ = ShowWindow(self.hwnd, SW_HIDE);
            }
            self.surface.release();
            dwm::trim_working_set();
        }
    }

    pub fn handle_deactivate(&mut self) {
        if self.suppress_deactivate || !self.is_visible() {
            return;
        }
        if let Some(lo) = self.last_opened {
            if lo.elapsed().as_millis() < 350 {
                return;
            }
        }
        self.hide_with_debounce();
    }

    pub fn hit_test(&self, px: f32, py: f32) -> Option<FlyoutHitAction> {
        self.hits
            .iter()
            .rev()
            .find(|(r, _)| r.contains(px, py))
            .map(|(_, a)| a.clone())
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
        let clear_col = if solid { pal.app_solid_surface } else { pal.app_surface.with_alpha(if pal.is_dark { 0.55 } else { 0.62 }) };

        let visible: Vec<&PeripheralDevice> = coord.devices.iter().filter(|d| !d.is_hidden).collect();
        let connected: Vec<&PeripheralDevice> = visible.iter().copied().filter(|d| d.is_connected).collect();
        let offline: Vec<&PeripheralDevice> = visible.iter().copied().filter(|d| !d.is_connected && d.is_paired).collect();
        let expanded_off = self.offline_expanded || connected.is_empty();
        let hover = self.hover_pt;
        let scroll = self.scroll_y;
        let demo_on = coord.settings.enable_demo_mode;
        let is_scanning = coord.is_scanning;
        let low_def = coord.settings.low_battery_threshold;
        let crit_def = coord.settings.critical_battery_threshold;
        let footer_msg = if !self.footer_status.is_empty() {
            self.footer_status.clone()
        } else if let Some(ts) = coord.last_scan_utc {
            let loc: DateTime<Local> = ts.with_timezone(&Local);
            if vi { format!("Cập nhật lúc {}", loc.format("%H:%M:%S")) } else { format!("Updated {}", loc.format("%H:%M:%S")) }
        } else {
            String::new()
        };

        let mut new_hits = Vec::new();
        let mut computed_max_scroll = 0.0f32;

        self.surface.draw(d2d, self.hwnd, w_px, h_px, scale, clear_col, |rt, w, h| {
            let is_hov = |r: UiRect| hover.map(|(x, y)| r.contains(x, y)).unwrap_or(false);

            // Header
            ui_kit::draw_bold_text(rt, d2d, "Peripheral Hub", UiRect::new(16.0, 12.0, 200.0, 22.0), 15.0, pal.text_primary, DWRITE_TEXT_ALIGNMENT_LEADING);
            let sum_txt = if is_scanning {
                if vi { "Đang quét thiết bị...".into() } else { "Scanning peripherals...".into() }
            } else if vi {
                format!("{} đang kết nối · {} ngoại tuyến", connected.len(), offline.len())
            } else {
                format!("{} connected · {} offline", connected.len(), offline.len())
            };
            ui_kit::draw_text(rt, d2d, &sum_txt, UiRect::new(16.0, 34.0, 220.0, 16.0), 11.5, false, pal.text_secondary, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, false);

            let ref_rc = UiRect::new(w - 118.0, 14.0, 30.0, 30.0);
            let tb_rc = UiRect::new(w - 82.0, 14.0, 30.0, 30.0);
            let wg_rc = UiRect::new(w - 46.0, 14.0, 30.0, 30.0);
            ui_kit::draw_icon_button(rt, d2d, ref_rc, "\u{E72C}", &pal, is_hov(ref_rc));
            ui_kit::draw_icon_button(rt, d2d, tb_rc, "\u{E840}", &pal, is_hov(tb_rc));
            ui_kit::draw_icon_button(rt, d2d, wg_rc, "\u{E740}", &pal, is_hov(wg_rc));
            new_hits.push((ref_rc, FlyoutHitAction::Refresh));
            new_hits.push((tb_rc, FlyoutHitAction::ToggleTaskbarBar));
            new_hits.push((wg_rc, FlyoutHitAction::ToggleWidget));

            let mut list_top = 58.0f32;
            if demo_on {
                let ban = UiRect::new(14.0, list_top, w - 28.0, 24.0);
                ui_kit::fill_round_rect(rt, ban, 6.0, pal.accent.with_alpha(0.18));
                ui_kit::draw_text(rt, d2d, tr("demo_active", vi), UiRect::new(22.0, list_top, w - 44.0, 24.0), 10.5, true, pal.text_primary, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, false);
                list_top += 30.0;
            }

            let list_bottom = h - 50.0;
            let view_h = (list_bottom - list_top).max(40.0);

            unsafe {
                rt.PushAxisAlignedClip(
                    &UiRect::new(0.0, list_top, w, view_h).to_d2d(),
                    windows::Win32::Graphics::Direct2D::D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                );
            }

            let mut cy = list_top - scroll;
            let card_w = w - 28.0;

            if connected.is_empty() && offline.is_empty() {
                let empty = UiRect::new(14.0, cy + 4.0, card_w, 102.0);
                ui_kit::draw_card(rt, empty, 8.0, &pal, false);
                ui_kit::draw_text(rt, d2d, tr("no_devices", vi), UiRect::new(26.0, cy + 16.0, card_w - 24.0, 20.0), 12.5, true, pal.text_primary, DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, false);
                ui_kit::draw_text(rt, d2d, tr("no_devices_hint", vi), UiRect::new(26.0, cy + 36.0, card_w - 24.0, 32.0), 11.0, false, pal.text_secondary, DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, true);
                let demo_btn = UiRect::new((w - 190.0) * 0.5, cy + 72.0, 190.0, 26.0);
                ui_kit::draw_button(rt, d2d, demo_btn, tr("enable_demo_now", vi), &pal, true, is_hov(demo_btn));
                new_hits.push((demo_btn, FlyoutHitAction::EnableDemo));
                cy += 112.0;
            } else {
                for dev in &connected {
                    let ch = if dev.battery_percent.is_some() { 74.0 } else { 58.0 };
                    let crc = UiRect::new(14.0, cy, card_w, ch);
                    draw_flyout_card(rt, d2d, crc, dev, low_def, crit_def, vi, &pal, hover, &mut new_hits, list_top, list_bottom);
                    cy += ch + 7.0;
                }

                if !offline.is_empty() {
                    let hdr = UiRect::new(14.0, cy + 2.0, card_w, 26.0);
                    let arrow = if expanded_off { "\u{E70D}" } else { "\u{E76C}" };
                    ui_kit::draw_icon(rt, d2d, arrow, UiRect::new(16.0, cy + 2.0, 18.0, 26.0), 10.0, pal.text_secondary);
                    let otxt = if vi {
                        format!("Đã ghép nối / Ngoại tuyến ({})", offline.len())
                    } else {
                        format!("Paired / Offline ({})", offline.len())
                    };
                    ui_kit::draw_text(rt, d2d, &otxt, UiRect::new(36.0, cy + 2.0, card_w - 30.0, 26.0), 11.5, true, pal.text_secondary, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, false);
                    if hdr.y + hdr.h > list_top && hdr.y < list_bottom {
                        new_hits.push((hdr, FlyoutHitAction::ToggleOfflineExpanded));
                    }
                    cy += 30.0;

                    if expanded_off {
                        for dev in &offline {
                            let crc = UiRect::new(14.0, cy, card_w, 58.0);
                            draw_flyout_card(rt, d2d, crc, dev, low_def, crit_def, vi, &pal, hover, &mut new_hits, list_top, list_bottom);
                            cy += 65.0;
                        }
                    }
                }
            }

            let content_h = (cy + scroll) - list_top;
            computed_max_scroll = (content_h - view_h).max(0.0);

            unsafe {
                rt.PopAxisAlignedClip();
            }

            // Footer divider & buttons
            ui_kit::fill_round_rect(rt, UiRect::new(14.0, h - 48.0, w - 28.0, 1.0), 0.5, pal.divider);
            ui_kit::draw_text(rt, d2d, &footer_msg, UiRect::new(16.0, h - 40.0, w - 156.0, 28.0), 10.5, false, pal.text_tertiary, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, false);
            let open_rc = UiRect::new(w - 134.0, h - 39.0, 120.0, 28.0);
            ui_kit::draw_button(rt, d2d, open_rc, tr("open_hub", vi), &pal, true, is_hov(open_rc));
            new_hits.push((open_rc, FlyoutHitAction::OpenHub(None)));
        });

        self.max_scroll = computed_max_scroll;
        self.scroll_y = self.scroll_y.clamp(0.0, self.max_scroll);
        self.hits = new_hits;
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_flyout_card(
    rt: &windows::Win32::Graphics::Direct2D::ID2D1RenderTarget,
    d2d: &D2DContext,
    rc: UiRect,
    dev: &PeripheralDevice,
    low_def: i32,
    crit_def: i32,
    vi: bool,
    pal: &crate::native::theme::ThemePalette,
    hover: Option<(f32, f32)>,
    hits: &mut Vec<(UiRect, FlyoutHitAction)>,
    clip_top: f32,
    clip_bottom: f32,
) {
    let is_hov = |r: UiRect| hover.map(|(x, y)| r.contains(x, y)).unwrap_or(false);
    let low = dev.custom_low_threshold.unwrap_or(low_def);
    let crit = dev.custom_critical_threshold.unwrap_or(crit_def);

    ui_kit::draw_card(rt, rc, 8.0, pal, false);
    ui_kit::draw_device_badge(rt, d2d, rc.x + 12.0, rc.y + 11.0, 34.0, dev.effective_kind(), dev.is_connected, pal);

    let text_x = rc.x + 56.0;
    let right_pad = if dev.can_toggle_connection { 108.0 } else { 78.0 };
    let title_w = (rc.w - 56.0 - right_pad).max(60.0);

    let name_display = if dev.is_pinned {
        format!("{} \u{E718}", dev.display_name())
    } else {
        dev.display_name().to_string()
    };
    ui_kit::draw_text(rt, d2d, &name_display, UiRect::new(text_x, rc.y + 10.0, title_w, 18.0), 12.5, true, pal.text_primary, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, false);

    let badge = if dev.is_dual_mode {
        format!("{} · Dual", dev.transport_badge())
    } else {
        dev.transport_badge().to_string()
    };
    let bw = (d2d.measure_text_width(&badge, 9.5, 600) + 10.0).max(28.0);
    let badge_rc = UiRect::new(text_x, rc.y + 30.0, bw, 16.0);
    ui_kit::fill_round_rect(rt, badge_rc, 4.0, pal.badge_neutral);
    ui_kit::draw_text(rt, d2d, &badge, badge_rc, 9.5, true, pal.text_secondary, DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, false);

    let sub_txt = if dev.charging_state == ChargingState::Charging {
        if vi { "⚡ Đang sạc".into() } else { "⚡ Charging".into() }
    } else if let Some(secs) = dev.estimated_remaining_secs {
        let rem = format_remaining(secs, vi);
        if vi { format!("Còn {}", rem) } else { format!("{} left", rem) }
    } else if dev.is_connected && dev.battery_percent.is_none() {
        if dev.provider_name == "2.4GHz Passive HID" {
            if vi { "Di chuyển để đọc %".into() } else { "Move to read %".into() }
        } else if vi {
            "Đang kết nối".into()
        } else {
            "Connected".into()
        }
    } else if dev.is_connected {
        if let Some(mv) = dev.voltage_millivolts {
            format!("{}mV", mv)
        } else if vi {
            "Đang học hao pin".into()
        } else {
            "Learning drain".into()
        }
    } else if let Some(last) = dev.last_known_battery_percent {
        if vi { format!("Gần nhất {}%", last) } else { format!("Last {}%", last) }
    } else if vi {
        "Ngoại tuyến".into()
    } else {
        "Offline".into()
    };
    ui_kit::draw_text(rt, d2d, &sub_txt, UiRect::new(text_x + bw + 6.0, rc.y + 30.0, (rc.w - 56.0 - bw - 82.0).max(40.0), 16.0), 10.5, false, pal.text_tertiary, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, false);

    let mut rx = rc.x + rc.w - 34.0;
    let more_rc = UiRect::new(rx, rc.y + 13.0, 26.0, 26.0);
    ui_kit::draw_icon_button(rt, d2d, more_rc, "\u{E712}", pal, is_hov(more_rc));
    if more_rc.y + more_rc.h > clip_top && more_rc.y < clip_bottom {
        hits.push((more_rc, FlyoutHitAction::DeviceMore(dev.id.clone())));
    }

    if dev.can_toggle_connection {
        rx -= 28.0;
        let tog_rc = UiRect::new(rx, rc.y + 13.0, 26.0, 26.0);
        let glyph = if dev.is_connected { "\u{E8CD}" } else { "\u{E703}" };
        ui_kit::draw_icon_button(rt, d2d, tog_rc, glyph, pal, is_hov(tog_rc));
        if tog_rc.y + tog_rc.h > clip_top && tog_rc.y < clip_bottom {
            hits.push((tog_rc, FlyoutHitAction::ToggleConnection(dev.id.clone())));
        }
    }

    if dev.is_connected {
        if let Some(p) = dev.battery_percent {
            let pct_col = pal.battery_color(Some(p), dev.charging_state, low, crit);
            ui_kit::draw_bold_text(rt, d2d, &format!("{}%", p), UiRect::new(rx - 46.0, rc.y + 12.0, 42.0, 28.0), 14.5, pct_col, DWRITE_TEXT_ALIGNMENT_TRAILING);
            ui_kit::draw_battery_bar(rt, UiRect::new(rc.x + 12.0, rc.y + 56.0, rc.w - 24.0, 6.0), p, dev.charging_state, low, crit, pal);
        }
    }
}

impl Drop for FlyoutWindow {
    fn drop(&mut self) {
        if !self.hwnd.0.is_null() {
            unsafe {
                let _ = DestroyWindow(self.hwnd);
            }
        }
    }
}
