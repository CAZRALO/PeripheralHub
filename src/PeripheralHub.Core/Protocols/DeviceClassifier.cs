using PeripheralHub.Core.Models;

namespace PeripheralHub.Core.Protocols;

public static class DeviceClassifier
{
    public static DeviceKind ClassifyFromMetadata(
        string? name,
        ushort? vendorId = null,
        ushort? productId = null,
        ushort? hidUsagePage = null,
        ushort? hidUsage = null,
        uint? bluetoothClassOfDevice = null,
        string? aepCategory = null)
    {
        if (!string.IsNullOrWhiteSpace(name))
        {
            string n = name.ToLowerInvariant();
            if (ContainsAny(n, "earbud", "buds", "airpod", "liberty", "hitune", "wf-", "freebuds", "soundcore", "open ear", "tws"))
                return DeviceKind.Earbuds;
        }

        if (!string.IsNullOrWhiteSpace(aepCategory))
        {
            string cat = aepCategory.ToLowerInvariant();
            if (cat.Contains("mouse")) return DeviceKind.Mouse;
            if (cat.Contains("keyboard")) return DeviceKind.Keyboard;
            if (cat.Contains("headset") || cat.Contains("headphone")) return DeviceKind.Headset;
            if (cat.Contains("earbud") || cat.Contains("earphone")) return DeviceKind.Earbuds;
            if (cat.Contains("game") || cat.Contains("controller")) return DeviceKind.Gamepad;
            if (cat.Contains("pen") || cat.Contains("stylus")) return DeviceKind.Stylus;
            if (cat.Contains("speaker")) return DeviceKind.Speaker;
            if (cat.Contains("phone")) return DeviceKind.Phone;
        }

        if (bluetoothClassOfDevice is { } cod && cod != 0)
        {
            uint major = (cod >> 8) & 0x1F;
            uint minor = (cod >> 2) & 0x3F;
            if (major == 0x05) // Peripheral
            {
                if ((minor & 0x30) == 0x20 || (minor & 0x20) == 0x20) return DeviceKind.Mouse;
                if ((minor & 0x10) == 0x10) return DeviceKind.Keyboard;
                if (minor is 0x01 or 0x02) return DeviceKind.Gamepad;
            }
            if (major == 0x04) // Audio/Video
            {
                if (minor is 0x01 or 0x02 or 0x06) return DeviceKind.Headset;
                if (minor is 0x05 or 0x08) return DeviceKind.Speaker;
            }
            if (major == 0x02) return DeviceKind.Phone;
        }

        if (hidUsagePage == 0x01)
        {
            if (hidUsage == 0x02) return DeviceKind.Mouse;
            if (hidUsage is 0x06 or 0x07) return DeviceKind.Keyboard;
            if (hidUsage is 0x04 or 0x05) return DeviceKind.Gamepad;
        }
        if (hidUsagePage == 0x0D) return DeviceKind.Stylus;

        if (!string.IsNullOrWhiteSpace(name))
        {
            string n = name.ToLowerInvariant();
            if (ContainsAny(n, "earbud", "buds", "airpod", "liberty", "hitune", "wf-", "freebuds", "soundcore", "open ear", "tws", "anker", "moondrop", "edifier", "galaxy buds", "pixel buds", "jabra"))
                return DeviceKind.Earbuds;
            if (ContainsAny(n, "headset", "headphone", "arctis", "cloud", "blackshark", "barracuda", "virtuoso", "hs80", "wh-", "qc", "momentum", "hyperx", "sennheiser", "rog delta", "rog cetra", "kraken", "nova"))
                return DeviceKind.Headset;
            if (ContainsAny(n, "mouse", "superlight", "viper", "deathadder", "basilisk", "orochi", "cobra", "naga", "mx master", "mx anywhere", "g305", "g502", "g703", "g903", "aerox", "harpoon", "katar", "lamzu", "pulsar", "aula sc", "sc650", "vgn", "vxe", "atk", "zaopin", "darmoshark", "attack shark", "ajazz", "gladius", "harpe", "keris", "rog chakram", "model o", "model d", "endgame", "ninjutso", "sora", "maya"))
                return DeviceKind.Mouse;
            if (ContainsAny(n, "keyboard", "keychron", "blackwidow", "huntsman", "deathstalker", "g915", "g715", "mx keys", "mx mechanical", "apex", "k65", "k70", "k100", "nuPhy", "wooting", "qmk", "via", "epomaker", "monsgeek", "akko", "rainy75", "azoth", "falchion", "aula f", "aula s", "rk61", "rk84", "royal kludge", "drunkdeer"))
                return DeviceKind.Keyboard;
            if (ContainsAny(n, "xbox", "dualsense", "dualshock", "controller", "gamepad", "joy-con", "pro controller", "8bitdo", "stadia"))
                return DeviceKind.Gamepad;
            if (ContainsAny(n, "pen", "stylus", "pencil", "wacom", "surface slim"))
                return DeviceKind.Stylus;
            if (ContainsAny(n, "speaker", "soundbar", "boom", "jbl", "bose", "marshall"))
                return DeviceKind.Speaker;
            if (ContainsAny(n, "iphone", "galaxy", "pixel", "realme", "xiaomi", "redmi", "oppo", "oneplus", "phone"))
                return DeviceKind.Phone;
        }

        // Vendor hints if still generic
        if (vendorId == 0x054C || vendorId == 0x057E) return DeviceKind.Gamepad;
        if (vendorId == 0x0951) return DeviceKind.Headset;
        if (vendorId == 0x3554) return DeviceKind.Mouse;
        if (vendorId == 0x3434) return DeviceKind.Keyboard;
        if (vendorId == 0x1532 && productId is not null) return DeviceKind.Mouse;

        return DeviceKind.Generic;
    }

    private static bool ContainsAny(string text, params string[] terms)
    {
        foreach (string term in terms)
        {
            if (text.Contains(term, StringComparison.OrdinalIgnoreCase))
                return true;
        }
        return false;
    }
}
