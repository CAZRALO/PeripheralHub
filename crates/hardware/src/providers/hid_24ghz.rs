use crate::diagnostics::HardwareDiagnosticsService;
use crate::hid_transport::{HidEndpointInfo, HidTransport, OwnedHandle};
use crate::DeviceProvider;
use chrono::{DateTime, Utc};
use peripheral_hub_core::protocols::{
    DeviceClassifier, DeviceNameFormatter, HidppBatteryResult, LogitechHidppProtocol,
    RazerHidProtocol, VendorBatteryResult, VendorDongleProtocols,
};
use peripheral_hub_core::{ChargingState, ConnectionTransport, DeviceKind, PeripheralDevice};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub struct Hid24GHzDongleProvider {
    hid: Arc<HidTransport>,
    diag: HardwareDiagnosticsService,
    enabled: Arc<AtomicBool>,
    disposed: Arc<AtomicBool>,
    listener_epoch: Arc<Mutex<Arc<AtomicBool>>>,
    passive_cache: Arc<Mutex<HashMap<String, (VendorBatteryResult, DateTime<Utc>)>>>,
    passive_active: Arc<Mutex<HashSet<String>>>,
    on_telemetry_updated: Arc<dyn Fn() + Send + Sync>,
}

impl Hid24GHzDongleProvider {
    pub fn new(
        hid: Arc<HidTransport>,
        diag: HardwareDiagnosticsService,
        enabled: Arc<AtomicBool>,
        on_telemetry_updated: Arc<dyn Fn() + Send + Sync>,
    ) -> Self {
        Self {
            hid,
            diag,
            enabled,
            disposed: Arc::new(AtomicBool::new(false)),
            listener_epoch: Arc::new(Mutex::new(Arc::new(AtomicBool::new(false)))),
            passive_cache: Arc::new(Mutex::new(HashMap::new())),
            passive_active: Arc::new(Mutex::new(HashSet::new())),
            on_telemetry_updated,
        }
    }

    pub fn reset_passive_listeners(&self) {
        if self.disposed.load(Ordering::Relaxed) {
            return;
        }
        let mut epoch = self.listener_epoch.lock().unwrap_or_else(|e| e.into_inner());
        epoch.store(true, Ordering::Relaxed);
        *epoch = Arc::new(AtomicBool::new(false));
        self.passive_active.lock().unwrap_or_else(|e| e.into_inner()).clear();
        self.diag.log(self.name(), "Reset passive HID listeners after system power resume");
    }

    pub fn dispose(&self) {
        self.disposed.store(true, Ordering::Relaxed);
        let epoch = self.listener_epoch.lock().unwrap_or_else(|e| e.into_inner());
        epoch.store(true, Ordering::Relaxed);
    }

    fn probe_logitech_hidpp(&self, endpoints: &[HidEndpointInfo], results: &mut Vec<PeripheralDevice>) {
        let mut seen = HashSet::new();
        for ep in endpoints {
            if ep.vendor_id != LogitechHidppProtocol::VENDOR_ID
                || ep.usage_page < 0xFF00
                || !matches!(ep.input_report_length, 7 | 20 | 32 | 64)
                || !matches!(ep.output_report_length, 7 | 20 | 32 | 64)
            {
                continue;
            }
            let group_key = (ep.product_id, ep.container_id.clone(), ep.input_report_length);
            if !seen.insert(group_key) {
                continue;
            }

            let handle = HidTransport::open_read_write_overlapped(&ep.device_path);
            if !handle.is_valid() {
                continue;
            }

            let mut found_direct = false;
            for dev_idx in [0xFFu8, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06] {
                if dev_idx != 0xFF && found_direct {
                    break;
                }
                let Some(bat) = query_logitech_battery(&handle, dev_idx, ep.output_report_length as usize, ep.input_report_length as usize) else {
                    continue;
                };
                if dev_idx == 0xFF {
                    found_direct = true;
                }

                let name = query_logitech_device_name(&handle, dev_idx, ep.output_report_length as usize, ep.input_report_length as usize)
                    .or_else(|| ep.product_name.clone())
                    .unwrap_or_else(|| format!("Logitech Wireless ({:04X})", ep.product_id));
                let kind = DeviceClassifier::classify_from_metadata(
                    Some(&name),
                    Some(ep.vendor_id),
                    Some(ep.product_id),
                    None,
                    None,
                    None,
                    None,
                );
                let id = format!(
                    "hid:046D:{:04X}:{}:slot{:02X}",
                    ep.product_id,
                    ep.serial_number.as_deref().or(ep.container_id.as_deref()).unwrap_or("0"),
                    dev_idx
                );
                self.diag.log(
                    "Logitech HID++",
                    format!("{} (slot {:02X}) = {}% ({:?})", name, dev_idx, bat.percent, bat.charging_state),
                );
                results.push(PeripheralDevice {
                    id,
                    hardware_id: Some(ep.device_path.clone()),
                    container_id: ep.container_id.clone(),
                    vendor_id: Some(ep.vendor_id),
                    product_id: Some(ep.product_id),
                    serial_number: ep.serial_number.clone(),
                    native_name: name,
                    kind,
                    transport: ConnectionTransport::Dongle24GHz,
                    battery_percent: Some(bat.percent),
                    charging_state: bat.charging_state,
                    voltage_millivolts: bat.voltage_millivolts,
                    is_connected: true,
                    is_paired: true,
                    provider_name: "Logitech HID++".into(),
                    last_updated_utc: Utc::now(),
                    ..Default::default()
                });
            }
        }
    }

    fn probe_razer(&self, endpoints: &[HidEndpointInfo], results: &mut Vec<PeripheralDevice>) {
        let mut seen = HashSet::new();
        for ep in endpoints {
            if ep.vendor_id != RazerHidProtocol::VENDOR_ID || (ep.feature_report_length as usize) < RazerHidProtocol::REPORT_LENGTH {
                continue;
            }
            if !seen.insert((ep.product_id, ep.container_id.clone())) {
                continue;
            }
            let (known_name, tx_id, known_kind) = RazerHidProtocol::get_device_info(ep.product_id)
                .map(|(n, tx, k)| (Some(n), tx, k))
                .unwrap_or((None, 0x1F, DeviceKind::Generic));
            let display_name = known_name
                .map(str::to_string)
                .or_else(|| ep.product_name.clone())
                .unwrap_or_else(|| format!("Razer Wireless ({:04X})", ep.product_id));

            let handle = HidTransport::open_read_write_overlapped(&ep.device_path);
            if !handle.is_valid() {
                continue;
            }

            let req = RazerHidProtocol::build_feature_report(tx_id, RazerHidProtocol::COMMAND_CLASS_POWER, RazerHidProtocol::CMD_GET_BATTERY, 0x02);
            if !HidTransport::set_feature(&handle, &req) {
                continue;
            }
            std::thread::sleep(Duration::from_millis(25));
            let mut resp = [0u8; RazerHidProtocol::REPORT_LENGTH];
            if !HidTransport::get_feature(&handle, &mut resp) {
                continue;
            }
            let Some(percent) = RazerHidProtocol::parse_battery_response(&resp) else {
                continue;
            };

            let mut charging = ChargingState::Discharging;
            let chg_req = RazerHidProtocol::build_feature_report(tx_id, RazerHidProtocol::COMMAND_CLASS_POWER, RazerHidProtocol::CMD_GET_CHARGING, 0x02);
            if HidTransport::set_feature(&handle, &chg_req) {
                std::thread::sleep(Duration::from_millis(20));
                let mut chg_resp = [0u8; RazerHidProtocol::REPORT_LENGTH];
                if HidTransport::get_feature(&handle, &mut chg_resp) {
                    let parsed = RazerHidProtocol::parse_charging_response(&chg_resp);
                    if parsed != ChargingState::Unknown {
                        charging = parsed;
                    }
                }
            }

            let kind = if known_kind != DeviceKind::Generic {
                known_kind
            } else {
                DeviceClassifier::classify_from_metadata(Some(&display_name), Some(ep.vendor_id), Some(ep.product_id), None, None, None, None)
            };
            self.diag.log("Razer HID", format!("{} = {}% ({:?})", display_name, percent, charging));
            results.push(PeripheralDevice {
                id: format!(
                    "hid:1532:{:04X}:{}",
                    ep.product_id,
                    ep.serial_number.as_deref().or(ep.container_id.as_deref()).unwrap_or("0")
                ),
                hardware_id: Some(ep.device_path.clone()),
                container_id: ep.container_id.clone(),
                vendor_id: Some(ep.vendor_id),
                product_id: Some(ep.product_id),
                serial_number: ep.serial_number.clone(),
                native_name: display_name,
                kind,
                transport: ConnectionTransport::Dongle24GHz,
                battery_percent: Some(percent),
                charging_state: charging,
                is_connected: true,
                is_paired: true,
                provider_name: "Razer HID".into(),
                last_updated_utc: Utc::now(),
                ..Default::default()
            });
        }
    }

    fn probe_steelseries(&self, endpoints: &[HidEndpointInfo], results: &mut Vec<PeripheralDevice>) {
        let mut seen = HashSet::new();
        for ep in endpoints {
            if ep.vendor_id != VendorDongleProtocols::STEELSERIES_VENDOR_ID
                || ep.usage_page < 0xFF00
                || ep.output_report_length == 0
                || ep.input_report_length == 0
            {
                continue;
            }
            if !seen.insert((ep.product_id, ep.container_id.clone())) {
                continue;
            }
            let handle = HidTransport::open_read_write_overlapped(&ep.device_path);
            if !handle.is_valid() {
                continue;
            }
            let p1 = VendorDongleProtocols::build_steelseries_arctis_nova_query();
            let p2 = VendorDongleProtocols::build_steelseries_mouse_query();
            let p3 = VendorDongleProtocols::build_steelseries_legacy_arctis_query();
            for probe in [&p1[..], &p2[..], &p3[..]] {
                let req = pad_to_length(probe, ep.output_report_length as usize);
                let Some(resp) = HidTransport::write_and_read(&handle, &req, ep.input_report_length as usize, 200) else {
                    continue;
                };
                if let Some(parsed) = VendorDongleProtocols::parse_steelseries_response(&resp, ep.product_id) {
                    let name = ep.product_name.clone().unwrap_or_else(|| format!("SteelSeries Wireless ({:04X})", ep.product_id));
                    self.add_vendor_device(ep, results, parsed, name, "SteelSeries HID");
                    break;
                }
            }
        }
    }

    fn probe_corsair(&self, endpoints: &[HidEndpointInfo], results: &mut Vec<PeripheralDevice>) {
        let mut seen = HashSet::new();
        for ep in endpoints {
            if ep.vendor_id != VendorDongleProtocols::CORSAIR_VENDOR_ID
                || ep.usage_page < 0xFF00
                || ep.output_report_length < 64
                || ep.input_report_length < 64
            {
                continue;
            }
            if !seen.insert((ep.product_id, ep.container_id.clone())) {
                continue;
            }
            let handle = HidTransport::open_read_write_overlapped(&ep.device_path);
            if !handle.is_valid() {
                continue;
            }
            let req = pad_to_length(&VendorDongleProtocols::build_corsair_battery_query(), ep.output_report_length as usize);
            let Some(resp) = HidTransport::write_and_read(&handle, &req, ep.input_report_length as usize, 200) else {
                continue;
            };
            if let Some(parsed) = VendorDongleProtocols::parse_corsair_battery_response(&resp) {
                let name = ep.product_name.clone().unwrap_or_else(|| format!("Corsair Slipstream ({:04X})", ep.product_id));
                self.add_vendor_device(ep, results, parsed, name, "Corsair Slipstream");
            }
        }
    }

    fn probe_hyperx(&self, endpoints: &[HidEndpointInfo], results: &mut Vec<PeripheralDevice>) {
        let mut seen = HashSet::new();
        for ep in endpoints {
            if !matches!(ep.vendor_id, VendorDongleProtocols::HYPERX_VENDOR_ID | VendorDongleProtocols::HP_HYPERX_VENDOR_ID)
                || ep.usage_page < 0xFF00
                || ep.output_report_length < 20
                || ep.input_report_length < 8
            {
                continue;
            }
            if !seen.insert((ep.vendor_id, ep.product_id, ep.container_id.clone())) {
                continue;
            }
            let handle = HidTransport::open_read_write_overlapped(&ep.device_path);
            if !handle.is_valid() {
                continue;
            }
            let p1 = VendorDongleProtocols::build_hyperx_cloud_query();
            let p2 = VendorDongleProtocols::build_hyperx_flight_query();
            for probe in [&p1[..], &p2[..]] {
                let req = pad_to_length(probe, ep.output_report_length as usize);
                let Some(resp) = HidTransport::write_and_read(&handle, &req, ep.input_report_length as usize, 200) else {
                    continue;
                };
                if let Some(parsed) = VendorDongleProtocols::parse_hyperx_response(&resp) {
                    let name = ep.product_name.clone().unwrap_or_else(|| format!("HyperX Wireless ({:04X})", ep.product_id));
                    self.add_vendor_device(ep, results, parsed, name, "HyperX HID");
                    break;
                }
            }
        }
    }

    fn probe_asus_rog(&self, endpoints: &[HidEndpointInfo], results: &mut Vec<PeripheralDevice>) {
        let mut seen = HashSet::new();
        for ep in endpoints {
            if ep.vendor_id != VendorDongleProtocols::ASUS_VENDOR_ID
                || ep.usage_page < 0xFF00
                || ep.output_report_length < 64
                || ep.input_report_length < 64
            {
                continue;
            }
            if !seen.insert((ep.product_id, ep.container_id.clone())) {
                continue;
            }
            let handle = HidTransport::open_read_write_overlapped(&ep.device_path);
            if !handle.is_valid() {
                continue;
            }
            let req = pad_to_length(&VendorDongleProtocols::build_asus_rog_battery_query(), ep.output_report_length as usize);
            let Some(resp) = HidTransport::write_and_read(&handle, &req, ep.input_report_length as usize, 200) else {
                continue;
            };
            if let Some(parsed) = VendorDongleProtocols::parse_asus_rog_response(&resp) {
                let name = ep.product_name.clone().unwrap_or_else(|| format!("ASUS ROG Wireless ({:04X})", ep.product_id));
                self.add_vendor_device(ep, results, parsed, name, "ASUS ROG HID");
            }
        }
    }

    fn probe_compx_nordic(&self, endpoints: &[HidEndpointInfo], results: &mut Vec<PeripheralDevice>) {
        let mut seen = HashSet::new();
        for ep in endpoints {
            if !matches!(ep.vendor_id, VendorDongleProtocols::COMPX_VENDOR_ID | VendorDongleProtocols::TELINK_VENDOR_ID)
                || ep.usage_page < 0xFF00
                || ep.output_report_length < 17
                || ep.input_report_length < 17
            {
                continue;
            }
            if !seen.insert((ep.vendor_id, ep.product_id, ep.container_id.clone())) {
                continue;
            }
            let handle = HidTransport::open_read_write_overlapped(&ep.device_path);
            if !handle.is_valid() {
                continue;
            }
            let req = pad_to_length(&VendorDongleProtocols::build_compx_nordic_query(), ep.output_report_length as usize);
            let Some(resp) = HidTransport::write_and_read(&handle, &req, ep.input_report_length as usize, 200) else {
                continue;
            };
            if let Some(parsed) = VendorDongleProtocols::parse_compx_nordic_response(&resp) {
                let name = ep.product_name.clone().unwrap_or_else(|| format!("2.4G Wireless Mouse ({:04X}:{:04X})", ep.vendor_id, ep.product_id));
                self.add_vendor_device(ep, results, parsed, name, "CompX / Nordic HID");
            }
        }
    }

    fn probe_xenta_beken(&self, endpoints: &[HidEndpointInfo], results: &mut Vec<PeripheralDevice>) {
        let mut seen = HashSet::new();
        for ep in endpoints {
            if ep.vendor_id != VendorDongleProtocols::XENTA_BEKEN_VENDOR_ID
                || ep.usage_page != VendorDongleProtocols::XENTA_BEKEN_PASSIVE_USAGE_PAGE
                || ep.input_report_length != 5
            {
                continue;
            }
            if !seen.insert((ep.vendor_id, ep.product_id, ep.container_id.clone())) {
                continue;
            }

            let key = format!(
                "hid:{:04X}:{:04X}:{}",
                ep.vendor_id,
                ep.product_id,
                ep.serial_number.as_deref().or(ep.container_id.as_deref()).unwrap_or("0")
            );
            self.ensure_passive_listener(&key, &ep.device_path);

            let has_cached = self.passive_cache.lock().unwrap_or_else(|e| e.into_inner()).contains_key(&key);
            if !has_cached {
                if let Some(feat) = endpoints.iter().find(|s| {
                    s.vendor_id == ep.vendor_id
                        && s.product_id == ep.product_id
                        && s.container_id == ep.container_id
                        && s.usage_page == 0x000B
                        && s.feature_report_length >= 16
                }) {
                    let fh = HidTransport::open_read_write_overlapped(&feat.device_path);
                    if fh.is_valid() {
                        let mut buf = vec![0u8; feat.feature_report_length as usize];
                        buf[0] = 0x04;
                        let _ = HidTransport::get_feature(&fh, &mut buf);
                    }
                }
                for _ in 0..5 {
                    if self.passive_cache.lock().unwrap_or_else(|e| e.into_inner()).contains_key(&key) {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(50));
                }
            }

            let cached = self
                .passive_cache
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .get(&key)
                .copied()
                .filter(|(_, ts)| (Utc::now() - *ts).num_hours() <= 2);

            let has_mouse = endpoints.iter().any(|s| {
                s.vendor_id == ep.vendor_id
                    && s.product_id == ep.product_id
                    && s.container_id == ep.container_id
                    && s.usage_page == 0x0001
                    && s.usage == 0x0002
            });
            let has_kb = endpoints.iter().any(|s| {
                s.vendor_id == ep.vendor_id
                    && s.product_id == ep.product_id
                    && s.container_id == ep.container_id
                    && s.usage_page == 0x0001
                    && s.usage == 0x0006
            });
            let kind = if has_mouse {
                DeviceKind::Mouse
            } else if has_kb {
                DeviceKind::Keyboard
            } else {
                DeviceClassifier::classify_from_metadata(
                    ep.product_name.as_deref(),
                    Some(ep.vendor_id),
                    Some(ep.product_id),
                    Some(ep.usage_page),
                    Some(ep.usage),
                    None,
                    None,
                )
            };

            let raw_name = ep.product_name.as_deref().unwrap_or("").trim();
            let raw_mfr = ep.manufacturer_name.as_deref().unwrap_or("").trim();
            let mfr_brand = if !DeviceNameFormatter::is_generic_chip_manufacturer(Some(raw_mfr)) {
                Some(raw_mfr)
            } else {
                None
            };
            let name = if DeviceNameFormatter::is_generic_usb_name(Some(raw_name)) {
                match mfr_brand {
                    Some(b) => format!("{} {}", b, DeviceNameFormatter::format_generic_fallback(kind)),
                    None => DeviceNameFormatter::format_generic_fallback(kind).to_string(),
                }
            } else {
                match mfr_brand {
                    Some(b) if !raw_name.to_lowercase().contains(&b.to_lowercase()) => format!("{} {}", b, raw_name),
                    _ => raw_name.to_string(),
                }
            };

            self.diag.log(
                "2.4GHz Passive HID",
                match cached {
                    Some((bat, _)) => format!("{} = {}% ({:?})", name, bat.percent, bat.charging_state),
                    None => format!("{} = Online (awaiting passive packet)", name),
                },
            );

            results.push(PeripheralDevice {
                id: key,
                hardware_id: Some(ep.device_path.clone()),
                container_id: ep.container_id.clone(),
                vendor_id: Some(ep.vendor_id),
                product_id: Some(ep.product_id),
                serial_number: ep.serial_number.clone(),
                native_name: name,
                kind,
                transport: ConnectionTransport::Dongle24GHz,
                battery_percent: cached.map(|(b, _)| b.percent),
                charging_state: cached.map(|(b, _)| b.charging_state).unwrap_or(ChargingState::Unknown),
                is_connected: true,
                is_paired: true,
                provider_name: "2.4GHz Passive HID".into(),
                last_updated_utc: Utc::now(),
                ..Default::default()
            });
        }
    }

    fn ensure_passive_listener(&self, key: &str, device_path: &str) {
        if self.disposed.load(Ordering::Relaxed) {
            return;
        }
        let mut active = self.passive_active.lock().unwrap_or_else(|e| e.into_inner());
        if active.contains(key) {
            return;
        }
        active.insert(key.to_string());
        drop(active);

        let cancel = self.listener_epoch.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let disposed = self.disposed.clone();
        let cache = self.passive_cache.clone();
        let active_set = self.passive_active.clone();
        let diag = self.diag.clone();
        let cb = self.on_telemetry_updated.clone();
        let key_owned = key.to_string();
        let path_owned = device_path.to_string();

        std::thread::Builder::new()
            .name("hid-passive".into())
            .spawn(move || {
                let handle = HidTransport::open_read_overlapped(&path_owned);
                if handle.is_valid() {
                    while !disposed.load(Ordering::Relaxed) && !cancel.load(Ordering::Relaxed) {
                        let Some(report) = HidTransport::read_input_report_overlapped(&handle, 5, 1500) else {
                            continue;
                        };
                        if let Some(parsed) = VendorDongleProtocols::parse_xenta_beken_passive_report(&report) {
                            let changed = {
                                let mut map = cache.lock().unwrap_or_else(|e| e.into_inner());
                                let changed = map
                                    .get(&key_owned)
                                    .map(|(prev, _)| prev.percent != parsed.percent || prev.charging_state != parsed.charging_state)
                                    .unwrap_or(true);
                                map.insert(key_owned.clone(), (parsed, Utc::now()));
                                changed
                            };
                            if changed {
                                diag.log(
                                    "2.4GHz Passive HID",
                                    format!("Captured passive battery packet for {}: {}% ({:?})", key_owned, parsed.percent, parsed.charging_state),
                                );
                                cb();
                            }
                        }
                    }
                }
                active_set.lock().unwrap_or_else(|e| e.into_inner()).remove(&key_owned);
            })
            .ok();
    }

    fn probe_keychron_qmk(&self, endpoints: &[HidEndpointInfo], results: &mut Vec<PeripheralDevice>) {
        let mut seen = HashSet::new();
        for ep in endpoints {
            let is_qmk = ep.vendor_id == VendorDongleProtocols::KEYCHRON_VENDOR_ID
                || (ep.usage_page == VendorDongleProtocols::QMK_RAW_USAGE_PAGE && ep.usage == VendorDongleProtocols::QMK_RAW_USAGE);
            if !is_qmk || ep.output_report_length < 32 || ep.input_report_length < 32 {
                continue;
            }
            if !seen.insert((ep.vendor_id, ep.product_id, ep.container_id.clone())) {
                continue;
            }
            let handle = HidTransport::open_read_write_overlapped(&ep.device_path);
            if !handle.is_valid() {
                continue;
            }
            let req = pad_to_length(&VendorDongleProtocols::build_qmk_battery_query(), ep.output_report_length as usize);
            let Some(resp) = HidTransport::write_and_read(&handle, &req, ep.input_report_length as usize, 200) else {
                continue;
            };
            let parsed = VendorDongleProtocols::parse_qmk_battery_response(&resp);
            let name = ep.product_name.clone().unwrap_or_else(|| format!("Keychron / QMK ({:04X}:{:04X})", ep.vendor_id, ep.product_id));
            self.diag.log(
                "Keychron/QMK",
                match parsed {
                    Some(p) => format!("{} = {}%", name, p.percent),
                    None => format!("{} = Online (no 0xA4 telemetry)", name),
                },
            );
            results.push(PeripheralDevice {
                id: format!(
                    "hid:{:04X}:{:04X}:{}",
                    ep.vendor_id,
                    ep.product_id,
                    ep.serial_number.as_deref().or(ep.container_id.as_deref()).unwrap_or("0")
                ),
                hardware_id: Some(ep.device_path.clone()),
                container_id: ep.container_id.clone(),
                vendor_id: Some(ep.vendor_id),
                product_id: Some(ep.product_id),
                serial_number: ep.serial_number.clone(),
                native_name: name,
                kind: DeviceKind::Keyboard,
                transport: ConnectionTransport::Dongle24GHz,
                battery_percent: parsed.map(|p| p.percent),
                charging_state: parsed.map(|p| p.charging_state).unwrap_or(ChargingState::Unknown),
                voltage_millivolts: parsed.and_then(|p| p.voltage_millivolts),
                is_connected: true,
                is_paired: true,
                provider_name: if parsed.is_some() { "Keychron / QMK HID" } else { "2.4GHz USB HID" }.into(),
                last_updated_utc: Utc::now(),
                ..Default::default()
            });
        }
    }

    fn probe_generic_hid_battery(&self, endpoints: &[HidEndpointInfo], results: &mut Vec<PeripheralDevice>) {
        for ep in endpoints {
            if ep.feature_report_length == 0 || matches!(ep.usage_page, 0x01 | 0x0C) {
                continue;
            }
            if let Some(ref cid) = ep.container_id {
                if results.iter().any(|r| r.container_id.as_deref() == Some(cid.as_str())) {
                    continue;
                }
            }
            let Some(pct) = HidTransport::read_generic_hid_battery_feature(&ep.device_path, ep.feature_report_length) else {
                continue;
            };
            let name = ep.product_name.clone().unwrap_or_else(|| format!("HID Wireless Device ({:04X}:{:04X})", ep.vendor_id, ep.product_id));
            let kind = DeviceClassifier::classify_from_metadata(
                Some(&name),
                Some(ep.vendor_id),
                Some(ep.product_id),
                Some(ep.usage_page),
                Some(ep.usage),
                None,
                None,
            );
            results.push(PeripheralDevice {
                id: format!(
                    "hid:{:04X}:{:04X}:{}",
                    ep.vendor_id,
                    ep.product_id,
                    ep.serial_number.as_deref().or(ep.container_id.as_deref()).unwrap_or("0")
                ),
                hardware_id: Some(ep.device_path.clone()),
                container_id: ep.container_id.clone(),
                vendor_id: Some(ep.vendor_id),
                product_id: Some(ep.product_id),
                serial_number: ep.serial_number.clone(),
                native_name: name,
                kind,
                transport: ConnectionTransport::Dongle24GHz,
                battery_percent: Some(pct),
                charging_state: ChargingState::Unknown,
                is_connected: true,
                is_paired: true,
                provider_name: "Generic HID Battery".into(),
                last_updated_utc: Utc::now(),
                ..Default::default()
            });
        }
    }

    fn add_vendor_device(
        &self,
        ep: &HidEndpointInfo,
        results: &mut Vec<PeripheralDevice>,
        battery: VendorBatteryResult,
        name: String,
        provider_name: &str,
    ) {
        let kind = DeviceClassifier::classify_from_metadata(
            Some(&name),
            Some(ep.vendor_id),
            Some(ep.product_id),
            Some(ep.usage_page),
            Some(ep.usage),
            None,
            None,
        );
        self.diag.log(provider_name, format!("{} = {}% ({:?})", name, battery.percent, battery.charging_state));
        results.push(PeripheralDevice {
            id: format!(
                "hid:{:04X}:{:04X}:{}",
                ep.vendor_id,
                ep.product_id,
                ep.serial_number.as_deref().or(ep.container_id.as_deref()).unwrap_or("0")
            ),
            hardware_id: Some(ep.device_path.clone()),
            container_id: ep.container_id.clone(),
            vendor_id: Some(ep.vendor_id),
            product_id: Some(ep.product_id),
            serial_number: ep.serial_number.clone(),
            native_name: name,
            kind,
            transport: ConnectionTransport::Dongle24GHz,
            battery_percent: Some(battery.percent),
            charging_state: battery.charging_state,
            voltage_millivolts: battery.voltage_millivolts,
            is_connected: true,
            is_paired: true,
            provider_name: provider_name.to_string(),
            last_updated_utc: Utc::now(),
            ..Default::default()
        });
    }
}

impl DeviceProvider for Hid24GHzDongleProvider {
    fn name(&self) -> &'static str {
        "2.4GHz USB HID"
    }

    fn priority(&self) -> i32 {
        50
    }

    fn scan(&self) -> Vec<PeripheralDevice> {
        let mut results = Vec::new();
        if !self.enabled.load(Ordering::Relaxed) {
            return results;
        }
        let endpoints = self.hid.enumerate_endpoints();
        self.diag.log(self.name(), format!("Enumerated {} HID endpoints", endpoints.len()));

        self.probe_logitech_hidpp(&endpoints, &mut results);
        self.probe_razer(&endpoints, &mut results);
        self.probe_steelseries(&endpoints, &mut results);
        self.probe_corsair(&endpoints, &mut results);
        self.probe_hyperx(&endpoints, &mut results);
        self.probe_asus_rog(&endpoints, &mut results);
        self.probe_compx_nordic(&endpoints, &mut results);
        self.probe_xenta_beken(&endpoints, &mut results);
        self.probe_keychron_qmk(&endpoints, &mut results);
        self.probe_generic_hid_battery(&endpoints, &mut results);

        results
    }
}

fn query_logitech_battery(handle: &OwnedHandle, dev_idx: u8, out_len: usize, in_len: usize) -> Option<HidppBatteryResult> {
    if let Some(f4) = get_hidpp_feature_index(handle, dev_idx, LogitechHidppProtocol::FEATURE_UNIFIED_BATTERY, out_len, in_len) {
        let req = pad_to_length(
            &LogitechHidppProtocol::build_feature_call_request(dev_idx, f4, 0x01, LogitechHidppProtocol::DEFAULT_SOFTWARE_ID, 0, 0, 0),
            out_len,
        );
        if let Some(resp) = HidTransport::write_and_read(handle, &req, in_len, 220) {
            if let Some(res) = LogitechHidppProtocol::parse_unified_battery_response(&resp) {
                return Some(res);
            }
        }
    }
    if let Some(f0) = get_hidpp_feature_index(handle, dev_idx, LogitechHidppProtocol::FEATURE_BATTERY_STATUS, out_len, in_len) {
        let req = pad_to_length(
            &LogitechHidppProtocol::build_feature_call_request(dev_idx, f0, 0x00, LogitechHidppProtocol::DEFAULT_SOFTWARE_ID, 0, 0, 0),
            out_len,
        );
        if let Some(resp) = HidTransport::write_and_read(handle, &req, in_len, 220) {
            if let Some(res) = LogitechHidppProtocol::parse_battery_status_response(&resp) {
                return Some(res);
            }
        }
    }
    if let Some(f1) = get_hidpp_feature_index(handle, dev_idx, LogitechHidppProtocol::FEATURE_BATTERY_VOLTAGE, out_len, in_len) {
        let req = pad_to_length(
            &LogitechHidppProtocol::build_feature_call_request(dev_idx, f1, 0x00, LogitechHidppProtocol::DEFAULT_SOFTWARE_ID, 0, 0, 0),
            out_len,
        );
        if let Some(resp) = HidTransport::write_and_read(handle, &req, in_len, 220) {
            if let Some(res) = LogitechHidppProtocol::parse_battery_voltage_response(&resp) {
                return Some(res);
            }
        }
    }
    None
}

fn get_hidpp_feature_index(handle: &OwnedHandle, dev_idx: u8, feature_id: u16, out_len: usize, in_len: usize) -> Option<u8> {
    let req = pad_to_length(
        &LogitechHidppProtocol::build_get_feature_index_request(dev_idx, feature_id, LogitechHidppProtocol::DEFAULT_SOFTWARE_ID),
        out_len,
    );
    let resp = HidTransport::write_and_read(handle, &req, in_len, 180)?;
    LogitechHidppProtocol::parse_get_feature_index_response(&resp)
}

fn query_logitech_device_name(handle: &OwnedHandle, dev_idx: u8, out_len: usize, in_len: usize) -> Option<String> {
    let f = get_hidpp_feature_index(handle, dev_idx, LogitechHidppProtocol::FEATURE_DEVICE_NAME, out_len, in_len)?;
    let len_req = pad_to_length(
        &LogitechHidppProtocol::build_feature_call_request(dev_idx, f, 0x00, LogitechHidppProtocol::DEFAULT_SOFTWARE_ID, 0, 0, 0),
        out_len,
    );
    let len_resp = HidTransport::write_and_read(handle, &len_req, in_len, 180)?;
    if len_resp.len() < 5 || LogitechHidppProtocol::is_error_response(&len_resp) {
        return None;
    }
    let total_len = len_resp[4] as usize;
    if total_len == 0 || total_len > 64 {
        return None;
    }

    let mut out = String::new();
    let mut offset = 0usize;
    while offset < total_len {
        let chunk_req = pad_to_length(
            &LogitechHidppProtocol::build_feature_call_request(dev_idx, f, 0x01, LogitechHidppProtocol::DEFAULT_SOFTWARE_ID, offset as u8, 0, 0),
            out_len,
        );
        let Some(chunk_resp) = HidTransport::write_and_read(handle, &chunk_req, in_len, 180) else {
            break;
        };
        let Some(chunk) = LogitechHidppProtocol::parse_device_name_chunk(&chunk_resp, offset, total_len) else {
            break;
        };
        if chunk.is_empty() {
            break;
        }
        out.push_str(&chunk);
        offset += chunk_resp.len().saturating_sub(4).max(1);
    }

    let trimmed = out.trim().to_string();
    if trimmed.is_empty() { None } else { Some(trimmed) }
}

fn pad_to_length(src: &[u8], target_len: usize) -> Vec<u8> {
    if target_len == 0 || src.len() == target_len {
        return src.to_vec();
    }
    let mut dst = vec![0u8; target_len];
    let n = src.len().min(target_len);
    dst[..n].copy_from_slice(&src[..n]);
    dst
}
