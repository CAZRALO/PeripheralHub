use chrono::{DateTime, Utc};
use peripheral_hub_core::protocols::DeviceNameFormatter;
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::sync::Mutex;
use windows::core::{GUID, PCWSTR};
use windows::Win32::Devices::DeviceAndDriverInstallation::*;
use windows::Win32::Devices::HumanInterfaceDevice::*;
use windows::Win32::Foundation::*;
use windows::Win32::Devices::Properties::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Threading::*;
use windows::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};

pub const DEVPROP_TYPE_BYTE: DEVPROPTYPE = DEVPROPTYPE(0x00000003);
pub const DEVPROP_TYPE_UINT32: DEVPROPTYPE = DEVPROPTYPE(0x00000007);
pub const DEVPROP_TYPE_UINT64: DEVPROPTYPE = DEVPROPTYPE(0x00000009);
pub const DEVPROP_TYPE_GUID: DEVPROPTYPE = DEVPROPTYPE(0x0000000D);
pub const DEVPROP_TYPE_STRING: DEVPROPTYPE = DEVPROPTYPE(0x00000012);

pub const DEVPKEY_DEVICE_FRIENDLY_NAME: DEVPROPKEY = DEVPROPKEY {
    fmtid: GUID::from_u128(0xA45C254E_DF1C_4EFD_8020_67D146A850E0),
    pid: 14,
};
pub const DEVPKEY_DEVICE_CONTAINER_ID: DEVPROPKEY = DEVPROPKEY {
    fmtid: GUID::from_u128(0x8C7ED206_3F8A_4827_B3AB_AE9E1FAEFC6C),
    pid: 2,
};
pub const DEVPKEY_DEVICE_BUS_REPORTED_DESC: DEVPROPKEY = DEVPROPKEY {
    fmtid: GUID::from_u128(0x540B947E_8B40_45BC_A8A2_6A0B894CBDA2),
    pid: 4,
};
pub const DEVPKEY_BT_DEVICE_ADDRESS: DEVPROPKEY = DEVPROPKEY {
    fmtid: GUID::from_u128(0x2BD67D8B_8BEB_48D5_87E0_6CDA3428040A),
    pid: 1,
};
pub const DEVPKEY_BT_CLASS_OF_DEVICE: DEVPROPKEY = DEVPROPKEY {
    fmtid: GUID::from_u128(0x2BD67D8B_8BEB_48D5_87E0_6CDA3428040A),
    pid: 10,
};
pub const DEVPKEY_BT_BATTERY: DEVPROPKEY = DEVPROPKEY {
    fmtid: GUID::from_u128(0x104EA319_6EE2_4701_BD47_8DDBF425BBE5),
    pid: 2,
};

#[derive(Debug, Clone)]
pub struct HidEndpointInfo {
    pub device_path: String,
    pub vendor_id: u16,
    pub product_id: u16,
    pub version_number: u16,
    pub usage_page: u16,
    pub usage: u16,
    pub input_report_length: u16,
    pub output_report_length: u16,
    pub feature_report_length: u16,
    pub product_name: Option<String>,
    pub serial_number: Option<String>,
    pub container_id: Option<String>,
    pub manufacturer_name: Option<String>,
}

/// RAII wrapper for Win32 HANDLE.
pub struct OwnedHandle(pub HANDLE);

impl OwnedHandle {
    pub fn is_valid(&self) -> bool {
        !self.0.is_invalid() && !self.0.0.is_null()
    }
}

impl Drop for OwnedHandle {
    fn drop(&mut self) {
        if self.is_valid() {
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }
}

/// RAII wrapper for HDEVINFO.
pub struct OwnedDevInfoSet(pub HDEVINFO);

impl OwnedDevInfoSet {
    pub fn is_valid(&self) -> bool {
        !self.0.is_invalid() && self.0.0 != 0
    }
}

impl Drop for OwnedDevInfoSet {
    fn drop(&mut self) {
        if self.is_valid() {
            unsafe {
                let _ = SetupDiDestroyDeviceInfoList(self.0);
            }
        }
    }
}

struct CachedEndpoints {
    timestamp: DateTime<Utc>,
    items: Vec<HidEndpointInfo>,
}

pub struct HidTransport {
    cache: Mutex<Option<CachedEndpoints>>,
}

impl Default for HidTransport {
    fn default() -> Self {
        Self::new()
    }
}

impl HidTransport {
    pub fn new() -> Self {
        Self {
            cache: Mutex::new(None),
        }
    }

    pub fn enumerate_endpoints(&self) -> Vec<HidEndpointInfo> {
        {
            let guard = self.cache.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(c) = guard.as_ref() {
                if (Utc::now() - c.timestamp).num_milliseconds() < 800 {
                    return c.items.clone();
                }
            }
        }

        let items = enumerate_endpoints_uncached();
        let mut guard = self.cache.lock().unwrap_or_else(|e| e.into_inner());
        *guard = Some(CachedEndpoints {
            timestamp: Utc::now(),
            items: items.clone(),
        });
        items
    }

    pub fn open_read_write_overlapped(device_path: &str) -> OwnedHandle {
        let wide = to_wide_null(device_path);
        let h = unsafe {
            CreateFileW(
                PCWSTR(wide.as_ptr()),
                (GENERIC_READ | GENERIC_WRITE).0,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                None,
                OPEN_EXISTING,
                FILE_FLAG_OVERLAPPED,
                None,
            )
            .unwrap_or(INVALID_HANDLE_VALUE)
        };
        OwnedHandle(h)
    }

    pub fn open_read_overlapped(device_path: &str) -> OwnedHandle {
        let wide = to_wide_null(device_path);
        let h = unsafe {
            CreateFileW(
                PCWSTR(wide.as_ptr()),
                GENERIC_READ.0,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                None,
                OPEN_EXISTING,
                FILE_FLAG_OVERLAPPED,
                None,
            )
            .unwrap_or(INVALID_HANDLE_VALUE)
        };
        OwnedHandle(h)
    }

    pub fn write_and_read(
        handle: &OwnedHandle,
        request: &[u8],
        expected_read_len: usize,
        timeout_ms: u32,
    ) -> Option<Vec<u8>> {
        if !handle.is_valid() {
            return None;
        }

        // Write
        {
            let evt = OwnedHandle(unsafe { CreateEventW(None, true, false, None).ok()? });
            let mut ov = OVERLAPPED {
                hEvent: evt.0,
                ..Default::default()
            };
            let mut written = 0u32;
            let write_res = unsafe { WriteFile(handle.0, Some(request), Some(&mut written), Some(&mut ov)) };
            if write_res.is_err() {
                let err = unsafe { GetLastError() };
                if err != ERROR_IO_PENDING {
                    return None;
                }
                let wait = unsafe { WaitForSingleObject(evt.0, timeout_ms) };
                if wait != WAIT_OBJECT_0 {
                    unsafe {
                        let _ = CancelIoEx(handle.0, None);
                    }
                    return None;
                }
                if unsafe { GetOverlappedResult(handle.0, &ov, &mut written, false) }.is_err() {
                    return None;
                }
            }
        }

        // Read
        let mut buf = vec![0u8; expected_read_len];
        let evt = OwnedHandle(unsafe { CreateEventW(None, true, false, None).ok()? });
        let mut ov = OVERLAPPED {
            hEvent: evt.0,
            ..Default::default()
        };
        let mut bytes_read = 0u32;
        let read_res = unsafe { ReadFile(handle.0, Some(&mut buf), Some(&mut bytes_read), Some(&mut ov)) };
        if read_res.is_err() {
            let err = unsafe { GetLastError() };
            if err != ERROR_IO_PENDING {
                return None;
            }
            let wait = unsafe { WaitForSingleObject(evt.0, timeout_ms) };
            if wait != WAIT_OBJECT_0 {
                unsafe {
                    let _ = CancelIoEx(handle.0, None);
                }
                return None;
            }
            if unsafe { GetOverlappedResult(handle.0, &ov, &mut bytes_read, false) }.is_err() {
                return None;
            }
        }

        if bytes_read == 0 {
            return None;
        }
        buf.truncate(bytes_read as usize);
        Some(buf)
    }

    pub fn read_input_report_overlapped(handle: &OwnedHandle, length: usize, timeout_ms: u32) -> Option<Vec<u8>> {
        if !handle.is_valid() || length == 0 {
            return None;
        }
        let mut buf = vec![0u8; length];
        let evt = OwnedHandle(unsafe { CreateEventW(None, true, false, None).ok()? });
        let mut ov = OVERLAPPED {
            hEvent: evt.0,
            ..Default::default()
        };
        let mut bytes_read = 0u32;
        let res = unsafe { ReadFile(handle.0, Some(&mut buf), Some(&mut bytes_read), Some(&mut ov)) };
        if res.is_err() {
            let err = unsafe { GetLastError() };
            if err != ERROR_IO_PENDING {
                return None;
            }
            let wait = unsafe { WaitForSingleObject(evt.0, timeout_ms) };
            if wait != WAIT_OBJECT_0 {
                unsafe {
                    let _ = CancelIoEx(handle.0, None);
                }
                return None;
            }
            if unsafe { GetOverlappedResult(handle.0, &ov, &mut bytes_read, false) }.is_err() {
                return None;
            }
        }

        if bytes_read == 0 {
            None
        } else {
            buf.truncate(bytes_read as usize);
            Some(buf)
        }
    }

    pub fn set_feature(handle: &OwnedHandle, data: &[u8]) -> bool {
        if !handle.is_valid() {
            return false;
        }
        unsafe { HidD_SetFeature(handle.0, data.as_ptr() as _, data.len() as u32) }.as_bool()
    }

    pub fn get_feature(handle: &OwnedHandle, data: &mut [u8]) -> bool {
        if !handle.is_valid() {
            return false;
        }
        unsafe { HidD_GetFeature(handle.0, data.as_mut_ptr() as _, data.len() as u32) }.as_bool()
    }

    pub fn read_generic_hid_battery_feature(device_path: &str, feature_len: u16) -> Option<i32> {
        if feature_len == 0 || feature_len > 256 {
            return None;
        }
        let handle = Self::open_read_overlapped(device_path);
        if !handle.is_valid() {
            return None;
        }

        unsafe {
            let mut preparsed = PHIDP_PREPARSED_DATA::default();
            if !HidD_GetPreparsedData(handle.0, &mut preparsed).as_bool() || preparsed.0 == 0 {
                return None;
            }

            let mut result = None;
            let mut caps = HIDP_CAPS::default();
            if HidP_GetCaps(preparsed, &mut caps) == HIDP_STATUS_SUCCESS && caps.NumberFeatureValueCaps > 0 {
                let mut count = caps.NumberFeatureValueCaps;
                let mut value_caps = vec![HIDP_VALUE_CAPS::default(); count as usize];
                if HidP_GetValueCaps(HidP_Feature, value_caps.as_mut_ptr(), &mut count, preparsed)
                    == HIDP_STATUS_SUCCESS
                {
                    for vc in value_caps.iter().take(count as usize) {
                        let (umin, umax) = if vc.IsRange.as_bool() {
                            (vc.Anonymous.Range.UsageMin, vc.Anonymous.Range.UsageMax)
                        } else {
                            let u = vc.Anonymous.NotRange.Usage;
                            (u, u)
                        };
                        let is_bat_strength = vc.UsagePage == 0x0006 && umin <= 0x0020 && umax >= 0x0020;
                        let is_pct_remain = vc.UsagePage == 0x0085 && umin <= 0x0066 && umax >= 0x0066;
                        if !is_bat_strength && !is_pct_remain {
                            continue;
                        }
                        let mut report = vec![0u8; feature_len as usize];
                        report[0] = vc.ReportID;
                        if HidD_GetFeature(handle.0, report.as_mut_ptr() as _, feature_len as u32).as_bool() {
                            let target_usage = if is_bat_strength { 0x0020u16 } else { 0x0066u16 };
                            let mut val = 0u32;
                            if HidP_GetUsageValue(
                                HidP_Feature,
                                vc.UsagePage,
                                vc.LinkCollection,
                                target_usage,
                                &mut val,
                                preparsed,
                                &mut report,
                            ) == HIDP_STATUS_SUCCESS
                            {
                                let lmin = vc.LogicalMin;
                                let lmax = if vc.LogicalMax > lmin { vc.LogicalMax } else { 100 };
                                let span = (lmax - lmin).max(1) as f64;
                                let pct = ((val as i32 - lmin) as f64 * 100.0 / span).round() as i32;
                                result = Some(pct.clamp(0, 100));
                                break;
                            }
                        }
                    }
                }
            }

            let _ = HidD_FreePreparsedData(preparsed);
            result
        }
    }
}

fn enumerate_endpoints_uncached() -> Vec<HidEndpointInfo> {
    let mut list = Vec::new();
    let hid_guid = unsafe { HidD_GetHidGuid() };
    let Ok(raw_set) = (unsafe {
        SetupDiGetClassDevsW(
            Some(&hid_guid),
            None,
            None,
            DIGCF_PRESENT | DIGCF_DEVICEINTERFACE,
        )
    }) else {
        return list;
    };
    let dev_info_set = OwnedDevInfoSet(raw_set);
    if !dev_info_set.is_valid() {
        return list;
    }

    let mut index = 0u32;
    loop {
        let mut iface_data = SP_DEVICE_INTERFACE_DATA {
            cbSize: std::mem::size_of::<SP_DEVICE_INTERFACE_DATA>() as u32,
            ..Default::default()
        };
        if unsafe { SetupDiEnumDeviceInterfaces(dev_info_set.0, None, &hid_guid, index, &mut iface_data) }.is_err() {
            break;
        }
        index += 1;

        let mut required_size = 0u32;
        let _ = unsafe {
            SetupDiGetDeviceInterfaceDetailW(
                dev_info_set.0,
                &iface_data,
                None,
                0,
                Some(&mut required_size),
                None,
            )
        };
        if !(8..=4096).contains(&required_size) {
            continue;
        }

        let mut detail_buf = vec![0u8; required_size as usize];
        let cb_size = if std::mem::size_of::<usize>() == 8 { 8u32 } else { 6u32 };
        detail_buf[0..4].copy_from_slice(&cb_size.to_le_bytes());

        let mut dev_info = SP_DEVINFO_DATA {
            cbSize: std::mem::size_of::<SP_DEVINFO_DATA>() as u32,
            ..Default::default()
        };

        let ok = unsafe {
            SetupDiGetDeviceInterfaceDetailW(
                dev_info_set.0,
                &iface_data,
                Some(detail_buf.as_mut_ptr() as *mut SP_DEVICE_INTERFACE_DETAIL_DATA_W),
                required_size,
                None,
                Some(&mut dev_info),
            )
        };
        if ok.is_err() {
            continue;
        }

        let path = utf16_bytes_to_string(&detail_buf[4..]);
        if path.trim().is_empty() {
            continue;
        }

        let container_id = read_container_id(dev_info_set.0, &dev_info);
        let bus_desc = read_string_property(dev_info_set.0, &dev_info, &DEVPKEY_DEVICE_BUS_REPORTED_DESC);
        let friendly_desc = read_string_property(dev_info_set.0, &dev_info, &DEVPKEY_DEVICE_FRIENDLY_NAME);

        if let Some(ep) = try_inspect_endpoint(&path, container_id, bus_desc.as_deref(), friendly_desc.as_deref()) {
            list.push(ep);
        }
    }

    list
}

fn try_inspect_endpoint(
    device_path: &str,
    container_id: Option<String>,
    bus_desc: Option<&str>,
    friendly_desc: Option<&str>,
) -> Option<HidEndpointInfo> {
    let wide = to_wide_null(device_path);
    let handle = OwnedHandle(unsafe {
        CreateFileW(
            PCWSTR(wide.as_ptr()),
            0, // desiredAccess=0 inspects OS-locked Mouse/Keyboard collections safely
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            None,
            OPEN_EXISTING,
            FILE_FLAGS_AND_ATTRIBUTES(0),
            None,
        )
        .ok()?
    });
    if !handle.is_valid() {
        return None;
    }

    let mut attrs = HIDD_ATTRIBUTES {
        Size: std::mem::size_of::<HIDD_ATTRIBUTES>() as u32,
        ..Default::default()
    };
    if !unsafe { HidD_GetAttributes(handle.0, &mut attrs) }.as_bool() {
        return None;
    }

    unsafe {
        let mut preparsed = PHIDP_PREPARSED_DATA::default();
        if !HidD_GetPreparsedData(handle.0, &mut preparsed).as_bool() || preparsed.0 == 0 {
            return None;
        }
        let mut caps = HIDP_CAPS::default();
        let status = HidP_GetCaps(preparsed, &mut caps);
        let _ = HidD_FreePreparsedData(preparsed);
        if status != HIDP_STATUS_SUCCESS {
            return None;
        }

        let mut product_name = read_hid_string(handle.0, |h, buf| HidD_GetProductString(h, buf.as_mut_ptr() as _, (buf.len() * 2) as u32).as_bool());
        if product_name.as_deref().map(|s| s.trim().is_empty()).unwrap_or(true)
            || DeviceNameFormatter::is_generic_usb_name(product_name.as_deref())
        {
            if let Some(bd) = bus_desc.filter(|s| !DeviceNameFormatter::is_generic_usb_name(Some(s))) {
                product_name = Some(bd.to_string());
            } else if let Some(fd) = friendly_desc.filter(|s| !DeviceNameFormatter::is_generic_usb_name(Some(s))) {
                product_name = Some(fd.to_string());
            } else if product_name.is_none() {
                product_name = bus_desc.map(str::to_string);
            }
        }

        let manufacturer_name = read_hid_string(handle.0, |h, buf| HidD_GetManufacturerString(h, buf.as_mut_ptr() as _, (buf.len() * 2) as u32).as_bool());
        let serial_number = read_hid_string(handle.0, |h, buf| HidD_GetSerialNumberString(h, buf.as_mut_ptr() as _, (buf.len() * 2) as u32).as_bool());

        Some(HidEndpointInfo {
            device_path: device_path.to_string(),
            vendor_id: attrs.VendorID,
            product_id: attrs.ProductID,
            version_number: attrs.VersionNumber,
            usage_page: caps.UsagePage,
            usage: caps.Usage,
            input_report_length: caps.InputReportByteLength,
            output_report_length: caps.OutputReportByteLength,
            feature_report_length: caps.FeatureReportByteLength,
            product_name,
            serial_number,
            container_id,
            manufacturer_name,
        })
    }
}

unsafe fn read_hid_string<F: FnOnce(HANDLE, &mut [u16]) -> bool>(handle: HANDLE, f: F) -> Option<String> {
    let mut buf = [0u16; 128];
    if !f(handle, &mut buf) {
        return None;
    }
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    let s = String::from_utf16_lossy(&buf[..end]).trim().to_string();
    if s.is_empty() { None } else { Some(s) }
}

pub fn read_battery_byte(dev_info_set: HDEVINFO, dev_info: &SP_DEVINFO_DATA) -> Option<u8> {
    let mut buf = [0u8; 16];
    let mut prop_type = DEVPROPTYPE::default();
    let mut req = 0u32;
    let ok = unsafe {
        SetupDiGetDevicePropertyW(
            dev_info_set,
            dev_info,
            &DEVPKEY_BT_BATTERY,
            &mut prop_type,
            Some(&mut buf),
            Some(&mut req),
            0,
        )
    };
    if ok.is_err() {
        return None;
    }
    if req >= 1 && prop_type == DEVPROP_TYPE_BYTE {
        return Some(buf[0]);
    }
    if req >= 4 && prop_type == DEVPROP_TYPE_UINT32 {
        let v = u32::from_le_bytes([buf[0], buf[1], buf[2], buf[3]]).min(100);
        return Some(v as u8);
    }
    None
}

pub fn read_container_id(dev_info_set: HDEVINFO, dev_info: &SP_DEVINFO_DATA) -> Option<String> {
    let mut buf = [0u8; 16];
    let mut prop_type = DEVPROPTYPE::default();
    let mut req = 0u32;
    let ok = unsafe {
        SetupDiGetDevicePropertyW(
            dev_info_set,
            dev_info,
            &DEVPKEY_DEVICE_CONTAINER_ID,
            &mut prop_type,
            Some(&mut buf),
            Some(&mut req),
            0,
        )
    };
    if ok.is_ok() && req == 16 && prop_type == DEVPROP_TYPE_GUID {
        let g = GUID::from_values(
            u32::from_le_bytes([buf[0], buf[1], buf[2], buf[3]]),
            u16::from_le_bytes([buf[4], buf[5]]),
            u16::from_le_bytes([buf[6], buf[7]]),
            [buf[8], buf[9], buf[10], buf[11], buf[12], buf[13], buf[14], buf[15]],
        );
        if g == GUID::zeroed() {
            return None;
        }
        return Some(format!("{:?}", g).to_lowercase());
    }
    None
}

pub fn read_string_property(dev_info_set: HDEVINFO, dev_info: &SP_DEVINFO_DATA, key: &DEVPROPKEY) -> Option<String> {
    let mut prop_type = DEVPROPTYPE::default();
    let mut req = 0u32;
    let _ = unsafe {
        SetupDiGetDevicePropertyW(dev_info_set, dev_info, key, &mut prop_type, None, Some(&mut req), 0)
    };
    if req == 0 || req > 2048 {
        return None;
    }
    let mut buf = vec![0u8; req as usize];
    let ok = unsafe {
        SetupDiGetDevicePropertyW(
            dev_info_set,
            dev_info,
            key,
            &mut prop_type,
            Some(&mut buf),
            Some(&mut req),
            0,
        )
    };
    if ok.is_err() || prop_type != DEVPROP_TYPE_STRING {
        return None;
    }
    let s = utf16_bytes_to_string(&buf);
    if s.is_empty() { None } else { Some(s) }
}

pub fn read_bluetooth_address(dev_info_set: HDEVINFO, dev_info: &SP_DEVINFO_DATA) -> Option<u64> {
    let mut buf = [0u8; 64];
    let mut prop_type = DEVPROPTYPE::default();
    let mut req = 0u32;
    let ok = unsafe {
        SetupDiGetDevicePropertyW(
            dev_info_set,
            dev_info,
            &DEVPKEY_BT_DEVICE_ADDRESS,
            &mut prop_type,
            Some(&mut buf),
            Some(&mut req),
            0,
        )
    };
    if ok.is_err() {
        return None;
    }
    if prop_type == DEVPROP_TYPE_UINT64 && req >= 8 {
        return Some(u64::from_le_bytes([
            buf[0], buf[1], buf[2], buf[3], buf[4], buf[5], buf[6], buf[7],
        ]));
    }
    if prop_type == DEVPROP_TYPE_STRING {
        let s = utf16_bytes_to_string(&buf[..(req as usize).min(buf.len())]);
        let clean = s.replace([':', '-'], "");
        return u64::from_str_radix(clean.trim(), 16).ok();
    }
    None
}

pub fn read_bluetooth_cod(dev_info_set: HDEVINFO, dev_info: &SP_DEVINFO_DATA) -> Option<u32> {
    let mut buf = [0u8; 8];
    let mut prop_type = DEVPROPTYPE::default();
    let mut req = 0u32;
    let ok = unsafe {
        SetupDiGetDevicePropertyW(
            dev_info_set,
            dev_info,
            &DEVPKEY_BT_CLASS_OF_DEVICE,
            &mut prop_type,
            Some(&mut buf),
            Some(&mut req),
            0,
        )
    };
    if ok.is_ok() && prop_type == DEVPROP_TYPE_UINT32 && req >= 4 {
        return Some(u32::from_le_bytes([buf[0], buf[1], buf[2], buf[3]]));
    }
    None
}

pub fn to_wide_null(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
}

pub fn utf16_bytes_to_string(bytes: &[u8]) -> String {
    let u16s: Vec<u16> = bytes
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .take_while(|&c| c != 0)
        .collect();
    String::from_utf16_lossy(&u16s).trim().to_string()
}
