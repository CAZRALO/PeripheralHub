use peripheral_hub_core::protocols::{DeviceClassifier, DeviceNameFormatter};
use peripheral_hub_core::services::DeviceAggregatorService;
use peripheral_hub_core::*;
use std::collections::HashMap;

#[test]
fn deduplicates_same_bt_address_and_preserves_toggle() {
    let agg = DeviceAggregatorService;
    const ADDR: u64 = 0x7CE91348887A;
    let id = format!("bt:{:012X}", ADDR);

    let bt_pnp = PeripheralDevice {
        id: id.clone(),
        bluetooth_address: Some(ADDR),
        native_name: "soundcore Liberty 5".into(),
        kind: DeviceKind::Earbuds,
        transport: ConnectionTransport::BluetoothClassic,
        battery_percent: Some(80),
        is_connected: true,
        is_paired: true,
        can_toggle_connection: true,
        is_audio_endpoint: true,
        provider_name: "Bluetooth PnP".into(),
        ..Default::default()
    };

    let ble_gatt = PeripheralDevice {
        id: id.clone(),
        bluetooth_address: Some(ADDR),
        native_name: "soundcore Liberty 5".into(),
        kind: DeviceKind::Generic,
        transport: ConnectionTransport::BluetoothLE,
        battery_percent: Some(82),
        charging_state: ChargingState::Discharging,
        is_connected: true,
        is_paired: true,
        can_toggle_connection: true,
        provider_name: "BLE GATT".into(),
        ..Default::default()
    };

    let mut custs = HashMap::new();
    custs.insert(
        id.clone(),
        DeviceCustomization {
            device_id: id,
            custom_name: Some("Tai nghe làm việc".into()),
            is_pinned: true,
            ..Default::default()
        },
    );

    let merged = agg.aggregate(vec![(20, bt_pnp), (35, ble_gatt)], &custs, None);
    assert_eq!(merged.len(), 1);
    assert_eq!(merged[0].battery_percent, Some(82));
    assert_eq!(merged[0].effective_kind(), DeviceKind::Earbuds);
    assert!(merged[0].is_audio_endpoint);
    assert!(merged[0].is_pinned);
    assert_eq!(merged[0].display_name(), "Tai nghe làm việc");
}

#[test]
fn collapses_duplicate_disconnected_ble_entries() {
    let agg = DeviceAggregatorService;
    let d1 = PeripheralDevice {
        id: "aep:ble-1".into(),
        native_name: "AULA-SC650".into(),
        kind: DeviceKind::Mouse,
        transport: ConnectionTransport::BluetoothLE,
        is_connected: false,
        is_paired: true,
        provider_name: "Bluetooth PnP".into(),
        ..Default::default()
    };
    let d2 = PeripheralDevice {
        id: "aep:ble-2".into(),
        native_name: "AULA-SC650".into(),
        kind: DeviceKind::Mouse,
        transport: ConnectionTransport::BluetoothLE,
        is_connected: false,
        is_paired: true,
        provider_name: "Bluetooth PnP".into(),
        ..Default::default()
    };

    let merged = agg.aggregate(vec![(20, d1), (20, d2)], &HashMap::new(), None);
    assert_eq!(merged.len(), 1);
    assert_eq!(
        DeviceClassifier::classify_from_metadata(Some("soundcore Liberty 5"), None, None, None, None, None, Some("Audio.Headset")),
        DeviceKind::Earbuds
    );
}

#[test]
fn resolves_generic_24ghz_dongle_name_and_compact_label() {
    let agg = DeviceAggregatorService;
    let dongle = PeripheralDevice {
        id: "hid:1D57:FA60:0".into(),
        vendor_id: Some(0x1D57),
        product_id: Some(0xFA60),
        native_name: "2.4G Wireless Mouse".into(),
        kind: DeviceKind::Mouse,
        transport: ConnectionTransport::Dongle24GHz,
        battery_percent: Some(78),
        is_connected: true,
        is_paired: true,
        provider_name: "2.4GHz Passive HID".into(),
        ..Default::default()
    };
    let bt_sibling = PeripheralDevice {
        id: "bt:AABBCCDDEEFF".into(),
        native_name: "AULA-SC650".into(),
        kind: DeviceKind::Mouse,
        transport: ConnectionTransport::BluetoothLE,
        is_connected: false,
        is_paired: true,
        provider_name: "Bluetooth PnP".into(),
        ..Default::default()
    };

    let merged = agg.aggregate(vec![(50, dongle), (20, bt_sibling)], &HashMap::new(), None);
    assert_eq!(merged.len(), 1);
    assert_eq!(merged[0].display_name(), "AULA SC650");
    assert!(merged[0].is_dual_mode);
    assert!(merged[0].is_connected);

    assert_eq!(DeviceNameFormatter::lookup_known_usb_name(0x046D, 0xC547), Some("Logitech PRO X SUPERLIGHT"));
    assert_eq!(DeviceNameFormatter::format_compact_taskbar_name("AULA SC650", DeviceKind::Mouse, 10), "SC650");
    assert_eq!(DeviceNameFormatter::format_compact_taskbar_name("2.4G Wireless Mouse", DeviceKind::Mouse, 10), "Mouse");
    assert_eq!(DeviceNameFormatter::format_compact_taskbar_name("soundcore Liberty 5", DeviceKind::Earbuds, 10), "Liberty 5");
    assert_eq!(DeviceNameFormatter::format_compact_taskbar_name("UGREEN HiTune Max5c", DeviceKind::Earbuds, 10), "Max5c");
}
