using System.Runtime.InteropServices;

namespace PeripheralHub.Hardware.Native;

internal static class Win32SetupApi
{
    public const int DIGCF_PRESENT = 0x00000002;
    public const int DIGCF_ALLCLASSES = 0x00000004;
    public const int DIGCF_DEVICEINTERFACE = 0x00000010;

    public const uint DEVPROP_TYPE_BYTE = 0x00000003;
    public const uint DEVPROP_TYPE_UINT32 = 0x00000007;
    public const uint DEVPROP_TYPE_UINT64 = 0x00000009;
    public const uint DEVPROP_TYPE_GUID = 0x0000000D;
    public const uint DEVPROP_TYPE_STRING = 0x00000012;

    public static readonly DEVPROPKEY DEVPKEY_Device_FriendlyName = new(
        new Guid("A45C254E-DF1C-4EFD-8020-67D146A850E0"), 14);

    public static readonly DEVPROPKEY DEVPKEY_Device_ContainerId = new(
        new Guid("8C7ED206-3F8A-4827-B3AB-AE9E1FAEFC6C"), 2);

    public static readonly DEVPROPKEY DEVPKEY_Device_BusReportedDeviceDesc = new(
        new Guid("540B947E-8B40-45BC-A8A2-6A0B894CBDA2"), 4);

    // DEVPKEY_Bluetooth_DeviceAddress
    public static readonly DEVPROPKEY DEVPKEY_Bluetooth_DeviceAddress = new(
        new Guid("2BD67D8B-8BEB-48D5-87E0-6CDA3428040A"), 1);

    // DEVPKEY_Bluetooth_ClassOfDevice
    public static readonly DEVPROPKEY DEVPKEY_Bluetooth_ClassOfDevice = new(
        new Guid("2BD67D8B-8BEB-48D5-87E0-6CDA3428040A"), 10);

    // DEVPKEY_Bluetooth_Battery ({104EA319-6EE2-4701-BD47-8DDBF425BBE5}, pid 2)
    public static readonly DEVPROPKEY DEVPKEY_Bluetooth_Battery = new(
        new Guid("104EA319-6EE2-4701-BD47-8DDBF425BBE5"), 2);

    public static readonly Guid GUID_DEVCLASS_BLUETOOTH = new("E0CBF06C-CD8B-4647-BB8A-263B43F0F974");

    [StructLayout(LayoutKind.Sequential)]
    public struct DEVPROPKEY
    {
        public Guid fmtid;
        public uint pid;

        public DEVPROPKEY(Guid fmtid, uint pid)
        {
            this.fmtid = fmtid;
            this.pid = pid;
        }
    }

    [StructLayout(LayoutKind.Sequential)]
    public struct SP_DEVINFO_DATA
    {
        public uint cbSize;
        public Guid ClassGuid;
        public uint DevInst;
        public IntPtr Reserved;
    }

    [StructLayout(LayoutKind.Sequential)]
    public struct SP_DEVICE_INTERFACE_DATA
    {
        public uint cbSize;
        public Guid InterfaceClassGuid;
        public uint Flags;
        public IntPtr Reserved;
    }

    [DllImport("setupapi.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    public static extern IntPtr SetupDiGetClassDevsW(
        ref Guid ClassGuid,
        string? Enumerator,
        IntPtr hwndParent,
        uint Flags);

    [DllImport("setupapi.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    public static extern IntPtr SetupDiGetClassDevsW(
        IntPtr ClassGuid,
        string? Enumerator,
        IntPtr hwndParent,
        uint Flags);

    [DllImport("setupapi.dll", SetLastError = true)]
    [return: MarshalAs(UnmanagedType.Bool)]
    public static extern bool SetupDiEnumDeviceInfo(
        IntPtr DeviceInfoSet,
        uint MemberIndex,
        ref SP_DEVINFO_DATA DeviceInfoData);

    [DllImport("setupapi.dll", SetLastError = true)]
    [return: MarshalAs(UnmanagedType.Bool)]
    public static extern bool SetupDiEnumDeviceInterfaces(
        IntPtr DeviceInfoSet,
        IntPtr DeviceInfoData,
        ref Guid InterfaceClassGuid,
        uint MemberIndex,
        ref SP_DEVICE_INTERFACE_DATA DeviceInterfaceData);

    [DllImport("setupapi.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    [return: MarshalAs(UnmanagedType.Bool)]
    public static extern bool SetupDiGetDeviceInterfaceDetailW(
        IntPtr DeviceInfoSet,
        ref SP_DEVICE_INTERFACE_DATA DeviceInterfaceData,
        IntPtr DeviceInterfaceDetailData,
        uint DeviceInterfaceDetailDataSize,
        out uint RequiredSize,
        IntPtr DeviceInfoData);

    [DllImport("setupapi.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    [return: MarshalAs(UnmanagedType.Bool)]
    public static extern bool SetupDiGetDevicePropertyW(
        IntPtr DeviceInfoSet,
        ref SP_DEVINFO_DATA DeviceInfoData,
        ref DEVPROPKEY PropertyKey,
        out uint PropertyType,
        byte[]? PropertyBuffer,
        uint PropertyBufferSize,
        out uint RequiredSize,
        uint Flags);

    [DllImport("setupapi.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    [return: MarshalAs(UnmanagedType.Bool)]
    public static extern bool SetupDiGetDeviceInstanceIdW(
        IntPtr DeviceInfoSet,
        ref SP_DEVINFO_DATA DeviceInfoData,
        char[] DeviceInstanceId,
        uint DeviceInstanceIdSize,
        out uint RequiredSize);

    [DllImport("setupapi.dll", SetLastError = true)]
    [return: MarshalAs(UnmanagedType.Bool)]
    public static extern bool SetupDiDestroyDeviceInfoList(IntPtr DeviceInfoSet);

    public static byte? ReadBatteryByte(IntPtr devInfoSet, ref SP_DEVINFO_DATA devInfo)
    {
        byte[] buf = new byte[16];
        var key = DEVPKEY_Bluetooth_Battery;
        if (!SetupDiGetDevicePropertyW(devInfoSet, ref devInfo, ref key, out uint propType, buf, (uint)buf.Length, out uint req, 0))
            return null;

        if (req >= 1 && propType == DEVPROP_TYPE_BYTE)
            return buf[0];
        if (req >= 4 && propType == DEVPROP_TYPE_UINT32)
            return (byte)Math.Clamp(BitConverter.ToUInt32(buf, 0), 0, 100);

        return null;
    }

    public static Guid? ReadContainerId(IntPtr devInfoSet, ref SP_DEVINFO_DATA devInfo)
    {
        byte[] buf = new byte[16];
        var key = DEVPKEY_Device_ContainerId;
        if (SetupDiGetDevicePropertyW(devInfoSet, ref devInfo, ref key, out uint propType, buf, 16, out uint req, 0) &&
            req == 16 && propType == DEVPROP_TYPE_GUID)
        {
            return new Guid(buf);
        }
        return null;
    }

    public static string? ReadStringProperty(IntPtr devInfoSet, ref SP_DEVINFO_DATA devInfo, DEVPROPKEY key)
    {
        SetupDiGetDevicePropertyW(devInfoSet, ref devInfo, ref key, out uint _, null, 0, out uint req, 0);
        if (req == 0 || req > 2048) return null;

        byte[] buf = new byte[req];
        if (!SetupDiGetDevicePropertyW(devInfoSet, ref devInfo, ref key, out uint propType, buf, req, out _, 0))
            return null;

        if (propType != DEVPROP_TYPE_STRING) return null;
        return System.Text.Encoding.Unicode.GetString(buf).TrimEnd('\0');
    }

    public static ulong? ReadBluetoothAddress(IntPtr devInfoSet, ref SP_DEVINFO_DATA devInfo)
    {
        var key = DEVPKEY_Bluetooth_DeviceAddress;
        byte[] buf = new byte[16];
        if (SetupDiGetDevicePropertyW(devInfoSet, ref devInfo, ref key, out uint propType, buf, 16, out uint req, 0))
        {
            if (propType == DEVPROP_TYPE_UINT64 && req >= 8)
                return BitConverter.ToUInt64(buf, 0);
            if (propType == DEVPROP_TYPE_STRING)
            {
                string hex = System.Text.Encoding.Unicode.GetString(buf, 0, (int)req).TrimEnd('\0').Replace(":", "").Replace("-", "");
                if (ulong.TryParse(hex, System.Globalization.NumberStyles.HexNumber, null, out ulong addr))
                    return addr;
            }
        }
        return null;
    }

    public static uint? ReadBluetoothClassOfDevice(IntPtr devInfoSet, ref SP_DEVINFO_DATA devInfo)
    {
        var key = DEVPKEY_Bluetooth_ClassOfDevice;
        byte[] buf = new byte[8];
        if (SetupDiGetDevicePropertyW(devInfoSet, ref devInfo, ref key, out uint propType, buf, 8, out uint req, 0) &&
            propType == DEVPROP_TYPE_UINT32 && req >= 4)
        {
            return BitConverter.ToUInt32(buf, 0);
        }
        return null;
    }
}
