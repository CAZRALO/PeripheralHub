pub mod dwm;
pub mod notifications;
pub mod shell_pos;
pub mod shortcut;
pub mod single_instance;
pub mod theme;
pub mod tray;
pub mod tray_icon;
pub mod update_check;

use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;

pub fn to_wide_null(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
}

pub fn wide_to_string(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end])
}
