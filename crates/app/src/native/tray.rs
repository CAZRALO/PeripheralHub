use crate::native::to_wide_null;
use std::sync::atomic::{AtomicU32, Ordering};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{RegisterHotKey, UnregisterHotKey, HOT_KEY_MODIFIERS, MOD_NOREPEAT};
use windows::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_INFO, NIIF_WARNING,
    NIM_ADD, NIM_DELETE, NIM_MODIFY, NIM_SETVERSION, NOTIFYICONDATAW, NOTIFYICON_VERSION_4,
};
use windows::Win32::UI::WindowsAndMessaging::*;

pub const TRAY_ICON_ID: u32 = 1001;
pub const HOTKEY_ID_OVERLAY: i32 = 9001;

pub const WM_APP_TRAYICON: u32 = WM_USER + 42;
pub const WM_APP_SCAN_DONE: u32 = WM_USER + 50;
pub const WM_APP_PASSIVE_HID: u32 = WM_USER + 51;
pub const WM_APP_TOAST_ACTION: u32 = WM_USER + 52;
pub const WM_APP_BT_TOGGLE_DONE: u32 = WM_USER + 53;
pub const WM_APP_UPDATE_CHECK_DONE: u32 = WM_USER + 54;
pub const WM_APP_THEME_OR_SHELL: u32 = WM_USER + 55;
pub const WM_APP_DEVICE_TOPOLOGY: u32 = WM_USER + 56;
pub const WM_APP_POWER_RESUME: u32 = WM_USER + 57;
pub const WM_APP_OVERLAY_HOTKEY: u32 = WM_USER + 58;
pub const WM_APP_TRAY_LEFT: u32 = WM_USER + 59;
pub const WM_APP_TRAY_DOUBLE: u32 = WM_USER + 60;
pub const WM_APP_TRAY_RIGHT: u32 = WM_USER + 61;

static TASKBAR_CREATED_MSG: AtomicU32 = AtomicU32::new(0);

pub struct TrayIconNative {
    pub hwnd: HWND,
    current_icon: HICON,
    current_tip: String,
    added: bool,
}

impl TrayIconNative {
    pub fn create(wnd_proc: WNDPROC) -> Self {
        let h_inst = unsafe { GetModuleHandleW(None) }.unwrap_or_default();
        let cls_name = to_wide_null("PeripheralHubTraySink");

        let wc = WNDCLASSW {
            lpfnWndProc: wnd_proc,
            hInstance: h_inst.into(),
            lpszClassName: PCWSTR(cls_name.as_ptr()),
            ..Default::default()
        };
        unsafe {
            RegisterClassW(&wc);
        }

        let hwnd = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                PCWSTR(cls_name.as_ptr()),
                PCWSTR(cls_name.as_ptr()),
                WINDOW_STYLE(0),
                0,
                0,
                0,
                0,
                None,
                None,
                h_inst,
                None,
            )
            .unwrap_or_default()
        };

        let tc_name = to_wide_null("TaskbarCreated");
        let tc = unsafe { RegisterWindowMessageW(PCWSTR(tc_name.as_ptr())) };
        TASKBAR_CREATED_MSG.store(tc, Ordering::Relaxed);

        Self {
            hwnd,
            current_icon: HICON::default(),
            current_tip: "Peripheral Battery & Device Hub".into(),
            added: false,
        }
    }

    pub fn taskbar_created_msg() -> u32 {
        TASKBAR_CREATED_MSG.load(Ordering::Relaxed)
    }

    pub fn set_icon(&mut self, h_icon: HICON, tooltip: &str) {
        self.current_icon = h_icon;
        let truncated: String = tooltip.chars().take(127).collect();
        self.current_tip = truncated;
        self.register_or_update();
    }

    pub fn on_taskbar_created(&mut self) {
        self.added = false;
        self.register_or_update();
    }

    pub fn register_or_update(&mut self) {
        if self.hwnd.0.is_null() || self.current_icon.0.is_null() {
            return;
        }
        let mut nid = self.build_base_nid();
        nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
        nid.uCallbackMessage = WM_APP_TRAYICON;
        nid.hIcon = self.current_icon;
        fill_wide_buf(&mut nid.szTip, &self.current_tip);

        unsafe {
            if !self.added {
                for _ in 0..3 {
                    if Shell_NotifyIconW(NIM_ADD, &nid).as_bool() {
                        self.added = true;
                        nid.Anonymous.uVersion = NOTIFYICON_VERSION_4;
                        let _ = Shell_NotifyIconW(NIM_SETVERSION, &nid);
                        return;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(120));
                }
            } else if !Shell_NotifyIconW(NIM_MODIFY, &nid).as_bool() {
                self.added = false;
                if Shell_NotifyIconW(NIM_ADD, &nid).as_bool() {
                    self.added = true;
                    nid.Anonymous.uVersion = NOTIFYICON_VERSION_4;
                    let _ = Shell_NotifyIconW(NIM_SETVERSION, &nid);
                }
            }
        }
    }

    pub fn show_balloon_fallback(&self, title: &str, body: &str, warning: bool) {
        if self.hwnd.0.is_null() || !self.added {
            return;
        }
        let mut nid = self.build_base_nid();
        nid.uFlags = NIF_INFO;
        fill_wide_buf(&mut nid.szTip, &self.current_tip);
        fill_wide_buf(&mut nid.szInfoTitle, title);
        fill_wide_buf(&mut nid.szInfo, body);
        nid.dwInfoFlags = if warning { NIIF_WARNING } else { NIIF_INFO };
        unsafe {
            let _ = Shell_NotifyIconW(NIM_MODIFY, &nid);
        }
    }

    pub fn set_overlay_hotkey(&self, enabled: bool, modifiers: u32, virtual_key: u32) -> bool {
        if self.hwnd.0.is_null() {
            return false;
        }
        unsafe {
            let _ = UnregisterHotKey(self.hwnd, HOTKEY_ID_OVERLAY);
            if !enabled || virtual_key == 0 {
                return true;
            }
            RegisterHotKey(
                self.hwnd,
                HOTKEY_ID_OVERLAY,
                HOT_KEY_MODIFIERS(modifiers) | MOD_NOREPEAT,
                virtual_key,
            )
            .is_ok()
        }
    }

    fn build_base_nid(&self) -> NOTIFYICONDATAW {
        NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.hwnd,
            uID: TRAY_ICON_ID,
            ..Default::default()
        }
    }

    pub fn handle_tray_message(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> Option<LRESULT> {
        let tc = Self::taskbar_created_msg();
        if tc != 0 && msg == tc {
            unsafe {
                let _ = PostMessageW(hwnd, WM_APP_THEME_OR_SHELL, WPARAM(1), LPARAM(0));
            }
            return Some(LRESULT(0));
        }

        match msg {
            WM_APP_TRAYICON => {
                let code = (lparam.0 & 0xFFFF) as u32;
                match code {
                    WM_LBUTTONUP | 0x0400 /* NIN_SELECT */ | 0x0401 /* NIN_KEYSELECT */ => {
                        unsafe {
                            let _ = PostMessageW(hwnd, WM_APP_TRAY_LEFT, WPARAM(0), LPARAM(0));
                        }
                    }
                    WM_LBUTTONDBLCLK => {
                        unsafe {
                            let _ = PostMessageW(hwnd, WM_APP_TRAY_DOUBLE, WPARAM(0), LPARAM(0));
                        }
                    }
                    WM_RBUTTONUP | WM_CONTEXTMENU => {
                        unsafe {
                            let _ = PostMessageW(hwnd, WM_APP_TRAY_RIGHT, WPARAM(0), LPARAM(0));
                        }
                    }
                    _ => {}
                }
                Some(LRESULT(0))
            }
            WM_HOTKEY => {
                if wparam.0 as i32 == HOTKEY_ID_OVERLAY {
                    unsafe {
                        let _ = PostMessageW(hwnd, WM_APP_OVERLAY_HOTKEY, WPARAM(0), LPARAM(0));
                    }
                    return Some(LRESULT(0));
                }
                None
            }
            WM_SETTINGCHANGE | WM_DWMCOLORIZATIONCOLORCHANGED => {
                unsafe {
                    let _ = PostMessageW(hwnd, WM_APP_THEME_OR_SHELL, WPARAM(0), LPARAM(0));
                }
                None
            }
            WM_DEVICECHANGE => {
                if wparam.0 == 0x0007 /* DBT_DEVNODES_CHANGED */ {
                    unsafe {
                        let _ = PostMessageW(hwnd, WM_APP_DEVICE_TOPOLOGY, WPARAM(0), LPARAM(0));
                    }
                }
                None
            }
            WM_POWERBROADCAST => {
                if matches!(wparam.0, 0x0012 /* PBT_APMRESUMEAUTOMATIC */ | 0x0007 /* PBT_APMRESUMESUSPEND */) {
                    unsafe {
                        let _ = PostMessageW(hwnd, WM_APP_POWER_RESUME, WPARAM(0), LPARAM(0));
                    }
                }
                None
            }
            _ => None,
        }
    }
}

impl Drop for TrayIconNative {
    fn drop(&mut self) {
        if !self.hwnd.0.is_null() {
            unsafe {
                let _ = UnregisterHotKey(self.hwnd, HOTKEY_ID_OVERLAY);
                if self.added {
                    let nid = self.build_base_nid();
                    let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
                    self.added = false;
                }
                let _ = DestroyWindow(self.hwnd);
            }
        }
    }
}

fn fill_wide_buf(dst: &mut [u16], s: &str) {
    dst.fill(0);
    let wide: Vec<u16> = s.encode_utf16().collect();
    let n = wide.len().min(dst.len().saturating_sub(1));
    dst[..n].copy_from_slice(&wide[..n]);
}
