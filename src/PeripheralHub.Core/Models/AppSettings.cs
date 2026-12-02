namespace PeripheralHub.Core.Models;

public sealed class AppSettings
{
    public AppThemePreference Theme { get; set; } = AppThemePreference.System;
    public BackdropPreference Backdrop { get; set; } = BackdropPreference.Auto;
    public string Language { get; set; } = "auto"; // "auto", "vi", "en"

    public TrayIconStyle TrayIconStyle { get; set; } = TrayIconStyle.NumericPercent;
    public TrayTargetMode TrayTargetMode { get; set; } = TrayTargetMode.LowestBattery;
    public TrayContrastMode TrayContrastMode { get; set; } = TrayContrastMode.Auto;
    public string? PinnedDeviceId { get; set; }

    public TaskbarClickAction TaskbarClickAction { get; set; } = TaskbarClickAction.ToggleFlyout;
    public bool ShowTaskbarProgressOverlay { get; set; } = true;
    public FlyoutAnchorPreference FlyoutAnchorPreference { get; set; } = FlyoutAnchorPreference.AutoSmart;

    public bool LaunchAtStartup { get; set; } = false;
    public bool StartMinimized { get; set; } = true;
    public int PollIntervalSeconds { get; set; } = 45;
    public bool Enable24GHzHidScan { get; set; } = true;
    public bool EnableBleGattProbe { get; set; } = true;
    public bool EnableDemoMode { get; set; } = false;

    public int LowBatteryThreshold { get; set; } = 20;
    public int CriticalBatteryThreshold { get; set; } = 10;
    public int SnoozeMinutes { get; set; } = 30;
    public bool NotifyOnFullCharge { get; set; } = false;
    public bool RespectQuietHours { get; set; } = true;

    public bool WidgetEnabled { get; set; } = false;
    public bool WidgetLocked { get; set; } = false;
    public WidgetOrientation WidgetOrientation { get; set; } = WidgetOrientation.Horizontal;
    public double WidgetOpacity { get; set; } = 0.88;
    public double? WidgetLeft { get; set; }
    public double? WidgetTop { get; set; }
    public bool WidgetShowOnlyLowBattery { get; set; } = false;

    public bool OverlayEnabled { get; set; } = true;
    // Default Ctrl + Alt + B (MOD_CONTROL=2 | MOD_ALT=1 => 3, VK_B=0x42)
    public uint OverlayHotkeyModifiers { get; set; } = 0x0003;
    public uint OverlayHotkeyVirtualKey { get; set; } = 0x42;
    public int OverlayDurationSeconds { get; set; } = 4;
    public OverlayCorner OverlayCorner { get; set; } = OverlayCorner.TopRight;

    // Taskbar Battery Bar ("Gắn vào Taskbar")
    public bool TaskbarBarEnabled { get; set; } = true;
    public TaskbarBarPlacementMode TaskbarBarPlacementMode { get; set; } = TaskbarBarPlacementMode.OnTaskbar;
    public bool TaskbarBarAutoSnap { get; set; } = true;
    public bool TaskbarBarTransparentBg { get; set; } = true;
    public bool TaskbarBarShowDeviceName { get; set; } = true;
    public bool TaskbarBarShowMiniBar { get; set; } = true;
    public bool TaskbarBarShowConnectedWithoutBattery { get; set; } = true;
    public TaskbarBarDisplayMode TaskbarBarDisplayMode { get; set; } = TaskbarBarDisplayMode.CompactNameAndPercent;
    public bool TaskbarBarHideNoBatteryWhenBatteryPresent { get; set; } = true;
    public int TaskbarBarOffsetX { get; set; } = 0;
    public int TaskbarBarMaxDevices { get; set; } = 3;
    public double? TaskbarBarCustomLeft { get; set; }
    public double? TaskbarBarCustomTop { get; set; }
}
