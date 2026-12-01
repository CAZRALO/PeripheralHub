using System.Runtime.InteropServices;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Media;
using System.Windows.Threading;
using PeripheralHub.App.Converters;
using PeripheralHub.App.Native;
using PeripheralHub.App.Services;
using PeripheralHub.Core.Models;

namespace PeripheralHub.App.Views;

/// <summary>
/// Ultra-slim live battery pill docked directly on the Windows 11 Taskbar (or above its inner edge,
/// or freely dragged onto Seelen UI FancyToolbar / Windhawk custom bars) with active Z-order enforcement.
/// </summary>
public partial class TaskbarBatteryBarWindow : Window
{
    private const uint EVENT_SYSTEM_FOREGROUND = 0x0003;
    private const uint WINEVENT_OUTOFCONTEXT = 0x0000;

    private delegate void WinEventDelegate(
        IntPtr hWinEventHook, uint eventType, IntPtr hwnd, int idObject, int idChild, uint dwEventThread, uint dwmsEventTime);

    [DllImport("user32.dll")]
    private static extern IntPtr SetWinEventHook(
        uint eventMin, uint eventMax, IntPtr hmodWinEventProc, WinEventDelegate lpfnWinEventProc,
        uint idProcess, uint idThread, uint dwFlags);

    [DllImport("user32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool UnhookWinEvent(IntPtr hWinEventHook);

    private readonly DeviceMonitorCoordinator _coordinator;
    private readonly Action _toggleFlyoutAction;
    private readonly Action _openHubAction;
    private readonly DispatcherTimer _watchdogTimer;
    private readonly WinEventDelegate _winEventDelegate;
    private IntPtr _fgHook;

    private Point _dragStartScreen;
    private bool _didDrag;
    private bool _isHovered;
    private bool _isFlashing;

    public string LastPlacementSummary { get; private set; } = string.Empty;

    internal TaskbarBatteryBarWindow(
        DeviceMonitorCoordinator coordinator,
        Action toggleFlyoutAction,
        Action openHubAction)
    {
        _coordinator = coordinator;
        _toggleFlyoutAction = toggleFlyoutAction;
        _openHubAction = openHubAction;

        InitializeComponent();

        // Keep delegate alive on instance field so GC never collects callback passed to Win32
        _winEventDelegate = OnForegroundChanged;

        SourceInitialized += (_, _) =>
        {
            DwmHelper.SetToolWindow(this, noActivate: true, clickThrough: false);
            DwmHelper.ForceTopmostOverTaskbar(this, force: true);
            if (_fgHook == IntPtr.Zero)
            {
                _fgHook = SetWinEventHook(
                    EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND,
                    IntPtr.Zero, _winEventDelegate, 0, 0, WINEVENT_OUTOFCONTEXT);
            }
        };

        Loaded += (_, _) =>
        {
            Rebuild();
            UpdatePosition();
            DwmHelper.ForceTopmostOverTaskbar(this, force: true);
        };

        Closed += (_, _) =>
        {
            _watchdogTimer.Stop();
            if (_fgHook != IntPtr.Zero)
            {
                UnhookWinEvent(_fgHook);
                _fgHook = IntPtr.Zero;
            }
        };

        _coordinator.DevicesUpdated += () =>
        {
            if (IsVisible) Rebuild();
        };
        _coordinator.SettingsChanged += SyncVisibility;

        _watchdogTimer = new DispatcherTimer { Interval = TimeSpan.FromMilliseconds(380) };
        _watchdogTimer.Tick += (_, _) => OnWatchdogTick();

        SetupContextMenu();
    }

    private void OnForegroundChanged(IntPtr hWinEventHook, uint eventType, IntPtr hwnd, int idObject, int idChild, uint dwEventThread, uint dwmsEventTime)
    {
        if (!_coordinator.Settings.TaskbarBarEnabled) return;
        Dispatcher.BeginInvoke(() =>
        {
            if (!_coordinator.Settings.TaskbarBarEnabled || ShellPositioningService.IsFullscreenForegroundApp())
                return;
            if (!IsVisible) Show();
            DwmHelper.ForceTopmostOverTaskbar(this, force: true);
        });
    }

    public void SyncVisibility()
    {
        if (_coordinator.Settings.TaskbarBarEnabled && !ShellPositioningService.IsFullscreenForegroundApp())
        {
            if (!IsVisible) Show();
            DwmHelper.SetToolWindow(this, noActivate: true, clickThrough: false);
            Rebuild();
            UpdatePosition();
            DwmHelper.ForceTopmostOverTaskbar(this, force: true);
            if (!_watchdogTimer.IsEnabled) _watchdogTimer.Start();
        }
        else
        {
            if (!_coordinator.Settings.TaskbarBarEnabled)
                _watchdogTimer.Stop();
            else if (!_watchdogTimer.IsEnabled)
                _watchdogTimer.Start();

            if (IsVisible) Hide();
        }
    }

    public void FlashLocate()
    {
        _coordinator.UpdateSettings(s => s.TaskbarBarEnabled = true);
        if (!IsVisible) Show();
        Rebuild();
        UpdatePosition();
        DwmHelper.ForceTopmostOverTaskbar(this, force: true);

        _isFlashing = true;
        BarBorder.BorderThickness = new Thickness(2);
        BarBorder.SetResourceReference(Border.BorderBrushProperty, "AppAccentBrush");

        var timer = new DispatcherTimer { Interval = TimeSpan.FromMilliseconds(1600) };
        timer.Tick += (_, _) =>
        {
            timer.Stop();
            _isFlashing = false;
            BarBorder.BorderThickness = new Thickness(1);
            ApplyBarSurfaceStyle();
        };
        timer.Start();
    }

    private void OnWatchdogTick()
    {
        if (!_coordinator.Settings.TaskbarBarEnabled)
        {
            _watchdogTimer.Stop();
            if (IsVisible) Hide();
            return;
        }

        if (ShellPositioningService.IsFullscreenForegroundApp())
        {
            if (IsVisible) Hide();
            return;
        }

        if (!IsVisible)
        {
            Show();
            DwmHelper.SetToolWindow(this, noActivate: true, clickThrough: false);
            Rebuild();
        }

        if (_coordinator.Settings.TaskbarBarPlacementMode != TaskbarBarPlacementMode.FreeDrag)
        {
            UpdatePosition();
        }

        DwmHelper.ForceTopmostOverTaskbar(this, force: false);
    }

    private void UpdatePosition()
    {
        UpdateLayout();
        Measure(new Size(640, Height));
        double w = Math.Max(82, ActualWidth > 10 ? ActualWidth : DesiredSize.Width);

        var s = _coordinator.Settings;
        var mode = ResolvePlacementMode(s);
        var info = ShellPositioningService.GetTaskbarBarPlacementInfo(
            w,
            Height,
            mode,
            s.TaskbarBarOffsetX,
            s.TaskbarBarCustomLeft,
            s.TaskbarBarCustomTop);

        if (Math.Abs(Left - info.TopLeft.X) > 1.0) Left = info.TopLeft.X;
        if (Math.Abs(Top - info.TopLeft.Y) > 1.0) Top = info.TopLeft.Y;

        LastPlacementSummary = $"Mode={mode} · Pos=({info.TopLeft.X:F0},{info.TopLeft.Y:F0}) · ShellTray={(info.ShellTrayVisible ? "Visible" : "Hidden/Custom")}";
    }

    private static TaskbarBarPlacementMode ResolvePlacementMode(AppSettings s)
    {
        if (!s.TaskbarBarAutoSnap && s.TaskbarBarPlacementMode == TaskbarBarPlacementMode.OnTaskbar)
            return TaskbarBarPlacementMode.FreeDrag;
        return s.TaskbarBarPlacementMode;
    }

    private void ApplyBarSurfaceStyle()
    {
        if (_isFlashing) return;
        var s = _coordinator.Settings;
        bool darkText = s.TrayContrastMode switch
        {
            TrayContrastMode.DarkText => true,
            TrayContrastMode.LightText => false,
            _ => _coordinator.ThemeService.IsSystemTrayLight
        };

        if (s.TaskbarBarTransparentBg)
        {
            byte bgAlpha = _isHovered ? (byte)(darkText ? 48 : 72) : (byte)(darkText ? 34 : 52);
            byte borderAlpha = _isHovered ? (byte)96 : (byte)58;
            BarBorder.Background = new SolidColorBrush(darkText
                ? Color.FromArgb(bgAlpha, 255, 255, 255)
                : Color.FromArgb(bgAlpha, 44, 44, 48));
            BarBorder.BorderBrush = new SolidColorBrush(darkText
                ? Color.FromArgb(borderAlpha, 0, 0, 0)
                : Color.FromArgb(borderAlpha, 255, 255, 255));
        }
        else
        {
            BarBorder.SetResourceReference(Border.BackgroundProperty, "WidgetSurfaceBrush");
            BarBorder.SetResourceReference(Border.BorderBrushProperty, "CardBorderBrush");
        }
    }

    private void Rebuild()
    {
        var s = _coordinator.Settings;
        bool vi = _coordinator.LocalizationService.IsVietnamese;

        bool darkText = s.TrayContrastMode switch
        {
            TrayContrastMode.DarkText => true,
            TrayContrastMode.LightText => false,
            _ => _coordinator.ThemeService.IsSystemTrayLight
        };

        Brush textBrush = new SolidColorBrush(darkText ? Color.FromRgb(20, 20, 24) : Colors.White);
        Brush subtleBrush = new SolidColorBrush(darkText ? Color.FromArgb(205, 20, 20, 24) : Color.FromArgb(225, 255, 255, 255));

        ApplyBarSurfaceStyle();
        ItemsHost.Children.Clear();

        var active = _coordinator.Devices
            .Where(d => d.IsConnected && !d.IsHidden && d.BatteryPercent.HasValue)
            .Take(Math.Clamp(s.TaskbarBarMaxDevices, 1, 5))
            .ToList();

        if (active.Count == 0)
        {
            int onlineCount = _coordinator.Devices.Count(d => d.IsConnected && !d.IsHidden);
            ItemsHost.Children.Add(new TextBlock
            {
                Text = "\uE83F",
                FontFamily = (FontFamily)FindResource("FluentIconFont"),
                FontSize = 14,
                Foreground = textBrush,
                VerticalAlignment = VerticalAlignment.Center,
                Margin = new Thickness(0, 0, 5, 0)
            });
            ItemsHost.Children.Add(new TextBlock
            {
                Text = onlineCount > 0 ? $"{onlineCount} BT" : "Hub",
                FontSize = 12.5,
                FontWeight = FontWeights.SemiBold,
                Foreground = subtleBrush,
                VerticalAlignment = VerticalAlignment.Center
            });
            BarBorder.ToolTip = vi
                ? "Peripheral Hub — Bấm để xem thiết bị ngoại vi"
                : "Peripheral Hub — Click to open quick flyout";
            UpdatePosition();
            return;
        }

        var tipParts = new List<string>();
        for (int i = 0; i < active.Count; i++)
        {
            var dev = active[i];
            int low = dev.CustomLowThreshold ?? s.LowBatteryThreshold;
            int crit = dev.CustomCriticalThreshold ?? s.CriticalBatteryThreshold;

            var item = new StackPanel
            {
                Orientation = Orientation.Horizontal,
                Margin = new Thickness(i == 0 ? 0 : 10, 0, 0, 0),
                VerticalAlignment = VerticalAlignment.Center
            };

            item.Children.Add(new TextBlock
            {
                Text = DeviceGlyphHelper.GetGlyph(dev.EffectiveKind),
                FontFamily = (FontFamily)FindResource("FluentIconFont"),
                FontSize = 13.5,
                Foreground = textBrush,
                VerticalAlignment = VerticalAlignment.Center,
                Margin = new Thickness(0, 0, 4, 0)
            });

            item.Children.Add(new TextBlock
            {
                Text = $"{dev.BatteryPercent}%{(dev.ChargingState == ChargingState.Charging ? "⚡" : "")}",
                FontSize = 12.5,
                FontWeight = FontWeights.Bold,
                Foreground = DeviceGlyphHelper.GetBatteryBrush(dev.BatteryPercent, dev.ChargingState, low, crit),
                VerticalAlignment = VerticalAlignment.Center
            });

            ItemsHost.Children.Add(item);
            tipParts.Add($"{dev.DisplayName}: {dev.BatteryPercent}%");
        }

        BarBorder.ToolTip = string.Join(" · ", tipParts);
        UpdatePosition();
    }

    private void SetupContextMenu()
    {
        var menu = new ContextMenu();

        var flyoutItem = new MenuItem { Header = "Open Quick Flyout" };
        flyoutItem.Click += (_, _) => _toggleFlyoutAction();
        menu.Items.Add(flyoutItem);

        var hubItem = new MenuItem { Header = "Open Device Hub" };
        hubItem.Click += (_, _) => _openHubAction();
        menu.Items.Add(hubItem);

        menu.Items.Add(new Separator());

        var onBar = new MenuItem { Header = "Mode: On Taskbar" };
        onBar.Click += (_, _) => _coordinator.UpdateSettings(s =>
        {
            s.TaskbarBarPlacementMode = TaskbarBarPlacementMode.OnTaskbar;
            s.TaskbarBarAutoSnap = true;
        });
        menu.Items.Add(onBar);

        var edgeBar = new MenuItem { Header = "Mode: Above Taskbar Edge" };
        edgeBar.Click += (_, _) => _coordinator.UpdateSettings(s =>
        {
            s.TaskbarBarPlacementMode = TaskbarBarPlacementMode.AboveTaskbarEdge;
            s.TaskbarBarAutoSnap = true;
        });
        menu.Items.Add(edgeBar);

        var freeDrag = new MenuItem { Header = "Mode: Free Drag (Seelen UI / Windhawk)" };
        freeDrag.Click += (_, _) => _coordinator.UpdateSettings(s =>
        {
            s.TaskbarBarPlacementMode = TaskbarBarPlacementMode.FreeDrag;
            s.TaskbarBarAutoSnap = false;
        });
        menu.Items.Add(freeDrag);

        menu.Items.Add(new Separator());

        var bgItem = new MenuItem { Header = "Toggle Transparent Background" };
        bgItem.Click += (_, _) => _coordinator.UpdateSettings(s => s.TaskbarBarTransparentBg = !s.TaskbarBarTransparentBg);
        menu.Items.Add(bgItem);

        var hideItem = new MenuItem { Header = "Hide from Taskbar" };
        hideItem.Click += (_, _) => _coordinator.UpdateSettings(s => s.TaskbarBarEnabled = false);
        menu.Items.Add(hideItem);

        BarBorder.ContextMenu = menu;
    }

    private void OnMouseEnter(object sender, MouseEventArgs e)
    {
        _isHovered = true;
        ApplyBarSurfaceStyle();
    }

    private void OnMouseLeave(object sender, MouseEventArgs e)
    {
        _isHovered = false;
        ApplyBarSurfaceStyle();
    }

    private void OnMouseLeftDown(object sender, MouseButtonEventArgs e)
    {
        _didDrag = false;
        _dragStartScreen = PointToScreen(e.GetPosition(this));

        if (ResolvePlacementMode(_coordinator.Settings) == TaskbarBarPlacementMode.FreeDrag)
        {
            try
            {
                DragMove();
                Point nowScreen = PointToScreen(new Point(0, 0));
                if (Math.Abs(nowScreen.X - _dragStartScreen.X) > 4 || Math.Abs(nowScreen.Y - _dragStartScreen.Y) > 4)
                {
                    _didDrag = true;
                    _coordinator.UpdateSettings(s =>
                    {
                        s.TaskbarBarCustomLeft = Left;
                        s.TaskbarBarCustomTop = Top;
                    });
                }
            }
            catch { }
        }
    }

    private void OnMouseLeftUp(object sender, MouseButtonEventArgs e)
    {
        if (!_didDrag)
            _toggleFlyoutAction();
    }
}
