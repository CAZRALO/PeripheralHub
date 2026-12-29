use chrono::{Duration, TimeZone, Utc};
use peripheral_hub_core::services::BatteryEstimatorService;
use peripheral_hub_core::*;

fn br(id: &str, ts: chrono::DateTime<Utc>, pct: i32) -> BatteryReading {
    BatteryReading {
        device_id: id.into(),
        timestamp_utc: ts,
        battery_percent: pct,
        charging_state: ChargingState::Discharging,
        voltage_millivolts: None,
    }
}

#[test]
fn linear_drain_estimates_accurate_remaining_time() {
    let est = BatteryEstimatorService;
    let t0 = Utc.with_ymd_and_hms(2026, 12, 1, 10, 0, 0).unwrap();
    let logs = vec![
        br("m1", t0, 80),
        br("m1", t0 + Duration::hours(1), 75),
        br("m1", t0 + Duration::hours(2), 70),
        br("m1", t0 + Duration::hours(3), 65),
    ];

    let res = est.estimate(&logs, Some(65), ChargingState::Discharging, None, Some(t0 + Duration::hours(3)));
    let rate = res.drain_rate_per_hour.unwrap();
    assert!((4.9..=5.1).contains(&rate), "rate={}", rate);
    let rem_h = res.estimated_remaining_secs.unwrap() as f64 / 3600.0;
    assert!((12.5..=13.5).contains(&rem_h), "rem_h={}", rem_h);
    assert_eq!(res.confidence, EstimateConfidence::Medium);
}

#[test]
fn coarse_step_headset_interpolates_plateau_time() {
    let est = BatteryEstimatorService;
    let t0 = Utc.with_ymd_and_hms(2026, 12, 1, 8, 0, 0).unwrap();
    let logs = vec![
        br("hs1", t0, 90),
        br("hs1", t0 + Duration::minutes(30), 90),
        br("hs1", t0 + Duration::hours(1), 80),
        br("hs1", t0 + Duration::hours(2), 70),
        br("hs1", t0 + Duration::hours(3), 60),
    ];

    let res = est.estimate(&logs, Some(60), ChargingState::Discharging, None, Some(t0 + Duration::minutes(210)));
    let rem_h = res.estimated_remaining_secs.unwrap() as f64 / 3600.0;
    assert!((5.2..=5.9).contains(&rem_h), "rem_h={}", rem_h);
    assert_eq!(res.confidence, EstimateConfidence::High);
}

#[test]
fn charging_or_insufficient_history_returns_null_remaining() {
    let est = BatteryEstimatorService;
    let t0 = Utc::now();
    let logs = vec![
        br("d1", t0 - Duration::hours(2), 50),
        br("d1", t0 - Duration::hours(1), 40),
    ];

    let res = est.estimate(&logs, Some(45), ChargingState::Charging, None, Some(t0));
    assert!(res.estimated_remaining_secs.is_none());
    assert_eq!(res.confidence, EstimateConfidence::None);
}
