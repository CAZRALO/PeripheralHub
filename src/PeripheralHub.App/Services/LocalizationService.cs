using System.Globalization;
using System.Windows;

namespace PeripheralHub.App.Services;

internal sealed class LocalizationService
{
    private ResourceDictionary? _currentLangDict;

    public bool IsVietnamese { get; private set; } = true;

    public string GetString(string key, string fallback = "")
    {
        if (Application.Current?.TryFindResource(key) is string val)
            return val;
        return fallback;
    }

    public void ApplyLanguage(string preference)
    {
        bool useVi = preference?.ToLowerInvariant() switch
        {
            "vi" => true,
            "en" => false,
            _ => CultureInfo.CurrentUICulture.TwoLetterISOLanguageName.Equals("vi", StringComparison.OrdinalIgnoreCase)
        };

        IsVietnamese = useVi;
        string uriStr = useVi
            ? "pack://application:,,,/Localization/Strings.vi.xaml"
            : "pack://application:,,,/Localization/Strings.en.xaml";

        var dict = new ResourceDictionary { Source = new Uri(uriStr, UriKind.Absolute) };
        var merged = Application.Current.Resources.MergedDictionaries;

        for (int i = merged.Count - 1; i >= 0; i--)
        {
            string? src = merged[i].Source?.OriginalString;
            if (merged[i] == _currentLangDict ||
                (src is not null && (src.EndsWith("Strings.vi.xaml", StringComparison.OrdinalIgnoreCase) ||
                                     src.EndsWith("Strings.en.xaml", StringComparison.OrdinalIgnoreCase))))
            {
                merged.RemoveAt(i);
            }
        }

        merged.Add(dict);
        _currentLangDict = dict;
    }
}
