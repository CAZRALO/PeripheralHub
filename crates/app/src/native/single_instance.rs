use crate::native::to_wide_null;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, LPARAM, WPARAM};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, ReadFile, WriteFile, FILE_GENERIC_WRITE, OPEN_EXISTING, PIPE_ACCESS_INBOUND,
};
use windows::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, PIPE_READMODE_BYTE, PIPE_TYPE_BYTE,
    PIPE_WAIT,
};
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

const MUTEX_NAME: &str = "PeripheralHub_SingleInstance_Mutex_v1";
const PIPE_NAME: &str = r"\\.\pipe\PeripheralHub_Activation_Pipe_v1";

pub const WM_APP_IPC_CMD: u32 = 0x8000 + 20;
pub const IPC_CMD_ACTIVATE_TASKBAR: usize = 1;
pub const IPC_CMD_SHOW_HUB: usize = 2;
pub const IPC_CMD_TOGGLE_WIDGET: usize = 3;

pub struct SingleInstanceIpc {
    mutex: HANDLE,
    is_primary: bool,
    stop: Arc<AtomicBool>,
}

impl SingleInstanceIpc {
    pub fn try_acquire_primary(args: &[String]) -> Option<Self> {
        let mname = to_wide_null(MUTEX_NAME);
        let mutex = unsafe { CreateMutexW(None, true, PCWSTR(mname.as_ptr())).unwrap_or(HANDLE::default()) };
        let already = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;

        if !already && !mutex.0.is_null() {
            return Some(Self {
                mutex,
                is_primary: true,
                stop: Arc::new(AtomicBool::new(false)),
            });
        }

        let cmd = if args.iter().any(|a| a.eq_ignore_ascii_case("--show-hub")) {
            "SHOW_HUB\n"
        } else if args.iter().any(|a| a.eq_ignore_ascii_case("--toggle-widget")) {
            "TOGGLE_WIDGET\n"
        } else {
            "ACTIVATE_TASKBAR\n"
        };

        let pname = to_wide_null(PIPE_NAME);
        for _ in 0..5 {
            let h = unsafe {
                CreateFileW(
                    PCWSTR(pname.as_ptr()),
                    FILE_GENERIC_WRITE.0,
                    Default::default(),
                    None,
                    OPEN_EXISTING,
                    Default::default(),
                    None,
                )
            };
            if let Ok(handle) = h {
                if !handle.is_invalid() {
                    let mut written = 0u32;
                    let _ = unsafe { WriteFile(handle, Some(cmd.as_bytes()), Some(&mut written), None) };
                    let _ = unsafe { CloseHandle(handle) };
                    break;
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(120));
        }

        if !mutex.0.is_null() {
            unsafe {
                let _ = CloseHandle(mutex);
            }
        }
        None
    }

    pub fn start_server(&self, sink_hwnd_val: usize) {
        let stop = self.stop.clone();
        std::thread::Builder::new()
            .name("ipc-pipe".into())
            .spawn(move || {
                let pname = to_wide_null(PIPE_NAME);
                while !stop.load(Ordering::Relaxed) {
                    let pipe = unsafe {
                        CreateNamedPipeW(
                            PCWSTR(pname.as_ptr()),
                            PIPE_ACCESS_INBOUND,
                            PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT,
                            1,
                            256,
                            256,
                            500,
                            None,
                        )
                    };
                    if pipe.is_invalid() {
                        std::thread::sleep(std::time::Duration::from_millis(200));
                        continue;
                    }

                    let connected = unsafe { ConnectNamedPipe(pipe, None) }.is_ok()
                        || unsafe { GetLastError() } == windows::Win32::Foundation::ERROR_PIPE_CONNECTED;

                    if connected && !stop.load(Ordering::Relaxed) {
                        let mut buf = [0u8; 128];
                        let mut read = 0u32;
                        if unsafe { ReadFile(pipe, Some(&mut buf), Some(&mut read), None) }.is_ok() && read > 0 {
                            let s = String::from_utf8_lossy(&buf[..read as usize]).trim().to_string();
                            let code = match s.as_str() {
                                "SHOW_HUB" => IPC_CMD_SHOW_HUB,
                                "TOGGLE_WIDGET" => IPC_CMD_TOGGLE_WIDGET,
                                _ => IPC_CMD_ACTIVATE_TASKBAR,
                            };
                            let hwnd = windows::Win32::Foundation::HWND(sink_hwnd_val as *mut _);
                            unsafe {
                                let _ = PostMessageW(hwnd, WM_APP_IPC_CMD, WPARAM(code), LPARAM(0));
                            }
                        }
                    }

                    unsafe {
                        let _ = DisconnectNamedPipe(pipe);
                        let _ = CloseHandle(pipe);
                    }
                }
            })
            .ok();
    }
}

impl Drop for SingleInstanceIpc {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        // Wake up blocking ConnectNamedPipe cleanly
        let pname = to_wide_null(PIPE_NAME);
        if let Ok(h) = unsafe {
            CreateFileW(
                PCWSTR(pname.as_ptr()),
                FILE_GENERIC_WRITE.0,
                Default::default(),
                None,
                OPEN_EXISTING,
                Default::default(),
                None,
            )
        } {
            if !h.is_invalid() {
                unsafe {
                    let _ = CloseHandle(h);
                }
            }
        }
        if self.is_primary && !self.mutex.0.is_null() {
            unsafe {
                let _ = CloseHandle(self.mutex);
            }
        }
    }
}
