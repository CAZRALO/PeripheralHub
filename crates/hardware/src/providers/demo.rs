use crate::DeviceProvider;
use chrono::Utc;
use peripheral_hub_core::{
    ChargingState, ConnectionTransport, DeviceKind, EstimateConfidence, PeripheralDevice,
};
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::Arc;

pub struct DemoDeviceProvider {
    enabled: Arc<AtomicBool>,
    tick: AtomicI32,
}

impl DemoDeviceProvider {
    pub fn new(enabled: Arc<AtomicBool>) -> Self {
        Self {
            enabled,
            tick: AtomicI32::new(0),
        }
    }
}

impl DeviceProvider for DemoDeviceProvider {
    fn name(&self) -> &'static str {
        "Demo Simulator"
    }

    fn priority(&self) -> i32 {
        1
    }

    fn scan(&self) -> Vec<PeripheralDevice> {
        if !self.enabled.load(Ordering::Relaxed) {
            return Vec::new();
        }
        let t = self.tick.fetch_add(1, Ordering::Relaxed) + 1;
        let mouse_pct = (74 - (t % 12)).max(8);
        let kb_pct = (42 - ((t / 2) % 8)).max(15);
        let headset_pct = (18 + (t % 6) * 5).min(100);
        let now = Utc::now();

        vec![
            PeripheralDevice {
                id: "demo:logitech-gpx".into(),
                native_name: "Logitech G PRO X SUPERLIGHT 2".into(),
                kind: DeviceKind::Mouse,
                transport: ConnectionTransport::Dongle24GHz,
                battery_percent: Some(mouse_pct),
                charging_state: ChargingState::Discharging,
                is_connected: true,
                is_paired: true,
                is_demo: true,
                estimated_remaining_secs: Some((48.5 * 3600.0) as i64),
                drain_rate_per_hour: Some(1.5),
                estimate_confidence: EstimateConfidence::High,
                provider_name: self.name().into(),
                last_updated_utc: now,
                ..Default::default()
            },
            PeripheralDevice {
                id: "demo:keychron-q1-pro".into(),
                native_name: "Keychron Q1 Pro (QMK 2.4GHz)".into(),
                kind: DeviceKind::Keyboard,
                transport: ConnectionTransport::Dongle24GHz,
                battery_percent: Some(kb_pct),
                charging_state: ChargingState::Discharging,
                is_connected: true,
                is_paired: true,
                is_demo: true,
                estimated_remaining_secs: Some(26 * 3600),
                drain_rate_per_hour: Some(1.6),
                estimate_confidence: EstimateConfidence::Medium,
                provider_name: self.name().into(),
                last_updated_utc: now,
                ..Default::default()
            },
            PeripheralDevice {
                id: "demo:headset-bt".into(),
                native_name: "Sony WH-1000XM5 (Demo)".into(),
                kind: DeviceKind::Headset,
                transport: ConnectionTransport::BluetoothClassic,
                battery_percent: Some(headset_pct),
                charging_state: if headset_pct > 25 { ChargingState::Charging } else { ChargingState::Discharging },
                is_connected: true,
                is_paired: true,
                can_toggle_connection: true,
                is_audio_endpoint: true,
                is_demo: true,
                estimated_remaining_secs: Some((5.2 * 3600.0) as i64),
                drain_rate_per_hour: Some(3.4),
                estimate_confidence: EstimateConfidence::Medium,
                provider_name: self.name().into(),
                last_updated_utc: now,
                ..Default::default()
            },
            PeripheralDevice {
                id: "demo:xbox-offline".into(),
                native_name: "Xbox Wireless Controller (Demo)".into(),
                kind: DeviceKind::Gamepad,
                transport: ConnectionTransport::BluetoothLE,
                battery_percent: None,
                charging_state: ChargingState::Unknown,
                is_connected: false,
                is_paired: true,
                can_toggle_connection: true,
                is_demo: true,
                provider_name: self.name().into(),
                last_updated_utc: now,
                ..Default::default()
            },
        ]
    }
}
