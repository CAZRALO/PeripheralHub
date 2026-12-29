use crate::diagnostics::HardwareDiagnosticsService;
use crate::hid_transport::HidTransport;
use crate::DeviceProvider;
use chrono::Utc;
use peripheral_hub_core::protocols::GamepadHidProtocol;
use peripheral_hub_core::{ChargingState, ConnectionTransport, DeviceKind, PeripheralDevice};
use std::collections::HashSet;
use std::sync::Arc;
use windows::Gaming::Input::Gamepad;
use windows::System::Power::BatteryStatus;
use windows::Win32::UI::Input::XboxController::{
    XInputGetBatteryInformation, BATTERY_DEVTYPE_GAMEPAD, BATTERY_LEVEL_FULL, BATTERY_LEVEL_LOW,
    BATTERY_LEVEL_MEDIUM, BATTERY_TYPE_DISCONNECTED, BATTERY_TYPE_WIRED, XINPUT_BATTERY_INFORMATION,
};

pub struct GamepadBatteryProvider {
    hid: Arc<HidTransport>,
    diag: HardwareDiagnosticsService,
}

impl GamepadBatteryProvider {
    pub fn new(hid: Arc<HidTransport>, diag: HardwareDiagnosticsService) -> Self {
        Self { hid, diag }
    }
}

impl DeviceProvider for GamepadBatteryProvider {
    fn name(&self) -> &'static str {
        "Gamepad Telemetry"
    }

    fn priority(&self) -> i32 {
        40
    }

    fn scan(&self) -> Vec<PeripheralDevice> {
        let mut results = Vec::new();

        // 1. Windows.Gaming.Input
        match Gamepad::Gamepads() {
            Ok(gamepads) => {
                for i in 0..gamepads.Size().unwrap_or(0) {
                    let Ok(gp) = gamepads.GetAt(i) else { continue };
                    let mut percent = None;
                    let mut charging = ChargingState::Unknown;

                    if let Ok(report) = gp.TryGetBatteryReport() {
                        if let (Ok(full_ref), Ok(rem_ref)) = (
                            report.FullChargeCapacityInMilliwattHours(),
                            report.RemainingCapacityInMilliwattHours(),
                        ) {
                            let full = full_ref.Value().unwrap_or(0);
                            let rem = rem_ref.Value().unwrap_or(0);
                            if full > 0 {
                                let pct = ((rem as f64 * 100.0 / full as f64).round() as i32).clamp(0, 100);
                                percent = Some(pct);
                                charging = match report.Status().ok() {
                                    Some(BatteryStatus::Charging) => ChargingState::Charging,
                                    Some(BatteryStatus::Discharging) => ChargingState::Discharging,
                                    Some(BatteryStatus::Idle) => {
                                        if pct >= 99 { ChargingState::Full } else { ChargingState::Discharging }
                                    }
                                    _ => ChargingState::Unknown,
                                };
                            }
                        }
                    }

                    results.push(PeripheralDevice {
                        id: format!("gamepad:wgi:{}", i),
                        native_name: format!("Xbox Wireless Controller #{}", i + 1),
                        kind: DeviceKind::Gamepad,
                        transport: ConnectionTransport::XboxWireless,
                        battery_percent: percent,
                        charging_state: charging,
                        is_connected: true,
                        is_paired: true,
                        provider_name: "Windows.Gaming.Input".into(),
                        last_updated_utc: Utc::now(),
                        ..Default::default()
                    });
                }
            }
            Err(e) => {
                self.diag.log(self.name(), format!("WGI Gamepad query skipped: {}", e));
            }
        }

        // 2. XInput fallback
        if results.is_empty() {
            for user in 0..4u32 {
                let mut info = XINPUT_BATTERY_INFORMATION::default();
                if unsafe { XInputGetBatteryInformation(user, BATTERY_DEVTYPE_GAMEPAD, &mut info) } == 0
                    && info.BatteryType != BATTERY_TYPE_DISCONNECTED
                {
                    let pct = match info.BatteryLevel {
                        BATTERY_LEVEL_FULL => 100,
                        BATTERY_LEVEL_MEDIUM => 65,
                        BATTERY_LEVEL_LOW => 25,
                        _ => 5,
                    };
                    let wired = info.BatteryType == BATTERY_TYPE_WIRED;
                    results.push(PeripheralDevice {
                        id: format!("gamepad:xinput:{}", user),
                        native_name: format!("Xbox Controller (Player {})", user + 1),
                        kind: DeviceKind::Gamepad,
                        transport: if wired { ConnectionTransport::Wired } else { ConnectionTransport::XboxWireless },
                        battery_percent: Some(if wired { 100 } else { pct }),
                        charging_state: if wired { ChargingState::Charging } else { ChargingState::Discharging },
                        is_connected: true,
                        is_paired: true,
                        provider_name: "XInput".into(),
                        last_updated_utc: Utc::now(),
                        ..Default::default()
                    });
                }
            }
        }

        // 3. Sony DualSense / DS4 / Switch Pro over HID
        let mut seen = HashSet::new();
        for ep in self.hid.enumerate_endpoints() {
            let is_sony = ep.vendor_id == GamepadHidProtocol::SONY_VENDOR_ID
                && matches!(
                    ep.product_id,
                    GamepadHidProtocol::DUALSENSE_PID
                        | GamepadHidProtocol::DUALSENSE_EDGE_PID
                        | GamepadHidProtocol::DUALSHOCK4_V1_PID
                        | GamepadHidProtocol::DUALSHOCK4_V2_PID
                );
            let is_nintendo = ep.vendor_id == GamepadHidProtocol::NINTENDO_VENDOR_ID
                && ep.product_id == GamepadHidProtocol::SWITCH_PRO_PID;
            if (!is_sony && !is_nintendo) || ep.input_report_length == 0 {
                continue;
            }
            if !seen.insert((ep.vendor_id, ep.product_id, ep.container_id.clone())) {
                continue;
            }

            let handle = HidTransport::open_read_overlapped(&ep.device_path);
            if !handle.is_valid() {
                continue;
            }
            let Some(report) = HidTransport::read_input_report_overlapped(&handle, ep.input_report_length as usize, 250) else {
                continue;
            };

            let parsed = if is_nintendo {
                GamepadHidProtocol::parse_switch_pro_input_report(&report)
            } else if matches!(ep.product_id, GamepadHidProtocol::DUALSENSE_PID | GamepadHidProtocol::DUALSENSE_EDGE_PID) {
                GamepadHidProtocol::parse_dualsense_input_report(&report)
            } else {
                GamepadHidProtocol::parse_dualshock4_input_report(&report)
            };
            let Some(bat) = parsed else { continue };

            let default_name = if is_nintendo {
                "Nintendo Switch Pro Controller"
            } else if matches!(ep.product_id, GamepadHidProtocol::DUALSENSE_PID | GamepadHidProtocol::DUALSENSE_EDGE_PID) {
                "Sony DualSense Controller"
            } else {
                "Sony DualShock 4 Controller"
            };

            results.push(PeripheralDevice {
                id: format!(
                    "gamepad:{:04X}:{:04X}:{}",
                    ep.vendor_id,
                    ep.product_id,
                    ep.serial_number.as_deref().or(ep.container_id.as_deref()).unwrap_or("0")
                ),
                hardware_id: Some(ep.device_path),
                container_id: ep.container_id,
                vendor_id: Some(ep.vendor_id),
                product_id: Some(ep.product_id),
                serial_number: ep.serial_number,
                native_name: ep.product_name.unwrap_or_else(|| default_name.to_string()),
                kind: DeviceKind::Gamepad,
                transport: if matches!(report[0], 0x31 | 0x11) {
                    ConnectionTransport::BluetoothClassic
                } else {
                    ConnectionTransport::Wired
                },
                battery_percent: Some(bat.percent),
                charging_state: bat.charging_state,
                is_connected: true,
                is_paired: true,
                provider_name: "Gamepad HID".into(),
                last_updated_utc: Utc::now(),
                ..Default::default()
            });
        }

        results
    }
}
