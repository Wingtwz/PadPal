using Microsoft.Win32;
using System.Diagnostics;
using System.IO;

namespace DesktopController;

internal static class UwpNavigation
{
    private const string Key = @"SOFTWARE\Microsoft\Input\Settings\ControllerProcessor\ControllerToVKMapping";

    // Windows enables controller-to-virtual-key mapping when the override is absent.
    internal static bool? Decode(object? value) => value switch
    {
        null or 1 => true,
        0 => false,
        _ => null
    };

    internal static bool? Read()
    {
        try
        {
            using var machine = RegistryKey.OpenBaseKey(RegistryHive.LocalMachine, RegistryView.Registry64);
            using var key = machine.OpenSubKey(Key);
            return Decode(key?.GetValue("Enabled"));
        }
        catch (Exception e) when (e is UnauthorizedAccessException or IOException or System.Security.SecurityException)
        {
            return null;
        }
    }

    internal static ProcessStartInfo Command(bool enabled) => new(Path.Combine(Environment.SystemDirectory, "reg.exe"))
    {
        UseShellExecute = true,
        Verb = "runas",
        WindowStyle = ProcessWindowStyle.Hidden,
        WorkingDirectory = Environment.SystemDirectory,
        ArgumentList = { "add", @"HKLM\" + Key, "/v", "Enabled", "/t", "REG_DWORD", "/d", enabled ? "1" : "0", "/f", "/reg:64" }
    };
}
