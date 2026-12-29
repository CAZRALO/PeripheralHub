use crate::native::to_wide_null;
use windows::core::PCWSTR;
use windows::Win32::Foundation::HWND;
use windows::Win32::Networking::WinHttp::*;

#[derive(Debug, Clone)]
pub struct UpdateCheckResult {
    pub success: bool,
    pub has_update: bool,
    pub current_version: String,
    pub latest_version: Option<String>,
    pub release_url: Option<String>,
    pub error_message: Option<String>,
}

pub fn current_version_string() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

pub fn check_latest_blocking() -> UpdateCheckResult {
    let current = current_version_string().to_string();
    let fail = |msg: String| UpdateCheckResult {
        success: false,
        has_update: false,
        current_version: current.clone(),
        latest_version: None,
        release_url: None,
        error_message: Some(msg),
    };

    let ua = to_wide_null(&format!("PeripheralHub/{}", current));
    let host = to_wide_null("api.github.com");
    let path = to_wide_null("/repos/CAZRALO/PeripheralHub/releases/latest");
    let verb = to_wide_null("GET");
    let accept = to_wide_null("Accept: application/vnd.github+json\r\n");

    unsafe {
        let h_session = WinHttpOpen(
            PCWSTR(ua.as_ptr()),
            WINHTTP_ACCESS_TYPE_DEFAULT_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        );
        if h_session.is_null() {
            return fail("WinHttpOpen failed".into());
        }
        let _ = WinHttpSetTimeouts(h_session, 4000, 4000, 4000, 5000);

        let h_conn = WinHttpConnect(h_session, PCWSTR(host.as_ptr()), 443, 0);
        if h_conn.is_null() {
            let _ = WinHttpCloseHandle(h_session);
            return fail("WinHttpConnect failed".into());
        }

        let h_req = WinHttpOpenRequest(
            h_conn,
            PCWSTR(verb.as_ptr()),
            PCWSTR(path.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            std::ptr::null(),
            WINHTTP_FLAG_SECURE,
        );
        if h_req.is_null() {
            let _ = WinHttpCloseHandle(h_conn);
            let _ = WinHttpCloseHandle(h_session);
            return fail("WinHttpOpenRequest failed".into());
        }

        let ok = WinHttpSendRequest(
            h_req,
            Some(&accept[..accept.len() - 1]),
            None,
            0,
            0,
            0,
        )
        .is_ok()
            && WinHttpReceiveResponse(h_req, std::ptr::null_mut()).is_ok();

        let mut body = Vec::new();
        let mut status_code = 0u32;
        if ok {
            let mut size = 4u32;
            let _ = WinHttpQueryHeaders(
                h_req,
                WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                PCWSTR::null(),
                Some(&mut status_code as *mut u32 as *mut _),
                &mut size,
                std::ptr::null_mut(),
            );
            loop {
                let mut avail = 0u32;
                if WinHttpQueryDataAvailable(h_req, &mut avail).is_err() || avail == 0 {
                    break;
                }
                let mut chunk = vec![0u8; avail as usize];
                let mut read = 0u32;
                if WinHttpReadData(h_req, chunk.as_mut_ptr() as *mut _, avail, &mut read).is_err() || read == 0 {
                    break;
                }
                body.extend_from_slice(&chunk[..read as usize]);
                if body.len() > 256 * 1024 {
                    break;
                }
            }
        }

        let _ = WinHttpCloseHandle(h_req);
        let _ = WinHttpCloseHandle(h_conn);
        let _ = WinHttpCloseHandle(h_session);

        if !ok {
            return fail("Network request failed".into());
        }
        if !(200..300).contains(&status_code) {
            return fail(format!("HTTP {}", status_code));
        }
        let Ok(val) = serde_json::from_slice::<serde_json::Value>(&body) else {
            return fail("Invalid JSON".into());
        };
        let tag = val.get("tag_name").and_then(|v| v.as_str()).map(str::to_string);
        let url = val.get("html_url").and_then(|v| v.as_str()).map(str::to_string);
        let has_update = tag
            .as_deref()
            .map(|t| is_newer_version(t.trim_start_matches(['v', 'V']), &current))
            .unwrap_or(false);

        UpdateCheckResult {
            success: true,
            has_update,
            current_version: current,
            latest_version: tag,
            release_url: url,
            error_message: None,
        }
    }
}

fn is_newer_version(latest: &str, current: &str) -> bool {
    let parse = |s: &str| -> (u32, u32, u32) {
        let mut parts = s.split('.').map(|p| p.parse::<u32>().unwrap_or(0));
        (
            parts.next().unwrap_or(0),
            parts.next().unwrap_or(0),
            parts.next().unwrap_or(0),
        )
    };
    parse(latest) > parse(current)
}

#[allow(dead_code)]
pub fn open_url_shell(hwnd: HWND, url: &str) {
    let op = to_wide_null("open");
    let target = to_wide_null(url);
    unsafe {
        windows::Win32::UI::Shell::ShellExecuteW(
            hwnd,
            PCWSTR(op.as_ptr()),
            PCWSTR(target.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL,
        );
    }
}
