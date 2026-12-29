use crate::models::ChargingState;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VendorBatteryResult {
    pub percent: i32,
    pub charging_state: ChargingState,
    pub voltage_millivolts: Option<i32>,
}

impl VendorBatteryResult {
    pub const fn new(percent: i32, charging_state: ChargingState) -> Self {
        Self {
            percent,
            charging_state,
            voltage_millivolts: None,
        }
    }

    pub const fn with_mv(percent: i32, charging_state: ChargingState, mv: Option<i32>) -> Self {
        Self {
            percent,
            charging_state,
            voltage_millivolts: mv,
        }
    }
}

pub struct VendorDongleProtocols;

impl VendorDongleProtocols {
    pub const STEELSERIES_VENDOR_ID: u16 = 0x1038;
    pub const CORSAIR_VENDOR_ID: u16 = 0x1B1C;
    pub const KEYCHRON_VENDOR_ID: u16 = 0x3434;
    pub const QMK_RAW_USAGE_PAGE: u16 = 0xFF60;
    pub const QMK_RAW_USAGE: u16 = 0x0061;
    pub const XENTA_BEKEN_VENDOR_ID: u16 = 0x1D57;
    pub const XENTA_BEKEN_PASSIVE_USAGE_PAGE: u16 = 0x000A;
    pub const HYPERX_VENDOR_ID: u16 = 0x0951;
    pub const HP_HYPERX_VENDOR_ID: u16 = 0x03F0;
    pub const ASUS_VENDOR_ID: u16 = 0x0B05;
    pub const COMPX_VENDOR_ID: u16 = 0x3554;
    pub const TELINK_VENDOR_ID: u16 = 0x248A;

    pub fn build_steelseries_arctis_nova_query() -> [u8; 64] {
        let mut pkt = [0u8; 64];
        pkt[1] = 0xB0;
        pkt
    }

    pub fn build_steelseries_legacy_arctis_query() -> [u8; 32] {
        let mut pkt = [0u8; 32];
        pkt[0] = 0x06;
        pkt[1] = 0x18;
        pkt
    }

    pub fn build_steelseries_mouse_query() -> [u8; 64] {
        let mut pkt = [0u8; 64];
        pkt[1] = 0xD2;
        pkt
    }

    pub fn parse_steelseries_response(data: &[u8], _product_id: u16) -> Option<VendorBatteryResult> {
        if data.len() < 4 {
            return None;
        }
        if data[0] == 0xB0 || data[1] == 0xB0 {
            let offset = if data[0] == 0xB0 { 0 } else { 1 };
            if data.len() <= offset + 3 {
                return None;
            }
            let raw_level = data[offset + 2] as i32;
            let status = data[offset + 3];
            if status == 0 {
                return None;
            }
            let percent = if raw_level <= 4 {
                raw_level * 25
            } else {
                raw_level.clamp(0, 100)
            };
            let charging = if status == 3 {
                ChargingState::Charging
            } else {
                ChargingState::Discharging
            };
            return Some(VendorBatteryResult::new(percent, charging));
        }

        if data[0] == 0x06 && data[1] == 0x18 {
            let percent = (data[2] as i32).clamp(0, 100);
            let charging = if data.len() > 3 && data[3] == 1 {
                ChargingState::Charging
            } else {
                ChargingState::Discharging
            };
            return Some(VendorBatteryResult::new(percent, charging));
        }

        if data[0] == 0xD2 || data[1] == 0xD2 || data[0] == 0x92 {
            let offset = if data[0] == 0xD2 || data[0] == 0x92 { 0 } else { 1 };
            if data.len() <= offset + 2 {
                return None;
            }
            let raw = data[offset + 2];
            let charging = (raw & 0x80) != 0;
            let percent = ((raw & 0x7F) as i32).clamp(0, 100);
            return Some(VendorBatteryResult::new(
                percent,
                if charging {
                    ChargingState::Charging
                } else {
                    ChargingState::Discharging
                },
            ));
        }

        None
    }

    pub fn build_corsair_battery_query() -> [u8; 64] {
        let mut pkt = [0u8; 64];
        pkt[1] = 0x08;
        pkt[2] = 0x02;
        pkt[3] = 0x0F;
        pkt
    }

    pub fn parse_corsair_battery_response(data: &[u8]) -> Option<VendorBatteryResult> {
        if data.len() < 6 {
            return None;
        }
        let start = if data[0] == 0x00 { 1 } else { 0 };
        if data.len() < start + 6 {
            return None;
        }
        if data[start] == 0x08 && data[start + 2] == 0x0F {
            let permille = (data[start + 3] as i32) | ((data[start + 4] as i32) << 8);
            if !(0..=1000).contains(&permille) {
                return None;
            }
            let percent = (permille as f64 / 10.0).round() as i32;
            let charging = if data.len() > start + 5 && data[start + 5] == 1 {
                ChargingState::Charging
            } else {
                ChargingState::Discharging
            };
            return Some(VendorBatteryResult::new(percent.clamp(0, 100), charging));
        }
        None
    }

    pub fn build_qmk_battery_query() -> [u8; 33] {
        let mut pkt = [0u8; 33];
        pkt[1] = 0xA4;
        pkt
    }

    pub fn parse_qmk_battery_response(data: &[u8]) -> Option<VendorBatteryResult> {
        if data.len() < 5 {
            return None;
        }
        let offset = if data[0] == 0x00 { 1 } else { 0 };
        if data.len() < offset + 5 || data[offset] != 0xA4 {
            return None;
        }
        let percent = data[offset + 1] as i32;
        if percent > 100 {
            return None;
        }
        let mv = (data[offset + 2] as i32) | ((data[offset + 3] as i32) << 8);
        let raw_state = data[offset + 4];
        if percent == 0 && mv == 0 && raw_state == 0 {
            return None;
        }
        let valid_mv = if (2500..=5000).contains(&mv) { Some(mv) } else { None };
        let charging = match raw_state {
            1 => ChargingState::Charging,
            2 => ChargingState::Full,
            0 => ChargingState::Discharging,
            _ => ChargingState::Unknown,
        };
        Some(VendorBatteryResult::with_mv(percent, charging, valid_mv))
    }

    pub fn parse_xenta_beken_passive_report(data: &[u8]) -> Option<VendorBatteryResult> {
        if data.len() < 5 || data[0] != 0x03 || data[1] != 0x8E || data[2] != 0x40 {
            return None;
        }
        let percent = data[4] as i32;
        if !(1..=100).contains(&percent) {
            return None;
        }
        let charging = if (data[3] & 0x02) != 0 {
            ChargingState::Charging
        } else if data[3] == 0x01 {
            ChargingState::Discharging
        } else {
            ChargingState::Unknown
        };
        Some(VendorBatteryResult::new(percent, charging))
    }

    pub fn build_hyperx_cloud_query() -> [u8; 20] {
        let mut pkt = [0u8; 20];
        pkt[0] = 0x06;
        pkt[1] = 0xFF;
        pkt[2] = 0xBB;
        pkt[3] = 0x02;
        pkt
    }

    pub fn build_hyperx_flight_query() -> [u8; 64] {
        let mut pkt = [0u8; 64];
        pkt[0] = 0x21;
        pkt[1] = 0xFF;
        pkt[2] = 0x05;
        pkt
    }

    pub fn parse_hyperx_response(data: &[u8]) -> Option<VendorBatteryResult> {
        if data.len() >= 8 && data[0] == 0x06 && data[1] == 0xFF && data[2] == 0xBB && data[3] == 0x02 {
            let pct = data[7] as i32;
            if !(1..=100).contains(&pct) {
                return None;
            }
            let chg = if data[6] == 1 {
                ChargingState::Charging
            } else {
                ChargingState::Discharging
            };
            return Some(VendorBatteryResult::new(pct, chg));
        }

        if data.len() >= 5 && data[0] == 0x21 && data[1] == 0xFF && data[2] == 0x05 {
            let pct = data[4] as i32;
            if !(1..=100).contains(&pct) {
                return None;
            }
            let chg = if matches!(data[3], 0x01 | 0x0F | 0x10) {
                ChargingState::Charging
            } else {
                ChargingState::Discharging
            };
            return Some(VendorBatteryResult::new(pct, chg));
        }

        None
    }

    pub fn build_asus_rog_battery_query() -> [u8; 65] {
        let mut pkt = [0u8; 65];
        pkt[1] = 0x12;
        pkt[2] = 0x07;
        pkt
    }

    pub fn parse_asus_rog_response(data: &[u8]) -> Option<VendorBatteryResult> {
        if data.len() < 5 {
            return None;
        }
        let start = if data[0] == 0x00 { 1 } else { 0 };
        if data.len() < start + 5 || data[start] != 0x12 || data[start + 1] != 0x07 {
            return None;
        }
        let state_byte = data[start + 3];
        let pct = data[start + 4] as i32;
        if pct > 100 || (pct == 0 && state_byte == 0) {
            return None;
        }
        let chg = match state_byte {
            1 => ChargingState::Charging,
            2 => ChargingState::Full,
            0 => ChargingState::Discharging,
            _ => ChargingState::Unknown,
        };
        Some(VendorBatteryResult::new(pct, chg))
    }

    pub fn build_compx_nordic_query() -> [u8; 17] {
        let mut pkt = [0u8; 17];
        pkt[0] = 0x08;
        pkt[1] = 0x04;
        pkt[16] = 0x55u8.wrapping_sub(0x04);
        pkt
    }

    pub fn parse_compx_nordic_response(data: &[u8]) -> Option<VendorBatteryResult> {
        if data.len() < 8 || data[0] != 0x08 || data[1] != 0x04 {
            return None;
        }
        let pct = data[6] as i32;
        if !(1..=100).contains(&pct) {
            return None;
        }
        let chg = if data[7] == 1 {
            ChargingState::Charging
        } else {
            ChargingState::Discharging
        };
        Some(VendorBatteryResult::new(pct, chg))
    }
}
