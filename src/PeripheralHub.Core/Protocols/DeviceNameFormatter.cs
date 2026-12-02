using PeripheralHub.Core.Models;

namespace PeripheralHub.Core.Protocols;

/// <summary>
/// Normalizes hardware names, resolves generic USB dongle descriptions, and formats
/// ultra-compact peripheral labels for tight surfaces such as the Windows 11 Taskbar.
/// </summary>
public static class DeviceNameFormatter
{
    private static readonly Dictionary<(ushort Vid, ushort Pid), string> KnownUsbReceivers = new()
    {
        // Logitech Lightspeed / Bolt / Unifying / Audio
        [(0x046D, 0xC547)] = "Logitech PRO X SUPERLIGHT",
        [(0x046D, 0xC54D)] = "Logitech PRO X SUPERLIGHT 2",
        [(0x046D, 0xC53F)] = "Logitech Lightspeed",
        [(0x046D, 0xC539)] = "Logitech G PRO Wireless",
        [(0x046D, 0xC541)] = "Logitech G305 Lightspeed",
        [(0x046D, 0xC545)] = "Logitech G705 Lightspeed",
        [(0x046D, 0xC548)] = "Logitech Bolt",
        [(0x046D, 0xC52B)] = "Logitech Unifying",
        [(0x046D, 0x0AB5)] = "Logitech G733 Wireless",
        [(0x046D, 0x0ABA)] = "Logitech PRO X 2 Lightspeed",

        // Razer HyperSpeed / HyperPolling / Audio
        [(0x1532, 0x00B3)] = "Razer HyperPolling Dongle",
        [(0x1532, 0x00A4)] = "Razer Mouse Dock Pro",
        [(0x1532, 0x00AA)] = "Razer Viper V2 Pro",
        [(0x1532, 0x00C0)] = "Razer Viper V3 Pro",
        [(0x1532, 0x00B7)] = "Razer DeathAdder V3 Pro",
        [(0x1532, 0x00AB)] = "Razer Basilisk V3 Pro",
        [(0x1532, 0x0095)] = "Razer Orochi V2",
        [(0x1532, 0x0528)] = "Razer BlackShark V2 Pro",

        // SteelSeries Wireless
        [(0x1038, 0x2202)] = "SteelSeries Arctis Nova 7",
        [(0x1038, 0x220A)] = "SteelSeries Arctis Nova 7X",
        [(0x1038, 0x12E0)] = "SteelSeries Arctis Nova Pro",
        [(0x1038, 0x183A)] = "SteelSeries Aerox 3 Wireless",
        [(0x1038, 0x1854)] = "SteelSeries Aerox 5 Wireless",
        [(0x1038, 0x1858)] = "SteelSeries Aerox 9 Wireless",

        // Corsair Slipstream
        [(0x1B1C, 0x1B66)] = "Corsair Slipstream",
        [(0x1B1C, 0x0A42)] = "Corsair Virtuoso Wireless",
        [(0x1B1C, 0x0A6B)] = "Corsair HS80 Wireless",

        // HyperX Wireless
        [(0x0951, 0x16EA)] = "HyperX Cloud II Wireless",
        [(0x03F0, 0x098D)] = "HyperX Cloud Alpha Wireless",
        [(0x03F0, 0x05B7)] = "HyperX Cloud III Wireless",

        // ASUS ROG Wireless
        [(0x0B05, 0x1AC8)] = "ASUS ROG Omni Receiver",
        [(0x0B05, 0x1AA6)] = "ASUS ROG Harpe Ace",
        [(0x0B05, 0x1B26)] = "ASUS ROG Keris II Ace",
        [(0x0B05, 0x1A85)] = "ASUS ROG Azoth",

        // Keychron / 8BitDo / CompX / Pulsar
        [(0x3434, 0xD023)] = "Keychron Link 2.4G",
        [(0x3434, 0xD030)] = "Keychron Pro",
        [(0x2DC8, 0x3106)] = "8BitDo Ultimate 2.4G",
        [(0x2DC8, 0x3109)] = "8BitDo 2.4G Receiver",
        [(0x3554, 0xF508)] = "VGN / VXE 2.4G Mouse",
        [(0x3554, 0xF509)] = "ATK / VXE 4K Dongle",
        [(0x373B, 0x1001)] = "Lamzu / Pulsar 2.4G",
    };

    public static bool AreEquivalentModelNames(string? a, string? b)
    {
        if (string.IsNullOrWhiteSpace(a) || string.IsNullOrWhiteSpace(b))
            return false;

        string na = NormalizeAlnum(a);
        string nb = NormalizeAlnum(b);
        return na.Length >= 3 && string.Equals(na, nb, StringComparison.OrdinalIgnoreCase);
    }

    private static string NormalizeAlnum(string text)
    {
        Span<char> buf = text.Length <= 128 ? stackalloc char[text.Length] : new char[text.Length];
        int idx = 0;
        foreach (char ch in text)
        {
            if (char.IsLetterOrDigit(ch))
                buf[idx++] = char.ToUpperInvariant(ch);
        }
        return new string(buf[..idx]);
    }

    private static readonly HashSet<string> FillerTokens = new(StringComparer.OrdinalIgnoreCase)
    {
        "2.4g", "2.4ghz", "wireless", "bluetooth", "bt", "ble", "gaming", "device",
        "dongle", "receiver", "usb", "hid", "controller", "headset", "headphones",
        "headphone", "earbuds", "earbud", "mouse", "keyboard", "input", "composite",
        "compliant"
    };

    private static readonly HashSet<string> BrandPrefixes = new(StringComparer.OrdinalIgnoreCase)
    {
        "aula", "logitech", "razer", "steelseries", "corsair", "keychron", "hyperx",
        "asus", "rog", "soundcore", "anker", "ugreen", "hitune", "sony", "apple",
        "edifier", "moondrop", "samsung", "lenovo", "realme", "xiaomi", "redmi",
        "vgn", "vxe", "atk", "zaopin", "darmoshark", "ajazz", "epomaker", "akko"
    };

    private static readonly HashSet<string> GenericChipManufacturers = new(StringComparer.OrdinalIgnoreCase)
    {
        "lxddz", "compx", "beken", "telink", "sinowealth", "mosart",
        "microsoft", "standard system devices", "standard usb host controller",
        "generic", "unknown"
    };

    public static string? LookupKnownUsbName(ushort vendorId, ushort productId) =>
        KnownUsbReceivers.TryGetValue((vendorId, productId), out string? name) ? name : null;

    public static bool IsGenericChipManufacturer(string? manufacturer)
    {
        if (string.IsNullOrWhiteSpace(manufacturer)) return true;
        return GenericChipManufacturers.Contains(manufacturer.Trim());
    }

    public static bool IsGenericUsbName(string? name)
    {
        if (string.IsNullOrWhiteSpace(name)) return true;

        string[] tokens = Tokenize(name);
        if (tokens.Length == 0) return true;

        return tokens.All(t => FillerTokens.Contains(t));
    }

    public static string CleanDisplayName(string rawName)
    {
        if (string.IsNullOrWhiteSpace(rawName)) return "Peripheral";

        string spaced = rawName.Replace('_', ' ').Replace('-', ' ');
        string[] parts = spaced.Split(' ', StringSplitOptions.RemoveEmptyEntries);
        var kept = new List<string>(parts.Length);

        foreach (string part in parts)
        {
            if (part.Equals("receiver", StringComparison.OrdinalIgnoreCase) ||
                part.Equals("dongle", StringComparison.OrdinalIgnoreCase))
            {
                if (kept.Count > 0 && !kept.All(k => FillerTokens.Contains(k)))
                    continue;
            }
            kept.Add(part);
        }

        return kept.Count == 0 ? rawName.Trim() : string.Join(' ', kept);
    }

    public static string FormatGenericFallback(DeviceKind kind) => kind switch
    {
        DeviceKind.Mouse => "2.4G Mouse",
        DeviceKind.Keyboard => "2.4G Keyboard",
        DeviceKind.Headset => "2.4G Headset",
        DeviceKind.Earbuds => "2.4G Earbuds",
        DeviceKind.Gamepad => "2.4G Gamepad",
        _ => "2.4G Device"
    };

    public static string FormatCompactTaskbarName(string displayName, DeviceKind kind, int maxLength = 10)
    {
        if (IsGenericUsbName(displayName))
            return GetCompactKindLabel(kind);

        string cleaned = CleanDisplayName(displayName);
        var meaningful = Tokenize(cleaned)
            .Where(t => !FillerTokens.Contains(t))
            .ToList();

        if (meaningful.Count == 0)
            return GetCompactKindLabel(kind);

        // Drop leading brand/sub-brand tokens when distinct model tokens remain
        var modelTokens = meaningful.ToList();
        while (modelTokens.Count > 1 && BrandPrefixes.Contains(modelTokens[0]))
        {
            modelTokens.RemoveAt(0);
        }

        string combined = string.Join(' ', modelTokens);
        if (combined.Length <= maxLength)
            return FormatSingleTokenCase(combined);

        // Look for an alphanumeric model identifier (e.g., "SC650", "Max5c", "G305")
        string? alphaNumModel = modelTokens.LastOrDefault(t =>
            t.Length >= 3 && t.Length <= maxLength && t.Any(char.IsDigit) && t.Any(char.IsLetter));
        if (!string.IsNullOrWhiteSpace(alphaNumModel))
            return alphaNumModel;

        // Try pairing last word + short version/number (e.g., "Liberty 5")
        if (modelTokens.Count >= 2 && modelTokens[^1].Length <= 2)
        {
            string pair = $"{modelTokens[^2]} {modelTokens[^1]}";
            if (pair.Length <= maxLength)
                return FormatSingleTokenCase(pair);
        }

        // Prefer the clearest single word that fits without truncation
        string? bestWord = modelTokens
            .Where(t => t.Length <= maxLength && !t.All(char.IsDigit))
            .OrderByDescending(t => t.Length)
            .FirstOrDefault();
        if (!string.IsNullOrWhiteSpace(bestWord))
            return FormatSingleTokenCase(bestWord);

        // Fallback cleanly to maxLength without trailing ellipsis clutter
        string fallback = FormatSingleTokenCase(modelTokens[0]);
        return fallback.Length <= maxLength ? fallback : fallback[..maxLength];
    }

    public static string GetCompactKindLabel(DeviceKind kind) => kind switch
    {
        DeviceKind.Mouse => "Mouse",
        DeviceKind.Keyboard => "KB",
        DeviceKind.Headset => "Headset",
        DeviceKind.Earbuds => "Buds",
        DeviceKind.Gamepad => "Pad",
        DeviceKind.Stylus => "Pen",
        DeviceKind.Speaker => "Speaker",
        DeviceKind.Phone => "Phone",
        _ => "Device"
    };

    private static string[] Tokenize(string text) =>
        text.Split([' ', '-', '_', '/', '(', ')'], StringSplitOptions.RemoveEmptyEntries);

    private static string FormatSingleTokenCase(string value)
    {
        if (value.Length >= 4 && !value.Any(char.IsDigit) && value.All(c => !char.IsLetter(c) || char.IsUpper(c)))
            return char.ToUpperInvariant(value[0]) + value[1..].ToLowerInvariant();
        return value;
    }
}
