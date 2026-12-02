using System.Net.Http;
using System.Net.Http.Headers;
using System.Reflection;
using System.Text.Json;

namespace PeripheralHub.App.Services;

public sealed record UpdateCheckResult(
    bool Success,
    bool HasUpdate,
    string CurrentVersion,
    string? LatestVersion,
    string? ReleaseUrl,
    string? ErrorMessage);

/// <summary>
/// Checks the public GitHub Releases API (CAZRALO/PeripheralHub) for newer official releases.
/// </summary>
internal static class UpdateCheckService
{
    private const string LatestReleaseApiUrl = "https://api.github.com/repos/CAZRALO/PeripheralHub/releases/latest";

    private static readonly HttpClient Http = CreateHttpClient();

    private static HttpClient CreateHttpClient()
    {
        var client = new HttpClient { Timeout = TimeSpan.FromSeconds(6) };
        client.DefaultRequestHeaders.UserAgent.Add(new ProductInfoHeaderValue("PeripheralHub", GetCurrentVersionString()));
        client.DefaultRequestHeaders.Accept.Add(new MediaTypeWithQualityHeaderValue("application/vnd.github+json"));
        return client;
    }

    public static string GetCurrentVersionString()
    {
        var ver = Assembly.GetExecutingAssembly().GetName().Version;
        return ver is null ? "1.0.1" : $"{ver.Major}.{ver.Minor}.{Math.Max(0, ver.Build)}";
    }

    public static async Task<UpdateCheckResult> CheckLatestAsync(CancellationToken cancellationToken = default)
    {
        string current = GetCurrentVersionString();
        try
        {
            using var resp = await Http.GetAsync(LatestReleaseApiUrl, cancellationToken).ConfigureAwait(false);
            if (!resp.IsSuccessStatusCode)
            {
                return new UpdateCheckResult(false, false, current, null, null, $"HTTP {(int)resp.StatusCode}");
            }

            await using var stream = await resp.Content.ReadAsStreamAsync(cancellationToken).ConfigureAwait(false);
            using var doc = await JsonDocument.ParseAsync(stream, cancellationToken: cancellationToken).ConfigureAwait(false);

            string? tag = doc.RootElement.TryGetProperty("tag_name", out var tagEl) ? tagEl.GetString() : null;
            string? htmlUrl = doc.RootElement.TryGetProperty("html_url", out var urlEl) ? urlEl.GetString() : null;

            string? latestClean = tag?.Trim().TrimStart('v', 'V');
            bool hasUpdate = !string.IsNullOrWhiteSpace(latestClean) &&
                             Version.TryParse(latestClean, out var latestVer) &&
                             Version.TryParse(current, out var currentVer) &&
                             latestVer > currentVer;

            return new UpdateCheckResult(true, hasUpdate, current, tag ?? latestClean, htmlUrl, null);
        }
        catch (Exception ex)
        {
            return new UpdateCheckResult(false, false, current, null, null, ex.Message);
        }
    }
}
