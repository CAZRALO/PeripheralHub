use crate::diagnostics::HardwareDiagnosticsService;
use crate::hid_transport::{
    read_battery_byte, read_bluetooth_address, read_bluetooth_cod, read_container_id,
    read_string_property, to_wide_null, OwnedDevInfoSet, DEVPKEY_DEVICE_FRIENDLY_NAME,
};
use crate::DeviceProvider;
use chrono::Utc;
use peripheral_hub_core::protocols::DeviceClassifier;
use peripheral_hub_core::{ChargingState, ConnectionTransport, DeviceKind, PeripheralDevice};
use std::collections::{HashMap, HashSet};
use windows::core::{Interface, HSTRING, PCWSTR};
use windows::Devices::Bluetooth::{BluetoothConnectionStatus, BluetoothDevice, BluetoothLEDevice};
use windows::Devices::Enumeration::DeviceInformation;
use windows::Foundation::IPropertyValue;
use windows::Win32::Devices::DeviceAndDriverInstallation::*;

pub struct BluetoothPnpBatteryProvider {
    diag: HardwareDiagnosticsService,
}

impl BluetoothPnpBatteryProvider {
    pub fn new(diag: HardwareDiagnosticsService) -> Self {
        Self { diag }
    }
}

impl DeviceProvider for BluetoothPnpBatteryProvider {
    fn name(&self) -> &'static str {
        "Bluetooth PnP"
    }

    fn priority(&self) -> i32 {
        20
    }

    fn scan(&self) -> Vec<PeripheralDevice> {
        let mut results = Vec::new();
        let pnp = read_all_pnp_battery_nodes();

        let props_vec = [
            HSTRING::from("System.Devices.Aep.IsConnected"),
            HSTRING::from("System.Devices.Aep.DeviceAddress"),
            HSTRING::from("System.Devices.Aep.ContainerId"),
            HSTRING::from("System.Devices.ContainerId"),
            HSTRING::from("System.Devices.Aep.Category"),
        ];
        let props_iter = windows_collections_iterable(&props_vec);

        let classic_sel = match BluetoothDevice::GetDeviceSelectorFromPairingState(true) {
            Ok(s) => s,
            Err(e) => {
                self.diag.log(self.name(), format!("BT Classic selector failed: {}", e));
                return results;
            }
        };
        let ble_sel = match BluetoothLEDevice::GetDeviceSelectorFromPairingState(true) {
            Ok(s) => s,
            Err(e) => {
                self.diag.log(self.name(), format!("BLE selector failed: {}", e));
                return results;
            }
        };
        let classic_conn_sel = BluetoothDevice::GetDeviceSelectorFromConnectionStatus(BluetoothConnectionStatus::Connected).ok();
        let ble_conn_sel = BluetoothLEDevice::GetDeviceSelectorFromConnectionStatus(BluetoothConnectionStatus::Connected).ok();

        let mut connected_ids = HashSet::new();
        if let Some(sel) = classic_conn_sel {
            if let Ok(op) = DeviceInformation::FindAllAsyncAqsFilter(&sel) {
                if let Ok(col) = op.get() {
                    for i in 0..col.Size().unwrap_or(0) {
                        if let Ok(info) = col.GetAt(i) {
                            if let Ok(id) = info.Id() {
                                connected_ids.insert(id.to_string().to_lowercase());
                            }
                        }
                    }
                }
            }
        }
        if let Some(sel) = ble_conn_sel {
            if let Ok(op) = DeviceInformation::FindAllAsyncAqsFilter(&sel) {
                if let Ok(col) = op.get() {
                    for i in 0..col.Size().unwrap_or(0) {
                        if let Ok(info) = col.GetAt(i) {
                            if let Ok(id) = info.Id() {
                                connected_ids.insert(id.to_string().to_lowercase());
                            }
                        }
                    }
                }
            }
        }

        let mut paired = Vec::new();
        if let Ok(ref iter) = props_iter {
            if let Ok(op) = DeviceInformation::FindAllAsyncAqsFilterAndAdditionalProperties(&classic_sel, iter) {
                if let Ok(col) = op.get() {
                    for i in 0..col.Size().unwrap_or(0) {
                        if let Ok(info) = col.GetAt(i) {
                            paired.push(info);
                        }
                    }
                }
            }
            if let Ok(op) = DeviceInformation::FindAllAsyncAqsFilterAndAdditionalProperties(&ble_sel, iter) {
                if let Ok(col) = op.get() {
                    for i in 0..col.Size().unwrap_or(0) {
                        if let Ok(info) = col.GetAt(i) {
                            paired.push(info);
                        }
                    }
                }
            }
        }

        for dev in paired {
            let Ok(name_hs) = dev.Name() else { continue };
            let name = name_hs.to_string().trim().to_string();
            if name.is_empty() {
                continue;
            }
            let dev_id = dev.Id().map(|s| s.to_string()).unwrap_or_default();
            let props = dev.Properties().ok();

            let prop_connected = props
                .as_ref()
                .and_then(|p| p.Lookup(&HSTRING::from("System.Devices.Aep.IsConnected")).ok())
                .and_then(|v| v.cast::<IPropertyValue>().ok())
                .and_then(|pv| pv.GetBoolean().ok())
                .unwrap_or(false);
            let is_connected = connected_ids.contains(&dev_id.to_lowercase()) || prop_connected;

            let container_id = props
                .as_ref()
                .and_then(|p| {
                    p.Lookup(&HSTRING::from("System.Devices.Aep.ContainerId"))
                        .or_else(|_| p.Lookup(&HSTRING::from("System.Devices.ContainerId")))
                        .ok()
                })
                .and_then(|v| v.cast::<IPropertyValue>().ok())
                .and_then(|pv| pv.GetGuid().ok())
                .filter(|g| *g != windows::core::GUID::zeroed())
                .map(|g| format!("{:?}", g).to_lowercase());

            let addr_str = props
                .as_ref()
                .and_then(|p| p.Lookup(&HSTRING::from("System.Devices.Aep.DeviceAddress")).ok())
                .and_then(|v| v.cast::<IPropertyValue>().ok())
                .and_then(|pv| pv.GetString().ok())
                .map(|s| s.to_string());

            let category = props
                .as_ref()
                .and_then(|p| p.Lookup(&HSTRING::from("System.Devices.Aep.Category")).ok())
                .and_then(|v| v.cast::<IPropertyValue>().ok())
                .and_then(|pv| {
                    let mut arr = windows::core::Array::<HSTRING>::new();
                    pv.GetStringArray(&mut arr).ok()?;
                    Some(
                        arr.iter()
                            .map(|s| s.to_string())
                            .collect::<Vec<_>>()
                            .join(","),
                    )
                });

            let bt_address = addr_str
                .as_deref()
                .and_then(parse_bt_address)
                .or_else(|| extract_bt_address_from_id(&dev_id));
            let is_ble = dev_id.to_lowercase().contains("bluetoothle");

            let mut battery: Option<i32> = None;
            let mut cod: Option<u32> = None;

            if let Some(ref cid) = container_id {
                if let Some(info) = pnp.by_container.get(cid) {
                    battery = info.battery;
                    cod = cod.or(info.cod);
                }
            }
            if battery.is_none() {
                if let Some(addr) = bt_address {
                    if let Some(info) = pnp.by_address.get(&addr) {
                        battery = info.battery;
                        cod = cod.or(info.cod);
                    }
                }
            }
            if battery.is_none() {
                if let Some(info) = pnp.by_name.get(&name.to_lowercase()) {
                    battery = info.battery;
                    cod = cod.or(info.cod);
                }
            }

            let kind = DeviceClassifier::classify_from_metadata(
                Some(&name),
                None,
                None,
                None,
                None,
                cod,
                category.as_deref(),
            );
            let is_audio = matches!(kind, DeviceKind::Headset | DeviceKind::Earbuds | DeviceKind::Speaker)
                || category
                    .as_deref()
                    .map(|c| c.to_lowercase().contains("audio"))
                    .unwrap_or(false);

            let id = match bt_address {
                Some(a) if a > 0 => format!("bt:{:012X}", a),
                _ => format!("aep:{}", dev_id),
            };

            results.push(PeripheralDevice {
                id,
                hardware_id: Some(dev_id),
                container_id,
                bluetooth_address: bt_address,
                native_name: name,
                kind,
                transport: if is_ble {
                    ConnectionTransport::BluetoothLE
                } else {
                    ConnectionTransport::BluetoothClassic
                },
                battery_percent: if is_connected { battery } else { None },
                charging_state: ChargingState::Unknown,
                is_connected,
                is_paired: true,
                can_toggle_connection: bt_address.map(|a| a > 0).unwrap_or(false),
                is_audio_endpoint: is_audio,
                provider_name: self.name().to_string(),
                last_updated_utc: Utc::now(),
                ..Default::default()
            });
        }

        let conn_count = results.iter().filter(|r| r.is_connected).count();
        let bat_count = results.iter().filter(|r| r.battery_percent.is_some()).count();
        self.diag.log(
            self.name(),
            format!("Found {} paired BT devices ({} connected, {} with PnP battery)", results.len(), conn_count, bat_count),
        );
        results
    }
}

fn windows_collections_iterable(
    items: &[HSTRING],
) -> windows::core::Result<windows::Foundation::Collections::IIterable<HSTRING>> {
    use windows::Foundation::Collections::IVector;
    // Build via PropertySet-like vector? Use windows::core::implement helper.
    let v = StringVector(items.to_vec());
    let iv: IVector<HSTRING> = v.into();
    iv.cast()
}

#[windows::core::implement(
    windows::Foundation::Collections::IIterable<HSTRING>,
    windows::Foundation::Collections::IVector<HSTRING>
)]
struct StringVector(Vec<HSTRING>);

impl windows::Foundation::Collections::IIterable_Impl<HSTRING> for StringVector_Impl {
    fn First(&self) -> windows::core::Result<windows::Foundation::Collections::IIterator<HSTRING>> {
        let it = StringIterator {
            items: self.0.clone(),
            idx: std::sync::atomic::AtomicUsize::new(0),
        };
        Ok(it.into())
    }
}

impl windows::Foundation::Collections::IVector_Impl<HSTRING> for StringVector_Impl {
    fn GetAt(&self, index: u32) -> windows::core::Result<HSTRING> {
        self.0
            .get(index as usize)
            .cloned()
            .ok_or_else(|| windows::Win32::Foundation::E_BOUNDS.into())
    }
    fn Size(&self) -> windows::core::Result<u32> {
        Ok(self.0.len() as u32)
    }
    fn GetView(&self) -> windows::core::Result<windows::Foundation::Collections::IVectorView<HSTRING>> {
        Err(windows::Win32::Foundation::E_NOTIMPL.into())
    }
    fn IndexOf(&self, value: &HSTRING, index: &mut u32) -> windows::core::Result<bool> {
        if let Some(pos) = self.0.iter().position(|x| x == value) {
            *index = pos as u32;
            Ok(true)
        } else {
            Ok(false)
        }
    }
    fn SetAt(&self, _: u32, _: &HSTRING) -> windows::core::Result<()> {
        Err(windows::Win32::Foundation::E_NOTIMPL.into())
    }
    fn InsertAt(&self, _: u32, _: &HSTRING) -> windows::core::Result<()> {
        Err(windows::Win32::Foundation::E_NOTIMPL.into())
    }
    fn RemoveAt(&self, _: u32) -> windows::core::Result<()> {
        Err(windows::Win32::Foundation::E_NOTIMPL.into())
    }
    fn Append(&self, _: &HSTRING) -> windows::core::Result<()> {
        Err(windows::Win32::Foundation::E_NOTIMPL.into())
    }
    fn RemoveAtEnd(&self) -> windows::core::Result<()> {
        Err(windows::Win32::Foundation::E_NOTIMPL.into())
    }
    fn Clear(&self) -> windows::core::Result<()> {
        Err(windows::Win32::Foundation::E_NOTIMPL.into())
    }
    fn GetMany(&self, _: u32, _: &mut [HSTRING]) -> windows::core::Result<u32> {
        Err(windows::Win32::Foundation::E_NOTIMPL.into())
    }
    fn ReplaceAll(&self, _: &[HSTRING]) -> windows::core::Result<()> {
        Err(windows::Win32::Foundation::E_NOTIMPL.into())
    }
}

#[windows::core::implement(windows::Foundation::Collections::IIterator<HSTRING>)]
struct StringIterator {
    items: Vec<HSTRING>,
    idx: std::sync::atomic::AtomicUsize,
}

impl windows::Foundation::Collections::IIterator_Impl<HSTRING> for StringIterator_Impl {
    fn Current(&self) -> windows::core::Result<HSTRING> {
        let i = self.idx.load(std::sync::atomic::Ordering::Relaxed);
        self.items
            .get(i)
            .cloned()
            .ok_or_else(|| windows::Win32::Foundation::E_BOUNDS.into())
    }
    fn HasCurrent(&self) -> windows::core::Result<bool> {
        Ok(self.idx.load(std::sync::atomic::Ordering::Relaxed) < self.items.len())
    }
    fn MoveNext(&self) -> windows::core::Result<bool> {
        let next = self.idx.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
        Ok(next < self.items.len())
    }
    fn GetMany(&self, _: &mut [HSTRING]) -> windows::core::Result<u32> {
        Err(windows::Win32::Foundation::E_NOTIMPL.into())
    }
}

#[derive(Clone, Copy)]
struct PnpBatteryInfo {
    battery: Option<i32>,
    cod: Option<u32>,
}

#[derive(Default)]
struct PnpBatteryIndex {
    by_container: HashMap<String, PnpBatteryInfo>,
    by_address: HashMap<u64, PnpBatteryInfo>,
    by_name: HashMap<String, PnpBatteryInfo>,
}

fn read_all_pnp_battery_nodes() -> PnpBatteryIndex {
    let mut index = PnpBatteryIndex::default();
    for enumerator in ["BTHENUM", "BTHLEDEVICE", "BTHLE", "HID"] {
        let wide = to_wide_null(enumerator);
        let Ok(raw_set) = (unsafe {
            SetupDiGetClassDevsW(
                None,
                PCWSTR(wide.as_ptr()),
                None,
                DIGCF_PRESENT | DIGCF_ALLCLASSES,
            )
        }) else {
            continue;
        };
        let set = OwnedDevInfoSet(raw_set);
        if set.is_valid() {
            scan_set(set.0, &mut index);
        }
    }
    index
}

fn scan_set(dev_info_set: HDEVINFO, index: &mut PnpBatteryIndex) {
    let mut dev_info = SP_DEVINFO_DATA {
        cbSize: std::mem::size_of::<SP_DEVINFO_DATA>() as u32,
        ..Default::default()
    };
    let mut i = 0u32;
    while unsafe { SetupDiEnumDeviceInfo(dev_info_set, i, &mut dev_info) }.is_ok() {
        i += 1;
        let mut battery = read_battery_byte(dev_info_set, &dev_info).map(|b| b as i32);
        let cid = read_container_id(dev_info_set, &dev_info);
        let addr = read_bluetooth_address(dev_info_set, &dev_info);
        let cod = read_bluetooth_cod(dev_info_set, &dev_info);
        let name = read_string_property(dev_info_set, &dev_info, &DEVPKEY_DEVICE_FRIENDLY_NAME);

        if battery.is_none() && cod.is_none() {
            continue;
        }
        if matches!(battery, Some(b) if b > 100) {
            battery = None;
        }

        let info = PnpBatteryInfo { battery, cod };
        if let Some(g) = cid {
            if index.by_container.get(&g).and_then(|p| p.battery).is_none() {
                index.by_container.insert(g, info);
            }
        }
        if let Some(a) = addr.filter(|&a| a > 0) {
            if index.by_address.get(&a).and_then(|p| p.battery).is_none() {
                index.by_address.insert(a, info);
            }
        }
        if let Some(n) = name.filter(|s| !s.trim().is_empty()) {
            let key = n.to_lowercase();
            if index.by_name.get(&key).and_then(|p| p.battery).is_none() {
                index.by_name.insert(key, info);
            }
        }
    }
}

fn parse_bt_address(addr: &str) -> Option<u64> {
    let clean = addr.replace([':', '-'], "");
    u64::from_str_radix(clean.trim(), 16).ok()
}

fn extract_bt_address_from_id(device_id: &str) -> Option<u64> {
    for token in device_id.split(['#', '_', '-', '&', '{', '}']) {
        let clean = token.replace(':', "");
        if clean.len() == 12 {
            if let Ok(val) = u64::from_str_radix(&clean, 16) {
                if val > 0 {
                    return Some(val);
                }
            }
        }
    }
    None
}
