using System.Text.Json;

namespace PadPal;

internal record PadAction(string Kind, string Value, string Mode = "Hold", double DeadZone = 20, double Speed = 900, double Acceleration = 1);

// Read-only projection. Rust owns validation and the original JSON remains intact.
internal sealed class AppliedProfile
{
    private static readonly Lazy<AppliedProfile> EmbeddedBase = new(() =>
    {
        using var stream = typeof(AppliedProfile).Assembly.GetManifestResourceStream("PadPal.Base.json")!;
        using var document = JsonDocument.Parse(stream);
        return Parse(document.RootElement);
    });

    internal static AppliedProfile Base => EmbeddedBase.Value;

    internal static readonly IReadOnlyDictionary<string, string> MediaKeys = new Dictionary<string, string>
    {
        ["Play / Pause"] = "MediaPlayPause",
        ["Previous track"] = "MediaPreviousTrack",
        ["Next track"] = "MediaNextTrack",
        ["Stop"] = "MediaStop",
        ["Mute / Unmute"] = "VolumeMute",
        ["Volume up"] = "VolumeUp",
        ["Volume down"] = "VolumeDown",
        ["Browser back"] = "BrowserBack",
        ["Browser forward"] = "BrowserForward"
    };

    internal static string KeyboardLabel(string value) => string.Join(" + ",
        value.Split('+', StringSplitOptions.TrimEntries).Select(token =>
            MediaKeys.FirstOrDefault(pair => pair.Value.Equals(token, StringComparison.OrdinalIgnoreCase)).Key
                is string label ? T(label) : token));

    private static PadAction ReadKeyboard(JsonElement action)
    {
        var keys = action.GetProperty("keys");
        bool tap = action.GetProperty("mode").GetString() == "tap";

        return new("Keyboard", string.Join("+", keys.EnumerateArray().Select(key => key.GetString())),
            tap ? "Tap" : "Hold");
    }

    internal required string Json { get; init; }
    internal bool VibrateOnToggle { get; init; }
    internal required bool DesktopOnStart { get; init; }
    internal bool PauseOnFullscreen { get; init; }
    internal bool ExcludeBrowsers { get; init; } = true;
    internal int? ShiftKey { get; init; }
    internal required bool ShiftEnabled { get; init; }
    internal string? Modifier { get; init; }
    internal string[] ShortcutCodes(bool shift) => shift ? (Modifier == null ? [] : [Modifier]) : Shortcut;
    internal required string[] Shortcut { get; init; }
    internal const int DefaultToggleHoldMs = 700;
    internal int ToggleHoldMs { get; init; } = DefaultToggleHoldMs;

    internal static string ShortcutLabel(IReadOnlyList<string> codes, PadModel model = PadModel.Generic) => codes.Count == 0
        ? T("Unassigned") : string.Join(" + ", codes.Select(code => T(model.Label(Id(code)))));

    internal bool IsReserved(string id) =>
        (Modifier != null && Id(Modifier) == id) || (Shortcut.Length == 1 && Id(Shortcut[0]) == id);

    internal string? ShortcutError(bool shift, IReadOnlyList<string> codes)
    {
        if (shift && codes.Count > 1) return "Choose one button for Shift.";
        var other = ShortcutCodes(!shift);
        foreach (var code in codes)
        {
            var id = Id(code);
            if (other.Any(button => Id(button) == id))
                return "Desktop and Shift must use different buttons.";
            if ((shift || codes.Count == 1) && (Actions.ContainsKey((1, id)) || Actions.ContainsKey((2, id))))
                return shift ? "A layer shortcut control is also assigned to an action." :
                    "This button has an action. Add another button or choose an unassigned one.";
        }
        return null;
    }
    internal Dictionary<(int, string), PadAction> Actions { get; } = new();

    internal static string Id(string? id) => id switch
    {
        "pad:a" => "A",
        "pad:b" => "B",
        "pad:x" => "X",
        "pad:y" => "Y",
        "pad:leftshoulder" => "LB",
        "pad:rightshoulder" => "RB",
        "padaxis:lefttrigger:+" => "LT",
        "padaxis:righttrigger:+" => "RT",
        "pad:back" => "Back",
        "pad:start" => "Start",
        "pad:guide" => "Guide",
        "pad:leftstick" => "L3",
        "pad:rightstick" => "R3",
        "pad:misc1" => "Capture",
        "pad:touchpad" => "Touchpad",
        "pad:misc2" => "M2",
        "pad:misc3" => "M3",
        "pad:misc4" => "M4",
        "pad:misc5" => "M5",
        "pad:misc6" => "M6",
        "pad:paddle1" or "pad:rightpaddle1" => "R4",
        "pad:paddle2" or "pad:leftpaddle1" => "L4",
        "pad:paddle3" or "pad:rightpaddle2" => "R5",
        "pad:paddle4" or "pad:leftpaddle2" => "L5",
        "pad:dpup" => "Up",
        "pad:dpdown" => "Down",
        "pad:dpleft" => "Left",
        "pad:dpright" => "Right",
        _ => id ?? "Unassigned"
    };

    private static readonly string[] Controls = [
        "a", "b", "x", "y", "back", "guide", "start", "leftstick", "rightstick", "leftshoulder", "rightshoulder",
        "dpup", "dpdown", "dpleft", "dpright", "misc1", "paddle1", "paddle2", "paddle3", "paddle4",
        "touchpad", "misc2", "misc3", "misc4", "misc5", "misc6"
    ];
    internal static readonly string[] StandardButtons = Controls.Select(c => Id("pad:" + c)).ToArray();
    internal static string Code(string id) => id switch
    {
        "LT" => "padaxis:lefttrigger:+",
        "RT" => "padaxis:righttrigger:+",
        _ => Array.IndexOf(StandardButtons, id) is var i && i >= 0 ? "pad:" + Controls[i] : id
    };

    internal string? GamepadGuid { get; private init; }
    internal bool HasCustomization { get; private init; }
    internal string? ActiveKey { get; private init; }

    internal static AppliedProfile Parse(JsonElement root, string? guid = null)
    {
        if (root.GetProperty("version").GetInt32() != 1) throw new NotSupportedException();
        var copy = default(JsonElement);
        bool exists = guid != null && root.TryGetProperty("customizations", out var copies)
            && copies.TryGetProperty(guid, out copy);
        bool enabled = exists && copy.GetProperty("enabled").GetBoolean();
        var layers = enabled ? copy : root;
        var desktop = layers.GetProperty("desktop");
        var shift = layers.GetProperty("shift");
        var profile = new AppliedProfile
        {
            Json = root.GetRawText(),
            GamepadGuid = guid,
            HasCustomization = exists,
            ActiveKey = enabled ? guid : null,
            VibrateOnToggle = !desktop.TryGetProperty("vibrateOnToggle", out var vibration) || vibration.GetBoolean(),
            DesktopOnStart = desktop.GetProperty("enabled").GetBoolean(),
            PauseOnFullscreen = root.TryGetProperty("pauseOnFullscreen", out var games) && games.GetBoolean(),
            ExcludeBrowsers = !root.TryGetProperty("excludeBrowsers", out var browsers) || browsers.GetBoolean(),
            ShiftKey = shift.TryGetProperty("keyboardKey", out var keyCode) ? keyCode.Deserialize<int?>() : null,
            ShiftEnabled = shift.GetProperty("enabled").GetBoolean(),
            Modifier = !shift.TryGetProperty("modifier", out var modifier) || modifier.ValueKind == JsonValueKind.Null
                ? null : modifier.ValueKind == JsonValueKind.Array
                    ? modifier[0].GetString() : modifier.GetString(),
            Shortcut = desktop.GetProperty("toggle").Deserialize<string[]>()!,
            ToggleHoldMs = desktop.TryGetProperty("toggleHoldMs", out var hold) ? hold.GetInt32() : DefaultToggleHoldMs
        };
        foreach (var (layer, section) in new[] { (1, desktop), (2, shift) })
            foreach (var binding in section.GetProperty("bindings").EnumerateObject())
            {
                var action = binding.Value;
                profile.Actions[(layer, Id(binding.Name))] = action.GetProperty("type").GetString() switch
                {
                    "keyboard" => ReadKeyboard(action),
                    "onScreenKeyboard" => new("Open virtual keyboard", "Open virtual keyboard"),
                    "mouse" => new("Mouse", action.GetProperty("button").GetString() switch { "left" => "Left click", "middle" => "Middle click", _ => "Right click" }),
                    _ => throw new NotSupportedException()
                };
            }
        foreach (var property in new[] { "cursor", "scroll" })
        {
            if (!desktop.TryGetProperty(property, out var stick) || stick.ValueKind == JsonValueKind.Null) continue;
            var id = stick.GetProperty("stick").GetString() == "right" ? "RightStick" : "LeftStick";
            profile.Actions[(1, id)] = new("Stick", property == "scroll" ? "Scroll" : "Cursor",
                DeadZone: stick.GetProperty("deadZone").GetDouble() * 100, Speed: stick.GetProperty("speed").GetDouble(),
                Acceleration: stick.GetProperty("acceleration").GetDouble());
        }
        return profile;
    }
}
