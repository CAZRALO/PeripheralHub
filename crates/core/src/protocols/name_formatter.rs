use crate::models::DeviceKind;

pub struct DeviceNameFormatter;

const KNOWN_USB_RECEIVERS: &[(u16, u16, &str)] = &[
    (0x046D, 0xC547, "Logitech PRO X SUPERLIGHT"),
    (0x046D, 0xC54D, "Logitech PRO X SUPERLIGHT 2"),
    (0x046D, 0xC53F, "Logitech Lightspeed"),
    (0x046D, 0xC539, "Logitech G PRO Wireless"),
    (0x046D, 0xC541, "Logitech G305 Lightspeed"),
    (0x046D, 0xC545, "Logitech G705 Lightspeed"),
    (0x046D, 0xC548, "Logitech Bolt"),
    (0x046D, 0xC52B, "Logitech Unifying"),
    (0x046D, 0x0AB5, "Logitech G733 Wireless"),
    (0x046D, 0x0ABA, "Logitech PRO X 2 Lightspeed"),
    (0x1532, 0x00B3, "Razer HyperPolling Dongle"),
    (0x1532, 0x00A4, "Razer Mouse Dock Pro"),
    (0x1532, 0x00AA, "Razer Viper V2 Pro"),
    (0x1532, 0x00C0, "Razer Viper V3 Pro"),
    (0x1532, 0x00B7, "Razer DeathAdder V3 Pro"),
    (0x1532, 0x00AB, "Razer Basilisk V3 Pro"),
    (0x1532, 0x0095, "Razer Orochi V2"),
    (0x1532, 0x0528, "Razer BlackShark V2 Pro"),
    (0x1038, 0x2202, "SteelSeries Arctis Nova 7"),
    (0x1038, 0x220A, "SteelSeries Arctis Nova 7X"),
    (0x1038, 0x12E0, "SteelSeries Arctis Nova Pro"),
    (0x1038, 0x183A, "SteelSeries Aerox 3 Wireless"),
    (0x1038, 0x1854, "SteelSeries Aerox 5 Wireless"),
    (0x1038, 0x1858, "SteelSeries Aerox 9 Wireless"),
    (0x1B1C, 0x1B66, "Corsair Slipstream"),
    (0x1B1C, 0x0A42, "Corsair Virtuoso Wireless"),
    (0x1B1C, 0x0A6B, "Corsair HS80 Wireless"),
    (0x0951, 0x16EA, "HyperX Cloud II Wireless"),
    (0x03F0, 0x098D, "HyperX Cloud Alpha Wireless"),
    (0x03F0, 0x05B7, "HyperX Cloud III Wireless"),
    (0x0B05, 0x1AC8, "ASUS ROG Omni Receiver"),
    (0x0B05, 0x1AA6, "ASUS ROG Harpe Ace"),
    (0x0B05, 0x1B26, "ASUS ROG Keris II Ace"),
    (0x0B05, 0x1A85, "ASUS ROG Azoth"),
    (0x3434, 0xD023, "Keychron Link 2.4G"),
    (0x3434, 0xD030, "Keychron Pro"),
    (0x2DC8, 0x3106, "8BitDo Ultimate 2.4G"),
    (0x2DC8, 0x3109, "8BitDo 2.4G Receiver"),
    (0x3554, 0xF508, "VGN / VXE 2.4G Mouse"),
    (0x3554, 0xF509, "ATK / VXE 4K Dongle"),
    (0x373B, 0x1001, "Lamzu / Pulsar 2.4G"),
];

const FILLER_TOKENS: &[&str] = &[
    "2.4g", "2.4ghz", "wireless", "bluetooth", "bt", "ble", "gaming", "device",
    "dongle", "receiver", "usb", "hid", "controller", "headset", "headphones",
    "headphone", "earbuds", "earbud", "mouse", "keyboard", "input", "composite",
    "compliant",
];

const BRAND_PREFIXES: &[&str] = &[
    "aula", "logitech", "razer", "steelseries", "corsair", "keychron", "hyperx",
    "asus", "rog", "soundcore", "anker", "ugreen", "hitune", "sony", "apple",
    "edifier", "moondrop", "samsung", "lenovo", "realme", "xiaomi", "redmi",
    "vgn", "vxe", "atk", "zaopin", "darmoshark", "ajazz", "epomaker", "akko",
];

const GENERIC_CHIP_MFRS: &[&str] = &[
    "lxddz", "compx", "beken", "telink", "sinowealth", "mosart",
    "microsoft", "standard system devices", "standard usb host controller",
    "generic", "unknown",
];

impl DeviceNameFormatter {
    pub fn are_equivalent_model_names(a: &str, b: &str) -> bool {
        if a.trim().is_empty() || b.trim().is_empty() {
            return false;
        }
        let na = normalize_alnum(a);
        let nb = normalize_alnum(b);
        na.len() >= 3 && na == nb
    }

    pub fn lookup_known_usb_name(vendor_id: u16, product_id: u16) -> Option<&'static str> {
        KNOWN_USB_RECEIVERS
            .iter()
            .find(|(v, p, _)| *v == vendor_id && *p == product_id)
            .map(|(_, _, n)| *n)
    }

    pub fn is_generic_chip_manufacturer(manufacturer: Option<&str>) -> bool {
        let Some(m) = manufacturer else { return true };
        let trimmed = m.trim().to_lowercase();
        trimmed.is_empty() || GENERIC_CHIP_MFRS.contains(&trimmed.as_str())
    }

    pub fn is_generic_usb_name(name: Option<&str>) -> bool {
        let Some(n) = name else { return true };
        if n.trim().is_empty() {
            return true;
        }
        let tokens = tokenize(n);
        tokens.is_empty() || tokens.iter().all(|t| is_filler(t))
    }

    pub fn clean_display_name(raw_name: &str) -> String {
        if raw_name.trim().is_empty() {
            return "Peripheral".to_string();
        }
        let spaced = raw_name.replace(['_', '-'], " ");
        let mut kept: Vec<&str> = Vec::new();
        for part in spaced.split_whitespace() {
            let lower = part.to_lowercase();
            if (lower == "receiver" || lower == "dongle")
                && !kept.is_empty()
                && !kept.iter().all(|k| is_filler(k))
            {
                continue;
            }
            kept.push(part);
        }
        if kept.is_empty() {
            raw_name.trim().to_string()
        } else {
            kept.join(" ")
        }
    }

    pub fn format_generic_fallback(kind: DeviceKind) -> &'static str {
        match kind {
            DeviceKind::Mouse => "2.4G Mouse",
            DeviceKind::Keyboard => "2.4G Keyboard",
            DeviceKind::Headset => "2.4G Headset",
            DeviceKind::Earbuds => "2.4G Earbuds",
            DeviceKind::Gamepad => "2.4G Gamepad",
            _ => "2.4G Device",
        }
    }

    pub fn format_compact_taskbar_name(display_name: &str, kind: DeviceKind, max_length: usize) -> String {
        if Self::is_generic_usb_name(Some(display_name)) {
            return Self::get_compact_kind_label(kind).to_string();
        }
        let cleaned = Self::clean_display_name(display_name);
        let meaningful: Vec<&str> = tokenize(&cleaned).into_iter().filter(|t| !is_filler(t)).collect();
        if meaningful.is_empty() {
            return Self::get_compact_kind_label(kind).to_string();
        }

        let mut model_tokens = meaningful;
        while model_tokens.len() > 1 && is_brand_prefix(model_tokens[0]) {
            model_tokens.remove(0);
        }

        let combined = model_tokens.join(" ");
        if combined.len() <= max_length {
            return format_single_token_case(&combined);
        }

        if let Some(alpha_num) = model_tokens.iter().rev().find(|t| {
            t.len() >= 3
                && t.len() <= max_length
                && t.chars().any(|c| c.is_ascii_digit())
                && t.chars().any(|c| c.is_alphabetic())
        }) {
            return (*alpha_num).to_string();
        }

        if model_tokens.len() >= 2 && model_tokens[model_tokens.len() - 1].len() <= 2 {
            let pair = format!(
                "{} {}",
                model_tokens[model_tokens.len() - 2],
                model_tokens[model_tokens.len() - 1]
            );
            if pair.len() <= max_length {
                return format_single_token_case(&pair);
            }
        }

        if let Some(best) = model_tokens
            .iter()
            .filter(|t| t.len() <= max_length && !t.chars().all(|c| c.is_ascii_digit()))
            .max_by_key(|t| t.len())
        {
            return format_single_token_case(best);
        }

        let fallback = format_single_token_case(model_tokens[0]);
        if fallback.len() <= max_length {
            fallback
        } else {
            fallback.chars().take(max_length).collect()
        }
    }

    pub fn get_compact_kind_label(kind: DeviceKind) -> &'static str {
        match kind {
            DeviceKind::Mouse => "Mouse",
            DeviceKind::Keyboard => "KB",
            DeviceKind::Headset => "Headset",
            DeviceKind::Earbuds => "Buds",
            DeviceKind::Gamepad => "Pad",
            DeviceKind::Stylus => "Pen",
            DeviceKind::Speaker => "Speaker",
            DeviceKind::Phone => "Phone",
            DeviceKind::Generic => "Device",
        }
    }
}

fn normalize_alnum(text: &str) -> String {
    text.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(|c| c.to_uppercase())
        .collect()
}

fn tokenize(text: &str) -> Vec<&str> {
    text.split([' ', '-', '_', '/', '(', ')'])
        .filter(|s| !s.is_empty())
        .collect()
}

fn is_filler(token: &str) -> bool {
    FILLER_TOKENS.contains(&token.to_lowercase().as_str())
}

fn is_brand_prefix(token: &str) -> bool {
    BRAND_PREFIXES.contains(&token.to_lowercase().as_str())
}

fn format_single_token_case(value: &str) -> String {
    if value.len() >= 4
        && !value.chars().any(|c| c.is_ascii_digit())
        && value.chars().all(|c| !c.is_alphabetic() || c.is_uppercase())
    {
        let mut chars = value.chars();
        if let Some(first) = chars.next() {
            let mut out: String = first.to_uppercase().collect();
            for ch in chars {
                out.extend(ch.to_lowercase());
            }
            return out;
        }
    }
    value.to_string()
}
