use crate::models::{deserialize_settings_compat, serialize_settings_compat, AppSettings};
use std::fs;
use std::path::{Path, PathBuf};

pub struct JsonSettingsStore {
    file_path: PathBuf,
}

impl JsonSettingsStore {
    pub fn new(custom_path: Option<PathBuf>) -> Self {
        let file_path = custom_path.unwrap_or_else(default_settings_path);
        Self { file_path }
    }

    pub fn file_path(&self) -> &Path {
        &self.file_path
    }

    pub fn load(&self) -> AppSettings {
        let Ok(content) = fs::read_to_string(&self.file_path) else {
            return AppSettings::default();
        };
        deserialize_settings_compat(&content).unwrap_or_default()
    }

    pub fn save(&self, settings: &AppSettings) {
        if let Some(dir) = self.file_path.parent() {
            let _ = fs::create_dir_all(dir);
        }
        let Ok(json) = serialize_settings_compat(settings) else {
            return;
        };
        let mut tmp_name = self.file_path.as_os_str().to_os_string();
        tmp_name.push(".tmp");
        let tmp_path = PathBuf::from(tmp_name);
        if fs::write(&tmp_path, json).is_ok() {
            let _ = fs::rename(&tmp_path, &self.file_path);
        }
    }
}

pub fn default_app_data_dir() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    base.join("PeripheralHub")
}

pub fn default_settings_path() -> PathBuf {
    default_app_data_dir().join("settings.json")
}
