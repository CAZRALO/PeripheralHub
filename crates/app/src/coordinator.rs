use crate::native::notifications::{NotificationService, ToastAction};
use crate::native::shortcut;
use crate::native::theme::ThemePalette;
use crate::native::tray::{TrayIconNative, WM_APP_BT_TOGGLE_DONE, WM_APP_PASSIVE_HID, WM_APP_SCAN_DONE};
use crate::native::tray_icon::TrayIconService;
use crate::render::d2d::D2DContext;
use chrono::{DateTime, Duration, Utc};
use peripheral_hub_core::services::{AlertEvaluationService, BatteryEstimateResult, BatteryEstimatorService, DeviceAggregatorService};
use peripheral_hub_core::storage::{JsonSettingsStore, SqliteBatteryHistoryRepository};
use peripheral_hub_core::*;
use peripheral_hub_hardware::providers::{
    BleGattBatteryProvider, BluetoothPnpBatteryProvider, DemoDeviceProvider, GamepadBatteryProvider,
    Hid24GHzDongleProvider,
};
use peripheral_hub_hardware::{BluetoothConnectionService, DeviceProvider, HardwareDiagnosticsService, HidTransport};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

#[derive(Clone)]
pub struct EstimateCacheEntry {
    pub pct: Option<i32>,
    pub state: ChargingState,
    pub computed_utc: DateTime<Utc>,
    pub result: BatteryEstimateResult,
}

#[derive(Clone)]
pub struct BtToggleResultEvent {
    pub device_name: String,
    pub was_connected: bool,
    pub result: ConnectionToggleResult,
}

pub struct Coordinator {
    pub settings_store: JsonSettingsStore,
    pub settings: AppSettings,
    pub palette: ThemePalette,
    pub is_vi: bool,

    pub history_repo: Arc<SqliteBatteryHistoryRepository>,
    pub diagnostics: HardwareDiagnosticsService,
    pub bt_conn: Arc<BluetoothConnectionService>,
    pub hid_24ghz: Arc<Hid24GHzDongleProvider>,
    providers: Vec<Arc<dyn DeviceProvider>>,

    pub enable_24ghz_flag: Arc<AtomicBool>,
    pub enable_ble_flag: Arc<AtomicBool>,
    pub enable_demo_flag: Arc<AtomicBool>,

    alert_eval: AlertEvaluationService,
    estimate_cache: HashMap<String, EstimateCacheEntry>,

    pub devices: Vec<PeripheralDevice>,
    pub last_scan_utc: Option<DateTime<Utc>>,
    pub is_scanning: bool,
    pub scan_count: u64,

    pub notifications: NotificationService,
    pub tray_service: TrayIconService,
    pending_scan_result: Arc<Mutex<Option<(Vec<PeripheralDevice>, Vec<BatteryAlertEvent>)>>>,
    pending_bt_result: Arc<Mutex<Option<BtToggleResultEvent>>>,
    scan_in_flight: Arc<AtomicBool>,
    sink_hwnd_val: usize,
}

impl Coordinator {
    pub fn new(sink_hwnd: HWND) -> Self {
        let settings_store = JsonSettingsStore::new(None);
        let settings = settings_store.load();
        let palette = ThemePalette::load(settings.theme);
        let is_vi = resolve_is_vietnamese(&settings.language);

        let history_repo = Arc::new(SqliteBatteryHistoryRepository::new(None));
        let _ = history_repo.initialize();
        let _ = history_repo.prune_old_logs(30);

        let diagnostics = HardwareDiagnosticsService::new();
        let hid_transport = Arc::new(HidTransport::new());
        let bt_conn = Arc::new(BluetoothConnectionService::new(diagnostics.clone()));

        let enable_24ghz_flag = Arc::new(AtomicBool::new(settings.enable24_ghz_hid_scan));
        let enable_ble_flag = Arc::new(AtomicBool::new(settings.enable_ble_gatt_probe));
        let enable_demo_flag = Arc::new(AtomicBool::new(settings.enable_demo_mode));

        let sink_val = sink_hwnd.0 as usize;
        let on_passive: Arc<dyn Fn() + Send + Sync> = Arc::new(move || unsafe {
            let _ = PostMessageW(HWND(sink_val as *mut _), WM_APP_PASSIVE_HID, WPARAM(0), LPARAM(0));
        });

        let hid_24ghz = Arc::new(Hid24GHzDongleProvider::new(
            hid_transport.clone(),
            diagnostics.clone(),
            enable_24ghz_flag.clone(),
            on_passive,
        ));

        let providers: Vec<Arc<dyn DeviceProvider>> = vec![
            hid_24ghz.clone(),
            Arc::new(GamepadBatteryProvider::new(hid_transport, diagnostics.clone())),
            Arc::new(BleGattBatteryProvider::new(diagnostics.clone(), enable_ble_flag.clone())),
            Arc::new(BluetoothPnpBatteryProvider::new(diagnostics.clone())),
            Arc::new(DemoDeviceProvider::new(enable_demo_flag.clone())),
        ];

        Self {
            settings_store,
            settings,
            palette,
            is_vi,
            history_repo,
            diagnostics,
            bt_conn,
            hid_24ghz,
            providers,
            enable_24ghz_flag,
            enable_ble_flag,
            enable_demo_flag,
            alert_eval: AlertEvaluationService::new(),
            estimate_cache: HashMap::new(),
            devices: Vec::new(),
            last_scan_utc: None,
            is_scanning: false,
            scan_count: 0,
            notifications: NotificationService::new(),
            tray_service: TrayIconService::new(),
            pending_scan_result: Arc::new(Mutex::new(None)),
            pending_bt_result: Arc::new(Mutex::new(None)),
            scan_in_flight: Arc::new(AtomicBool::new(false)),
            sink_hwnd_val: sink_val,
        }
    }

    pub fn trigger_scan(&mut self) {
        if self.scan_in_flight.swap(true, Ordering::AcqRel) {
            return;
        }
        self.is_scanning = true;

        let providers = self.providers.clone();
        let repo = self.history_repo.clone();
        let diag = self.diagnostics.clone();
        let settings_snap = self.settings.clone();
        let est_cache_snap = self.estimate_cache.clone();
        let pending = self.pending_scan_result.clone();
        let in_flight = self.scan_in_flight.clone();
        let sink_val = self.sink_hwnd_val;

        std::thread::Builder::new()
            .name("device-scan".into())
            .spawn(move || {
                let customizations = repo.get_all_customizations().unwrap_or_default();
                let latest_readings = repo.get_latest_readings_map().unwrap_or_default();

                let candidates: Vec<(i32, PeripheralDevice)> = std::thread::scope(|s| {
                    let handles: Vec<_> = providers
                        .iter()
                        .map(|p| {
                            let p = p.clone();
                            let d = diag.clone();
                            s.spawn(move || {
                                let prio = p.priority();
                                let items = p.scan();
                                if items.is_empty() && p.name() == "BLE GATT" {
                                    let _ = d;
                                }
                                items.into_iter().map(|dev| (prio, dev)).collect::<Vec<_>>()
                            })
                        })
                        .collect();

                    let mut all = Vec::new();
                    for h in handles {
                        if let Ok(mut items) = h.join() {
                            all.append(&mut items);
                        }
                    }
                    all
                });

                let agg = DeviceAggregatorService;
                let mut aggregated = agg.aggregate(candidates, &customizations, settings_snap.pinned_device_id.as_deref());
                let estimator = BatteryEstimatorService;
                let now_utc = Utc::now();

                for dev in &mut aggregated {
                    if let Some(latest) = latest_readings.get(&dev.id) {
                        dev.last_known_battery_percent = Some(latest.battery_percent);
                        dev.last_known_reading_utc = Some(latest.timestamp_utc);

                        if dev.is_connected
                            && dev.battery_percent.is_none()
                            && dev.provider_name == "2.4GHz Passive HID"
                            && (now_utc - latest.timestamp_utc) <= Duration::hours(4)
                        {
                            dev.battery_percent = Some(latest.battery_percent);
                            dev.charging_state = latest.charging_state;
                            dev.is_battery_cached = true;
                        }
                    }

                    if dev.is_connected && dev.battery_percent.is_some() && !dev.is_demo && !dev.is_battery_cached {
                        let _ = repo.record_reading(dev);
                    }

                    if !dev.is_demo && dev.is_connected && dev.battery_percent.is_some() {
                        let est = match est_cache_snap.get(&dev.id) {
                            Some(c)
                                if c.pct == dev.battery_percent
                                    && c.state == dev.charging_state
                                    && (now_utc - c.computed_utc).num_minutes() < 5 =>
                            {
                                c.result.clone()
                            }
                            _ => {
                                let hist = repo.get_history(&dev.id, Duration::days(7)).unwrap_or_default();
                                let sessions = repo.get_charge_sessions(&dev.id, 10).unwrap_or_default();
                                estimator.estimate(&hist, dev.battery_percent, dev.charging_state, Some(&sessions), Some(now_utc))
                            }
                        };
                        dev.estimated_remaining_secs = est.estimated_remaining_secs;
                        dev.drain_rate_per_hour = est.drain_rate_per_hour;
                        dev.estimate_confidence = est.confidence;
                        dev.recharge_insight = est.recharge_insight;
                    }
                }

                *pending.lock().unwrap_or_else(|e| e.into_inner()) = Some((aggregated, Vec::new()));
                in_flight.store(false, Ordering::Release);
                unsafe {
                    let _ = PostMessageW(HWND(sink_val as *mut _), WM_APP_SCAN_DONE, WPARAM(0), LPARAM(0));
                }
            })
            .ok();
    }

    pub fn consume_scan_result(&mut self, tray_native: &mut TrayIconNative, d2d: &D2DContext) -> bool {
        let Some((devices, _)) = self.pending_scan_result.lock().unwrap_or_else(|e| e.into_inner()).take() else {
            return false;
        };

        let now = Utc::now();
        for d in &devices {
            if !d.is_demo && d.is_connected && d.battery_percent.is_some() {
                self.estimate_cache.insert(
                    d.id.clone(),
                    EstimateCacheEntry {
                        pct: d.battery_percent,
                        state: d.charging_state,
                        computed_utc: now,
                        result: BatteryEstimateResult {
                            estimated_remaining_secs: d.estimated_remaining_secs,
                            drain_rate_per_hour: d.drain_rate_per_hour,
                            confidence: d.estimate_confidence,
                            recharge_insight: d.recharge_insight.clone(),
                        },
                    },
                );
            }
        }

        let live: Vec<PeripheralDevice> = devices.iter().filter(|d| !d.is_battery_cached).cloned().collect();
        let alerts = self.alert_eval.evaluate(&live, &self.settings, Some(now));
        for a in &alerts {
            self.notifications
                .send_battery_alert(tray_native, a, self.settings.snooze_minutes, self.settings.respect_quiet_hours, self.is_vi);
        }

        self.devices = devices;
        self.last_scan_utc = Some(now);
        self.is_scanning = false;
        self.scan_count += 1;

        self.refresh_tray_icon(tray_native, d2d);
        true
    }

    pub fn run_blocking_scan_for_smoke_test(&mut self) {
        let customizations = self.history_repo.get_all_customizations().unwrap_or_default();
        let mut all = Vec::new();
        for p in &self.providers {
            let prio = p.priority();
            for dev in p.scan() {
                all.push((prio, dev));
            }
        }
        let agg = DeviceAggregatorService;
        self.devices = agg.aggregate(all, &customizations, self.settings.pinned_device_id.as_deref());
        self.last_scan_utc = Some(Utc::now());
    }

    pub fn get_tray_target_device(&self) -> Option<&PeripheralDevice> {
        let with_bat: Vec<&PeripheralDevice> = self
            .devices
            .iter()
            .filter(|d| d.is_connected && !d.is_hidden && d.battery_percent.is_some())
            .collect();
        if with_bat.is_empty() {
            return self.devices.iter().find(|d| d.is_connected && !d.is_hidden);
        }
        if self.settings.tray_target_mode == TrayTargetMode::PinnedDevice {
            if let Some(ref pid) = self.settings.pinned_device_id {
                if let Some(pinned) = with_bat.iter().find(|d| d.id.eq_ignore_ascii_case(pid)) {
                    return Some(*pinned);
                }
            }
        }
        with_bat.into_iter().min_by_key(|d| d.battery_percent.unwrap_or(999))
    }

    pub fn refresh_tray_icon(&mut self, tray_native: &mut TrayIconNative, d2d: &D2DContext) {
        let connected: Vec<PeripheralDevice> = self
            .devices
            .iter()
            .filter(|d| d.is_connected && !d.is_hidden)
            .cloned()
            .collect();
        let conn_refs: Vec<&PeripheralDevice> = connected.iter().collect();
        let target = {
            let with_bat: Vec<&PeripheralDevice> = connected.iter().filter(|d| d.battery_percent.is_some()).collect();
            if with_bat.is_empty() {
                connected.first()
            } else if self.settings.tray_target_mode == TrayTargetMode::PinnedDevice {
                self.settings
                    .pinned_device_id
                    .as_deref()
                    .and_then(|pid| with_bat.iter().copied().find(|d| d.id.eq_ignore_ascii_case(pid)))
                    .or_else(|| with_bat.into_iter().min_by_key(|d| d.battery_percent.unwrap_or(999)))
            } else {
                with_bat.into_iter().min_by_key(|d| d.battery_percent.unwrap_or(999))
            }
        };
        self.tray_service.update_tray(
            tray_native,
            d2d,
            target,
            &conn_refs,
            self.settings.tray_icon_style,
            self.settings.tray_contrast_mode,
            self.palette.is_system_tray_light,
            self.settings.low_battery_threshold,
            self.settings.critical_battery_threshold,
            self.is_vi,
        );
    }

    pub fn refresh_theme_and_lang(&mut self, tray_native: &mut TrayIconNative, d2d: &D2DContext) {
        self.palette = ThemePalette::load(self.settings.theme);
        self.is_vi = resolve_is_vietnamese(&self.settings.language);
        self.refresh_tray_icon(tray_native, d2d);
    }

    pub fn apply_settings_update<F>(
        &mut self,
        tray_native: &mut TrayIconNative,
        d2d: &D2DContext,
        mutator: F,
        rescan: bool,
    ) where
        F: FnOnce(&mut AppSettings),
    {
        mutator(&mut self.settings);
        self.settings.poll_interval_seconds = self.settings.poll_interval_seconds.clamp(15, 300);
        self.settings.low_battery_threshold = self.settings.low_battery_threshold.clamp(5, 50);
        self.settings.critical_battery_threshold = self
            .settings
            .critical_battery_threshold
            .clamp(3, self.settings.low_battery_threshold);
        self.settings_store.save(&self.settings);

        self.enable_24ghz_flag.store(self.settings.enable24_ghz_hid_scan, Ordering::Relaxed);
        self.enable_ble_flag.store(self.settings.enable_ble_gatt_probe, Ordering::Relaxed);
        self.enable_demo_flag.store(self.settings.enable_demo_mode, Ordering::Relaxed);

        tray_native.set_overlay_hotkey(
            self.settings.overlay_enabled,
            self.settings.overlay_hotkey_modifiers,
            self.settings.overlay_hotkey_virtual_key,
        );
        shortcut::set_launch_at_startup(self.settings.launch_at_startup);
        self.refresh_theme_and_lang(tray_native, d2d);

        if rescan {
            self.trigger_scan();
        }
    }

    pub fn toggle_connection(&self, device: PeripheralDevice) {
        let bt = self.bt_conn.clone();
        let pending = self.pending_bt_result.clone();
        let sink_val = self.sink_hwnd_val;
        let was_connected = device.is_connected;
        let name = device.display_name().to_string();

        std::thread::Builder::new()
            .name("bt-toggle".into())
            .spawn(move || {
                let res = bt.set_connected(&device, !was_connected);
                if res.success {
                    std::thread::sleep(std::time::Duration::from_millis(650));
                }
                *pending.lock().unwrap_or_else(|e| e.into_inner()) = Some(BtToggleResultEvent {
                    device_name: name,
                    was_connected,
                    result: res,
                });
                unsafe {
                    let _ = PostMessageW(HWND(sink_val as *mut _), WM_APP_BT_TOGGLE_DONE, WPARAM(0), LPARAM(0));
                }
            })
            .ok();
    }

    pub fn consume_bt_result(&self) -> Option<BtToggleResultEvent> {
        self.pending_bt_result.lock().unwrap_or_else(|e| e.into_inner()).take()
    }

    pub fn pin_device_to_tray(&mut self, device_id: &str, tray_native: &mut TrayIconNative, d2d: &D2DContext) {
        let unpin = self
            .settings
            .pinned_device_id
            .as_deref()
            .map(|p| p.eq_ignore_ascii_case(device_id))
            .unwrap_or(false)
            && self.settings.tray_target_mode == TrayTargetMode::PinnedDevice;

        if unpin {
            self.settings.pinned_device_id = None;
            self.settings.tray_target_mode = TrayTargetMode::LowestBattery;
        } else {
            self.settings.pinned_device_id = Some(device_id.to_string());
            self.settings.tray_target_mode = TrayTargetMode::PinnedDevice;
        }

        if let Ok(mut map) = self.history_repo.get_all_customizations() {
            for existing in map.values_mut().filter(|c| c.is_pinned) {
                existing.is_pinned = false;
                let _ = self.history_repo.save_customization(existing);
            }
            if !unpin {
                let mut cust = map.remove(device_id).unwrap_or_else(|| DeviceCustomization {
                    device_id: device_id.to_string(),
                    ..Default::default()
                });
                cust.is_pinned = true;
                let _ = self.history_repo.save_customization(&cust);
            }
        }

        self.settings_store.save(&self.settings);
        self.refresh_tray_icon(tray_native, d2d);
        self.trigger_scan();
    }

    #[allow(clippy::too_many_arguments)]
    pub fn save_device_customization(
        &mut self,
        device_id: &str,
        custom_name: Option<String>,
        custom_kind: Option<DeviceKind>,
        is_hidden: Option<bool>,
        notifications_enabled: Option<bool>,
        custom_low: Option<i32>,
        custom_critical: Option<i32>,
        clear_custom_thresholds: bool,
    ) {
        let mut cust = self
            .history_repo
            .get_all_customizations()
            .ok()
            .and_then(|mut m| m.remove(device_id))
            .unwrap_or_else(|| DeviceCustomization {
                device_id: device_id.to_string(),
                ..Default::default()
            });

        cust.custom_name = custom_name.and_then(|s| {
            let t = s.trim();
            if t.is_empty() { None } else { Some(t.to_string()) }
        });
        cust.custom_kind = custom_kind;
        if let Some(h) = is_hidden {
            cust.is_hidden = h;
        }
        if let Some(n) = notifications_enabled {
            cust.notifications_enabled = n;
        }
        if clear_custom_thresholds {
            cust.custom_low_threshold = None;
            cust.custom_critical_threshold = None;
        } else {
            if let Some(l) = custom_low {
                cust.custom_low_threshold = Some(l);
            }
            if let Some(c) = custom_critical {
                cust.custom_critical_threshold = Some(c);
            }
        }
        let _ = self.history_repo.save_customization(&cust);
        self.trigger_scan();
    }

    pub fn snooze_device(&mut self, device_id: &str) {
        let mut cust = self
            .history_repo
            .get_all_customizations()
            .ok()
            .and_then(|mut m| m.remove(device_id))
            .unwrap_or_else(|| DeviceCustomization {
                device_id: device_id.to_string(),
                ..Default::default()
            });
        cust.snooze_until_utc = Some(Utc::now() + Duration::minutes(self.settings.snooze_minutes as i64));
        let _ = self.history_repo.save_customization(&cust);
        self.alert_eval.clear_device_state(device_id);
        self.trigger_scan();
    }

    pub fn clear_snooze(&mut self, device_id: &str) {
        if let Ok(mut map) = self.history_repo.get_all_customizations() {
            if let Some(mut cust) = map.remove(device_id) {
                cust.snooze_until_utc = None;
                let _ = self.history_repo.save_customization(&cust);
                self.alert_eval.clear_device_state(device_id);
                self.trigger_scan();
            }
        }
    }

    pub fn set_device_notifications(&mut self, device_id: &str, enabled: bool) {
        let mut cust = self
            .history_repo
            .get_all_customizations()
            .ok()
            .and_then(|mut m| m.remove(device_id))
            .unwrap_or_else(|| DeviceCustomization {
                device_id: device_id.to_string(),
                ..Default::default()
            });
        cust.notifications_enabled = enabled;
        let _ = self.history_repo.save_customization(&cust);
        self.trigger_scan();
    }

    pub fn clear_battery_history(&mut self) {
        self.estimate_cache.clear();
        let _ = self.history_repo.clear_all_history();
        self.trigger_scan();
    }

    pub fn reset_defaults(&mut self, tray_native: &mut TrayIconNative, d2d: &D2DContext) {
        let fresh = AppSettings::default();
        self.apply_settings_update(tray_native, d2d, |s| *s = fresh, true);
    }

    pub fn handle_toast_actions(&mut self) -> bool {
        let mut open_hub = false;
        for act in self.notifications.take_pending_actions() {
            match act {
                ToastAction::Snooze(id) => self.snooze_device(&id),
                ToastAction::Mute(id) => self.set_device_notifications(&id, false),
                ToastAction::OpenHub => open_hub = true,
            }
        }
        open_hub
    }
}

pub fn resolve_is_vietnamese(lang: &str) -> bool {
    match lang.to_lowercase().as_str() {
        "vi" => true,
        "en" => false,
        _ => {
            let mut buf = [0u16; 85];
            let len = unsafe { windows::Win32::Globalization::GetUserDefaultLocaleName(&mut buf) };
            if len > 0 {
                let s = String::from_utf16_lossy(&buf[..len as usize]).to_lowercase();
                s.starts_with("vi")
            } else {
                false
            }
        }
    }
}
