using System.Globalization;
using System.Windows;
using System.Windows.Data;
using System.Windows.Media;
using PeripheralHub.Core.Models;

namespace PeripheralHub.App.Converters;

internal static class DeviceGlyphHelper
{
    public static string GetGlyph(DeviceKind kind) => kind switch
    {
        DeviceKind.Mouse => "\uE962",
        DeviceKind.Keyboard => "\uE765",
        DeviceKind.Headset => "\uE7F6",
        DeviceKind.Earbuds => "\uED37",
        DeviceKind.Gamepad => "\uE7FC",
        DeviceKind.Stylus => "\uEDC6",
        DeviceKind.Speaker => "\uE7F5",
        DeviceKind.Phone => "\uE8EA",
        _ => "\uE702"
    };

    public static Brush GetBatteryBrush(int? percent, ChargingState state, int lowThreshold = 20, int criticalThreshold = 10)
    {
        var app = Application.Current;
        if (!percent.HasValue)
            return app?.TryFindResource("BatteryOfflineBrush") as Brush ?? Brushes.Gray;

        if (state is ChargingState.Charging or ChargingState.Full)
            return app?.TryFindResource("BatteryChargingBrush") as Brush ?? Brushes.DodgerBlue;

        if (percent.Value <= criticalThreshold)
            return app?.TryFindResource("BatteryCriticalBrush") as Brush ?? Brushes.Red;

        if (percent.Value <= lowThreshold)
            return app?.TryFindResource("BatteryWarningBrush") as Brush ?? Brushes.Orange;

        return app?.TryFindResource("BatteryGoodBrush") as Brush ?? Brushes.LimeGreen;
    }

    public static string FormatRemaining(TimeSpan? ts, bool vietnamese)
    {
        if (ts is null) return string.Empty;
        int totalMin = Math.Max(1, (int)Math.Round(ts.Value.TotalMinutes));
        int h = totalMin / 60;
        int m = totalMin % 60;

        if (vietnamese)
        {
            if (h >= 24) return $"~{h / 24} ngày {h % 24} giờ";
            if (h > 0) return m > 0 ? $"~{h} giờ {m} phút" : $"~{h} giờ";
            return $"~{m} phút";
        }
        else
        {
            if (h >= 24) return $"~{h / 24}d {h % 24}h";
            if (h > 0) return m > 0 ? $"~{h}h {m}m" : $"~{h}h";
            return $"~{m}m";
        }
    }
}

public sealed class BoolToVisibilityConverter : IValueConverter
{
    public object Convert(object value, Type targetType, object parameter, CultureInfo culture)
    {
        bool flag = value is bool b && b;
        if (parameter is string s && s.Equals("Invert", StringComparison.OrdinalIgnoreCase))
            flag = !flag;
        return flag ? Visibility.Visible : Visibility.Collapsed;
    }

    public object ConvertBack(object value, Type targetType, object parameter, CultureInfo culture)
        => value is Visibility v && v == Visibility.Visible;
}
