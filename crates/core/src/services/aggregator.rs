use crate::models::{ChargingState, ConnectionTransport, DeviceCustomization, DeviceKind, PeripheralDevice};
use crate::protocols::DeviceNameFormatter;
use std::collections::{HashMap, HashSet};

pub struct DeviceAggregatorService;

impl DeviceAggregatorService {
    pub fn aggregate(
        &self,
        candidates: Vec<(i32, PeripheralDevice)>,
        customizations: &HashMap<String, DeviceCustomization>,
        pinned_device_id: Option<&str>,
    ) -> Vec<PeripheralDevice> {
        let mut sorted = candidates;
        sorted.sort_by(|a, b| {
            b.1.is_connected
                .cmp(&a.1.is_connected)
                .then_with(|| b.1.battery_percent.is_some().cmp(&a.1.battery_percent.is_some()))
                .then_with(|| b.0.cmp(&a.0))
        });

        let mut merged: Vec<PeripheralDevice> = Vec::new();
        for (_, candidate) in sorted {
            if let Some(idx) = find_match_index(&merged, &candidate) {
                let primary = merged[idx].clone();
                merged[idx] = merge_pair(primary, candidate);
            } else {
                merged.push(candidate);
            }
        }

        resolve_generic_dongle_names(&mut merged);
        collapse_dual_mode_siblings(&mut merged);

        for dev in &mut merged {
            let matches_pin = pinned_device_id
                .map(|p| p.eq_ignore_ascii_case(&dev.id))
                .unwrap_or(false);

            if let Some(cust) = find_case_insensitive(customizations, &dev.id) {
                dev.custom_name = cust.custom_name.clone();
                dev.custom_kind = cust.custom_kind;
                dev.is_pinned = cust.is_pinned || matches_pin;
                dev.is_hidden = cust.is_hidden;
                dev.notifications_enabled = cust.notifications_enabled;
                dev.custom_low_threshold = cust.custom_low_threshold;
                dev.custom_critical_threshold = cust.custom_critical_threshold;
                dev.snooze_until_utc = cust.snooze_until_utc;
                dev.last_charged_utc = cust.last_charged_utc;
            } else if matches_pin {
                dev.is_pinned = true;
            }
        }

        merged.sort_by(|a, b| {
            b.is_connected
                .cmp(&a.is_connected)
                .then_with(|| b.is_pinned.cmp(&a.is_pinned))
                .then_with(|| a.battery_percent.unwrap_or(999).cmp(&b.battery_percent.unwrap_or(999)))
                .then_with(|| a.display_name().to_lowercase().cmp(&b.display_name().to_lowercase()))
        });

        merged
    }
}

fn find_case_insensitive<'a>(
    map: &'a HashMap<String, DeviceCustomization>,
    id: &str,
) -> Option<&'a DeviceCustomization> {
    map.get(id)
        .or_else(|| map.iter().find(|(k, _)| k.eq_ignore_ascii_case(id)).map(|(_, v)| v))
}

fn find_match_index(existing: &[PeripheralDevice], candidate: &PeripheralDevice) -> Option<usize> {
    for (i, e) in existing.iter().enumerate() {
        if e.id.eq_ignore_ascii_case(&candidate.id) {
            return Some(i);
        }
        if let (Some(bt1), Some(bt2)) = (e.bluetooth_address, candidate.bluetooth_address) {
            if bt1 != 0 && bt1 == bt2 {
                return Some(i);
            }
        }
        if let (Some(c1), Some(c2)) = (e.container_id.as_deref(), candidate.container_id.as_deref()) {
            if !c1.is_empty() && !is_empty_guid(c1) && c1.eq_ignore_ascii_case(c2) {
                return Some(i);
            }
        }
        if let (Some(v1), Some(v2), Some(p1), Some(p2), Some(s1), Some(s2)) = (
            e.vendor_id,
            candidate.vendor_id,
            e.product_id,
            candidate.product_id,
            e.serial_number.as_deref(),
            candidate.serial_number.as_deref(),
        ) {
            if v1 == v2 && p1 == p2 && !s1.trim().is_empty() && s1.eq_ignore_ascii_case(s2) {
                return Some(i);
            }
        }
        if !e.is_connected
            && !candidate.is_connected
            && e.transport == candidate.transport
            && !e.native_name.trim().is_empty()
            && e.native_name.trim().eq_ignore_ascii_case(candidate.native_name.trim())
        {
            return Some(i);
        }
    }
    None
}

fn is_empty_guid(s: &str) -> bool {
    s == "00000000-0000-0000-0000-000000000000" || s == "{00000000-0000-0000-0000-000000000000}"
}

fn merge_pair(primary: PeripheralDevice, secondary: PeripheralDevice) -> PeripheralDevice {
    let has_primary_bat = primary.battery_percent.is_some();
    PeripheralDevice {
        id: if primary.id.len() <= secondary.id.len() {
            primary.id
        } else {
            secondary.id
        },
        hardware_id: primary.hardware_id.or(secondary.hardware_id),
        container_id: primary.container_id.or(secondary.container_id),
        bluetooth_address: primary.bluetooth_address.or(secondary.bluetooth_address),
        vendor_id: primary.vendor_id.or(secondary.vendor_id),
        product_id: primary.product_id.or(secondary.product_id),
        serial_number: primary.serial_number.or(secondary.serial_number),
        native_name: if !primary.native_name.trim().is_empty() {
            primary.native_name
        } else {
            secondary.native_name
        },
        kind: if primary.kind != DeviceKind::Generic {
            primary.kind
        } else {
            secondary.kind
        },
        transport: if primary.transport != ConnectionTransport::Unknown {
            primary.transport
        } else {
            secondary.transport
        },
        battery_percent: primary.battery_percent.or(secondary.battery_percent),
        charging_state: if primary.charging_state != ChargingState::Unknown {
            primary.charging_state
        } else {
            secondary.charging_state
        },
        voltage_millivolts: primary.voltage_millivolts.or(secondary.voltage_millivolts),
        is_connected: primary.is_connected || secondary.is_connected,
        is_paired: primary.is_paired || secondary.is_paired,
        can_toggle_connection: primary.can_toggle_connection || secondary.can_toggle_connection,
        is_audio_endpoint: primary.is_audio_endpoint || secondary.is_audio_endpoint,
        is_demo: primary.is_demo && secondary.is_demo,
        provider_name: if has_primary_bat {
            primary.provider_name
        } else {
            secondary.provider_name
        },
        last_updated_utc: primary.last_updated_utc.max(secondary.last_updated_utc),
        ..Default::default()
    }
}

fn resolve_generic_dongle_names(merged: &mut [PeripheralDevice]) {
    let snapshot: Vec<(ConnectionTransport, bool, bool, DeviceKind, String)> = merged
        .iter()
        .map(|d| (d.transport, d.is_paired, d.is_connected, d.kind, d.native_name.clone()))
        .collect();

    for (i, dev) in merged.iter_mut().enumerate() {
        if dev.transport != ConnectionTransport::Dongle24GHz
            || !DeviceNameFormatter::is_generic_usb_name(Some(&dev.native_name))
        {
            continue;
        }

        let mut resolved: Option<String> = None;
        if let (Some(vid), Some(pid)) = (dev.vendor_id, dev.product_id) {
            if let Some(known) = DeviceNameFormatter::lookup_known_usb_name(vid, pid) {
                resolved = Some(known.to_string());
            }
        }

        if resolved.is_none() && dev.kind != DeviceKind::Generic {
            let mut unique_matches: Vec<String> = Vec::new();
            for (j, (tr, paired, connected, kind, name)) in snapshot.iter().enumerate() {
                if i == j {
                    continue;
                }
                if *paired
                    && !*connected
                    && matches!(tr, ConnectionTransport::BluetoothLE | ConnectionTransport::BluetoothClassic)
                    && *kind == dev.kind
                    && !DeviceNameFormatter::is_generic_usb_name(Some(name))
                {
                    let cleaned = DeviceNameFormatter::clean_display_name(name);
                    if !unique_matches.iter().any(|m| m.eq_ignore_ascii_case(&cleaned)) {
                        unique_matches.push(cleaned);
                    }
                }
            }
            if unique_matches.len() == 1 {
                resolved = unique_matches.into_iter().next();
            }
        }

        let final_name = resolved.unwrap_or_else(|| DeviceNameFormatter::format_generic_fallback(dev.kind).to_string());
        if final_name != dev.native_name {
            dev.native_name = final_name;
        }
    }
}

fn collapse_dual_mode_siblings(merged: &mut Vec<PeripheralDevice>) {
    let mut redundant = HashSet::new();

    for i in 0..merged.len() {
        if merged[i].transport != ConnectionTransport::Dongle24GHz || !merged[i].is_connected {
            continue;
        }
        let dongle_kind = merged[i].kind;
        let dongle_name = merged[i].native_name.clone();
        let mut matched = false;

        for j in 0..merged.len() {
            if i == j || redundant.contains(&j) {
                continue;
            }
            let bt = &merged[j];
            if bt.is_connected
                || !matches!(bt.transport, ConnectionTransport::BluetoothLE | ConnectionTransport::BluetoothClassic)
            {
                continue;
            }
            if bt.kind != dongle_kind && bt.kind != DeviceKind::Generic && dongle_kind != DeviceKind::Generic {
                continue;
            }
            if DeviceNameFormatter::are_equivalent_model_names(&dongle_name, &bt.native_name) {
                matched = true;
                redundant.insert(j);
            }
        }
        if matched {
            merged[i].is_dual_mode = true;
        }
    }

    if !redundant.is_empty() {
        let mut idx = 0;
        merged.retain(|_| {
            let keep = !redundant.contains(&idx);
            idx += 1;
            keep
        });
    }
}
