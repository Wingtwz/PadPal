using System.ComponentModel;
using System.IO;
using System.Windows;

namespace PadPal;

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
                            Win32Exception { NativeErrorCode: 2 } => "No compatible agent",
                            Win32Exception { NativeErrorCode: 231 } => "Agent busy",
                            UnauthorizedAccessException or Win32Exception { NativeErrorCode: 5 } => "Connection denied",
                            NotSupportedException => "Incompatible protocol",
                            OperationCanceledException => "Agent unresponsive",
                            IOException => "Agent disconnected",
                            _ => "Invalid agent response"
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
        bool changedPad = next != null && next.Profile.GamepadGuid != agent?.Profile.GamepadGuid;
        bool changedTarget = next != null && draft != null && draft.AppliedKey != next.Profile.ActiveKey;
        bool rebuild = changedPad || agent?.Instance != next?.Instance || agent?.Revision != next?.Revision;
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
            if (saving && next == null) Feedback.Text = T("No confirmation. The revision will be checked on reconnection.");
            if (next != null) saving = false;
            if (saved || changedTarget || (draft?.Dirty != true && draft?.CanRedo != true))
                draft = next == null ? null : new(next);
            else if (changedPad) draft?.Retarget(next!.Profile.GamepadGuid);
            if (changedTarget || changedPad || (next == null && pick != null)) dialog?.Close();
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
            string state = retrying ? T("Reconnecting…") : T("Offline");
            AgentBadge.Text = state + " · " + (draft == null ? T("Preview") : T("Local draft"));
            SetConnection(retrying ? "Connecting" : "Disconnected", $"{state}\n{T(error)}\n{T("Retrying automatically.")}");
            AgentState.Text = T(error);
            DeviceState.Text = draft == null ? T("Sample profile") : T("Editing paused");
        }
        else
        {
            var status = next.Status;
            string reason = status.Reason switch
            {
                "foreground" => T("foreground app"),
                "fullscreen" => T("full screen"),
                "capture" => T("capture"),
                "desktop" => T("desktop locked"),
                _ => T("no output")
            };
            string desktop = status.Suspended ? $"{T("paused")} ({reason})" :
                status.Effective ? T("active") : status.Manual ? T("enabled, waiting") : T("disabled");
            if (rebuild)
            {
                failedAttempts = 0;
                string mode = next.Mode == "service" ? T("Service connected") : T("Agent connected · Manual startup");
                string access = next.Apply ? T("Direct editing") : next.Editor ? T("Local draft") : T("Update the agent to capture and validate");
                SetConnection("Connected", $"{mode}\n{T("Agent")} {next.Agent} · {next.Sdl}\nPID {next.Pid} · {T("Revision")} {next.Revision}\n{access}");
            }
            AgentBadge.Text = next.ProfileFallback ? T("Built-in profile · Read only") : $"{T("Agent")} {next.Agent} · {next.Sdl}";
            if (Environment.TickCount64 < savedUntil) AgentBadge.Text = $"{T("Saved and applied")} · {T("Revision")} {next.Revision}";
            AgentState.Text = $"{T("Desktop")} {desktop} · Shift {(status.Shift ? T("active") : T("inactive"))}";
            DeviceState.Text = status.Device ?? T("No gamepad");
        }
        DeviceState.ToolTip = DeviceState.Text;
    }
}
