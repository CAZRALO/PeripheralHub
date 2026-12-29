use crate::coordinator::Coordinator;
use crate::native::{dwm, shell_pos, theme::RgbColor, to_wide_null};
use crate::render::d2d::{D2DContext, LayeredSurface};
use crate::render::ui_kit::{self, UiRect};
use peripheral_hub_core::*;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;

pub struct DesktopWidgetWindow {
    pub hwnd: HWND,
    surface: LayeredSurface,
    pub left_dips: f64,
    pub top_dips: f64,
    pub width_dips: f64,
    pub height_dips: f64,
    pub scale: f64,
    pub dragging: bool,
    pub drag_start_px: POINT,
    pub drag_start_left: f64,
    pub drag_start_top: f64,
}

impl DesktopWidgetWindow {
    pub fn create(wnd_proc: WNDPROC) -> Self {
        let h_inst = unsafe { GetModuleHandleW(None) }.unwrap_or_default();
        let cls = to_wide_null("PeripheralHubDesktopWidget");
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
                WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                PCWSTR(cls.as_ptr()),
                PCWSTR(cls.as_ptr()),
                WS_POPUP,
                0,
                0,
                220,
                40,
                None,
                None,
                h_inst,
                None,
            )
            .unwrap_or_default()
        };
        dwm::set_tool_window(hwnd, true, false);

        Self {
            hwnd,
            surface: LayeredSurface::new(),
            left_dips: 0.0,
            top_dips: 0.0,
            width_dips: 220.0,
            height_dips: 40.0,
            scale: 1.0,
            dragging: false,
            drag_start_px: POINT::default(),
            drag_start_left: 0.0,
            drag_start_top: 0.0,
        }
    }

    pub fn is_visible(&self) -> bool {
        !self.hwnd.0.is_null() && unsafe { IsWindowVisible(self.hwnd) }.as_bool()
    }

    pub fn sync(&mut self, coord: &Coordinator, d2d: &D2DContext) {
        if self.hwnd.0.is_null() {
            return;
        }
        let s = &coord.settings;
        if !s.widget_enabled {
            if self.is_visible() {
                unsafe {
                    let _ = ShowWindow(self.hwnd, SW_HIDE);
                }
            }
            return;
        }

        dwm::set_tool_window(self.hwnd, true, s.widget_locked);

        let mut items: Vec<&PeripheralDevice> = coord
            .devices
            .iter()
            .filter(|d| d.is_connected && !d.is_hidden && d.battery_percent.is_some())
            .filter(|d| !s.widget_show_only_low_battery || d.battery_percent.unwrap_or(100) <= s.low_battery_threshold)
            .take(5)
            .collect();
        if items.is_empty() && !s.widget_show_only_low_battery {
            items = coord.devices.iter().filter(|d| d.is_connected && !d.is_hidden).take(4).collect();
        }

        let vertical = s.widget_orientation == WidgetOrientation::Vertical;
        let show_name = s.taskbar_bar_show_device_name;
        if items.is_empty() {
            self.width_dips = 164.0;
            self.height_dips = 34.0;
        } else if vertical {
            self.width_dips = if show_name { 170.0 } else { 88.0 };
            self.height_dips = 16.0 + items.len() as f64 * 28.0;
        } else {
            let mut w = 20.0f64;
            for (i, _d) in items.iter().enumerate() {
                if i > 0 {
                    w += 10.0;
                }
                w += if show_name { 118.0 } else { 58.0 };
            }
            self.width_dips = w;
            self.height_dips = 36.0;
        }

        if !self.dragging {
            if let (Some(l), Some(t)) = (s.widget_left, s.widget_top) {
                self.left_dips = l;
                self.top_dips = t;
                self.scale = shell_pos::get_cursor_monitor_scale();
            } else {
                let (pt, sc) = shell_pos::get_corner_position_dips(OverlayCorner::TopRight, self.width_dips, self.height_dips, 20.0);
                self.left_dips = pt.x;
                self.top_dips = pt.y;
                self.scale = sc;
            }
        }

        let x_px = (self.left_dips * self.scale).round() as i32;
        let y_px = (self.top_dips * self.scale).round() as i32;
        let w_px = (self.width_dips * self.scale).round().max(60.0) as i32;
        let h_px = (self.height_dips * self.scale).round().max(28.0) as i32;
        let alpha = (s.widget_opacity.clamp(0.35, 1.0) * 255.0).round() as u8;
        let pal = coord.palette;
        let vi = coord.is_vi;
        let low_only = s.widget_show_only_low_battery;
        let low_def = s.low_battery_threshold;
        let crit_def = s.critical_battery_threshold;

        self.surface.render_and_present(d2d, self.hwnd, x_px, y_px, w_px, h_px, self.scale, alpha, |rt, w, h| {
            let base: &windows::Win32::Graphics::Direct2D::ID2D1RenderTarget = rt;
            let rc = UiRect::new(1.0, 1.0, w - 2.0, h - 2.0);
            ui_kit::fill_round_rect(base, rc, 8.0, pal.widget_surface);
            ui_kit::draw_round_rect(base, rc, 8.0, pal.card_border, 1.0);

            if items.is_empty() {
                let msg = if low_only {
                    if vi { "Tất cả pin ổn" } else { "All batteries OK" }
                } else if vi {
                    "Chưa có thiết bị kết nối"
                } else {
                    "No connected devices"
                };
                ui_kit::draw_text(
                    base,
                    d2d,
                    msg,
                    rc,
                    11.5,
                    false,
                    pal.text_secondary,
                    DWRITE_TEXT_ALIGNMENT_CENTER,
                    DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
                    false,
                );
                return;
            }

            if vertical {
                let mut cy = 8.0f32;
                for d in &items {
                    draw_widget_chip(base, d2d, UiRect::new(10.0, cy, w - 20.0, 24.0), d, show_name, low_def, crit_def, &pal);
                    cy += 28.0;
                }
            } else {
                let mut cx = 10.0f32;
                let cw = if show_name { 118.0 } else { 58.0 };
                for (i, d) in items.iter().enumerate() {
                    if i > 0 {
                        ui_kit::fill_round_rect(base, UiRect::new(cx + 4.0, 9.0, 1.0, h - 18.0), 0.5, pal.divider);
                        cx += 10.0;
                    }
                    draw_widget_chip(base, d2d, UiRect::new(cx, 6.0, cw, h - 12.0), d, show_name, low_def, crit_def, &pal);
                    cx += cw;
                }
            }
        });

        if !self.is_visible() {
            unsafe {
                let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
            }
        }
    }

    pub fn hide(&self) {
        if self.is_visible() {
            unsafe {
                let _ = ShowWindow(self.hwnd, SW_HIDE);
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_widget_chip(
    rt: &windows::Win32::Graphics::Direct2D::ID2D1RenderTarget,
    d2d: &D2DContext,
    rc: UiRect,
    d: &PeripheralDevice,
    show_name: bool,
    low_def: i32,
    crit_def: i32,
    pal: &crate::native::theme::ThemePalette,
) {
    let low = d.custom_low_threshold.unwrap_or(low_def);
    let crit = d.custom_critical_threshold.unwrap_or(crit_def);
    ui_kit::draw_icon(rt, d2d, ui_kit::device_glyph(d.effective_kind()), UiRect::new(rc.x, rc.y, 16.0, rc.h - 4.0), 12.5, pal.text_primary);
    let pct_col = match d.battery_percent {
        Some(_) => pal.battery_color(d.battery_percent, d.charging_state, low, crit),
        None => RgbColor::rgb(34, 197, 94),
    };
    let val_txt = match d.battery_percent {
        Some(p) => format!("{}%{}", p, if d.charging_state == ChargingState::Charging { "⚡" } else { "" }),
        None => d.transport_badge().to_string(),
    };
    if show_name {
        ui_kit::draw_text(
            rt,
            d2d,
            d.display_name(),
            UiRect::new(rc.x + 20.0, rc.y, (rc.w - 60.0).max(20.0), rc.h - 4.0),
            11.0,
            true,
            pal.text_primary,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
            false,
        );
    }
    ui_kit::draw_bold_text(
        rt,
        d2d,
        &val_txt,
        UiRect::new(rc.x + rc.w - 40.0, rc.y, 40.0, rc.h - 4.0),
        11.5,
        pct_col,
        DWRITE_TEXT_ALIGNMENT_TRAILING,
    );
    if let Some(p) = d.battery_percent {
        ui_kit::draw_battery_bar(rt, UiRect::new(rc.x, rc.y + rc.h - 2.5, rc.w, 2.5), p, d.charging_state, low, crit, pal);
    }
}

impl Drop for DesktopWidgetWindow {
    fn drop(&mut self) {
        if !self.hwnd.0.is_null() {
            unsafe {
                let _ = DestroyWindow(self.hwnd);
            }
        }
    }
}
