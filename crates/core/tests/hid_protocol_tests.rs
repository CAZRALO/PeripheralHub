use peripheral_hub_core::protocols::*;
use peripheral_hub_core::{ChargingState, DeviceKind};

#[test]
fn logitech_build_feature_request_and_parse_unified_battery() {
    let req = LogitechHidppProtocol::build_get_feature_index_request(
        0x01,
        LogitechHidppProtocol::FEATURE_UNIFIED_BATTERY,
        LogitechHidppProtocol::DEFAULT_SOFTWARE_ID,
    );
    assert_eq!(req[0], LogitechHidppProtocol::REPORT_SHORT);
    assert_eq!(req[1], 0x01);
    assert_eq!(req[4], 0x10);
    assert_eq!(req[5], 0x04);

    let idx_resp = [0x10u8, 0x01, 0x00, 0x0A, 0x07, 0x00, 0x00];
    assert_eq!(LogitechHidppProtocol::parse_get_feature_index_response(&idx_resp), Some(0x07));

    let mut bat_resp = [0u8; 20];
    bat_resp[0] = 0x11;
    bat_resp[1] = 0x01;
    bat_resp[2] = 0x07;
    bat_resp[3] = 0x1A;
    bat_resp[4] = 78;
    bat_resp[6] = 0x01;
    let parsed = LogitechHidppProtocol::parse_unified_battery_response(&bat_resp).unwrap();
    assert_eq!(parsed.percent, 78);
    assert_eq!(parsed.charging_state, ChargingState::Charging);
}

#[test]
fn logitech_legacy_battery_status_and_voltage_curve() {
    let status_resp = [0x10u8, 0x02, 0x05, 0x0A, 64, 50, 0x00];
    let parsed_status = LogitechHidppProtocol::parse_battery_status_response(&status_resp).unwrap();
    assert_eq!(parsed_status.percent, 64);
    assert_eq!(parsed_status.charging_state, ChargingState::Discharging);

    let volt_resp = [0x10u8, 0xFF, 0x04, 0x0A, 0x0F, 0xD2, 0x00];
    let parsed_volt = LogitechHidppProtocol::parse_battery_voltage_response(&volt_resp).unwrap();
    assert_eq!(parsed_volt.voltage_millivolts, Some(4050));
    assert_eq!(parsed_volt.percent, 85);
}

#[test]
fn razer_90byte_feature_report_checksum_and_parse() {
    let req = RazerHidProtocol::build_feature_report(
        0x1F,
        RazerHidProtocol::COMMAND_CLASS_POWER,
        RazerHidProtocol::CMD_GET_BATTERY,
        0x02,
    );
    assert_eq!(req.len(), 90);
    assert_eq!(req[1], 0x1F);
    assert_eq!(req[5], 0x02);
    assert_eq!(req[6], 0x07);
    assert_eq!(req[7], 0x80);
    assert_eq!(req[88], 0x85);

    let mut resp = [0u8; 90];
    resp[0] = 0x02;
    resp[6] = 0x07;
    resp[7] = 0x80;
    resp[9] = 204;
    assert_eq!(RazerHidProtocol::parse_battery_response(&resp), Some(80));

    let mut chg_resp = [0u8; 90];
    chg_resp[0] = 0x02;
    chg_resp[6] = 0x07;
    chg_resp[7] = 0x84;
    chg_resp[11] = 0x01;
    assert_eq!(RazerHidProtocol::parse_charging_response(&chg_resp), ChargingState::Charging);
}

#[test]
fn steelseries_corsair_keychron_qmk_parsers() {
    let ss = VendorDongleProtocols::parse_steelseries_response(&[0xB0, 0x00, 0x03, 0x01], 0x2202).unwrap();
    assert_eq!(ss.percent, 75);
    assert_eq!(ss.charging_state, ChargingState::Discharging);

    let corsair = VendorDongleProtocols::parse_corsair_battery_response(&[0x08, 0x02, 0x0F, 0x57, 0x03, 0x00]).unwrap();
    assert_eq!(corsair.percent, 86);

    let qmk = VendorDongleProtocols::build_qmk_battery_query();
    assert_eq!(qmk[1], 0xA4);
    let parsed_qmk = VendorDongleProtocols::parse_qmk_battery_response(&[0x00, 0xA4, 92, 0x18, 0x10, 0x01]).unwrap();
    assert_eq!(parsed_qmk.percent, 92);
    assert_eq!(parsed_qmk.voltage_millivolts, Some(4120));
    assert_eq!(parsed_qmk.charging_state, ChargingState::Charging);

    assert!(VendorDongleProtocols::parse_qmk_battery_response(&[0x00, 0xA4, 0, 0, 0, 0, 0]).is_none());
}

#[test]
fn xenta_beken_passive_24ghz_parser() {
    let disch = VendorDongleProtocols::parse_xenta_beken_passive_report(&[0x03, 0x8E, 0x40, 0x01, 0x52]).unwrap();
    assert_eq!(disch.percent, 82);
    assert_eq!(disch.charging_state, ChargingState::Discharging);

    let chg = VendorDongleProtocols::parse_xenta_beken_passive_report(&[0x03, 0x8E, 0x40, 0x02, 0x64]).unwrap();
    assert_eq!(chg.percent, 100);
    assert_eq!(chg.charging_state, ChargingState::Charging);

    assert!(VendorDongleProtocols::parse_xenta_beken_passive_report(&[0x03, 0x8E, 0x40, 0x01, 0x00]).is_none());
}

#[test]
fn hyperx_asus_rog_compx_nordic_parsers() {
    let hx_cloud_q = VendorDongleProtocols::build_hyperx_cloud_query();
    assert_eq!(hx_cloud_q.len(), 20);
    let hx_cloud_res = VendorDongleProtocols::parse_hyperx_response(&[0x06, 0xFF, 0xBB, 0x02, 0x00, 0x00, 0x01, 88]).unwrap();
    assert_eq!(hx_cloud_res.percent, 88);
    assert_eq!(hx_cloud_res.charging_state, ChargingState::Charging);

    let hx_flight_res = VendorDongleProtocols::parse_hyperx_response(&[0x21, 0xFF, 0x05, 0x00, 67]).unwrap();
    assert_eq!(hx_flight_res.percent, 67);
    assert_eq!(hx_flight_res.charging_state, ChargingState::Discharging);

    let asus_q = VendorDongleProtocols::build_asus_rog_battery_query();
    assert_eq!(asus_q.len(), 65);
    let asus_res = VendorDongleProtocols::parse_asus_rog_response(&[0x00, 0x12, 0x07, 0x00, 0x01, 74]).unwrap();
    assert_eq!(asus_res.percent, 74);
    assert_eq!(asus_res.charging_state, ChargingState::Charging);
    assert!(VendorDongleProtocols::parse_asus_rog_response(&[0x00, 0x12, 0x07, 0x00, 0x00, 0x00]).is_none());

    let compx_q = VendorDongleProtocols::build_compx_nordic_query();
    assert_eq!(compx_q[16], 0x51);
    let compx_res = VendorDongleProtocols::parse_compx_nordic_response(&[0x08, 0x04, 0, 0, 0, 0, 91, 0x00]).unwrap();
    assert_eq!(compx_res.percent, 91);
    assert_eq!(compx_res.charging_state, ChargingState::Discharging);
    assert!(VendorDongleProtocols::parse_compx_nordic_response(&[0x08, 0x04, 0, 0, 0, 0, 0x00, 0x00]).is_none());
}

#[test]
fn gamepad_hid_dualsense_ds4_switch_pro() {
    let mut ds_bt = [0u8; 78];
    ds_bt[0] = 0x31;
    ds_bt[54] = 0x16;
    let ds_res = GamepadHidProtocol::parse_dualsense_input_report(&ds_bt).unwrap();
    assert_eq!(ds_res.percent, 65);
    assert_eq!(ds_res.charging_state, ChargingState::Charging);

    let mut ds4_usb = [0u8; 64];
    ds4_usb[0] = 0x01;
    ds4_usb[30] = 0x07;
    let ds4_res = GamepadHidProtocol::parse_dualshock4_input_report(&ds4_usb).unwrap();
    assert_eq!(ds4_res.percent, 75);
    assert_eq!(ds4_res.charging_state, ChargingState::Discharging);

    let sw = [0x30u8, 0x00, 0x60, 0x00];
    let sw_res = GamepadHidProtocol::parse_switch_pro_input_report(&sw).unwrap();
    assert_eq!(sw_res.percent, 75);
}

#[test]
fn device_classifier_identifies_common_peripherals() {
    let c = |n| DeviceClassifier::classify_from_metadata(Some(n), None, None, None, None, None, None);
    assert_eq!(c("soundcore Liberty 5"), DeviceKind::Earbuds);
    assert_eq!(c("G PRO X SUPERLIGHT 2"), DeviceKind::Mouse);
    assert_eq!(c("Keychron Q1 Pro"), DeviceKind::Keyboard);
    assert_eq!(c("DualSense Wireless Controller"), DeviceKind::Gamepad);
    assert_eq!(c("HyperX Cloud III Wireless"), DeviceKind::Headset);
    assert_eq!(c("VXE R1 Pro Max"), DeviceKind::Mouse);
    assert_eq!(c("AULA F75"), DeviceKind::Keyboard);
}
