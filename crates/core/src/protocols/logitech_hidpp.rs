use crate::models::{ChargingState, DeviceKind};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HidppBatteryResult {
    pub percent: i32,
    pub charging_state: ChargingState,
    pub voltage_millivolts: Option<i32>,
}

pub struct LogitechHidppProtocol;

impl LogitechHidppProtocol {
    pub const VENDOR_ID: u16 = 0x046D;
    pub const REPORT_SHORT: u8 = 0x10;
    pub const REPORT_LONG: u8 = 0x11;
    pub const SHORT_LENGTH: usize = 7;
    pub const LONG_LENGTH: usize = 20;

    pub const FEATURE_ROOT: u16 = 0x0000;
    pub const FEATURE_DEVICE_NAME: u16 = 0x0005;
    pub const FEATURE_BATTERY_STATUS: u16 = 0x1000;
    pub const FEATURE_BATTERY_VOLTAGE: u16 = 0x1001;
    pub const FEATURE_UNIFIED_BATTERY: u16 = 0x1004;

    pub const DEFAULT_SOFTWARE_ID: u8 = 0x0A;

    pub fn build_get_feature_index_request(device_index: u8, feature_id: u16, software_id: u8) -> [u8; 7] {
        [
            Self::REPORT_SHORT,
            device_index,
            0x00,
            software_id & 0x0F,
            ((feature_id >> 8) & 0xFF) as u8,
            (feature_id & 0xFF) as u8,
            0x00,
        ]
    }

    pub fn build_feature_call_request(
        device_index: u8,
        feature_index: u8,
        function_id: u8,
        software_id: u8,
        param0: u8,
        param1: u8,
        param2: u8,
    ) -> [u8; 7] {
        [
            Self::REPORT_SHORT,
            device_index,
            feature_index,
            ((function_id & 0x0F) << 4) | (software_id & 0x0F),
            param0,
            param1,
            param2,
        ]
    }

    pub fn is_error_response(frame: &[u8]) -> bool {
        frame.len() >= 7 && (frame[2] == 0x8F || frame[2] == 0xFF)
    }

    pub fn parse_get_feature_index_response(frame: &[u8]) -> Option<u8> {
        if frame.len() < 5 || Self::is_error_response(frame) {
            return None;
        }
        if frame[0] != Self::REPORT_SHORT && frame[0] != Self::REPORT_LONG {
            return None;
        }
        let idx = frame[4];
        if idx == 0 { None } else { Some(idx) }
    }

    pub fn parse_unified_battery_response(frame: &[u8]) -> Option<HidppBatteryResult> {
        if frame.len() < 7 || Self::is_error_response(frame) {
            return None;
        }
        if frame[0] != Self::REPORT_SHORT && frame[0] != Self::REPORT_LONG {
            return None;
        }
        let percent = frame[4] as i32;
        if percent > 100 {
            return None;
        }
        let mut status_byte = if frame[6] <= 4 && matches!(frame[5], 0 | 1 | 2 | 4 | 8) {
            frame[6]
        } else {
            frame[5]
        };
        if (1..=4).contains(&frame[6]) {
            status_byte = frame[6];
        }
        let charging_state = match status_byte {
            1 | 2 => ChargingState::Charging,
            3 => ChargingState::Full,
            0 => ChargingState::Discharging,
            _ => ChargingState::Unknown,
        };
        Some(HidppBatteryResult {
            percent,
            charging_state,
            voltage_millivolts: None,
        })
    }

    pub fn parse_battery_status_response(frame: &[u8]) -> Option<HidppBatteryResult> {
        if frame.len() < 7 || Self::is_error_response(frame) {
            return None;
        }
        if frame[0] != Self::REPORT_SHORT && frame[0] != Self::REPORT_LONG {
            return None;
        }
        let percent = frame[4] as i32;
        if percent == 0 && frame[5] == 0 && frame[6] == 0 {
            return None;
        }
        if percent > 100 {
            return None;
        }
        let charging_state = match frame[6] {
            1 | 2 => ChargingState::Charging,
            3 => ChargingState::Full,
            0 | 4 => ChargingState::Discharging,
            _ => ChargingState::Unknown,
        };
        Some(HidppBatteryResult {
            percent,
            charging_state,
            voltage_millivolts: None,
        })
    }

    pub fn parse_battery_voltage_response(frame: &[u8]) -> Option<HidppBatteryResult> {
        if frame.len() < 7 || Self::is_error_response(frame) {
            return None;
        }
        if frame[0] != Self::REPORT_SHORT && frame[0] != Self::REPORT_LONG {
            return None;
        }
        let mv = ((frame[4] as i32) << 8) | (frame[5] as i32);
        if !(1000..=5500).contains(&mv) {
            return None;
        }
        let is_charging = (frame[6] & 0x80) != 0;
        let charge_bits = frame[6] & 0x07;
        let charging_state = match charge_bits {
            1 | 2 => ChargingState::Charging,
            3 => ChargingState::Full,
            _ => {
                if is_charging {
                    ChargingState::Charging
                } else {
                    ChargingState::Discharging
                }
            }
        };
        Some(HidppBatteryResult {
            percent: Self::estimate_lipo_percent_from_millivolts(mv),
            charging_state,
            voltage_millivolts: Some(mv),
        })
    }

    pub fn estimate_lipo_percent_from_millivolts(mv: i32) -> i32 {
        if mv >= 4180 {
            return 100;
        }
        if mv <= 3450 {
            return 0;
        }
        if mv >= 4050 {
            return 85 + (((mv - 4050) as f64 * 15.0 / 130.0).round() as i32);
        }
        if mv >= 3850 {
            return 50 + (((mv - 3850) as f64 * 35.0 / 200.0).round() as i32);
        }
        if mv >= 3700 {
            return 20 + (((mv - 3700) as f64 * 30.0 / 150.0).round() as i32);
        }
        ((mv - 3450) as f64 * 20.0 / 250.0).round() as i32
    }

    pub fn parse_device_name_chunk(frame: &[u8], expected_offset: usize, total_length: usize) -> Option<String> {
        if frame.len() < 6 || Self::is_error_response(frame) {
            return None;
        }
        let payload_start = 4;
        let take = (frame.len() - payload_start).min(total_length.saturating_sub(expected_offset));
        if take == 0 {
            return None;
        }
        let s = String::from_utf8_lossy(&frame[payload_start..payload_start + take]);
        Some(s.trim_end_matches('\0').to_string())
    }

    pub fn map_hidpp_device_type(device_type: u8) -> DeviceKind {
        match device_type {
            0 | 2 => DeviceKind::Keyboard,
            1 | 3 | 4 | 5 => DeviceKind::Mouse,
            8 => DeviceKind::Gamepad,
            9 => DeviceKind::Stylus,
            _ => DeviceKind::Generic,
        }
    }
}
