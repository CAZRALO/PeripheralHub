use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[repr(i32)]
pub enum DeviceKind {
    #[default]
    Generic = 0,
    Mouse = 1,
    Keyboard = 2,
    Headset = 3,
    Earbuds = 4,
    Gamepad = 5,
    Stylus = 6,
    Speaker = 7,
    Phone = 8,
}

impl DeviceKind {
    pub fn as_i32(self) -> i32 {
        self as i32
    }

    pub fn from_i32(val: i32) -> Self {
        match val {
            1 => Self::Mouse,
            2 => Self::Keyboard,
            3 => Self::Headset,
            4 => Self::Earbuds,
            5 => Self::Gamepad,
            6 => Self::Stylus,
            7 => Self::Speaker,
            8 => Self::Phone,
            _ => Self::Generic,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[repr(i32)]
pub enum ConnectionTransport {
    #[default]
    Unknown = 0,
    BluetoothClassic = 1,
    BluetoothLE = 2,
    Dongle24GHz = 3,
    Wired = 4,
    XboxWireless = 5,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[repr(i32)]
pub enum ChargingState {
    #[default]
    Unknown = 0,
    Discharging = 1,
    Charging = 2,
    Full = 3,
}

impl ChargingState {
    pub fn as_i32(self) -> i32 {
        self as i32
    }

    pub fn from_i32(val: i32) -> Self {
        match val {
            1 => Self::Discharging,
            2 => Self::Charging,
            3 => Self::Full,
            _ => Self::Unknown,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Unknown => "Unknown",
            Self::Discharging => "Discharging",
            Self::Charging => "Charging",
            Self::Full => "Full",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum AppThemePreference {
    #[default]
    System = 0,
    Light = 1,
    Dark = 2,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum BackdropPreference {
    #[default]
    Auto = 0,
    Acrylic = 1,
    Mica = 2,
    Solid = 3,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum TrayIconStyle {
    #[default]
    NumericPercent = 0,
    BatteryGauge = 1,
    RingGauge = 2,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum TrayTargetMode {
    #[default]
    LowestBattery = 0,
    PinnedDevice = 1,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum TrayContrastMode {
    #[default]
    Auto = 0,
    LightText = 1,
    DarkText = 2,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum FlyoutAnchorPreference {
    #[default]
    AutoSmart = 0,
    BottomRight = 1,
    TopRight = 2,
    BottomLeft = 3,
    TopLeft = 4,
    NearCursor = 5,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum TaskbarClickAction {
    #[default]
    ToggleFlyout = 0,
    OpenHub = 1,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum EstimateConfidence {
    #[default]
    None = 0,
    Low = 1,
    Medium = 2,
    High = 3,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum WidgetOrientation {
    #[default]
    Horizontal = 0,
    Vertical = 1,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum OverlayCorner {
    #[default]
    TopRight = 0,
    TopLeft = 1,
    BottomRight = 2,
    BottomLeft = 3,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AlertSeverity {
    Low = 0,
    Critical = 1,
    Full = 2,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum TaskbarBarPlacementMode {
    #[default]
    OnTaskbar = 0,
    AboveTaskbarEdge = 1,
    FreeDrag = 2,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum TaskbarBarDisplayMode {
    #[default]
    CompactNameAndPercent = 0,
    IconAndPercent = 1,
    IconOnlyBar = 2,
}

#[derive(Debug, Clone)]
pub struct PeripheralDevice {
    pub id: String,
    pub hardware_id: Option<String>,
    pub container_id: Option<String>,
    pub bluetooth_address: Option<u64>,
    pub vendor_id: Option<u16>,
    pub product_id: Option<u16>,
    pub serial_number: Option<String>,

    pub native_name: String,
    pub custom_name: Option<String>,

    pub kind: DeviceKind,
    pub custom_kind: Option<DeviceKind>,

    pub transport: ConnectionTransport,
    pub battery_percent: Option<i32>,
    pub charging_state: ChargingState,
    pub voltage_millivolts: Option<i32>,

    pub is_connected: bool,
    pub is_paired: bool,
    pub can_toggle_connection: bool,
    pub is_audio_endpoint: bool,

    pub is_pinned: bool,
    pub is_hidden: bool,
    pub is_demo: bool,
    pub is_dual_mode: bool,
    pub provider_name: String,

    pub estimated_remaining_secs: Option<i64>,
    pub estimate_confidence: EstimateConfidence,
    pub drain_rate_per_hour: Option<f64>,
    pub recharge_insight: Option<String>,

    pub last_updated_utc: DateTime<Utc>,
    pub last_charged_utc: Option<DateTime<Utc>>,
    pub last_known_battery_percent: Option<i32>,
    pub last_known_reading_utc: Option<DateTime<Utc>>,
    pub is_battery_cached: bool,

    pub custom_low_threshold: Option<i32>,
    pub custom_critical_threshold: Option<i32>,
    pub notifications_enabled: bool,
    pub snooze_until_utc: Option<DateTime<Utc>>,
}

impl Default for PeripheralDevice {
    fn default() -> Self {
        Self {
            id: String::new(),
            hardware_id: None,
            container_id: None,
            bluetooth_address: None,
            vendor_id: None,
            product_id: None,
            serial_number: None,
            native_name: String::new(),
            custom_name: None,
            kind: DeviceKind::Generic,
            custom_kind: None,
            transport: ConnectionTransport::Unknown,
            battery_percent: None,
            charging_state: ChargingState::Unknown,
            voltage_millivolts: None,
            is_connected: false,
            is_paired: false,
            can_toggle_connection: false,
            is_audio_endpoint: false,
            is_pinned: false,
            is_hidden: false,
            is_demo: false,
            is_dual_mode: false,
            provider_name: String::new(),
            estimated_remaining_secs: None,
            estimate_confidence: EstimateConfidence::None,
            drain_rate_per_hour: None,
            recharge_insight: None,
            last_updated_utc: Utc::now(),
            last_charged_utc: None,
            last_known_battery_percent: None,
            last_known_reading_utc: None,
            is_battery_cached: false,
            custom_low_threshold: None,
            custom_critical_threshold: None,
            notifications_enabled: true,
            snooze_until_utc: None,
        }
    }
}

impl PeripheralDevice {
    pub fn display_name(&self) -> &str {
        match self.custom_name.as_deref() {
            Some(s) if !s.trim().is_empty() => s,
            _ => &self.native_name,
        }
    }

    pub fn effective_kind(&self) -> DeviceKind {
        self.custom_kind.unwrap_or(self.kind)
    }

    pub fn transport_badge(&self) -> &'static str {
        match self.transport {
            ConnectionTransport::BluetoothClassic => "BT",
            ConnectionTransport::BluetoothLE => "BLE",
            ConnectionTransport::Dongle24GHz => "2.4G",
            ConnectionTransport::Wired => "USB",
            ConnectionTransport::XboxWireless => "XBOX",
            ConnectionTransport::Unknown => "HID",
        }
    }
}

#[derive(Debug, Clone)]
pub struct BatteryReading {
    pub device_id: String,
    pub timestamp_utc: DateTime<Utc>,
    pub battery_percent: i32,
    pub charging_state: ChargingState,
    pub voltage_millivolts: Option<i32>,
}

#[derive(Debug, Clone)]
pub struct ChargeSession {
    pub id: i64,
    pub device_id: String,
    pub started_utc: DateTime<Utc>,
    pub ended_utc: Option<DateTime<Utc>>,
    pub start_percent: i32,
    pub end_percent: Option<i32>,
}

#[derive(Debug, Clone)]
pub struct DeviceCustomization {
    pub device_id: String,
    pub custom_name: Option<String>,
    pub custom_kind: Option<DeviceKind>,
    pub is_pinned: bool,
    pub is_hidden: bool,
    pub notifications_enabled: bool,
    pub custom_low_threshold: Option<i32>,
    pub custom_critical_threshold: Option<i32>,
    pub snooze_until_utc: Option<DateTime<Utc>>,
    pub last_charged_utc: Option<DateTime<Utc>>,
}

impl Default for DeviceCustomization {
    fn default() -> Self {
        Self {
            device_id: String::new(),
            custom_name: None,
            custom_kind: None,
            is_pinned: false,
            is_hidden: false,
            notifications_enabled: true,
            custom_low_threshold: None,
            custom_critical_threshold: None,
            snooze_until_utc: None,
            last_charged_utc: None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct BatteryAlertEvent {
    pub device_id: String,
    pub device_name: String,
    pub battery_percent: i32,
    pub severity: AlertSeverity,
    pub device_kind: DeviceKind,
}

#[derive(Debug, Clone)]
pub struct ConnectionToggleResult {
    pub success: bool,
    pub message: String,
    pub suggest_settings_fallback: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct AppSettings {
    pub theme: AppThemePreference,
    pub backdrop: BackdropPreference,
    pub language: String,

    pub tray_icon_style: TrayIconStyle,
    pub tray_target_mode: TrayTargetMode,
    pub tray_contrast_mode: TrayContrastMode,
    pub pinned_device_id: Option<String>,

    pub taskbar_click_action: TaskbarClickAction,
    pub show_taskbar_progress_overlay: bool,
    pub flyout_anchor_preference: FlyoutAnchorPreference,

    pub launch_at_startup: bool,
    pub start_minimized: bool,
    pub poll_interval_seconds: i32,
    pub enable24_ghz_hid_scan: bool,
    pub enable_ble_gatt_probe: bool,
    pub enable_demo_mode: bool,

    pub low_battery_threshold: i32,
    pub critical_battery_threshold: i32,
    pub snooze_minutes: i32,
    pub notify_on_full_charge: bool,
    pub respect_quiet_hours: bool,

    pub widget_enabled: bool,
    pub widget_locked: bool,
    pub widget_orientation: WidgetOrientation,
    pub widget_opacity: f64,
    pub widget_left: Option<f64>,
    pub widget_top: Option<f64>,
    pub widget_show_only_low_battery: bool,

    pub overlay_enabled: bool,
    pub overlay_hotkey_modifiers: u32,
    pub overlay_hotkey_virtual_key: u32,
    pub overlay_duration_seconds: i32,
    pub overlay_corner: OverlayCorner,

    pub taskbar_bar_enabled: bool,
    pub taskbar_bar_placement_mode: TaskbarBarPlacementMode,
    pub taskbar_bar_auto_snap: bool,
    pub taskbar_bar_transparent_bg: bool,
    pub taskbar_bar_show_device_name: bool,
    pub taskbar_bar_show_mini_bar: bool,
    pub taskbar_bar_show_connected_without_battery: bool,
    pub taskbar_bar_display_mode: TaskbarBarDisplayMode,
    pub taskbar_bar_hide_no_battery_when_battery_present: bool,
    pub taskbar_bar_offset_x: i32,
    pub taskbar_bar_max_devices: i32,
    pub taskbar_bar_custom_left: Option<f64>,
    pub taskbar_bar_custom_top: Option<f64>,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            theme: AppThemePreference::System,
            backdrop: BackdropPreference::Auto,
            language: "auto".to_string(),
            tray_icon_style: TrayIconStyle::NumericPercent,
            tray_target_mode: TrayTargetMode::LowestBattery,
            tray_contrast_mode: TrayContrastMode::Auto,
            pinned_device_id: None,
            taskbar_click_action: TaskbarClickAction::ToggleFlyout,
            show_taskbar_progress_overlay: true,
            flyout_anchor_preference: FlyoutAnchorPreference::AutoSmart,
            launch_at_startup: false,
            start_minimized: true,
            poll_interval_seconds: 45,
            enable24_ghz_hid_scan: true,
            enable_ble_gatt_probe: true,
            enable_demo_mode: false,
            low_battery_threshold: 20,
            critical_battery_threshold: 10,
            snooze_minutes: 30,
            notify_on_full_charge: false,
            respect_quiet_hours: true,
            widget_enabled: false,
            widget_locked: false,
            widget_orientation: WidgetOrientation::Horizontal,
            widget_opacity: 0.88,
            widget_left: None,
            widget_top: None,
            widget_show_only_low_battery: false,
            overlay_enabled: true,
            overlay_hotkey_modifiers: 0x0003,
            overlay_hotkey_virtual_key: 0x42,
            overlay_duration_seconds: 4,
            overlay_corner: OverlayCorner::TopRight,
            taskbar_bar_enabled: true,
            taskbar_bar_placement_mode: TaskbarBarPlacementMode::OnTaskbar,
            taskbar_bar_auto_snap: true,
            taskbar_bar_transparent_bg: true,
            taskbar_bar_show_device_name: true,
            taskbar_bar_show_mini_bar: true,
            taskbar_bar_show_connected_without_battery: true,
            taskbar_bar_display_mode: TaskbarBarDisplayMode::CompactNameAndPercent,
            taskbar_bar_hide_no_battery_when_battery_present: true,
            taskbar_bar_offset_x: 0,
            taskbar_bar_max_devices: 3,
            taskbar_bar_custom_left: None,
            taskbar_bar_custom_top: None,
        }
    }
}

/// Normalize C# settings.json key casing for `Enable24GHzHidScan` (serde rename_all produces `Enable24GhzHidScan`).
pub fn deserialize_settings_compat(json: &str) -> Result<AppSettings, serde_json::Error> {
    let normalized = json.replace("\"Enable24GHzHidScan\"", "\"Enable24GhzHidScan\"");
    serde_json::from_str(&normalized)
}

pub fn serialize_settings_compat(settings: &AppSettings) -> Result<String, serde_json::Error> {
    let raw = serde_json::to_string_pretty(settings)?;
    Ok(raw.replace("\"Enable24GhzHidScan\"", "\"Enable24GHzHidScan\""))
}
