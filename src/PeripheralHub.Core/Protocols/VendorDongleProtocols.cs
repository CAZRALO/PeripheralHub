using PeripheralHub.Core.Models;

namespace PeripheralHub.Core.Protocols;

public readonly record struct VendorBatteryResult(int Percent, ChargingState ChargingState, int? VoltageMillivolts = null);

/// <summary>
/// SteelSeries (VID 0x1038), Corsair Slipstream (VID 0x1B1C), and Keychron/QMK Raw HID (VID 0x3434 / 0xFF60)
/// 2.4GHz wireless protocol parsers.
/// </summary>
public static class VendorDongleProtocols
{
    public const ushort SteelSeriesVendorId = 0x1038;
    public const ushort CorsairVendorId = 0x1B1C;
    public const ushort KeychronVendorId = 0x3434;
    public const ushort QmkRawUsagePage = 0xFF60;
    public const ushort QmkRawUsage = 0x0061;
    public const ushort XentaBekenVendorId = 0x1D57;
    public const ushort XentaBekenPassiveUsagePage = 0x000A;
    public const ushort HyperXVendorId = 0x0951;
    public const ushort HpHyperXVendorId = 0x03F0;
    public const ushort AsusVendorId = 0x0B05;
    public const ushort CompxVendorId = 0x3554;
    public const ushort TelinkVendorId = 0x248A;

    // --- SteelSeries ---
    public static byte[] BuildSteelSeriesArctisNovaQuery()
    {
        byte[] pkt = new byte[64];
        pkt[0] = 0x00;
        pkt[1] = 0xB0;
        return pkt;
    }

    public static byte[] BuildSteelSeriesLegacyArctisQuery()
    {
        byte[] pkt = new byte[32];
        pkt[0] = 0x06;
        pkt[1] = 0x18;
        return pkt;
    }

    public static byte[] BuildSteelSeriesMouseQuery()
    {
        byte[] pkt = new byte[64];
        pkt[0] = 0x00;
        pkt[1] = 0xD2;
        return pkt;
    }

    public static VendorBatteryResult? ParseSteelSeriesResponse(ReadOnlySpan<byte> data, ushort productId)
    {
        if (data.Length < 4) return null;

        // Arctis Nova series (0xB0 response: byte[2]=battery 0..4 or 0..100, byte[3]=status/headset online)
        if (data[0] == 0xB0 || data[1] == 0xB0)
        {
            int offset = data[0] == 0xB0 ? 0 : 1;
            if (data.Length <= offset + 3) return null;
            int rawLevel = data[offset + 2];
            int status = data[offset + 3];
            if (status == 0) return null; // Headset powered off / disconnected from dongle
            int percent = rawLevel <= 4 ? rawLevel * 25 : Math.Clamp(rawLevel, 0, 100);
            ChargingState charging = status == 3 ? ChargingState.Charging : ChargingState.Discharging;
            return new VendorBatteryResult(percent, charging);
        }

        // Legacy Arctis 7 / 9 / Pro (0x06 0x18 -> byte[2] = 0..100)
        if (data[0] == 0x06 && data[1] == 0x18)
        {
            int percent = Math.Clamp((int)data[2], 0, 100);
            ChargingState charging = data.Length > 3 && data[3] == 1 ? ChargingState.Charging : ChargingState.Discharging;
            return new VendorBatteryResult(percent, charging);
        }

        // Aerox / Prime wireless mouse (0xD2 or 0x92 -> byte[2] = raw 0..100 or bit7 charging flag)
        if (data[0] == 0xD2 || data[1] == 0xD2 || data[0] == 0x92)
        {
            int offset = data[0] is 0xD2 or 0x92 ? 0 : 1;
            if (data.Length <= offset + 2) return null;
            byte raw = data[offset + 2];
            bool charging = (raw & 0x80) != 0;
            int percent = Math.Clamp(raw & 0x7F, 0, 100);
            return new VendorBatteryResult(percent, charging ? ChargingState.Charging : ChargingState.Discharging);
        }

        _ = productId;
        return null;
    }

    // --- Corsair Slipstream ---
    public static byte[] BuildCorsairBatteryQuery()
    {
        byte[] pkt = new byte[64];
        pkt[0] = 0x00;
        pkt[1] = 0x08;
        pkt[2] = 0x02;
        pkt[3] = 0x0F;
        return pkt;
    }

    public static VendorBatteryResult? ParseCorsairBatteryResponse(ReadOnlySpan<byte> data)
    {
        if (data.Length < 6) return null;
        int start = data[0] == 0x00 ? 1 : 0;
        if (data.Length < start + 6) return null;

        // Command echo 0x08, status 0x02, property 0x0F
        if (data[start] == 0x08 && data[start + 2] == 0x0F)
        {
            int permille = data[start + 3] | (data[start + 4] << 8);
            if (permille is < 0 or > 1000) return null;
            int percent = (int)Math.Round(permille / 10.0);
            ChargingState charging = data.Length > start + 5 && data[start + 5] == 1
                ? ChargingState.Charging
                : ChargingState.Discharging;
            return new VendorBatteryResult(Math.Clamp(percent, 0, 100), charging);
        }

        return null;
    }

    // --- Keychron / QMK Raw HID (0xA4 KC_GET_BATTERY) ---
    public static byte[] BuildQmkBatteryQuery()
    {
        byte[] pkt = new byte[33]; // Report ID 0x00 + 32-byte Raw HID payload
        pkt[0] = 0x00;
        pkt[1] = 0xA4;
        return pkt;
    }

    public static VendorBatteryResult? ParseQmkBatteryResponse(ReadOnlySpan<byte> data)
    {
        if (data.Length < 5) return null;
        int offset = data[0] == 0x00 ? 1 : 0;
        if (data.Length < offset + 5) return null;
        if (data[offset] != 0xA4) return null;

        int percent = data[offset + 1];
        if (percent > 100) return null;

        int mv = data[offset + 2] | (data[offset + 3] << 8);
        byte rawState = data[offset + 4];
        // OEM dongles that spoof Apple/QMK HID (e.g., 05AC:024F) often echo zeroed bytes for 0xA4
        if (percent == 0 && mv == 0 && rawState == 0) return null;

        int? validMv = mv is >= 2500 and <= 5000 ? mv : null;

        ChargingState charging = rawState switch
        {
            1 => ChargingState.Charging,
            2 => ChargingState.Full,
            0 => ChargingState.Discharging,
            _ => ChargingState.Unknown
        };

        return new VendorBatteryResult(percent, charging, validMv);
    }

    // --- Beken / Compx / Xenta / LXDDZ 2.4GHz Passive HID (VID 0x1D57, e.g., FA60/FA61/FA65/FA55) ---
    public static VendorBatteryResult? ParseXentaBekenPassiveReport(ReadOnlySpan<byte> data)
    {
        if (data.Length < 5) return null;
        if (data[0] != 0x03 || data[1] != 0x8E || data[2] != 0x40) return null;

        int percent = data[4];
        if (percent < 1 || percent > 100) return null;

        ChargingState charging = (data[3] & 0x02) != 0
            ? ChargingState.Charging
            : data[3] == 0x01
                ? ChargingState.Discharging
                : ChargingState.Unknown;

        return new VendorBatteryResult(percent, charging);
    }

    // --- HyperX Wireless Headsets (Cloud II / Alpha / Flight, VID 0x0951 / 0x03F0) ---
    public static byte[] BuildHyperXCloudQuery()
    {
        byte[] pkt = new byte[20];
        pkt[0] = 0x06;
        pkt[1] = 0xFF;
        pkt[2] = 0xBB;
        pkt[3] = 0x02;
        return pkt;
    }

    public static byte[] BuildHyperXFlightQuery()
    {
        byte[] pkt = new byte[64];
        pkt[0] = 0x21;
        pkt[1] = 0xFF;
        pkt[2] = 0x05;
        return pkt;
    }

    public static VendorBatteryResult? ParseHyperXResponse(ReadOnlySpan<byte> data)
    {
        if (data.Length >= 8 && data[0] == 0x06 && data[1] == 0xFF && data[2] == 0xBB && data[3] == 0x02)
        {
            int pct = data[7];
            if (pct is < 1 or > 100) return null;
            ChargingState chg = data[6] == 1 ? ChargingState.Charging : ChargingState.Discharging;
            return new VendorBatteryResult(pct, chg);
        }

        if (data.Length >= 5 && data[0] == 0x21 && data[1] == 0xFF && data[2] == 0x05)
        {
            int pct = data[4];
            if (pct is < 1 or > 100) return null;
            ChargingState chg = data[3] is 0x01 or 0x0F or 0x10 ? ChargingState.Charging : ChargingState.Discharging;
            return new VendorBatteryResult(pct, chg);
        }

        return null;
    }

    // --- ASUS ROG Wireless Mice / Keyboards (VID 0x0B05) ---
    public static byte[] BuildAsusRogBatteryQuery()
    {
        byte[] pkt = new byte[65];
        pkt[0] = 0x00;
        pkt[1] = 0x12;
        pkt[2] = 0x07;
        return pkt;
    }

    public static VendorBatteryResult? ParseAsusRogResponse(ReadOnlySpan<byte> data)
    {
        if (data.Length < 5) return null;
        int start = data[0] == 0x00 ? 1 : 0;
        if (data.Length < start + 5) return null;
        if (data[start] != 0x12 || data[start + 1] != 0x07) return null;

        byte stateByte = data[start + 3];
        int pct = data[start + 4];
        if (pct > 100 || (pct == 0 && stateByte == 0)) return null;

        ChargingState chg = stateByte switch
        {
            1 => ChargingState.Charging,
            2 => ChargingState.Full,
            0 => ChargingState.Discharging,
            _ => ChargingState.Unknown
        };
        return new VendorBatteryResult(pct, chg);
    }

    // --- CompX / Nordic / Telink 2.4GHz Gaming Mice (VGN, VXE, ATK, Zaopin, Darmoshark, AJAZZ) ---
    public static byte[] BuildCompxNordicQuery()
    {
        byte[] pkt = new byte[17];
        pkt[0] = 0x08;
        pkt[1] = 0x04;
        pkt[16] = unchecked((byte)(0x55 - 0x04)); // 0x51
        return pkt;
    }

    public static VendorBatteryResult? ParseCompxNordicResponse(ReadOnlySpan<byte> data)
    {
        if (data.Length < 8) return null;
        if (data[0] != 0x08 || data[1] != 0x04) return null;

        int pct = data[6];
        if (pct is < 1 or > 100) return null;

        ChargingState chg = data[7] == 1 ? ChargingState.Charging : ChargingState.Discharging;
        return new VendorBatteryResult(pct, chg);
    }
}
