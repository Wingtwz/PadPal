using System.Text.Json;
using System.Text.Json.Nodes;

namespace PadPal;

// Store complete snapshots so editing one binding preserves every unedited property.
internal sealed class ProfileDraft
{
    private readonly List<AppliedProfile> history;
    private readonly AppliedProfile original;
    private int index;
    internal AppliedProfile Current => history[index];
    internal bool Dirty => Current.Json != original.Json;
    internal bool CanUndo => index > 0;
    internal bool CanRedo => index + 1 < history.Count;
    internal string Source { get; }

    internal string? Instance { get; }
    internal long Revision { get; }
    internal ProfileDraft(AgentInfo agent) : this(agent.Profile)
    {
        Instance = agent.Instance;
        Revision = agent.Revision;
    }

    internal ProfileDraft(AppliedProfile profile)
    {
        Source = profile.Json;
        original = Snapshot(JsonNode.Parse(Source)!.AsObject());
        history = [original];
    }

    private static AppliedProfile Snapshot(JsonObject root)
    {
        // Keep Source intact for revision checks. Save legacy pairs as a single button.
        if (root["shift"]?["modifier"] is JsonArray buttons)
            root["shift"]!["modifier"] = buttons[0]!.GetValue<string>();
        return AppliedProfile.Parse(JsonSerializer.SerializeToElement(root));
    }

    internal void Step(int delta) => index = Math.Clamp(index + delta, 0, history.Count - 1);

    internal void Edit(Action<JsonObject> edit)
    {
        var root = JsonNode.Parse(Current.Json)!.AsObject();
        edit(root);
        var next = Snapshot(root);
        if (next.Json == Current.Json) return;
        history.RemoveRange(index + 1, history.Count - index - 1);
        history.Add(next);
        if (history.Count > 64) history.RemoveAt(0);
        index = history.Count - 1;
    }

    internal void SetShortcut(bool shift, IReadOnlyList<string> codes, int holdMs) => Edit(root =>
    {
        if (shift)
        {
            root["shift"]!["modifier"] = codes.Single();
            return;
        }
        var desktop = root["desktop"]!.AsObject();
        desktop["toggle"] = JsonSerializer.SerializeToNode(codes);
        if (holdMs != Current.ToggleHoldMs)
        {
            if (holdMs == AppliedProfile.DefaultToggleHoldMs) desktop.Remove("toggleHoldMs");
            else desktop["toggleHoldMs"] = holdMs;
        }
    });

    internal void RestoreBase() => Replace(AppliedProfile.Base);

    internal void Replace(AppliedProfile profile)
    {
        var settings = JsonNode.Parse(profile.Json)!.AsObject();
        Edit(root =>
        {
            if (JsonNode.DeepEquals(root, settings)) return;
            root.Clear();
            foreach (var item in settings) root[item.Key] = item.Value?.DeepClone();
        });
    }

    internal void Bind(int layer, string id, PadAction? action) => Edit(root =>
    {
        var map = root[layer == 1 ? "desktop" : "shift"]!["bindings"]!.AsObject();
        var key = map.Select(p => p.Key).FirstOrDefault(k => AppliedProfile.Id(k) == id) ?? AppliedProfile.Code(id);
        if (action == null) { map.Remove(key); return; }
        map[key] = action.Kind switch
        {

            "Keyboard" => new JsonObject
            {
                ["type"] = "keyboard", ["keys"] = JsonSerializer.SerializeToNode(action.Value.Split('+', StringSplitOptions.TrimEntries)),
                ["mode"] = action.Mode == "Hold" ? "hold" : "tap"
            },
            "Mouse" => new JsonObject
            {
                ["type"] = "mouse",
                ["button"] = action.Value switch { "Right click" => "right", "Middle click" => "middle", _ => "left" }
            },
            "Open virtual keyboard" => new JsonObject { ["type"] = "onScreenKeyboard" },
            _ => throw new ArgumentException(T("Unknown action"))
        };
    });

    internal void Stick(string id, string role) => Edit(root =>
    {
        var desktop = root["desktop"]!.AsObject();
        string side = id == "LeftStick" ? "left" : "right";
        string? previous = new[] { "cursor", "scroll" }.FirstOrDefault(k => (string?)desktop[k]?["stick"] == side);
        if (role == "Unassigned")
        {
            if (previous != null) desktop.Remove(previous);
            root["dedicatedSticks"] = false;
            return;
        }
        string target = role == "Cursor" ? "cursor" : "scroll";
        if (target == previous) return;
        // A role is unique. Swap the two roles when both sticks are occupied.
        if (previous != null)
        {
            if (desktop[target] != null) desktop[previous]!["stick"] = side == "left" ? "right" : "left";
            else desktop.Remove(previous);
        }
        desktop[target] ??= JsonNode.Parse(AppliedProfile.Base.Json)!["desktop"]![target]!.DeepClone();
        desktop[target]!["stick"] = side;
        if (desktop["cursor"] != null && desktop["scroll"] != null && JsonNode.Parse(Source)!["dedicatedSticks"]?.GetValue<bool>() == true)
            root["dedicatedSticks"] = true;
    });
}
