use crate::native::theme::RgbColor;
use crate::native::to_wide_null;
use std::collections::HashMap;
use std::cell::RefCell;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, POINT, RECT, SIZE};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_PIXEL_FORMAT, D2D_SIZE_U,
};
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::WindowsAndMessaging::{UpdateLayeredWindow, ULW_ALPHA};

#[derive(Hash, PartialEq, Eq, Clone, Copy)]
struct FontKey {
    family: u8, // 0=UI, 1=Icon
    size_tenths: u32,
    weight: u32,
    align: u8, // 0=leading, 1=center, 2=trailing
    para: u8,  // 0=near, 1=center, 2=far
    wrap: bool,
}

pub struct D2DContext {
    pub d2d_factory: ID2D1Factory1,
    pub dwrite_factory: IDWriteFactory,
    pub ui_font_name: String,
    pub icon_font_name: String,
    fmt_cache: RefCell<HashMap<FontKey, IDWriteTextFormat>>,
}

impl D2DContext {
    pub fn new() -> windows::core::Result<Self> {
        let d2d_factory: ID2D1Factory1 = unsafe {
            D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?
        };
        let dwrite_factory: IDWriteFactory = unsafe {
            DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?
        };

        let ui_font_name = if font_exists(&dwrite_factory, "Segoe UI Variable Text") {
            "Segoe UI Variable Text".to_string()
        } else {
            "Segoe UI".to_string()
        };
        let icon_font_name = if font_exists(&dwrite_factory, "Segoe Fluent Icons") {
            "Segoe Fluent Icons".to_string()
        } else {
            "Segoe MDL2 Assets".to_string()
        };

        Ok(Self {
            d2d_factory,
            dwrite_factory,
            ui_font_name,
            icon_font_name,
            fmt_cache: RefCell::new(HashMap::new()),
        })
    }

    pub fn text_format(
        &self,
        size: f32,
        bold: bool,
        align: DWRITE_TEXT_ALIGNMENT,
        para: DWRITE_PARAGRAPH_ALIGNMENT,
        wrap: bool,
    ) -> Option<IDWriteTextFormat> {
        let key = FontKey {
            family: 0,
            size_tenths: (size * 10.0).round() as u32,
            weight: if bold { 600 } else { 400 },
            align: align.0 as u8,
            para: para.0 as u8,
            wrap,
        };
        self.get_or_create_fmt(key, size, align, para, wrap)
    }

    pub fn icon_format(&self, size: f32) -> Option<IDWriteTextFormat> {
        let key = FontKey {
            family: 1,
            size_tenths: (size * 10.0).round() as u32,
            weight: 400,
            align: DWRITE_TEXT_ALIGNMENT_CENTER.0 as u8,
            para: DWRITE_PARAGRAPH_ALIGNMENT_CENTER.0 as u8,
            wrap: false,
        };
        self.get_or_create_fmt(
            key,
            size,
            DWRITE_TEXT_ALIGNMENT_CENTER,
            DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
            false,
        )
    }

    pub fn bold_format(&self, size: f32, align: DWRITE_TEXT_ALIGNMENT) -> Option<IDWriteTextFormat> {
        let key = FontKey {
            family: 0,
            size_tenths: (size * 10.0).round() as u32,
            weight: 700,
            align: align.0 as u8,
            para: DWRITE_PARAGRAPH_ALIGNMENT_CENTER.0 as u8,
            wrap: false,
        };
        self.get_or_create_fmt(key, size, align, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, false)
    }

    fn get_or_create_fmt(
        &self,
        key: FontKey,
        size: f32,
        align: DWRITE_TEXT_ALIGNMENT,
        para: DWRITE_PARAGRAPH_ALIGNMENT,
        wrap: bool,
    ) -> Option<IDWriteTextFormat> {
        if let Some(f) = self.fmt_cache.borrow().get(&key) {
            return Some(f.clone());
        }
        let fname = to_wide_null(if key.family == 1 {
            &self.icon_font_name
        } else {
            &self.ui_font_name
        });
        let locale = to_wide_null("en-US");
        let weight = DWRITE_FONT_WEIGHT(key.weight as i32);
        let fmt = unsafe {
            self.dwrite_factory
                .CreateTextFormat(
                    PCWSTR(fname.as_ptr()),
                    None,
                    weight,
                    DWRITE_FONT_STYLE_NORMAL,
                    DWRITE_FONT_STRETCH_NORMAL,
                    size,
                    PCWSTR(locale.as_ptr()),
                )
                .ok()?
        };
        unsafe {
            let _ = fmt.SetTextAlignment(align);
            let _ = fmt.SetParagraphAlignment(para);
            let _ = fmt.SetWordWrapping(if wrap {
                DWRITE_WORD_WRAPPING_WRAP
            } else {
                DWRITE_WORD_WRAPPING_NO_WRAP
            });
            if !wrap {
                if let Ok(trim) = self.dwrite_factory.CreateEllipsisTrimmingSign(&fmt) {
                    let opts = DWRITE_TRIMMING {
                        granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                        delimiter: 0,
                        delimiterCount: 0,
                    };
                    let _ = fmt.SetTrimming(&opts, &trim);
                }
            }
        }
        self.fmt_cache.borrow_mut().insert(key, fmt.clone());
        Some(fmt)
    }

    pub fn measure_text_width(&self, text: &str, size: f32, weight: i32) -> f32 {
        let fmt = match weight {
            700 => self.bold_format(size, DWRITE_TEXT_ALIGNMENT_LEADING),
            600 => self.text_format(size, true, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, false),
            _ => self.text_format(size, false, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, false),
        };
        let Some(fmt) = fmt else {
            return text.chars().count() as f32 * size * 0.55;
        };
        let wide: Vec<u16> = text.encode_utf16().collect();
        let Ok(layout) = (unsafe { self.dwrite_factory.CreateTextLayout(&wide, &fmt, 2000.0, 100.0) }) else {
            return text.chars().count() as f32 * size * 0.55;
        };
        let mut metrics = DWRITE_TEXT_METRICS::default();
        if unsafe { layout.GetMetrics(&mut metrics) }.is_ok() {
            metrics.widthIncludingTrailingWhitespace
        } else {
            text.chars().count() as f32 * size * 0.55
        }
    }
}

fn font_exists(factory: &IDWriteFactory, name: &str) -> bool {
    unsafe {
        let mut coll = None;
        if factory.GetSystemFontCollection(&mut coll, false).is_err() {
            return false;
        }
        let Some(coll) = coll else { return false };
        let w = to_wide_null(name);
        let mut idx = 0u32;
        let mut exists = windows::Win32::Foundation::BOOL(0);
        coll.FindFamilyName(PCWSTR(w.as_ptr()), &mut idx, &mut exists).is_ok() && exists.as_bool()
    }
}

/// Premultiplied BGRA32 DIB + ID2D1DCRenderTarget for per-pixel alpha layered windows.
pub struct LayeredSurface {
    rt: Option<ID2D1DCRenderTarget>,
}

impl Default for LayeredSurface {
    fn default() -> Self {
        Self::new()
    }
}

impl LayeredSurface {
    pub fn new() -> Self {
        Self { rt: None }
    }

    pub fn render_and_present<F>(
        &mut self,
        d2d: &D2DContext,
        hwnd: HWND,
        x_px: i32,
        y_px: i32,
        w_px: i32,
        h_px: i32,
        dpi_scale: f64,
        alpha: u8,
        draw: F,
    ) where
        F: FnOnce(&ID2D1DCRenderTarget, f32, f32),
    {
        if hwnd.0.is_null() || w_px <= 0 || h_px <= 0 {
            return;
        }

        if self.rt.is_none() {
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
            self.rt = unsafe { d2d.d2d_factory.CreateDCRenderTarget(&props) }.ok();
        }
        let Some(ref rt) = self.rt else { return };

        unsafe {
            let bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w_px,
                    biHeight: -h_px,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
            let Ok(h_bmp) = CreateDIBSection(None, &bmi, DIB_RGB_COLORS, &mut bits, None, 0) else {
                return;
            };
            if h_bmp.0.is_null() || bits.is_null() {
                return;
            }
            std::ptr::write_bytes(bits, 0, (w_px * h_px * 4) as usize);

            let mem_dc = CreateCompatibleDC(None);
            let old_bmp = SelectObject(mem_dc, h_bmp);

            let rc = RECT {
                left: 0,
                top: 0,
                right: w_px,
                bottom: h_px,
            };
            let dpi = (dpi_scale * 96.0).max(96.0) as f32;
            rt.SetDpi(dpi, dpi);
            if rt.BindDC(mem_dc, &rc).is_ok() {
                rt.BeginDraw();
                rt.Clear(Some(&RgbColor::rgba(0, 0, 0, 0).to_d2d()));
                draw(rt, w_px as f32 / dpi_scale as f32, h_px as f32 / dpi_scale as f32);
                if rt.EndDraw(None, None).is_err() {
                    self.rt = None;
                }
            }

            let screen_dc = GetDC(None);
            let pt_dst = POINT { x: x_px, y: y_px };
            let size = SIZE { cx: w_px, cy: h_px };
            let pt_src = POINT { x: 0, y: 0 };
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: alpha,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            let _ = UpdateLayeredWindow(
                hwnd,
                screen_dc,
                Some(&pt_dst),
                Some(&size),
                mem_dc,
                Some(&pt_src),
                windows::Win32::Foundation::COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            );
            ReleaseDC(None, screen_dc);

            SelectObject(mem_dc, old_bmp);
            let _ = DeleteDC(mem_dc);
            let _ = DeleteObject(h_bmp);
        }
    }
}

/// Hardware-accelerated ID2D1HwndRenderTarget with premultiplied alpha for Mica/Acrylic windows.
pub struct HwndD2DSurface {
    rt: Option<ID2D1HwndRenderTarget>,
}

impl Default for HwndD2DSurface {
    fn default() -> Self {
        Self::new()
    }
}

impl HwndD2DSurface {
    pub fn new() -> Self {
        Self { rt: None }
    }

    pub fn release(&mut self) {
        self.rt = None;
    }

    pub fn draw<F>(&mut self, d2d: &D2DContext, hwnd: HWND, w_px: u32, h_px: u32, dpi_scale: f64, clear: RgbColor, f: F)
    where
        F: FnOnce(&ID2D1RenderTarget, f32, f32),
    {
        if hwnd.0.is_null() || w_px == 0 || h_px == 0 {
            return;
        }
        unsafe {
            if self.rt.is_none() {
                let sw_props = D2D1_RENDER_TARGET_PROPERTIES {
                    r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
                    pixelFormat: D2D1_PIXEL_FORMAT {
                        format: DXGI_FORMAT_B8G8R8A8_UNORM,
                        alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                    },
                    dpiX: 96.0,
                    dpiY: 96.0,
                    ..Default::default()
                };
                let hwnd_props = D2D1_HWND_RENDER_TARGET_PROPERTIES {
                    hwnd,
                    pixelSize: D2D_SIZE_U { width: w_px, height: h_px },
                    presentOptions: D2D1_PRESENT_OPTIONS_NONE,
                };
                self.rt = d2d.d2d_factory.CreateHwndRenderTarget(&sw_props, &hwnd_props).ok().or_else(|| {
                    let def_props = D2D1_RENDER_TARGET_PROPERTIES {
                        r#type: D2D1_RENDER_TARGET_TYPE_DEFAULT,
                        ..sw_props
                    };
                    d2d.d2d_factory.CreateHwndRenderTarget(&def_props, &hwnd_props).ok()
                });
            }
            let Some(ref rt) = self.rt else { return };
            let _ = rt.Resize(&D2D_SIZE_U { width: w_px, height: h_px });
            let dpi = (dpi_scale * 96.0).max(96.0) as f32;
            rt.SetDpi(dpi, dpi);

            let base_rt: ID2D1RenderTarget = match windows::core::Interface::cast(rt) {
                Ok(b) => b,
                Err(_) => return,
            };
            base_rt.BeginDraw();
            base_rt.Clear(Some(&clear.to_d2d()));
            f(&base_rt, w_px as f32 / dpi_scale as f32, h_px as f32 / dpi_scale as f32);
            if base_rt.EndDraw(None, None).is_err() {
                self.rt = None;
            }
        }
    }
}
