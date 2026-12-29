pub mod ble_gatt;
pub mod bt_pnp;
pub mod demo;
pub mod gamepad;
pub mod hid_24ghz;

pub use ble_gatt::BleGattBatteryProvider;
pub use bt_pnp::BluetoothPnpBatteryProvider;
pub use demo::DemoDeviceProvider;
pub use gamepad::GamepadBatteryProvider;
pub use hid_24ghz::Hid24GHzDongleProvider;
