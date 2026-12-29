use crate::native::to_wide_null;
use peripheral_hub_core::BackdropPreference;
use std::ffi::c_void;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{COLORREF, HWND};
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
use windows::Win32::System::Memory::{SetProcessWorkingSetSizeEx, SETPROCESSWORKINGSETSIZEEX_FLAGS};
use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentProcess, GetCurrentProcessId, GetCurrentThreadId};
use windows::Win32::UI::Controls::MARGINS;
use windows::Win32::UI::Input::KeyboardAndMouse::SetFocus;
use windows::Win32::UI::Shell::{ITaskbarList3, TaskbarList, TBPF_ERROR, TBPF_NOPROGRESS, TBPF_NORMAL, TBPF_PAUSED};
use windows::Win32::UI::WindowsAndMessaging::*;

pub fn is_own_process_window(hwnd: HWND) -> bool {
    if hwnd.0.is_null() {
        return false;
    }
    let mut pid = 0u32;
    unsafe {
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        pid == GetCurrentProcessId()
    }
}

pub fn force_foreground_window(hwnd: HWND) {
    if hwnd.0.is_null() {
        return;
    }
    unsafe {
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        let fg = GetForegroundWindow();
        let cur_tid = GetCurrentThreadId();
        let fg_tid = if !fg.0.is_null() {
            GetWindowThreadProcessId(fg, None)
        } else {
            0
        };
        let attached = fg_tid != 0 && fg_tid != cur_tid && AttachThreadInput(fg_tid, cur_tid, true).as_bool();

        let _ = SetWindowPos(hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW);
        let _ = BringWindowToTop(hwnd);
        let _ = SetForegroundWindow(hwnd);
        let _ = SetFocus(hwnd);

        if attached {
            let _ = AttachThreadInput(fg_tid, cur_tid, false);
        }
    }
}

pub fn is_above_shell_tray(hwnd: HWND) -> bool {
    if hwnd.0.is_null() {
        return false;
    }
    let cls = to_wide_null("Shell_TrayWnd");
    let Ok(tray_wnd) = (unsafe { FindWindowW(PCWSTR(cls.as_ptr()), None) }) else {
        return true;
    };
    if tray_wnd.0.is_null() {
        return true;
    }

    let mut cur = unsafe { GetWindow(hwnd, GW_HWNDPREV) }.unwrap_or(HWND::default());
    let mut guard = 0;
    while !cur.0.is_null() && guard < 500 {
        if cur == tray_wnd {
            return false;
        }
        cur = unsafe { GetWindow(cur, GW_HWNDPREV) }.unwrap_or(HWND::default());
        guard += 1;
    }
    true
}

pub fn force_topmost_over_taskbar(hwnd: HWND, force: bool) {
    if hwnd.0.is_null() {
        return;
    }
    if !force && is_above_shell_tray(hwnd) {
        return;
    }
    unsafe {
        let _ = SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
        );
    }
}

pub fn apply_fluent_backdrop(hwnd: HWND, is_dark: bool, pref: BackdropPreference, is_transient_flyout: bool) {
    if hwnd.0.is_null() {
        return;
    }
    unsafe {
        let dark: i32 = if is_dark { 1 } else { 0 };
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, &dark as *const _ as *const c_void, 4);

        let corner: i32 = DWMWCP_ROUND.0;
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, &corner as *const _ as *const c_void, 4);

        let backdrop: i32 = match pref {
            BackdropPreference::Acrylic => DWMSBT_TRANSIENTWINDOW.0,
            BackdropPreference::Mica => DWMSBT_MAINWINDOW.0,
            BackdropPreference::Solid => DWMSBT_NONE.0,
            BackdropPreference::Auto => {
                if is_transient_flyout {
                    DWMSBT_TRANSIENTWINDOW.0
                } else {
                    DWMSBT_MAINWINDOW.0
                }
            }
        };

        let margins = MARGINS {
            cxLeftWidth: -1,
            cxRightWidth: -1,
            cyTopHeight: -1,
            cyBottomHeight: -1,
        };
        if backdrop != DWMSBT_NONE.0 {
            let _ = DwmExtendFrameIntoClientArea(hwnd, &margins);
        } else {
            let zero = MARGINS {
                cxLeftWidth: 0,
                cxRightWidth: 0,
                cyTopHeight: 0,
                cyBottomHeight: 0,
            };
            let _ = DwmExtendFrameIntoClientArea(hwnd, &zero);
        }

        let _ = DwmSetWindowAttribute(hwnd, DWMWA_SYSTEMBACKDROP_TYPE, &backdrop as *const _ as *const c_void, 4);

        let border = if is_dark {
            COLORREF(0x00444444)
        } else {
            COLORREF(0x00D8D8D8)
        };
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_BORDER_COLOR, &border as *const _ as *const c_void, 4);
    }
}

pub fn set_tool_window(hwnd: HWND, no_activate: bool, click_through: bool) {
    if hwnd.0.is_null() {
        return;
    }
    unsafe {
        let mut ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        ex |= WS_EX_TOOLWINDOW.0 as isize;
        if no_activate {
            ex |= WS_EX_NOACTIVATE.0 as isize;
        } else {
            ex &= !(WS_EX_NOACTIVATE.0 as isize);
        }
        if click_through {
            ex |= WS_EX_TRANSPARENT.0 as isize;
        } else {
            ex &= !(WS_EX_TRANSPARENT.0 as isize);
        }
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex);
    }
}

pub fn trim_working_set() {
    unsafe {
        let proc = GetCurrentProcess();
        let _ = SetProcessWorkingSetSizeEx(proc, usize::MAX, usize::MAX, SETPROCESSWORKINGSETSIZEEX_FLAGS(0));
    }
}

pub struct TaskbarProgress {
    list: Option<ITaskbarList3>,
}

impl Default for TaskbarProgress {
    fn default() -> Self {
        Self::new()
    }
}

impl TaskbarProgress {
    pub fn new() -> Self {
        let list = unsafe {
            let obj: windows::core::Result<ITaskbarList3> =
                CoCreateInstance(&TaskbarList, None, CLSCTX_INPROC_SERVER);
            obj.ok().inspect(|t| {
                let _ = t.HrInit();
            })
        };
        Self { list }
    }

    pub fn update(&self, hwnd: HWND, enabled: bool, percent: Option<i32>, low: i32, crit: i32) {
        let Some(ref t) = self.list else { return };
        if hwnd.0.is_null() {
            return;
        }
        unsafe {
            if !enabled {
                let _ = t.SetProgressState(hwnd, TBPF_NOPROGRESS);
                return;
            }
            let Some(pct) = percent else {
                let _ = t.SetProgressState(hwnd, TBPF_NOPROGRESS);
                return;
            };
            let val = pct.clamp(2, 100) as u64;
            let state = if pct <= crit {
                TBPF_ERROR
            } else if pct <= low {
                TBPF_PAUSED
            } else {
                TBPF_NORMAL
            };
            let _ = t.SetProgressState(hwnd, state);
            let _ = t.SetProgressValue(hwnd, val, 100);
        }
    }
}
