using System.Windows;
using System.Windows.Media;
using Microsoft.Win32;
using PeripheralHub.App.Native;
using PeripheralHub.Core.Models;
using Windows.UI.ViewManagement;

namespace PeripheralHub.App.Services;

/// <summary>
/// Synchronizes Light/Dark mode, Taskbar Light/Dark contrast, Windows Accent Color,
/// WPF .NET 10 ThemeMode, and DWM Acrylic/Mica backdrops in real time with Windows 11.
/// </summary>
internal sealed class WindowsThemeService
{
    private const string PersonalizeKey = @"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";

    private readonly UISettings _uiSettings = new();
    private ResourceDictionary? _currentThemeDict;

    public bool IsAppDarkMode { get; private set; }
    public bool IsSystemTrayLight { get; private set; }
    public Color AccentColor { get; private set; } = Color.FromRgb(0, 103, 192);

    public event Action? ThemeChanged;

    public WindowsThemeService()
    {
        _uiSettings.ColorValuesChanged += (_, _) =>
        {
            Application.Current?.Dispatcher.BeginInvoke(() => RefreshTheme(AppThemePreference.System, notify: true));
        };
    }

    public void ApplyTheme(AppThemePreference preference, BackdropPreference backdrop)
    {
        RefreshTheme(preference, notify: false);
        ApplyBackdropToOpenWindows(backdrop);
        ThemeChanged?.Invoke();
    }

    public void OnSystemSettingsChanged(AppThemePreference preference, BackdropPreference backdrop)
    {
        RefreshTheme(preference, notify: true);
        ApplyBackdropToOpenWindows(backdrop);
    }

    private void RefreshTheme(AppThemePreference preference, bool notify)
    {
        bool systemAppsLight = ReadPersonalizeBool("AppsUseLightTheme", defaultVal: true);
        IsSystemTrayLight = ReadPersonalizeBool("SystemUsesLightTheme", defaultVal: false);

        IsAppDarkMode = preference switch
        {
            AppThemePreference.Dark => true,
            AppThemePreference.Light => false,
            _ => !systemAppsLight
        };

        try
        {
            var winRtAccent = _uiSettings.GetColorValue(UIColorType.Accent);
            AccentColor = Color.FromArgb(winRtAccent.A, winRtAccent.R, winRtAccent.G, winRtAccent.B);
        }
        catch
        {
            AccentColor = IsAppDarkMode ? Color.FromRgb(96, 205, 255) : Color.FromRgb(0, 103, 192);
        }

        var app = Application.Current;
        if (app is null) return;

        // Native .NET 10 WPF Fluent ThemeMode
        app.ThemeMode = preference switch
        {
            AppThemePreference.Light => ThemeMode.Light,
            AppThemePreference.Dark => ThemeMode.Dark,
            _ => ThemeMode.System
        };

        string themeUri = IsAppDarkMode
            ? "pack://application:,,,/Themes/FluentDark.xaml"
            : "pack://application:,,,/Themes/FluentLight.xaml";

        var newDict = new ResourceDictionary { Source = new Uri(themeUri, UriKind.Absolute) };
        var merged = app.Resources.MergedDictionaries;
        for (int i = merged.Count - 1; i >= 0; i--)
        {
            string? src = merged[i].Source?.OriginalString;
            if (merged[i] == _currentThemeDict ||
                (src is not null && (src.EndsWith("FluentLight.xaml", StringComparison.OrdinalIgnoreCase) ||
                                     src.EndsWith("FluentDark.xaml", StringComparison.OrdinalIgnoreCase))))
            {
                merged.RemoveAt(i);
            }
        }
        merged.Add(newDict);
        _currentThemeDict = newDict;

        // Update dynamic Accent Brush & contrasting foreground
        var accentBrush = new SolidColorBrush(AccentColor);
        accentBrush.Freeze();
        app.Resources["AppAccentBrush"] = accentBrush;

        double luma = (0.299 * AccentColor.R + 0.587 * AccentColor.G + 0.114 * AccentColor.B) / 255.0;
        var onAccent = new SolidColorBrush(luma > 0.62 ? Colors.Black : Colors.White);
        onAccent.Freeze();
        app.Resources["AppAccentTextOnBrush"] = onAccent;

        if (notify)
            ThemeChanged?.Invoke();
    }

    public void ApplyBackdropToOpenWindows(BackdropPreference backdrop)
    {
        var app = Application.Current;
        if (app is null) return;

        foreach (Window win in app.Windows)
        {
            if (win.AllowsTransparency) continue;
            bool isFlyout = win.GetType().Name.Contains("Flyout", StringComparison.OrdinalIgnoreCase);
            DwmHelper.ApplyFluentBackdrop(win, IsAppDarkMode, backdrop, isFlyout);
        }
    }

    private static bool ReadPersonalizeBool(string valueName, bool defaultVal)
    {
        try
        {
            using var key = Registry.CurrentUser.OpenSubKey(PersonalizeKey, writable: false);
            if (key?.GetValue(valueName) is int i)
                return i != 0;
        }
        catch { }
        return defaultVal;
    }
}
