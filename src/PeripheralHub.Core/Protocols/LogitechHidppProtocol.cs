using System.Text;
using PeripheralHub.Core.Models;

namespace PeripheralHub.Core.Protocols;

public readonly record struct HidppBatteryResult(int Percent, ChargingState ChargingState, int? VoltageMillivolts);

/// <summary>
/// Logitech HID++ 2.0 protocol packet builder & parser (VID 0x046D).
/// Supports Short (0x10, 7B) & Long (0x11, 20B) frames, Root feature lookup (0x0000),
/// Device Name & Type (0x0005), Unified Battery (0x1004), Battery Level Status (0x1000), and Battery Voltage (0x1001).
/// </summary>
public static class LogitechHidppProtocol
{
    public const ushort VendorId = 0x046D;
    public const byte ReportShort = 0x10;
    public const byte ReportLong = 0x11;
    public const int ShortLength = 7;
    public const int LongLength = 20;

    public const ushort FeatureRoot = 0x0000;
    public const ushort FeatureDeviceName = 0x0005;
    public const ushort FeatureBatteryStatus = 0x1000;
    public const ushort FeatureBatteryVoltage = 0x1001;
    public const ushort FeatureUnifiedBattery = 0x1004;

    public const byte DefaultSoftwareId = 0x0A;

    public static byte[] BuildGetFeatureIndexRequest(byte deviceIndex, ushort featureId, byte softwareId = DefaultSoftwareId)
    {
        byte[] packet = new byte[ShortLength];
        packet[0] = ReportShort;
        packet[1] = deviceIndex;
        packet[2] = 0x00; // Root feature is always index 0
        packet[3] = (byte)(0x00 | (softwareId & 0x0F)); // Function 0x0: IRoot.GetFeature
        packet[4] = (byte)((featureId >> 8) & 0xFF);
        packet[5] = (byte)(featureId & 0xFF);
        packet[6] = 0x00;
        return packet;
    }

    public static byte[] BuildFeatureCallRequest(
        byte deviceIndex,
        byte featureIndex,
        byte functionId,
        byte softwareId = DefaultSoftwareId,
        byte param0 = 0,
        byte param1 = 0,
        byte param2 = 0)
    {
        byte[] packet = new byte[ShortLength];
        packet[0] = ReportShort;
        packet[1] = deviceIndex;
        packet[2] = featureIndex;
        packet[3] = (byte)(((functionId & 0x0F) << 4) | (softwareId & 0x0F));
        packet[4] = param0;
        packet[5] = param1;
        packet[6] = param2;
        return packet;
    }

    public static bool IsErrorResponse(ReadOnlySpan<byte> frame)
        => frame.Length >= 7 && (frame[2] == 0x8F || frame[2] == 0xFF);

    public static byte? ParseGetFeatureIndexResponse(ReadOnlySpan<byte> frame)
    {
        if (frame.Length < 5 || IsErrorResponse(frame)) return null;
        if (frame[0] != ReportShort && frame[0] != ReportLong) return null;
        byte index = frame[4];
        return index == 0 ? null : index;
    }

    public static HidppBatteryResult? ParseUnifiedBatteryResponse(ReadOnlySpan<byte> frame)
    {
        // Feature 0x1004 GetStatus (Func 0x1):
        // Byte 4: state of charge (0..100)
        // Byte 5: level (legacy bucket)
        // Byte 6: status (0=Discharging, 1=Charging, 2=ChargingSlow, 3=Full, 4=Error)
        // Note: Some firmware puts status directly in Byte 5 when level isn't present or vice-versa;
        // Official spec: byte4=soc, byte5=level, byte6=charging_status. Older/some devices: byte4=soc, byte5=status.
        if (frame.Length < 7 || IsErrorResponse(frame)) return null;
        if (frame[0] != ReportShort && frame[0] != ReportLong) return null;

        int percent = frame[4];
        if (percent > 100) return null;

        byte statusByte = frame.Length >= 7 && frame[6] <= 4 && frame[5] is 0 or 1 or 2 or 4 or 8
            ? frame[6]
            : frame[5];

        // If byte 6 is non-zero and valid status (1..3), prefer it; else check byte 5
        if (frame.Length >= 7 && frame[6] is >= 1 and <= 4)
        {
            statusByte = frame[6];
        }

        ChargingState charging = statusByte switch
        {
            1 or 2 => ChargingState.Charging,
            3 => ChargingState.Full,
            0 => percent == 100 ? ChargingState.Discharging : ChargingState.Discharging,
            _ => ChargingState.Unknown
        };

        return new HidppBatteryResult(percent, charging, null);
    }

    public static HidppBatteryResult? ParseBatteryStatusResponse(ReadOnlySpan<byte> frame)
    {
        // Feature 0x1000 GetBatteryLevelStatus (Func 0x0):
        // Byte 4: discharge level (0..100), Byte 5: next level, Byte 6: status
        if (frame.Length < 7 || IsErrorResponse(frame)) return null;
        if (frame[0] != ReportShort && frame[0] != ReportLong) return null;

        int percent = frame[4];
        if (percent == 0 && frame[5] == 0 && frame[6] == 0) return null;
        if (percent > 100) return null;

        ChargingState charging = frame[6] switch
        {
            1 or 2 => ChargingState.Charging,
            3 => ChargingState.Full,
            0 => ChargingState.Discharging,
            4 => ChargingState.Discharging, // invalid/error fallback
            _ => ChargingState.Unknown
        };

        return new HidppBatteryResult(percent, charging, null);
    }

    public static HidppBatteryResult? ParseBatteryVoltageResponse(ReadOnlySpan<byte> frame)
    {
        // Feature 0x1001 GetBatteryVoltage (Func 0x0):
        // Byte 4..5: big-endian millivolts, Byte 6: flags (bit 7 = charging, bits 0..2 = charge state)
        if (frame.Length < 7 || IsErrorResponse(frame)) return null;
        if (frame[0] != ReportShort && frame[0] != ReportLong) return null;

        int mv = (frame[4] << 8) | frame[5];
        if (mv < 1000 || mv > 5500) return null;

        bool isCharging = (frame[6] & 0x80) != 0;
        int chargeBits = frame[6] & 0x07;
        ChargingState charging = chargeBits switch
        {
            1 or 2 => ChargingState.Charging,
            3 => ChargingState.Full,
            _ => isCharging ? ChargingState.Charging : ChargingState.Discharging
        };

        int percent = EstimateLiPoPercentFromMillivolts(mv);
        return new HidppBatteryResult(percent, charging, mv);
    }

    public static int EstimateLiPoPercentFromMillivolts(int mv)
    {
        // Standard 1S Li-Po discharge curve (3450mV -> 0%, 4180mV -> 100%)
        if (mv >= 4180) return 100;
        if (mv <= 3450) return 0;

        // Piecewise approximation matching Logitech G Pro / MX discharge curve
        if (mv >= 4050) return 85 + (int)Math.Round((mv - 4050) * 15.0 / 130.0);
        if (mv >= 3850) return 50 + (int)Math.Round((mv - 3850) * 35.0 / 200.0);
        if (mv >= 3700) return 20 + (int)Math.Round((mv - 3700) * 30.0 / 150.0);
        return (int)Math.Round((mv - 3450) * 20.0 / 250.0);
    }

    public static string? ParseDeviceNameChunk(ReadOnlySpan<byte> frame, int expectedOffset, int totalLength)
    {
        if (frame.Length < 6 || IsErrorResponse(frame)) return null;
        int payloadStart = 4;
        int take = Math.Min(frame.Length - payloadStart, Math.Max(0, totalLength - expectedOffset));
        if (take <= 0) return null;
        return Encoding.UTF8.GetString(frame.Slice(payloadStart, take)).TrimEnd('\0');
    }

    public static DeviceKind MapHidppDeviceType(byte deviceType) => deviceType switch
    {
        0 => DeviceKind.Keyboard,
        1 => DeviceKind.Mouse, // Remote / Trackball / Mouse variants
        2 => DeviceKind.Keyboard, // Numpad
        3 => DeviceKind.Mouse,
        4 => DeviceKind.Mouse, // Trackpad
        5 => DeviceKind.Mouse, // Trackball
        6 => DeviceKind.Generic, // Presenter
        8 => DeviceKind.Gamepad,
        9 => DeviceKind.Stylus,
        _ => DeviceKind.Generic
    };
}
