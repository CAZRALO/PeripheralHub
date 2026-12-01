using Microsoft.Win32.SafeHandles;
using PeripheralHub.Core.Interfaces;
using PeripheralHub.Core.Models;
using PeripheralHub.Core.Protocols;
using PeripheralHub.Hardware.Native;
using PeripheralHub.Hardware.Services;

namespace PeripheralHub.Hardware.Providers;

/// <summary>
/// Probes 2.4GHz USB wireless dongles and QMK/vendor HID interfaces for battery telemetry:
/// - Logitech Lightspeed / Bolt / Unifying (HID++ 2.0, VID 0x046D)
/// - Razer Wireless Mice &amp; Keyboards (90-byte Feature Report, VID 0x1532)
/// - SteelSeries Wireless Arctis / Aerox / Prime (VID 0x1038)
/// - Corsair Slipstream Wireless (VID 0x1B1C)
/// - Keychron / QMK Raw HID (VID 0x3434 / UsagePage 0xFF60 Usage 0x61)
/// - Generic HID Battery Usage Page (0x0006/0x0020 or 0x0085/0x0066)
/// </summary>
public sealed class Hid24GHzDongleProvider : IDeviceProvider
{
    private readonly HidTransport _hid;
    private readonly HardwareDiagnosticsService _diag;
    private readonly Func<bool> _isEnabled;

    public Hid24GHzDongleProvider(HidTransport hid, HardwareDiagnosticsService diag, Func<bool> isEnabled)
    {
        _hid = hid;
        _diag = diag;
        _isEnabled = isEnabled;
    }

    public string Name => "2.4GHz USB HID";
    public int Priority => 50;

    public Task<IReadOnlyList<PeripheralDevice>> ScanAsync(CancellationToken cancellationToken = default)
    {
        if (!_isEnabled())
            return Task.FromResult<IReadOnlyList<PeripheralDevice>>(Array.Empty<PeripheralDevice>());

        return Task.Run(() => ScanInternal(cancellationToken), cancellationToken);
    }

    private IReadOnlyList<PeripheralDevice> ScanInternal(CancellationToken ct)
    {
        var results = new List<PeripheralDevice>();
        IReadOnlyList<HidEndpointInfo> endpoints = _hid.EnumerateEndpoints();
        _diag.Log(Name, $"Enumerated {endpoints.Count} HID endpoints");

        // Group vendor collections to avoid probing duplicate non-vendor interfaces
        ProbeLogitechHidpp(endpoints, results, ct);
        ProbeRazer(endpoints, results, ct);
        ProbeSteelSeries(endpoints, results, ct);
        ProbeCorsair(endpoints, results, ct);
        ProbeKeychronQmk(endpoints, results, ct);
        ProbeGenericHidBattery(endpoints, results, ct);

        return results;
    }

    private void ProbeLogitechHidpp(IReadOnlyList<HidEndpointInfo> endpoints, List<PeripheralDevice> results, CancellationToken ct)
    {
        var logiVendorCols = endpoints
            .Where(e => e.VendorId == LogitechHidppProtocol.VendorId &&
                        e.UsagePage >= 0xFF00 &&
                        e.InputReportLength is 7 or 20 or 32 or 64 &&
                        e.OutputReportLength is 7 or 20 or 32 or 64)
            .GroupBy(e => (e.ProductId, e.ContainerId, e.InputReportLength))
            .Select(g => g.First())
            .ToList();

        foreach (var ep in logiVendorCols)
        {
            if (ct.IsCancellationRequested) break;

            using SafeFileHandle handle = HidTransport.OpenReadWriteOverlapped(ep.DevicePath);
            if (handle.IsInvalid) continue;

            // Probe direct (0xFF) first, then receiver paired slots (0x01..0x06)
            byte[] indices = [0xFF, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06];
            bool foundDirect = false;

            foreach (byte devIdx in indices)
            {
                if (ct.IsCancellationRequested) break;
                if (devIdx != 0xFF && foundDirect) break;

                // Try Unified Battery (0x1004), then Battery Status (0x1000), then Voltage (0x1001)
                HidppBatteryResult? bat = QueryLogitechBattery(handle, devIdx, ep.OutputReportLength, ep.InputReportLength);
                if (bat is null) continue;

                if (devIdx == 0xFF) foundDirect = true;

                string name = QueryLogitechDeviceName(handle, devIdx, ep.OutputReportLength, ep.InputReportLength)
                              ?? ep.ProductName
                              ?? $"Logitech Wireless ({ep.ProductId:X4})";

                DeviceKind kind = DeviceClassifier.ClassifyFromMetadata(name, ep.VendorId, ep.ProductId);
                string id = $"hid:046D:{ep.ProductId:X4}:{ep.SerialNumber ?? ep.ContainerId?.ToString() ?? "0"}:slot{devIdx:X2}";

                results.Add(new PeripheralDevice
                {
                    Id = id,
                    HardwareId = ep.DevicePath,
                    ContainerId = ep.ContainerId,
                    VendorId = ep.VendorId,
                    ProductId = ep.ProductId,
                    SerialNumber = ep.SerialNumber,
                    NativeName = name,
                    Kind = kind,
                    Transport = ConnectionTransport.Dongle24GHz,
                    BatteryPercent = bat.Value.Percent,
                    ChargingState = bat.Value.ChargingState,
                    VoltageMillivolts = bat.Value.VoltageMillivolts,
                    IsConnected = true,
                    IsPaired = true,
                    CanToggleConnection = false,
                    ProviderName = "Logitech HID++"
                });

                _diag.Log("Logitech HID++", $"{name} (slot {devIdx:X2}) = {bat.Value.Percent}% ({bat.Value.ChargingState})");
            }
        }
    }

    private static HidppBatteryResult? QueryLogitechBattery(SafeFileHandle handle, byte devIdx, ushort outLen, ushort inLen)
    {
        byte[]? resp;
        byte? idx1004 = GetHidppFeatureIndex(handle, devIdx, LogitechHidppProtocol.FeatureUnifiedBattery, outLen, inLen);
        if (idx1004 is { } f4)
        {
            byte[] req = PadToLength(LogitechHidppProtocol.BuildFeatureCallRequest(devIdx, f4, 0x01), outLen);
            resp = HidTransport.WriteAndRead(handle, req, inLen, 220);
            if (resp is not null && LogitechHidppProtocol.ParseUnifiedBatteryResponse(resp) is { } res4)
                return res4;
        }

        byte? idx1000 = GetHidppFeatureIndex(handle, devIdx, LogitechHidppProtocol.FeatureBatteryStatus, outLen, inLen);
        if (idx1000 is { } f0)
        {
            byte[] req = PadToLength(LogitechHidppProtocol.BuildFeatureCallRequest(devIdx, f0, 0x00), outLen);
            resp = HidTransport.WriteAndRead(handle, req, inLen, 220);
            if (resp is not null && LogitechHidppProtocol.ParseBatteryStatusResponse(resp) is { } res0)
                return res0;
        }

        byte? idx1001 = GetHidppFeatureIndex(handle, devIdx, LogitechHidppProtocol.FeatureBatteryVoltage, outLen, inLen);
        if (idx1001 is { } f1)
        {
            byte[] req = PadToLength(LogitechHidppProtocol.BuildFeatureCallRequest(devIdx, f1, 0x00), outLen);
            resp = HidTransport.WriteAndRead(handle, req, inLen, 220);
            if (resp is not null && LogitechHidppProtocol.ParseBatteryVoltageResponse(resp) is { } res1)
                return res1;
        }

        return null;
    }

    private static byte? GetHidppFeatureIndex(SafeFileHandle handle, byte devIdx, ushort featureId, ushort outLen, ushort inLen)
    {
        byte[] req = PadToLength(LogitechHidppProtocol.BuildGetFeatureIndexRequest(devIdx, featureId), outLen);
        byte[]? resp = HidTransport.WriteAndRead(handle, req, inLen, 180);
        return resp is null ? null : LogitechHidppProtocol.ParseGetFeatureIndexResponse(resp);
    }

    private static string? QueryLogitechDeviceName(SafeFileHandle handle, byte devIdx, ushort outLen, ushort inLen)
    {
        byte? nameIdx = GetHidppFeatureIndex(handle, devIdx, LogitechHidppProtocol.FeatureDeviceName, outLen, inLen);
        if (nameIdx is not { } f) return null;

        byte[] lenReq = PadToLength(LogitechHidppProtocol.BuildFeatureCallRequest(devIdx, f, 0x00), outLen);
        byte[]? lenResp = HidTransport.WriteAndRead(handle, lenReq, inLen, 180);
        if (lenResp is null || lenResp.Length < 5 || LogitechHidppProtocol.IsErrorResponse(lenResp)) return null;

        int totalLen = lenResp[4];
        if (totalLen <= 0 || totalLen > 64) return null;

        var sb = new System.Text.StringBuilder();
        int offset = 0;
        while (offset < totalLen)
        {
            byte[] chunkReq = PadToLength(LogitechHidppProtocol.BuildFeatureCallRequest(devIdx, f, 0x01, param0: (byte)offset), outLen);
            byte[]? chunkResp = HidTransport.WriteAndRead(handle, chunkReq, inLen, 180);
            if (chunkResp is null) break;

            string? chunk = LogitechHidppProtocol.ParseDeviceNameChunk(chunkResp, offset, totalLen);
            if (string.IsNullOrEmpty(chunk)) break;
            sb.Append(chunk);
            offset += Math.Max(1, chunkResp.Length - 4);
        }

        string name = sb.ToString().Trim();
        return string.IsNullOrWhiteSpace(name) ? null : name;
    }

    private void ProbeRazer(IReadOnlyList<HidEndpointInfo> endpoints, List<PeripheralDevice> results, CancellationToken ct)
    {
        var razerEndpoints = endpoints
            .Where(e => e.VendorId == RazerHidProtocol.VendorId && e.FeatureReportLength >= RazerHidProtocol.ReportLength)
            .GroupBy(e => (e.ProductId, e.ContainerId))
            .Select(g => g.First());

        foreach (var ep in razerEndpoints)
        {
            if (ct.IsCancellationRequested) break;

            RazerHidProtocol.TryGetDeviceInfo(ep.ProductId, out string knownName, out byte txId, out DeviceKind knownKind);
            string displayName = !string.IsNullOrWhiteSpace(knownName)
                ? knownName
                : (ep.ProductName ?? $"Razer Wireless ({ep.ProductId:X4})");

            using SafeFileHandle handle = HidTransport.OpenReadWriteOverlapped(ep.DevicePath);
            if (handle.IsInvalid) continue;

            byte[] req = RazerHidProtocol.BuildFeatureReport(txId, RazerHidProtocol.CommandClassPower, RazerHidProtocol.CmdGetBattery);
            if (!Win32HidInterop.HidD_SetFeature(handle, req, (uint)req.Length)) continue;

            Thread.Sleep(25);
            byte[] resp = new byte[RazerHidProtocol.ReportLength];
            if (!Win32HidInterop.HidD_GetFeature(handle, resp, (uint)resp.Length)) continue;

            int? percent = RazerHidProtocol.ParseBatteryResponse(resp);
            if (percent is null) continue;

            ChargingState charging = ChargingState.Discharging;
            byte[] chgReq = RazerHidProtocol.BuildFeatureReport(txId, RazerHidProtocol.CommandClassPower, RazerHidProtocol.CmdGetCharging);
            if (Win32HidInterop.HidD_SetFeature(handle, chgReq, (uint)chgReq.Length))
            {
                Thread.Sleep(20);
                byte[] chgResp = new byte[RazerHidProtocol.ReportLength];
                if (Win32HidInterop.HidD_GetFeature(handle, chgResp, (uint)chgResp.Length))
                {
                    var parsed = RazerHidProtocol.ParseChargingResponse(chgResp);
                    if (parsed != ChargingState.Unknown) charging = parsed;
                }
            }

            results.Add(new PeripheralDevice
            {
                Id = $"hid:1532:{ep.ProductId:X4}:{ep.SerialNumber ?? ep.ContainerId?.ToString() ?? "0"}",
                HardwareId = ep.DevicePath,
                ContainerId = ep.ContainerId,
                VendorId = ep.VendorId,
                ProductId = ep.ProductId,
                SerialNumber = ep.SerialNumber,
                NativeName = displayName,
                Kind = knownKind != DeviceKind.Generic ? knownKind : DeviceClassifier.ClassifyFromMetadata(displayName, ep.VendorId, ep.ProductId),
                Transport = ConnectionTransport.Dongle24GHz,
                BatteryPercent = percent,
                ChargingState = charging,
                IsConnected = true,
                IsPaired = true,
                ProviderName = "Razer HID"
            });
            _diag.Log("Razer HID", $"{displayName} = {percent}% ({charging})");
        }
    }

    private void ProbeSteelSeries(IReadOnlyList<HidEndpointInfo> endpoints, List<PeripheralDevice> results, CancellationToken ct)
    {
        var ssEndpoints = endpoints
            .Where(e => e.VendorId == VendorDongleProtocols.SteelSeriesVendorId && e.UsagePage >= 0xFF00 && e.OutputReportLength > 0 && e.InputReportLength > 0)
            .GroupBy(e => (e.ProductId, e.ContainerId))
            .Select(g => g.First());

        foreach (var ep in ssEndpoints)
        {
            if (ct.IsCancellationRequested) break;
            using SafeFileHandle handle = HidTransport.OpenReadWriteOverlapped(ep.DevicePath);
            if (handle.IsInvalid) continue;

            byte[][] probes =
            [
                PadToLength(VendorDongleProtocols.BuildSteelSeriesArctisNovaQuery(), ep.OutputReportLength),
                PadToLength(VendorDongleProtocols.BuildSteelSeriesMouseQuery(), ep.OutputReportLength),
                PadToLength(VendorDongleProtocols.BuildSteelSeriesLegacyArctisQuery(), ep.OutputReportLength)
            ];

            foreach (byte[] probe in probes)
            {
                byte[]? resp = HidTransport.WriteAndRead(handle, probe, ep.InputReportLength, 200);
                if (resp is null) continue;
                var parsed = VendorDongleProtocols.ParseSteelSeriesResponse(resp, ep.ProductId);
                if (parsed is null) continue;

                string name = ep.ProductName ?? $"SteelSeries Wireless ({ep.ProductId:X4})";
                results.Add(new PeripheralDevice
                {
                    Id = $"hid:1038:{ep.ProductId:X4}:{ep.SerialNumber ?? ep.ContainerId?.ToString() ?? "0"}",
                    HardwareId = ep.DevicePath,
                    ContainerId = ep.ContainerId,
                    VendorId = ep.VendorId,
                    ProductId = ep.ProductId,
                    SerialNumber = ep.SerialNumber,
                    NativeName = name,
                    Kind = DeviceClassifier.ClassifyFromMetadata(name, ep.VendorId, ep.ProductId),
                    Transport = ConnectionTransport.Dongle24GHz,
                    BatteryPercent = parsed.Value.Percent,
                    ChargingState = parsed.Value.ChargingState,
                    IsConnected = true,
                    IsPaired = true,
                    ProviderName = "SteelSeries HID"
                });
                _diag.Log("SteelSeries HID", $"{name} = {parsed.Value.Percent}%");
                break;
            }
        }
    }

    private void ProbeCorsair(IReadOnlyList<HidEndpointInfo> endpoints, List<PeripheralDevice> results, CancellationToken ct)
    {
        var corsairEndpoints = endpoints
            .Where(e => e.VendorId == VendorDongleProtocols.CorsairVendorId && e.UsagePage >= 0xFF00 && e.OutputReportLength >= 64 && e.InputReportLength >= 64)
            .GroupBy(e => (e.ProductId, e.ContainerId))
            .Select(g => g.First());

        foreach (var ep in corsairEndpoints)
        {
            if (ct.IsCancellationRequested) break;
            using SafeFileHandle handle = HidTransport.OpenReadWriteOverlapped(ep.DevicePath);
            if (handle.IsInvalid) continue;

            byte[] req = PadToLength(VendorDongleProtocols.BuildCorsairBatteryQuery(), ep.OutputReportLength);
            byte[]? resp = HidTransport.WriteAndRead(handle, req, ep.InputReportLength, 200);
            if (resp is null) continue;

            var parsed = VendorDongleProtocols.ParseCorsairBatteryResponse(resp);
            if (parsed is null) continue;

            string name = ep.ProductName ?? $"Corsair Slipstream ({ep.ProductId:X4})";
            results.Add(new PeripheralDevice
            {
                Id = $"hid:1B1C:{ep.ProductId:X4}:{ep.SerialNumber ?? ep.ContainerId?.ToString() ?? "0"}",
                HardwareId = ep.DevicePath,
                ContainerId = ep.ContainerId,
                VendorId = ep.VendorId,
                ProductId = ep.ProductId,
                SerialNumber = ep.SerialNumber,
                NativeName = name,
                Kind = DeviceClassifier.ClassifyFromMetadata(name, ep.VendorId, ep.ProductId),
                Transport = ConnectionTransport.Dongle24GHz,
                BatteryPercent = parsed.Value.Percent,
                ChargingState = parsed.Value.ChargingState,
                IsConnected = true,
                IsPaired = true,
                ProviderName = "Corsair Slipstream"
            });
            _diag.Log("Corsair HID", $"{name} = {parsed.Value.Percent}%");
        }
    }

    private void ProbeKeychronQmk(IReadOnlyList<HidEndpointInfo> endpoints, List<PeripheralDevice> results, CancellationToken ct)
    {
        var qmkEndpoints = endpoints
            .Where(e => (e.VendorId == VendorDongleProtocols.KeychronVendorId ||
                         (e.UsagePage == VendorDongleProtocols.QmkRawUsagePage && e.Usage == VendorDongleProtocols.QmkRawUsage)) &&
                        e.OutputReportLength >= 32 && e.InputReportLength >= 32)
            .GroupBy(e => (e.VendorId, e.ProductId, e.ContainerId))
            .Select(g => g.First());

        foreach (var ep in qmkEndpoints)
        {
            if (ct.IsCancellationRequested) break;
            using SafeFileHandle handle = HidTransport.OpenReadWriteOverlapped(ep.DevicePath);
            if (handle.IsInvalid) continue;

            byte[] req = PadToLength(VendorDongleProtocols.BuildQmkBatteryQuery(), ep.OutputReportLength);
            byte[]? resp = HidTransport.WriteAndRead(handle, req, ep.InputReportLength, 200);
            if (resp is null) continue;

            var parsed = VendorDongleProtocols.ParseQmkBatteryResponse(resp);
            if (parsed is null) continue;

            string name = ep.ProductName ?? $"Keychron / QMK ({ep.VendorId:X4}:{ep.ProductId:X4})";
            results.Add(new PeripheralDevice
            {
                Id = $"hid:{ep.VendorId:X4}:{ep.ProductId:X4}:{ep.SerialNumber ?? ep.ContainerId?.ToString() ?? "0"}",
                HardwareId = ep.DevicePath,
                ContainerId = ep.ContainerId,
                VendorId = ep.VendorId,
                ProductId = ep.ProductId,
                SerialNumber = ep.SerialNumber,
                NativeName = name,
                Kind = DeviceKind.Keyboard,
                Transport = ConnectionTransport.Dongle24GHz,
                BatteryPercent = parsed.Value.Percent,
                ChargingState = parsed.Value.ChargingState,
                VoltageMillivolts = parsed.Value.VoltageMillivolts,
                IsConnected = true,
                IsPaired = true,
                ProviderName = "Keychron / QMK HID"
            });
            _diag.Log("Keychron/QMK", $"{name} = {parsed.Value.Percent}%");
        }
    }

    private void ProbeGenericHidBattery(IReadOnlyList<HidEndpointInfo> endpoints, List<PeripheralDevice> results, CancellationToken ct)
    {
        foreach (var ep in endpoints)
        {
            if (ct.IsCancellationRequested) break;
            if (ep.FeatureReportLength == 0 || ep.UsagePage is 0x01 or 0x0C) continue;
            if (results.Any(r => r.ContainerId.HasValue && r.ContainerId == ep.ContainerId)) continue;

            int? pct = HidTransport.ReadGenericHidBatteryFeature(ep.DevicePath, ep.FeatureReportLength);
            if (pct is null) continue;

            string name = ep.ProductName ?? $"HID Wireless Device ({ep.VendorId:X4}:{ep.ProductId:X4})";
            results.Add(new PeripheralDevice
            {
                Id = $"hid:{ep.VendorId:X4}:{ep.ProductId:X4}:{ep.SerialNumber ?? ep.ContainerId?.ToString() ?? "0"}",
                HardwareId = ep.DevicePath,
                ContainerId = ep.ContainerId,
                VendorId = ep.VendorId,
                ProductId = ep.ProductId,
                SerialNumber = ep.SerialNumber,
                NativeName = name,
                Kind = DeviceClassifier.ClassifyFromMetadata(name, ep.VendorId, ep.ProductId, ep.UsagePage, ep.Usage),
                Transport = ConnectionTransport.Dongle24GHz,
                BatteryPercent = pct,
                ChargingState = ChargingState.Unknown,
                IsConnected = true,
                IsPaired = true,
                ProviderName = "Generic HID Battery"
            });
        }
    }

    private static byte[] PadToLength(byte[] src, int targetLen)
    {
        if (targetLen <= 0 || src.Length == targetLen) return src;
        byte[] dst = new byte[targetLen];
        Array.Copy(src, dst, Math.Min(src.Length, targetLen));
        return dst;
    }
}
