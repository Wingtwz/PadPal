using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Controls.Primitives;

namespace DesktopController;

public partial class MainWindow
{
    private ProfileDraft? draft;
    private AppliedProfile Preview => draft?.Current ?? agent?.Profile ?? AppliedProfile.Base;
    private bool saving;
    private bool Editable => !managing && !saving && agent != null && draft != null;
    private bool Conflict => agent != null && draft != null &&
        (draft.Instance != agent.Instance || draft.Revision != agent.Revision || draft.Source != agent.Profile.Json);
    private bool CanApply => Editable && draft!.Dirty && agent!.Apply && !Conflict;
    private ValidationRequest? pendingValidation;
    private int validationId;
    private Window? dialog;
    private Action<string>? pick;
    private HashSet<string>? previousButtons;
    private uint? inputId;

    private void RefreshCapture()
    {
        previousButtons = null;
        if (section == 3 && dialog == null) { monitorRequest ??= new(); return; }
        bool active = Editable && agent!.Editor && (dialog != null ? dialog.IsActive : IsActive && section is 1 or 2);
        monitorRequest = active ? new(Capture: true) : section is 1 or 2 ? new(InventoryOnly: true) : null;
    }

    private void ResetValidation()
    {
        validationId++;
        Interlocked.Exchange(ref pendingValidation, null);
        Feedback.Text = "";
    }

    private void UpdateChanges()
    {
        UpdateInstallGuard();
        Changes.Visibility = draft is { Dirty: true } or { CanRedo: true } or { CanUndo: true }
            ? Visibility.Visible : Visibility.Collapsed;
        ChangeState.Text = draft?.Dirty == true ? T("Cambios sin guardar") : T("Sin cambios");
        UndoButton.IsEnabled = Editable && draft!.CanUndo;
        RedoButton.Visibility = draft?.CanRedo == true ? Visibility.Visible : Visibility.Collapsed;
        RedoButton.IsEnabled = Editable;
        ValidateButton.IsEnabled = Editable;
        DiscardButton.IsEnabled = Editable;
        ApplyButton.IsEnabled = CanApply;
        Body.IsEnabled = !managing && (!saving || agent == null);
        DiscardButton.Content = Conflict ? T("Recargar") : T("Descartar");
        if (agent is { Apply: false } && draft?.Dirty == true)
            ChangeState.Text = T("Abre el editor instalado desde la bandeja para guardar");
        if (Conflict)
            ChangeState.Text = T("El perfil activo ha cambiado · Borrador conservado");
    }

    private void Change(Action<ProfileDraft> operation, bool rebuild = true)
    {
        if (!Editable) return;
        operation(draft!);
        ResetValidation();
        if (rebuild) Navigate(section);
        else UpdateChanges();
    }

    private void Discard()
    {
        if (agent == null) return;
        draft = new(agent);
        ResetValidation();
        Navigate(section);
    }

    private void SaveDraft()
    {
        if (!CanApply) return;
        ResetValidation();
        saving = true;
        RefreshCapture();
        UpdateChanges();
        Feedback.Text = T("Guardando y aplicando…");
        Interlocked.Exchange(ref pendingValidation, new ValidationRequest(draft!.Current.Json, (error, _) =>
            Dispatcher.Invoke(() =>
            {
                if (error == null) return; // Finish after reading the new revision back.
                saving = false;
                Feedback.Text = Explain(error);
                UpdateChanges();
                RefreshCapture();
            }), draft.Instance, draft.Revision));
    }

    private void ValidateDraft()
    {
        if (!Editable) return;
        var id = ++validationId;
        Feedback.Text = T("Validando…");
        Interlocked.Exchange(ref pendingValidation, new ValidationRequest(draft!.Current.Json, (error, missing) =>
            Dispatcher.BeginInvoke(() =>
            {
                if (id != validationId || !Editable) return;
                Feedback.Text = error != null ? T("Perfil no válido · ") + Explain(error) :
                    missing == null ? T("Borrador válido · Sin mando activo para comprobar controles") :
                    missing.Length == 0 ? T("Borrador válido · Sin aplicar") :
                    T("Borrador válido · Controles ausentes en este mando · ") + string.Join(", ", missing.Select(k => T(AppliedProfile.Id(k))));
            })));
    }

    private static string Explain(string error) => error switch
    {
        "A layer shortcut control is also assigned to an action." => T("El modificador de Shift debe quedar libre de otras asignaciones."),
        "Choose one or two Desktop controls distinct from Shift." => T("Elige uno o dos botones de Escritorio diferentes de los de Shift."),
        "Choose one or two distinct buttons for Shift." => T("Elige uno o dos botones distintos para Shift."),
        "A single Desktop shortcut button must be unassigned." => T("Este botón ya tiene una acción. Añade otro botón o elige uno libre."),
        "Desktop hold time must be between 300 and 2000 ms." => T("El tiempo de pulsación debe estar entre 300 y 2000 ms."),
        "Use one stick for the cursor and the other for scrolling." => T("Asigna un stick al cursor y el otro al desplazamiento."),
        _ => ProfileError(error)
    };

    private static string ProfileError(string error)
    {
        if (English) return T(error);
        return error switch
        {
            "The profile exceeds 256 KiB." => "El perfil supera los 256 KiB.",
            "Expected named JSON profile sections." => "Faltan secciones del perfil JSON.",
            "Supply a profile name." => "Indica el nombre del perfil.",
            "Duplicate Desktop shortcut control." => "Hay un control repetido en el atajo de Escritorio.",
            "Add at least one executable to enable suspension." => "Añade al menos un ejecutable para activar la suspensión.",
            "A binding needs distinct keys." => "Las teclas de una asignación deben ser distintas.",
            _ when error.StartsWith("Invalid stick settings") => "Revisa la zona muerta, la velocidad y la aceleración del stick.",
            _ => error.Split(": ", 2) switch
            {
                ["Invalid JSON profile", var detail] => $"Perfil JSON no válido. {detail}",
                ["Unsupported profile version", var version] => $"Versión de perfil no compatible: {version}",
                ["Invalid executable name", var name] => $"Nombre de ejecutable no válido: {name}",
                ["Duplicate binding", var id] => $"Asignación duplicada: {id}",
                ["Invalid control", var control] => $"Control no válido: {control}",
                ["Stick axes are reserved", var axis] => $"Los ejes de los sticks están reservados: {axis}",
                ["Invalid key", var key] => $"Tecla no válida: {key}",
                _ => error
            }
        };
    }

    private void EditorKeys(object sender, KeyEventArgs e)
    {
        if (dialog != null || !Editable || (Keyboard.Modifiers != ModifierKeys.Control && Keyboard.Modifiers != (ModifierKeys.Control | ModifierKeys.Shift))) return;
        if (e.Key == Key.Z && Keyboard.Modifiers == ModifierKeys.Control) Change(d => d.Step(-1));
        else if (e.Key is Key.Y or Key.Z) Change(d => d.Step(1));
        else if (e.Key == Key.S && Changes.IsVisible) SaveDraft();
        else return;
        e.Handled = true;
    }

    private bool MayLeave(bool closing)
    {
        if (managing || (saving && agent != null)) return false;
        if (draft?.Dirty != true) return true;
        string answer = Prompt(T("Cambios sin guardar"), closing ?
            T("Al cerrar perderás el borrador. El agente seguirá usando el perfil aplicado.") :
            T("Puedes conservar el borrador mientras recorres las secciones. El perfil activo seguirá igual."),
            closing ? ["Cancelar", "Descartar y cerrar"] : ["Cancelar", "Descartar", "Conservar"]);
        if (answer == "Descartar") { draft = agent == null ? null : new(agent); ResetValidation(); }
        return answer is "Descartar" or "Conservar" or "Descartar y cerrar";
    }

    private Button CommandButton(string label, Action click, bool enabled = true)
    {
        var b = new Button { Content = T(label), IsEnabled = enabled };
        b.Click += (_, _) => click();
        return b;
    }

    private string Prompt(string title, string message, string[] choices,
        Action<Window, StackPanel, TextBlock>? setup = null, bool separateLastAction = false, Button? primaryButton = null)
    {
        if (dialog != null) return "";
        var box = new StackPanel { Margin = new Thickness(22) };
        var body = Label(message);
        body.Margin = new Thickness(0, 14, 0, 18);
        box.Children.Add(Label(title, 19, true));
        box.Children.Add(body);
        var popup = new Window
        {
            Owner = this, Language = Language, Title = title, ShowInTaskbar = false, WindowStartupLocation = WindowStartupLocation.CenterOwner,
            Width = 490, SizeToContent = SizeToContent.Height, ResizeMode = ResizeMode.NoResize,
            FontFamily = FontFamily, FontSize = 15, Background = Paint("Card"), Foreground = Paint("Ink"),
            Content = new ScrollViewer { Content = box, VerticalScrollBarVisibility = ScrollBarVisibility.Auto, MaxHeight = SystemParameters.WorkArea.Height * .85 }
        };
        popup.Resources.MergedDictionaries.Add(Resources);
        string answer = "";
        dialog = popup;
        setup?.Invoke(popup, box, body);
        Panel actions = separateLastAction
            ? new DockPanel { LastChildFill = false, Margin = new Thickness(0, 22, 0, 0) }
            : new WrapPanel { HorizontalAlignment = HorizontalAlignment.Right };
        foreach (var choice in choices)
        {
            var b = choice == choices.Last() && primaryButton != null ? primaryButton : new Button();
            b.Content = T(choice);
            b.Click += (_, _) => { answer = choice; popup.Close(); };
            if (separateLastAction)
            {
                if (choice == choices.Last()) DockPanel.SetDock(b, Dock.Right);
                else b.Margin = new Thickness(0, 0, 8, 0);
            }
            else b.Margin = new Thickness(7, 5, 0, 0);
            b.IsCancel = choice == "Cancelar" || (separateLastAction && choice == "Cerrar");
            if (choice == choices.Last() && choice != "Cancelar") { b.Background = Paint("Accent"); b.Foreground = Paint("On"); }
            actions.Children.Add(b);
        }
        box.Children.Add(actions);
        popup.Activated += (_, _) => RefreshCapture();
        popup.Deactivated += (_, _) => RefreshCapture();
        try { popup.ShowDialog(); }
        finally
        {
            pick = null;
            dialog = null;
            RefreshCapture();
        }
        return answer;
    }

    private Button ShortcutButton(bool shift)
    {
        string label = shift ? T("Modificador · ") + AppliedProfile.ShortcutLabel(Preview.Modifier)
            : T("Atajo · ") + AppliedProfile.ShortcutLabel(Preview.Shortcut);
        var button = CommandButton(label, () => PickShortcut(shift), Editable);
        var content = new DockPanel();
        var pencil = new System.Windows.Shapes.Path
        {
            Data = System.Windows.Media.Geometry.Parse("M1,13 L2,9 10,1 13,4 5,12 Z M8,3 L11,6"),
            Width = 14, Height = 14, StrokeThickness = 1.4, Margin = new Thickness(9, 0, 0, 0),
            StrokeLineJoin = System.Windows.Media.PenLineJoin.Round, VerticalAlignment = VerticalAlignment.Center
        };
        pencil.SetResourceReference(System.Windows.Shapes.Shape.StrokeProperty, "Ink");
        DockPanel.SetDock(pencil, Dock.Right);
        content.Children.Add(pencil);
        content.Children.Add(new TextBlock { Text = label, TextTrimming = TextTrimming.CharacterEllipsis, VerticalAlignment = VerticalAlignment.Center });
        button.Content = content;
        button.ToolTip = label + (shift ? T(" · Cambiar modificador") : T(" · Activar o desactivar Escritorio"));
        AutomationProperties.SetName(button, label);
        return button;
    }

    private IEnumerable<int> RawButtons(ControllerInfo pad) => pad.Kind < 0
        ? Enumerable.Range(0, pad.Buttons) : unmappedButtons.GetValueOrDefault(pad.Id) ?? [];

    private string? FreshPress(uint id, HashSet<string> down)
    {
        string? fresh = inputId == id && previousButtons != null ? down.FirstOrDefault(b => !previousButtons.Contains(b)) : null;
        inputId = id;
        previousButtons = down;
        return fresh;
    }

    private void HandlePicker(MonitorFrame frame)
    {
        if (frame.Sample is not { } sample) { previousButtons = null; return; }
        var pad = frame.Devices.First(d => d.Id == sample.Id);
        var down = ButtonsDown(sample);
        foreach (var i in sample.Raw)
            if (pad.Kind < 0 || RawButtons(pad).Contains(i)) down.Add($"button:{i}");
        if (inputId == sample.Id && previousButtons != null)
            foreach (var id in down.Except(previousButtons)) pick?.Invoke(id);
        inputId = sample.Id;
        previousButtons = down;
    }

    private void PickShortcut(bool shift)
    {
        var codes = (shift ? Preview.Modifier : Preview.Shortcut).ToList();
        int holdMs = Preview.ToggleHoldMs;
        var accept = new Button { IsDefault = true };
        var answer = Prompt(shift ? T("Modificador de Shift") : T("Combinación de Escritorio"),
            shift ? T("Elige uno o dos botones libres. Shift se activa mientras los mantienes pulsados.") :
                T("Elige un botón libre o dos botones que también puedas usar por separado."),
            shift ? ["Cancelar", "Quitar modificador", "Aceptar"] : ["Cancelar", "Aceptar"], (_, box, _) =>
            {
                var selection = Label("", 16, true);
                var hint = Label("", 13, false, true);
                var options = new WrapPanel { Margin = new Thickness(-3, 10, -3, 12) };
                var buttons = new Dictionary<string, ToggleButton>();
                void Refresh()
                {
                    selection.Text = AppliedProfile.ShortcutLabel(codes);
                    foreach (var (id, button) in buttons)
                        button.IsChecked = codes.Any(code => AppliedProfile.Id(code) == id);
                    string? error = Preview.ShortcutError(shift, codes);
                    accept.IsEnabled = codes.Count > 0 && error == null;
                    hint.Text = T(error ?? "Pulsa los botones del mando o selecciónalos aquí.");
                }
                void Select(string id)
                {
                    if (id is "LeftStick" or "RightStick" || shift && id is "LT" or "RT") return;
                    if (codes.RemoveAll(code => AppliedProfile.Id(code) == id) == 0)
                    {
                        if (codes.Count == 2) codes.Clear();
                        codes.Add(AppliedProfile.Code(id));
                    }
                    Refresh();
                }
                bool firstPress = true;
                pick = id =>
                {
                    if (shift && id is "LT" or "RT") return;
                    if (firstPress) codes.Clear();
                    firstPress = false;
                    Select(id);
                };
                var devices = agent?.Frame?.Devices;
                var pad = devices?.FirstOrDefault(d => d.Active) ?? devices?.FirstOrDefault();
                var ids = PadPreview.ForDevice(pad).Where(c => !c.IsMovement).Select(c => c.Id)
                    .Concat((pad?.Mapped ?? []).Select(i => StandardButtons[i]))
                    .Concat(pad == null ? [] : RawButtons(pad).Select(i => $"button:{i}"))
                    .Concat(codes.Select(AppliedProfile.Id)).Distinct();
                foreach (var id in ids)
                {
                    if (shift && id is "LT" or "RT") continue;
                    var button = new ToggleButton
                    {
                        Content = T(id), Style = (Style)FindResource("ModifierButton"),
                        Margin = new Thickness(3), MinWidth = shift ? 81 : 66
                    };
                    button.Click += (_, _) => { firstPress = false; Select(id); };
                    buttons.Add(id, button);
                    options.Children.Add(button);
                }
                Refresh();
                box.Children.Add(selection);
                box.Children.Add(hint);
                box.Children.Add(options);
                if (shift) return;

                var duration = Label("");
                var slider = new Slider
                {
                    Minimum = 300, Maximum = 2000, Value = holdMs, TickFrequency = 50,
                    SmallChange = 50, LargeChange = 100, IsSnapToTickEnabled = true,
                    Margin = new Thickness(0, 8, 0, 16), Foreground = Paint("Accent")
                };
                AutomationProperties.SetName(slider, T("Tiempo de pulsación"));
                var reset = CommandButton(T("Predeterminado"), () => slider.Value = AppliedProfile.DefaultToggleHoldMs);
                reset.ToolTip = $"{AppliedProfile.DefaultToggleHoldMs} ms";
                var header = new DockPanel { Margin = new Thickness(0, 6, 0, 0) };
                DockPanel.SetDock(reset, Dock.Right);
                header.Children.Add(reset);
                header.Children.Add(duration);
                void UpdateDuration()
                {
                    holdMs = (int)slider.Value;
                    duration.Text = $"{T("Tiempo de pulsación")} · {holdMs} ms";
                    reset.IsEnabled = holdMs != AppliedProfile.DefaultToggleHoldMs;
                }
                slider.ValueChanged += (_, _) => UpdateDuration();
                UpdateDuration();
                box.Children.Add(header);
                box.Children.Add(slider);
            }, primaryButton: accept);
        if (!Editable) return;
        if (answer == "Quitar modificador")
        {
            Change(d => d.Edit(root =>
            {
                root["shift"]!.AsObject().Remove("modifier");
                root["shift"]!["enabled"] = false;
            }));
        }
        else if (answer == "Aceptar" && codes.Count > 0 && Preview.ShortcutError(shift, codes) == null)
            Change(d => d.SetShortcut(shift, codes, holdMs));
    }

    private static string ModifierPrefix(ModifierKeys flags)
    {
        var prefix = "";
        if (flags.HasFlag(ModifierKeys.Windows)) prefix += "Win+";
        if (flags.HasFlag(ModifierKeys.Control)) prefix += "Ctrl+";
        if (flags.HasFlag(ModifierKeys.Alt)) prefix += "Alt+";
        if (flags.HasFlag(ModifierKeys.Shift)) prefix += "Shift+";
        return prefix;
    }

    private static ModifierKeys PhysicalModifiers()
    {
        var flags = Keyboard.Modifiers;
        if (Keyboard.IsKeyDown(Key.LWin) || Keyboard.IsKeyDown(Key.RWin))
            flags |= ModifierKeys.Windows;
        return flags;
    }

    private string? CaptureKeys()
    {
        string? value = null;
        string hint = T("Selecciona los modificadores que quieras y pulsa una tecla. También puedes pulsar la combinación en el teclado.");
        Prompt(T("Capturar combinación"), hint, ["Cancelar"], (popup, box, body) =>
        {
            var row = new UniformGrid { Rows = 1, Margin = new Thickness(-4, 0, -4, 0) };
            var preview = Label(T("Esperando tecla…"), 15, true);
            preview.Margin = new Thickness(0, 14, 0, 8);
            AutomationProperties.SetLiveSetting(preview, AutomationLiveSetting.Polite);
            box.Children.Add(row);
            box.Children.Add(preview);
            var selected = ModifierKeys.None;
            void UpdatePreview()
            {
                var prefix = ModifierPrefix(selected | PhysicalModifiers());
                preview.Text = prefix.Length == 0 ? T("Esperando tecla…") : prefix.Replace("+", " + ") + "…";
            }
            foreach (var (flag, text) in new[] { (ModifierKeys.Control, "Ctrl"), (ModifierKeys.Alt, "Alt"),
                (ModifierKeys.Shift, "Shift"), (ModifierKeys.Windows, "Win") })
            {
                var button = new ToggleButton { Content = text, Style = (Style)FindResource("ModifierButton") };
                button.Checked += (_, _) => { selected |= flag; UpdatePreview(); };
                button.Unchecked += (_, _) => { selected &= ~flag; UpdatePreview(); };
                row.Children.Add(button);
            }
            popup.Activated += (_, _) => UpdatePreview();
            popup.PreviewKeyUp += (_, _) => UpdatePreview();
            popup.PreviewKeyDown += (_, e) =>
            {
                e.Handled = true;
                if (e.IsRepeat) return;
                var key = e.Key == Key.System ? e.SystemKey : e.Key;
                if (key is Key.LeftAlt or Key.RightAlt or Key.LeftCtrl or Key.RightCtrl or Key.LeftShift or Key.RightShift or Key.LWin or Key.RWin)
                {
                    UpdatePreview();
                    return;
                }
                string? name = key switch
                {
                    Key.Home => "Home", Key.End => "End", Key.Insert => "Insert",
                    Key.PageUp => "PageUp", Key.PageDown => "PageDown",
                    >= Key.A and <= Key.Z or >= Key.F1 and <= Key.F24 or Key.Tab or Key.Space or Key.Left or Key.Up or Key.Down or Key.Right or Key.Delete => key.ToString(),
                    >= Key.D0 and <= Key.D9 => key.ToString()[1..],
                    Key.Return => "Enter", Key.Escape => "Esc", Key.Back => "Backspace", _ => null
                };
                if (name == null) { body.Text = T("Tecla no admitida. Prueba otra combinación."); return; }
                value = ModifierPrefix(selected | PhysicalModifiers()) + name;
                popup.Close();
            };
        });
        return value;
    }
}
