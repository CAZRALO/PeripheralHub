using System.IO;
using System.Runtime.InteropServices;
using System.Text;
using System.Windows.Shell;
using Microsoft.Win32;

namespace PeripheralHub.App.Native;

/// <summary>
/// Registers AppUserModelID ("PeripheralHub.App"), creates Start Menu shortcut (enabling native Windows 11
/// Toast Notifications + right-click "Pin to taskbar"), configures JumpList tasks, and manages Windows Startup.
/// </summary>
internal static class AppShortcutRegistrar
{
    public const string AppUserModelId = "PeripheralHub.App";
    private const string RunRegistryKey = @"Software\Microsoft\Windows\CurrentVersion\Run";
    private const string RunValueName = "PeripheralHub";

    [DllImport("shell32.dll", SetLastError = true)]
    private static extern int SetCurrentProcessExplicitAppUserModelID([MarshalAs(UnmanagedType.LPWStr)] string appId);

    public static void SetProcessAppUserModelId()
    {
        try
        {
            SetCurrentProcessExplicitAppUserModelID(AppUserModelId);
        }
        catch
        {
            // Non-fatal
        }
    }

    public static string GetStartMenuShortcutPath()
    {
        string programsDir = Environment.GetFolderPath(Environment.SpecialFolder.Programs);
        return Path.Combine(programsDir, "Peripheral Battery & Device Hub.lnk");
    }

    public static bool EnsureStartMenuShortcut()
    {
        try
        {
            string? exePath = Environment.ProcessPath;
            if (string.IsNullOrWhiteSpace(exePath) || !File.Exists(exePath))
                return false;

            string shortcutPath = GetStartMenuShortcutPath();
            string? dir = Path.GetDirectoryName(shortcutPath);
            if (!string.IsNullOrWhiteSpace(dir)) Directory.CreateDirectory(dir);

            var link = (IShellLinkW)new CShellLink();
            link.SetPath(exePath);
            link.SetWorkingDirectory(Path.GetDirectoryName(exePath) ?? string.Empty);
            link.SetDescription("Peripheral Battery & Device Hub");
            link.SetIconLocation(exePath, 0);

            var propStore = (IPropertyStore)link;
            var appIdProp = new PropVariant(AppUserModelId);
            try
            {
                var pkey = PROPERTYKEY.AppUserModel_ID;
                propStore.SetValue(ref pkey, ref appIdProp);
                propStore.Commit();
            }
            finally
            {
                appIdProp.Dispose();
            }

            var persistFile = (IPersistFile)link;
            persistFile.Save(shortcutPath, true);
            return true;
        }
        catch
        {
            return false;
        }
    }

    public static void ConfigureJumpList()
    {
        try
        {
            string? exePath = Environment.ProcessPath;
            if (string.IsNullOrWhiteSpace(exePath)) return;

            var jumpList = new JumpList
            {
                ShowFrequentCategory = false,
                ShowRecentCategory = false
            };

            jumpList.JumpItems.Add(new JumpTask
            {
                Title = "Quick Battery Flyout",
                Description = "Toggle the Quick Settings battery flyout",
                ApplicationPath = exePath,
                Arguments = "--toggle-flyout",
                IconResourcePath = exePath,
                IconResourceIndex = 0
            });

            jumpList.JumpItems.Add(new JumpTask
            {
                Title = "Open Device Hub",
                Description = "Open full peripheral dashboard, history & settings",
                ApplicationPath = exePath,
                Arguments = "--show-hub",
                IconResourcePath = exePath,
                IconResourceIndex = 0
            });

            jumpList.JumpItems.Add(new JumpTask
            {
                Title = "Toggle Desktop Widget",
                Description = "Show or hide the slim desktop battery bar",
                ApplicationPath = exePath,
                Arguments = "--toggle-widget",
                IconResourcePath = exePath,
                IconResourceIndex = 0
            });

            jumpList.Apply();
        }
        catch
        {
            // Non-fatal
        }
    }

    public static void SetLaunchAtStartup(bool enabled)
    {
        try
        {
            using var key = Registry.CurrentUser.OpenSubKey(RunRegistryKey, writable: true);
            if (key is null) return;

            if (enabled)
            {
                string? exePath = Environment.ProcessPath;
                if (!string.IsNullOrWhiteSpace(exePath))
                {
                    key.SetValue(RunValueName, $"\"{exePath}\" --minimized");
                }
            }
            else
            {
                key.DeleteValue(RunValueName, throwOnMissingValue: false);
            }
        }
        catch
        {
            // Non-fatal
        }
    }

    public static bool IsLaunchAtStartupEnabled()
    {
        try
        {
            using var key = Registry.CurrentUser.OpenSubKey(RunRegistryKey, writable: false);
            return key?.GetValue(RunValueName) is string val && !string.IsNullOrWhiteSpace(val);
        }
        catch
        {
            return false;
        }
    }

    #region COM ShellLink Interop

    [ComImport, Guid("00021401-0000-0000-C000-000000000046")]
    private class CShellLink { }

    [ComImport, InterfaceType(ComInterfaceType.InterfaceIsIUnknown), Guid("000214F9-0000-0000-C000-000000000046")]
    private interface IShellLinkW
    {
        void GetPath([Out, MarshalAs(UnmanagedType.LPWStr)] StringBuilder pszFile, int cchMaxPath, IntPtr pfd, uint fFlags);
        void GetIDList(out IntPtr ppidl);
        void SetIDList(IntPtr pidl);
        void GetDescription([Out, MarshalAs(UnmanagedType.LPWStr)] StringBuilder pszName, int cchMaxName);
        void SetDescription([MarshalAs(UnmanagedType.LPWStr)] string pszName);
        void GetWorkingDirectory([Out, MarshalAs(UnmanagedType.LPWStr)] StringBuilder pszDir, int cchMaxPath);
        void SetWorkingDirectory([MarshalAs(UnmanagedType.LPWStr)] string pszDir);
        void GetArguments([Out, MarshalAs(UnmanagedType.LPWStr)] StringBuilder pszArgs, int cchMaxPath);
        void SetArguments([MarshalAs(UnmanagedType.LPWStr)] string pszArgs);
        void GetHotkey(out short pwHotkey);
        void SetHotkey(short wHotkey);
        void GetShowCmd(out int piShowCmd);
        void SetShowCmd(int iShowCmd);
        void GetIconLocation([Out, MarshalAs(UnmanagedType.LPWStr)] StringBuilder pszIconPath, int cchIconPath, out int piIcon);
        void SetIconLocation([MarshalAs(UnmanagedType.LPWStr)] string pszIconPath, int iIcon);
        void SetRelativePath([MarshalAs(UnmanagedType.LPWStr)] string pszPathRel, uint dwReserved);
        void Resolve(IntPtr hwnd, uint fFlags);
        void SetPath([MarshalAs(UnmanagedType.LPWStr)] string pszFile);
    }

    [ComImport, InterfaceType(ComInterfaceType.InterfaceIsIUnknown), Guid("0000010b-0000-0000-C000-000000000046")]
    private interface IPersistFile
    {
        void GetClassID(out Guid pClassID);
        [PreserveSig] int IsDirty();
        void Load([MarshalAs(UnmanagedType.LPWStr)] string pszFileName, uint dwMode);
        void Save([MarshalAs(UnmanagedType.LPWStr)] string pszFileName, [MarshalAs(UnmanagedType.Bool)] bool fRemember);
        void SaveCompleted([MarshalAs(UnmanagedType.LPWStr)] string pszFileName);
        void GetCurFile([MarshalAs(UnmanagedType.LPWStr)] out string ppszFileName);
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct PROPERTYKEY
    {
        public Guid fmtid;
        public uint pid;
        public static readonly PROPERTYKEY AppUserModel_ID = new()
        {
            fmtid = new Guid("9F4C2855-9F79-4B39-A8D0-E1D42DE1D5F3"),
            pid = 5
        };
    }

    [StructLayout(LayoutKind.Explicit)]
    private struct PropVariant : IDisposable
    {
        [FieldOffset(0)] private ushort vt;
        [FieldOffset(8)] private IntPtr ptr;

        public PropVariant(string value)
        {
            vt = 31; // VT_LPWSTR
            ptr = Marshal.StringToCoTaskMemUni(value);
        }

        public void Dispose()
        {
            if (ptr != IntPtr.Zero)
            {
                Marshal.FreeCoTaskMem(ptr);
                ptr = IntPtr.Zero;
            }
        }
    }

    [ComImport, InterfaceType(ComInterfaceType.InterfaceIsIUnknown), Guid("886D8EEB-8CF2-4446-8D02-CDBA1DBDCF99")]
    private interface IPropertyStore
    {
        void GetCount(out uint cProps);
        void GetAt(uint iProp, out PROPERTYKEY pkey);
        void GetValue(ref PROPERTYKEY key, out PropVariant pv);
        void SetValue(ref PROPERTYKEY key, ref PropVariant pv);
        void Commit();
    }

    #endregion
}
