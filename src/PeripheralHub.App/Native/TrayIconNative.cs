using System.Runtime.InteropServices;
using System.Windows.Interop;

namespace PeripheralHub.App.Native;

/// <summary>
/// Dedicated Win32 message-only / hidden window hosting the System Tray icon,
/// TaskbarCreated recovery (Explorer / Seelen UI / Windhawk restarts), WM_DEVICECHANGE
/// USB/BT hotplug detection, WM_SETTINGCHANGE theme sync, and global hotkey registration.
/// </summary>
internal sealed class TrayIconNative : IDisposable
{
    public const uint IconId = 1001;
    private const int WM_USER = 0x0400;
    private const int WM_TRAYICON = WM_USER + 42;
    private const int WM_LBUTTONUP = 0x0202;
    private const int WM_LBUTTONDBLCLK = 0x0203;
    private const int WM_RBUTTONUP = 0x0205;
    private const int WM_CONTEXTMENU = 0x007B;
    private const int NIN_SELECT = 0x0400;
    private const int NIN_KEYSELECT = 0x0401;

    private const int WM_HOTKEY = 0x0312;
    private const int WM_SETTINGCHANGE = 0x001A;
    private const int WM_DWMCOLORIZATIONCOLORCHANGED = 0x0320;
    private const int WM_DEVICECHANGE = 0x0219;
    private const int DBT_DEVNODES_CHANGED = 0x0007;

    private const uint NIM_ADD = 0x00000000;
    private const uint NIM_MODIFY = 0x00000001;
    private const uint NIM_DELETE = 0x00000002;
    private const uint NIM_SETVERSION = 0x00000004;

    private const uint NIF_MESSAGE = 0x00000001;
    private const uint NIF_ICON = 0x00000002;
    private const uint NIF_TIP = 0x00000004;
    private const uint NIF_INFO = 0x00000010;
    private const uint NOTIFYICON_VERSION_4 = 4;

    private const int HOTKEY_ID_OVERLAY = 9001;

    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    private struct NOTIFYICONDATA
    {
        public uint cbSize;
        public IntPtr hWnd;
        public uint uID;
        public uint uFlags;
        public uint uCallbackMessage;
        public IntPtr hIcon;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 128)]
        public string szTip;
        public uint dwState;
        public uint dwStateMask;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 256)]
        public string szInfo;
        public uint uTimeoutOrVersion;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 64)]
        public string szInfoTitle;
        public uint dwInfoFlags;
        public Guid guidItem;
        public IntPtr hBalloonIcon;
    }

    [DllImport("shell32.dll", CharSet = CharSet.Unicode)]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool Shell_NotifyIconW(uint dwMessage, ref NOTIFYICONDATA lpData);

    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    private static extern uint RegisterWindowMessageW(string lpString);

    [DllImport("user32.dll", SetLastError = true)]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool RegisterHotKey(IntPtr hWnd, int id, uint fsModifiers, uint vk);

    [DllImport("user32.dll", SetLastError = true)]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool UnregisterHotKey(IntPtr hWnd, int id);

    private readonly HwndSource _hwndSource;
    private readonly uint _taskbarCreatedMsg;
    private IntPtr _currentIcon;
    private string _currentTip = "Peripheral Battery & Device Hub";
    private bool _added;
    private bool _disposed;

    public event Action? LeftClicked;
    public event Action? DoubleClicked;
    public event Action? RightClicked;
    public event Action? ThemeOrShellChanged;
    public event Action? DeviceTopologyChanged;
    public event Action? OverlayHotkeyPressed;

    public IntPtr Handle => _hwndSource.Handle;

    public TrayIconNative()
    {
        var parameters = new HwndSourceParameters("PeripheralHubTraySink")
        {
            Width = 0,
            Height = 0,
            WindowStyle = 0,
            ExtendedWindowStyle = 0
        };
        _hwndSource = new HwndSource(parameters);
        _hwndSource.AddHook(WndProc);
        _taskbarCreatedMsg = RegisterWindowMessageW("TaskbarCreated");
    }

    public void SetIcon(IntPtr hIcon, string tooltip)
    {
        _currentIcon = hIcon;
        _currentTip = tooltip.Length > 127 ? tooltip[..127] : tooltip;
        RegisterOrUpdateIcon();
    }

    public void RegisterOrUpdateIcon()
    {
        if (_disposed || _currentIcon == IntPtr.Zero) return;

        var data = new NOTIFYICONDATA
        {
            cbSize = (uint)Marshal.SizeOf<NOTIFYICONDATA>(),
            hWnd = _hwndSource.Handle,
            uID = IconId,
            uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP,
            uCallbackMessage = WM_TRAYICON,
            hIcon = _currentIcon,
            szTip = _currentTip,
            szInfo = string.Empty,
            szInfoTitle = string.Empty
        };

        if (!_added)
        {
            // Retry briefly if Explorer / Seelen UI / Windhawk is restarting
            for (int attempt = 0; attempt < 3; attempt++)
            {
                if (Shell_NotifyIconW(NIM_ADD, ref data))
                {
                    _added = true;
                    data.uTimeoutOrVersion = NOTIFYICON_VERSION_4;
                    Shell_NotifyIconW(NIM_SETVERSION, ref data);
                    return;
                }
                Thread.Sleep(150);
            }
        }
        else
        {
            if (!Shell_NotifyIconW(NIM_MODIFY, ref data))
            {
                _added = false;
                if (Shell_NotifyIconW(NIM_ADD, ref data))
                {
                    _added = true;
                    data.uTimeoutOrVersion = NOTIFYICON_VERSION_4;
                    Shell_NotifyIconW(NIM_SETVERSION, ref data);
                }
            }
        }
    }

    public void ShowBalloonFallback(string title, string body, bool warning)
    {
        if (_disposed || !_added) return;
        var data = new NOTIFYICONDATA
        {
            cbSize = (uint)Marshal.SizeOf<NOTIFYICONDATA>(),
            hWnd = _hwndSource.Handle,
            uID = IconId,
            uFlags = NIF_INFO,
            szTip = _currentTip,
            szInfoTitle = title.Length > 63 ? title[..63] : title,
            szInfo = body.Length > 255 ? body[..255] : body,
            dwInfoFlags = warning ? 2u : 1u
        };
        Shell_NotifyIconW(NIM_MODIFY, ref data);
    }

    public bool SetOverlayHotkey(bool enabled, uint modifiers, uint virtualKey)
    {
        UnregisterHotKey(_hwndSource.Handle, HOTKEY_ID_OVERLAY);
        if (!enabled || virtualKey == 0) return true;
        return RegisterHotKey(_hwndSource.Handle, HOTKEY_ID_OVERLAY, modifiers | 0x4000 /* MOD_NOREPEAT */, virtualKey);
    }

    private IntPtr WndProc(IntPtr hwnd, int msg, IntPtr wParam, IntPtr lParam, ref bool handled)
    {
        if (msg == _taskbarCreatedMsg && _taskbarCreatedMsg != 0)
        {
            _added = false;
            RegisterOrUpdateIcon();
            handled = true;
            return IntPtr.Zero;
        }

        switch (msg)
        {
            case WM_TRAYICON:
            {
                int eventCode = (int)(lParam.ToInt64() & 0xFFFF);
                switch (eventCode)
                {
                    case WM_LBUTTONUP:
                    case NIN_SELECT:
                    case NIN_KEYSELECT:
                        LeftClicked?.Invoke();
                        break;
                    case WM_LBUTTONDBLCLK:
                        DoubleClicked?.Invoke();
                        break;
                    case WM_RBUTTONUP:
                    case WM_CONTEXTMENU:
                        RightClicked?.Invoke();
                        break;
                }
                handled = true;
                break;
            }
            case WM_HOTKEY:
                if (wParam.ToInt32() == HOTKEY_ID_OVERLAY)
                {
                    OverlayHotkeyPressed?.Invoke();
                    handled = true;
                }
                break;
            case WM_SETTINGCHANGE:
            case WM_DWMCOLORIZATIONCOLORCHANGED:
                ThemeOrShellChanged?.Invoke();
                break;
            case WM_DEVICECHANGE:
                if (wParam.ToInt32() == DBT_DEVNODES_CHANGED)
                {
                    DeviceTopologyChanged?.Invoke();
                }
                break;
        }

        return IntPtr.Zero;
    }

    public void Dispose()
    {
        if (_disposed) return;
        _disposed = true;

        UnregisterHotKey(_hwndSource.Handle, HOTKEY_ID_OVERLAY);
        if (_added)
        {
            var data = new NOTIFYICONDATA
            {
                cbSize = (uint)Marshal.SizeOf<NOTIFYICONDATA>(),
                hWnd = _hwndSource.Handle,
                uID = IconId,
                szTip = string.Empty,
                szInfo = string.Empty,
                szInfoTitle = string.Empty
            };
            Shell_NotifyIconW(NIM_DELETE, ref data);
            _added = false;
        }

        _hwndSource.RemoveHook(WndProc);
        _hwndSource.Dispose();
    }
}
