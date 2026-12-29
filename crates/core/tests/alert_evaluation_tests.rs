use chrono::{Duration, Utc};
use peripheral_hub_core::services::AlertEvaluationService;
use peripheral_hub_core::*;

fn make_device(id: &str, pct: i32, state: ChargingState) -> PeripheralDevice {
    PeripheralDevice {
        id: id.into(),
        native_name: "Test Mouse".into(),
        kind: DeviceKind::Mouse,
        transport: ConnectionTransport::Dongle24GHz,
        battery_percent: Some(pct),
        charging_state: state,
        is_connected: true,
        is_paired: true,
        provider_name: "Test".into(),
        ..Default::default()
    }
}

#[test]
fn low_and_critical_thresholds_respect_hysteresis_and_escalation() {
    let mut svc = AlertEvaluationService::new();
    let settings = AppSettings {
        low_battery_threshold: 20,
        critical_battery_threshold: 10,
        ..Default::default()
    };

    let a1 = svc.evaluate(&[make_device("m1", 20, ChargingState::Discharging)], &settings, None);
    assert_eq!(a1.len(), 1);
    assert_eq!(a1[0].severity, AlertSeverity::Low);

    assert!(svc.evaluate(&[make_device("m1", 19, ChargingState::Discharging)], &settings, None).is_empty());

    let a2 = svc.evaluate(&[make_device("m1", 10, ChargingState::Discharging)], &settings, None);
    assert_eq!(a2.len(), 1);
    assert_eq!(a2[0].severity, AlertSeverity::Critical);

    assert!(svc.evaluate(&[make_device("m1", 22, ChargingState::Discharging)], &settings, None).is_empty());

    assert!(svc.evaluate(&[make_device("m1", 30, ChargingState::Discharging)], &settings, None).is_empty());
    let a3 = svc.evaluate(&[make_device("m1", 20, ChargingState::Discharging)], &settings, None);
    assert_eq!(a3.len(), 1);
}

#[test]
fn snooze_and_mute_suppress_low_alerts() {
    let mut svc = AlertEvaluationService::new();
    let settings = AppSettings {
        low_battery_threshold: 20,
        critical_battery_threshold: 10,
        ..Default::default()
    };
    let now = Utc::now();

    let mut snoozed = make_device("m1", 15, ChargingState::Discharging);
    snoozed.snooze_until_utc = Some(now + Duration::minutes(30));
    assert!(svc.evaluate(&[snoozed.clone()], &settings, Some(now)).is_empty());
    assert_eq!(svc.evaluate(&[snoozed], &settings, Some(now + Duration::minutes(31))).len(), 1);

    let mut muted = make_device("m2", 5, ChargingState::Discharging);
    muted.notifications_enabled = false;
    assert!(svc.evaluate(&[muted], &settings, Some(now)).is_empty());
}

#[test]
fn full_charge_alert_fires_once_when_enabled() {
    let mut svc = AlertEvaluationService::new();
    let settings = AppSettings {
        notify_on_full_charge: true,
        ..Default::default()
    };

    let dev = make_device("hs1", 100, ChargingState::Full);
    let a1 = svc.evaluate(&[dev.clone()], &settings, None);
    assert_eq!(a1.len(), 1);
    assert_eq!(a1[0].severity, AlertSeverity::Full);
    assert!(svc.evaluate(&[dev], &settings, None).is_empty());
}
