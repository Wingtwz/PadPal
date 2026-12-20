using Microsoft.Win32;
using System.ComponentModel;
using System.Diagnostics;
using System.IO;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;

namespace DesktopController;

public partial class MainWindow
{
    private LocalSettings preferences = new();
    private string? notice;
    private bool managing;
    private const string ServiceKey = @"HKEY_LOCAL_MACHINE\SYSTEM\CurrentControlSet\Services\DesktopController";
    internal static int? StartupMode
    {
        get
        {
            try { return Registry.GetValue(ServiceKey, "Start", null) as int?; }
            catch (Exception e) when (e is UnauthorizedAccessException or IOException or System.Security.SecurityException) { return -1; }
        }
    }

    private void SavePreferences(LocalSettings next)
    {
        preferences = next;
        try { preferences.Save(LocalSettings.FileName); }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException)
        {
            Prompt(T("Temporary preferences"), T("Could not save changes for this session.\n") + e.Message, ["Close"]);
            return;
        }
        PublishKeyboard();
    }

    private void PublishKeyboard()
    {
        try { preferences.PublishKeyboard(); }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException or System.Security.SecurityException)
        {
            notice = "Could not sync keyboard preferences.";
        }
    }

    private CheckBox Setting(string name, bool value, Action<bool>? change)
    {
        var control = new CheckBox { IsChecked = value, IsEnabled = change != null };
        AutomationProperties.SetName(control, name);
        control.Click += (_, _) => change?.Invoke(control.IsChecked == true);
        return control;
    }

    private Border ServiceCard(int? mode)
    {
        if (mode == null)
            return Card(T("First run"), Label(File.Exists(SdlCheck.Bundled)
                ? T("Install the service with the bundled SDL or select another trusted x64 SDL3.dll.")
                : T("Select a trusted x64 SDL3.dll. Once verified, you can install the service with the default profile."), 14),
                Label(T("The service can start with Windows even if Desktop starts disabled."), 13, false, true));
        bool online = agent?.Mode == "service";
        var description = T("Start with Windows to use the gamepad on the lock screen, at sign-in and on UAC prompts. When off, the service starts when you open the app and only controls the desktop.");
        var auto = Setting(T("Start with Windows"), mode == 2, mode is 2 or 3 ?
            enabled => Manage(enabled ? "auto" : "manual", enabled ?
                T("Gamepad input will be enabled for UAC, the lock screen and sign-in. The service will restart.") :
                T("Gamepad input will be disabled for UAC, the lock screen and sign-in. The service will restart.")) : null);
        var rows = new List<UIElement>
        {
            Row(T("Start with Windows"), auto, mode switch { 2 or 3 => description, 4 => T("Service disabled in Windows"), _ => T("Could not read startup settings") })
        };
        if (!online) rows.Add(Row(T("Windows service"), CommandButton(T("Start service"), () => Manage("restart", T("The service will start or restart.")), mode is 2 or 3)));
        return Card(T("Startup and permissions"), rows.ToArray());
    }

    private Border LibraryCard(bool installed)
    {
        var rows = new List<UIElement>();
        rows.Add(Row(agent?.Sdl ?? T("No active version"), CommandButton(T("Select…"), SelectLibrary),
            installed && preferences.CustomSdl
                ? T("An external SDL is in use. You can choose another x64 SDL3.dll.")
                : T("The bundled SDL is in use. You can choose another x64 SDL3.dll.")));
        if (File.Exists(SdlCheck.Bundled) && (!installed || preferences.CustomSdl))
            rows.Add(CommandButton(installed ? T("Use bundled SDL") : T("Install service"),
                () => InspectLibrary(SdlCheck.Bundled)));
        if (!string.IsNullOrEmpty(notice)) rows.Add(Label(T(notice), 14));
        return Card("SDL3", rows.ToArray());
    }

    private void SelectLibrary()
    {
        var picker = new OpenFileDialog { Filter = T("SDL3 library|SDL3.dll"), Title = T("Select a trusted SDL3.dll"), CheckFileExists = true };
        if (picker.ShowDialog(this) == true) InspectLibrary(picker.FileName);
    }

    private async void InspectLibrary(string path)
    {
        if (managing || saving) return;
        managing = true;
        SdlCheck selected;
        UpdateChanges();
        try
        {
            selected = await SdlCheck.Inspect(path, lifetime.Token);
            notice = null;
        }
        catch (Exception e) when (e is InvalidDataException or IOException or UnauthorizedAccessException or Win32Exception or OperationCanceledException)
        {
            notice = e.Message;
            if (!lifetime.IsCancellationRequested) Navigate(0);
            return;
        }
        finally { managing = false; if (!lifetime.IsCancellationRequested) UpdateChanges(); }
        if (lifetime.IsCancellationRequested) return;

        bool installed = StartupMode != null;
        Manage(installed ? "sdl" : "install", selected.Version + "\n\n" + (installed
            ? T("The service will use a protected copy of the selected library and restart.")
            : T("The service will be installed in manual mode with the default profile.")), selected);
    }

    private async void Manage(string operation, string description, SdlCheck? sdl = null)
    {
        if (managing || saving) return;
        Navigate(0);
        if (draft?.Dirty == true)
        {
            Prompt(T("Pending changes"), T("Save or discard your draft before changing the service."), ["Close"]);
            return;
        }
        string action = Prompt(T("Manage service"), description + T("\n\nWindows will request administrator permissions."),
            ["Cancel", "Continue"]);
        if (action is "" or "Cancel") return;
        managing = true;
        UpdateInstallGuard();
        notice = "Updating service…";
        Navigate(0);
        try
        {
            var info = new ProcessStartInfo(SdlCheck.Helper)
            {
                UseShellExecute = true, Verb = "runas", WindowStyle = ProcessWindowStyle.Hidden,
                WorkingDirectory = Environment.SystemDirectory
            };
            info.ArgumentList.Add("--manage-editor");
            info.ArgumentList.Add(operation);
            if (sdl != null) { info.ArgumentList.Add(sdl.FileName); info.ArgumentList.Add(sdl.Hash); }
            using var child = Process.Start(info) ?? throw new IOException(T("Could not start service management."));
            await child.WaitForExitAsync();
            if (child.ExitCode != 0) notice = "Operation cancelled or incomplete. Check the service status.";
            else
            {
                if (sdl != null)
                    SavePreferences(preferences with { CustomSdl = !string.Equals(sdl.FileName, SdlCheck.Bundled, StringComparison.OrdinalIgnoreCase) });
                notice = operation is "auto" or "manual" ? "Startup updated." : "Service updated. Waiting for the agent…";
            }
        }
        catch (Win32Exception e) when (e.NativeErrorCode == 1223) { notice = "Administration cancelled."; }
        catch (Exception e) when (e is Win32Exception or IOException or UnauthorizedAccessException) { notice = e.Message; }
        finally { managing = false; Navigate(0); }
    }

    private void Advanced()
    {
        string action = Prompt(T("Local settings and diagnostics"),
            $"{T("Account preferences")}\n{LocalSettings.FileName}\n\n" +
            (agent == null ? T("Disconnected from the agent.") :
            $"{agent.Sdl} · PID {agent.Pid} · {T("Revision")} {agent.Revision}\n{agent.Status.Device ?? T("No gamepad")}\n{(agent.Apply ? T("Direct editing") : T("Read only"))}"),
            ["Reset", "Restart service", "Close"], separateLastAction: true);
        if (action == "Reset")
        {
            if (!Editable || agent?.Apply != true)
            {
                Prompt(T(action), T("Connect the authorized editor to restore the profile."), ["Close"]);
                return;
            }
            if (Prompt(T(action), T("Appearance will reset immediately. The default profile will replace your draft. You can undo the profile change before saving."),
                ["Cancel", "Reset"]) != "Reset") return;
            Change(d => d.RestoreBase(), rebuild: false);
            SavePreferences(preferences with { Theme = Themes[0].Name, CustomFont = true });
            ApplyTheme(Themes[0]);
            SetFont(true);
            Navigate(0);
        }
        if (action == "Restart service" && StartupMode == null) { Prompt(T("Service not installed"), T("Select SDL3.dll to install the service."), ["Close"]); return; }
        if (action == "Restart service") Manage("restart", T("The gamepad will stop responding during restart. Desktop will return to its startup state."));
    }
}
