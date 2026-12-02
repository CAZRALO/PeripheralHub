using System.Globalization;
using System.Runtime.InteropServices;
using System.Security;
using PeripheralHub.App.Native;
using PeripheralHub.Core.Models;
using Windows.Data.Xml.Dom;
using Windows.UI.Notifications;

namespace PeripheralHub.App.Services;

/// <summary>
/// Sends native Windows 11 Adaptive Toast Notifications with interactive Snooze (30 min) and Mute buttons,
/// respecting Windows Quiet Hours / Focus Assist when enabled.
/// </summary>
internal sealed class NotificationService
{
    private readonly TrayIconNative _trayNative;
    private readonly LocalizationService _loc;

    public event Action<string>? SnoozeRequested;
    public event Action<string>? MuteRequested;
    public event Action? OpenHubRequested;

    [DllImport("shell32.dll")]
    private static extern int SHQueryUserNotificationState(out int pquns);

    public NotificationService(TrayIconNative trayNative, LocalizationService loc)
    {
        _trayNative = trayNative;
        _loc = loc;
    }

    public void SendBatteryAlert(BatteryAlertEvent alert, int snoozeMinutes, bool respectQuietHours)
    {
        if (respectQuietHours && IsQuietHoursActive())
            return;

        bool vi = _loc.IsVietnamese;
        string title = alert.Severity switch
        {
            AlertSeverity.Critical => vi
                ? $"Pin cực yếu: {alert.DeviceName} ({alert.BatteryPercent}%)"
                : $"Critical Battery: {alert.DeviceName} ({alert.BatteryPercent}%)",
            AlertSeverity.Full => vi
                ? $"Đã sạc đầy: {alert.DeviceName} (100%)"
                : $"Fully Charged: {alert.DeviceName} (100%)",
            _ => vi
                ? $"Sắp hết pin: {alert.DeviceName} ({alert.BatteryPercent}%)"
                : $"Low Battery: {alert.DeviceName} ({alert.BatteryPercent}%)"
        };

        string body = alert.Severity == AlertSeverity.Full
            ? (vi ? "Bạn có thể rút cáp sạc để bảo vệ tuổi thọ pin." : "You can unplug the charger to preserve battery health.")
            : (vi ? "Hãy cắm sạc sớm để tránh gián đoạn kết nối khi sử dụng." : "Plug in soon to avoid unexpected disconnection.");

        if (TryShowWinRtToast(alert, title, body, snoozeMinutes, vi))
            return;

        _trayNative.ShowBalloonFallback(title, body, alert.Severity != AlertSeverity.Full);
    }

    public void SendTestNotification(int snoozeMinutes)
    {
        var test = new BatteryAlertEvent(
            "test-device",
            "Logitech G PRO X (Test)",
            15,
            AlertSeverity.Low,
            DeviceKind.Mouse);
        SendBatteryAlert(test, snoozeMinutes, respectQuietHours: false);
    }

    private bool TryShowWinRtToast(BatteryAlertEvent alert, string title, string body, int snoozeMinutes, bool vi)
    {
        try
        {
            string snoozeText = vi ? $"Nhắc lại sau {snoozeMinutes} phút" : $"Remind in {snoozeMinutes} min";
            string muteText = vi ? "Tắt báo thiết bị này" : "Mute this device";
            string escTitle = SecurityElement.Escape(title) ?? title;
            string escBody = SecurityElement.Escape(body) ?? body;
            string escId = Uri.EscapeDataString(alert.DeviceId);
            int clampedPct = Math.Clamp(alert.BatteryPercent, 0, 100);
            string progressVal = (clampedPct / 100.0).ToString("0.00", CultureInfo.InvariantCulture);
            string progressStatus = alert.Severity switch
            {
                AlertSeverity.Critical => vi ? "Mức pin cực yếu" : "Critical level",
                AlertSeverity.Full => vi ? "Đã sạc đầy" : "Fully charged",
                _ => vi ? "Mức pin còn lại" : "Battery remaining"
            };
            string escStatus = SecurityElement.Escape(progressStatus) ?? progressStatus;

            string actionsXml = alert.Severity == AlertSeverity.Full
                ? string.Empty
                : $"""
                   <actions>
                     <action content="{SecurityElement.Escape(snoozeText)}" arguments="action=snooze&amp;deviceId={escId}" activationType="foreground" />
                     <action content="{SecurityElement.Escape(muteText)}" arguments="action=mute&amp;deviceId={escId}" activationType="foreground" />
                   </actions>
                   """;

            string xml = $"""
                <toast launch="action=open&amp;deviceId={escId}">
                  <visual>
                    <binding template="ToastGeneric">
                      <text>{escTitle}</text>
                      <text>{escBody}</text>
                      <progress value="{progressVal}" valueStringOverride="{clampedPct}%" status="{escStatus}" />
                    </binding>
                  </visual>
                  {actionsXml}
                </toast>
                """;

            var doc = new XmlDocument();
            doc.LoadXml(xml);

            var toast = new ToastNotification(doc);
            toast.Activated += (_, args) =>
            {
                if (args is ToastActivatedEventArgs ta)
                {
                    HandleToastActivation(ta.Arguments);
                }
            };

            var notifier = ToastNotificationManager.CreateToastNotifier(AppShortcutRegistrar.AppUserModelId);
            notifier.Show(toast);
            return true;
        }
        catch
        {
            return false;
        }
    }

    private void HandleToastActivation(string arguments)
    {
        if (string.IsNullOrWhiteSpace(arguments))
        {
            OpenHubRequested?.Invoke();
            return;
        }

        string? action = null;
        string? deviceId = null;
        foreach (string part in arguments.Split('&', StringSplitOptions.RemoveEmptyEntries))
        {
            int eq = part.IndexOf('=');
            if (eq <= 0) continue;
            string k = part[..eq];
            string v = Uri.UnescapeDataString(part[(eq + 1)..]);
            if (k == "action") action = v;
            else if (k == "deviceId") deviceId = v;
        }

        if (action == "snooze" && !string.IsNullOrWhiteSpace(deviceId))
            SnoozeRequested?.Invoke(deviceId);
        else if (action == "mute" && !string.IsNullOrWhiteSpace(deviceId))
            MuteRequested?.Invoke(deviceId);
        else
            OpenHubRequested?.Invoke();
    }

    private static bool IsQuietHoursActive()
    {
        try
        {
            if (SHQueryUserNotificationState(out int state) == 0)
            {
                // 3 = QUNS_RUNNING_D3D_FULL_SCREEN, 6 = QUNS_QUIET_TIME
                return state == 6;
            }
        }
        catch { }
        return false;
    }
}
