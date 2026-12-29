use crate::native::theme::RgbColor;
use crate::native::to_wide_null;
use crate::native::tray::TrayIconNative;
use crate::render::d2d::D2DContext;
use peripheral_hub_core::{ChargingState, PeripheralDevice, TrayContrastMode, TrayIconStyle};
use windows::core::PCWSTR;
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_FIGURE_BEGIN_HOLLOW, D2D1_FIGURE_END_OPEN,
    D2D1_PIXEL_FORMAT, D2D_POINT_2F, D2D_RECT_F,
};
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::WindowsAndMessaging::{CreateIconIndirect, DestroyIcon, HICON, ICONINFO};

#[derive(PartialEq, Eq)]
struct IconCacheKey {
    percent: Option<i32>,
    charging: bool,
    style: TrayIconStyle,
    dark_fg: bool,
    low: i32,
    crit: i32,
    tooltip: String,
}

pub struct TrayIconService {
    current_hicon: HICON,
    last_key: Option<IconCacheKey>,
}

impl Default for TrayIconService {
    fn default() -> Self {
        Self::new()
    }
}

impl TrayIconService {
    pub fn new() -> Self {
        Self {
            current_hicon: HICON::default(),
            last_key: None,
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn update_tray(
        &mut self,
        native: &mut TrayIconNative,
        d2d: &D2DContext,
        target: Option<&PeripheralDevice>,
        all_connected: &[&PeripheralDevice],
        style: TrayIconStyle,
        contrast: TrayContrastMode,
        system_tray_is_light: bool,
        low_threshold: i32,
        crit_threshold: i32,
        vi: bool,
    ) {
        let dark_fg = match contrast {
            TrayContrastMode::DarkText => true,
            TrayContrastMode::LightText => false,
            TrayContrastMode::Auto => system_tray_is_light,
        };
        let percent = target.and_then(|d| d.battery_percent);
        let charging = target
            .map(|d| matches!(d.charging_state, ChargingState::Charging | ChargingState::Full))
            .unwrap_or(false);
        let tooltip = build_tooltip(target, all_connected, vi);

        let key = IconCacheKey {
            percent,
            charging,
            style,
            dark_fg,
            low: low_threshold,
            crit: crit_threshold,
            tooltip: tooltip.clone(),
        };
        if !self.current_hicon.0.is_null() && self.last_key.as_ref() == Some(&key) {
            return;
        }
        self.last_key = Some(key);

        let new_icon = render_icon_handle(d2d, percent, charging, style, dark_fg, low_threshold, crit_threshold);
        if new_icon.0.is_null() {
            return;
        }
        let old = self.current_hicon;
        self.current_hicon = new_icon;
        native.set_icon(new_icon, &tooltip);

        if !old.0.is_null() {
            unsafe {
                let _ = DestroyIcon(old);
            }
        }
    }
}

impl Drop for TrayIconService {
    fn drop(&mut self) {
        if !self.current_hicon.0.is_null() {
            unsafe {
                let _ = DestroyIcon(self.current_hicon);
            }
            self.current_hicon = HICON::default();
        }
    }
}

fn build_tooltip(target: Option<&PeripheralDevice>, connected: &[&PeripheralDevice], vi: bool) -> String {
    if connected.is_empty() {
        return if vi {
            "Peripheral Hub — Chưa có thiết bị đang kết nối".into()
        } else {
            "Peripheral Hub — No active battery devices".into()
        };
    }

    if connected.len() == 1 {
        if let Some(t) = target {
            let pct_str = match t.battery_percent {
                Some(p) => format!("{}%", p),
                None => if vi { "Đang kết nối".into() } else { "Online".into() },
            };
            let chg = if t.charging_state == ChargingState::Charging { " ⚡" } else { "" };
            let tip = format!("{}: {}{}", t.display_name(), pct_str, chg);
            return tip.chars().take(125).collect();
        }
    }

    let parts: Vec<String> = connected
        .iter()
        .filter(|d| d.battery_percent.is_some())
        .take(4)
        .map(|d| {
            let chg = if d.charging_state == ChargingState::Charging { "⚡" } else { "" };
            format!("{} {}%{}", short_name(d.display_name()), d.battery_percent.unwrap(), chg)
        })
        .collect();

    let joined = if parts.is_empty() {
        if vi {
            format!("Peripheral Hub ({} đang kết nối)", connected.len())
        } else {
            format!("Peripheral Hub ({} connected)", connected.len())
        }
    } else {
        parts.join(" · ")
    };

    joined.chars().take(125).collect()
}

fn short_name(name: &str) -> String {
    let words: Vec<&str> = name.split_whitespace().collect();
    if words.len() <= 2 {
        name.to_string()
    } else {
        format!("{} {}", words[0], words[1])
    }
}

fn render_icon_handle(
    d2d: &D2DContext,
    percent: Option<i32>,
    is_charging: bool,
    style: TrayIconStyle,
    dark_fg: bool,
    low_thresh: i32,
    crit_thresh: i32,
) -> HICON {
    const SIZE: i32 = 32;

    unsafe {
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: SIZE,
                biHeight: -SIZE,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };

        let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
        let Ok(h_color_bmp) = CreateDIBSection(None, &bmi, DIB_RGB_COLORS, &mut bits, None, 0) else {
            return HICON::default();
        };
        if h_color_bmp.0.is_null() || bits.is_null() {
            return HICON::default();
        }
        std::ptr::write_bytes(bits, 0, (SIZE * SIZE * 4) as usize);

        let hdc = CreateCompatibleDC(None);
        let old_bmp = SelectObject(hdc, h_color_bmp);

        let props = D2D1_RENDER_TARGET_PROPERTIES {
            r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0,
            dpiY: 96.0,
            ..Default::default()
        };

        if let Ok(rt) = d2d.d2d_factory.CreateDCRenderTarget(&props) {
            let bind_rc = RECT {
                left: 0,
                top: 0,
                right: SIZE,
                bottom: SIZE,
            };
            if rt.BindDC(hdc, &bind_rc).is_ok() {
                let fg = if dark_fg {
                    RgbColor::rgb(24, 24, 28)
                } else {
                    RgbColor::rgb(255, 255, 255)
                };
                let status = match percent {
                    None => RgbColor::rgb(140, 145, 155),
                    Some(_) if is_charging => RgbColor::rgb(40, 175, 255),
                    Some(p) if p <= crit_thresh => RgbColor::rgb(255, 76, 88),
                    Some(p) if p <= low_thresh => RgbColor::rgb(255, 185, 0),
                    _ => RgbColor::rgb(76, 217, 100),
                };

                rt.BeginDraw();
                rt.Clear(Some(&RgbColor::rgba(0, 0, 0, 0).to_d2d()));

                if let (Ok(fg_b), Ok(st_b), Ok(tr_b)) = (
                    rt.CreateSolidColorBrush(&fg.to_d2d(), None),
                    rt.CreateSolidColorBrush(&status.to_d2d(), None),
                    rt.CreateSolidColorBrush(&fg.with_alpha(0.26).to_d2d(), None),
                ) {
                    match style {
                        TrayIconStyle::NumericPercent => {
                            let text = match percent {
                                Some(100) => "100".to_string(),
                                Some(p) => p.to_string(),
                                None => "--".to_string(),
                            };
                            let font_size = if text.len() >= 3 { 15.5 } else { 20.5 };
                            draw_centered_text(d2d, &rt, &text, font_size, &fg_b, 0.0, -2.0, 32.0, 28.0);

                            let track_rc = D2D1_ROUNDED_RECT {
                                rect: D2D_RECT_F { left: 3.0, top: 26.5, right: 29.0, bottom: 30.0 },
                                radiusX: 1.75,
                                radiusY: 1.75,
                            };
                            rt.FillRoundedRectangle(&track_rc, &tr_b);
                            let fill_w = match percent {
                                Some(p) => (26.0 * p.clamp(0, 100) as f32 / 100.0).max(3.5),
                                None => 8.0,
                            };
                            let fill_rc = D2D1_ROUNDED_RECT {
                                rect: D2D_RECT_F { left: 3.0, top: 26.5, right: 3.0 + fill_w, bottom: 30.0 },
                                radiusX: 1.75,
                                radiusY: 1.75,
                            };
                            rt.FillRoundedRectangle(&fill_rc, &st_b);
                        }
                        TrayIconStyle::BatteryGauge => {
                            let body = D2D1_ROUNDED_RECT {
                                rect: D2D_RECT_F { left: 3.0, top: 8.0, right: 26.0, bottom: 24.0 },
                                radiusX: 3.0,
                                radiusY: 3.0,
                            };
                            rt.DrawRoundedRectangle(&body, &fg_b, 2.2, None);
                            let nub = D2D1_ROUNDED_RECT {
                                rect: D2D_RECT_F { left: 27.0, top: 12.5, right: 29.5, bottom: 19.5 },
                                radiusX: 1.0,
                                radiusY: 1.0,
                            };
                            rt.FillRoundedRectangle(&nub, &fg_b);
                            let ratio = percent.map(|p| p.clamp(0, 100) as f32 / 100.0).unwrap_or(0.4);
                            let fill_w = (17.5 * ratio).max(2.5);
                            let fill = D2D1_ROUNDED_RECT {
                                rect: D2D_RECT_F { left: 5.8, top: 10.8, right: 5.8 + fill_w, bottom: 21.2 },
                                radiusX: 1.5,
                                radiusY: 1.5,
                            };
                            rt.FillRoundedRectangle(&fill, &st_b);
                        }
                        TrayIconStyle::RingGauge => {
                            let center = D2D_POINT_2F { x: 16.0, y: 16.0 };
                            let el = D2D1_ELLIPSE {
                                point: center,
                                radiusX: 11.5,
                                radiusY: 11.5,
                            };
                            rt.DrawEllipse(&el, &tr_b, 3.8, None);

                            let ratio = percent.map(|p| p.clamp(0, 100) as f32 / 100.0).unwrap_or(0.0);
                            if ratio > 0.01 {
                                draw_ring_arc(&d2d.d2d_factory, &rt, center, 11.5, ratio, &st_b, 3.8);
                            }

                            let text = percent.map(|p| p.to_string()).unwrap_or_else(|| "?".into());
                            let fs = if text.len() >= 3 { 9.5 } else { 11.5 };
                            draw_centered_text(d2d, &rt, &text, fs, &fg_b, 0.0, 0.0, 32.0, 32.0);
                        }
                    }

                    if is_charging && style != TrayIconStyle::BatteryGauge {
                        if let Ok(ch_b) = rt.CreateSolidColorBrush(&RgbColor::rgb(40, 175, 255).to_d2d(), None) {
                            let dot = D2D1_ELLIPSE {
                                point: D2D_POINT_2F { x: 26.5, y: 5.5 },
                                radiusX: 3.5,
                                radiusY: 3.5,
                            };
                            rt.FillEllipse(&dot, &ch_b);
                            rt.DrawEllipse(&dot, &fg_b, 1.0, None);
                        }
                    }
                }

                let _ = rt.EndDraw(None, None);
            }
        }

        SelectObject(hdc, old_bmp);
        let _ = DeleteDC(hdc);

        let h_mask = CreateBitmap(SIZE, SIZE, 1, 1, None);
        let info = ICONINFO {
            fIcon: true.into(),
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: h_mask,
            hbmColor: h_color_bmp,
        };
        let h_icon = CreateIconIndirect(&info).unwrap_or_default();
        let _ = DeleteObject(h_color_bmp);
        if !h_mask.0.is_null() {
            let _ = DeleteObject(h_mask);
        }
        h_icon
    }
}

unsafe fn draw_centered_text(
    d2d: &D2DContext,
    rt: &ID2D1DCRenderTarget,
    text: &str,
    size: f32,
    brush: &ID2D1SolidColorBrush,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
) {
    let font_name = to_wide_null("Segoe UI");
    let locale = to_wide_null("en-US");
    let Ok(fmt) = d2d.dwrite_factory.CreateTextFormat(
        PCWSTR(font_name.as_ptr()),
        None,
        DWRITE_FONT_WEIGHT_BOLD,
        DWRITE_FONT_STYLE_NORMAL,
        DWRITE_FONT_STRETCH_NORMAL,
        size,
        PCWSTR(locale.as_ptr()),
    ) else {
        return;
    };
    let _ = fmt.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER);
    let _ = fmt.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
    let wide: Vec<u16> = text.encode_utf16().collect();
    let rc = D2D_RECT_F {
        left: x,
        top: y,
        right: x + w,
        bottom: y + h,
    };
    rt.DrawText(&wide, &fmt, &rc, brush, D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL);
}

unsafe fn draw_ring_arc(
    factory: &ID2D1Factory1,
    rt: &ID2D1DCRenderTarget,
    center: D2D_POINT_2F,
    radius: f32,
    ratio: f32,
    brush: &ID2D1SolidColorBrush,
    stroke: f32,
) {
    let Ok(path) = factory.CreatePathGeometry() else {
        return;
    };
    let Ok(sink) = path.Open() else {
        return;
    };
    let start_deg = -90.0f32;
    let end_deg = start_deg + ratio.clamp(0.0, 0.998) * 359.5;
    let sr = start_deg.to_radians();
    let er = end_deg.to_radians();
    let start_pt = D2D_POINT_2F {
        x: center.x + radius * sr.cos(),
        y: center.y + radius * sr.sin(),
    };
    let end_pt = D2D_POINT_2F {
        x: center.x + radius * er.cos(),
        y: center.y + radius * er.sin(),
    };
    sink.BeginFigure(start_pt, D2D1_FIGURE_BEGIN_HOLLOW);
    sink.AddArc(&D2D1_ARC_SEGMENT {
        point: end_pt,
        size: windows::Win32::Graphics::Direct2D::Common::D2D_SIZE_F {
            width: radius,
            height: radius,
        },
        rotationAngle: 0.0,
        sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
        arcSize: if (end_deg - start_deg) > 180.0 {
            D2D1_ARC_SIZE_LARGE
        } else {
            D2D1_ARC_SIZE_SMALL
        },
    });
    sink.EndFigure(D2D1_FIGURE_END_OPEN);
    let _ = sink.Close();

    let props = D2D1_STROKE_STYLE_PROPERTIES {
        startCap: D2D1_CAP_STYLE_ROUND,
        endCap: D2D1_CAP_STYLE_ROUND,
        ..Default::default()
    };
    let style = ID2D1Factory::CreateStrokeStyle(factory, &props, None).ok();
    rt.DrawGeometry(&path, brush, stroke, style.as_ref());
}
