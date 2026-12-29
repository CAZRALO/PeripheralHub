use crate::diagnostics::HardwareDiagnosticsService;
use crate::hid_transport::OwnedHandle;
use peripheral_hub_core::{ConnectionToggleResult, PeripheralDevice};
use windows::core::{GUID, HSTRING};
use windows::Devices::Enumeration::DeviceInformation;
use windows::Media::Audio::{AudioPlaybackConnection, AudioPlaybackConnectionOpenResultStatus};
use windows::Win32::Devices::Bluetooth::*;
use windows::Win32::Foundation::HANDLE;

const AUDIO_SINK_UUID: GUID = GUID::from_u128(0x0000110B_0000_1000_8000_00805F9B34FB);
const HANDSFREE_UUID: GUID = GUID::from_u128(0x0000111E_0000_1000_8000_00805F9B34FB);
const HEADSET_UUID: GUID = GUID::from_u128(0x00001108_0000_1000_8000_00805F9B34FB);
const HID_UUID: GUID = GUID::from_u128(0x00001124_0000_1000_8000_00805F9B34FB);

pub struct BluetoothConnectionService {
    diag: HardwareDiagnosticsService,
}

impl BluetoothConnectionService {
    pub fn new(diag: HardwareDiagnosticsService) -> Self {
        Self { diag }
    }

    pub fn set_connected(&self, device: &PeripheralDevice, connect: bool) -> ConnectionToggleResult {
        if device.is_demo {
            return ConnectionToggleResult {
                success: true,
                message: if connect { "Demo connected".into() } else { "Demo disconnected".into() },
                suggest_settings_fallback: false,
            };
        }

        let Some(bt_addr) = device.bluetooth_address.filter(|&a| a != 0) else {
            return ConnectionToggleResult {
                success: false,
                message: "Bluetooth address unavailable for this device.".into(),
                suggest_settings_fallback: true,
            };
        };

        if device.is_audio_endpoint && connect && try_audio_playback_connect(&device.native_name) {
            self.diag.log("BT-Toggle", format!("AudioPlaybackConnection succeeded for {}", device.display_name()));
            return ConnectionToggleResult {
                success: true,
                message: format!("Connected {}", device.display_name()),
                suggest_settings_fallback: false,
            };
        }

        if toggle_win32_bluetooth_services(bt_addr, device.is_audio_endpoint, connect) {
            self.diag.log(
                "BT-Toggle",
                format!("BluetoothSetServiceState({}) succeeded for {}", connect, device.display_name()),
            );
            return ConnectionToggleResult {
                success: true,
                message: if connect {
                    format!("Connected {}", device.display_name())
                } else {
                    format!("Disconnected {}", device.display_name())
                },
                suggest_settings_fallback: false,
            };
        }

        self.diag.log(
            "BT-Toggle",
            format!("BluetoothSetServiceState({}) did not succeed for {}", connect, device.display_name()),
        );
        ConnectionToggleResult {
            success: false,
            message: "Device did not respond or is out of range. You can open Windows Bluetooth Settings.".into(),
            suggest_settings_fallback: true,
        }
    }
}

fn try_audio_playback_connect(device_name: &str) -> bool {
    let Ok(selector) = AudioPlaybackConnection::GetDeviceSelector() else {
        return false;
    };
    let Ok(op) = DeviceInformation::FindAllAsyncAqsFilter(&selector) else {
        return false;
    };
    let Ok(endpoints) = op.get() else {
        return false;
    };

    let target_lower = device_name.to_lowercase();
    for i in 0..endpoints.Size().unwrap_or(0) {
        let Ok(ep) = endpoints.GetAt(i) else { continue };
        let Ok(name) = ep.Name() else { continue };
        let ep_name = name.to_string().to_lowercase();
        if ep_name.contains(&target_lower) || target_lower.contains(&ep_name) {
            let Ok(id) = ep.Id() else { continue };
            let Ok(conn) = AudioPlaybackConnection::TryCreateFromId(&HSTRING::from(id.to_string())) else {
                continue;
            };
            if let Ok(start_op) = conn.StartAsync() {
                let _ = start_op.get();
            }
            if let Ok(open_op) = conn.OpenAsync() {
                if let Ok(res) = open_op.get() {
                    return res.Status().ok() == Some(AudioPlaybackConnectionOpenResultStatus::Success);
                }
            }
        }
    }
    false
}

fn toggle_win32_bluetooth_services(bt_address: u64, is_audio: bool, connect: bool) -> bool {
    let find_params = BLUETOOTH_FIND_RADIO_PARAMS {
        dwSize: std::mem::size_of::<BLUETOOTH_FIND_RADIO_PARAMS>() as u32,
    };

    let mut h_radio = HANDLE::default();
    let Ok(h_find) = (unsafe { BluetoothFindFirstRadio(&find_params, &mut h_radio) }) else {
        return false;
    };
    if h_find.0.is_null() {
        return false;
    }

    let mut success = false;
    loop {
        if !h_radio.is_invalid() && !h_radio.0.is_null() {
            let _radio_guard = OwnedHandle(h_radio);
            let mut dev_info = BLUETOOTH_DEVICE_INFO {
                dwSize: std::mem::size_of::<BLUETOOTH_DEVICE_INFO>() as u32,
                Address: BLUETOOTH_ADDRESS {
                    Anonymous: BLUETOOTH_ADDRESS_0 { ullLong: bt_address },
                },
                ..Default::default()
            };

            if unsafe { BluetoothGetDeviceInfo(h_radio, &mut dev_info) } == 0 {
                let services: &[GUID] = if is_audio {
                    &[AUDIO_SINK_UUID, HANDSFREE_UUID, HEADSET_UUID]
                } else {
                    &[HID_UUID]
                };
                let flag = if connect {
                    BLUETOOTH_SERVICE_ENABLE
                } else {
                    BLUETOOTH_SERVICE_DISABLE
                };

                let mut any_ok = false;
                for svc in services {
                    if connect {
                        let _ = unsafe { BluetoothSetServiceState(h_radio, &dev_info, svc, BLUETOOTH_SERVICE_DISABLE) };
                    }
                    if unsafe { BluetoothSetServiceState(h_radio, &dev_info, svc, flag) } == 0 {
                        any_ok = true;
                    }
                }
                if any_ok {
                    success = true;
                    break;
                }
            }
        }

        h_radio = HANDLE::default();
        if unsafe { BluetoothFindNextRadio(h_find, &mut h_radio) }.is_err() {
            break;
        }
    }

    unsafe {
        let _ = BluetoothFindRadioClose(h_find);
    }
    success
}
