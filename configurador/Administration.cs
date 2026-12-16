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
    private SdlCheck? candidate;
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
            Prompt(T("Preferencias temporales"), T("No se pudieron guardar los cambios de esta sesión.\n") + e.Message, ["Cerrar"]);
            return;
        }
        PublishKeyboard();
    }

    private void PublishKeyboard()
    {
        try { preferences.PublishKeyboard(); }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException or System.Security.SecurityException)
        {
            notice = "No se pudieron sincronizar las preferencias del teclado.";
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
            return Card(T("Primera ejecución"), Label(File.Exists(SdlCheck.Bundled)
                ? T("Instala el servicio con la SDL incluida o selecciona otra SDL3.dll x64 de confianza.")
                : T("Selecciona una SDL3.dll x64 de confianza. Tras comprobarla podrás instalar el servicio con el perfil predeterminado."), 14),
                Label(T("El servicio puede iniciarse con Windows aunque Escritorio empiece desactivado."), 13, false, true));
        bool online = agent?.Mode == "service";
        var description = T("Al iniciar con Windows podrás usar el mando en el bloqueo, el inicio de sesión y los avisos de UAC. Si lo desactivas, el servicio arrancará al abrir la aplicación y solo controlará el escritorio.");
        var auto = Setting(T("Iniciar con Windows"), mode == 2, mode is 2 or 3 ?
            enabled => Manage(enabled ? "auto" : "manual", enabled ?
                T("Se habilitará el mando en UAC, bloqueo e inicio de sesión. El servicio se reiniciará.") :
                T("Se deshabilitará el mando en UAC, bloqueo e inicio de sesión. El servicio se reiniciará.")) : null);
        var rows = new List<UIElement>
        {
            Row(T("Iniciar con Windows"), auto, mode switch { 2 or 3 => description, 4 => T("Servicio deshabilitado en Windows"), _ => T("No se pudo consultar el inicio") })
        };
        if (!online) rows.Add(Row(T("Servicio de Windows"), CommandButton(T("Iniciar"), () => Manage("restart", T("Se iniciará o reiniciará el servicio.")), mode is 2 or 3)));
        return Card(T("Inicio y permisos"), rows.ToArray());
    }

    private Border LibraryCard(bool installed)
    {
        var rows = new List<UIElement>();
        rows.Add(Row(agent?.Sdl ?? T("Sin versión activa"), CommandButton(T("Seleccionar…"), SelectLibrary),
            T("Se usa la SDL incluida por defecto. Puedes elegir otra SDL3.dll x64 de confianza.")));
        if (File.Exists(SdlCheck.Bundled) && (!installed || preferences.SdlPath != null || candidate != null) && candidate?.FileName != SdlCheck.Bundled)
            rows.Add(CommandButton(T("Usar SDL incluida"), () => InspectLibrary(SdlCheck.Bundled)));
        if ((candidate?.FileName ?? preferences.SdlPath) is string path)
        {
            var name = Label(path, 13, false, true);
            name.ToolTip = path;
            rows.Add(name);
            if (candidate == null)
                rows.Add(CommandButton(T("Comprobar archivo"), () => InspectLibrary(path)));
        }
        if (candidate is { } selected)
        {
            rows.Add(Row(selected.Version + " · Compatible", CommandButton(installed ? T("Sustituir SDL") : T("Instalar servicio"),
                () => Manage(installed ? "sdl" : "install", installed
                    ? T("El servicio usará una copia protegida de la biblioteca seleccionada y se reiniciará.")
                    : T("Se instalará el servicio en modo manual con el perfil base."), selected)),
                T("Archivo comprobado · Aún sin aplicar")));
        }
        if (!string.IsNullOrEmpty(notice)) rows.Add(Label(T(notice), 14));
        return Card("SDL3", rows.ToArray());
    }

    private void SelectLibrary()
    {
        var picker = new OpenFileDialog { Filter = T("Biblioteca SDL3|SDL3.dll"), Title = T("Seleccionar SDL3.dll de confianza"), CheckFileExists = true };
        if (picker.ShowDialog(this) == true) InspectLibrary(picker.FileName);
    }

    private async void InspectLibrary(string path)
    {
        if (managing || saving) return;
        managing = true;
        candidate = null;
        notice = "Comprobando versión, arquitectura y funciones…";
        Navigate(0);
        try
        {
            candidate = await SdlCheck.Inspect(path, lifetime.Token);
            notice = null;
        }
        catch (Exception e) when (e is InvalidDataException or IOException or UnauthorizedAccessException or Win32Exception or OperationCanceledException)
        {
            notice = e.Message;
        }
        finally { managing = false; if (!lifetime.IsCancellationRequested) Navigate(0); }
    }

    private async void Manage(string operation, string description, SdlCheck? sdl = null)
    {
        if (managing || saving) return;
        Navigate(0);
        if (draft?.Dirty == true)
        {
            Prompt(T("Cambios pendientes"), T("Guarda o descarta el borrador antes de modificar el servicio."), ["Cerrar"]);
            return;
        }
        string action = Prompt(T("Administrar el servicio"), description + T("\n\nWindows solicitará permisos de administrador."),
            ["Cancelar", "Continuar"]);
        if (action is "" or "Cancelar") return;
        managing = true;
        UpdateInstallGuard();
        notice = "Actualizando el servicio…";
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
            using var child = Process.Start(info) ?? throw new IOException(T("No se pudo iniciar la administración."));
            await child.WaitForExitAsync();
            if (child.ExitCode != 0) notice = "Operación cancelada o incompleta. Comprueba el estado del servicio.";
            else
            {
                if (sdl != null)
                {
                    SavePreferences(preferences with { SdlPath = sdl.FileName == SdlCheck.Bundled ? null : sdl.FileName });
                    candidate = null;
                }
                notice = operation is "auto" or "manual" ? "Inicio actualizado." : "Servicio actualizado. Esperando al agente…";
            }
        }
        catch (Win32Exception e) when (e.NativeErrorCode == 1223) { notice = "Administración cancelada."; }
        catch (Exception e) when (e is Win32Exception or IOException or UnauthorizedAccessException) { notice = e.Message; }
        finally { managing = false; Navigate(0); }
    }

    private static void AddUwpNavigation(Window popup, StackPanel box, TextBlock body)
    {
        var title = T("Navegación con mando en aplicaciones UWP");
        var toggle = new CheckBox();
        AutomationProperties.SetName(toggle, title);
        var status = Label("", 13, false, true);
        status.Margin = new Thickness(0, 6, 0, 0);
        box.Children.Add(Row(title, toggle, T("Afecta a todos los usuarios de Windows. Requiere permisos de administrador.")));
        box.Children.Add(status);

        void Refresh(bool? current, string message = "")
        {
            toggle.IsChecked = current;
            toggle.IsEnabled = current.HasValue;
            status.Text = current.HasValue ? message : T("No se pudo leer el ajuste de Windows.");
            status.Visibility = status.Text.Length == 0 ? Visibility.Collapsed : Visibility.Visible;
        }

        Refresh(UwpNavigation.Read());
        toggle.Click += async (_, _) =>
        {
            bool enabled = toggle.IsChecked == true;
            toggle.IsEnabled = false;
            bool saved = false;
            string message = T("No se pudo cambiar el ajuste de Windows.");
            try
            {
                using var process = Process.Start(UwpNavigation.Command(enabled));
                if (process != null)
                {
                    await process.WaitForExitAsync();
                    saved = process.ExitCode == 0;
                }
            }
            catch (Win32Exception e) when (e.NativeErrorCode == 1223) { message = T("Administración cancelada."); }
            catch (Exception e) when (e is Win32Exception or IOException or UnauthorizedAccessException) { message = e.Message; }
            var current = UwpNavigation.Read();
            if (saved && current == enabled)
                message = T("Ajuste guardado. Si no surte efecto, reinicia Windows.");
            Refresh(current, message);
        };
    }

    private void Advanced()
    {
        string action = Prompt(T("Configuración local y diagnóstico"),
            $"{T("Preferencias de esta cuenta")}\n{LocalSettings.FileName}\n\n" +
            (agent == null ? T("Sin conexión al agente.") :
            $"{agent.Sdl} · PID {agent.Pid} · {T("Revisión")} {agent.Revision}\n{agent.Status.Device ?? T("Sin mando")}\n{(agent.Apply ? T("Edición directa") : T("Solo consulta"))}") +
            (candidate == null ? "" : $"\n\n{T("SHA-256 del archivo seleccionado")}\n{candidate.Hash}"),
            ["Restablecer", "Reiniciar servicio", "Cerrar"], AddUwpNavigation, separateLastAction: true);
        if (action == "Restablecer")
        {
            if (!Editable || agent?.Apply != true)
            {
                Prompt(T(action), T("Conecta el editor autorizado para restaurar el perfil."), ["Cerrar"]);
                return;
            }
            if (Prompt(T(action), T("La apariencia se restablecerá de inmediato. El perfil base sustituirá al borrador. Puedes deshacer el cambio de perfil antes de guardar."),
                ["Cancelar", "Restablecer"]) != "Restablecer") return;
            Change(d => d.RestoreBase(), rebuild: false);
            SavePreferences(preferences with { Theme = Themes[0].Name, CustomFont = true });
            ApplyTheme(Themes[0]);
            SetFont(true);
            Navigate(0);
        }
        if (action == "Reiniciar servicio" && StartupMode == null) { Prompt(T("Servicio sin instalar"), T("Selecciona SDL3.dll para instalar el servicio."), ["Cerrar"]); return; }
        if (action == "Reiniciar servicio") Manage("restart", T("El mando dejará de responder durante el reinicio. Se recuperará el estado inicial de Escritorio."));
    }
}
