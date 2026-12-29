use crate::coordinator::Coordinator;
use crate::native::{dwm, shell_pos, to_wide_null};
use crate::render::d2d::{D2DContext, LayeredSurface};
use crate::render::ui_kit::{self, UiRect};
use peripheral_hub_core::i18n::format_remaining;
use peripheral_hub_core::*;
use std::time::Instant;
use windows::core::PCWSTR;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;

pub struct GamingOverlayWindow {
    pub hwnd: HWND,
    surface: LayeredSurface,
    hide_at: Option<Instant>,
    pub visible: bool,
}

impl GamingOverlayWindow {
    pub fn create(wnd_proc: WNDPROC) -> Self {
        let h_inst = unsafe { GetModuleHandleW(None) }.unwrap_or_default();
        let cls = to_wide_null("PeripheralHubGamingOverlay");
        let wc = WNDCLASSW {
            lpfnWndProc: wnd_proc,
            hInstance: h_inst.into(),
            lpszClassName: PCWSTR(cls.as_ptr()),
            ..Default::default()
        };
        unsafe {
            RegisterClassW(&wc);
        }

        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT,
                PCWSTR(cls.as_ptr()),
                PCWSTR(cls.as_ptr()),
                WS_POPUP,
                0,
                0,
                280,
                140,
                None,
                None,
                h_inst,
                None,
            )
            .unwrap_or_default()
        };
        dwm::set_tool_window(hwnd, true, true);

        Self {
            hwnd,
            surface: LayeredSurface::new(),
            hide_at: None,
            visible: false,
        }
    }

    pub fn show(&mut self, coord: &Coordinator, d2d: &D2DContext) {
        if self.hwnd.0.is_null() {
            return;
        }
        let mut items: Vec<&PeripheralDevice> = coord
            .devices
            .iter()
            .filter(|d| d.is_connected && !d.is_hidden && d.battery_percent.is_some())
            .take(5)
            .collect();
        if items.is_empty() {
            items = coord.devices.iter().filter(|d| d.is_connected && !d.is_hidden).take(4).collect();
        }

        let w_dips = 292.0f64;
        let row_h = 40.0f64;
        let h_dips = if items.is_empty() { 74.0 } else { 44.0 + items.len() as f64 * row_h };
        let (pt, scale) = shell_pos::get_corner_position_dips(coord.settings.overlay_corner, w_dips, h_dips, 22.0);
        let x_px = (pt.x * scale).round() as i32;
        let y_px = (pt.y * scale).round() as i32;
        let w_px = (w_dips * scale).round() as i32;
        let h_px = (h_dips * scale).round() as i32;

        let pal = coord.palette;
        let vi = coord.is_vi;
        let low_def = coord.settings.low_battery_threshold;
        let crit_def = coord.settings.critical_battery_threshold;

        self.surface.render_and_present(d2d, self.hwnd, x_px, y_px, w_px, h_px, scale, 245, |rt, w, h| {
            let base: &windows::Win32::Graphics::Direct2D::ID2D1RenderTarget = rt;
            let rc = UiRect::new(1.0, 1.0, w - 2.0, h - 2.0);
            ui_kit::fill_round_rect(base, rc, 10.0, pal.overlay_surface);
            ui_kit::draw_round_rect(base, rc, 10.0, pal.card_border, 1.0);

            ui_kit::draw_icon(base, d2d, "\u{E7FC}", UiRect::new(14.0, 10.0, 18.0, 20.0), 13.0, pal.accent);
            ui_kit::draw_text(
                base,
                d2d,
                "Peripheral Battery HUD",
                UiRect::new(36.0, 10.0, w - 50.0, 20.0),
                12.0,
                true,
                pal.text_secondary,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
                false,
            );

            if items.is_empty() {
                let msg = if vi { "Không có thiết bị đang kết nối" } else { "No active peripherals connected" };
                ui_kit::draw_text(
                    base,
                    d2d,
                    msg,
                    UiRect::new(14.0, 34.0, w - 28.0, 28.0),
                    12.0,
                    false,
                    pal.text_secondary,
                    DWRITE_TEXT_ALIGNMENT_LEADING,
                    DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
                    false,
                );
                return;
            }

            let mut cy = 36.0f32;
            for d in &items {
                let low = d.custom_low_threshold.unwrap_or(low_def);
                let crit = d.custom_critical_threshold.unwrap_or(crit_def);
                ui_kit::draw_icon(base, d2d, ui_kit::device_glyph(d.effective_kind()), UiRect::new(14.0, cy, 18.0, 22.0), 13.0, pal.text_primary);
                ui_kit::draw_text(
                    base,
                    d2d,
                    d.display_name(),
                    UiRect::new(36.0, cy, w - 140.0, 22.0),
                    12.5,
                    true,
                    pal.text_primary,
                    DWRITE_TEXT_ALIGNMENT_LEADING,
                    DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
                    false,
                );
                let right_txt = match d.battery_percent {
                    Some(p) => {
                        let chg = if d.charging_state == ChargingState::Charging { " ⚡" } else { "" };
                        let rem = d.estimated_remaining_secs.map(|s| format!(" · {}", format_remaining(s, vi))).unwrap_or_default();
                        format!("{}%{}{}", p, chg, rem)
                    }
                    None => d.transport_badge().to_string(),
                };
                let pct_col = pal.battery_color(d.battery_percent, d.charging_state, low, crit);
                ui_kit::draw_bold_text(
                    base,
                    d2d,
                    &right_txt,
                    UiRect::new(w - 108.0, cy, 94.0, 22.0),
                    12.0,
                    pct_col,
                    DWRITE_TEXT_ALIGNMENT_TRAILING,
                );
                if let Some(p) = d.battery_percent {
                    ui_kit::draw_battery_bar(base, UiRect::new(14.0, cy + 25.0, w - 28.0, 5.0), p, d.charging_state, low, crit, &pal);
                }
                cy += row_h as f32;
            }
        });

        let dur = coord.settings.overlay_duration_seconds.clamp(2, 12) as u64;
        self.hide_at = Some(Instant::now() + std::time::Duration::from_secs(dur));
        self.visible = true;
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
            let _ = SetWindowPos(self.hwnd, HWND_TOPMOST, x_px, y_px, w_px, h_px, SWP_NOACTIVATE | SWP_SHOWWINDOW);
        }
    }

    pub fn tick_auto_hide(&mut self) {
        if let Some(at) = self.hide_at {
            if Instant::now() >= at {
                self.hide_at = None;
                self.visible = false;
                unsafe {
                    let _ = ShowWindow(self.hwnd, SW_HIDE);
                }
            }
        }
    }
}

impl Drop for GamingOverlayWindow {
    fn drop(&mut self) {
        if !self.hwnd.0.is_null() {
            unsafe {
                let _ = DestroyWindow(self.hwnd);
            }
        }
    }
}
