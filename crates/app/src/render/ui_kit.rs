use crate::native::theme::{RgbColor, ThemePalette};
use crate::render::d2d::D2DContext;
use chrono::{DateTime, Local};
use peripheral_hub_core::{BatteryReading, ChargingState, DeviceKind};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_BEZIER_SEGMENT, D2D1_COLOR_F, D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_END_CLOSED,
    D2D1_GRADIENT_STOP, D2D_POINT_2F, D2D_RECT_F,
};
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;

#[derive(Debug, Clone, Copy)]
pub struct UiRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl UiRect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    pub fn contains(self, px: f32, py: f32) -> bool {
        px >= self.x && px <= self.x + self.w && py >= self.y && py <= self.y + self.h
    }

    pub fn to_d2d(self) -> D2D_RECT_F {
        D2D_RECT_F {
            left: self.x,
            top: self.y,
            right: self.x + self.w,
            bottom: self.y + self.h,
        }
    }
}

pub fn device_glyph(kind: DeviceKind) -> &'static str {
    match kind {
        DeviceKind::Mouse => "\u{E962}",
        DeviceKind::Keyboard => "\u{E765}",
        DeviceKind::Headset => "\u{E7F6}",
        DeviceKind::Earbuds => "\u{ED37}",
        DeviceKind::Gamepad => "\u{E7FC}",
        DeviceKind::Stylus => "\u{EDC6}",
        DeviceKind::Speaker => "\u{E7F5}",
        DeviceKind::Phone => "\u{E8EA}",
        DeviceKind::Generic => "\u{E702}",
    }
}

pub fn brush(rt: &ID2D1RenderTarget, c: RgbColor) -> Option<ID2D1SolidColorBrush> {
    unsafe { rt.CreateSolidColorBrush(&c.to_d2d(), None).ok() }
}

pub fn fill_round_rect(rt: &ID2D1RenderTarget, rc: UiRect, radius: f32, c: RgbColor) {
    if let Some(b) = brush(rt, c) {
        let rr = D2D1_ROUNDED_RECT {
            rect: rc.to_d2d(),
            radiusX: radius,
            radiusY: radius,
        };
        unsafe { rt.FillRoundedRectangle(&rr, &b) };
    }
}

pub fn draw_round_rect(rt: &ID2D1RenderTarget, rc: UiRect, radius: f32, c: RgbColor, stroke: f32) {
    if let Some(b) = brush(rt, c) {
        let rr = D2D1_ROUNDED_RECT {
            rect: rc.to_d2d(),
            radiusX: radius,
            radiusY: radius,
        };
        unsafe { rt.DrawRoundedRectangle(&rr, &b, stroke, None) };
    }
}

pub fn draw_card(rt: &ID2D1RenderTarget, rc: UiRect, radius: f32, pal: &ThemePalette, hovered: bool) {
    fill_round_rect(rt, rc, radius, if hovered { pal.card_surface_hover } else { pal.card_surface });
    draw_round_rect(rt, rc, radius, pal.card_border, 1.0);
}

#[allow(clippy::too_many_arguments)]
pub fn draw_text(
    rt: &ID2D1RenderTarget,
    d2d: &D2DContext,
    text: &str,
    rc: UiRect,
    size: f32,
    bold: bool,
    color: RgbColor,
    align: DWRITE_TEXT_ALIGNMENT,
    para: DWRITE_PARAGRAPH_ALIGNMENT,
    wrap: bool,
) {
    if let (Some(fmt), Some(b)) = (d2d.text_format(size, bold, align, para, wrap), brush(rt, color)) {
        let wide: Vec<u16> = text.encode_utf16().collect();
        unsafe {
            rt.DrawText(&wide, &fmt, &rc.to_d2d(), &b, D2D1_DRAW_TEXT_OPTIONS_CLIP, DWRITE_MEASURING_MODE_NATURAL);
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub fn draw_bold_text(
    rt: &ID2D1RenderTarget,
    d2d: &D2DContext,
    text: &str,
    rc: UiRect,
    size: f32,
    color: RgbColor,
    align: DWRITE_TEXT_ALIGNMENT,
) {
    if let (Some(fmt), Some(b)) = (d2d.bold_format(size, align), brush(rt, color)) {
        let wide: Vec<u16> = text.encode_utf16().collect();
        unsafe {
            rt.DrawText(&wide, &fmt, &rc.to_d2d(), &b, D2D1_DRAW_TEXT_OPTIONS_CLIP, DWRITE_MEASURING_MODE_NATURAL);
        }
    }
}

pub fn draw_icon(rt: &ID2D1RenderTarget, d2d: &D2DContext, glyph: &str, rc: UiRect, size: f32, color: RgbColor) {
    if let (Some(fmt), Some(b)) = (d2d.icon_format(size), brush(rt, color)) {
        let wide: Vec<u16> = glyph.encode_utf16().collect();
        unsafe {
            rt.DrawText(&wide, &fmt, &rc.to_d2d(), &b, D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL);
        }
    }
}

pub fn draw_device_badge(
    rt: &ID2D1RenderTarget,
    d2d: &D2DContext,
    x: f32,
    y: f32,
    size: f32,
    kind: DeviceKind,
    connected: bool,
    pal: &ThemePalette,
) {
    let rc = UiRect::new(x, y, size, size);
    let bg = if connected {
        pal.accent.with_alpha(if pal.is_dark { 0.22 } else { 0.14 })
    } else {
        pal.badge_neutral
    };
    fill_round_rect(rt, rc, 8.0, bg);
    let fg = if connected { pal.accent } else { pal.text_tertiary };
    draw_icon(rt, d2d, device_glyph(kind), rc, size * 0.48, fg);
}

#[allow(clippy::too_many_arguments)]
pub fn draw_battery_bar(
    rt: &ID2D1RenderTarget,
    rc: UiRect,
    percent: i32,
    state: ChargingState,
    low: i32,
    crit: i32,
    pal: &ThemePalette,
) {
    let r = (rc.h * 0.5).max(1.0);
    fill_round_rect(rt, rc, r, pal.progress_track);
    let frac = (percent.clamp(3, 100) as f32) / 100.0;
    let fill_w = (rc.w * frac).max(rc.h);
    let color = pal.battery_color(Some(percent), state, low, crit);
    fill_round_rect(rt, UiRect::new(rc.x, rc.y, fill_w, rc.h), r, color);
}

#[allow(clippy::too_many_arguments)]
pub fn draw_button(
    rt: &ID2D1RenderTarget,
    d2d: &D2DContext,
    rc: UiRect,
    label: &str,
    pal: &ThemePalette,
    accent: bool,
    hovered: bool,
) {
    let (bg, fg, border) = if accent {
        let a = if hovered {
            RgbColor {
                r: (pal.accent.r * 1.1).min(1.0),
                g: (pal.accent.g * 1.1).min(1.0),
                b: (pal.accent.b * 1.1).min(1.0),
                a: 1.0,
            }
        } else {
            pal.accent
        };
        (a, pal.on_accent, a)
    } else {
        (
            if hovered { pal.control_hover } else { pal.control_subtle },
            pal.text_primary,
            pal.control_border,
        )
    };
    fill_round_rect(rt, rc, 6.0, bg);
    draw_round_rect(rt, rc, 6.0, border, 1.0);
    draw_text(
        rt,
        d2d,
        label,
        rc,
        12.0,
        accent,
        fg,
        DWRITE_TEXT_ALIGNMENT_CENTER,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        false,
    );
}

pub fn draw_icon_button(
    rt: &ID2D1RenderTarget,
    d2d: &D2DContext,
    rc: UiRect,
    glyph: &str,
    pal: &ThemePalette,
    hovered: bool,
) {
    if hovered {
        fill_round_rect(rt, rc, 6.0, pal.control_hover);
    }
    draw_icon(rt, d2d, glyph, rc, 13.0, pal.text_primary);
}

pub fn draw_toggle_switch(rt: &ID2D1RenderTarget, rc: UiRect, on: bool, pal: &ThemePalette) {
    let pill = UiRect::new(rc.x, rc.y + (rc.h - 20.0) * 0.5, 40.0, 20.0);
    if on {
        fill_round_rect(rt, pill, 10.0, pal.accent);
        let knob_x = pill.x + pill.w - 10.0;
        let knob_y = pill.y + 10.0;
        if let Some(b) = brush(rt, pal.on_accent) {
            unsafe {
                rt.FillEllipse(
                    &D2D1_ELLIPSE {
                        point: D2D_POINT_2F { x: knob_x, y: knob_y },
                        radiusX: 6.5,
                        radiusY: 6.5,
                    },
                    &b,
                );
            }
        }
    } else {
        fill_round_rect(rt, pill, 10.0, pal.control_subtle);
        draw_round_rect(rt, pill, 10.0, pal.text_tertiary, 1.2);
        let knob_x = pill.x + 10.0;
        let knob_y = pill.y + 10.0;
        if let Some(b) = brush(rt, pal.text_secondary) {
            unsafe {
                rt.FillEllipse(
                    &D2D1_ELLIPSE {
                        point: D2D_POINT_2F { x: knob_x, y: knob_y },
                        radiusX: 6.0,
                        radiusY: 6.0,
                    },
                    &b,
                );
            }
        }
    }
}

pub fn draw_slider(rt: &ID2D1RenderTarget, rc: UiRect, value: f32, min_v: f32, max_v: f32, pal: &ThemePalette) {
    let frac = ((value - min_v) / (max_v - min_v).max(0.001)).clamp(0.0, 1.0);
    let track_y = rc.y + rc.h * 0.5 - 2.0;
    let track = UiRect::new(rc.x + 8.0, track_y, (rc.w - 16.0).max(10.0), 4.0);
    fill_round_rect(rt, track, 2.0, pal.progress_track);

    let fill_w = track.w * frac;
    fill_round_rect(rt, UiRect::new(track.x, track.y, fill_w.max(2.0), track.h), 2.0, pal.accent);

    let cx = track.x + fill_w;
    let cy = track_y + 2.0;
    if let (Some(outer), Some(inner)) = (brush(rt, pal.card_surface_hover), brush(rt, pal.accent)) {
        let el_o = D2D1_ELLIPSE {
            point: D2D_POINT_2F { x: cx, y: cy },
            radiusX: 8.5,
            radiusY: 8.5,
        };
        let el_i = D2D1_ELLIPSE {
            point: D2D_POINT_2F { x: cx, y: cy },
            radiusX: 5.0,
            radiusY: 5.0,
        };
        unsafe {
            rt.FillEllipse(&el_o, &outer);
            if let Some(bd) = brush(rt, pal.control_border) {
                rt.DrawEllipse(&el_o, &bd, 1.0, None);
            }
            rt.FillEllipse(&el_i, &inner);
        }
    }
}

pub fn draw_combo_box(
    rt: &ID2D1RenderTarget,
    d2d: &D2DContext,
    rc: UiRect,
    label: &str,
    pal: &ThemePalette,
    hovered: bool,
) {
    fill_round_rect(rt, rc, 6.0, if hovered { pal.control_hover } else { pal.control_subtle });
    draw_round_rect(rt, rc, 6.0, pal.control_border, 1.0);
    draw_text(
        rt,
        d2d,
        label,
        UiRect::new(rc.x + 10.0, rc.y, (rc.w - 32.0).max(10.0), rc.h),
        12.0,
        false,
        pal.text_primary,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        false,
    );
    draw_icon(
        rt,
        d2d,
        "\u{E70D}",
        UiRect::new(rc.x + rc.w - 24.0, rc.y, 18.0, rc.h),
        10.0,
        pal.text_secondary,
    );
}

#[allow(clippy::too_many_arguments)]
pub fn draw_filter_chip(
    rt: &ID2D1RenderTarget,
    d2d: &D2DContext,
    rc: UiRect,
    label: &str,
    selected: bool,
    hovered: bool,
    pal: &ThemePalette,
) {
    let bg = if selected {
        pal.accent
    } else if hovered {
        pal.control_hover
    } else {
        pal.control_subtle
    };
    let fg = if selected { pal.on_accent } else { pal.text_primary };
    fill_round_rect(rt, rc, rc.h * 0.5, bg);
    if !selected {
        draw_round_rect(rt, rc, rc.h * 0.5, pal.control_border, 1.0);
    }
    draw_text(
        rt,
        d2d,
        label,
        rc,
        12.0,
        selected,
        fg,
        DWRITE_TEXT_ALIGNMENT_CENTER,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        false,
    );
}

pub fn draw_history_chart(
    rt: &ID2D1RenderTarget,
    d2d: &D2DContext,
    rc: UiRect,
    readings: &[BatteryReading],
    low_threshold: i32,
    empty_text: &str,
    hover_pt: Option<(f32, f32)>,
    pal: &ThemePalette,
) {
    draw_card(rt, rc, 8.0, pal, false);
    if readings.is_empty() {
        draw_text(
            rt,
            d2d,
            empty_text,
            rc,
            12.5,
            false,
            pal.text_tertiary,
            DWRITE_TEXT_ALIGNMENT_CENTER,
            DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
            true,
        );
        return;
    }

    let pad_l = 42.0;
    let pad_r = 16.0;
    let pad_t = 22.0;
    let pad_b = 28.0;
    let plot_x = rc.x + pad_l;
    let plot_y = rc.y + pad_t;
    let plot_w = (rc.w - pad_l - pad_r).max(10.0);
    let plot_h = (rc.h - pad_t - pad_b).max(10.0);

    // Horizontal grid + Y labels
    for lvl in [0, 25, 50, 75, 100] {
        let y = plot_y + plot_h * (1.0 - lvl as f32 / 100.0);
        if let Some(gb) = brush(rt, pal.divider) {
            unsafe {
                rt.DrawLine(
                    D2D_POINT_2F { x: plot_x, y },
                    D2D_POINT_2F { x: plot_x + plot_w, y },
                    &gb,
                    1.0,
                    None,
                );
            }
        }
        draw_text(
            rt,
            d2d,
            &format!("{}%", lvl),
            UiRect::new(rc.x + 4.0, y - 8.0, 34.0, 16.0),
            10.0,
            false,
            pal.text_tertiary,
            DWRITE_TEXT_ALIGNMENT_TRAILING,
            DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
            false,
        );
    }

    // Dashed low-threshold guide
    let low_y = plot_y + plot_h * (1.0 - low_threshold.clamp(0, 100) as f32 / 100.0);
    let dash_style = unsafe {
        let props = D2D1_STROKE_STYLE_PROPERTIES {
            dashStyle: D2D1_DASH_STYLE_DASH,
            ..Default::default()
        };
        ID2D1Factory::CreateStrokeStyle(&d2d.d2d_factory, &props, None).ok()
    };
    if let Some(wb) = brush(rt, pal.battery_critical.with_alpha(0.65)) {
        unsafe {
            rt.DrawLine(
                D2D_POINT_2F { x: plot_x, y: low_y },
                D2D_POINT_2F { x: plot_x + plot_w, y: low_y },
                &wb,
                1.0,
                dash_style.as_ref(),
            );
        }
    }

    let min_t = readings.first().unwrap().timestamp_utc;
    let max_t = readings.last().unwrap().timestamp_utc;
    let span_sec = ((max_t - min_t).num_seconds() as f64).max(60.0);

    // X-axis labels
    for i in 0..3 {
        let frac = i as f64 * 0.5;
        let t = min_t + chrono::Duration::seconds((span_sec * frac) as i64);
        let local: DateTime<Local> = t.with_timezone(&Local);
        let fmt = if span_sec > 86400.0 { "%d/%m %H:%M" } else { "%H:%M" };
        let lbl = local.format(fmt).to_string();
        let align = match i {
            0 => DWRITE_TEXT_ALIGNMENT_LEADING,
            1 => DWRITE_TEXT_ALIGNMENT_CENTER,
            _ => DWRITE_TEXT_ALIGNMENT_TRAILING,
        };
        let lx = match i {
            0 => plot_x,
            1 => plot_x + plot_w * 0.5 - 45.0,
            _ => plot_x + plot_w - 90.0,
        };
        draw_text(
            rt,
            d2d,
            &lbl,
            UiRect::new(lx, plot_y + plot_h + 6.0, 90.0, 16.0),
            10.0,
            false,
            pal.text_tertiary,
            align,
            DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
            false,
        );
    }

    let pts: Vec<(f32, f32, &BatteryReading)> = readings
        .iter()
        .map(|r| {
            let x = if readings.len() == 1 {
                plot_x + plot_w * 0.5
            } else {
                plot_x + plot_w * (((r.timestamp_utc - min_t).num_seconds() as f64 / span_sec) as f32)
            };
            let y = plot_y + plot_h * (1.0 - r.battery_percent.clamp(0, 100) as f32 / 100.0);
            (x, y, r)
        })
        .collect();

    // Charging spans highlight
    for w in pts.windows(2) {
        if matches!(w[0].2.charging_state, ChargingState::Charging | ChargingState::Full) && w[1].0 > w[0].0 {
            fill_round_rect(
                rt,
                UiRect::new(w[0].0, plot_y, (w[1].0 - w[0].0).max(2.0), plot_h),
                0.0,
                pal.battery_good.with_alpha(0.11),
            );
        }
    }

    if pts.len() >= 2 {
        // Area gradient fill
        unsafe {
            if let Ok(path) = d2d.d2d_factory.CreatePathGeometry() {
                if let Ok(sink) = path.Open() {
                    sink.BeginFigure(D2D_POINT_2F { x: pts[0].0, y: plot_y + plot_h }, D2D1_FIGURE_BEGIN_FILLED);
                    for &(x, y, _) in &pts {
                        sink.AddLine(D2D_POINT_2F { x, y });
                    }
                    sink.AddLine(D2D_POINT_2F {
                        x: pts.last().unwrap().0,
                        y: plot_y + plot_h,
                    });
                    sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                    let _ = sink.Close();

                    let stops = [
                        D2D1_GRADIENT_STOP {
                            position: 0.0,
                            color: pal.accent.with_alpha(0.32).to_d2d(),
                        },
                        D2D1_GRADIENT_STOP {
                            position: 1.0,
                            color: pal.accent.with_alpha(0.02).to_d2d(),
                        },
                    ];
                    if let Ok(gsc) = rt.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP) {
                        let lg_props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                            startPoint: D2D_POINT_2F { x: 0.0, y: plot_y },
                            endPoint: D2D_POINT_2F { x: 0.0, y: plot_y + plot_h },
                        };
                        if let Ok(lb) = rt.CreateLinearGradientBrush(&lg_props, None, &gsc) {
                            rt.FillGeometry(&path, &lb, None);
                        }
                    }
                }
            }
        }

        // Line
        if let Some(ab) = brush(rt, pal.accent) {
            for w in pts.windows(2) {
                unsafe {
                    rt.DrawLine(
                        D2D_POINT_2F { x: w[0].0, y: w[0].1 },
                        D2D_POINT_2F { x: w[1].0, y: w[1].1 },
                        &ab,
                        2.2,
                        None,
                    );
                }
            }
            if pts.len() <= 40 {
                for &(x, y, _) in &pts {
                    unsafe {
                        rt.FillEllipse(
                            &D2D1_ELLIPSE {
                                point: D2D_POINT_2F { x, y },
                                radiusX: 2.5,
                                radiusY: 2.5,
                            },
                            &ab,
                        );
                    }
                }
            }
        }
    } else if let Some(ab) = brush(rt, pal.accent) {
        unsafe {
            rt.FillEllipse(
                &D2D1_ELLIPSE {
                    point: D2D_POINT_2F { x: pts[0].0, y: pts[0].1 },
                    radiusX: 4.0,
                    radiusY: 4.0,
                },
                &ab,
            );
        }
    }

    // Min / Max label
    let min_p = readings.iter().map(|r| r.battery_percent).min().unwrap_or(0);
    let max_p = readings.iter().map(|r| r.battery_percent).max().unwrap_or(0);
    draw_text(
        rt,
        d2d,
        &format!("Min {}% · Max {}%", min_p, max_p),
        UiRect::new(plot_x, rc.y + 4.0, plot_w, 16.0),
        10.5,
        true,
        pal.text_tertiary,
        DWRITE_TEXT_ALIGNMENT_TRAILING,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        false,
    );

    // Interactive hover tooltip
    if let Some((hx, hy)) = hover_pt {
        if rc.contains(hx, hy) {
            if let Some(&(nx, ny, nr)) = pts.iter().min_by(|a, b| {
                (a.0 - hx).abs().partial_cmp(&(b.0 - hx).abs()).unwrap_or(std::cmp::Ordering::Equal)
            }) {
                if let Some(gb) = brush(rt, pal.text_tertiary) {
                    unsafe {
                        rt.DrawLine(
                            D2D_POINT_2F { x: nx, y: plot_y },
                            D2D_POINT_2F { x: nx, y: plot_y + plot_h },
                            &gb,
                            1.0,
                            dash_style.as_ref(),
                        );
                    }
                }
                if let (Some(ab), Some(wb)) = (brush(rt, pal.accent), brush(rt, RgbColor::rgb(255, 255, 255))) {
                    let dot = D2D1_ELLIPSE {
                        point: D2D_POINT_2F { x: nx, y: ny },
                        radiusX: 4.5,
                        radiusY: 4.5,
                    };
                    unsafe {
                        rt.FillEllipse(&dot, &ab);
                        rt.DrawEllipse(&dot, &wb, 1.5, None);
                    }
                }
                let local: DateTime<Local> = nr.timestamp_utc.with_timezone(&Local);
                let chg = if nr.charging_state == ChargingState::Charging { " ⚡" } else { "" };
                let mv = nr.voltage_millivolts.map(|v| format!(" ({}mV)", v)).unwrap_or_default();
                let line1 = format!("{}%{}{}", nr.battery_percent, chg, mv);
                let line2 = local.format("%d/%m %H:%M").to_string();
                let tx = (nx + 10.0).clamp(rc.x + 8.0, (rc.x + rc.w - 118.0).max(rc.x + 8.0));
                let ty = (ny - 40.0).clamp(rc.y + 4.0, (rc.y + rc.h - 46.0).max(rc.y + 4.0));
                let tip_rc = UiRect::new(tx, ty, 110.0, 40.0);
                fill_round_rect(rt, tip_rc, 6.0, pal.overlay_surface);
                draw_round_rect(rt, tip_rc, 6.0, pal.card_border, 1.0);
                draw_bold_text(rt, d2d, &line1, UiRect::new(tx + 8.0, ty + 4.0, 94.0, 18.0), 11.5, pal.text_primary, DWRITE_TEXT_ALIGNMENT_LEADING);
                draw_text(rt, d2d, &line2, UiRect::new(tx + 8.0, ty + 20.0, 94.0, 16.0), 10.0, false, pal.text_secondary, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, false);
            }
        }
    }
}

#[allow(dead_code)]
fn _unused_types(_: D2D1_BEZIER_SEGMENT, _: D2D1_COLOR_F) {}
