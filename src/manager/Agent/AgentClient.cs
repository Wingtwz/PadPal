using Microsoft.Win32.SafeHandles;
using System.Buffers.Binary;
using System.ComponentModel;
using System.Diagnostics;
using System.IO;
using System.IO.Pipes;
using System.Runtime.InteropServices;
using System.Text;
using System.Text.Json;

namespace PadPal;

internal enum PadModel { Generic, SwitchPro, XboxOne, XboxSeries, DualShock4, DualSense, Xbox360, DualShock3, DualSenseEdge }

internal static class PadLabels
{
    internal static bool IsPlayStation(this PadModel model) =>
        model is PadModel.DualShock3 or PadModel.DualShock4 or PadModel.DualSense or PadModel.DualSenseEdge;

    // Keep profile IDs independent of the localized names and physical button positions.
    internal static string Label(this PadModel model, string id) => id switch
    {
        "L3" when !model.IsPlayStation() => "LS",
        "R3" when !model.IsPlayStation() => "RS",
        "Back" => model switch
        {
            PadModel.Xbox360 => "Back",
            PadModel.XboxOne or PadModel.XboxSeries => T("View"),
            PadModel.DualShock4 => "Share",
            PadModel.DualSense or PadModel.DualSenseEdge => T("Create"),
            PadModel.SwitchPro => "−",
            _ => "Select"
        },
        "Start" => model switch
        {
            PadModel.XboxOne or PadModel.XboxSeries => T("Menu"),
            PadModel.DualShock4 => "Options",
            PadModel.DualSense or PadModel.DualSenseEdge => T("Options"),
            PadModel.SwitchPro => "+",
            _ => "Start"
        },
        "Guide" => model switch
        {
            PadModel.Xbox360 => T("Xbox Guide"),
            PadModel.XboxOne or PadModel.XboxSeries => "Xbox",
            PadModel.SwitchPro => "HOME",
            _ when model.IsPlayStation() => "PS",
            _ => T("Guide")
        },
        "Capture" when model == PadModel.XboxSeries => T("Share"),
        "Capture" when model is PadModel.DualSense or PadModel.DualSenseEdge => T("Mic mute"),
        _ when id.StartsWith("button:") => "B" + id[7..],
        _ when model.IsPlayStation() => id switch
        {
            "A" => "×", "B" => "○", "X" => "□", "Y" => "△",
            "LB" => "L1", "RB" => "R1", "LT" => "L2", "RT" => "R2",
            _ => T(id)
        },
        _ when model == PadModel.SwitchPro => id switch
        {
            "A" => "B", "B" => "A", "X" => "Y", "Y" => "X",
            "LB" => "L", "RB" => "R", "LT" => "ZL", "RT" => "ZR",
            _ => T(id)
        },
        _ => T(id)
    };

    internal static string ControlName(this PadModel model, string id) => id switch
    {
        "LeftStick" => T("Left stick · movement"),
        "RightStick" => T("Right stick · movement"),
        "L3" => T("Left stick · click"),
        "R3" => T("Right stick · click"),
        "A" or "B" or "X" or "Y" or "LB" or "RB" or "LT" or "RT" => T(model.Label(id) + " button"),
        _ => model.Label(id)
    };
}

internal sealed record GamepadInfo(uint Id, string Name, bool Active, int Kind, int Buttons, int Axes, int Hats,
    int[] Mapped, int[] MappedAxes, bool Rumble, string[] Missing, ushort Vendor = 0, ushort Product = 0,
    string? Api = null, string? Guid = null)
{
    public string DisplayName => string.IsNullOrWhiteSpace(Api) ? Name : $"{Name} · {Api}";

    public PadModel Model => Vendor == 0x057e && Product == 0x2009 ? PadModel.SwitchPro :
        Vendor == 0x054c && Product == 0x0268 ? PadModel.DualShock3 :
        Vendor == 0x054c && Product == 0x0df2 ? PadModel.DualSenseEdge :
        Vendor == 0x054c && Product == 0x0ce6 ? PadModel.DualSense :
        Vendor == 0x054c && Product is 0x05c4 or 0x09cc or 0x0ba0 ? PadModel.DualShock4 :
        // This Xbox 360-compatible pad reports the Xbox One type through XInput.
        Vendor == 0x3537 && Product == 0x10c8 ? PadModel.Xbox360 :
        Vendor != 0x045e ? PadModel.Generic : Product switch
        {
            0x028e or 0x028f or 0x0291 or 0x02a9 or 0x0719 => PadModel.Xbox360,
            0x0b12 or 0x0b13 => PadModel.XboxSeries,
            0x02d1 or 0x02dd or 0x02ea or 0x02e0 or 0x02fd or 0x0b20 => PadModel.XboxOne,
            // XInput can expose a shared ID for One and Series controllers.
            0x02ff when Name == "Xbox One Controller" =>
                Mapped.Contains(Array.IndexOf(AppliedProfile.StandardButtons, "Capture"))
                    ? PadModel.XboxSeries : PadModel.XboxOne,
            _ => PadModel.Generic
        };
}
internal sealed record GamepadSample(uint Id, int[] Pressed, short[] Standard, int[] Raw, short[] Values, int[] Directions);
internal sealed record MonitorRequest(uint? Selected = null, bool Pulse = false, bool InventoryOnly = false, bool Capture = false);
internal sealed record ValidationRequest(string Draft, Action<string?, string[]?> Complete, string? Instance = null, long? Revision = null, string? Guid = null);
internal sealed record MonitorFrame(GamepadInfo[] Devices, GamepadSample? Sample, string? Pulse, string? Error = null);
internal sealed record AgentStatus(bool Manual, bool Effective, bool Shift, bool Suspended, string? Reason, string? Device, string? Guid = null);
internal sealed record AgentInfo(string Instance, long Revision, int Pid, string Agent, string Sdl, string Mode,
    AgentStatus Status, AppliedProfile Profile, MonitorFrame? Frame = null, bool Editor = false, bool Apply = false, bool ProtectedDesktops = false, bool? CustomSdl = null, bool ProfileFallback = false, bool UnsafeCustomSdl = false);

internal sealed partial class AgentClient : IDisposable
{
    private const int Version = 2;
    private const int MaxFrameBytes = 512 * 1024;
    private const int MaxProfileBytes = 256 * 1024;
    private const string AgentFile = "PadPal-Agent.exe";
    private readonly NamedPipeClientStream pipe;
    private readonly int pid;
    private readonly bool service;
    private int sequence;
    private static readonly JsonSerializerOptions Wire = new()
    {
        Encoder = System.Text.Encodings.Web.JavaScriptEncoder.UnsafeRelaxedJsonEscaping
    };
    private static readonly JsonSerializerOptions Json = new(JsonSerializerDefaults.Web)
    {
        RespectRequiredConstructorParameters = true
    };

    [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    private static extern SafePipeHandle CreateFileW(string path, uint access, uint share, IntPtr security,
        uint disposition, uint flags, IntPtr template);
    [DllImport("kernel32.dll")]
    private static extern bool GetNamedPipeServerProcessId(SafePipeHandle pipe, out int pid);
    [DllImport("kernel32.dll", CharSet = CharSet.Unicode)]
    private static extern bool QueryFullProcessImageNameW(SafeProcessHandle process, uint flags, StringBuilder path, ref int length);
    [DllImport("kernel32.dll")]
    private static extern SafeProcessHandle OpenProcess(uint access, bool inherit, int pid);
    [DllImport("advapi32.dll")]
    private static extern bool OpenProcessToken(SafeProcessHandle process, uint access, out SafeAccessTokenHandle token);
    [DllImport("advapi32.dll")]
    private static extern bool GetTokenInformation(SafeAccessTokenHandle token, int kind, out int value, int size, out int written);

    public AgentClient()
    {
        using var current = Process.GetCurrentProcess();
        int session = current.SessionId;
        // Read/write data + synchronize. Overlapped I/O, SECURITY_IDENTIFICATION only.
        var handle = CreateFileW($@"\\.\pipe\PadPal.Agent.{session}", 0x100003, 0, IntPtr.Zero,
            3, 0x40000000 | 0x100000 | 0x10000, IntPtr.Zero);
        if (handle.IsInvalid) throw new Win32Exception(Marshal.GetLastWin32Error());
        try
        {
            if (!GetNamedPipeServerProcessId(handle, out pid))
                throw new UnauthorizedAccessException();
            service = VerifyServer(pid, session);
            pipe = new NamedPipeClientStream(PipeDirection.InOut, true, true, handle);
        }
        catch { handle.Dispose(); throw; }
    }

    private static bool VerifyServer(int pid, int session)
    {
        using var process = OpenProcess(0x1000, false, pid); // PROCESS_QUERY_LIMITED_INFORMATION
        var path = new StringBuilder(32768);
        int size = path.Capacity;
        if (process.IsInvalid || !QueryFullProcessImageNameW(process, 0, path, ref size))
            throw new UnauthorizedAccessException();
        using var peer = Process.GetProcessById(pid);
        if (peer.SessionId != session) throw new UnauthorizedAccessException();
        string image = path.ToString();
        string folder = Path.GetDirectoryName(image)!;
        if (!string.Equals(Path.GetFileName(image), AgentFile, StringComparison.OrdinalIgnoreCase))
            throw new UnauthorizedAccessException();

        // For SYSTEM the token may be inaccessible. Pin the protected installation to SCM.
        string? command = Microsoft.Win32.Registry.GetValue(
            @"HKEY_LOCAL_MACHINE\SYSTEM\CurrentControlSet\Services\PadPal", "ImagePath", null) as string;
        if (string.Equals(Path.GetDirectoryName(folder), Environment.GetFolderPath(Environment.SpecialFolder.ProgramFiles),
                StringComparison.OrdinalIgnoreCase)
            && Path.GetFileName(folder).Equals("PadPal", StringComparison.OrdinalIgnoreCase)
            && command?.StartsWith($"\"{Path.Combine(folder, "PadPal-Service.exe")}\" --launch-agent ",
                StringComparison.OrdinalIgnoreCase) == true)
            return true;

        // A manual launch must be elevated and come from the application or a local build.
        bool trusted = string.Equals(image, Path.Combine(AppContext.BaseDirectory, AgentFile), StringComparison.OrdinalIgnoreCase);
#if DEBUG
        var root = Path.GetFullPath(Path.Combine(AppContext.BaseDirectory, "../../../../../target/"));
        trusted |= image.StartsWith(root, StringComparison.OrdinalIgnoreCase);
#endif
        if (!trusted || !OpenProcessToken(process, 8, out var token)) throw new UnauthorizedAccessException();
        using (token)
            if (!GetTokenInformation(token, 20, out int elevated, sizeof(int), out _) || elevated == 0)
                throw new UnauthorizedAccessException();
        return false;
    }

    private sealed record Reply(int Version, int Id, string Instance, long Revision, int Pid, string Agent,
        string Sdl, string Mode, string Result, AgentStatus? Status = null, JsonElement Profile = default, JsonElement Data = default, string? Error = null, bool Editor = false, bool Apply = false, bool ManagedEditor = false, bool ProtectedDesktops = false, bool? CustomSdl = null, bool ProfileFallback = false, bool UnsafeCustomSdl = false);

    private async Task<Reply> Request(string op, CancellationToken stop, uint? device = null, string? draft = null, bool capture = false, string? instance = null, long? revision = null, string? guid = null)
    {
        using var limit = CancellationTokenSource.CreateLinkedTokenSource(stop);
        limit.CancelAfter(TimeSpan.FromSeconds(3));
        var token = limit.Token;
        int id = ++sequence;
        var request = JsonSerializer.SerializeToUtf8Bytes(new { version = Version, id, op, device, draft, capture, instance, revision, guid }, Wire);
        if (request.Length > MaxFrameBytes) throw new InvalidDataException();
        byte[] prefix = new byte[4];
        BinaryPrimitives.WriteInt32LittleEndian(prefix, request.Length);
        await pipe.WriteAsync(prefix, token);
        await pipe.WriteAsync(request, token);
        await pipe.ReadExactlyAsync(prefix, token);
        int size = BinaryPrimitives.ReadInt32LittleEndian(prefix);
        if (size is <= 0 or > MaxFrameBytes) throw new InvalidDataException();
        byte[] data = new byte[size];
        await pipe.ReadExactlyAsync(data, token);
        var reply = JsonSerializer.Deserialize<Reply>(data, Json) ?? throw new InvalidDataException();
        if (reply.Version != Version || reply.Result == "ERR_VERSION") throw new NotSupportedException();
        if (reply.Pid != pid || reply.Id != id || !Guid.TryParseExact(reply.Instance, "N", out _)
            || reply.Revision < 0 || reply.Mode != (service ? "service" : "manual")
            || string.IsNullOrEmpty(reply.Agent) || string.IsNullOrEmpty(reply.Sdl)
            || (reply.Result != "OK" && op != "Apply" && !(op is "Devices" or "Validate" && reply.Result == "ERR_OPERATION") && !(op == "Validate" && reply.Result == "ERR_PROFILE"))) throw new InvalidDataException();
        return reply;
    }

    // The launcher has no write access. The resident starts its own fixed
    // installation under the console user and keeps the process handle.
    internal async Task<bool> OpenEditor(CancellationToken stop)
    {
#if DEBUG
        // Keep local UI previews open across startup and agent reconnects.
        if (Environment.GetCommandLineArgs().Contains("--local-preview") || !File.Exists(SdlCheck.Helper)) return false;
#endif
        if (!service) return false;
        var hello = await Request("Hello", stop);
        if (!hello.ManagedEditor || hello.Apply) return false;
        var opened = await Request("OpenEditor", stop);
        // A read-only resident editor cannot Apply, but OpenEditor can still return our own PID.
        return opened.Instance == hello.Instance && opened.Data.TryGetInt32(out int child)
            && child > 0 && child != Environment.ProcessId;
    }

    private async Task<Reply> ReadProfile(Reply expected, CancellationToken stop)
    {
        var profile = await Request("GetProfile", stop);
        if (profile.Instance != expected.Instance || profile.Revision != expected.Revision ||
            profile.Profile.ValueKind != JsonValueKind.Object ||
            Encoding.UTF8.GetByteCount(profile.Profile.GetRawText()) > MaxProfileBytes)
            throw new InvalidDataException();
        return profile;
    }

    public async Task Watch(Action<AgentInfo> publish, CancellationToken stop, Func<MonitorRequest?>? monitor = null,
        Func<ValidationRequest?>? validate = null)
    {
        var hello = await Request("Hello", stop);
        var profile = await ReadProfile(hello, stop);
        var applied = AppliedProfile.Parse(profile.Profile);
        async Task<Reply> Read(string op, uint? device = null, bool capture = false)
        {
            var reply = await Request(op, stop, device, capture: capture);
            if (reply.Instance != hello.Instance || reply.Revision != profile.Revision ||
                (reply.Result == "OK" && reply.Status == null)) throw new InvalidDataException();
            return reply;
        }
        GamepadInfo[] devices = [];
        long refresh = 0;
        MonitorRequest? sent = null;
        string? error = null;
        while (!stop.IsCancellationRequested)
        {
            if (validate?.Invoke() is { } check)
            {
                if (Encoding.UTF8.GetByteCount(check.Draft) > MaxProfileBytes)
                    check.Complete(T("Profile exceeds 256 KiB."), null);
                else
                {
                    bool saving = check.Instance != null;
                    var result = await Request(saving ? "Apply" : "Validate", stop, draft: check.Draft,
                        instance: check.Instance, revision: check.Revision, guid: check.Guid);
                    if (saving && result.Result == "OK")
                    {
                        if (result.Instance != hello.Instance || result.Revision != profile.Revision + 1)
                            throw new InvalidDataException();
                        profile = await ReadProfile(result, stop);
                        if (!JsonElement.DeepEquals(profile.Profile, JsonSerializer.Deserialize<JsonElement>(check.Draft)))
                            throw new InvalidDataException();
                        applied = AppliedProfile.Parse(profile.Profile);
                        refresh = 0;
                    }
                    if (result.Instance != hello.Instance || result.Revision != profile.Revision) throw new InvalidDataException();
                    check.Complete(result.Result switch
                    {
                        "OK" => null,
                        "ERR_OPERATION" => T("Update the installed agent."),
                        "ERR_CONFLICT" => T("Profile changed. Draft retained."),
                        "ERR_EDITOR" => T("Select “Open PadPal” from the tray menu."),
                        "ERR_DEVICE" => T("The active gamepad does not support the selected shortcut or sticks."),
                        "ERR_SESSION" => T("Return to the unlocked desktop."),
                        "ERR_SAVE" => T("Could not replace the file. The previous profile is still active."),
                        "ERR_RELEASE" => T("Could not release inputs. Try again."),
                        _ => result.Error ?? T("Invalid profile.")
                    }, result.Data.ValueKind == JsonValueKind.Array ? result.Data.Deserialize<string[]>(Json) : null);
                }
            }
            var command = monitor?.Invoke();
            Reply? reply = null;
            MonitorFrame? frame = null;
            if (command != null)
            {
                if (command.InventoryOnly || Environment.TickCount64 >= refresh)
                {
                    reply = await Read("Devices");
                    error = reply.Result == "ERR_OPERATION" ? T("Update the agent to test the gamepad.") :
                        reply.Data.ValueKind != JsonValueKind.Array ? T("SDL detection error") : null;
                    devices = error == null ? reply.Data.Deserialize<GamepadInfo[]>(Json)! : [];
                    refresh = Environment.TickCount64 + 750;
                    if (reply.Status == null) reply = null;
                }
                var pad = devices.FirstOrDefault(d => d.Id == command.Selected)
                    ?? devices.FirstOrDefault(d => d.Active) ?? devices.FirstOrDefault();
                GamepadSample? sample = null;
                string? pulse = null;
                if (!command.InventoryOnly && pad != null)
                {
                    reply = await Read("Monitor", pad.Id, command.Capture);
                    sample = reply.Data.Deserialize<GamepadSample>(Json);
                    if (sample == null) { devices = []; refresh = 0; }
                    else if (sample.Id != pad.Id) throw new InvalidDataException();
                    else if (command.Pulse && !ReferenceEquals(sent, command) && pad.Id == command.Selected && ReferenceEquals(monitor?.Invoke(), command))
                    {
                        sent = command;
                        reply = await Read("RumbleTest", pad.Id);
                        pulse = reply.Data.GetString();
                    }
                }
                frame = new(devices, sample, pulse, error);
            }
            else refresh = 0;
            reply ??= await Read("Status");
            if (applied.GamepadGuid != reply.Status!.Guid)
            {
                applied = AppliedProfile.Parse(profile.Profile, reply.Status.Guid);
                refresh = 0;
            }
            publish(new(reply.Instance, reply.Revision, pid, reply.Agent, reply.Sdl, reply.Mode, reply.Status!, applied, frame, hello.Editor, hello.Apply, hello.ProtectedDesktops, hello.CustomSdl, hello.ProfileFallback, hello.UnsafeCustomSdl));
            await Task.Delay(command?.InventoryOnly == true ? 850 : frame?.Sample == null ? 400 : 12, stop);
        }
    }

    public void Dispose() => pipe.Dispose();
}
