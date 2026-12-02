using PeripheralHub.Core.Models;
using PeripheralHub.Core.Services;
using Xunit;

namespace PeripheralHub.Tests;

public class DeviceAggregatorTests
{
    [Fact]
    public void DeduplicatesSameBluetoothAddress_PrefersHigherPriorityAndPreservesBtToggle()
    {
        var agg = new DeviceAggregatorService();
        const ulong addr = 0x7CE91348887A;

        var btPnp = new PeripheralDevice
        {
            Id = $"bt:{addr:X12}",
            BluetoothAddress = addr,
            NativeName = "soundcore Liberty 5",
            Kind = DeviceKind.Earbuds,
            Transport = ConnectionTransport.BluetoothClassic,
            BatteryPercent = 80,
            IsConnected = true,
            IsPaired = true,
            CanToggleConnection = true,
            IsAudioEndpoint = true,
            ProviderName = "Bluetooth PnP"
        };

        var bleGatt = new PeripheralDevice
        {
            Id = $"bt:{addr:X12}",
            BluetoothAddress = addr,
            NativeName = "soundcore Liberty 5",
            Kind = DeviceKind.Generic,
            Transport = ConnectionTransport.BluetoothLE,
            BatteryPercent = 82,
            ChargingState = ChargingState.Discharging,
            IsConnected = true,
            IsPaired = true,
            CanToggleConnection = true,
            ProviderName = "BLE GATT"
        };

        var custs = new Dictionary<string, DeviceCustomization>
        {
            [btPnp.Id] = new DeviceCustomization
            {
                DeviceId = btPnp.Id,
                CustomName = "Tai nghe làm việc",
                IsPinned = true
            }
        };

        var merged = agg.Aggregate([(20, btPnp), (35, bleGatt)], custs, null);
        Assert.Single(merged);
        Assert.Equal(82, merged[0].BatteryPercent);
        Assert.Equal(DeviceKind.Earbuds, merged[0].EffectiveKind);
        Assert.True(merged[0].IsAudioEndpoint);
        Assert.True(merged[0].IsPinned);
        Assert.Equal("Tai nghe làm việc", merged[0].DisplayName);
    }

    [Fact]
    public void CollapsesDuplicateDisconnectedBleEntriesWithSameNameAndTransport()
    {
        var agg = new DeviceAggregatorService();

        var d1 = new PeripheralDevice
        {
            Id = "aep:ble-1",
            NativeName = "AULA-SC650",
            Kind = DeviceKind.Mouse,
            Transport = ConnectionTransport.BluetoothLE,
            IsConnected = false,
            IsPaired = true,
            ProviderName = "Bluetooth PnP"
        };
        var d2 = new PeripheralDevice
        {
            Id = "aep:ble-2",
            NativeName = "AULA-SC650",
            Kind = DeviceKind.Mouse,
            Transport = ConnectionTransport.BluetoothLE,
            IsConnected = false,
            IsPaired = true,
            ProviderName = "Bluetooth PnP"
        };

        var merged = agg.Aggregate([(20, d1), (20, d2)], new Dictionary<string, DeviceCustomization>(), null);
        Assert.Single(merged);
        Assert.Equal(DeviceKind.Earbuds,
            PeripheralHub.Core.Protocols.DeviceClassifier.ClassifyFromMetadata("soundcore Liberty 5", aepCategory: "Audio.Headset"));
    }

    [Fact]
    public void ResolvesGeneric24GHzDongleNameFromUniquePairedBluetoothSibling_AndFormatsCompactTaskbarName()
    {
        var agg = new DeviceAggregatorService();

        var dongleMouse = new PeripheralDevice
        {
            Id = "hid:1D57:FA60:0",
            VendorId = 0x1D57,
            ProductId = 0xFA60,
            NativeName = "2.4G Wireless Mouse",
            Kind = DeviceKind.Mouse,
            Transport = ConnectionTransport.Dongle24GHz,
            BatteryPercent = 78,
            IsConnected = true,
            IsPaired = true,
            ProviderName = "2.4GHz Passive HID"
        };

        var btSibling = new PeripheralDevice
        {
            Id = "bt:AABBCCDDEEFF",
            NativeName = "AULA-SC650",
            Kind = DeviceKind.Mouse,
            Transport = ConnectionTransport.BluetoothLE,
            IsConnected = false,
            IsPaired = true,
            ProviderName = "Bluetooth PnP"
        };

        var merged = agg.Aggregate([(50, dongleMouse), (20, btSibling)], new Dictionary<string, DeviceCustomization>(), null);
        Assert.Single(merged);
        Assert.Equal("AULA SC650", merged[0].DisplayName);
        Assert.True(merged[0].IsDualMode);
        Assert.True(merged[0].IsConnected);

        Assert.Equal("Logitech PRO X SUPERLIGHT", PeripheralHub.Core.Protocols.DeviceNameFormatter.LookupKnownUsbName(0x046D, 0xC547));
        Assert.Equal("SC650", PeripheralHub.Core.Protocols.DeviceNameFormatter.FormatCompactTaskbarName("AULA SC650", DeviceKind.Mouse, 10));
        Assert.Equal("Mouse", PeripheralHub.Core.Protocols.DeviceNameFormatter.FormatCompactTaskbarName("2.4G Wireless Mouse", DeviceKind.Mouse, 10));
        Assert.Equal("Liberty 5", PeripheralHub.Core.Protocols.DeviceNameFormatter.FormatCompactTaskbarName("soundcore Liberty 5", DeviceKind.Earbuds, 10));
        Assert.Equal("Max5c", PeripheralHub.Core.Protocols.DeviceNameFormatter.FormatCompactTaskbarName("UGREEN HiTune Max5c", DeviceKind.Earbuds, 10));
    }
}
