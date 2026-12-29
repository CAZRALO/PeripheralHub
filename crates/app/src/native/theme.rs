use crate::native::to_wide_null;
use peripheral_hub_core::AppThemePreference;
use windows::core::PCWSTR;
use windows::UI::ViewManagement::{UIColorType, UISettings};
use windows::Win32::Graphics::Dwm::DwmGetColorizationColor;
use windows::Win32::System::Registry::{RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER, KEY_READ};

const PERSONALIZE_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";

#[derive(Debug, Clone, Copy)]
pub struct RgbColor {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl RgbColor {
    pub const fn rgba(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self {
            r: r as f32 / 255.0,
            g: g as f32 / 255.0,
            b: b as f32 / 255.0,
            a: a as f32 / 255.0,
        }
    }

    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self::rgba(r, g, b, 255)
    }

    pub fn with_alpha(mut self, a: f32) -> Self {
        self.a = a;
        self
    }

    pub fn to_d2d(self) -> windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F {
        windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F {
            r: self.r,
            g: self.g,
            b: self.b,
            a: self.a,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct ThemePalette {
    pub is_dark: bool,
    pub is_system_tray_light: bool,
    pub accent: RgbColor,
    pub on_accent: RgbColor,
    pub app_surface: RgbColor,
    pub app_solid_surface: RgbColor,
    pub sidebar_surface: RgbColor,
    pub card_surface: RgbColor,
    pub card_surface_hover: RgbColor,
    pub card_border: RgbColor,
    pub divider: RgbColor,
    pub text_primary: RgbColor,
    pub text_secondary: RgbColor,
    pub text_tertiary: RgbColor,
    pub control_subtle: RgbColor,
    pub control_hover: RgbColor,
    pub control_border: RgbColor,
    pub badge_neutral: RgbColor,
    pub progress_track: RgbColor,
    pub nav_selected: RgbColor,
    pub widget_surface: RgbColor,
    pub overlay_surface: RgbColor,
    pub battery_good: RgbColor,
    pub battery_warning: RgbColor,
    pub battery_critical: RgbColor,
    pub battery_charging: RgbColor,
    pub battery_offline: RgbColor,
}

impl ThemePalette {
    pub fn load(pref: AppThemePreference) -> Self {
        let apps_light = read_personalize_bool("AppsUseLightTheme", true);
        let tray_light = read_personalize_bool("SystemUsesLightTheme", false);
        let is_dark = match pref {
            AppThemePreference::Dark => true,
            AppThemePreference::Light => false,
            AppThemePreference::System => !apps_light,
        };

        let accent = read_accent_color(is_dark);
        let luma = 0.299 * accent.r + 0.587 * accent.g + 0.114 * accent.b;
        let on_accent = if luma > 0.62 {
            RgbColor::rgb(0, 0, 0)
        } else {
            RgbColor::rgb(255, 255, 255)
        };

        if is_dark {
            Self {
                is_dark: true,
                is_system_tray_light: tray_light,
                accent,
                on_accent,
                app_surface: RgbColor::rgba(32, 32, 32, 204),
                app_solid_surface: RgbColor::rgb(32, 32, 32),
                sidebar_surface: RgbColor::rgba(28, 28, 30, 175),
                card_surface: RgbColor::rgba(45, 45, 45, 204),
                card_surface_hover: RgbColor::rgba(54, 54, 54, 230),
                card_border: RgbColor::rgba(255, 255, 255, 26),
                divider: RgbColor::rgba(255, 255, 255, 20),
                text_primary: RgbColor::rgba(255, 255, 255, 255),
                text_secondary: RgbColor::rgba(255, 255, 255, 200),
                text_tertiary: RgbColor::rgba(255, 255, 255, 142),
                control_subtle: RgbColor::rgba(255, 255, 255, 16),
                control_hover: RgbColor::rgba(255, 255, 255, 24),
                control_border: RgbColor::rgba(255, 255, 255, 34),
                badge_neutral: RgbColor::rgba(255, 255, 255, 24),
                progress_track: RgbColor::rgba(255, 255, 255, 36),
                nav_selected: RgbColor::rgba(255, 255, 255, 24),
                widget_surface: RgbColor::rgba(36, 36, 36, 224),
                overlay_surface: RgbColor::rgba(30, 30, 30, 235),
                battery_good: RgbColor::rgb(108, 203, 95),
                battery_warning: RgbColor::rgb(252, 225, 0),
                battery_critical: RgbColor::rgb(255, 153, 164),
                battery_charging: RgbColor::rgb(96, 205, 255),
                battery_offline: RgbColor::rgb(138, 138, 138),
            }
        } else {
            Self {
                is_dark: false,
                is_system_tray_light: tray_light,
                accent,
                on_accent,
                app_surface: RgbColor::rgba(243, 246, 250, 204),
                app_solid_surface: RgbColor::rgb(243, 245, 249),
                sidebar_surface: RgbColor::rgba(235, 239, 245, 175),
                card_surface: RgbColor::rgba(255, 255, 255, 204),
                card_surface_hover: RgbColor::rgba(255, 255, 255, 242),
                card_border: RgbColor::rgba(0, 0, 0, 31),
                divider: RgbColor::rgba(0, 0, 0, 20),
                text_primary: RgbColor::rgba(0, 0, 0, 228),
                text_secondary: RgbColor::rgba(0, 0, 0, 158),
                text_tertiary: RgbColor::rgba(0, 0, 0, 114),
                control_subtle: RgbColor::rgba(0, 0, 0, 10),
                control_hover: RgbColor::rgba(0, 0, 0, 18),
                control_border: RgbColor::rgba(0, 0, 0, 36),
                badge_neutral: RgbColor::rgba(0, 0, 0, 18),
                progress_track: RgbColor::rgba(0, 0, 0, 26),
                nav_selected: RgbColor::rgba(0, 0, 0, 18),
                widget_surface: RgbColor::rgba(247, 249, 252, 224),
                overlay_surface: RgbColor::rgba(248, 250, 253, 232),
                battery_good: RgbColor::rgb(16, 124, 16),
                battery_warning: RgbColor::rgb(202, 80, 16),
                battery_critical: RgbColor::rgb(197, 15, 31),
                battery_charging: RgbColor::rgb(0, 103, 192),
                battery_offline: RgbColor::rgb(138, 138, 138),
            }
        }
    }

    pub fn battery_color(
        &self,
        percent: Option<i32>,
        state: peripheral_hub_core::ChargingState,
        low: i32,
        crit: i32,
    ) -> RgbColor {
        let Some(pct) = percent else {
            return self.battery_offline;
        };
        if matches!(state, peripheral_hub_core::ChargingState::Charging | peripheral_hub_core::ChargingState::Full) {
            return self.battery_charging;
        }
        if pct <= crit {
            self.battery_critical
        } else if pct <= low {
            self.battery_warning
        } else {
            self.battery_good
        }
    }
}

fn read_accent_color(is_dark: bool) -> RgbColor {
    if let Ok(ui) = UISettings::new() {
        if let Ok(c) = ui.GetColorValue(UIColorType::Accent) {
            return RgbColor::rgba(c.R, c.G, c.B, 255);
        }
    }
    let mut color = 0u32;
    let mut opaque = windows::Win32::Foundation::BOOL(0);
    if unsafe { DwmGetColorizationColor(&mut color, &mut opaque) }.is_ok() {
        let r = ((color >> 16) & 0xFF) as u8;
        let g = ((color >> 8) & 0xFF) as u8;
        let b = (color & 0xFF) as u8;
        return RgbColor::rgb(r, g, b);
    }
    if is_dark {
        RgbColor::rgb(96, 205, 255)
    } else {
        RgbColor::rgb(0, 103, 192)
    }
}

fn read_personalize_bool(value_name: &str, default_val: bool) -> bool {
    let subkey = to_wide_null(PERSONALIZE_KEY);
    let val = to_wide_null(value_name);
    unsafe {
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(subkey.as_ptr()), 0, KEY_READ, &mut hkey).is_err() {
            return default_val;
        }
        let mut data = 0u32;
        let mut len = 4u32;
        let ok = RegQueryValueExW(
            hkey,
            PCWSTR(val.as_ptr()),
            None,
            None,
            Some(&mut data as *mut u32 as *mut u8),
            Some(&mut len),
        )
        .is_ok();
        let _ = RegCloseKey(hkey);
        if ok {
            data != 0
        } else {
            default_val
        }
    }
}
