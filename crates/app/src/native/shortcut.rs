use crate::native::to_wide_null;
use std::path::PathBuf;
use windows::core::{Interface, GUID, PCWSTR, PROPVARIANT};
use windows::Win32::System::Com::{CoCreateInstance, IPersistFile, CLSCTX_INPROC_SERVER};
use windows::Win32::System::Registry::{
    RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW, HKEY,
    HKEY_CURRENT_USER, KEY_READ, KEY_WRITE, REG_SZ,
};
use windows::Win32::UI::Shell::PropertiesSystem::{IPropertyStore, PROPERTYKEY};
use windows::Win32::UI::Shell::{IShellLinkW, SetCurrentProcessExplicitAppUserModelID, ShellLink};

pub const APP_USER_MODEL_ID: &str = "PeripheralHub.App";
const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_VAL: &str = "PeripheralHub";

const PKEY_APP_USER_MODEL_ID: PROPERTYKEY = PROPERTYKEY {
    fmtid: GUID::from_u128(0x9F4C2855_9F79_4B39_A8D0_E1D42DE1D5F3),
    pid: 5,
};

pub fn set_process_app_user_model_id() {
    let id = to_wide_null(APP_USER_MODEL_ID);
    unsafe {
        let _ = SetCurrentProcessExplicitAppUserModelID(PCWSTR(id.as_ptr()));
    }
}

pub fn get_start_menu_shortcut_path() -> PathBuf {
    let appdata = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    appdata
        .join("Microsoft")
        .join("Windows")
        .join("Start Menu")
        .join("Programs")
        .join("Peripheral Battery & Device Hub.lnk")
}

pub fn ensure_start_menu_shortcut() -> bool {
    let Ok(exe_path) = std::env::current_exe() else {
        return false;
    };
    if !exe_path.exists() {
        return false;
    }
    let shortcut = get_start_menu_shortcut_path();
    if let Some(dir) = shortcut.parent() {
        let _ = std::fs::create_dir_all(dir);
    }

    let exe_w = to_wide_null(&exe_path.to_string_lossy());
    let dir_w = to_wide_null(
        &exe_path
            .parent()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_default(),
    );
    let desc_w = to_wide_null("Peripheral Battery & Device Hub");
    let lnk_w = to_wide_null(&shortcut.to_string_lossy());

    unsafe {
        let Ok(link): windows::core::Result<IShellLinkW> =
            CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)
        else {
            return false;
        };
        let _ = link.SetPath(PCWSTR(exe_w.as_ptr()));
        let _ = link.SetWorkingDirectory(PCWSTR(dir_w.as_ptr()));
        let _ = link.SetDescription(PCWSTR(desc_w.as_ptr()));
        let _ = link.SetIconLocation(PCWSTR(exe_w.as_ptr()), 0);

        if let Ok(store) = link.cast::<IPropertyStore>() {
            let pv = PROPVARIANT::from(APP_USER_MODEL_ID);
            let _ = store.SetValue(&PKEY_APP_USER_MODEL_ID, &pv);
            let _ = store.Commit();
        }

        if let Ok(persist) = link.cast::<IPersistFile>() {
            return persist.Save(PCWSTR(lnk_w.as_ptr()), true).is_ok();
        }
    }
    false
}

pub fn set_launch_at_startup(enabled: bool) {
    let subkey = to_wide_null(RUN_KEY);
    let val_name = to_wide_null(RUN_VAL);
    unsafe {
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(subkey.as_ptr()), 0, KEY_WRITE, &mut hkey).is_err() {
            return;
        }
        if enabled {
            if let Ok(exe) = std::env::current_exe() {
                let cmd = format!("\"{}\" --minimized", exe.to_string_lossy());
                let wide = to_wide_null(&cmd);
                let bytes = std::slice::from_raw_parts(wide.as_ptr() as *const u8, wide.len() * 2);
                let _ = RegSetValueExW(hkey, PCWSTR(val_name.as_ptr()), 0, REG_SZ, Some(bytes));
            }
        } else {
            let _ = RegDeleteValueW(hkey, PCWSTR(val_name.as_ptr()));
        }
        let _ = RegCloseKey(hkey);
    }
}

#[allow(dead_code)]
pub fn is_launch_at_startup_enabled() -> bool {
    let subkey = to_wide_null(RUN_KEY);
    let val_name = to_wide_null(RUN_VAL);
    unsafe {
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(subkey.as_ptr()), 0, KEY_READ, &mut hkey).is_err() {
            return false;
        }
        let mut len = 0u32;
        let ok = RegQueryValueExW(hkey, PCWSTR(val_name.as_ptr()), None, None, None, Some(&mut len)).is_ok() && len > 2;
        let _ = RegCloseKey(hkey);
        ok
    }
}
