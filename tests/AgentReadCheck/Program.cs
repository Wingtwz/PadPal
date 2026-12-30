using PadPal;
using System.Diagnostics;

Localization.English = false;

if (args is ["--paddles"])
{
    var draft = new ProfileDraft(AppliedProfile.Base);
    string[] ids = ["R4", "L4", "R5", "L5"];
    string[] aliases = ["rightpaddle1", "leftpaddle1", "rightpaddle2", "leftpaddle2"];
    for (int i = 0; i < ids.Length; i++)
    {
        string code = $"pad:paddle{i + 1}";
        string alias = "pad:" + aliases[i];
        if (AppliedProfile.StandardButtons[16 + i] != ids[i] || AppliedProfile.Code(ids[i]) != code ||
            AppliedProfile.Id(alias) != ids[i])
            throw new InvalidDataException($"Unexpected SDL mapping for {ids[i]}");
        draft.Bind(1, ids[i], new PadAction("Keyboard", "A"));
        draft.Edit(root =>
        {
            var bindings = root["desktop"]!["bindings"]!.AsObject();
            bindings[alias] = bindings[code]!.DeepClone();
            bindings.Remove(code);
        });
        draft.Bind(1, ids[i], new PadAction("Keyboard", "B"));
        draft.Bind(2, ids[i], new PadAction("Keyboard", "C"));
    }
    using var document = System.Text.Json.JsonDocument.Parse(draft.Current.Json);
    var reopened = AppliedProfile.Parse(document.RootElement);
    for (int i = 0; i < ids.Length; i++)
        if (reopened.Actions[(1, ids[i])].Value != "B" || reopened.Actions[(2, ids[i])].Value != "C" ||
            !document.RootElement.GetProperty("desktop").GetProperty("bindings").TryGetProperty("pad:" + aliases[i], out _))
            throw new InvalidDataException($"Lost binding for {ids[i]}");
    Console.WriteLine("PASS");
    return;
}

if (args is ["--dualsense"])
{
    var pad = new GamepadInfo(1, "Wireless Controller", true, 7, 17, 6, 1, [], [], true, [], 0x054c, 0x0ce6);
    foreach (var (product, expected) in new (ushort, PadModel)[] { (0x0268, PadModel.DualShock3), (0x0df2, PadModel.DualSenseEdge) })
    {
        var device = pad with { Product = product };
        if (device.Model != expected || !device.Model.IsPlayStation() ||
            (device with { Vendor = 0x1234 }).Model != PadModel.Generic ||
            AppliedProfile.ShortcutLabel(["pad:a", "pad:b", "pad:x", "pad:y"], device.Model) != "× + ○ + □ + △" ||
            device.Model.Label("Back") != (expected == PadModel.DualShock3 ? "Select" : "Crear"))
            throw new InvalidDataException($"Unexpected labels for {expected}");
    }
    if (pad.Model != PadModel.DualSense ||
        (pad with { Vendor = 0x1234 }).Model != PadModel.Generic ||
        AppliedProfile.ShortcutLabel(["pad:a", "pad:b", "pad:x", "pad:y"], pad.Model) != "× + ○ + □ + △" ||
        AppliedProfile.ShortcutLabel(["pad:back", "pad:misc1", "pad:touchpad"], pad.Model) != "Crear + Silenciar micrófono + Panel táctil" ||
        AppliedProfile.Code("Capture") != "pad:misc1")
        throw new InvalidDataException("Unexpected DualSense diagram or labels");
    return;
}

if (args is ["--dualshock4"])
{
    var pad = new GamepadInfo(1, "Wireless Controller", true, 5, 16, 6, 1, [], [], true, [], 0x054c, 0x05c4);
    if (pad.Model != PadModel.DualShock4 || (pad with { Product = 0x09cc }).Model != PadModel.DualShock4 ||
        (pad with { Product = 0x0ba0 }).Model != PadModel.DualShock4 ||
        (pad with { Product = 0x0ce6 }).Model != PadModel.DualSense ||
        (pad with { Vendor = 0x1234 }).Model != PadModel.Generic ||
        AppliedProfile.ShortcutLabel(["pad:a", "pad:b", "pad:x", "pad:y"], pad.Model) != "× + ○ + □ + △" ||
        AppliedProfile.ShortcutLabel(["pad:leftshoulder", "padaxis:righttrigger:+"], pad.Model) != "L1 + R2" ||
        AppliedProfile.Code("Touchpad") != "pad:touchpad")
        throw new InvalidDataException("Unexpected DualShock 4 diagram or labels");
    return;
}

if (args is ["--xbox-one"])
{
    var pad = new GamepadInfo(1, "Xbox One Controller", true, 3, 15, 6, 1, [], [], true, [], 0x045e, 0x02ff);
    if (pad.Model != PadModel.XboxOne || (pad with { Product = 0x02ea }).Model != PadModel.XboxOne ||
        (pad with { Product = 0x0b13 }).Model != PadModel.XboxSeries ||
        (pad with { Product = 0x0b12 }).Model != PadModel.XboxSeries ||
        (pad with { Product = 0x028e, Kind = 2 }).Model != PadModel.Xbox360 ||
        (pad with { Product = 0x0719 }).Model != PadModel.Xbox360 ||
        (pad with { Name = "XInput Controller #1", Vendor = 0x3537, Product = 0x10c8 }).Model != PadModel.Xbox360 ||
        (pad with { Vendor = 0x3537, Product = 0x10c9 }).Model != PadModel.Generic ||
        (pad with { Vendor = 0x1234, Product = 0x10c8 }).Model != PadModel.Generic ||
        PadModel.XboxSeries.Label("Capture") != "Compartir" ||
        AppliedProfile.Code("Capture") != "pad:misc1" ||
        (pad with { Mapped = [Array.IndexOf(AppliedProfile.StandardButtons, "Capture")] }).Model != PadModel.XboxSeries ||
        (pad with { Vendor = 0x1234 }).Model != PadModel.Generic)
        throw new InvalidDataException("Unexpected Xbox One detection");
    return;
}

if (args is ["--switch-pro"])
{
    var pad = new GamepadInfo(1, "Pro Controller", true, 8, 16, 6, 1, [], [], true, [], 0x057e, 0x2009);
    if (pad.Model != PadModel.SwitchPro || (pad with { Product = 0x2006 }).Model != PadModel.Generic ||
        (pad with { Vendor = 0x045e }).Model != PadModel.Generic ||
        AppliedProfile.ShortcutLabel(["pad:a", "pad:b", "pad:x", "pad:y"], pad.Model) != "B + A + Y + X" ||
        AppliedProfile.ShortcutLabel(["pad:leftshoulder", "pad:rightshoulder"], pad.Model) != "L + R" ||
        AppliedProfile.ShortcutLabel(["pad:a"]) != "A")
        throw new InvalidDataException("Unexpected Switch Pro diagram or labels");
    return;
}

if (args is ["--api"])
{
    var options = new System.Text.Json.JsonSerializerOptions(System.Text.Json.JsonSerializerDefaults.Web)
    {
        RespectRequiredConstructorParameters = true
    };
    const string legacy = """
        {"id":1,"name":"GameSir","active":true,"kind":3,"buttons":16,"axes":6,
         "hats":1,"mapped":[],"mappedAxes":[],"rumble":true,"missing":[]}
        """;
    var pad = System.Text.Json.JsonSerializer.Deserialize<GamepadInfo>(legacy, options)!;
    var hid = System.Text.Json.JsonSerializer.Deserialize<GamepadInfo>(legacy.Replace("\"id\":1", "\"id\":1,\"api\":\"HIDAPI\""), options)!;
    if (pad.DisplayName != pad.Name || hid.DisplayName != "GameSir · HIDAPI")
        throw new InvalidDataException("Unexpected gamepad API label");
    return;
}

if (args is ["--keyboard-picker"])
{
    [System.Runtime.InteropServices.DllImport("user32.dll")]
    static extern int GetKeyboardLayoutList(int count, [System.Runtime.InteropServices.Out] nint[] layouts);
    var handles = new nint[64];
    int count = GetKeyboardLayoutList(handles.Length, handles);
    if (count < 1) throw new InvalidDataException("No Windows keyboard layout");
    foreach (var handle in handles.Take(count))
    foreach (bool english in new[] { false, true })
    {
        var input = new WindowsKeyboard(handle);
        var layout = KeyboardLayout.Build(english, input);
        Console.WriteLine($"{handle:X} {input.Language} ISO={input.Iso} {string.Join(" ", layout.Where(k => k.Y is 1.3 or 3.3).Take(29).Select(k => k.Label))}");
        KeyboardKey Key(int vk) => layout.First(k => k.Vk == vk);
        void Check(bool ok)
        {
            if (!ok) throw new InvalidDataException("Keyboard selection failed");
        }
        Check(Key(20).Label == (english ? "Caps Lock" : "Bloq Mayús"));
        if ((handle & 0xffff) == 0x0c0a) Check(Key(192).Label == "Ñ" && input.Iso);
        Check(KeyboardLayout.Build(english, input, true).Any(k => k.X == 1.25 && k.Y == 4.3));
        Check(!KeyboardLayout.Build(english, input, false).Any(k => k.X == 1.25 && k.Y == 4.3));
        var retained = new KeyboardSelection();
        retained.Initialize(KeyboardLayout.Build(english, input, false), "Ctrl+Oem102");
        Check(retained.Value == "Ctrl+Oem102");
        Check(layout.All(k => k.X + k.Width <= 22.71 && k.Y + k.Height <= 7.61));
        var chord = new KeyboardSelection();
        chord.Click(Key(162));
        chord.Physical(67, []);
        Check(chord.Value == "Ctrl+C");
        chord.Physical(67, [162]);
        Check(chord.Value == "Ctrl+C");
        chord.Click(Key(163));
        Check(chord.Value == "C");
        chord.Physical(135, [160, 162]);
        Check(chord.Value == "Ctrl+Shift+F24");
        chord.Initialize(layout, "Ctrl+NumLock");
        Check(chord.Highlight(Key(144)) && chord.Value == "Ctrl+NumLock");
        chord.Clear();
        Check(!chord.CanAccept);
        chord.Click(Key(65));
        chord.Click(Key(66));
        chord.Click(Key(162));
        Check(chord.Value == "Ctrl+A+B");
        chord.Click(Key(65));
        Check(chord.Value == "Ctrl+B");
        chord.Clear();
        chord.Physical(66, [162, 65, 66]);
        Check(chord.Value == "Ctrl+A+B");
        chord.Physical(113, [112, 113]);
        Check(chord.Value == "F1+F2");
        chord.Initialize(layout, "Ctrl+A+B+VolumeUp");
        Check(chord.Value == "Ctrl+A+B+VolumeUp");
        chord.Clear();
        foreach (int vk in new[] { 162, 65, 66, 67, 68, 69 }) chord.Click(Key(vk));
        Check(chord.LimitReached && chord.Value == "Ctrl+A+B+C+D");
        chord.Click(Key(68));
        chord.Click(Key(69));
        Check(!chord.LimitReached && chord.Value == "Ctrl+A+B+C+E");
        chord.Clear();
        chord.Physical(68, [162, 65, 66, 67]);
        chord.Physical(69, [162, 65, 66, 67, 68]);
        Check(chord.LimitReached && chord.Value == "Ctrl+A+B+C+D");
        chord.Initialize(layout, "Ctrl+A+B+C+D+E");
        Check(!chord.CanAccept && chord.Value == "Ctrl+A+B+C+D+E");
        chord.Click(Key(69));
        Check(chord.CanAccept && !chord.LimitReached);
        var draft = new ProfileDraft(AppliedProfile.Base);
        draft.Bind(1, "A", new("Keyboard", chord.Value, "Hold"));
        Check(draft.Current.Actions[(1, "A")].Value == chord.Value);
        foreach (string media in AppliedProfile.MediaKeys.Values)
        {
            draft.Bind(1, "A", new("Keyboard", media, "Tap"));
            Check(draft.Current.Actions[(1, "A")] == new PadAction("Keyboard", media, "Tap"));
        }
    }
    Console.WriteLine("PASS");
    return;
}

if (args is ["--import-profile", var helperPath, var importFile])
{
    var draft = new ProfileDraft(AppliedProfile.Base);
    var original = draft.Current;
    var (profile, partial) = await ProfileImport.Read(Path.GetFullPath(helperPath), importFile, original.Json);
    if (partial || !System.Text.Json.Nodes.JsonNode.DeepEquals(
        System.Text.Json.Nodes.JsonNode.Parse(profile.Json), System.Text.Json.Nodes.JsonNode.Parse(File.ReadAllText(importFile))))
        throw new InvalidDataException("Profile changed during import");
    draft.Replace(profile);
    draft.Step(-1);
    if (draft.Current != original) throw new InvalidDataException("Undo import");
    string sample = Path.GetTempFileName();
    try
    {
        await File.WriteAllTextAsync(sample, """{"desktop":{"enabled":false,"toggleHoldMs":0}}""");
        var (mixed, recovered) = await ProfileImport.Read(Path.GetFullPath(helperPath), sample, original.Json);
        draft.Replace(mixed);
        if (!recovered || draft.Current.DesktopOnStart || draft.Current.ToggleHoldMs != original.ToggleHoldMs)
            throw new InvalidDataException("Partial import");
        draft.Step(-1);
        if (draft.Dirty || !draft.CanRedo) throw new InvalidDataException("Undo partial import");
        draft.Step(1);
        if (draft.Current.DesktopOnStart) throw new InvalidDataException("Redo partial import");
    }
    finally { File.Delete(sample); }
    Console.WriteLine("PASS");
    return;
}

if (args is ["--editor-handoff"])
{
    await AgentClient.CheckEditorHandoff();
    Console.WriteLine("PASS");
    return;
}

if (args is ["--verify-installed", var profileFile, var expectedSdl])
{
    var expected = System.Text.Json.Nodes.JsonNode.Parse(File.ReadAllText(profileFile));
    using var client = new AgentClient();
    using var timeout = new CancellationTokenSource(TimeSpan.FromSeconds(8));
    bool verified = false;
    try
    {
        await client.Watch(info =>
        {
            Console.WriteLine($"PID {info.Pid}, {info.Mode}, {info.Sdl}, protected={info.ProtectedDesktops}, device={info.Status.Device}");
            if (info.Mode != "service" || info.Sdl != expectedSdl ||
                !System.Text.Json.Nodes.JsonNode.DeepEquals(expected, System.Text.Json.Nodes.JsonNode.Parse(info.Profile.Json)))
                throw new InvalidDataException("Unexpected service profile or SDL version");
            verified = true;
            timeout.Cancel();
        }, timeout.Token);
    }
    catch (OperationCanceledException) when (verified) { }
    if (!verified) throw new InvalidDataException("No service reply");
    Console.WriteLine("PASS");
    return;
}

if (args is ["--language"])
{
    foreach (bool english in new[] { false, true, false })
    {
        Localization.English = english;
        void Expect(string actual, string en, string es)
        {
            if (actual != (english ? en : es))
                throw new InvalidDataException($"Unexpected translation: {actual}");
        }
        Expect(T("PadPal license"), "PadPal license", "Licencia de PadPal");
        Expect(T("Source code on GitHub"), "Source code on GitHub", "Código fuente en GitHub");
        Expect(T("Open licenses folder"), "Open licenses folder", "Abrir carpeta de licencias");
        Expect(T("Enable layer when PadPal starts"), "Enable layer when PadPal starts", "Activar la capa al iniciar PadPal");
        Expect(T("Import profile"), "Import profile", "Importar perfil");
        Expect(T("Capture shortcut"), "Capture shortcut", "Capturar combinación");
        Expect(T("Run the PadPal installer to install or repair the Windows service."),
            "Run the PadPal installer to install or repair the Windows service.",
            "Ejecuta el instalador de PadPal para instalar o reparar el servicio de Windows.");
        Expect(T("Manager"), "Manager", "Manager");
        Expect(T("Gamepad"), "Gamepad", "Mando");
        Expect(T("Start service"), "Start service", "Iniciar");
        Expect(T("Save and apply"), "Save and apply", "Guardar y aplicar");
        Expect(ThemeLabel("Lavanda"), "Lavender", "Lavanda");
        void CheckButtons(PadModel model, string en, string es)
        {
            string[] codes = ["pad:back", "pad:start", "pad:guide", "pad:leftstick", "pad:rightstick"];
            Expect(AppliedProfile.ShortcutLabel(codes, model), en, es);
            foreach (var id in new[] { "Back", "Start", "Guide", "Capture" })
                if (model.ControlName(id) != model.Label(id))
                    throw new InvalidDataException($"Inconsistent {model} label for {id}");
            Expect(model.ControlName("L3"), "Left stick · click", "Stick izquierdo · clic");
            Expect(model.ControlName("LeftStick"), "Left stick · movement", "Stick izquierdo · movimiento");
        }
        CheckButtons(PadModel.Generic, "Select + Start + Guide + LS + RS", "Select + Start + Guía + LS + RS");
        CheckButtons(PadModel.Xbox360, "Back + Start + Xbox Guide + LS + RS", "Back + Start + Guía Xbox + LS + RS");
        foreach (var model in new[] { PadModel.XboxOne, PadModel.XboxSeries })
            CheckButtons(model, "View + Menu + Xbox + LS + RS", "Vista + Menú + Xbox + LS + RS");
        CheckButtons(PadModel.SwitchPro, "− + + + HOME + LS + RS", "− + + + HOME + LS + RS");
        CheckButtons(PadModel.DualShock3, "Select + Start + PS + L3 + R3", "Select + Start + PS + L3 + R3");
        CheckButtons(PadModel.DualShock4, "Share + Options + PS + L3 + R3", "Share + Options + PS + L3 + R3");
        foreach (var model in new[] { PadModel.DualSense, PadModel.DualSenseEdge })
            CheckButtons(model, "Create + Options + PS + L3 + R3", "Crear + Opciones + PS + L3 + R3");
        Expect(PadModel.XboxSeries.ControlName("Capture"), "Share", "Compartir");
        Expect(PadModel.DualShock3.ControlName("X"), "□ button", "Botón □");
        Expect(AppliedProfile.ShortcutLabel(["pad:start", "pad:misc1"]), "Start + Capture", "Start + Captura");
        Expect(ExplainProfileError("Invalid key: F25."), "Invalid key: F25.", "Tecla no válida: F25.");
        Expect(ExplainProfileError("The profile exceeds 256 KiB."), "The profile exceeds 256 KiB.", "El perfil supera los 256 KiB.");
        var draft = new ProfileDraft(AppliedProfile.Base);
        draft.Bind(1, "Capture", new("Mouse", "Middle click"));
        if (draft.Current.Actions[(1, "Capture")].Value != "Middle click" ||
            !draft.Current.Json.Contains("pad:misc1") || !draft.Current.Json.Contains("middle"))
            throw new InvalidDataException("Mapping depends on the display language.");
    }
    Console.WriteLine("PASS");
    return;
}

if (args is ["--profiles"])
{
    const string guid = "11112222333344445555666677778888";
    const string other = "22223333444455556666777788889999";
    AppliedProfile Read(string json, string? id)
    {
        using var doc = System.Text.Json.JsonDocument.Parse(json);
        return AppliedProfile.Parse(doc.RootElement, id);
    }
    var pad = new GamepadInfo(1, "Gamepad", true, 1, 16, 6, 1, [], [], false,
        ["pad:guide", "pad:back", "pad:paddle3", "RightStick"], Guid: guid);
    var future = System.Text.Json.Nodes.JsonNode.Parse(AppliedProfile.Base.Json)!;
    future["future"] = "preserved";
    future["desktop"]!["cursor"]!["future"] = 42;
    future["shift"]!["enabled"] = false;
    var draft = new ProfileDraft(Read(future.ToJsonString(), guid));
    draft.Bind(2, "R5", new PadAction("Keyboard", "K"));
    var original = draft.Current;
    draft.Customize(pad, true);
    var custom = draft.Current;
    if (custom.ActiveKey != guid || custom.Modifier != null ||
        custom.Shortcut.Length != 0 || custom.Actions.ContainsKey((2,"R5")) ||
        custom.Actions.ContainsKey((1,"RightStick")) || !custom.Actions.ContainsKey((1,"LeftStick")) ||
        !custom.Actions.ContainsKey((2,"A")))
        throw new InvalidDataException("Unsupported controls in new customization");
    draft.SetShortcut(true, ["pad:misc1"], 700);
    draft.Bind(1, "A", null);
    draft.EditDocument(root => root["pauseOnFullscreen"] = false);
    var old = System.Text.Json.Nodes.JsonNode.Parse(draft.Current.Json)!;
    old["customizations"]![guid]!["shift"]!["keyboardKey"] = 144;
    draft = new ProfileDraft(Read(old.ToJsonString(), guid));
    if (draft.Dirty)
        throw new InvalidDataException("Legacy custom Shift key");
    draft = new ProfileDraft(Read(draft.Current.Json, guid));
    if (draft.Current.Modifier != "pad:misc1" || draft.Current.Actions.ContainsKey((1,"A")))
        throw new InvalidDataException("Custom settings after reload");
    var saved = System.Text.Json.Nodes.JsonNode.Parse(draft.Current.Json)!;
    if (saved["customizations"]?[guid]?["shift"]?["keyboardKey"]?.GetValue<int>() != 144 ||
        saved["future"]?.GetValue<string>() != "preserved" ||
        saved["desktop"]?["cursor"]?["future"]?.GetValue<int>() != 42 ||
        saved["shift"]?["enabled"]?.GetValue<bool>() != false)
        throw new InvalidDataException("Unknown settings lost after reload");
    var shared = Read(draft.Current.Json, other);
    if (shared.HasCustomization || shared.Modifier != original.Modifier || shared.PauseOnFullscreen ||
        !shared.Actions.ContainsKey((1,"A")) || !shared.Actions.ContainsKey((2,"R5")))
        throw new InvalidDataException("Defaults changed when editing custom layers");
    draft.Customize(pad, false);
    draft.SetShortcut(false, [], 700);
    draft.Bind(1, "A", new PadAction("Keyboard", "Z"));
    draft.Retarget(other);
    if (!draft.Dirty || draft.Current.HasCustomization || draft.Current.Actions[(1,"A")].Value != "Z")
        throw new InvalidDataException("Shared draft lost");
    draft.Retarget(guid);
    draft.Customize(pad, true);
    if (draft.Current.Actions.ContainsKey((1,"A"))) throw new InvalidDataException("Copy overwritten");
    draft.Customize(pad, null);
    if (draft.Current.HasCustomization || draft.Current.Json.Contains("customizations"))
        throw new InvalidDataException("Stale customization");
    draft.Customize(pad with { Missing = ["LeftStick","RightStick"] }, true);
    if (draft.Current.Actions[(1,"A")].Value != "Z" || draft.Current.Shortcut.Length != 0 ||
        draft.Current.Actions.Values.Any(a => a.Kind == "Stick"))
        throw new InvalidDataException("Failed to recreate from latest default");
    draft.Step(-1);
    draft.Customize(pad with { Missing = [] }, true);
    if (draft.Current.Actions.Values.Count(a => a.Kind == "Stick") != 2)
        throw new InvalidDataException("Available sticks were dropped");
    Console.WriteLine("PASS");
    return;
}

if (args is ["--shortcuts"])
{
    var draft = new ProfileDraft(AppliedProfile.Base);
    var profile = draft.Current;
    if (profile.ToggleHoldMs != 700 || profile.Modifier != "pad:guide" ||
        profile.ShortcutError(false, ["pad:back"]) == null ||
        profile.ShortcutError(false, ["pad:back", "pad:start"]) != null ||
        profile.ShortcutError(true, ["pad:guide", "button:43"]) == null ||
        profile.ShortcutError(true, ["pad:start"]) == null)
        throw new InvalidDataException("Shortcut validation");
    draft.SetShortcut(false, ["button:42"], 850);
    draft.SetShortcut(true, ["button:43"], 700);
    if (!draft.Current.IsReserved("button:42") || !draft.Current.IsReserved("button:43") ||
        draft.Current.ToggleHoldMs != 850 || draft.Current.Modifier != "button:43" ||
        draft.Current.ShortcutError(false, ["button:43"]) == null)
        throw new InvalidDataException("Shortcut round trip");
    draft.Step(-1);
    if (draft.Current.Modifier != "pad:guide" || draft.Current.ToggleHoldMs != 850)
        throw new InvalidDataException("Shortcut undo");
    draft.SetShortcut(false, ["pad:back", "pad:start"], 700);
    if (draft.Dirty) throw new InvalidDataException("Restore default shortcut");

    var legacy = System.Text.Json.Nodes.JsonNode.Parse(profile.Json)!;
    legacy["shift"]!["modifier"] = new System.Text.Json.Nodes.JsonArray("pad:guide", "button:43");
    legacy["shift"]!["keyboardKey"] = 144;
    var loaded = AppliedProfile.Parse(System.Text.Json.JsonSerializer.SerializeToElement(legacy));
    var migrated = new ProfileDraft(loaded);
    if (loaded.Modifier != "pad:guide" || loaded.IsReserved("button:43") ||
        migrated.Dirty || migrated.Source != loaded.Json)
        throw new InvalidDataException("Legacy Shift modifier");
    migrated.SetShortcut(false, ["button:43"], 850);
    using var saved = System.Text.Json.JsonDocument.Parse(migrated.Current.Json);
    if (saved.RootElement.GetProperty("shift").GetProperty("keyboardKey").GetInt32() != 144 ||
        saved.RootElement.GetProperty("shift").GetProperty("modifier").GetString() != "pad:guide" ||
        AppliedProfile.Parse(saved.RootElement).Shortcut.Single() != "button:43")
        throw new InvalidDataException("Legacy Shift round trip");
    Console.WriteLine("PASS");
    return;
}

if (args is ["--updates"] or ["--updates", "--online"])
{
    await ReleaseChecks.Run(args.Length == 2);
    return;
}

if (args is ["--settings", var dll])
{
    var temp = Directory.CreateTempSubdirectory("ControllerSettings-");
    var preferences = Path.Combine(temp.FullName, "Preferences.json");
    var library = Path.Combine(temp.FullName, "SDL3.dll");
    try
    {
        if (LocalSettings.Load(preferences, out var warning) != new LocalSettings() || warning != null)
            throw new InvalidDataException("First run");
        File.WriteAllText(preferences, "{");
        if (LocalSettings.Load(preferences, out warning) != new LocalSettings() || warning == null)
            throw new InvalidDataException("Damaged preferences");
        File.WriteAllText(preferences, """{"Theme":"Lavanda","CustomFont":false,"SdlPath":"old/SDL3.dll","CustomSdl":true}""");
        var selection = new LocalSettings("Lavanda", false);
        if (LocalSettings.Load(preferences, out warning) != selection || warning != null)
            throw new InvalidDataException("Obsolete SDL preferences were not ignored");
        selection.Save(preferences);
        if (File.ReadAllText(preferences).Contains("Sdl", StringComparison.OrdinalIgnoreCase))
            throw new InvalidDataException("SDL state persisted in user preferences");
        if (LocalSettings.Load(preferences, out warning) != selection || warning != null)
            throw new InvalidDataException("Preferences");
        using var stream = typeof(ProfileDraft).Assembly.GetManifestResourceStream("PadPal.Base.json")!;
        using var document = System.Text.Json.JsonDocument.Parse(stream);
        var draft = new ProfileDraft(AppliedProfile.Parse(document.RootElement));
        draft.Edit(root => root["desktop"]!["vibrateOnToggle"] = false);
        if (draft.Current.VibrateOnToggle) throw new InvalidDataException("Vibration");
        draft.RestoreBase();
        if (!draft.Current.VibrateOnToggle || draft.Dirty) throw new InvalidDataException("Reset");
        draft.Step(-1);
        if (draft.Current.VibrateOnToggle || !draft.Dirty) throw new InvalidDataException("Undo reset");
        async Task Reject()
        {
            try { await SdlCheck.Inspect(library, CancellationToken.None); }
            catch (Exception e) when (e is FileNotFoundException or InvalidDataException)
            { Console.WriteLine(e.Message); return; }
            throw new Exception("Invalid SDL accepted");
        }
        await Reject();
        File.WriteAllText(library, "invalid");
        await Reject();
        File.Copy(Path.Combine(Environment.SystemDirectory,"version.dll"), library, true);
        await Reject();
        var result = await SdlCheck.Inspect(dll, CancellationToken.None);
        Console.WriteLine($"PASS {result.Version} {result.Hash}");
    }
    finally { File.Delete(library); File.Delete(preferences); temp.Delete(); }
    return;
}

if (args is ["--devices"] or ["--devices", "--pulse"])
{
    using var resident = new AgentClient();
    using var limit = new CancellationTokenSource(TimeSpan.FromSeconds(8));
    MonitorRequest command = new();
    int samples = 0;
    bool complete = false;
    try
    {
        await resident.Watch(info =>
        {
            var frame = info.Frame!;
            if (frame.Error != null) { Console.Error.WriteLine(frame.Error); Environment.ExitCode = 1; complete = true; limit.Cancel(); return; }
            if (samples++ == 0) Console.WriteLine($"{info.Instance} PID {info.Pid} {info.Sdl} Desktop {info.Status.Manual} " +
                System.Text.Json.JsonSerializer.Serialize(frame.Devices));
            if (frame.Sample == null || samples == 4) Console.WriteLine(System.Text.Json.JsonSerializer.Serialize(frame.Sample));
            if (args.Length == 2 && samples == 2 && frame.Sample != null) command = new(frame.Sample.Id, true);
            if (frame.Pulse != null) Console.WriteLine($"RumbleTest {frame.Pulse}");
            if (frame.Sample == null || samples >= 6) {complete=true;limit.Cancel();}
        }, limit.Token, () => command);
    }
    catch (OperationCanceledException) when (complete) { }
    return;
}

if (args is ["--status"])
{
    using var client = new AgentClient();
    using var timeout = new CancellationTokenSource(TimeSpan.FromSeconds(6));
    bool received = false;
    try
    {
        await client.Watch(info =>
        {
            Console.WriteLine($"{info.Instance} PID {info.Pid} {info.Mode} {info.Sdl} rev {info.Revision} Apply {info.Apply} Desktop {info.Status.Manual} {info.Status.Device}");
            received = true;
            timeout.Cancel();
        }, timeout.Token);
    }
    catch (OperationCanceledException) when (received) { }
    return;
}

if (args is ["--validate"])
{
    using var client = new AgentClient();
    await CheckDraft(client);
    return;
}

var nonce = Guid.NewGuid().ToString("N");
if (args is ["--apply-temp"])
{
    using var probe = Process.Start(new ProcessStartInfo(
        Path.Combine(AppContext.BaseDirectory, "PadPal-Agent.exe"), $"--local-apply-probe {nonce} {Environment.ProcessId}")
        { UseShellExecute = false, CreateNoWindow = true })!;
    using var limit = new CancellationTokenSource(TimeSpan.FromSeconds(15));
    string? instance = null;
    for (int pass = 0; pass < 2; pass++)
    {
        using var client = new AgentClient(probe, nonce);
        ValidationRequest? request = null;
        using var finished = CancellationTokenSource.CreateLinkedTokenSource(limit.Token);
        bool stale = false;
        bool wrongGamepad = false;
        try
        {
            await client.Watch(info =>
            {
                instance ??= info.Instance;
                if (info.CustomSdl != true || instance != info.Instance || info.Status.Manual || !info.Apply) throw new InvalidDataException();
                Console.WriteLine($"PID {info.Pid} rev {info.Revision} Desktop {info.Status.Manual} A {info.Profile.Actions[(1,"A")].Value}");
                if (info.Revision == 0 && pass == 0 && !wrongGamepad)
                    request = new(info.Profile.Json, (error, _) =>
                    {
                        if (error?.Contains("cambiado") != true) throw new InvalidDataException("Stale gamepad accepted");
                        wrongGamepad = true;
                    }, info.Instance, 0, "00112233445566778899aabbccddeeff");
                else if (info.Revision == 0 && pass == 0)
                    request = new(info.Profile.Json.Replace("Enter","Esc"), (error, _) =>
                    {
                        if (error != null) throw new InvalidDataException(error);
                    }, info.Instance, 0, "");
                else if (info.Revision != 1 || info.Profile.Actions[(1,"A")].Value != "Esc")
                    throw new InvalidDataException();
                else if (pass == 0 && !stale)
                    request = new(info.Profile.Json, (error, _) =>
                    {
                        if (error?.Contains("cambiado") != true) throw new InvalidDataException("Stale revision accepted");
                        stale = true;
                    }, info.Instance, 0);
                else finished.Cancel();
            }, finished.Token, validate: () => Interlocked.Exchange(ref request, null));
        }
        catch (OperationCanceledException) when (!limit.IsCancellationRequested && finished.IsCancellationRequested) { }
        await Task.Delay(250);
    }
    await probe.WaitForExitAsync(limit.Token);
    if (probe.ExitCode != 0) throw new InvalidDataException("Temporary profile mismatch");
    Console.WriteLine("PASS");
    return;
}

using var child = args is ["--local"] ? Process.Start(new ProcessStartInfo(
    Path.Combine(AppContext.BaseDirectory, "PadPal-Agent.exe"), $"--local-read-probe {nonce}")
    { UseShellExecute = false, CreateNoWindow = true }) : null;

AgentInfo? first = null;
for (int i = 0; i < 2; i++)
{
    using var timeout = new CancellationTokenSource(TimeSpan.FromSeconds(6));
    int replies = 0;
    try
    {
        using var client = child == null ? new AgentClient() : new AgentClient(child, nonce);
        await client.Watch(info =>
        {
            first ??= info;
            if (info.CustomSdl != false || info.Instance != first.Instance || info.Pid != first.Pid || info.Revision != 0 ||
                info.Status.Manual || !System.Text.Json.Nodes.JsonNode.DeepEquals(
                    System.Text.Json.Nodes.JsonNode.Parse(info.Profile.Json),
                    System.Text.Json.Nodes.JsonNode.Parse(AppliedProfile.Base.Json)) ||
                info.Status.Device != "Simulated G7" ||
                info.Profile.GamepadGuid != "00112233445566778899aabbccddeeff")
                throw new InvalidDataException("Unexpected probe state");
            Console.WriteLine($"{info.Instance} {info.Pid} {info.Sdl} {info.Status.Device}");
            if (++replies == 2) timeout.Cancel();
        }, timeout.Token);
    }
    catch (OperationCanceledException) when (replies == 2) { }
    if (replies != 2) throw new InvalidDataException("Incomplete status exchange");
    await Task.Delay(350);
}
if (child != null)
{
    using var timeout = new CancellationTokenSource(TimeSpan.FromSeconds(4));
    using var client = new AgentClient(child, nonce);
    MonitorRequest request = new(1, true);
    int count = 0;
    try
    {
        await client.Watch(info =>
        {
            var frame = info.Frame!;
            if (frame.Devices.Length != 2 || frame.Sample == null || frame.Sample.Id != request.Selected ||
                frame.Sample.Pressed.Single() != count || frame.Sample.Standard[0] != 18000 ||
                frame.Devices[0].Guid != info.Profile.GamepadGuid ||
                frame.Devices[count].Missing.Single() != "pad:misc1" ||
                frame.Pulse != (count == 0 ? "accepted" : "unsupported") ||
                info.Profile.Json != first!.Profile.Json)
                throw new InvalidDataException("Unexpected controller data");
            if (++count == 2) timeout.Cancel();
            else request = new(2, true);
        }, timeout.Token, () => request);
    }
    catch (OperationCanceledException) when (count == 2) { }
    if (count != 2) throw new InvalidDataException("Incomplete controller exchange");
}
if (child != null)
{
    await Task.Delay(200);
    using var client = new AgentClient(child, nonce);
    await CheckDraft(client);
}
Console.WriteLine("PASS");

static async Task CheckDraft(AgentClient client)
{
    using var timeout = new CancellationTokenSource(TimeSpan.FromSeconds(6));
    var requests = new Queue<ValidationRequest>();
    int completed = 0;
    AgentInfo? first = null;
    try
    {
        await client.Watch(info =>
        {
            if (first != null)
            {
                if (info.Instance != first.Instance || info.Revision != first.Revision || info.Profile.Json != first.Profile.Json)
                    throw new InvalidDataException("Profile changed during validation");
                if (completed == 2) timeout.Cancel();
                return;
            }
            first = info;
            if (!info.Editor) throw new InvalidDataException("Agent does not support capture and validation");
            var d = new ProfileDraft(info.Profile);
            d.Bind(1, "A", new("Keyboard", "Ctrl+Shift+Z", "Tap"));
            d.Bind(2, "R4", new("Mouse", "Middle click"));
            d.Bind(2, "L5", new("Open virtual keyboard", "Open virtual keyboard"));
            d.Edit(root => root["shift"]!["modifier"] = "pad:misc1");
            d.Stick("LeftStick", "Scroll");
            var candidate = d.Current.Json;
            if (!d.Dirty || d.Current.Actions[(1,"RightStick")].Value != "Cursor" ||
                d.Current.Actions[(2,"R4")].Value != "Middle click") throw new InvalidDataException("Unexpected draft");
            while (d.CanUndo) d.Step(-1);
            if (d.Dirty) throw new InvalidDataException("Undo failed");
            while (d.CanRedo) d.Step(1);
            if (d.Current.Json != candidate) throw new InvalidDataException("Redo failed");
            requests.Enqueue(new(candidate, (error, missing) =>
            {
                if (error != null) throw new InvalidDataException(error);
                Console.WriteLine($"Valid draft. Missing: {string.Join(", ", missing ?? ["no active device"])}");
                completed++;
            }));
            d.Bind(1, "Capture", new("Keyboard", "Tab"));
            requests.Enqueue(new(d.Current.Json, (error, missing) =>
            {
                if (error == null || !error.Contains("shortcut")) throw new InvalidDataException("Conflict not rejected");
                Console.WriteLine("Conflict rejected. Active profile unchanged.");
                completed++;
            }));
        }, timeout.Token, validate: () => requests.TryDequeue(out var request) ? request : null);
    }
    catch (OperationCanceledException) when (completed == 2) { }
    if (completed != 2) throw new InvalidDataException("Incomplete validation");
}
