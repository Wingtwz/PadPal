using Microsoft.Win32;
using System.ComponentModel;
using System.Diagnostics;
using System.IO;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;

namespace PadPal;

public partial class MainWindow
{
    private LocalSettings preferences = new();
    private string? notice;
    private bool managing;
    private const string ServiceKey = @"HKEY_LOCAL_MACHINE\SYSTEM\CurrentControlSet\Services\PadPal";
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
            return Card(T("Service not installed"), Label(T("Run the PadPal installer to install or repair the Windows service."), 14));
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
        if (agent?.ProfileFallback == true)
            rows.Add(Row(T("Built-in profile · Read only"),
                CommandButton("Repair profile", () => Manage("repair-profile",
                    T("Only continue if you trust the saved profile. PadPal will repair permissions, recover valid settings and use defaults for the rest. The previous file will be replaced without a backup and the service will restart.")), mode is 2 or 3),
                T("The saved profile is missing, invalid or has unsafe permissions. PadPal is using the built-in profile. Saving is disabled.")));
        if (!online) rows.Add(Row(T("Windows service"), CommandButton(T("Start service"), () => Manage("restart", T("The service will start or restart.")), mode is 2 or 3)));
        return Card(T("Startup and permissions"), rows.ToArray());
    }

    private Border LibraryCard()
    {
        var rows = new List<UIElement>();
        rows.Add(Row(agent?.Sdl ?? T("No active version"), CommandButton(T("Select…"), SelectLibrary),
            agent?.UnsafeCustomSdl == true ? T("Custom SDL permissions have changed. Select a trusted DLL or use the bundled SDL to discard the unsafe copy.") : agent?.CustomSdl switch
            {
                true => T("An external SDL is in use. You can choose another x64 SDL3.dll."),
                false => T("The bundled SDL is in use. You can choose another x64 SDL3.dll."),
                null => T("Select a trusted x64 SDL3.dll.")
            }));
        if (File.Exists(SdlCheck.Bundled) && (agent?.CustomSdl != false || agent.UnsafeCustomSdl))
            rows.Add(CommandButton(T("Use bundled SDL"),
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

        Manage("sdl", selected.Version + "\n\n" +
            T("The service will use a protected copy of the selected library and restart."), selected);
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
                notice = operation is "auto" or "manual" ? "Startup updated." : "Service updated. Waiting for the agent…";
            }
        }
        catch (Win32Exception e) when (e.NativeErrorCode == 1223) { notice = "Administration cancelled."; }
        catch (Exception e) when (e is Win32Exception or IOException or UnauthorizedAccessException) { notice = e.Message; }
        finally { managing = false; Navigate(0); }
    }

    private void AddShiftKey(Window popup, StackPanel box)
    {
        string Caption() => T("Shift key") + " · " + (Preview.ShiftKey is int vk
            ? KeyboardPicker.KeyLabel(vk) : T("Off"));
        var button = new Button { Content = Caption(), IsEnabled = Editable, Margin = new Thickness(0, 16, 0, 6) };
        void Assign(int? vk)
        {
            Change(d => d.Edit(root =>
            {
                var shift = root["shift"]!.AsObject();
                if (vk is int code) shift["keyboardKey"] = code;
                else
                {
                    shift.Remove("keyboardKey");
                    if (shift["modifier"] == null) shift["enabled"] = false;
                }
            }), rebuild: false);
            button.Content = Caption();
        }
        button.Click += (_, _) =>
        {
            if (PickKeys(popup, KeyboardPickerMode.SingleKey, vk: Preview.ShiftKey) is { } result)
                Assign(result.Vk);
        };
        box.Children.Add(button);
        box.Children.Add(Label(T("Hold to activate Shift. PadPal blocks this key on all keyboards while the gamepad is connected and Shift is enabled."), 14));
    }

    private void Advanced()
    {
        bool import = false;
        string action = Prompt(T("Local settings and diagnostics"),
            $"{T("Account preferences")}\n{LocalSettings.FileName}\n\n" +
            (agent == null ? T("Disconnected from the agent.") :
            $"{agent.Sdl} · PID {agent.Pid} · {T("Revision")} {agent.Revision}\n{agent.Status.Device ?? T("No gamepad")}\n{(agent.Apply ? T("Direct editing") : T("Read only"))}"),
            ["Reset", "Restart service", "Close"], (popup, box, _) =>
            {
                var importButton = CommandButton("Import profile", () => { import = true; popup.Close(); });
                importButton.Margin = new Thickness(0, 0, 0, 6);
                box.Children.Add(importButton);
                box.Children.Add(Label(T("Load a JSON file into the draft. Review or undo the changes before saving."), 14));
                AddShiftKey(popup, box);
            }, separateLastAction: true);
        if (import) { ImportProfile(); return; }
        if (action == "Reset")
        {
            if (!Editable || agent?.Apply != true)
            {
                Prompt(T(action), T("Connect the authorized editor to restore the profile."), ["Close"]);
                return;
            }
            if (Prompt(T(action), T("Appearance will reset immediately. Restoring defaults removes all custom gamepad settings from the draft. You can undo this before saving."),
                ["Cancel", "Reset"]) != "Reset") return;
            Change(d => d.RestoreBase(), rebuild: false);
            SavePreferences(preferences with { Theme = Themes[0].Name, CustomFont = true });
            ApplyTheme(Themes[0]);
            SetFont(true);
            Navigate(0);
        }
        if (action == "Restart service" && StartupMode == null) { Prompt(T("Service not installed"), T("Run the PadPal installer to install or repair the Windows service."), ["Close"]); return; }
        if (action == "Restart service") Manage("restart", T("The gamepad will stop responding during restart. Desktop will return to its startup state."));
    }
}
