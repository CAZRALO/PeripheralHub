use crate::diagnostics::HardwareDiagnosticsService;
use crate::DeviceProvider;
use chrono::Utc;
use peripheral_hub_core::protocols::DeviceClassifier;
use peripheral_hub_core::{ChargingState, ConnectionTransport, DeviceKind, PeripheralDevice};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use windows::core::Interface;
use windows::Devices::Bluetooth::GenericAttributeProfile::{
    GattCharacteristicUuids, GattCommunicationStatus, GattServiceUuids,
};
use windows::Devices::Bluetooth::{BluetoothCacheMode, BluetoothConnectionStatus, BluetoothLEDevice};
use windows::Devices::Enumeration::DeviceInformation;
use windows::Foundation::IAsyncInfo;
use windows::Storage::Streams::DataReader;

pub struct BleGattBatteryProvider {
    diag: HardwareDiagnosticsService,
    enabled: Arc<AtomicBool>,
}

impl BleGattBatteryProvider {
    pub fn new(diag: HardwareDiagnosticsService, enabled: Arc<AtomicBool>) -> Self {
        Self { diag, enabled }
    }
}

impl DeviceProvider for BleGattBatteryProvider {
    fn name(&self) -> &'static str {
        "BLE GATT"
    }

    fn priority(&self) -> i32 {
        35
    }

    fn scan(&self) -> Vec<PeripheralDevice> {
        let mut results = Vec::new();
        if !self.enabled.load(Ordering::Relaxed) {
            return results;
        }

        let Ok(selector) = BluetoothLEDevice::GetDeviceSelectorFromConnectionStatus(BluetoothConnectionStatus::Connected) else {
            return results;
        };
        let Ok(op) = DeviceInformation::FindAllAsyncAqsFilter(&selector) else {
            return results;
        };
        let Ok(devices) = op.get() else {
            return results;
        };

        for i in 0..devices.Size().unwrap_or(0) {
            let Ok(dev_info) = devices.GetAt(i) else { continue };
            let Ok(dev_id) = dev_info.Id() else { continue };
            let dev_name = dev_info.Name().map(|n| n.to_string()).unwrap_or_default();

            if let Some(dev) = probe_ble_device(&dev_id, &dev_name, self.name()) {
                results.push(dev);
            } else {
                self.diag.log(self.name(), format!("BLE GATT probe skipped {}", dev_name));
            }
        }

        results
    }
}

fn wait_with_timeout<T: windows::core::RuntimeType>(
    op: windows::Foundation::IAsyncOperation<T>,
    timeout_ms: u64,
) -> Option<T> {
    let deadline = std::time::Instant::now() + std::time::Duration::from_millis(timeout_ms);
    let info = op.cast::<IAsyncInfo>().ok()?;
    loop {
        if let Ok(status) = info.Status() {
            match status {
                windows::Foundation::AsyncStatus::Completed => return op.GetResults().ok(),
                windows::Foundation::AsyncStatus::Error | windows::Foundation::AsyncStatus::Canceled => return None,
                _ => {}
            }
        }
        if std::time::Instant::now() >= deadline {
            let _ = info.Cancel();
            return None;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

fn probe_ble_device(dev_id: &windows::core::HSTRING, fallback_name: &str, provider_name: &str) -> Option<PeripheralDevice> {
    let ble_op = BluetoothLEDevice::FromIdAsync(dev_id).ok()?;
    let ble_dev = wait_with_timeout(ble_op, 1600)?;

    let bat_uuid = GattServiceUuids::Battery().ok()?;
    let svc_op = ble_dev
        .GetGattServicesForUuidWithCacheModeAsync(bat_uuid, BluetoothCacheMode::Cached)
        .ok()?;
    let gatt_res = wait_with_timeout(svc_op, 1600)?;
    if gatt_res.Status().ok()? != GattCommunicationStatus::Success {
        return None;
    }
    let services = gatt_res.Services().ok()?;
    if services.Size().unwrap_or(0) == 0 {
        return None;
    }
    let service = services.GetAt(0).ok()?;

    let char_uuid = GattCharacteristicUuids::BatteryLevel().ok()?;
    let chars_op = service
        .GetCharacteristicsForUuidWithCacheModeAsync(char_uuid, BluetoothCacheMode::Cached)
        .ok()?;
    let chars_res = wait_with_timeout(chars_op, 1600)?;
    if chars_res.Status().ok()? != GattCommunicationStatus::Success {
        return None;
    }
    let chars = chars_res.Characteristics().ok()?;
    if chars.Size().unwrap_or(0) == 0 {
        return None;
    }
    let ch = chars.GetAt(0).ok()?;

    let mut val_opt = ch
        .ReadValueWithCacheModeAsync(BluetoothCacheMode::Uncached)
        .ok()
        .and_then(|op| wait_with_timeout(op, 1600))
        .filter(|r| r.Status().ok() == Some(GattCommunicationStatus::Success))
        .and_then(|r| r.Value().ok())
        .filter(|b| b.Length().unwrap_or(0) > 0);

    if val_opt.is_none() {
        val_opt = ch
            .ReadValueWithCacheModeAsync(BluetoothCacheMode::Cached)
            .ok()
            .and_then(|op| wait_with_timeout(op, 1600))
            .filter(|r| r.Status().ok() == Some(GattCommunicationStatus::Success))
            .and_then(|r| r.Value().ok())
            .filter(|b| b.Length().unwrap_or(0) > 0);
    }

    let buffer = val_opt?;
    let reader = DataReader::FromBuffer(&buffer).ok()?;
    let pct = (reader.ReadByte().ok()? as i32).clamp(0, 100);

    let ble_name = ble_dev.Name().map(|s| s.to_string()).unwrap_or_default();
    let name = if ble_name.trim().is_empty() {
        fallback_name.to_string()
    } else {
        ble_name
    };
    let bt_addr = ble_dev.BluetoothAddress().ok()?;
    let kind = DeviceClassifier::classify_from_metadata(Some(&name), None, None, None, None, None, None);

    Some(PeripheralDevice {
        id: format!("bt:{:012X}", bt_addr),
        hardware_id: ble_dev.DeviceId().ok().map(|s| s.to_string()),
        bluetooth_address: Some(bt_addr),
        native_name: name,
        kind,
        transport: ConnectionTransport::BluetoothLE,
        battery_percent: Some(pct),
        charging_state: ChargingState::Unknown,
        is_connected: true,
        is_paired: true,
        can_toggle_connection: true,
        is_audio_endpoint: matches!(kind, DeviceKind::Headset | DeviceKind::Earbuds | DeviceKind::Speaker),
        provider_name: provider_name.to_string(),
        last_updated_utc: Utc::now(),
        ..Default::default()
    })
}
