using PeripheralHub.Core.Models;

namespace PeripheralHub.Core.Protocols;

/// <summary>
/// HID report parsers for Sony DualSense, Sony DualShock 4, and Nintendo Switch Pro Controllers
/// over both USB Wired and Bluetooth transports.
/// </summary>
public static class GamepadHidProtocol
{
    public const ushort SonyVendorId = 0x054C;
    public const ushort DualSensePid = 0x0CE6;
    public const ushort DualSenseEdgePid = 0x0DF2;
    public const ushort DualShock4V1Pid = 0x05C4;
    public const ushort DualShock4V2Pid = 0x09CC;

    public const ushort NintendoVendorId = 0x057E;
    public const ushort SwitchProPid = 0x2009;

    public static VendorBatteryResult? ParseDualSenseInputReport(ReadOnlySpan<byte> report)
    {
        if (report.Length < 55) return null;

        byte statusByte;
        if (report[0] == 0x01 && report.Length >= 54)
        {
            // USB DualSense input report: battery byte at offset 53
            statusByte = report[53];
        }
        else if (report[0] == 0x31 && report.Length >= 55)
        {
            // Bluetooth DualSense extended input report: battery byte at offset 54
            statusByte = report[54];
        }
        else
        {
            return null;
        }

        int rawLevel = statusByte & 0x0F;
        int rawState = (statusByte >> 4) & 0x0F;

        int percent = Math.Clamp(rawLevel * 10 + 5, 0, 100);
        if (rawLevel >= 10) percent = 100;

        ChargingState charging = rawState switch
        {
            0x0 => ChargingState.Discharging,
            0x1 => ChargingState.Charging,
            0x2 => ChargingState.Full,
            _ => ChargingState.Unknown
        };

        if (charging == ChargingState.Full) percent = 100;

        return new VendorBatteryResult(percent, charging);
    }

    public static VendorBatteryResult? ParseDualShock4InputReport(ReadOnlySpan<byte> report)
    {
        if (report.Length < 33) return null;

        byte statusByte;
        if (report[0] == 0x01 && report.Length >= 31)
        {
            statusByte = report[30];
        }
        else if (report[0] == 0x11 && report.Length >= 33)
        {
            statusByte = report[32];
        }
        else
        {
            return null;
        }

        bool cableConnected = (statusByte & 0x10) != 0;
        int rawLevel = statusByte & 0x0F;

        int percent = cableConnected
            ? Math.Clamp(rawLevel * 10, 0, 100)
            : Math.Clamp(rawLevel * 10 + 5, 0, 100);

        if (rawLevel >= 10) percent = 100;

        ChargingState charging = cableConnected
            ? (percent >= 100 ? ChargingState.Full : ChargingState.Charging)
            : ChargingState.Discharging;

        return new VendorBatteryResult(percent, charging);
    }

    public static VendorBatteryResult? ParseSwitchProInputReport(ReadOnlySpan<byte> report)
    {
        if (report.Length < 4) return null;
        if (report[0] is not (0x21 or 0x30 or 0x3F)) return null;

        byte batteryInfo = report[2];
        int levelNibble = (batteryInfo >> 5) & 0x07;
        bool charging = (batteryInfo & 0x10) != 0;

        int percent = levelNibble switch
        {
            4 => 100,
            3 => 75,
            2 => 50,
            1 => 25,
            _ => 5
        };

        return new VendorBatteryResult(percent, charging ? ChargingState.Charging : ChargingState.Discharging);
    }
}
