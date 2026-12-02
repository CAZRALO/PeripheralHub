using PeripheralHub.Core.Models;
using PeripheralHub.Core.Protocols;
using Xunit;

namespace PeripheralHub.Tests;

public class HidProtocolTests
{
    [Fact]
    public void Logitech_BuildFeatureRequest_And_ParseUnifiedBattery_Works()
    {
        byte[] req = LogitechHidppProtocol.BuildGetFeatureIndexRequest(0x01, LogitechHidppProtocol.FeatureUnifiedBattery);
        Assert.Equal(LogitechHidppProtocol.ReportShort, req[0]);
        Assert.Equal(0x01, req[1]);
        Assert.Equal(0x10, req[4]);
        Assert.Equal(0x04, req[5]);

        byte[] idxResp = [0x10, 0x01, 0x00, 0x0A, 0x07, 0x00, 0x00];
        Assert.Equal((byte)0x07, LogitechHidppProtocol.ParseGetFeatureIndexResponse(idxResp));

        // 78% charging
        byte[] batResp = [0x11, 0x01, 0x07, 0x1A, 78, 0x00, 0x01, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
        var parsed = LogitechHidppProtocol.ParseUnifiedBatteryResponse(batResp);
        Assert.NotNull(parsed);
        Assert.Equal(78, parsed.Value.Percent);
        Assert.Equal(ChargingState.Charging, parsed.Value.ChargingState);
    }

    [Fact]
    public void Logitech_LegacyBatteryStatus_And_VoltageCurve_Work()
    {
        byte[] statusResp = [0x10, 0x02, 0x05, 0x0A, 64, 50, 0x00];
        var parsedStatus = LogitechHidppProtocol.ParseBatteryStatusResponse(statusResp);
        Assert.NotNull(parsedStatus);
        Assert.Equal(64, parsedStatus.Value.Percent);
        Assert.Equal(ChargingState.Discharging, parsedStatus.Value.ChargingState);

        // 4050 mV -> ~85%
        byte[] voltResp = [0x10, 0xFF, 0x04, 0x0A, 0x0F, 0xD2, 0x00];
        var parsedVolt = LogitechHidppProtocol.ParseBatteryVoltageResponse(voltResp);
        Assert.NotNull(parsedVolt);
        Assert.Equal(4050, parsedVolt.Value.VoltageMillivolts);
        Assert.Equal(85, parsedVolt.Value.Percent);
    }

    [Fact]
    public void Razer_90ByteFeatureReport_ChecksumAndBatteryParse_Work()
    {
        byte[] req = RazerHidProtocol.BuildFeatureReport(0x1F, RazerHidProtocol.CommandClassPower, RazerHidProtocol.CmdGetBattery);
        Assert.Equal(90, req.Length);
        Assert.Equal(0x1F, req[1]);
        Assert.Equal(0x02, req[5]);
        Assert.Equal(0x07, req[6]);
        Assert.Equal(0x80, req[7]);
        // Checksum = XOR(bytes 2..87) = 0x02 ^ 0x07 ^ 0x80 = 0x85
        Assert.Equal(0x85, req[88]);

        byte[] resp = new byte[90];
        resp[0] = 0x02;
        resp[6] = 0x07;
        resp[7] = 0x80;
        resp[9] = 204; // ~80%
        Assert.Equal(80, RazerHidProtocol.ParseBatteryResponse(resp));

        byte[] chgResp = new byte[90];
        chgResp[0] = 0x02;
        chgResp[6] = 0x07;
        chgResp[7] = 0x84;
        chgResp[11] = 0x01;
        Assert.Equal(ChargingState.Charging, RazerHidProtocol.ParseChargingResponse(chgResp));
    }

    [Fact]
    public void SteelSeries_Corsair_KeychronQmk_Parsers_Work()
    {
        // SteelSeries Arctis Nova (level 3 -> 75%, status 1 online)
        var ss = VendorDongleProtocols.ParseSteelSeriesResponse([0xB0, 0x00, 0x03, 0x01], 0x2202);
        Assert.NotNull(ss);
        Assert.Equal(75, ss.Value.Percent);
        Assert.Equal(ChargingState.Discharging, ss.Value.ChargingState);

        // Corsair Slipstream (855 permille -> 86%)
        var corsair = VendorDongleProtocols.ParseCorsairBatteryResponse([0x08, 0x02, 0x0F, 0x57, 0x03, 0x00]);
        Assert.NotNull(corsair);
        Assert.Equal(86, corsair.Value.Percent);

        // Keychron QMK 0xA4 (92%, 4120mV, Charging)
        byte[] qmk = VendorDongleProtocols.BuildQmkBatteryQuery();
        Assert.Equal(0xA4, qmk[1]);
        var parsedQmk = VendorDongleProtocols.ParseQmkBatteryResponse([0x00, 0xA4, 92, 0x18, 0x10, 0x01]);
        Assert.NotNull(parsedQmk);
        Assert.Equal(92, parsedQmk.Value.Percent);
        Assert.Equal(4120, parsedQmk.Value.VoltageMillivolts);
        Assert.Equal(ChargingState.Charging, parsedQmk.Value.ChargingState);

        // Zeroed echo from non-QMK OEM dongles must be rejected instead of reporting 0%
        Assert.Null(VendorDongleProtocols.ParseQmkBatteryResponse([0x00, 0xA4, 0, 0, 0, 0, 0]));
    }

    [Fact]
    public void XentaBeken_Passive24GHz_Parser_Works()
    {
        var disch = VendorDongleProtocols.ParseXentaBekenPassiveReport([0x03, 0x8E, 0x40, 0x01, 0x52]);
        Assert.NotNull(disch);
        Assert.Equal(82, disch.Value.Percent);
        Assert.Equal(ChargingState.Discharging, disch.Value.ChargingState);

        var chg = VendorDongleProtocols.ParseXentaBekenPassiveReport([0x03, 0x8E, 0x40, 0x02, 0x64]);
        Assert.NotNull(chg);
        Assert.Equal(100, chg.Value.Percent);
        Assert.Equal(ChargingState.Charging, chg.Value.ChargingState);

        Assert.Null(VendorDongleProtocols.ParseXentaBekenPassiveReport([0x03, 0x8E, 0x40, 0x01, 0x00]));
    }

    [Fact]
    public void HyperX_AsusRog_CompxNordic_Parsers_Work()
    {
        byte[] hxCloudQ = VendorDongleProtocols.BuildHyperXCloudQuery();
        Assert.Equal(20, hxCloudQ.Length);
        var hxCloudRes = VendorDongleProtocols.ParseHyperXResponse([0x06, 0xFF, 0xBB, 0x02, 0x00, 0x00, 0x01, 88]);
        Assert.NotNull(hxCloudRes);
        Assert.Equal(88, hxCloudRes.Value.Percent);
        Assert.Equal(ChargingState.Charging, hxCloudRes.Value.ChargingState);

        var hxFlightRes = VendorDongleProtocols.ParseHyperXResponse([0x21, 0xFF, 0x05, 0x00, 67]);
        Assert.NotNull(hxFlightRes);
        Assert.Equal(67, hxFlightRes.Value.Percent);
        Assert.Equal(ChargingState.Discharging, hxFlightRes.Value.ChargingState);

        byte[] asusQ = VendorDongleProtocols.BuildAsusRogBatteryQuery();
        Assert.Equal(65, asusQ.Length);
        var asusRes = VendorDongleProtocols.ParseAsusRogResponse([0x00, 0x12, 0x07, 0x00, 0x01, 74]);
        Assert.NotNull(asusRes);
        Assert.Equal(74, asusRes.Value.Percent);
        Assert.Equal(ChargingState.Charging, asusRes.Value.ChargingState);
        Assert.Null(VendorDongleProtocols.ParseAsusRogResponse([0x00, 0x12, 0x07, 0x00, 0x00, 0x00]));

        byte[] compxQ = VendorDongleProtocols.BuildCompxNordicQuery();
        Assert.Equal(0x51, compxQ[16]);
        var compxRes = VendorDongleProtocols.ParseCompxNordicResponse([0x08, 0x04, 0, 0, 0, 0, 91, 0x00]);
        Assert.NotNull(compxRes);
        Assert.Equal(91, compxRes.Value.Percent);
        Assert.Equal(ChargingState.Discharging, compxRes.Value.ChargingState);
        Assert.Null(VendorDongleProtocols.ParseCompxNordicResponse([0x08, 0x04, 0, 0, 0, 0, 0x00, 0x00]));
    }

    [Fact]
    public void GamepadHid_DualSense_DualShock4_SwitchPro_Work()
    {
        byte[] dsBt = new byte[78];
        dsBt[0] = 0x31;
        dsBt[54] = 0x16; // state=1 (charging), level=6 (65%)
        var dsRes = GamepadHidProtocol.ParseDualSenseInputReport(dsBt);
        Assert.NotNull(dsRes);
        Assert.Equal(65, dsRes.Value.Percent);
        Assert.Equal(ChargingState.Charging, dsRes.Value.ChargingState);

        byte[] ds4Usb = new byte[64];
        ds4Usb[0] = 0x01;
        ds4Usb[30] = 0x07; // discharging, 75%
        var ds4Res = GamepadHidProtocol.ParseDualShock4InputReport(ds4Usb);
        Assert.NotNull(ds4Res);
        Assert.Equal(75, ds4Res.Value.Percent);
        Assert.Equal(ChargingState.Discharging, ds4Res.Value.ChargingState);

        byte[] sw = [0x30, 0x00, 0x60, 0x00]; // nibble 3 -> 75%
        var swRes = GamepadHidProtocol.ParseSwitchProInputReport(sw);
        Assert.NotNull(swRes);
        Assert.Equal(75, swRes.Value.Percent);
    }

    [Fact]
    public void DeviceClassifier_IdentifiesCommonPeripherals()
    {
        Assert.Equal(DeviceKind.Earbuds, DeviceClassifier.ClassifyFromMetadata("soundcore Liberty 5"));
        Assert.Equal(DeviceKind.Mouse, DeviceClassifier.ClassifyFromMetadata("G PRO X SUPERLIGHT 2"));
        Assert.Equal(DeviceKind.Keyboard, DeviceClassifier.ClassifyFromMetadata("Keychron Q1 Pro"));
        Assert.Equal(DeviceKind.Gamepad, DeviceClassifier.ClassifyFromMetadata("DualSense Wireless Controller"));
        Assert.Equal(DeviceKind.Headset, DeviceClassifier.ClassifyFromMetadata("HyperX Cloud III Wireless"));
        Assert.Equal(DeviceKind.Mouse, DeviceClassifier.ClassifyFromMetadata("VXE R1 Pro Max"));
        Assert.Equal(DeviceKind.Keyboard, DeviceClassifier.ClassifyFromMetadata("AULA F75"));
    }
}
