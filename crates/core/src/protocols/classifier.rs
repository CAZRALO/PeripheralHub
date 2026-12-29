use crate::models::DeviceKind;

pub struct DeviceClassifier;

impl DeviceClassifier {
    pub fn classify_from_metadata(
        name: Option<&str>,
        vendor_id: Option<u16>,
        product_id: Option<u16>,
        hid_usage_page: Option<u16>,
        hid_usage: Option<u16>,
        bluetooth_cod: Option<u32>,
        aep_category: Option<&str>,
    ) -> DeviceKind {
        if let Some(raw_name) = name {
            if !raw_name.trim().is_empty() {
                let n = raw_name.to_lowercase();
                if contains_any(
                    &n,
                    &["earbud", "buds", "airpod", "liberty", "hitune", "wf-", "freebuds", "soundcore", "open ear", "tws"],
                ) {
                    return DeviceKind::Earbuds;
                }
            }
        }

        if let Some(raw_cat) = aep_category {
            if !raw_cat.trim().is_empty() {
                let cat = raw_cat.to_lowercase();
                if cat.contains("mouse") {
                    return DeviceKind::Mouse;
                }
                if cat.contains("keyboard") {
                    return DeviceKind::Keyboard;
                }
                if cat.contains("headset") || cat.contains("headphone") {
                    return DeviceKind::Headset;
                }
                if cat.contains("earbud") || cat.contains("earphone") {
                    return DeviceKind::Earbuds;
                }
                if cat.contains("game") || cat.contains("controller") {
                    return DeviceKind::Gamepad;
                }
                if cat.contains("pen") || cat.contains("stylus") {
                    return DeviceKind::Stylus;
                }
                if cat.contains("speaker") {
                    return DeviceKind::Speaker;
                }
                if cat.contains("phone") {
                    return DeviceKind::Phone;
                }
            }
        }

        if let Some(cod) = bluetooth_cod {
            if cod != 0 {
                let major = (cod >> 8) & 0x1F;
                let minor = (cod >> 2) & 0x3F;
                if major == 0x05 {
                    if (minor & 0x30) == 0x20 || (minor & 0x20) == 0x20 {
                        return DeviceKind::Mouse;
                    }
                    if (minor & 0x10) == 0x10 {
                        return DeviceKind::Keyboard;
                    }
                    if minor == 0x01 || minor == 0x02 {
                        return DeviceKind::Gamepad;
                    }
                }
                if major == 0x04 {
                    if matches!(minor, 0x01 | 0x02 | 0x06) {
                        return DeviceKind::Headset;
                    }
                    if matches!(minor, 0x05 | 0x08) {
                        return DeviceKind::Speaker;
                    }
                }
                if major == 0x02 {
                    return DeviceKind::Phone;
                }
            }
        }

        if hid_usage_page == Some(0x01) {
            if hid_usage == Some(0x02) {
                return DeviceKind::Mouse;
            }
            if matches!(hid_usage, Some(0x06 | 0x07)) {
                return DeviceKind::Keyboard;
            }
            if matches!(hid_usage, Some(0x04 | 0x05)) {
                return DeviceKind::Gamepad;
            }
        }
        if hid_usage_page == Some(0x0D) {
            return DeviceKind::Stylus;
        }

        if let Some(raw_name) = name {
            if !raw_name.trim().is_empty() {
                let n = raw_name.to_lowercase();
                if contains_any(
                    &n,
                    &[
                        "earbud", "buds", "airpod", "liberty", "hitune", "wf-", "freebuds", "soundcore",
                        "open ear", "tws", "anker", "moondrop", "edifier", "galaxy buds", "pixel buds", "jabra",
                    ],
                ) {
                    return DeviceKind::Earbuds;
                }
                if contains_any(
                    &n,
                    &[
                        "headset", "headphone", "arctis", "cloud", "blackshark", "barracuda", "virtuoso",
                        "hs80", "wh-", "qc", "momentum", "hyperx", "sennheiser", "rog delta", "rog cetra",
                        "kraken", "nova",
                    ],
                ) {
                    return DeviceKind::Headset;
                }
                if contains_any(
                    &n,
                    &[
                        "mouse", "superlight", "viper", "deathadder", "basilisk", "orochi", "cobra", "naga",
                        "mx master", "mx anywhere", "g305", "g502", "g703", "g903", "aerox", "harpoon",
                        "katar", "lamzu", "pulsar", "aula sc", "sc650", "vgn", "vxe", "atk", "zaopin",
                        "darmoshark", "attack shark", "ajazz", "gladius", "harpe", "keris", "rog chakram",
                        "model o", "model d", "endgame", "ninjutso", "sora", "maya",
                    ],
                ) {
                    return DeviceKind::Mouse;
                }
                if contains_any(
                    &n,
                    &[
                        "keyboard", "keychron", "blackwidow", "huntsman", "deathstalker", "g915", "g715",
                        "mx keys", "mx mechanical", "apex", "k65", "k70", "k100", "nuphy", "wooting", "qmk",
                        "via", "epomaker", "monsgeek", "akko", "rainy75", "azoth", "falchion", "aula f",
                        "aula s", "rk61", "rk84", "royal kludge", "drunkdeer",
                    ],
                ) {
                    return DeviceKind::Keyboard;
                }
                if contains_any(
                    &n,
                    &["xbox", "dualsense", "dualshock", "controller", "gamepad", "joy-con", "pro controller", "8bitdo", "stadia"],
                ) {
                    return DeviceKind::Gamepad;
                }
                if contains_any(&n, &["pen", "stylus", "pencil", "wacom", "surface slim"]) {
                    return DeviceKind::Stylus;
                }
                if contains_any(&n, &["speaker", "soundbar", "boom", "jbl", "bose", "marshall"]) {
                    return DeviceKind::Speaker;
                }
                if contains_any(&n, &["iphone", "galaxy", "pixel", "realme", "xiaomi", "redmi", "oppo", "oneplus", "phone"]) {
                    return DeviceKind::Phone;
                }
            }
        }

        if matches!(vendor_id, Some(0x054C | 0x057E)) {
            return DeviceKind::Gamepad;
        }
        if vendor_id == Some(0x0951) {
            return DeviceKind::Headset;
        }
        if vendor_id == Some(0x3554) {
            return DeviceKind::Mouse;
        }
        if vendor_id == Some(0x3434) {
            return DeviceKind::Keyboard;
        }
        if vendor_id == Some(0x1532) && product_id.is_some() {
            return DeviceKind::Mouse;
        }

        DeviceKind::Generic
    }
}

fn contains_any(text: &str, terms: &[&str]) -> bool {
    terms.iter().any(|t| text.contains(t))
}
