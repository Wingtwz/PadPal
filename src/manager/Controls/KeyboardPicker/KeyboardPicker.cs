using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Media;
using System.Windows.Interop;

namespace PadPal;

internal sealed class KeyboardPicker : UserControl
{
    private const double Unit = 48;
    private readonly Canvas board = new() { Width = 22.7 * Unit, Height = 6.3 * Unit };
    private readonly List<(KeyboardKey Key, Button Button)> buttons = [];
    private readonly TextBlock preview = new() { FontSize = 17, FontWeight = FontWeights.SemiBold, TextWrapping = TextWrapping.Wrap };
    private List<KeyboardKey> keys = [];
    private readonly Button geometry = new() { Margin = new Thickness(22, 0, 0, 0), Focusable = false };
    private bool? iso;
    private WindowsKeyboard input = WindowsKeyboard.Current;
    internal KeyboardSelection Selection { get; }
    internal event Action? Changed;
    private readonly CheckBox extras = new() { VerticalAlignment = VerticalAlignment.Center };

    internal KeyboardPicker(KeyboardPickerMode mode, string? value, int? vk)
    {
        Selection = new(mode);

        var panel = new StackPanel();
        Content = panel;
        panel.Children.Add(new Viewbox { Child = board, Stretch = Stretch.Uniform, ClipToBounds = true });
        var options = new StackPanel { Orientation = Orientation.Horizontal, Margin = new Thickness(0, 15, 0, 15) };
        AutomationProperties.SetName(extras, T("Additional keys"));
        options.Children.Add(extras);
        var caption = new TextBlock { Text = T("Additional keys") + "  ·  F13–F24", Margin = new Thickness(10, 0, 0, 0),
            VerticalAlignment = VerticalAlignment.Center, Cursor = Cursors.Hand };
        caption.MouseLeftButtonUp += (_, _) => extras.IsChecked = !extras.IsChecked;
        options.Children.Add(caption);
        options.Children.Add(geometry);
        geometry.ToolTip = T("Switch between automatic, ISO and ANSI geometry");
        geometry.Click += (_, _) =>
        {
            iso = iso switch { null => true, true => false, false => null };
            Rebuild();
        };
        panel.Children.Add(options);
        panel.Children.Add(preview);
        extras.Checked += (_, _) => Expand(true);
        extras.Unchecked += (_, _) => Expand(false);
        Rebuild();
        Selection.Initialize(keys, value, vk);
        Update();
    }

    internal void RefreshLayout(nint layout)
    {
        if (input.Handle == layout) return;
        input = new WindowsKeyboard(layout);
        Rebuild();
    }

    private void Rebuild()
    {
        bool useIso = iso ?? input.Iso;
        geometry.Content = input.Language + "   ·   " + (iso == null ? T("Auto") + "  " : "") + (useIso ? "ISO" : "ANSI");
        keys = KeyboardLayout.Build(Localization.English, input, useIso);
        buttons.Clear();
        board.Children.Clear();
        foreach (var key in keys)
        {
            var label = new TextBlock { Text = key.Label, TextAlignment = TextAlignment.Center,
                FontSize = key.Label.Length > 3 ? 13 : 16, FontWeight = FontWeights.Medium };
            var button = new Button
            {
                Content = new Viewbox { Child = label, StretchDirection = StretchDirection.DownOnly },
                Width = key.Width * Unit - 5, Height = key.Height * Unit - 5,
                HorizontalContentAlignment = HorizontalAlignment.Stretch, Padding = new Thickness(4),
                Focusable = false, ToolTip = Describe(key)
                    + (key.Shift == null ? "" : "   ·   Shift  " + key.Shift)
                    + (key.AltGr == null ? "" : "   ·   AltGr  " + key.AltGr),
                IsEnabled = key.Vk != 0 && (!Selection.Single || key.Vk is not (91 or 92))
            };
            AutomationProperties.SetName(button, Describe(key));
            Canvas.SetLeft(button, key.X * Unit + 2.5);
            Canvas.SetTop(button, key.Y * Unit + 2.5);
            board.Children.Add(button);
            buttons.Add((key, button));
            button.MouseEnter += (_, _) => button.SetResourceReference(ForegroundProperty, "Ink");
            button.MouseLeave += (_, _) => button.SetResourceReference(ForegroundProperty, Selection.Highlight(key) ? "On" : "Ink");
            button.Click += (_, _) => { Selection.Click(key); Update(); };
        }
        Expand(extras.IsChecked == true);
        Update();
    }

    private void Expand(bool show)
    {
        board.Height = (show ? 7.6 : 6.3) * Unit;
        foreach (var (key, button) in buttons)
            if (key.Y > 6.3) button.Visibility = show ? Visibility.Visible : Visibility.Collapsed;
    }

    internal static string Describe(KeyboardKey key)
    {
        if (key.Name.StartsWith("NumPad")) return "Num " + key.Label;
        if (key.Vk is 106 or 107 or 109 or 110 or 111) return "Num " + key.Label;
        if (key.Vk == 8) return T("Backspace");
        if (key.Vk == 13) return "Enter";
        if (key.Vk is >= 166 and <= 179)
            return T(AppliedProfile.MediaKeys.First(p => p.Value == key.Name).Key);
        return key.Label.Replace('\n', ' ');
    }

    internal static string KeyLabel(int vk) =>
        KeyboardLayout.Build(Localization.English).FirstOrDefault(k => k.Vk == vk) is { } key
            ? Describe(key) : KeyInterop.KeyFromVirtualKey(vk).ToString();

    internal void Clear() { Selection.Clear(); Update(); }

    private readonly List<int> pressed = [];

    internal void Capture(object sender, KeyEventArgs e)
    {
        e.Handled = true;
        if (e.IsRepeat) return;
        var physical = e.Key == Key.System ? e.SystemKey : e.Key;
        int vk = KeyInterop.VirtualKeyFromKey(physical);
        if (KeyboardLayout.Name(vk) == null || (Selection.Single && vk is 91 or 92))
        {
            preview.Text = T("Unsupported key. Press another key.");
            return;
        }
        int[] modifiers = [91, 92, 160, 161, 162, 163, 164, 165];
        pressed.RemoveAll(k => !Keyboard.IsKeyDown(KeyInterop.KeyFromVirtualKey(k)));
        if (!pressed.Contains(vk)) pressed.Add(vk);
        Selection.Physical(vk, pressed.Concat(modifiers.Where(k => Keyboard.IsKeyDown(KeyInterop.KeyFromVirtualKey(k)))));
        Update();
    }

    private void Update()
    {
        if (buttons.Any(pair => pair.Key.Y > 6.3 && Selection.Highlight(pair.Key))) extras.IsChecked = true;
        foreach (var (key, button) in buttons)
        {
            bool selected = Selection.Highlight(key);
            var legend = (TextBlock)((Viewbox)button.Content).Child;
            legend.Text = Selection.HasModifier("AltGr") && key.AltGr != null ? key.AltGr
                : Selection.HasModifier("Shift") && key.Shift != null ? key.Shift : key.Label;
            button.SetResourceReference(BackgroundProperty, selected ? "Accent" : "Card");
            button.SetResourceReference(ForegroundProperty, selected && !button.IsMouseOver ? "On" : "Ink");
            button.SetResourceReference(BorderBrushProperty, selected ? "Accent" : "Rule");
        }
        string text = Selection.Single
            ? Selection.Vk is int vk ? (keys.FirstOrDefault(k => k.Vk == vk) is { } current ? Describe(current) : KeyLabel(vk)) : T("Off")
            : string.Join(" + ", Selection.Value.Split('+', StringSplitOptions.RemoveEmptyEntries)
                .Select(name => keys.FirstOrDefault(k => k.Name == name) is { } key ? Describe(key) : name));
        preview.Text = T("Selection") + "   " + (text.Length == 0 ? "—" : text);
        if (Selection.LimitReached) preview.Text += "   ·   " + T("Maximum 5 keys. Remove a key to add another.");
        Changed?.Invoke();
    }
}

public partial class MainWindow
{
    private KeyboardSelection? PickKeys(Window owner, KeyboardPickerMode mode, string? value = null, int? vk = null)
    {
        var picker = new KeyboardPicker(mode, value, vk);
        var panel = new StackPanel { Margin = new Thickness(24) };
        string title = mode == KeyboardPickerMode.SingleKey ? T("Shift key") : T("Capture shortcut");
        var window = new Window
        {
            Owner = owner, Title = title, ShowInTaskbar = false, WindowStartupLocation = WindowStartupLocation.CenterOwner,
            Width = Math.Min(1160, SystemParameters.WorkArea.Width * .96), SizeToContent = SizeToContent.Height,
            ResizeMode = ResizeMode.NoResize, Language = Language, FontFamily = FontFamily, FontSize = 15,
            Background = Paint("Card"), Foreground = Paint("Ink"),
            Content = new ScrollViewer { Content = panel, VerticalScrollBarVisibility = ScrollBarVisibility.Auto,
                MaxHeight = SystemParameters.WorkArea.Height * .9 }
        };
        window.Resources.MergedDictionaries.Add(Resources);
        panel.Children.Add(Label(title, 20, true));
        var hint = Label(T(mode == KeyboardPickerMode.SingleKey
            ? "Click or press one key. Clear the selection to disable it."
            : "Click to select or deselect up to 5 keys, or press them together on your keyboard."), 14);
        hint.Margin = new Thickness(0, 6, 0, 20);
        panel.Children.Add(hint);
        panel.Children.Add(picker);
        var row = new DockPanel { LastChildFill = false, Margin = new Thickness(0, 20, 0, 0) };
        panel.Children.Add(row);
        row.Children.Add(CommandButton("Clear selection", picker.Clear));
        var accept = CommandButton("OK", () => window.DialogResult = true, picker.Selection.CanAccept);
        picker.Changed += () => accept.IsEnabled = picker.Selection.CanAccept;
        accept.Background = Paint("Accent");
        accept.Foreground = Paint("On");
        accept.Margin = new Thickness(10, 0, 0, 0);
        var cancel = CommandButton("Cancel", () => window.DialogResult = false);
        foreach (var button in new[] { accept, cancel })
        {
            DockPanel.SetDock(button, Dock.Right);
            row.Children.Add(button);
        }
        window.SourceInitialized += (_, _) =>
        {
            var source = (HwndSource)PresentationSource.FromVisual(window)!;
            source.AddHook((nint hwnd, int message, nint wParam, nint lParam, ref bool handled) =>
            {
                if (message == 0x0051) picker.RefreshLayout(lParam); // WM_INPUTLANGCHANGE
                return 0;
            });
        };
        window.Activated += (_, _) => picker.RefreshLayout(WindowsKeyboard.Current.Handle);
        window.ContentRendered += (_, _) => Keyboard.Focus(accept);
        window.PreviewKeyDown += picker.Capture;
        window.PreviewKeyUp += (_, e) => e.Handled = true;
        var previous = dialog;
        dialog = window;
        window.Activated += (_, _) => RefreshCapture();
        window.Deactivated += (_, _) => RefreshCapture();
        try { return window.ShowDialog() == true ? picker.Selection : null; }
        finally { dialog = previous; RefreshCapture(); }
    }
}
