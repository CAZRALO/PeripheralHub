pub mod classifier;
pub mod gamepad_hid;
pub mod logitech_hidpp;
pub mod name_formatter;
pub mod razer_hid;
pub mod vendor_dongles;

pub use classifier::DeviceClassifier;
pub use gamepad_hid::GamepadHidProtocol;
pub use logitech_hidpp::{HidppBatteryResult, LogitechHidppProtocol};
pub use name_formatter::DeviceNameFormatter;
pub use razer_hid::{RazerBatteryResult, RazerHidProtocol};
pub use vendor_dongles::{VendorBatteryResult, VendorDongleProtocols};
