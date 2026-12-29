use chrono::{Duration, Utc};
use peripheral_hub_core::storage::{JsonSettingsStore, SqliteBatteryHistoryRepository};
use peripheral_hub_core::*;
use std::fs;

#[test]
fn records_deduplicated_readings_charge_sessions_and_customizations() {
    let dir = std::env::temp_dir().join(format!("phub_test_{}", Utc::now().timestamp_nanos_opt().unwrap_or(1)));
    let _ = fs::create_dir_all(&dir);
    let repo = SqliteBatteryHistoryRepository::new(Some(dir.join("test_history.db")));
    repo.initialize().unwrap();

    let t0 = Utc::now() - Duration::hours(2);
    let make = |pct: i32, state: ChargingState, ts| PeripheralDevice {
        id: "hid:046D:C547:1".into(),
        native_name: "G PRO X".into(),
        kind: DeviceKind::Mouse,
        transport: ConnectionTransport::Dongle24GHz,
        battery_percent: Some(pct),
        charging_state: state,
        is_connected: true,
        is_paired: true,
        provider_name: "Logitech HID++".into(),
        last_updated_utc: ts,
        ..Default::default()
    };

    repo.record_reading(&make(50, ChargingState::Discharging, t0)).unwrap();
    repo.record_reading(&make(50, ChargingState::Discharging, t0 + Duration::minutes(5))).unwrap();
    repo.record_reading(&make(55, ChargingState::Charging, t0 + Duration::minutes(20))).unwrap();
    repo.record_reading(&make(95, ChargingState::Discharging, t0 + Duration::minutes(60))).unwrap();

    let history = repo.get_history("hid:046D:C547:1", Duration::days(1)).unwrap();
    assert_eq!(history.len(), 3);

    let sessions = repo.get_charge_sessions("hid:046D:C547:1", 20).unwrap();
    assert_eq!(sessions.len(), 1);
    assert_eq!(sessions[0].start_percent, 55);
    assert_eq!(sessions[0].end_percent, Some(95));
    assert!(sessions[0].ended_utc.is_some());

    repo.save_customization(&DeviceCustomization {
        device_id: "hid:046D:C547:1".into(),
        custom_name: Some("My Superlight".into()),
        custom_kind: Some(DeviceKind::Mouse),
        is_pinned: true,
        ..Default::default()
    })
    .unwrap();

    let custs = repo.get_all_customizations().unwrap();
    assert_eq!(custs["hid:046D:C547:1"].custom_name.as_deref(), Some("My Superlight"));
    assert!(custs["hid:046D:C547:1"].is_pinned);

    let csv_path = dir.join("export.csv");
    repo.export_history_csv("hid:046D:C547:1", &csv_path).unwrap();
    let csv = fs::read_to_string(&csv_path).unwrap();
    assert!(csv.contains("BatteryPercent"));
    assert!(csv.contains("95"));

    let latest = repo.get_latest_readings_map().unwrap();
    assert_eq!(latest["hid:046D:C547:1"].battery_percent, 95);

    repo.clear_all_history().unwrap();
    assert!(repo.get_history("hid:046D:C547:1", Duration::days(1)).unwrap().is_empty());
    assert!(repo.get_charge_sessions("hid:046D:C547:1", 20).unwrap().is_empty());
    assert_eq!(
        repo.get_all_customizations().unwrap()["hid:046D:C547:1"].custom_name.as_deref(),
        Some("My Superlight")
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn settings_json_compat_with_csharp_schema() {
    let csharp_json = r#"{
        "Theme": "Dark",
        "Backdrop": "Acrylic",
        "Language": "vi",
        "TrayIconStyle": "RingGauge",
        "Enable24GHzHidScan": false,
        "LowBatteryThreshold": 25,
        "TaskbarBarDisplayMode": "IconAndPercent",
        "WidgetOpacity": 0.75
    }"#;

    let parsed = deserialize_settings_compat(csharp_json).unwrap();
    assert_eq!(parsed.theme, AppThemePreference::Dark);
    assert_eq!(parsed.backdrop, BackdropPreference::Acrylic);
    assert_eq!(parsed.language, "vi");
    assert_eq!(parsed.tray_icon_style, TrayIconStyle::RingGauge);
    assert!(!parsed.enable24_ghz_hid_scan);
    assert_eq!(parsed.low_battery_threshold, 25);
    assert_eq!(parsed.taskbar_bar_display_mode, TaskbarBarDisplayMode::IconAndPercent);
    assert!((parsed.widget_opacity - 0.75).abs() < 1e-6);

    let roundtrip = serialize_settings_compat(&parsed).unwrap();
    assert!(roundtrip.contains("\"Enable24GHzHidScan\": false"));

    let dir = std::env::temp_dir().join(format!("phub_cfg_{}", Utc::now().timestamp_nanos_opt().unwrap_or(2)));
    let store = JsonSettingsStore::new(Some(dir.join("settings.json")));
    store.save(&parsed);
    let loaded = store.load();
    assert_eq!(loaded.language, "vi");
    assert_eq!(loaded.low_battery_threshold, 25);
    let _ = fs::remove_dir_all(&dir);
}
