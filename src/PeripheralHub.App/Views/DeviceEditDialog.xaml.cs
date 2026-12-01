using System.Windows;
using PeripheralHub.App.Native;
using PeripheralHub.App.Services;
using PeripheralHub.Core.Models;

namespace PeripheralHub.App.Views;

public partial class DeviceEditDialog : Window
{
    private sealed record KindItem(DeviceKind Kind, string Label);

    public string? ResultCustomName { get; private set; }
    public DeviceKind? ResultCustomKind { get; private set; }
    public bool ResultNotificationsEnabled { get; private set; }
    public bool ResultIsHidden { get; private set; }

    internal DeviceEditDialog(PeripheralDevice device, WindowsThemeService theme, BackdropPreference backdrop, bool vietnamese)
    {
        InitializeComponent();

        TitleText.Text = vietnamese ? "Tùy chỉnh thiết bị" : "Customize Device";
        NameLabel.Text = vietnamese ? "Tên hiển thị (để trống để dùng tên gốc)" : "Display name (leave empty for native name)";
        IconLabel.Text = vietnamese ? "Biểu tượng thiết bị" : "Device icon";
        NotifLabel.Text = vietnamese ? "Bật cảnh báo pin yếu cho thiết bị này" : "Enable low-battery alerts for this device";
        HiddenLabel.Text = vietnamese ? "Ẩn khỏi Quick Flyout & Khay hệ thống" : "Hide from Quick Flyout & System Tray";
        CancelBtn.Content = vietnamese ? "Hủy" : "Cancel";
        SaveBtn.Content = vietnamese ? "Lưu" : "Save";

        NameBox.Text = device.CustomName ?? string.Empty;
        NotifCheck.IsChecked = device.NotificationsEnabled;
        HiddenCheck.IsChecked = device.IsHidden;

        var items = new List<KindItem>
        {
            new(DeviceKind.Mouse, vietnamese ? "Chuột (Mouse)" : "Mouse"),
            new(DeviceKind.Keyboard, vietnamese ? "Bàn phím (Keyboard)" : "Keyboard"),
            new(DeviceKind.Headset, vietnamese ? "Tai nghe chụp tai (Headset)" : "Headset"),
            new(DeviceKind.Earbuds, vietnamese ? "Tai nghe nhét tai (Earbuds)" : "Earbuds"),
            new(DeviceKind.Gamepad, vietnamese ? "Tay cầm (Gamepad)" : "Gamepad"),
            new(DeviceKind.Stylus, vietnamese ? "Bút cảm ứng (Stylus)" : "Stylus"),
            new(DeviceKind.Speaker, vietnamese ? "Loa (Speaker)" : "Speaker"),
            new(DeviceKind.Phone, vietnamese ? "Điện thoại (Phone)" : "Phone"),
            new(DeviceKind.Generic, vietnamese ? "Thiết bị khác (Generic)" : "Generic Peripheral")
        };

        KindCombo.ItemsSource = items;
        KindCombo.DisplayMemberPath = nameof(KindItem.Label);
        KindCombo.SelectedItem = items.FirstOrDefault(i => i.Kind == device.EffectiveKind) ?? items[^1];

        SourceInitialized += (_, _) => DwmHelper.ApplyFluentBackdrop(this, theme.IsAppDarkMode, backdrop, isTransientFlyout: false);
    }

    private void OnCancel(object sender, RoutedEventArgs e)
    {
        DialogResult = false;
        Close();
    }

    private void OnSave(object sender, RoutedEventArgs e)
    {
        ResultCustomName = string.IsNullOrWhiteSpace(NameBox.Text) ? null : NameBox.Text.Trim();
        ResultCustomKind = (KindCombo.SelectedItem as KindItem)?.Kind;
        ResultNotificationsEnabled = NotifCheck.IsChecked ?? true;
        ResultIsHidden = HiddenCheck.IsChecked ?? false;
        DialogResult = true;
        Close();
    }
}
