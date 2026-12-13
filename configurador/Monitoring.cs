using System.ComponentModel;
using System.IO;
using System.Windows;

namespace DesktopController;

public partial class MainWindow
{
    private AgentInfo? agent;
    private long savedUntil;
    private int failedAttempts;

    private void SetConnection(string color, string details)
    {
        ConnectionDot.SetResourceReference(System.Windows.Shapes.Shape.FillProperty, color);
        Connection.ToolTip = details;
        System.Windows.Automation.AutomationProperties.SetName(Connection, details);
        System.Windows.Automation.AutomationProperties.SetHelpText(AgentBadge, details);
    }
    private readonly CancellationTokenSource lifetime = new();

    private async void StartMonitoring(object? sender, EventArgs args)
    {
        ContentRendered -= StartMonitoring;
        var stop = lifetime.Token;
        if (StartupMode == null && preferences.SdlPath == null && System.IO.File.Exists(SdlCheck.Bundled))
            InspectLibrary(SdlCheck.Bundled);
        try
        {
            await Task.Run(async () =>
            {
                while (!stop.IsCancellationRequested)
                {
                    string message;
                    try
                    {
                        while (Dispatcher.Invoke(() => managing)) await Task.Delay(250, stop);
                        using var client = new AgentClient();
                        if (Dispatcher.Invoke(() => draft?.Dirty != true && !saving && !managing) &&
                            await client.OpenEditor(stop))
                        {
                            await Dispatcher.InvokeAsync(Close);
                            return;
                        }
                        await client.Watch(info => Dispatcher.Invoke(() => ShowAgent(info, "")), stop, () => monitorRequest, () => Interlocked.Exchange(ref pendingValidation, null));
                        return;
                    }
                    catch (Exception ex)
                    {
                        if (stop.IsCancellationRequested) return;
                        message = ex switch
                        {
                            Win32Exception { NativeErrorCode: 2 } => "Sin agente compatible",
                            Win32Exception { NativeErrorCode: 231 } => "Agente ocupado",
                            UnauthorizedAccessException or Win32Exception { NativeErrorCode: 5 } => "Conexión no autorizada",
                            NotSupportedException => "Protocolo incompatible",
                            OperationCanceledException => "Agente sin respuesta",
                            IOException => "Agente desconectado",
                            _ => "Respuesta del agente no válida"
                        };
                    }
                    await Dispatcher.InvokeAsync(() => ShowAgent(null, message));
                    await Task.Delay(2000, stop);
                }
            }, stop);
        }
        catch (OperationCanceledException) when (stop.IsCancellationRequested) { }
    }

    private void ShowAgent(AgentInfo? next, string error)
    {
        bool rebuild = agent?.Instance != next?.Instance || agent?.Revision != next?.Revision;
        if (rebuild) unmappedButtons.Clear();
        else if (next?.Frame != null)
            foreach (var id in unmappedButtons.Keys.Where(id => !next.Frame.Devices.Any(d => d.Id == id)).ToArray())
                unmappedButtons.Remove(id);
        agent = next;
        if (rebuild)
        {
            ResetValidation();
            bool saved = saving && next != null && draft != null && next.Instance == draft.Instance &&
                next.Revision == draft.Revision + 1 && System.Text.Json.Nodes.JsonNode.DeepEquals(
                    System.Text.Json.Nodes.JsonNode.Parse(next.Profile.Json),
                    System.Text.Json.Nodes.JsonNode.Parse(draft.Current.Json));
            if (saved) savedUntil = Environment.TickCount64 + 5000;
            if (saving && next == null) Feedback.Text = T("Sin confirmación. Se comprobará la revisión al reconectar.");
            if (next != null) saving = false;
            if (saved || (draft?.Dirty != true && draft?.CanRedo != true))
                draft = next == null ? null : new(next);
            if (next == null && pick != null) dialog?.Close();
        }
        lastConnectionError = next == null ? error : null;
        if (next == null) failedAttempts++;
        RenderAgent(next, error, rebuild);
        if (rebuild) { monitorRequest = null; Navigate(section); }
        if (next?.Frame != null)
        {
            if (pick != null && dialog?.IsActive == true)
                HandlePicker(next.Frame);
            else displayFrame?.Invoke(next.Frame);
        }
    }

    private string? lastConnectionError;

    private void RenderAgent(AgentInfo? next, string error, bool rebuild)
    {
        if (next == null)
        {
            bool retrying = failedAttempts <= 2;
            string state = retrying ? T("Reconectando…") : T("Sin conexión");
            AgentBadge.Text = state + " · " + (draft == null ? T("Vista previa") : T("Borrador local"));
            SetConnection(retrying ? "Connecting" : "Disconnected", $"{state}\n{T(error)}\n{T("Se reintentará automáticamente.")}");
            AgentState.Text = T(error);
            DeviceState.Text = draft == null ? T("Perfil de ejemplo") : T("Edición pausada");
        }
        else
        {
            var status = next.Status;
            string reason = status.Reason switch
            {
                "foreground" => T("aplicación activa"),
                "fullscreen" => T("pantalla completa"),
                "capture" => T("captura"),
                "desktop" => T("escritorio bloqueado"),
                _ => T("sin salida")
            };
            string desktop = status.Suspended ? $"{T("suspendido")} ({reason})" :
                status.Effective ? T("activo") : status.Manual ? T("activado, en espera") : T("desactivado");
            if (rebuild)
            {
                failedAttempts = 0;
                string mode = next.Mode == "service" ? T("Servicio conectado") : T("Agente conectado · Inicio manual");
                string access = next.Apply ? T("Edición directa") : next.Editor ? T("Borrador local") : T("Actualiza el agente para capturar y validar");
                SetConnection("Connected", $"{mode}\n{T("Agente")} {next.Agent} · {next.Sdl}\nPID {next.Pid} · {T("Revisión")} {next.Revision}\n{access}");
            }
            AgentBadge.Text = $"{T("Agente")} {next.Agent} · {next.Sdl}";
            if (Environment.TickCount64 < savedUntil) AgentBadge.Text = $"{T("Guardado y aplicado")} · {T("Revisión")} {next.Revision}";
            AgentState.Text = $"{T("Escritorio")} {desktop} · Shift {(status.Shift ? T("activo") : T("inactivo"))}";
            DeviceState.Text = status.Device ?? T("Sin mando");
        }
        DeviceState.ToolTip = DeviceState.Text;
    }
}
