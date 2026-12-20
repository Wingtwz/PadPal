using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Controls.Primitives;

namespace PadPal;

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
        ChangeState.Text = draft?.Dirty == true ? T("Unsaved changes") : T("No changes");
        UndoButton.IsEnabled = Editable && draft!.CanUndo;
        RedoButton.Visibility = draft?.CanRedo == true ? Visibility.Visible : Visibility.Collapsed;
        RedoButton.IsEnabled = Editable;
        ValidateButton.IsEnabled = Editable;
        DiscardButton.IsEnabled = Editable;
        ApplyButton.IsEnabled = CanApply;
        Body.IsEnabled = !managing && (!saving || agent == null);
        DiscardButton.Content = Conflict ? T("Reload") : T("Discard");
        if (agent is { Apply: false } && draft?.Dirty == true)
            ChangeState.Text = agent.ProfileFallback ? T("Repair the profile in General to save changes.") : T("Open the installed editor from the tray to save");
        if (Conflict)
            ChangeState.Text = T("Active profile changed · Draft retained");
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
        Feedback.Text = T("Saving and applying…");
        Interlocked.Exchange(ref pendingValidation, new ValidationRequest(draft!.Current.Json, (error, _) =>
            Dispatcher.Invoke(() =>
            {
                if (error == null) return; // Finish after reading the new revision back.
                saving = false;
                Feedback.Text = ExplainProfileError(error);
                UpdateChanges();
                RefreshCapture();
            }), draft.Instance, draft.Revision));
    }

    private void ValidateDraft()
    {
        if (!Editable) return;
        var id = ++validationId;
        Feedback.Text = T("Validating…");
        Interlocked.Exchange(ref pendingValidation, new ValidationRequest(draft!.Current.Json, (error, missing) =>
            Dispatcher.BeginInvoke(() =>
            {
                if (id != validationId || !Editable) return;
                Feedback.Text = error != null ? T("Invalid profile · ") + ExplainProfileError(error) :
                    missing == null ? T("Valid draft · No active gamepad to check controls") :
                    missing.Length == 0 ? T("Valid draft · Not applied") :
                    T("Valid draft · Missing controls on this gamepad · ") + string.Join(", ", missing.Select(k => T(AppliedProfile.Id(k))));
            })));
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
        string answer = Prompt(T("Unsaved changes"), closing ?
            T("Closing will discard your draft. The agent will keep using the applied profile.") :
            T("You can keep your draft while switching sections. The active profile will stay the same."),
            closing ? ["Cancel", "Discard and close"] : ["Cancel", "Discard", "Keep"]);
        if (answer == "Discard") { draft = agent == null ? null : new(agent); ResetValidation(); }
        return answer is "Discard" or "Keep" or "Discard and close";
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
            b.IsCancel = choice == "Cancel" || (separateLastAction && choice == "Close");
            if (choice == choices.Last() && choice != "Cancel") { b.Background = Paint("Accent"); b.Foreground = Paint("On"); }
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
        string label = shift ? T("Modifier · ") + AppliedProfile.ShortcutLabel(Preview.Modifier)
            : T("Shortcut · ") + AppliedProfile.ShortcutLabel(Preview.Shortcut);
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
        button.ToolTip = label + (shift ? T(" · Change modifier") : T(" · Toggle Desktop"));
        AutomationProperties.SetName(button, label);
        return button;
    }

    private IEnumerable<int> RawButtons(GamepadInfo pad) => pad.Kind < 0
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
        var answer = Prompt(shift ? T("Shift modifier") : T("Desktop shortcut"),
            shift ? T("Choose one or two unassigned buttons. Hold them to activate Shift.") :
                T("Choose one unassigned button or two buttons you can also use individually."),
            shift ? ["Cancel", "Remove modifier", "OK"] : ["Cancel", "OK"], (_, box, _) =>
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
                    hint.Text = T(error ?? "Press the gamepad buttons or select them here.");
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
                AutomationProperties.SetName(slider, T("Hold time"));
                var reset = CommandButton(T("Default"), () => slider.Value = AppliedProfile.DefaultToggleHoldMs);
                reset.ToolTip = $"{AppliedProfile.DefaultToggleHoldMs} ms";
                var header = new DockPanel { Margin = new Thickness(0, 6, 0, 0) };
                DockPanel.SetDock(reset, Dock.Right);
                header.Children.Add(reset);
                header.Children.Add(duration);
                void UpdateDuration()
                {
                    holdMs = (int)slider.Value;
                    duration.Text = $"{T("Hold time")} · {holdMs} ms";
                    reset.IsEnabled = holdMs != AppliedProfile.DefaultToggleHoldMs;
                }
                slider.ValueChanged += (_, _) => UpdateDuration();
                UpdateDuration();
                box.Children.Add(header);
                box.Children.Add(slider);
            }, primaryButton: accept);
        if (!Editable) return;
        if (answer == "Remove modifier")
        {
            Change(d => d.Edit(root =>
            {
                root["shift"]!.AsObject().Remove("modifier");
                root["shift"]!["enabled"] = false;
            }));
        }
        else if (answer == "OK" && codes.Count > 0 && Preview.ShortcutError(shift, codes) == null)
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
        string hint = T("Select modifiers and press a key. You can also press the combination on your keyboard.");
        Prompt(T("Capture shortcut"), hint, ["Cancel"], (popup, box, body) =>
        {
            var row = new UniformGrid { Rows = 1, Margin = new Thickness(-4, 0, -4, 0) };
            var preview = Label(T("Waiting for key…"), 15, true);
            preview.Margin = new Thickness(0, 14, 0, 8);
            AutomationProperties.SetLiveSetting(preview, AutomationLiveSetting.Polite);
            box.Children.Add(row);
            box.Children.Add(preview);
            var selected = ModifierKeys.None;
            void UpdatePreview()
            {
                var prefix = ModifierPrefix(selected | PhysicalModifiers());
                preview.Text = prefix.Length == 0 ? T("Waiting for key…") : prefix.Replace("+", " + ") + "…";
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
                if (name == null) { body.Text = T("Unsupported key. Try another combination."); return; }
                value = ModifierPrefix(selected | PhysicalModifiers()) + name;
                popup.Close();
            };
        });
        return value;
    }
}
