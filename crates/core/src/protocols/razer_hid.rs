use crate::models::{ChargingState, DeviceKind};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RazerBatteryResult {
    pub percent: i32,
    pub charging_state: ChargingState,
}

const KNOWN_DEVICES: &[(u16, &str, u8, DeviceKind)] = &[
    (0x00A5, "Razer Viper V2 Pro (Wired)", 0x1F, DeviceKind::Mouse),
    (0x00A6, "Razer Viper V2 Pro (2.4GHz)", 0x1F, DeviceKind::Mouse),
    (0x00C0, "Razer Viper V3 Pro (Wired)", 0x1F, DeviceKind::Mouse),
    (0x00C1, "Razer Viper V3 Pro (2.4GHz)", 0x1F, DeviceKind::Mouse),
    (0x00B6, "Razer DeathAdder V3 Pro (Wired)", 0x1F, DeviceKind::Mouse),
    (0x00B7, "Razer DeathAdder V3 Pro (2.4GHz)", 0x1F, DeviceKind::Mouse),
    (0x007C, "Razer DeathAdder V2 Pro (Wired)", 0x3F, DeviceKind::Mouse),
    (0x007D, "Razer DeathAdder V2 Pro (2.4GHz)", 0x3F, DeviceKind::Mouse),
    (0x00AA, "Razer Basilisk V3 Pro (Wired)", 0x1F, DeviceKind::Mouse),
    (0x00AB, "Razer Basilisk V3 Pro (2.4GHz)", 0x1F, DeviceKind::Mouse),
    (0x0086, "Razer Basilisk Ultimate (Wired)", 0x1F, DeviceKind::Mouse),
    (0x0088, "Razer Basilisk Ultimate (2.4GHz)", 0x1F, DeviceKind::Mouse),
    (0x0094, "Razer Orochi V2 (2.4GHz)", 0x1F, DeviceKind::Mouse),
    (0x00AF, "Razer Cobra Pro (Wired)", 0x1F, DeviceKind::Mouse),
    (0x00B0, "Razer Cobra Pro (2.4GHz)", 0x1F, DeviceKind::Mouse),
    (0x00A7, "Razer Naga V2 Pro (Wired)", 0x1F, DeviceKind::Mouse),
    (0x00A8, "Razer Naga V2 Pro (2.4GHz)", 0x1F, DeviceKind::Mouse),
    (0x00B3, "Razer HyperPolling Wireless Dongle", 0x1F, DeviceKind::Mouse),
    (0x0090, "Razer Naga Pro (2.4GHz)", 0x1F, DeviceKind::Mouse),
    (0x007A, "Razer Viper Ultimate (Wired)", 0x3F, DeviceKind::Mouse),
    (0x007B, "Razer Viper Ultimate (2.4GHz)", 0x3F, DeviceKind::Mouse),
    (0x008A, "Razer Pro Click (2.4GHz)", 0x1F, DeviceKind::Mouse),
    (0x025A, "Razer BlackWidow V3 Pro (2.4GHz)", 0x1F, DeviceKind::Keyboard),
    (0x0279, "Razer DeathStalker V2 Pro (2.4GHz)", 0x1F, DeviceKind::Keyboard),
    (0x0528, "Razer BlackShark V2 Pro (2.4GHz)", 0x1F, DeviceKind::Headset),
    (0x0555, "Razer Barracuda Pro (2.4GHz)", 0x1F, DeviceKind::Headset),
];

pub struct RazerHidProtocol;

impl RazerHidProtocol {
    pub const VENDOR_ID: u16 = 0x1532;
    pub const REPORT_LENGTH: usize = 90;
    pub const COMMAND_CLASS_POWER: u8 = 0x07;
    pub const CMD_GET_BATTERY: u8 = 0x80;
    pub const CMD_GET_CHARGING: u8 = 0x84;

    pub fn get_device_info(product_id: u16) -> Option<(&'static str, u8, DeviceKind)> {
        KNOWN_DEVICES
            .iter()
            .find(|(pid, _, _, _)| *pid == product_id)
            .map(|(_, name, tx, kind)| (*name, *tx, *kind))
    }

    pub fn build_feature_report(
        transaction_id: u8,
        command_class: u8,
        command_id: u8,
        data_size: u8,
    ) -> [u8; 90] {
        let mut report = [0u8; 90];
        report[0] = 0x00;
        report[1] = transaction_id;
        report[5] = data_size;
        report[6] = command_class;
        report[7] = command_id;
        report[88] = Self::compute_checksum(&report);
        report
    }

    pub fn compute_checksum(report: &[u8]) -> u8 {
        let end = 88.min(report.len());
        report[2..end].iter().fold(0u8, |acc, b| acc ^ b)
    }

    pub fn parse_battery_response(response: &[u8]) -> Option<i32> {
        if response.len() < Self::REPORT_LENGTH {
            return None;
        }
        if response[0] != 0x02 {
            return None;
        }
        if response[6] != Self::COMMAND_CLASS_POWER || response[7] != Self::CMD_GET_BATTERY {
            return None;
        }
        let raw = response[9] as f64;
        Some((raw * 100.0 / 255.0).round().clamp(0.0, 100.0) as i32)
    }

    pub fn parse_charging_response(response: &[u8]) -> ChargingState {
        if response.len() < Self::REPORT_LENGTH {
            return ChargingState::Unknown;
        }
        if response[0] != 0x02 {
            return ChargingState::Unknown;
        }
        if response[6] != Self::COMMAND_CLASS_POWER || response[7] != Self::CMD_GET_CHARGING {
            return ChargingState::Unknown;
        }
        if response[9] != 0 || response[11] != 0 {
            ChargingState::Charging
        } else {
            ChargingState::Discharging
        }
    }
}
