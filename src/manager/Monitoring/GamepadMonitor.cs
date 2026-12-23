using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;

namespace PadPal;

public partial class MainWindow
{
    private volatile MonitorRequest? monitorRequest;
    private Action<MonitorFrame>? displayFrame;
    private static string[] StandardButtons => AppliedProfile.StandardButtons;

    private static HashSet<string> ButtonsDown(GamepadSample sample)
    {
        var down = sample.Pressed.Select(i => StandardButtons[i]).ToHashSet();
        if (sample.Standard is [_, _, _, _, var lt, var rt])
        {
            if (lt >= 16000) down.Add("LT");
            if (rt >= 16000) down.Add("RT");
        }
        return down;
    }

    private void BuildMonitor(StackPanel editor, Viewbox view, Action<GamepadInfo?, GamepadSample?, HashSet<string>> updateExtras, Action<PadControl> select)
    {
        TextBlock Line(string value = "", bool muted = false)
        {
            var text = Label(value, muted ? 13 : 15, false, muted);
            text.Style = (Style)FindResource("MonitorLine");
            text.Margin = new Thickness(0, 13, 0, 0);
            editor.Children.Add(text);
            return text;
        }
        editor.Children.Add(Label(T("Live input"), 18.5, true));
        var device = Line();
        device.TextWrapping = TextWrapping.Wrap;
        var live = Line(agent == null ? T("Disconnected from agent") : T("Looking for gamepads…"));
        var selector = new ComboBox { Visibility = Visibility.Collapsed, Margin = new Thickness(0, 14, 0, 0), Style = (Style)FindResource("SelectionComboBox") };
        AutomationProperties.SetName(selector, T("Test gamepad"));
        editor.Children.Add(selector);
        var details = Line();
        var axes = Line();
        var raw = Line("", true);
        var rumble = new Button
        {
            Content = T("Test vibration"), IsEnabled = false, FontWeight = FontWeights.Bold, Margin = new Thickness(0, 16, 0, 0),
            Background = Paint("Accent"), Foreground = Paint("On"), BorderThickness = new Thickness()
        };
        editor.Children.Add(rumble);
        var result = Line("", true);
        var missing = Line("", true);
        var note = Line("", true);
        uint? current = null;
        HashSet<string>? previous = null;
        bool updating = false;
        selector.SelectionChanged += (_, _) =>
        {
            if (updating || selector.SelectedItem is not ComboBoxItem { Tag: uint id }) return;
            monitorRequest = new(id);
            rumble.IsEnabled = false;
            result.Text = "";
        };
        rumble.Click += (_, _) =>
        {
            if (current == null || current != monitorRequest?.Selected) return;
            monitorRequest = new(current, true);
            rumble.IsEnabled = false;
            result.Text = T("Requesting pulse…");
        };
        displayFrame = frame =>
        {
            var sample = frame.Sample;
            var pad = frame.Devices.FirstOrDefault(d => d.Id == sample?.Id);
            if (monitorRequest?.Selected is uint wanted && wanted != pad?.Id && frame.Devices.Any(d => d.Id == wanted)) return;
            if (current != pad?.Id || frame.Pulse != null || monitorRequest?.Selected != pad?.Id)
            {
                if (current != pad?.Id) previous = null;
                current = pad?.Id;
                monitorRequest = new(current);
                result.Text = frame.Pulse switch
                {
                    "accepted" => T("SDL accepted the 200 ms pulse."),
                    "unsupported" => T("Vibration unavailable."),
                    "busy" => T("Wait a second before testing again."),
                    "absent" => T("Gamepad disconnected."),
                    "rejected" => T("SDL rejected the pulse."),
                    _ => pad is { Rumble: false } ? T("Vibration unavailable.") : ""
                };
            }
            rumble.IsEnabled = pad?.Rumble == true && monitorRequest?.Pulse != true;
            updating = true;
            if (!selector.Items.Cast<ComboBoxItem>().Select(item => (uint)item.Tag).SequenceEqual(frame.Devices.Select(d => d.Id)))
            {
                selector.Items.Clear();
                foreach (var d in frame.Devices)
                    selector.Items.Add(new ComboBoxItem { Content = $"#{d.Id} · {d.DisplayName}", Tag = d.Id, ToolTip = d.DisplayName });
                selector.Visibility = frame.Devices.Length > 1 ? Visibility.Visible : Visibility.Collapsed;
            }
            selector.SelectedIndex = Array.IndexOf(frame.Devices, pad);
            updating = false;
            device.Text = frame.Devices.Length == 1 ? pad?.DisplayName ?? "" : "";
            var preview = (PadPreview)view.Child;
            if (sample == null || pad == null)
            {
                live.Text = frame.Error ?? T("No gamepad detected");
                details.Text = axes.Text = raw.Text = missing.Text = note.Text = "";
                preview.ShowPressed([], []);
                updateExtras(null, null, []);
                return;
            }
            var down = ButtonsDown(sample);
            updateExtras(pad, sample, down);
            if (IsActive && previous != null)
            {
                var newlyPressed = PadPreview.Controls.FirstOrDefault(c => down.Contains(c.Id) && !previous.Contains(c.Id));
                if (newlyPressed != null) select(newlyPressed);
            }
            previous = down;
            ((PadPreview)view.Child).ShowPressed(down, sample.Standard);
            string buttons = string.Join(" + ", sample.Raw.Where(i => !down.Contains($"button:{i}")).Select(i => $"B{i}"));
            string hats = string.Join("  ", sample.Directions.Select((v, i) => $"H{i} {v}"));
            live.Text = down.Count > 0 ? string.Join(" + ", down.Select(id => id.StartsWith("button:") ? "B" + id[7..] :
                pad.Model.Label(id) switch { "Back" => T("View"), var name => T(name) })) : buttons.Length > 0 ? buttons :
                sample.Directions.Any(v => v != 0) ? hats :
                sample.Standard.Take(4).Any(v => Math.Abs((int)v) > 6500) ? T("Stick moving") : T("Idle");
            details.Text = $"{(pad.Kind < 0 ? T("No standard mapping") : T("Standard"))} · {pad.Buttons} {T("buttons")} · {pad.Axes} {T("axes")} · {pad.Hats} {(pad.Hats == 1 ? "hat" : "hats")}";
            axes.Text = string.Join("   ", sample.Values.Select((v, i) => $"E{i} {v / (v < 0 ? 32768d : 32767d):0.00}"));
            raw.Text = string.Join("   ", new[] { down.Count > 0 ? buttons : "", hats }.Where(s => s.Length > 0));
            missing.Text = pad.Missing.Length == 0 ? "" : T("Saved mappings unsupported in this mode · ") +
                string.Join(", ", pad.Missing.Select(id => T(pad.Model.Label(AppliedProfile.Id(id))) + (id == "pad:misc1" ? " (misc1)" : "")));
            note.Text = pad.Active ? T("Mappings still work when Desktop is active.") :
                T("Selection only affects this test.");
        };
    }
}
