use crate::models::{BatteryReading, ChargeSession, ChargingState, DeviceCustomization, DeviceKind, PeripheralDevice};
use crate::storage::settings_store::default_app_data_dir;
use chrono::{DateTime, Duration, Utc};
use rusqlite::{params, Connection, OptionalExtension};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

pub struct SqliteBatteryHistoryRepository {
    db_path: PathBuf,
    write_lock: Mutex<()>,
}

impl SqliteBatteryHistoryRepository {
    pub fn new(custom_db_path: Option<PathBuf>) -> Self {
        let db_path = custom_db_path.unwrap_or_else(|| default_app_data_dir().join("history.db"));
        Self {
            db_path,
            write_lock: Mutex::new(()),
        }
    }

    pub fn db_path(&self) -> &Path {
        &self.db_path
    }

    fn open(&self) -> rusqlite::Result<Connection> {
        let conn = Connection::open(&self.db_path)?;
        conn.busy_timeout(std::time::Duration::from_secs(3))?;
        Ok(conn)
    }

    pub fn initialize(&self) -> rusqlite::Result<()> {
        if let Some(dir) = self.db_path.parent() {
            let _ = fs::create_dir_all(dir);
        }
        let _guard = self.write_lock.lock().unwrap_or_else(|e| e.into_inner());
        let conn = self.open()?;
        conn.execute_batch(
            "
            PRAGMA journal_mode=WAL;
            PRAGMA synchronous=NORMAL;

            CREATE TABLE IF NOT EXISTS device_profiles (
                device_id TEXT PRIMARY KEY,
                custom_name TEXT NULL,
                custom_kind INTEGER NULL,
                is_pinned INTEGER NOT NULL DEFAULT 0,
                is_hidden INTEGER NOT NULL DEFAULT 0,
                notifications_enabled INTEGER NOT NULL DEFAULT 1,
                custom_low_threshold INTEGER NULL,
                custom_critical_threshold INTEGER NULL,
                snooze_until_utc TEXT NULL,
                last_charged_utc TEXT NULL
            );

            CREATE TABLE IF NOT EXISTS battery_logs (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                device_id TEXT NOT NULL,
                timestamp_utc TEXT NOT NULL,
                battery_percent INTEGER NOT NULL,
                charging_state INTEGER NOT NULL,
                voltage_mv INTEGER NULL
            );

            CREATE INDEX IF NOT EXISTS ix_battery_logs_device_time
                ON battery_logs(device_id, timestamp_utc);

            CREATE TABLE IF NOT EXISTS charge_sessions (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                device_id TEXT NOT NULL,
                started_utc TEXT NOT NULL,
                ended_utc TEXT NULL,
                start_percent INTEGER NOT NULL,
                end_percent INTEGER NULL
            );

            CREATE INDEX IF NOT EXISTS ix_charge_sessions_device
                ON charge_sessions(device_id, started_utc DESC);
            ",
        )?;
        Ok(())
    }

    pub fn record_reading(&self, device: &PeripheralDevice) -> rusqlite::Result<()> {
        if !device.is_connected || device.is_demo {
            return Ok(());
        }
        let Some(percent) = device.battery_percent else {
            return Ok(());
        };
        let now = device.last_updated_utc;
        let now_str = now.to_rfc3339();

        let _guard = self.write_lock.lock().unwrap_or_else(|e| e.into_inner());
        let conn = self.open()?;

        let last: Option<(i32, i32, String)> = conn
            .query_row(
                "SELECT battery_percent, charging_state, timestamp_utc
                 FROM battery_logs
                 WHERE device_id = ?1
                 ORDER BY id DESC
                 LIMIT 1",
                params![device.id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .optional()?;

        let (last_percent, last_state, last_time) = match last {
            Some((p, s, t)) => (Some(p), Some(ChargingState::from_i32(s)), parse_dt(&t)),
            None => (None, None, None),
        };

        let state_changed = last_state != Some(device.charging_state);
        let percent_changed = last_percent != Some(percent);
        let interval_elapsed = last_time
            .map(|lt| (now - lt).num_minutes() >= 15)
            .unwrap_or(true);

        if state_changed || percent_changed || interval_elapsed {
            conn.execute(
                "INSERT INTO battery_logs (device_id, timestamp_utc, battery_percent, charging_state, voltage_mv)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![
                    device.id,
                    now_str,
                    percent,
                    device.charging_state.as_i32(),
                    device.voltage_millivolts
                ],
            )?;
        }

        let is_charging_now = matches!(device.charging_state, ChargingState::Charging | ChargingState::Full);
        let was_charging = matches!(last_state, Some(ChargingState::Charging | ChargingState::Full));

        if is_charging_now && !was_charging {
            conn.execute(
                "INSERT INTO charge_sessions (device_id, started_utc, start_percent)
                 VALUES (?1, ?2, ?3)",
                params![device.id, now_str, percent],
            )?;
        } else if !is_charging_now && was_charging {
            conn.execute(
                "UPDATE charge_sessions
                 SET ended_utc = ?2, end_percent = ?3
                 WHERE id = (
                     SELECT id FROM charge_sessions
                     WHERE device_id = ?1 AND ended_utc IS NULL
                     ORDER BY id DESC LIMIT 1
                 )",
                params![device.id, now_str, percent],
            )?;
            conn.execute(
                "INSERT INTO device_profiles (device_id, last_charged_utc)
                 VALUES (?1, ?2)
                 ON CONFLICT(device_id) DO UPDATE SET last_charged_utc = excluded.last_charged_utc",
                params![device.id, now_str],
            )?;
        }

        Ok(())
    }

    pub fn get_history(&self, device_id: &str, window: Duration) -> rusqlite::Result<Vec<BatteryReading>> {
        let cutoff = (Utc::now() - window).to_rfc3339();
        let conn = self.open()?;
        let mut stmt = conn.prepare(
            "SELECT timestamp_utc, battery_percent, charging_state, voltage_mv
             FROM battery_logs
             WHERE device_id = ?1 AND timestamp_utc >= ?2
             ORDER BY timestamp_utc ASC",
        )?;
        let rows = stmt.query_map(params![device_id, cutoff], |row| {
            let ts_str: String = row.get(0)?;
            let pct: i32 = row.get(1)?;
            let state: i32 = row.get(2)?;
            let mv: Option<i32> = row.get(3)?;
            Ok((ts_str, pct, state, mv))
        })?;

        let mut results = Vec::new();
        for row in rows.flatten() {
            if let Some(ts) = parse_dt(&row.0) {
                results.push(BatteryReading {
                    device_id: device_id.to_string(),
                    timestamp_utc: ts,
                    battery_percent: row.1,
                    charging_state: ChargingState::from_i32(row.2),
                    voltage_millivolts: row.3,
                });
            }
        }
        Ok(results)
    }

    pub fn get_charge_sessions(&self, device_id: &str, limit: i64) -> rusqlite::Result<Vec<ChargeSession>> {
        let conn = self.open()?;
        let mut stmt = conn.prepare(
            "SELECT id, started_utc, ended_utc, start_percent, end_percent
             FROM charge_sessions
             WHERE device_id = ?1
             ORDER BY id DESC
             LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![device_id, limit], |row| {
            let id: i64 = row.get(0)?;
            let start_str: String = row.get(1)?;
            let end_str: Option<String> = row.get(2)?;
            let start_pct: i32 = row.get(3)?;
            let end_pct: Option<i32> = row.get(4)?;
            Ok((id, start_str, end_str, start_pct, end_pct))
        })?;

        let mut results = Vec::new();
        for row in rows.flatten() {
            let started_utc = parse_dt(&row.1).unwrap_or_else(Utc::now);
            let ended_utc = row.2.as_deref().and_then(parse_dt);
            results.push(ChargeSession {
                id: row.0,
                device_id: device_id.to_string(),
                started_utc,
                ended_utc,
                start_percent: row.3,
                end_percent: row.4,
            });
        }
        Ok(results)
    }

    pub fn get_latest_readings_map(&self) -> rusqlite::Result<HashMap<String, BatteryReading>> {
        let conn = self.open()?;
        let mut stmt = conn.prepare(
            "SELECT b.device_id, b.timestamp_utc, b.battery_percent, b.charging_state, b.voltage_mv
             FROM battery_logs b
             INNER JOIN (
                 SELECT device_id, MAX(id) AS max_id
                 FROM battery_logs
                 GROUP BY device_id
             ) m ON b.id = m.max_id",
        )?;
        let rows = stmt.query_map([], |row| {
            let dev_id: String = row.get(0)?;
            let ts_str: String = row.get(1)?;
            let pct: i32 = row.get(2)?;
            let state: i32 = row.get(3)?;
            let mv: Option<i32> = row.get(4)?;
            Ok((dev_id, ts_str, pct, state, mv))
        })?;

        let mut map = HashMap::new();
        for row in rows.flatten() {
            if let Some(ts) = parse_dt(&row.1) {
                map.insert(
                    row.0.clone(),
                    BatteryReading {
                        device_id: row.0,
                        timestamp_utc: ts,
                        battery_percent: row.2,
                        charging_state: ChargingState::from_i32(row.3),
                        voltage_millivolts: row.4,
                    },
                );
            }
        }
        Ok(map)
    }

    pub fn clear_all_history(&self) -> rusqlite::Result<()> {
        let _guard = self.write_lock.lock().unwrap_or_else(|e| e.into_inner());
        let conn = self.open()?;
        conn.execute_batch("DELETE FROM battery_logs; DELETE FROM charge_sessions;")?;
        Ok(())
    }

    pub fn get_all_customizations(&self) -> rusqlite::Result<HashMap<String, DeviceCustomization>> {
        let conn = self.open()?;
        let mut stmt = conn.prepare(
            "SELECT device_id, custom_name, custom_kind, is_pinned, is_hidden,
                    notifications_enabled, custom_low_threshold, custom_critical_threshold,
                    snooze_until_utc, last_charged_utc
             FROM device_profiles",
        )?;
        let rows = stmt.query_map([], |row| {
            let id: String = row.get(0)?;
            let custom_name: Option<String> = row.get(1)?;
            let custom_kind: Option<i32> = row.get(2)?;
            let is_pinned: i32 = row.get(3)?;
            let is_hidden: i32 = row.get(4)?;
            let notif: i32 = row.get(5)?;
            let low: Option<i32> = row.get(6)?;
            let crit: Option<i32> = row.get(7)?;
            let snooze: Option<String> = row.get(8)?;
            let charged: Option<String> = row.get(9)?;
            Ok(DeviceCustomization {
                device_id: id,
                custom_name,
                custom_kind: custom_kind.map(DeviceKind::from_i32),
                is_pinned: is_pinned != 0,
                is_hidden: is_hidden != 0,
                notifications_enabled: notif != 0,
                custom_low_threshold: low,
                custom_critical_threshold: crit,
                snooze_until_utc: snooze.as_deref().and_then(parse_dt),
                last_charged_utc: charged.as_deref().and_then(parse_dt),
            })
        })?;

        let mut map = HashMap::new();
        for c in rows.flatten() {
            map.insert(c.device_id.clone(), c);
        }
        Ok(map)
    }

    pub fn save_customization(&self, c: &DeviceCustomization) -> rusqlite::Result<()> {
        let _guard = self.write_lock.lock().unwrap_or_else(|e| e.into_inner());
        let conn = self.open()?;
        conn.execute(
            "INSERT INTO device_profiles (
                 device_id, custom_name, custom_kind, is_pinned, is_hidden,
                 notifications_enabled, custom_low_threshold, custom_critical_threshold,
                 snooze_until_utc, last_charged_utc
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
             ON CONFLICT(device_id) DO UPDATE SET
                 custom_name = excluded.custom_name,
                 custom_kind = excluded.custom_kind,
                 is_pinned = excluded.is_pinned,
                 is_hidden = excluded.is_hidden,
                 notifications_enabled = excluded.notifications_enabled,
                 custom_low_threshold = excluded.custom_low_threshold,
                 custom_critical_threshold = excluded.custom_critical_threshold,
                 snooze_until_utc = excluded.snooze_until_utc,
                 last_charged_utc = COALESCE(excluded.last_charged_utc, device_profiles.last_charged_utc)",
            params![
                c.device_id,
                c.custom_name,
                c.custom_kind.map(|k| k.as_i32()),
                if c.is_pinned { 1 } else { 0 },
                if c.is_hidden { 1 } else { 0 },
                if c.notifications_enabled { 1 } else { 0 },
                c.custom_low_threshold,
                c.custom_critical_threshold,
                c.snooze_until_utc.map(|d| d.to_rfc3339()),
                c.last_charged_utc.map(|d| d.to_rfc3339()),
            ],
        )?;
        Ok(())
    }

    pub fn prune_old_logs(&self, retain_days: i64) -> rusqlite::Result<()> {
        let cutoff = (Utc::now() - Duration::days(retain_days)).to_rfc3339();
        let _guard = self.write_lock.lock().unwrap_or_else(|e| e.into_inner());
        let conn = self.open()?;
        conn.execute("DELETE FROM battery_logs WHERE timestamp_utc < ?1", params![cutoff])?;
        Ok(())
    }

    pub fn export_history_csv(&self, device_id: &str, file_path: &Path) -> std::io::Result<()> {
        let logs = self
            .get_history(device_id, Duration::days(365))
            .map_err(|e| std::io::Error::other(e.to_string()))?;

        let mut out = String::from("TimestampUtc,DeviceId,BatteryPercent,ChargingState,VoltageMillivolts\r\n");
        for r in logs {
            let escaped_id = r.device_id.replace('"', "\"\"");
            let mv = r.voltage_millivolts.map(|v| v.to_string()).unwrap_or_default();
            out.push_str(&format!(
                "{},\"{}\",{},{},{}\r\n",
                r.timestamp_utc.to_rfc3339(),
                escaped_id,
                r.battery_percent,
                r.charging_state.as_str(),
                mv
            ));
        }
        fs::write(file_path, out)
    }
}

fn parse_dt(s: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(s)
        .ok()
        .map(|dt| dt.with_timezone(&Utc))
}
