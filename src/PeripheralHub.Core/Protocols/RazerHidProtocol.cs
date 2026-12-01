using PeripheralHub.Core.Models;

namespace PeripheralHub.Core.Protocols;

public readonly record struct RazerBatteryResult(int Percent, ChargingState ChargingState);

/// <summary>
/// Razer wireless 2.4GHz / USB 90-byte HID Feature Report protocol (VID 0x1532).
/// Supports Viper V2/V3 Pro, DeathAdder V2/V3 Pro, Basilisk Ultimate/V3 Pro, Orochi V2, Cobra Pro, BlackWidow V3/V4 Pro, etc.
/// </summary>
public static class RazerHidProtocol
{
    public const ushort VendorId = 0x1532;
    public const int ReportLength = 90;
    public const byte CommandClassPower = 0x07;
    public const byte CmdGetBattery = 0x80;
    public const byte CmdGetCharging = 0x84;

    private static readonly Dictionary<ushort, (string Name, byte TransactionId, DeviceKind Kind)> KnownDevices = new()
    {
        [0x00A5] = ("Razer Viper V2 Pro (Wired)", 0x1F, DeviceKind.Mouse),
        [0x00A6] = ("Razer Viper V2 Pro (2.4GHz)", 0x1F, DeviceKind.Mouse),
        [0x00C0] = ("Razer Viper V3 Pro (Wired)", 0x1F, DeviceKind.Mouse),
        [0x00C1] = ("Razer Viper V3 Pro (2.4GHz)", 0x1F, DeviceKind.Mouse),
        [0x00B6] = ("Razer DeathAdder V3 Pro (Wired)", 0x1F, DeviceKind.Mouse),
        [0x00B7] = ("Razer DeathAdder V3 Pro (2.4GHz)", 0x1F, DeviceKind.Mouse),
        [0x007C] = ("Razer DeathAdder V2 Pro (Wired)", 0x3F, DeviceKind.Mouse),
        [0x007D] = ("Razer DeathAdder V2 Pro (2.4GHz)", 0x3F, DeviceKind.Mouse),
        [0x00AA] = ("Razer Basilisk V3 Pro (Wired)", 0x1F, DeviceKind.Mouse),
        [0x00AB] = ("Razer Basilisk V3 Pro (2.4GHz)", 0x1F, DeviceKind.Mouse),
        [0x0086] = ("Razer Basilisk Ultimate (Wired)", 0x1F, DeviceKind.Mouse),
        [0x0088] = ("Razer Basilisk Ultimate (2.4GHz)", 0x1F, DeviceKind.Mouse),
        [0x0094] = ("Razer Orochi V2 (2.4GHz)", 0x1F, DeviceKind.Mouse),
        [0x00AF] = ("Razer Cobra Pro (Wired)", 0x1F, DeviceKind.Mouse),
        [0x00B0] = ("Razer Cobra Pro (2.4GHz)", 0x1F, DeviceKind.Mouse),
        [0x00A7] = ("Razer Naga V2 Pro (Wired)", 0x1F, DeviceKind.Mouse),
        [0x00A8] = ("Razer Naga V2 Pro (2.4GHz)", 0x1F, DeviceKind.Mouse),
        [0x00B3] = ("Razer HyperPolling Wireless Dongle", 0x1F, DeviceKind.Mouse),
        [0x0090] = ("Razer Naga Pro (2.4GHz)", 0x1F, DeviceKind.Mouse),
        [0x007A] = ("Razer Viper Ultimate (Wired)", 0x3F, DeviceKind.Mouse),
        [0x007B] = ("Razer Viper Ultimate (2.4GHz)", 0x3F, DeviceKind.Mouse),
        [0x008A] = ("Razer Pro Click (2.4GHz)", 0x1F, DeviceKind.Mouse),
        [0x025A] = ("Razer BlackWidow V3 Pro (2.4GHz)", 0x1F, DeviceKind.Keyboard),
        [0x0279] = ("Razer DeathStalker V2 Pro (2.4GHz)", 0x1F, DeviceKind.Keyboard),
        [0x0528] = ("Razer BlackShark V2 Pro (2.4GHz)", 0x1F, DeviceKind.Headset),
        [0x0555] = ("Razer Barracuda Pro (2.4GHz)", 0x1F, DeviceKind.Headset)
    };

    public static bool TryGetDeviceInfo(ushort productId, out string name, out byte transactionId, out DeviceKind kind)
    {
        if (KnownDevices.TryGetValue(productId, out var info))
        {
            name = info.Name;
            transactionId = info.TransactionId;
            kind = info.Kind;
            return true;
        }
        name = string.Empty;
        transactionId = 0x1F;
        kind = DeviceKind.Generic;
        return false;
    }

    public static byte[] BuildFeatureReport(byte transactionId, byte commandClass, byte commandId, byte dataSize = 0x02)
    {
        byte[] report = new byte[ReportLength];
        report[0] = 0x00; // Status: new command
        report[1] = transactionId;
        report[5] = dataSize;
        report[6] = commandClass;
        report[7] = commandId;
        report[88] = ComputeChecksum(report);
        return report;
    }

    public static byte ComputeChecksum(ReadOnlySpan<byte> report)
    {
        byte crc = 0;
        int end = Math.Min(88, report.Length);
        for (int i = 2; i < end; i++)
        {
            crc ^= report[i];
        }
        return crc;
    }

    public static int? ParseBatteryResponse(ReadOnlySpan<byte> response)
    {
        if (response.Length < ReportLength) return null;
        // Status 0x02 = success; 0x01 = busy, 0x03 = failure, 0x04 = timeout, 0x05 = not supported
        if (response[0] != 0x02) return null;
        if (response[6] != CommandClassPower || response[7] != CmdGetBattery) return null;

        byte raw = response[9];
        int percent = (int)Math.Round(raw * 100.0 / 255.0);
        return Math.Clamp(percent, 0, 100);
    }

    public static ChargingState ParseChargingResponse(ReadOnlySpan<byte> response)
    {
        if (response.Length < ReportLength) return ChargingState.Unknown;
        if (response[0] != 0x02) return ChargingState.Unknown;
        if (response[6] != CommandClassPower || response[7] != CmdGetCharging) return ChargingState.Unknown;

        bool charging = response[9] != 0 || response[11] != 0;
        return charging ? ChargingState.Charging : ChargingState.Discharging;
    }
}
