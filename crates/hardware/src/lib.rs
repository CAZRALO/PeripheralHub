pub mod bt_connection;
pub mod diagnostics;
pub mod hid_transport;
pub mod providers;

pub use bt_connection::BluetoothConnectionService;
pub use diagnostics::{DiagnosticLogEntry, HardwareDiagnosticsService};
pub use hid_transport::{HidEndpointInfo, HidTransport};

use peripheral_hub_core::PeripheralDevice;

pub trait DeviceProvider: Send + Sync {
    fn name(&self) -> &'static str;
    fn priority(&self) -> i32;
    fn scan(&self) -> Vec<PeripheralDevice>;
}
