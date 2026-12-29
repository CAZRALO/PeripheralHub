use crate::models::{BatteryReading, ChargeSession, ChargingState, EstimateConfidence};
use chrono::{DateTime, Utc};

#[derive(Debug, Clone)]
pub struct BatteryEstimateResult {
    pub estimated_remaining_secs: Option<i64>,
    pub drain_rate_per_hour: Option<f64>,
    pub confidence: EstimateConfidence,
    pub recharge_insight: Option<String>,
}

pub struct BatteryEstimatorService;

const MAX_SEGMENT_GAP_SECS: i64 = 2 * 3600;

impl BatteryEstimatorService {
    pub fn estimate(
        &self,
        history: &[BatteryReading],
        current_percent: Option<i32>,
        current_charging_state: ChargingState,
        charge_sessions: Option<&[ChargeSession]>,
        now_utc: Option<DateTime<Utc>>,
    ) -> BatteryEstimateResult {
        let now = now_utc.unwrap_or_else(Utc::now);
        let insight = build_recharge_insight(charge_sessions);

        let Some(pct) = current_percent else {
            return BatteryEstimateResult {
                estimated_remaining_secs: None,
                drain_rate_per_hour: None,
                confidence: EstimateConfidence::None,
                recharge_insight: insight,
            };
        };

        if pct <= 0
            || matches!(current_charging_state, ChargingState::Charging | ChargingState::Full)
            || history.len() < 2
        {
            return BatteryEstimateResult {
                estimated_remaining_secs: None,
                drain_rate_per_hour: None,
                confidence: EstimateConfidence::None,
                recharge_insight: insight,
            };
        }

        let segments = extract_discharge_segments(history);
        if segments.is_empty() {
            return BatteryEstimateResult {
                estimated_remaining_secs: None,
                drain_rate_per_hour: None,
                confidence: EstimateConfidence::None,
                recharge_insight: insight,
            };
        }

        let mut weighted_rates: Vec<(f64, f64)> = Vec::new();
        for (s, seg) in segments.iter().enumerate() {
            if seg.len() < 2 {
                continue;
            }
            let mut transitions = vec![seg[0]];
            for r in &seg[1..] {
                if r.battery_percent < transitions.last().unwrap().battery_percent {
                    transitions.push(*r);
                }
            }
            if transitions.len() < 2 {
                continue;
            }

            let first = transitions[0];
            let last = *transitions.last().unwrap();
            let hours = (last.timestamp_utc - first.timestamp_utc).num_milliseconds() as f64 / 3_600_000.0;
            let drop = first.battery_percent - last.battery_percent;

            if hours >= 0.08 && drop >= 2 {
                let rate = drop as f64 / hours;
                if rate > 0.05 && rate <= 80.0 {
                    let recency_weight = if s == segments.len() - 1 { 2.0 } else { 1.0 };
                    let weight = recency_weight * (drop as f64).sqrt().min(4.0);
                    weighted_rates.push((rate, weight));
                }
            }
        }

        if weighted_rates.is_empty() {
            return BatteryEstimateResult {
                estimated_remaining_secs: None,
                drain_rate_per_hour: None,
                confidence: EstimateConfidence::None,
                recharge_insight: insight,
            };
        }

        let total_weight: f64 = weighted_rates.iter().map(|(_, w)| *w).sum();
        let avg_rate: f64 = weighted_rates.iter().map(|(r, w)| r * w).sum::<f64>() / total_weight;
        if avg_rate <= 0.05 {
            return BatteryEstimateResult {
                estimated_remaining_secs: None,
                drain_rate_per_hour: None,
                confidence: EstimateConfidence::None,
                recharge_insight: insight,
            };
        }

        let mut effective_percent = pct as f64;
        let latest_seg = segments.last().unwrap();
        if latest_seg.len() >= 2 {
            let latest_level = latest_seg.last().unwrap().battery_percent;
            let mut plateau_start = None;
            for r in latest_seg.iter().rev() {
                if r.battery_percent == latest_level {
                    plateau_start = Some(*r);
                } else {
                    break;
                }
            }
            if let Some(ps) = plateau_start {
                if now > ps.timestamp_utc {
                    let plateau_hours = (now - ps.timestamp_utc).num_milliseconds() as f64 / 3_600_000.0;
                    if plateau_hours > 0.0 && plateau_hours <= 6.0 {
                        let sub_drop = (plateau_hours * avg_rate * 0.65).min(9.0);
                        effective_percent = (effective_percent - sub_drop).max(1.0);
                    }
                }
            }
        }

        let remaining_hours = (effective_percent / avg_rate).clamp(0.05, 999.0);
        let remaining_secs = (remaining_hours * 3600.0).round() as i64;

        let total_drops: i32 = segments
            .iter()
            .map(|seg| seg.first().unwrap().battery_percent - seg.last().unwrap().battery_percent)
            .sum();

        let confidence = if total_drops >= 20 && latest_seg.len() >= 4 {
            EstimateConfidence::High
        } else if total_drops >= 8 {
            EstimateConfidence::Medium
        } else {
            EstimateConfidence::Low
        };

        BatteryEstimateResult {
            estimated_remaining_secs: Some(remaining_secs),
            drain_rate_per_hour: Some((avg_rate * 100.0).round() / 100.0),
            confidence,
            recharge_insight: insight,
        }
    }
}

fn extract_discharge_segments(history: &[BatteryReading]) -> Vec<Vec<&BatteryReading>> {
    let mut ordered: Vec<&BatteryReading> = history.iter().collect();
    ordered.sort_by_key(|r| r.timestamp_utc);

    let mut segments: Vec<Vec<&BatteryReading>> = Vec::new();
    let mut current: Vec<&BatteryReading> = Vec::new();

    for r in ordered {
        if matches!(r.charging_state, ChargingState::Charging | ChargingState::Full) {
            if current.len() >= 2 {
                segments.push(current);
            }
            current = Vec::new();
            continue;
        }

        if let Some(prev) = current.last() {
            let gap_too_large = (r.timestamp_utc - prev.timestamp_utc).num_seconds() > MAX_SEGMENT_GAP_SECS;
            let recharged_jump = r.battery_percent > prev.battery_percent + 2;
            if gap_too_large || recharged_jump {
                if current.len() >= 2 {
                    segments.push(current);
                }
                current = Vec::new();
            }
        }
        current.push(r);
    }

    if current.len() >= 2 {
        segments.push(current);
    }
    segments
}

fn build_recharge_insight(sessions: Option<&[ChargeSession]>) -> Option<String> {
    let sessions = sessions?;
    if sessions.len() < 2 {
        return None;
    }
    let mut ordered: Vec<&ChargeSession> = sessions.iter().collect();
    ordered.sort_by_key(|s| s.started_utc);

    let mut intervals = Vec::new();
    for i in 1..ordered.len() {
        let hrs = (ordered[i].started_utc - ordered[i - 1].started_utc).num_milliseconds() as f64 / 3_600_000.0;
        if (1.0..=720.0).contains(&hrs) {
            intervals.push(hrs);
        }
    }
    if intervals.is_empty() {
        return None;
    }
    let avg: f64 = intervals.iter().sum::<f64>() / intervals.len() as f64;
    if avg >= 24.0 {
        Some(format!("~{:.1}d", avg / 24.0))
    } else {
        Some(format!("~{:.0}h", avg))
    }
}
