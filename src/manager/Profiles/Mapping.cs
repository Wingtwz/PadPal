using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Media;

namespace PadPal;

public partial class MainWindow
{
    private PadControl? selection = PadPreview.Controls.Single(c => c.Id == "A");

    private readonly Dictionary<uint, SortedSet<int>> unmappedButtons = new();

    private sealed class CenteredWrapPanel : WrapPanel
    {
        protected override Size ArrangeOverride(Size finalSize)
        {
            double y = 0;
            int first = 0;
            while (first < InternalChildren.Count)
            {
                double width = 0, height = 0;
                int end = first;
                while (end < InternalChildren.Count)
                {
                    var size = InternalChildren[end].DesiredSize;
                    if (end > first && width + size.Width > finalSize.Width) break;
                    width += size.Width;
                    height = Math.Max(height, size.Height);
                    end++;
                }

                double x = (finalSize.Width - width) / 2;
                while (first < end)
                {
                    var child = InternalChildren[first++];
                    child.Arrange(new Rect(x, y, child.DesiredSize.Width, height));
                    x += child.DesiredSize.Width;
                }
                y += height;
            }
            return finalSize;
        }
    }

    // Measure both groups so long shortcuts, translations and the delete button
    // can move the customization controls to a second line without clipping.
    private sealed class LayerHeader : Panel
    {
        private const double GroupGap = 32, RowGap = 16;
        private bool stacked;

        protected override Size MeasureOverride(Size available)
        {
            foreach (UIElement child in Children) child.Measure(available);
            var layer = Children[0].DesiredSize;
            var custom = Children[1].DesiredSize;
            double width = layer.Width + GroupGap + custom.Width;
            stacked = width > available.Width;
            return stacked
                ? new Size(Math.Max(layer.Width, custom.Width), layer.Height + RowGap + custom.Height)
                : new Size(width, Math.Max(layer.Height, custom.Height));
        }

        protected override Size ArrangeOverride(Size size)
        {
            var layer = Children[0].DesiredSize;
            var custom = Children[1].DesiredSize;
            Children[0].Arrange(new Rect(new Point(0, stacked ? 0 : (size.Height - layer.Height) / 2), layer));
            Children[1].Arrange(new Rect(stacked
                ? new Point(0, layer.Height + RowGap)
                : new Point(size.Width - custom.Width, (size.Height - custom.Height) / 2), custom));
            return size;
        }
    }

    private Grid Mapping()
    {
        var grid = new Grid();
        side = new ColumnDefinition { Width = side.Width };
        if (narrow)
        {
            grid.RowDefinitions.Add(new RowDefinition());
            grid.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        }
        else
        {
            grid.ColumnDefinitions.Add(new ColumnDefinition());
            grid.ColumnDefinitions.Add(side);
        }

        var canvas = new DockPanel { Margin = new Thickness(compact ? 15 : 27, 20, compact ? 15 : 27, 20) };
        grid.Children.Add(canvas);
        var heading = new DockPanel();
        heading.Children.Add(Label(Titles[section], 30, true));
        Action<PadModel>? updateShortcut = null;
        if (section != 3)
        {
            string key = section == 1 ? "Desktop at startup" : "Shift";
            var toggle = Toggle(key);
            toggle.Margin = new Thickness(13, 0, 0, 0);
            toggle.ToolTip = section == 1
                ? T("Enable the Desktop layer when PadPal starts.")
                : T("Use the Shift layer while holding its modifier.");
            ToolTipService.SetShowOnDisabled(toggle, true);
            heading.Children.Add(toggle);
            var shortcut = ShortcutButton(section == 2, out updateShortcut);
            shortcut.HorizontalAlignment = HorizontalAlignment.Left;
            shortcut.Margin = new Thickness(14, 0, 0, 0);
            heading.Children.Add(shortcut);
        }
        FrameworkElement header = section != 3 && Preview.GamepadGuid != null
            ? new LayerHeader { Children = { heading, CustomizationControls() } }
            : heading;
        header.Margin = new Thickness(0, 0, 0, 16);
        DockPanel.SetDock(header, Dock.Top);
        canvas.Children.Add(header);
        var view = new Viewbox { MinHeight = narrow ? 0 : 285, MaxHeight = diagramLimit, VerticalAlignment = VerticalAlignment.Center };
        diagram = view;
        var shortcuts = new Dictionary<PadControl, Button>();
        HashSet<string> held = [];
        void HighlightExtras(HashSet<string> down)
        {
            held = down;
            foreach (var (control, button) in shortcuts)
            {
                bool pressed = down.Contains(control.Id);
                button.Background = pressed ? Paint("Accent") : Brushes.Transparent;
                button.BorderBrush = Paint(control == selection || pressed ? "Accent" : "Rule");
                button.Foreground = Paint(pressed ? "On" : control == selection ? "Accent" : "Ink");
            }
        }
        var editor = new StackPanel { Margin = new Thickness(20, 22, 20, 22) };
        var extra = new StackPanel { Visibility = Visibility.Collapsed, HorizontalAlignment = HorizontalAlignment.Center };
        var row = new CenteredWrapPanel { HorizontalAlignment = HorizontalAlignment.Center };
        GamepadInfo? inventory = null;
        var controls = PadPreview.ForDevice(null);
        void RefreshDiagram() =>
            view.Child = new PadPreview(section, SelectControl, Preview, controls, inventory?.Model ?? PadModel.Generic, Resources);

        Border Line() => new() { Height = 1, Width = 75, Background = Paint("Rule"), Margin = new Thickness(15, 0, 15, 0) };
        var extraHeading = Horizontal(Line(), Label(T("Additional controls")), Line());
        extraHeading.HorizontalAlignment = HorizontalAlignment.Center;
        extra.Children.Add(extraHeading);

        void UpdateExtras(GamepadInfo? pad, GamepadSample? sample, HashSet<string> down)
        {
            bool skinChanged = (inventory?.Model ?? PadModel.Generic) != (pad?.Model ?? PadModel.Generic);
            bool changed = !ReferenceEquals(inventory, pad) && (skinChanged || inventory?.Id != pad?.Id || inventory?.Kind != pad?.Kind ||
                inventory?.Buttons != pad?.Buttons || (inventory != null && pad != null &&
                (!inventory.Mapped.AsSpan().SequenceEqual(pad.Mapped) ||
                 !inventory.MappedAxes.AsSpan().SequenceEqual(pad.MappedAxes))));
            if (changed)
            {
                if (pad != null && inventory?.Id == pad.Id) unmappedButtons.Remove(pad.Id);
                var next = PadPreview.ForDevice(pad);
                inventory = pad;
                if (skinChanged) updateShortcut?.Invoke(pad?.Model ?? PadModel.Generic);
                if (skinChanged || !controls.SequenceEqual(next))
                {
                    controls = next;
                    if (selection is { Additional: false } && !controls.Contains(selection)) selection = null;
                    if (view.Child != null)
                    {
                        RefreshDiagram();
                        UpdatePanel();
                    }
                }
            }
            SortedSet<int>? raw = null;
            if (pad != null)
            {
                if (!unmappedButtons.TryGetValue(pad.Id, out raw))
                    unmappedButtons[pad.Id] = raw = [];
                // The resident reports raw and mapped inputs separately. Learn a raw-only
                // button on an isolated press, never by assuming SDL indices are contiguous.
                if (pad.Kind >= 0 && sample is { Raw: [var index], Pressed: [] } &&
                    sample.Standard.All(v => Math.Abs((int)v) < 4000) && sample.Directions.All(v => v == 0))
                    changed |= raw.Add(index);
                if (sample != null)
                    foreach (var i in sample.Raw)
                        if (pad.Kind < 0 || raw.Contains(i)) down.Add($"button:{i}");
            }
            if (changed)
            {
                var ids = (pad?.Mapped ?? []).Select(i => StandardButtons[i])
                    .Where(id => !controls.Any(c => c.Id == id))
                    .OrderBy(id => id switch { "L4" => 0, "R4" => 1, "L5" => 2, "R5" => 3, _ => 4 })
                    .ToList();
                if (pad != null)
                {
                    IEnumerable<int> indices = pad.Kind < 0 ? Enumerable.Range(0, pad.Buttons) : raw!;
                    ids.AddRange(indices.Select(i => $"button:{i}"));
                }
                if (!shortcuts.Keys.Select(c => c.Id).SequenceEqual(ids))
                {
                    row.Children.Clear();
                    shortcuts.Clear();
                    foreach (var id in ids)
                    {
                        string name = id.StartsWith("button:") ? "B" + id[7..] : id;
                        var control = new PadControl(id, name, 0, 0, 0);
                        var button = new Button { Content = T(name), ToolTip = T(name), Margin = new Thickness(4, 12, 4, 0) };
                        AutomationProperties.SetAutomationId(button, "Pad." + id);
                        if (section != 3)
                        {
                            var binding = Preview.Actions.GetValueOrDefault((section, id));
                            var action = PadPreview.ActionLabel(binding);
                            button.SetResourceReference(StyleProperty, "AdditionalControl");
                            if (binding != null) button.Tag = action;
                            AutomationProperties.SetHelpText(button, action);
                            button.ToolTip = $"{T(name)} · {action}";
                        }
                        button.Click += (_, _) => SelectControl(control);
                        shortcuts.Add(control, button);
                        row.Children.Add(button);
                    }
                    extra.Visibility = ids.Count == 0 ? Visibility.Collapsed : Visibility.Visible;
                    if (selection is { Additional: true } && !shortcuts.ContainsKey(selection))
                    {
                        selection = null;
                        if (view.Child != null) UpdatePanel();
                    }
                }
            }
            if (!held.SetEquals(down) || changed) HighlightExtras(down);
        }
        extra.Children.Add(row);
        DockPanel.SetDock(extra, Dock.Bottom);
        canvas.Children.Add(extra);
        canvas.Children.Add(view);

        var panel = new StackPanel { Background = Paint("Low") };

        panel.Children.Add(editor);
        Grid.SetColumn(panel, narrow ? 0 : 1);
        Grid.SetRow(panel, narrow ? 1 : 0);
        grid.Children.Add(panel);
        void SelectControl(PadControl control)
        {
            if (!control.Additional && !controls.Contains(control)) return;
            selection = control;
            UpdatePanel();
        }
        void SelectPressed(string? id)
        {
            if (id == null) return;
            var control = controls.Concat(shortcuts.Keys).FirstOrDefault(c => c.Id == id);
            if (control != null && selection != control) SelectControl(control);
        }
        void ClearSelection()
        {
            if (selection == null) return;
            var previous = selection;
            selection = null;
            UpdatePanel();
            if (previous.Additional) shortcuts[previous].Focus();
            else ((PadPreview)view.Child).FocusControl(previous);
        }
        void UpdatePanel()
        {
            if (view.Child is not PadPreview preview) return;
            preview.Highlight(selection);
            HighlightExtras(held);
            if (section == 3)
            {
                if (displayFrame == null) BuildMonitor(editor, view, UpdateExtras, SelectPressed);
                return;
            }
            editor.Children.Clear();
            if (selection == null)
            {
                editor.Children.Add(Label(T("Mappings"), 18.5, true));
                editor.Children.Add(Label(T("\nPress a gamepad button or select a control on screen.\n")));
                editor.Children.Add(Label(T("Select the center of a stick for its click or the outer ring for movement."), 13, false, true));
            }
            else ShowAssignment(editor, selection, ClearSelection, inventory?.Model ?? PadModel.Generic);
        }
        grid.PreviewKeyDown += (_, args) =>
        {
            if (args.Key == System.Windows.Input.Key.Escape && selection != null)
            {
                ClearSelection();
                args.Handled = true;
            }
        };
        if (section != 3)
        {
            displayFrame = frame =>
            {
                var sample = frame.Sample;
                var pad = frame.Devices.FirstOrDefault(d => d.Active) ?? frame.Devices.FirstOrDefault();
                if (sample?.Id != pad?.Id) sample = null;
                bool capture = sample != null && dialog == null && IsActive && monitorRequest?.Capture == true;
                var down = capture ? ButtonsDown(sample!) : [];
                UpdateExtras(pad, capture ? sample : null, down);
                if (capture)
                {
                    if (sample!.Standard is [var x, var y, var u, var v, _, _])
                    {
                        if (Math.Max(Math.Abs((int)x), Math.Abs((int)y)) > 20000) down.Add("LeftStick");
                        if (Math.Max(Math.Abs((int)u), Math.Abs((int)v)) > 20000) down.Add("RightStick");
                    }
                    SelectPressed(FreshPress(sample.Id, down));
                }
                else previousButtons = null;
                if (view.Child is PadPreview preview) preview.ShowPressed(down, capture ? sample!.Standard : []);
            };
        }
        if (agent?.Frame is { } initial)
        {
            var pad = section == 3 ? initial.Devices.FirstOrDefault(d => d.Id == initial.Sample?.Id)
                : initial.Devices.FirstOrDefault(d => d.Active) ?? initial.Devices.FirstOrDefault();
            UpdateExtras(pad, null, []);
        }
        if (selection is { Additional: false } && !controls.Contains(selection)) selection = null;
        if (selection is { Additional: true } && !shortcuts.ContainsKey(selection)) selection = null;
        RefreshDiagram();
        UpdatePanel();
        return grid;
    }

    private void ShowAssignment(StackPanel editor, PadControl control, Action clear, PadModel model)
    {
        var close = new Button { Content = "✕", BorderThickness = new Thickness(), ToolTip = T("Close selection (Esc)") };
        System.Windows.Automation.AutomationProperties.SetName(close, T("Close selection"));
        close.Click += (_, _) => clear();
        var header = new DockPanel();
        DockPanel.SetDock(close, Dock.Right);
        header.Children.Add(close);
        header.Children.Add(Label(T(PadPreview.ControlName(model, control)), 18.5, true));
        editor.Children.Add(header);

        int layer = section;
        var action = Preview.Actions.GetValueOrDefault((layer, control.Id));
        void Field(string name)
        {
            var label = Label(name);
            label.Margin = new Thickness(0, 18, 0, 7);
            editor.Children.Add(label);
        }
        void Choice(string name, string[] items, string selected, Action<string> change)
        {
            Field(name);
            var input = new ComboBox { Style = (Style)FindResource("SelectionComboBox"), IsEnabled = Editable };
            System.Windows.Automation.AutomationProperties.SetName(input, name);
            foreach (var item in items) input.Items.Add(new ComboBoxItem { Content = T(item) });
            input.SelectedIndex = Array.IndexOf(items, selected);
            input.SelectionChanged += (_, _) =>
            {
                if (input.SelectedIndex >= 0 && section == layer && selection == control) change(items[input.SelectedIndex]);
            };
            editor.Children.Add(input);
        }
        void Hint(string text)
        {
            var hint = Label(text, 13, false, true);
            hint.Margin = new Thickness(0, 9, 0, 0);
            editor.Children.Add(hint);
        }
        void Range(string title, string role, string key, double value, double min, double max, double step)
        {
            var label = Label("");
            label.Margin = new Thickness(0, 15, 0, 0);
            editor.Children.Add(label);
            var slider = new Slider
            {
                Minimum = min, Maximum = max, Value = value, TickFrequency = step, SmallChange = step,
                LargeChange = step * 5, IsSnapToTickEnabled = true, IsEnabled = Editable,
                Margin = new Thickness(0, 6, 0, 0), Foreground = Paint("Accent")
            };
            // WPF counts ticks from the minimum, which can be 1 or 0.1 for the cursor.
            if (role == "cursor" && key == "speed")
                slider.Ticks = new System.Windows.Media.DoubleCollection(
                    Enumerable.Range(1, (int)(max / step)).Select(i => i * step));
            System.Windows.Automation.AutomationProperties.SetName(slider, title);
            void ShowValue() => label.Text = $"{title} · {slider.Value:0.##}";
            ShowValue();
            double committed = value;
            void Commit()
            {
                if (committed == slider.Value) return;
                committed = slider.Value;
                var number = Math.Round(key == "deadZone" ? committed / 100 : committed, 4);
                Change(d => d.Edit(root => root["desktop"]![role]![key] = number), false);
            }
            slider.ValueChanged += (_, _) => { ShowValue(); if (!slider.IsMouseCaptureWithin) Commit(); };
            slider.LostMouseCapture += (_, _) => Commit();
            editor.Children.Add(slider);
        }
        void Bind(PadAction? binding) => Change(d => d.Bind(layer, control.Id, binding));
        if (control.IsMovement)
        {
            if (layer == 2)
            {
                Hint(T("Stick movement is configured in Desktop and stays the same while holding Shift. Clicks are mapped separately."));
                return;
            }
            Choice(T("Action"), ["Unassigned", "Cursor", "Scroll"], action?.Value ?? "Unassigned",
                role => Change(d => d.Stick(control.Id, role)));
            if (action != null)
            {
                bool cursor = action.Value == "Cursor";
                var role = cursor ? "cursor" : "scroll";
                Range(T("Dead zone (%)"), role, "deadZone", action.DeadZone, 0, 95, 1);
                Range(T("Speed"), role, "speed", action.Speed, cursor && action.Speed >= 1 ? 1 : .1, cursor ? 5000 : 60, cursor ? 50 : .1);
                Range(T("Acceleration"), role, "acceleration", action.Acceleration, 1, 4, .1);
            }
        }
        else
        {
            if (Preview.IsReserved(control.Id) && action == null)
            {
                Hint(T("Reserved for a shortcut. Change the shortcut to assign an action."));
                return;
            }
            Choice(T("Action"), ["Unassigned", "Keyboard", "Mouse", "Open virtual keyboard"], action?.Kind ?? "Unassigned",
                kind =>
                {
                    if (kind == "Keyboard")
                    {
                        if (PickKeys(this, KeyboardPickerMode.Combination) is { } result)
                        {
                            bool media = AppliedProfile.MediaKeys.Values.Contains(result.Value);
                            Bind(new("Keyboard", result.Value, media ? "Tap" : "Hold"));
                        }
                        else Navigate(layer);
                        return;
                    }
                    Bind(kind switch
                    {
                        "Mouse" => new("Mouse", "Left click"),
                        "Open virtual keyboard" => new(kind, kind),
                        _ => null
                    });
                });
            if (action?.Kind == "Keyboard")
            {
                Field(T("Key"));
                var key = CommandButton("", () =>
                {
                    if (PickKeys(this, KeyboardPickerMode.Combination, action.Value) is { } result)
                        Bind(action with { Value = result.Value });
                }, Editable);
                string shortcut = AppliedProfile.KeyboardLabel(action.Value);
                key.Content = new TextBlock { Text = shortcut, TextWrapping = TextWrapping.Wrap };
                key.HorizontalContentAlignment = HorizontalAlignment.Stretch;
                System.Windows.Automation.AutomationProperties.SetName(key, shortcut);
                editor.Children.Add(key);
                Choice(T("Mode"), ["Hold", "Tap"], action.Mode, mode => Bind(action with { Mode = mode }));
                Hint(action.Mode == "Hold" ? T("The key is released when you release the button.") : T("Each tap sends one keystroke."));
            }

            else if (action?.Kind == "Mouse")
                Choice(T("Button"), ["Left click", "Right click", "Middle click"], action.Value, button => Bind(action with { Value = button }));
        }
        if (action != null)
        {
            var remove = CommandButton(T("Remove mapping"), () =>
            {
                if (control.IsMovement) Change(d => d.Stick(control.Id, "Unassigned"));
                else Bind(null);
            }, Editable);
            remove.HorizontalAlignment = HorizontalAlignment.Left;
            remove.Margin = new Thickness(0, 16, 0, 0);
            editor.Children.Add(remove);
        }
        Hint(Editable ? T("Press a gamepad button or click a control to select it.") : T("Connect to the agent to edit."));
    }
}
