use crate::coordinator::Coordinator;
use crate::native::{dwm, shell_pos, theme::RgbColor, to_wide_null};
use crate::render::d2d::{D2DContext, LayeredSurface};
use crate::render::ui_kit::{self, UiRect};
use peripheral_hub_core::protocols::DeviceNameFormatter;
use peripheral_hub_core::*;
use std::time::Instant;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;

pub struct TaskbarBarWindow {
    pub hwnd: HWND,
    surface: LayeredSurface,
    pub last_placement_summary: String,
    pub hovered: bool,
    pub is_flashing: bool,
    flash_until: Option<Instant>,
    pub width_dips: f64,
    pub height_dips: f64,
    pub left_dips: f64,
    pub top_dips: f64,
    pub scale: f64,
    pub dragging: bool,
    pub drag_did_move: bool,
    pub drag_start_px: POINT,
    pub drag_start_left: f64,
    pub drag_start_top: f64,
    pub nudge_start_offset_x: i32,
}

impl TaskbarBarWindow {
    pub fn create(wnd_proc: WNDPROC) -> Self {
        let h_inst = unsafe { GetModuleHandleW(None) }.unwrap_or_default();
        let cls = to_wide_null("PeripheralHubTaskbarBar");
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
                WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                PCWSTR(cls.as_ptr()),
                PCWSTR(cls.as_ptr()),
                WS_POPUP,
                0,
                0,
                160,
                32,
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
            last_placement_summary: String::new(),
            hovered: false,
            is_flashing: false,
            flash_until: None,
            width_dips: 140.0,
            height_dips: 32.0,
            left_dips: 0.0,
            top_dips: 0.0,
            scale: 1.0,
            dragging: false,
            drag_did_move: false,
            drag_start_px: POINT::default(),
            drag_start_left: 0.0,
            drag_start_top: 0.0,
            nudge_start_offset_x: 0,
        }
    }

    pub fn is_visible(&self) -> bool {
        !self.hwnd.0.is_null() && unsafe { IsWindowVisible(self.hwnd) }.as_bool()
    }

    pub fn effective_mode(settings: &AppSettings) -> TaskbarBarPlacementMode {
        if !settings.taskbar_bar_auto_snap && settings.taskbar_bar_placement_mode == TaskbarBarPlacementMode::OnTaskbar {
            TaskbarBarPlacementMode::FreeDrag
        } else {
            settings.taskbar_bar_placement_mode
        }
    }

    pub fn anchor_rect_dips(&self) -> ScreenRect {
        ScreenRect::new(
            self.left_dips,
            self.top_dips,
            self.left_dips + self.width_dips,
            self.top_dips + self.height_dips,
        )
    }

    pub fn flash_locate(&mut self, coord: &Coordinator, d2d: &D2DContext) {
        self.is_flashing = true;
        self.flash_until = Some(Instant::now() + std::time::Duration::from_millis(1600));
        self.sync(coord, d2d, true);
    }

    pub fn check_flash_expired(&mut self) -> bool {
        if let Some(until) = self.flash_until {
            if Instant::now() >= until {
                self.flash_until = None;
                self.is_flashing = false;
                return true;
            }
        }
        false
    }

    pub fn sync(&mut self, coord: &Coordinator, d2d: &D2DContext, force_topmost: bool) {
        if self.hwnd.0.is_null() {
            return;
        }
        let s = &coord.settings;
        if !s.taskbar_bar_enabled {
            self.last_placement_summary = "Disabled".into();
            if self.is_visible() {
                unsafe {
                    let _ = ShowWindow(self.hwnd, SW_HIDE);
                }
            }
            return;
        }
        if shell_pos::is_fullscreen_foreground_app() {
            self.last_placement_summary = "Hidden (Fullscreen)".into();
            if self.is_visible() {
                unsafe {
                    let _ = ShowWindow(self.hwnd, SW_HIDE);
                }
            }
            return;
        }

        let mode = Self::effective_mode(s);
        let dark_text = match s.tray_contrast_mode {
            TrayContrastMode::DarkText => true,
            TrayContrastMode::LightText => false,
            TrayContrastMode::Auto => coord.palette.is_system_tray_light,
        };

        let max_dev = s.taskbar_bar_max_devices.clamp(1, 5) as usize;
        let connected: Vec<&PeripheralDevice> = coord
            .devices
            .iter()
            .filter(|d| d.is_connected && !d.is_hidden)
            .collect();
        let with_bat: Vec<&PeripheralDevice> = connected.iter().copied().filter(|d| d.battery_percent.is_some()).collect();
        let mut display: Vec<&PeripheralDevice> = with_bat.clone();
        if s.taskbar_bar_show_connected_without_battery
            && (!s.taskbar_bar_hide_no_battery_when_battery_present || with_bat.is_empty())
        {
            for d in connected {
                if d.battery_percent.is_none() {
                    display.push(d);
                }
            }
        }
        display.truncate(max_dev);

        let mut disp_mode = s.taskbar_bar_display_mode;
        if !s.taskbar_bar_show_device_name && disp_mode == TaskbarBarDisplayMode::CompactNameAndPercent {
            disp_mode = TaskbarBarDisplayMode::IconAndPercent;
        }

        let max_chars = if display.len() == 1 { 10 } else { 7 };

        // Measure dynamic width in DIPs
        let mut chip_widths = Vec::new();
        let mut total_w = 20.0f32; // padding 10 left + 10 right
        if display.is_empty() {
            let paired_count = coord.devices.iter().filter(|d| !d.is_hidden && d.is_paired).count();
            let txt = if paired_count > 0 {
                if coord.is_vi { format!("0/{} thiết bị", paired_count) } else { format!("0/{} devices", paired_count) }
            } else if coord.is_vi {
                "Chưa có thiết bị".into()
            } else {
                "No devices".into()
            };
            total_w += 20.0 + d2d.measure_text_width(&txt, 12.0, 600);
        } else {
            for (i, d) in display.iter().enumerate() {
                if i > 0 {
                    total_w += 15.0; // divider spacing
                }
                let mut cw = 0.0f32;
                match disp_mode {
                    TaskbarBarDisplayMode::IconOnlyBar => {
                        cw = 24.0;
                    }
                    TaskbarBarDisplayMode::IconAndPercent => {
                        cw += 18.0;
                        let val_txt = match d.battery_percent {
                            Some(p) => format!("{}%{}", p, if d.charging_state == ChargingState::Charging { "⚡" } else { "" }),
                            None => format!("• {}", d.transport_badge()),
                        };
                        cw += d2d.measure_text_width(&val_txt, 12.0, 700) + 2.0;
                    }
                    TaskbarBarDisplayMode::CompactNameAndPercent => {
                        cw += 18.0;
                        if s.taskbar_bar_show_device_name {
                            let short = DeviceNameFormatter::format_compact_taskbar_name(d.display_name(), d.effective_kind(), max_chars);
                            cw += d2d.measure_text_width(&short, 11.5, 600) + 5.0;
                        }
                        let val_txt = match d.battery_percent {
                            Some(p) => format!("{}%{}", p, if d.charging_state == ChargingState::Charging { "⚡" } else { "" }),
                            None => format!("• {}", d.transport_badge()),
                        };
                        cw += d2d.measure_text_width(&val_txt, 12.0, 700) + 2.0;
                    }
                }
                chip_widths.push(cw);
                total_w += cw;
            }
        }

        self.width_dips = (total_w.ceil() as f64).max(58.0);
        self.height_dips = 32.0;

        let info = shell_pos::get_taskbar_bar_placement_info(
            self.width_dips,
            self.height_dips,
            mode,
            s.taskbar_bar_offset_x,
            s.taskbar_bar_custom_left,
            s.taskbar_bar_custom_top,
            self.hwnd,
        );
        self.scale = info.scale;

        if info.taskbar_auto_hidden && mode == TaskbarBarPlacementMode::OnTaskbar {
            self.last_placement_summary = "Hidden (Auto-Hide)".into();
            if self.is_visible() {
                unsafe {
                    let _ = ShowWindow(self.hwnd, SW_HIDE);
                }
            }
            return;
        }

        if !self.dragging {
            self.left_dips = info.top_left.x;
            self.top_dips = info.top_left.y;
        }

        let x_px = (self.left_dips * self.scale).round() as i32;
        let y_px = (self.top_dips * self.scale).round() as i32;
        let w_px = (self.width_dips * self.scale).round().max(58.0) as i32;
        let h_px = (self.height_dips * self.scale).round().max(24.0) as i32;

        let text_col = if dark_text { RgbColor::rgb(20, 20, 24) } else { RgbColor::rgb(255, 255, 255) };
        let subtle_col = if dark_text { RgbColor::rgba(20, 20, 24, 210) } else { RgbColor::rgba(255, 255, 255, 228) };
        let div_col = if dark_text { RgbColor::rgba(0, 0, 0, 46) } else { RgbColor::rgba(255, 255, 255, 56) };
        let track_col = if dark_text { RgbColor::rgba(0, 0, 0, 38) } else { RgbColor::rgba(255, 255, 255, 52) };
        let bg_col = if s.taskbar_bar_transparent_bg {
            let a = if self.hovered { if dark_text { 185 } else { 190 } } else if dark_text { 135 } else { 145 };
            if dark_text { RgbColor::rgba(246, 246, 248, a) } else { RgbColor::rgba(32, 32, 36, a) }
        } else {
            coord.palette.widget_surface
        };
        let border_col = if self.is_flashing {
            coord.palette.accent
        } else if s.taskbar_bar_transparent_bg {
            let a = if self.hovered { 110 } else { 64 };
            if dark_text { RgbColor::rgba(0, 0, 0, a) } else { RgbColor::rgba(255, 255, 255, a) }
        } else {
            coord.palette.card_border
        };
        let border_w = if self.is_flashing { 2.0 } else { 1.0 };

        let is_vi = coord.is_vi;
        let paired_count = coord.devices.iter().filter(|d| !d.is_hidden && d.is_paired).count();
        let show_mini = s.taskbar_bar_show_mini_bar || disp_mode == TaskbarBarDisplayMode::IconOnlyBar;
        let show_name = s.taskbar_bar_show_device_name;
        let low_def = s.low_battery_threshold;
        let crit_def = s.critical_battery_threshold;
        let pal = coord.palette;

        self.surface.render_and_present(d2d, self.hwnd, x_px, y_px, w_px, h_px, self.scale, 255, |rt, w, h| {
            let base: &windows::Win32::Graphics::Direct2D::ID2D1RenderTarget = rt;
            let pill = UiRect::new(1.0, 1.0, w - 2.0, h - 2.0);
            ui_kit::fill_round_rect(base, pill, 7.0, bg_col);
            ui_kit::draw_round_rect(base, pill, 7.0, border_col, border_w);

            if display.is_empty() {
                ui_kit::draw_icon(base, d2d, "\u{E83F}", UiRect::new(8.0, 0.0, 18.0, h), 13.0, text_col);
                let txt = if paired_count > 0 {
                    if is_vi { format!("0/{} thiết bị", paired_count) } else { format!("0/{} devices", paired_count) }
                } else if is_vi {
                    "Chưa có thiết bị".into()
                } else {
                    "No devices".into()
                };
                ui_kit::draw_text(
                    base,
                    d2d,
                    &txt,
                    UiRect::new(28.0, 0.0, w - 34.0, h),
                    12.0,
                    true,
                    subtle_col,
                    DWRITE_TEXT_ALIGNMENT_LEADING,
                    DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
                    false,
                );
                return;
            }

            let mut cx = 10.0f32;
            for (i, d) in display.iter().enumerate() {
                if i > 0 {
                    ui_kit::fill_round_rect(base, UiRect::new(cx + 7.0, (h - 14.0) * 0.5, 1.0, 14.0), 0.5, div_col);
                    cx += 15.0;
                }
                let cw = chip_widths[i];
                let low = d.custom_low_threshold.unwrap_or(low_def);
                let crit = d.custom_critical_threshold.unwrap_or(crit_def);
                let status_col = match d.battery_percent {
                    Some(p) => {
                        if matches!(d.charging_state, ChargingState::Charging | ChargingState::Full) {
                            RgbColor::rgb(96, 205, 255)
                        } else if p <= crit {
                            RgbColor::rgb(255, 110, 120)
                        } else if p <= low {
                            RgbColor::rgb(252, 210, 40)
                        } else if dark_text {
                            RgbColor::rgb(16, 124, 16)
                        } else {
                            RgbColor::rgb(108, 203, 95)
                        }
                    }
                    None => RgbColor::rgb(34, 197, 94),
                };

                let row_y = if show_mini && d.battery_percent.is_some() { 2.0 } else { 0.0 };
                let row_h = if show_mini && d.battery_percent.is_some() { h - 8.0 } else { h };

                match disp_mode {
                    TaskbarBarDisplayMode::IconOnlyBar => {
                        ui_kit::draw_icon(base, d2d, ui_kit::device_glyph(d.effective_kind()), UiRect::new(cx, row_y, cw, row_h), 13.0, text_col);
                    }
                    _ => {
                        let mut tx = cx;
                        ui_kit::draw_icon(base, d2d, ui_kit::device_glyph(d.effective_kind()), UiRect::new(tx, row_y, 15.0, row_h), 12.5, text_col);
                        tx += 18.0;
                        if disp_mode == TaskbarBarDisplayMode::CompactNameAndPercent && show_name {
                            let short = DeviceNameFormatter::format_compact_taskbar_name(d.display_name(), d.effective_kind(), max_chars);
                            let nw = d2d.measure_text_width(&short, 11.5, 600);
                            ui_kit::draw_text(
                                base,
                                d2d,
                                &short,
                                UiRect::new(tx, row_y, nw + 2.0, row_h),
                                11.5,
                                true,
                                text_col,
                                DWRITE_TEXT_ALIGNMENT_LEADING,
                                DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
                                false,
                            );
                            tx += nw + 5.0;
                        }
                        match d.battery_percent {
                            Some(p) => {
                                let txt = format!("{}%{}", p, if d.charging_state == ChargingState::Charging { "⚡" } else { "" });
                                ui_kit::draw_bold_text(
                                    base,
                                    d2d,
                                    &txt,
                                    UiRect::new(tx, row_y, (cx + cw - tx).max(20.0), row_h),
                                    12.0,
                                    status_col,
                                    DWRITE_TEXT_ALIGNMENT_LEADING,
                                );
                            }
                            None => {
                                ui_kit::fill_round_rect(base, UiRect::new(tx, row_y + (row_h - 6.0) * 0.5, 6.0, 6.0), 3.0, status_col);
                                ui_kit::draw_text(
                                    base,
                                    d2d,
                                    d.transport_badge(),
                                    UiRect::new(tx + 9.0, row_y, (cx + cw - tx - 9.0).max(16.0), row_h),
                                    10.5,
                                    true,
                                    subtle_col,
                                    DWRITE_TEXT_ALIGNMENT_LEADING,
                                    DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
                                    false,
                                );
                            }
                        }
                    }
                }

                if show_mini {
                    if let Some(p) = d.battery_percent {
                        let bh = if disp_mode == TaskbarBarDisplayMode::IconOnlyBar { 3.0 } else { 2.5 };
                        let by = h - 6.5;
                        ui_kit::fill_round_rect(base, UiRect::new(cx, by, cw, bh), 1.25, track_col);
                        let fw = (cw * p.clamp(4, 100) as f32 / 100.0).max(3.0);
                        ui_kit::fill_round_rect(base, UiRect::new(cx, by, fw, bh), 1.25, status_col);
                    }
                }
                cx += cw;
            }
            let _ = pal;
        });

        if !self.is_visible() {
            unsafe {
                let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
            }
        }
        dwm::force_topmost_over_taskbar(self.hwnd, force_topmost);

        self.last_placement_summary = format!(
            "Mode={:?} · Pos=({:.0},{:.0}) · W={:.0} · Obstacles={} · ShellTray={}",
            mode,
            self.left_dips,
            self.top_dips,
            self.width_dips,
            info.occupied_count,
            if info.shell_tray_visible { "Visible" } else { "Hidden/Custom" }
        );
    }

    pub fn hide(&self) {
        if self.is_visible() {
            unsafe {
                let _ = ShowWindow(self.hwnd, SW_HIDE);
            }
        }
    }
}

impl Drop for TaskbarBarWindow {
    fn drop(&mut self) {
        if !self.hwnd.0.is_null() {
            unsafe {
                let _ = DestroyWindow(self.hwnd);
            }
        }
    }
}
