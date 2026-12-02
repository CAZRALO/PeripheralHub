using System.Collections.Concurrent;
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
/// - HyperX Wireless Headsets (VID 0x0951 / 0x03F0)
/// - ASUS ROG Wireless (VID 0x0B05)
/// - CompX / Nordic / Telink 2.4GHz Mice (VID 0x3554 / 0x248A)
/// - Beken / Compx / Xenta / LXDDZ 2.4GHz Passive HID (VID 0x1D57)
/// - Keychron / QMK Raw HID (VID 0x3434 / UsagePage 0xFF60 Usage 0x61)
/// - Generic HID Battery Usage Page (0x0006/0x0020 or 0x0085/0x0066)
/// </summary>
public sealed class Hid24GHzDongleProvider : IDeviceProvider, IDisposable
{
    private readonly HidTransport _hid;
    private readonly HardwareDiagnosticsService _diag;
    private readonly Func<bool> _isEnabled;
    private readonly CancellationTokenSource _disposeCts = new();
    private readonly object _listenerLock = new();
    private CancellationTokenSource _listenerCts = new();
    private readonly ConcurrentDictionary<string, (VendorBatteryResult Battery, DateTimeOffset LastSeenUtc)> _passiveBatteryCache = new(StringComparer.OrdinalIgnoreCase);
    private readonly ConcurrentDictionary<string, Task> _passiveListeners = new(StringComparer.OrdinalIgnoreCase);

    public event Action? TelemetryUpdated;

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
        ProbeHyperX(endpoints, results, ct);
        ProbeAsusRog(endpoints, results, ct);
        ProbeCompxNordic(endpoints, results, ct);
        ProbeXentaBeken24GHz(endpoints, results, ct);
        ProbeKeychronQmk(endpoints, results, ct);
        ProbeGenericHidBattery(endpoints, results, ct);

        return results;
    }

    public void ResetPassiveListeners()
    {
        lock (_listenerLock)
        {
            if (_disposeCts.IsCancellationRequested) return;
            try { _listenerCts.Cancel(); } catch { }
            try { _listenerCts.Dispose(); } catch { }
            _listenerCts = new CancellationTokenSource();
            _passiveListeners.Clear();
        }
        _diag.Log(Name, "Reset passive HID listeners after system power resume");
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

    private void ProbeXentaBeken24GHz(IReadOnlyList<HidEndpointInfo> endpoints, List<PeripheralDevice> results, CancellationToken ct)
    {
        var passiveEndpoints = endpoints
            .Where(e => e.VendorId == VendorDongleProtocols.XentaBekenVendorId &&
                        e.UsagePage == VendorDongleProtocols.XentaBekenPassiveUsagePage &&
                        e.InputReportLength == 5)
            .GroupBy(e => (e.VendorId, e.ProductId, e.ContainerId))
            .Select(g => g.First());

        foreach (var ep in passiveEndpoints)
        {
            if (ct.IsCancellationRequested) break;

            string key = $"hid:{ep.VendorId:X4}:{ep.ProductId:X4}:{ep.SerialNumber ?? ep.ContainerId?.ToString() ?? "0"}";
            EnsureXentaBekenListener(key, ep.DevicePath);

            if (!_passiveBatteryCache.ContainsKey(key))
            {
                // Read-only status query on sibling 0x000B feature collection can prompt the dongle to flush an input report
                var featureSibling = endpoints.FirstOrDefault(s =>
                    s.VendorId == ep.VendorId &&
                    s.ProductId == ep.ProductId &&
                    s.ContainerId == ep.ContainerId &&
                    s.UsagePage == 0x000B &&
                    s.FeatureReportLength >= 16);

                if (featureSibling is not null)
                {
                    using SafeFileHandle featHandle = HidTransport.OpenReadWriteOverlapped(featureSibling.DevicePath);
                    if (!featHandle.IsInvalid)
                    {
                        byte[] buf = new byte[featureSibling.FeatureReportLength];
                        buf[0] = 0x04;
                        Win32HidInterop.HidD_GetFeature(featHandle, buf, (uint)buf.Length);
                    }
                }

                for (int wait = 0; wait < 5 && !_passiveBatteryCache.ContainsKey(key) && !ct.IsCancellationRequested; wait++)
                    Thread.Sleep(50);
            }

            (VendorBatteryResult Battery, DateTimeOffset LastSeenUtc)? cached = null;
            if (_passiveBatteryCache.TryGetValue(key, out var entry) &&
                (DateTimeOffset.UtcNow - entry.LastSeenUtc) <= TimeSpan.FromHours(2))
            {
                cached = entry;
            }

            var siblings = endpoints.Where(s =>
                s.VendorId == ep.VendorId &&
                s.ProductId == ep.ProductId &&
                s.ContainerId == ep.ContainerId).ToList();

            DeviceKind kind;
            if (siblings.Any(s => s.UsagePage == 0x0001 && s.Usage == 0x0002))
                kind = DeviceKind.Mouse;
            else if (siblings.Any(s => s.UsagePage == 0x0001 && s.Usage == 0x0006))
                kind = DeviceKind.Keyboard;
            else
                kind = DeviceClassifier.ClassifyFromMetadata(ep.ProductName, ep.VendorId, ep.ProductId, ep.UsagePage, ep.Usage);

            string rawName = ep.ProductName?.Trim() ?? string.Empty;
            string rawMfr = ep.ManufacturerName?.Trim() ?? string.Empty;
            string? mfrBrand = !DeviceNameFormatter.IsGenericChipManufacturer(rawMfr) ? rawMfr : null;
            string name = DeviceNameFormatter.IsGenericUsbName(rawName)
                ? (mfrBrand is not null ? $"{mfrBrand} {DeviceNameFormatter.FormatGenericFallback(kind)}" : DeviceNameFormatter.FormatGenericFallback(kind))
                : (mfrBrand is not null && !rawName.Contains(mfrBrand, StringComparison.OrdinalIgnoreCase) ? $"{mfrBrand} {rawName}" : rawName);

            results.Add(new PeripheralDevice
            {
                Id = key,
                HardwareId = ep.DevicePath,
                ContainerId = ep.ContainerId,
                VendorId = ep.VendorId,
                ProductId = ep.ProductId,
                SerialNumber = ep.SerialNumber,
                NativeName = name,
                Kind = kind,
                Transport = ConnectionTransport.Dongle24GHz,
                BatteryPercent = cached?.Battery.Percent,
                ChargingState = cached?.Battery.ChargingState ?? ChargingState.Unknown,
                IsConnected = true,
                IsPaired = true,
                ProviderName = "2.4GHz Passive HID"
            });

            _diag.Log("2.4GHz Passive HID", cached is { } c
                ? $"{name} = {c.Battery.Percent}% ({c.Battery.ChargingState})"
                : $"{name} = Online (awaiting passive packet)");
        }
    }

    private void EnsureXentaBekenListener(string key, string devicePath)
    {
        CancellationToken listenerToken;
        lock (_listenerLock)
        {
            if (_disposeCts.IsCancellationRequested) return;
            if (_passiveListeners.TryGetValue(key, out var existing) && !existing.IsCompleted)
                return;

            listenerToken = _listenerCts.Token;
            var task = Task.Run(() => RunXentaBekenListener(key, devicePath, listenerToken), listenerToken);
            _passiveListeners[key] = task;
        }
    }

    private void RunXentaBekenListener(string key, string devicePath, CancellationToken listenerToken)
    {
        try
        {
            using SafeFileHandle handle = HidTransport.OpenReadOverlapped(devicePath);
            if (handle.IsInvalid) return;

            while (!_disposeCts.IsCancellationRequested && !listenerToken.IsCancellationRequested)
            {
                byte[]? report = HidTransport.ReadInputReportOverlapped(handle, 5, 1500);
                if (report is null) continue;

                if (VendorDongleProtocols.ParseXentaBekenPassiveReport(report) is { } parsed)
                {
                    bool changed = !_passiveBatteryCache.TryGetValue(key, out var prev) ||
                                   prev.Battery.Percent != parsed.Percent ||
                                   prev.Battery.ChargingState != parsed.ChargingState;

                    _passiveBatteryCache[key] = (parsed, DateTimeOffset.UtcNow);
                    if (changed)
                    {
                        _diag.Log("2.4GHz Passive HID", $"Captured passive battery packet for {key}: {parsed.Percent}% ({parsed.ChargingState})");
                        TelemetryUpdated?.Invoke();
                    }
                }
            }
        }
        catch
        {
            // Exit cleanly on device removal or shutdown; next scan restarts if still attached
        }
    }

    private void ProbeHyperX(IReadOnlyList<HidEndpointInfo> endpoints, List<PeripheralDevice> results, CancellationToken ct)
    {
        var hxEndpoints = endpoints
            .Where(e => e.VendorId is VendorDongleProtocols.HyperXVendorId or VendorDongleProtocols.HpHyperXVendorId &&
                        e.UsagePage >= 0xFF00 && e.OutputReportLength >= 20 && e.InputReportLength >= 8)
            .GroupBy(e => (e.VendorId, e.ProductId, e.ContainerId))
            .Select(g => g.First());

        foreach (var ep in hxEndpoints)
        {
            if (ct.IsCancellationRequested) break;
            using SafeFileHandle handle = HidTransport.OpenReadWriteOverlapped(ep.DevicePath);
            if (handle.IsInvalid) continue;

            byte[][] probes =
            [
                PadToLength(VendorDongleProtocols.BuildHyperXCloudQuery(), ep.OutputReportLength),
                PadToLength(VendorDongleProtocols.BuildHyperXFlightQuery(), ep.OutputReportLength)
            ];

            foreach (byte[] probe in probes)
            {
                byte[]? resp = HidTransport.WriteAndRead(handle, probe, ep.InputReportLength, 200);
                if (resp is null) continue;
                var parsed = VendorDongleProtocols.ParseHyperXResponse(resp);
                if (parsed is null) continue;

                AddVendorDevice(ep, results, parsed.Value, ep.ProductName ?? $"HyperX Wireless ({ep.ProductId:X4})", "HyperX HID");
                break;
            }
        }
    }

    private void ProbeAsusRog(IReadOnlyList<HidEndpointInfo> endpoints, List<PeripheralDevice> results, CancellationToken ct)
    {
        var asusEndpoints = endpoints
            .Where(e => e.VendorId == VendorDongleProtocols.AsusVendorId &&
                        e.UsagePage >= 0xFF00 && e.OutputReportLength >= 64 && e.InputReportLength >= 64)
            .GroupBy(e => (e.ProductId, e.ContainerId))
            .Select(g => g.First());

        foreach (var ep in asusEndpoints)
        {
            if (ct.IsCancellationRequested) break;
            using SafeFileHandle handle = HidTransport.OpenReadWriteOverlapped(ep.DevicePath);
            if (handle.IsInvalid) continue;

            byte[] req = PadToLength(VendorDongleProtocols.BuildAsusRogBatteryQuery(), ep.OutputReportLength);
            byte[]? resp = HidTransport.WriteAndRead(handle, req, ep.InputReportLength, 200);
            if (resp is null) continue;

            var parsed = VendorDongleProtocols.ParseAsusRogResponse(resp);
            if (parsed is null) continue;

            AddVendorDevice(ep, results, parsed.Value, ep.ProductName ?? $"ASUS ROG Wireless ({ep.ProductId:X4})", "ASUS ROG HID");
        }
    }

    private void ProbeCompxNordic(IReadOnlyList<HidEndpointInfo> endpoints, List<PeripheralDevice> results, CancellationToken ct)
    {
        var compxEndpoints = endpoints
            .Where(e => e.VendorId is VendorDongleProtocols.CompxVendorId or VendorDongleProtocols.TelinkVendorId &&
                        e.UsagePage >= 0xFF00 && e.OutputReportLength >= 17 && e.InputReportLength >= 17)
            .GroupBy(e => (e.VendorId, e.ProductId, e.ContainerId))
            .Select(g => g.First());

        foreach (var ep in compxEndpoints)
        {
            if (ct.IsCancellationRequested) break;
            using SafeFileHandle handle = HidTransport.OpenReadWriteOverlapped(ep.DevicePath);
            if (handle.IsInvalid) continue;

            byte[] req = PadToLength(VendorDongleProtocols.BuildCompxNordicQuery(), ep.OutputReportLength);
            byte[]? resp = HidTransport.WriteAndRead(handle, req, ep.InputReportLength, 200);
            if (resp is null) continue;

            var parsed = VendorDongleProtocols.ParseCompxNordicResponse(resp);
            if (parsed is null) continue;

            AddVendorDevice(ep, results, parsed.Value, ep.ProductName ?? $"2.4G Wireless Mouse ({ep.VendorId:X4}:{ep.ProductId:X4})", "CompX / Nordic HID");
        }
    }

    private void AddVendorDevice(
        HidEndpointInfo ep,
        List<PeripheralDevice> results,
        VendorBatteryResult battery,
        string name,
        string providerName)
    {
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
            BatteryPercent = battery.Percent,
            ChargingState = battery.ChargingState,
            VoltageMillivolts = battery.VoltageMillivolts,
            IsConnected = true,
            IsPaired = true,
            ProviderName = providerName
        });
        _diag.Log(providerName, $"{name} = {battery.Percent}% ({battery.ChargingState})");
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
                BatteryPercent = parsed?.Percent,
                ChargingState = parsed?.ChargingState ?? ChargingState.Unknown,
                VoltageMillivolts = parsed?.VoltageMillivolts,
                IsConnected = true,
                IsPaired = true,
                ProviderName = parsed.HasValue ? "Keychron / QMK HID" : "2.4GHz USB HID"
            });

            _diag.Log("Keychron/QMK", parsed is { } p
                ? $"{name} = {p.Percent}%"
                : $"{name} = Online (no 0xA4 telemetry)");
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

    public void Dispose()
    {
        try
        {
            _listenerCts.Cancel();
            _listenerCts.Dispose();
            _disposeCts.Cancel();
            _disposeCts.Dispose();
        }
        catch
        {
            // Ignore disposal races
        }
    }
}
