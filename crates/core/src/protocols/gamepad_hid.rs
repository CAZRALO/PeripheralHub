use crate::models::ChargingState;
use crate::protocols::vendor_dongles::VendorBatteryResult;

pub struct GamepadHidProtocol;

impl GamepadHidProtocol {
    pub const SONY_VENDOR_ID: u16 = 0x054C;
    pub const DUALSENSE_PID: u16 = 0x0CE6;
    pub const DUALSENSE_EDGE_PID: u16 = 0x0DF2;
    pub const DUALSHOCK4_V1_PID: u16 = 0x05C4;
    pub const DUALSHOCK4_V2_PID: u16 = 0x09CC;

    pub const NINTENDO_VENDOR_ID: u16 = 0x057E;
    pub const SWITCH_PRO_PID: u16 = 0x2009;

    pub fn parse_dualsense_input_report(report: &[u8]) -> Option<VendorBatteryResult> {
        if report.len() < 55 {
            return None;
        }
        let status_byte = if report[0] == 0x01 && report.len() >= 54 {
            report[53]
        } else if report[0] == 0x31 && report.len() >= 55 {
            report[54]
        } else {
            return None;
        };

        let raw_level = (status_byte & 0x0F) as i32;
        let raw_state = (status_byte >> 4) & 0x0F;
        let mut percent = (raw_level * 10 + 5).clamp(0, 100);
        if raw_level >= 10 {
            percent = 100;
        }
        let charging = match raw_state {
            0x0 => ChargingState::Discharging,
            0x1 => ChargingState::Charging,
            0x2 => ChargingState::Full,
            _ => ChargingState::Unknown,
        };
        if charging == ChargingState::Full {
            percent = 100;
        }
        Some(VendorBatteryResult::new(percent, charging))
    }

    pub fn parse_dualshock4_input_report(report: &[u8]) -> Option<VendorBatteryResult> {
        if report.len() < 33 {
            return None;
        }
        let status_byte = if report[0] == 0x01 && report.len() >= 31 {
            report[30]
        } else if report[0] == 0x11 && report.len() >= 33 {
            report[32]
        } else {
            return None;
        };

        let cable_connected = (status_byte & 0x10) != 0;
        let raw_level = (status_byte & 0x0F) as i32;
        let mut percent = if cable_connected {
            (raw_level * 10).clamp(0, 100)
        } else {
            (raw_level * 10 + 5).clamp(0, 100)
        };
        if raw_level >= 10 {
            percent = 100;
        }
        let charging = if cable_connected {
            if percent >= 100 {
                ChargingState::Full
            } else {
                ChargingState::Charging
            }
        } else {
            ChargingState::Discharging
        };
        Some(VendorBatteryResult::new(percent, charging))
    }

    pub fn parse_switch_pro_input_report(report: &[u8]) -> Option<VendorBatteryResult> {
        if report.len() < 4 || !matches!(report[0], 0x21 | 0x30 | 0x3F) {
            return None;
        }
        let battery_info = report[2];
        let level_nibble = (battery_info >> 5) & 0x07;
        let charging = (battery_info & 0x10) != 0;
        let percent = match level_nibble {
            4 => 100,
            3 => 75,
            2 => 50,
            1 => 25,
            _ => 5,
        };
        Some(VendorBatteryResult::new(
            percent,
            if charging {
                ChargingState::Charging
            } else {
                ChargingState::Discharging
            },
        ))
    }
}
