using System.Runtime.InteropServices;
using Microsoft.Win32.SafeHandles;
using PeripheralHub.Core.Protocols;
using PeripheralHub.Hardware.Native;

namespace PeripheralHub.Hardware.Services;

public sealed record HidEndpointInfo(
    string DevicePath,
    ushort VendorId,
    ushort ProductId,
    ushort VersionNumber,
    ushort UsagePage,
    ushort Usage,
    ushort InputReportLength,
    ushort OutputReportLength,
    ushort FeatureReportLength,
    string? ProductName,
    string? SerialNumber,
    Guid? ContainerId,
    string? ManufacturerName = null);

public sealed class HidTransport
{
    private readonly object _cacheLock = new();
    private IReadOnlyList<HidEndpointInfo>? _cachedEndpoints;
    private DateTimeOffset _cacheTimestamp = DateTimeOffset.MinValue;

    public IReadOnlyList<HidEndpointInfo> EnumerateEndpoints()
    {
        lock (_cacheLock)
        {
            if (_cachedEndpoints is not null && (DateTimeOffset.UtcNow - _cacheTimestamp).TotalMilliseconds < 800)
                return _cachedEndpoints;
        }

        var list = EnumerateEndpointsUncached();
        lock (_cacheLock)
        {
            _cachedEndpoints = list;
            _cacheTimestamp = DateTimeOffset.UtcNow;
        }
        return list;
    }

    private static IReadOnlyList<HidEndpointInfo> EnumerateEndpointsUncached()
    {
        var list = new List<HidEndpointInfo>();
        Win32HidInterop.HidD_GetHidGuid(out Guid hidGuid);

        IntPtr devInfoSet = Win32SetupApi.SetupDiGetClassDevsW(
            ref hidGuid,
            null,
            IntPtr.Zero,
            Win32SetupApi.DIGCF_PRESENT | Win32SetupApi.DIGCF_DEVICEINTERFACE);

        if (devInfoSet == IntPtr.Zero || devInfoSet == new IntPtr(-1))
            return list;

        try
        {
            var ifaceData = new Win32SetupApi.SP_DEVICE_INTERFACE_DATA
            {
                cbSize = (uint)Marshal.SizeOf<Win32SetupApi.SP_DEVICE_INTERFACE_DATA>()
            };

            uint index = 0;
            while (Win32SetupApi.SetupDiEnumDeviceInterfaces(devInfoSet, IntPtr.Zero, ref hidGuid, index++, ref ifaceData))
            {
                Win32SetupApi.SetupDiGetDeviceInterfaceDetailW(devInfoSet, ref ifaceData, IntPtr.Zero, 0, out uint requiredSize, IntPtr.Zero);
                if (requiredSize < 8 || requiredSize > 4096) continue;

                IntPtr detailBuf = Marshal.AllocHGlobal((int)requiredSize);
                try
                {
                    Marshal.WriteInt32(detailBuf, IntPtr.Size == 8 ? 8 : 6);
                    var devInfo = new Win32SetupApi.SP_DEVINFO_DATA
                    {
                        cbSize = (uint)Marshal.SizeOf<Win32SetupApi.SP_DEVINFO_DATA>()
                    };

                    IntPtr devInfoPtr = Marshal.AllocHGlobal(Marshal.SizeOf<Win32SetupApi.SP_DEVINFO_DATA>());
                    Marshal.StructureToPtr(devInfo, devInfoPtr, false);
                    try
                    {
                        if (!Win32SetupApi.SetupDiGetDeviceInterfaceDetailW(devInfoSet, ref ifaceData, detailBuf, requiredSize, out _, devInfoPtr))
                            continue;

                        devInfo = Marshal.PtrToStructure<Win32SetupApi.SP_DEVINFO_DATA>(devInfoPtr);
                        string? path = Marshal.PtrToStringUni(detailBuf + 4);
                        if (string.IsNullOrWhiteSpace(path)) continue;

                        Guid? containerId = Win32SetupApi.ReadContainerId(devInfoSet, ref devInfo);
                        string? busDesc = Win32SetupApi.ReadStringProperty(devInfoSet, ref devInfo, Win32SetupApi.DEVPKEY_Device_BusReportedDeviceDesc);
                        string? friendlyDesc = Win32SetupApi.ReadStringProperty(devInfoSet, ref devInfo, Win32SetupApi.DEVPKEY_Device_FriendlyName);
                        if (TryInspectEndpoint(path, containerId, busDesc, friendlyDesc) is { } endpoint)
                        {
                            list.Add(endpoint);
                        }
                    }
                    finally
                    {
                        Marshal.FreeHGlobal(devInfoPtr);
                    }
                }
                finally
                {
                    Marshal.FreeHGlobal(detailBuf);
                }
            }
        }
        finally
        {
            Win32SetupApi.SetupDiDestroyDeviceInfoList(devInfoSet);
        }

        return list;
    }

    private static HidEndpointInfo? TryInspectEndpoint(string devicePath, Guid? containerId, string? busDesc, string? friendlyDesc)
    {
        // Open with desiredAccess = 0 so OS-locked Mouse/Keyboard collections can still be inspected safely
        using SafeFileHandle handle = Win32HidInterop.CreateFileW(
            devicePath,
            0,
            Win32HidInterop.FILE_SHARE_READ | Win32HidInterop.FILE_SHARE_WRITE,
            IntPtr.Zero,
            Win32HidInterop.OPEN_EXISTING,
            0,
            IntPtr.Zero);

        if (handle.IsInvalid) return null;

        var attrs = new Win32HidInterop.HIDD_ATTRIBUTES
        {
            Size = (uint)Marshal.SizeOf<Win32HidInterop.HIDD_ATTRIBUTES>()
        };
        if (!Win32HidInterop.HidD_GetAttributes(handle, ref attrs))
            return null;

        IntPtr preparsed = IntPtr.Zero;
        try
        {
            if (!Win32HidInterop.HidD_GetPreparsedData(handle, out preparsed) || preparsed == IntPtr.Zero)
                return null;

            if (Win32HidInterop.HidP_GetCaps(preparsed, out var caps) != Win32HidInterop.HIDP_STATUS_SUCCESS)
                return null;

            string? productName = ReadHidString(handle, Win32HidInterop.HidD_GetProductString);
            if (string.IsNullOrWhiteSpace(productName) || DeviceNameFormatter.IsGenericUsbName(productName))
            {
                if (!string.IsNullOrWhiteSpace(busDesc) && !DeviceNameFormatter.IsGenericUsbName(busDesc))
                    productName = busDesc;
                else if (!string.IsNullOrWhiteSpace(friendlyDesc) && !DeviceNameFormatter.IsGenericUsbName(friendlyDesc))
                    productName = friendlyDesc;
                else
                    productName ??= busDesc;
            }
            string? manufacturerName = ReadHidString(handle, Win32HidInterop.HidD_GetManufacturerString);
            string? serial = ReadHidString(handle, Win32HidInterop.HidD_GetSerialNumberString);

            return new HidEndpointInfo(
                devicePath,
                attrs.VendorID,
                attrs.ProductID,
                attrs.VersionNumber,
                caps.UsagePage,
                caps.Usage,
                caps.InputReportByteLength,
                caps.OutputReportByteLength,
                caps.FeatureReportByteLength,
                productName,
                serial,
                containerId,
                manufacturerName);
        }
        finally
        {
            if (preparsed != IntPtr.Zero)
                Win32HidInterop.HidD_FreePreparsedData(preparsed);
        }
    }

    private delegate bool HidStringReader(SafeFileHandle handle, char[] buf, uint bytes);

    private static string? ReadHidString(SafeFileHandle handle, HidStringReader reader)
    {
        char[] buf = new char[128];
        if (!reader(handle, buf, (uint)(buf.Length * 2)))
            return null;

        string s = new string(buf).TrimEnd('\0').Trim();
        return string.IsNullOrWhiteSpace(s) ? null : s;
    }

    public static SafeFileHandle OpenReadWriteOverlapped(string devicePath) =>
        Win32HidInterop.CreateFileW(
            devicePath,
            Win32HidInterop.GENERIC_READ | Win32HidInterop.GENERIC_WRITE,
            Win32HidInterop.FILE_SHARE_READ | Win32HidInterop.FILE_SHARE_WRITE,
            IntPtr.Zero,
            Win32HidInterop.OPEN_EXISTING,
            Win32HidInterop.FILE_FLAG_OVERLAPPED,
            IntPtr.Zero);

    public static SafeFileHandle OpenReadOverlapped(string devicePath) =>
        Win32HidInterop.CreateFileW(
            devicePath,
            Win32HidInterop.GENERIC_READ,
            Win32HidInterop.FILE_SHARE_READ | Win32HidInterop.FILE_SHARE_WRITE,
            IntPtr.Zero,
            Win32HidInterop.OPEN_EXISTING,
            Win32HidInterop.FILE_FLAG_OVERLAPPED,
            IntPtr.Zero);

    public static unsafe byte[]? WriteAndRead(SafeFileHandle handle, byte[] request, int expectedReadLen, int timeoutMs = 300)
    {
        if (handle.IsInvalid) return null;

        // Write
        using (var writeEvt = new ManualResetEvent(false))
        {
            var ov = new NativeOverlapped { EventHandle = writeEvt.SafeWaitHandle.DangerousGetHandle() };
            bool writeOk = Win32HidInterop.WriteFile(handle, request, (uint)request.Length, out _, &ov);
            if (!writeOk)
            {
                int err = Marshal.GetLastWin32Error();
                if (err != 997) return null; // ERROR_IO_PENDING
                if (!writeEvt.WaitOne(timeoutMs))
                {
                    Win32HidInterop.CancelIoEx(handle, IntPtr.Zero);
                    return null;
                }
                if (!Win32HidInterop.GetOverlappedResult(handle, &ov, out _, false))
                    return null;
            }
        }

        // Read response
        byte[] buffer = new byte[expectedReadLen];
        using (var readEvt = new ManualResetEvent(false))
        {
            var ov = new NativeOverlapped { EventHandle = readEvt.SafeWaitHandle.DangerousGetHandle() };
            bool readOk = Win32HidInterop.ReadFile(handle, buffer, (uint)buffer.Length, out uint bytesRead, &ov);
            if (!readOk)
            {
                int err = Marshal.GetLastWin32Error();
                if (err != 997) return null;
                if (!readEvt.WaitOne(timeoutMs))
                {
                    Win32HidInterop.CancelIoEx(handle, IntPtr.Zero);
                    return null;
                }
                if (!Win32HidInterop.GetOverlappedResult(handle, &ov, out bytesRead, false))
                    return null;
            }

            if (bytesRead == 0) return null;
            return bytesRead == buffer.Length ? buffer : buffer.AsSpan(0, (int)bytesRead).ToArray();
        }
    }

    public static unsafe byte[]? ReadInputReportOverlapped(SafeFileHandle handle, int length, int timeoutMs = 250)
    {
        if (handle.IsInvalid || length <= 0) return null;
        byte[] buffer = new byte[length];
        using var readEvt = new ManualResetEvent(false);
        var ov = new NativeOverlapped { EventHandle = readEvt.SafeWaitHandle.DangerousGetHandle() };
        bool ok = Win32HidInterop.ReadFile(handle, buffer, (uint)buffer.Length, out uint bytesRead, &ov);
        if (!ok)
        {
            int err = Marshal.GetLastWin32Error();
            if (err != 997) return null;
            if (!readEvt.WaitOne(timeoutMs))
            {
                Win32HidInterop.CancelIoEx(handle, IntPtr.Zero);
                return null;
            }
            if (!Win32HidInterop.GetOverlappedResult(handle, &ov, out bytesRead, false))
                return null;
        }

        return bytesRead > 0 ? buffer.AsSpan(0, (int)bytesRead).ToArray() : null;
    }

    public static int? ReadGenericHidBatteryFeature(string devicePath, ushort featureLen)
    {
        if (featureLen <= 0 || featureLen > 256) return null;

        using SafeFileHandle handle = OpenReadOverlapped(devicePath);
        if (handle.IsInvalid) return null;

        IntPtr preparsed = IntPtr.Zero;
        try
        {
            if (!Win32HidInterop.HidD_GetPreparsedData(handle, out preparsed) || preparsed == IntPtr.Zero)
                return null;

            if (Win32HidInterop.HidP_GetCaps(preparsed, out var caps) != Win32HidInterop.HIDP_STATUS_SUCCESS)
                return null;

            if (caps.NumberFeatureValueCaps > 0)
            {
                ushort count = caps.NumberFeatureValueCaps;
                var valueCaps = new Win32HidInterop.HIDP_VALUE_CAPS[count];
                if (Win32HidInterop.HidP_GetValueCaps(2, valueCaps, ref count, preparsed) == Win32HidInterop.HIDP_STATUS_SUCCESS)
                {
                    foreach (var vc in valueCaps)
                    {
                        bool isBatteryStrength = (vc.UsagePage == 0x0006 && vc.UsageMin <= 0x0020 && vc.UsageMax >= 0x0020);
                        bool isPercentRemain = (vc.UsagePage == 0x0085 && vc.UsageMin <= 0x0066 && vc.UsageMax >= 0x0066);
                        if (!isBatteryStrength && !isPercentRemain) continue;

                        byte[] report = new byte[featureLen];
                        report[0] = vc.ReportID;
                        if (Win32HidInterop.HidD_GetFeature(handle, report, featureLen))
                        {
                            ushort targetUsage = isBatteryStrength ? (ushort)0x0020 : (ushort)0x0066;
                            if (Win32HidInterop.HidP_GetUsageValue(2, vc.UsagePage, vc.LinkCollection, targetUsage, out uint val, preparsed, report, featureLen) == Win32HidInterop.HIDP_STATUS_SUCCESS)
                            {
                                int max = vc.LogicalMax > vc.LogicalMin ? vc.LogicalMax : 100;
                                int pct = (int)Math.Round((val - vc.LogicalMin) * 100.0 / Math.Max(1, max - vc.LogicalMin));
                                return Math.Clamp(pct, 0, 100);
                            }
                        }
                    }
                }
            }
        }
        finally
        {
            if (preparsed != IntPtr.Zero)
                Win32HidInterop.HidD_FreePreparsedData(preparsed);
        }

        return null;
    }
}
