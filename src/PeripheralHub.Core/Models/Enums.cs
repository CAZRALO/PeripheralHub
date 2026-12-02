namespace PeripheralHub.Core.Models;

public enum DeviceKind
{
    Generic = 0,
    Mouse = 1,
    Keyboard = 2,
    Headset = 3,
    Earbuds = 4,
    Gamepad = 5,
    Stylus = 6,
    Speaker = 7,
    Phone = 8
}

public enum ConnectionTransport
{
    Unknown = 0,
    BluetoothClassic = 1,
    BluetoothLE = 2,
    Dongle24GHz = 3,
    Wired = 4,
    XboxWireless = 5
}

public enum ChargingState
{
    Unknown = 0,
    Discharging = 1,
    Charging = 2,
    Full = 3
}

public enum AppThemePreference
{
    System = 0,
    Light = 1,
    Dark = 2
}

public enum BackdropPreference
{
    Auto = 0,
    Acrylic = 1,
    Mica = 2,
    Solid = 3
}

public enum TrayIconStyle
{
    NumericPercent = 0,
    BatteryGauge = 1,
    RingGauge = 2
}

public enum TrayTargetMode
{
    LowestBattery = 0,
    PinnedDevice = 1
}

public enum TrayContrastMode
{
    Auto = 0,
    LightText = 1,
    DarkText = 2
}

public enum FlyoutAnchorPreference
{
    AutoSmart = 0,
    BottomRight = 1,
    TopRight = 2,
    BottomLeft = 3,
    TopLeft = 4,
    NearCursor = 5
}

public enum TaskbarClickAction
{
    ToggleFlyout = 0,
    OpenHub = 1
}

public enum EstimateConfidence
{
    None = 0,
    Low = 1,
    Medium = 2,
    High = 3
}

public enum WidgetOrientation
{
    Horizontal = 0,
    Vertical = 1
}

public enum OverlayCorner
{
    TopRight = 0,
    TopLeft = 1,
    BottomRight = 2,
    BottomLeft = 3
}

public enum AlertSeverity
{
    Low = 0,
    Critical = 1,
    Full = 2
}

public enum TaskbarBarPlacementMode
{
    OnTaskbar = 0,
    AboveTaskbarEdge = 1,
    FreeDrag = 2
}

public enum TaskbarBarDisplayMode
{
    CompactNameAndPercent = 0,
    IconAndPercent = 1,
    IconOnlyBar = 2
}
