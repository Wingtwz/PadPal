using System.Text.Json;

namespace DesktopController;

internal record PadAction(string Kind, string Value, string Mode = "Mantener", double DeadZone = 20, double Speed = 900, double Acceleration = 1);

// Read-only projection. Rust owns validation and the original JSON remains intact.
internal sealed class AppliedProfile
{
    private static readonly Lazy<AppliedProfile> EmbeddedBase = new(() =>
    {
        using var stream = typeof(AppliedProfile).Assembly.GetManifestResourceStream("DesktopController.Base.json")!;
        using var document = JsonDocument.Parse(stream);
        return Parse(document.RootElement);
    });

    internal static AppliedProfile Base => EmbeddedBase.Value;

    internal static readonly IReadOnlyDictionary<string, string> MediaKeys = new Dictionary<string, string>
    {
        ["Reproducir / Pausar"] = "MediaPlayPause",
        ["Pista anterior"] = "MediaPreviousTrack",
        ["Pista siguiente"] = "MediaNextTrack",
        ["Detener"] = "MediaStop",
        ["Silenciar / Activar sonido"] = "VolumeMute",
        ["Subir volumen"] = "VolumeUp",
        ["Bajar volumen"] = "VolumeDown",
        ["Navegar atrás"] = "BrowserBack",
        ["Navegar adelante"] = "BrowserForward"
    };

    private static PadAction ReadKeyboard(JsonElement action)
    {
        var keys = action.GetProperty("keys");
        bool tap = action.GetProperty("mode").GetString() == "tap";
        if (tap && keys.GetArrayLength() == 1)
            foreach (var (label, code) in MediaKeys)
                if (code.Equals(keys[0].GetString()?.Trim(), StringComparison.OrdinalIgnoreCase))
                    return new("Multimedia", label, "Pulsación");
        return new("Teclado", string.Join("+", keys.EnumerateArray().Select(key => key.GetString())),
            tap ? "Pulsación" : "Mantener");
    }

    internal required string Json { get; init; }
    internal bool VibrateOnToggle { get; init; }
    internal required bool DesktopOnStart { get; init; }
    internal bool PauseOnFullscreen { get; init; }
    internal bool ExcludeBrowsers { get; init; } = true;
    internal required bool ShiftEnabled { get; init; }
    internal required string[] Modifier { get; init; }
    internal required string[] Shortcut { get; init; }
    internal const int DefaultToggleHoldMs = 700;
    internal int ToggleHoldMs { get; init; } = DefaultToggleHoldMs;

    internal static string ShortcutLabel(IReadOnlyList<string> codes) => codes.Count == 0
        ? T("Sin asignar") : string.Join(" + ", codes.Select(code => T(Id(code))));

    internal bool IsReserved(string id) =>
        Modifier.Any(code => Id(code) == id) || (Shortcut.Length == 1 && Id(Shortcut[0]) == id);

    internal string? ShortcutError(bool shift, IReadOnlyList<string> codes)
    {
        var other = shift ? Shortcut : Modifier;
        foreach (var code in codes)
        {
            var id = Id(code);
            if (other.Any(button => Id(button) == id))
                return "Escritorio y Shift deben usar botones diferentes.";
            if ((shift || codes.Count == 1) && (Actions.ContainsKey((1, id)) || Actions.ContainsKey((2, id))))
                return shift ? "El modificador de Shift debe quedar libre de otras asignaciones." :
                    "Este botón ya tiene una acción. Añade otro botón o elige uno libre.";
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
        "pad:misc1" => "Captura",
        "pad:touchpad" => "Panel táctil",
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
        _ => id ?? "Sin asignar"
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

    internal static AppliedProfile Parse(JsonElement root)
    {
        if (root.GetProperty("version").GetInt32() != 1) throw new NotSupportedException();
        var desktop = root.GetProperty("desktop");
        var shift = root.GetProperty("shift");
        var profile = new AppliedProfile
        {
            Json = root.GetRawText(),
            VibrateOnToggle = !desktop.TryGetProperty("vibrateOnToggle", out var vibration) || vibration.GetBoolean(),
            DesktopOnStart = desktop.GetProperty("enabled").GetBoolean(),
            PauseOnFullscreen = root.TryGetProperty("pauseOnFullscreen", out var games) && games.GetBoolean(),
            ExcludeBrowsers = !root.TryGetProperty("excludeBrowsers", out var browsers) || browsers.GetBoolean(),
            ShiftEnabled = shift.GetProperty("enabled").GetBoolean(),
            Modifier = !shift.TryGetProperty("modifier", out var modifier) || modifier.ValueKind == JsonValueKind.Null
                ? [] : modifier.ValueKind == JsonValueKind.Array
                    ? modifier.Deserialize<string[]>()! : [modifier.GetString()!],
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
                    "onScreenKeyboard" => new("Teclado en pantalla", "Teclado"),
                    "mouse" => new("Ratón", action.GetProperty("button").GetString() switch { "left" => "Clic izq.", "middle" => "Clic central", _ => "Clic derecho" }),
                    _ => throw new NotSupportedException()
                };
            }
        foreach (var property in new[] { "cursor", "scroll" })
        {
            if (!desktop.TryGetProperty(property, out var stick) || stick.ValueKind == JsonValueKind.Null) continue;
            var id = stick.GetProperty("stick").GetString() == "right" ? "RightStick" : "LeftStick";
            profile.Actions[(1, id)] = new("Stick", property == "scroll" ? "Desplazar" : "Cursor",
                DeadZone: stick.GetProperty("deadZone").GetDouble() * 100, Speed: stick.GetProperty("speed").GetDouble(),
                Acceleration: stick.GetProperty("acceleration").GetDouble());
        }
        return profile;
    }
}
