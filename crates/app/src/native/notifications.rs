use crate::native::shortcut::APP_USER_MODEL_ID;
use crate::native::tray::{TrayIconNative, WM_APP_TOAST_ACTION};
use peripheral_hub_core::{AlertSeverity, BatteryAlertEvent, DeviceKind};
use std::sync::{Arc, Mutex};
use windows::core::{Interface, HSTRING};
use windows::Data::Xml::Dom::XmlDocument;
use windows::Foundation::TypedEventHandler;
use windows::UI::Notifications::{ToastActivatedEventArgs, ToastNotification, ToastNotificationManager};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::Shell::{SHQueryUserNotificationState, QUNS_QUIET_TIME};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

#[derive(Debug, Clone)]
pub enum ToastAction {
    OpenHub,
    Snooze(String),
    Mute(String),
}

pub struct NotificationService {
    pending_actions: Arc<Mutex<Vec<ToastAction>>>,
}

impl Default for NotificationService {
    fn default() -> Self {
        Self::new()
    }
}

impl NotificationService {
    pub fn new() -> Self {
        Self {
            pending_actions: Arc::new(Mutex::new(Vec::new())),
        }
    }

    pub fn take_pending_actions(&self) -> Vec<ToastAction> {
        std::mem::take(&mut *self.pending_actions.lock().unwrap_or_else(|e| e.into_inner()))
    }

    pub fn send_battery_alert(
        &self,
        tray_native: &TrayIconNative,
        alert: &BatteryAlertEvent,
        snooze_minutes: i32,
        respect_quiet_hours: bool,
        vi: bool,
    ) {
        if respect_quiet_hours && is_quiet_hours_active() {
            return;
        }

        let title = match alert.severity {
            AlertSeverity::Critical => {
                if vi {
                    format!("Pin cực yếu: {} ({}%)", alert.device_name, alert.battery_percent)
                } else {
                    format!("Critical Battery: {} ({}%)", alert.device_name, alert.battery_percent)
                }
            }
            AlertSeverity::Full => {
                if vi {
                    format!("Đã sạc đầy: {} (100%)", alert.device_name)
                } else {
                    format!("Fully Charged: {} (100%)", alert.device_name)
                }
            }
            AlertSeverity::Low => {
                if vi {
                    format!("Sắp hết pin: {} ({}%)", alert.device_name, alert.battery_percent)
                } else {
                    format!("Low Battery: {} ({}%)", alert.device_name, alert.battery_percent)
                }
            }
        };

        let body = if alert.severity == AlertSeverity::Full {
            if vi {
                "Bạn có thể rút cáp sạc để bảo vệ tuổi thọ pin."
            } else {
                "You can unplug the charger to preserve battery health."
            }
        } else if vi {
            "Hãy cắm sạc sớm để tránh gián đoạn kết nối khi sử dụng."
        } else {
            "Plug in soon to avoid unexpected disconnection."
        };

        if self.try_show_winrt_toast(tray_native.hwnd, alert, &title, body, snooze_minutes, vi) {
            return;
        }

        tray_native.show_balloon_fallback(&title, body, alert.severity != AlertSeverity::Full);
    }

    pub fn send_test_notification(&self, tray_native: &TrayIconNative, snooze_minutes: i32, vi: bool) {
        let test = BatteryAlertEvent {
            device_id: "test-device".into(),
            device_name: "Logitech G PRO X (Test)".into(),
            battery_percent: 15,
            severity: AlertSeverity::Low,
            device_kind: DeviceKind::Mouse,
        };
        self.send_battery_alert(tray_native, &test, snooze_minutes, false, vi);
    }

    fn try_show_winrt_toast(
        &self,
        sink_hwnd: HWND,
        alert: &BatteryAlertEvent,
        title: &str,
        body: &str,
        snooze_minutes: i32,
        vi: bool,
    ) -> bool {
        let snooze_txt = if vi {
            format!("Nhắc lại sau {} phút", snooze_minutes)
        } else {
            format!("Remind in {} min", snooze_minutes)
        };
        let mute_txt = if vi {
            "Tắt báo thiết bị này"
        } else {
            "Mute this device"
        };
        let esc_title = xml_escape(title);
        let esc_body = xml_escape(body);
        let esc_id = percent_encode(&alert.device_id);
        let clamped_pct = alert.battery_percent.clamp(0, 100);
        let progress_val = format!("{:.2}", clamped_pct as f32 / 100.0);
        let progress_status = match alert.severity {
            AlertSeverity::Critical => if vi { "Mức pin cực yếu" } else { "Critical level" },
            AlertSeverity::Full => if vi { "Đã sạc đầy" } else { "Fully charged" },
            AlertSeverity::Low => if vi { "Mức pin còn lại" } else { "Battery remaining" },
        };

        let actions_xml = if alert.severity == AlertSeverity::Full {
            String::new()
        } else {
            format!(
                r#"<actions>
                     <action content="{}" arguments="action=snooze&amp;deviceId={}" activationType="foreground" />
                     <action content="{}" arguments="action=mute&amp;deviceId={}" activationType="foreground" />
                   </actions>"#,
                xml_escape(&snooze_txt),
                esc_id,
                xml_escape(mute_txt),
                esc_id
            )
        };

        let xml = format!(
            r#"<toast launch="action=open&amp;deviceId={}">
                 <visual>
                   <binding template="ToastGeneric">
                     <text>{}</text>
                     <text>{}</text>
                     <progress value="{}" valueStringOverride="{}%" status="{}" />
                   </binding>
                 </visual>
                 {}
               </toast>"#,
            esc_id,
            esc_title,
            esc_body,
            progress_val,
            clamped_pct,
            xml_escape(progress_status),
            actions_xml
        );

        let Ok(doc) = XmlDocument::new() else {
            return false;
        };
        if doc.LoadXml(&HSTRING::from(xml)).is_err() {
            return false;
        }
        let Ok(toast) = ToastNotification::CreateToastNotification(&doc) else {
            return false;
        };

        let pending = self.pending_actions.clone();
        let hwnd_val = sink_hwnd.0 as usize;
        let _ = toast.Activated(&TypedEventHandler::<ToastNotification, windows::core::IInspectable>::new(
            move |_, args| {
                let mut action = ToastAction::OpenHub;
                if let Some(insp) = args.as_ref() {
                    if let Ok(ta) = insp.cast::<ToastActivatedEventArgs>() {
                        if let Ok(arg_str) = ta.Arguments() {
                            action = parse_toast_args(&arg_str.to_string());
                        }
                    }
                }
                pending.lock().unwrap_or_else(|e| e.into_inner()).push(action);
                unsafe {
                    let _ = PostMessageW(HWND(hwnd_val as *mut _), WM_APP_TOAST_ACTION, WPARAM(0), LPARAM(0));
                }
                Ok(())
            },
        ));

        let Ok(notifier) = ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(APP_USER_MODEL_ID)) else {
            return false;
        };
        notifier.Show(&toast).is_ok()
    }
}

fn parse_toast_args(args: &str) -> ToastAction {
    let mut act = None;
    let mut dev_id = None;
    for part in args.split('&') {
        if let Some((k, v)) = part.split_once('=') {
            if k == "action" {
                act = Some(v);
            } else if k == "deviceId" {
                dev_id = Some(percent_decode(v));
            }
        }
    }
    match (act, dev_id) {
        (Some("snooze"), Some(id)) if !id.is_empty() => ToastAction::Snooze(id),
        (Some("mute"), Some(id)) if !id.is_empty() => ToastAction::Mute(id),
        _ => ToastAction::OpenHub,
    }
}

fn is_quiet_hours_active() -> bool {
    unsafe { SHQueryUserNotificationState().ok() == Some(QUNS_QUIET_TIME) }
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

fn percent_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{:02X}", b));
        }
    }
    out
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3]) {
                if let Ok(val) = u8::from_str_radix(hex, 16) {
                    out.push(val);
                    i += 3;
                    continue;
                }
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}
