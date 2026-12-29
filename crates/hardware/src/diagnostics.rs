use chrono::{DateTime, Local, Utc};
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

#[derive(Debug, Clone)]
pub struct DiagnosticLogEntry {
    pub timestamp_utc: DateTime<Utc>,
    pub source: String,
    pub message: String,
}

#[derive(Clone, Default)]
pub struct HardwareDiagnosticsService {
    entries: Arc<Mutex<VecDeque<DiagnosticLogEntry>>>,
}

impl HardwareDiagnosticsService {
    const MAX_ENTRIES: usize = 200;

    pub fn new() -> Self {
        Self::default()
    }

    pub fn log(&self, source: impl Into<String>, message: impl Into<String>) {
        let mut q = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        q.push_back(DiagnosticLogEntry {
            timestamp_utc: Utc::now(),
            source: source.into(),
            message: message.into(),
        });
        while q.len() > Self::MAX_ENTRIES {
            q.pop_front();
        }
    }

    pub fn get_entries(&self) -> Vec<DiagnosticLogEntry> {
        self.entries
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .cloned()
            .collect()
    }

    pub fn export_text(&self) -> String {
        let entries = self.get_entries();
        entries
            .iter()
            .map(|e| {
                let local: DateTime<Local> = e.timestamp_utc.with_timezone(&Local);
                format!("[{}] [{}] {}", local.format("%H:%M:%S"), e.source, e.message)
            })
            .collect::<Vec<_>>()
            .join("\r\n")
    }
}
