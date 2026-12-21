using System.Windows;
using System.Runtime.InteropServices;
using System.Windows.Automation;
using System.Windows.Interop;
using System.Windows.Controls;
using System.Windows.Media;
using System.Windows.Shapes;

namespace PadPal;

public partial class MainWindow : Window
{
    private record Palette(string Name, string Bg, string Low, string Card, string Ink, string Accent, string Shell, string Key);
    private static readonly Palette[] Themes =
    [
        new("Salvia","202925","19201d","303b34","faf3e6","abd29c","404b44","222823"),
        new("Lavanda","212337","16172a","32354c","f7f6ff","b9a7ff","41455e","202123"),
        new("Arena","f8eddf","ecddca","f3e5d4","30201a","ac3e10","50443e","332922"),
        new("Grafito","18191b","101113","292b2e","f5f6f7","96dafa","3c3e40","202123")
    ];
    private string[] Titles = [];
    private static string[] SectionTitles() => ["General", T("Desktop"), "Shift", T("Gamepad"), T("About")];
    private readonly Dictionary<string, (Button Button, Border Ring)> samples = new();
    private Palette theme = Themes[0];
    private int section;
    private bool compact, narrow, shortWindow, rear;
    private ColumnDefinition side = new();
    private Viewbox? diagram;
    private double diagramLimit = 424;
    private bool? darkTaskbar;

    private nint captionIcon;

    [DllImport("user32.dll")]
    private static extern nint CreateIconFromResourceEx(byte[] data, uint length, bool icon,
        uint version, int width, int height, uint flags);

    [DllImport("user32.dll", EntryPoint = "SendMessageW")]
    private static extern nint SendWindowMessage(nint window, uint message, nint wParam, nint lParam);

    [DllImport("user32.dll")]
    private static extern bool DestroyIcon(nint icon);

    [DllImport("dwmapi.dll")]
    private static extern int DwmSetWindowAttribute(nint window, uint attribute, ref int value, uint size);

    public MainWindow()
    {
        InitializeComponent();
        MinimizeButton.Click += (_, _) => SystemCommands.MinimizeWindow(this);
        MaximizeButton.Click += (_, _) =>
        {
            if (WindowState == WindowState.Maximized) SystemCommands.RestoreWindow(this);
            else SystemCommands.MaximizeWindow(this);
        };
        CloseButton.Click += (_, _) => Close();
        StateChanged += (_, _) => UpdateCaption();
        ContentRendered += StartMonitoring;
        Activated += (_, _) => RefreshCapture();
        Deactivated += (_, _) => RefreshCapture();
        Closing += (_, args) => args.Cancel = !MayLeave(true);
        PreviewKeyDown += EditorKeys;
        UndoButton.Click += (_, _) => Change(d => d.Step(-1));
        RedoButton.Click += (_, _) => Change(d => d.Step(1));
        DiscardButton.Click += (_, _) =>
        {
            if (draft?.Dirty != true || Prompt(T("Discard changes"), T("The active profile will be restored and draft history cleared."), ["Cancel", "Discard"]) == "Discard") Discard();
        };
        ApplyButton.Click += (_, _) => SaveDraft();
        ValidateButton.Click += (_, _) => ValidateDraft();
        Closed += (_, _) => { lifetime.Cancel(); busyMarker?.Dispose(); };
        UpdateWindowIcon();
        SourceInitialized += (_, _) => UpdateWindowIcon();
        DpiChanged += (_, _) => Dispatcher.InvokeAsync(() => { UpdateWindowIcon(); UpdateCaption(); });
        Closed += (_, _) => { if (captionIcon != 0) DestroyIcon(captionIcon); };
        Microsoft.Win32.SystemEvents.UserPreferenceChanged += OnPreferenceChanged;
        Closed += (_, _) => Microsoft.Win32.SystemEvents.UserPreferenceChanged -= OnPreferenceChanged;
        SizeChanged += ResizeLayout;
        preferences = LocalSettings.Load(LocalSettings.FileName, out notice);
        SetLanguage();
        if (notice == null) PublishKeyboard();
        ApplyTheme(Themes.FirstOrDefault(t => t.Name == preferences.Theme) ?? Themes[0]);
        SetFont(preferences.CustomFont);
        Navigate(0);
    }

    [DllImport("user32.dll")]
    private static extern int GetSystemMetricsForDpi(int index, uint dpi);

    private void UpdateCaption()
    {
        bool maximized = WindowState == WindowState.Maximized;
        // A maximized window extends beyond the work area by the frame plus its padded border.
        double scale = VisualTreeHelper.GetDpi(this).DpiScaleX;
        uint dpi = (uint)Math.Round(96 * scale);
        const int sizeFrame = 32, paddedBorder = 92;
        double inset = maximized ? (GetSystemMetricsForDpi(sizeFrame, dpi) +
            GetSystemMetricsForDpi(paddedBorder, dpi)) / scale : 0;
        WindowContent.Margin = new Thickness(inset);
        var chrome = System.Windows.Shell.WindowChrome.GetWindowChrome(this);
        chrome.CaptionHeight = 46 + inset - chrome.ResizeBorderThickness.Top;
        MaximizeButton.Content = maximized ? "\uE923" : "\uE922";
        MaximizeButton.ToolTip = maximized ? T("Restore") : T("Maximize");
        MinimizeButton.ToolTip = T("Minimize");
        CloseButton.ToolTip = T("Close");
    }

    private void OnPreferenceChanged(object sender, Microsoft.Win32.UserPreferenceChangedEventArgs args)
        => Dispatcher.InvokeAsync(UpdateWindowIcon);

    private void UpdateWindowIcon()
    {
        // The taskbar follows the Windows system theme, independently of the app palette.
        const string key = @"HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";
        bool dark = Microsoft.Win32.Registry.GetValue(key, "SystemUsesLightTheme", 1) is 0;
        bool darkCaption = Microsoft.Win32.Registry.GetValue(key, "AppsUseLightTheme", 1) is 0;
        if (dark != darkTaskbar)
        {
            string file = dark ? "PadPal.Dark.ico" : "PadPal.ico";
            var uri = new Uri($"pack://application:,,,/PadPal;component/Assets/{file}");
            Icon = System.Windows.Media.Imaging.BitmapFrame.Create(uri);
            darkTaskbar = dark;
        }

        var window = new WindowInteropHelper(this).Handle;
        if (window == 0) return;
        if (OperatingSystem.IsWindowsVersionAtLeast(10, 0, 22000))
        {
            const uint cornerPreference = 33; // DWMWA_WINDOW_CORNER_PREFERENCE
            int round = 2; // DWMWCP_ROUND, ignored by Windows when maximized or snapped
            DwmSetWindowAttribute(window, cornerPreference, ref round, sizeof(int));
        }
        const uint immersiveDarkMode = 20;
        int useDarkCaption = darkCaption && !SystemParameters.HighContrast ? 1 : 0;
        DwmSetWindowAttribute(window, immersiveDarkMode, ref useDarkCaption, sizeof(int));

        // Use the caption palette only for ICON_SMALL. ICON_BIG stays with the taskbar.
        int size = (int)Math.Round(16 * VisualTreeHelper.GetDpi(this).DpiScaleX);
        if (captionIcon != 0 && captionStyle == (useDarkCaption, size))
        {
            SendWindowMessage(window, 0x80, 0, captionIcon);
            return;
        }
        string name = useDarkCaption == 1 ? "PadPal.Dark.ico" : "PadPal.ico";
        var resource = Application.GetResourceStream(new Uri($"pack://application:,,,/PadPal;component/Assets/{name}"));
        using var reader = new System.IO.BinaryReader(resource.Stream);
        reader.BaseStream.Position = 4;
        int count = reader.ReadUInt16();
        var frames = new List<(int Size, int Length, int Offset)>();
        for (int i = 0; i < count; i++)
        {
            int width = reader.ReadByte();
            reader.BaseStream.Position += 7;
            frames.Add((width == 0 ? 256 : width, reader.ReadInt32(), reader.ReadInt32()));
        }
        var frame = frames.OrderBy(f => f.Size < size).ThenBy(f => Math.Abs(f.Size - size)).First();
        reader.BaseStream.Position = frame.Offset;
        byte[] bytes = reader.ReadBytes(frame.Length);
        nint next = CreateIconFromResourceEx(bytes, (uint)bytes.Length, true, 0x30000, size, size, 0);
        if (next == 0) return;
        SendWindowMessage(window, 0x80, 0, next);
        if (captionIcon != 0) DestroyIcon(captionIcon);
        captionIcon = next;
        captionStyle = (useDarkCaption, size);
    }

    private (int Dark, int Size) captionStyle;

    private static SolidColorBrush ColorBrush(string hex) =>
        new((Color)ColorConverter.ConvertFromString("#" + hex));

    private Brush Paint(string key) => (Brush)FindResource(key);

    internal static void StyleDialog(Window window, LocalSettings settings)
    {
        ApplyColors(window.Resources, Themes.FirstOrDefault(t => t.Name == settings.Theme) ?? Themes[0]);
        window.FontFamily = InterfaceFont(settings.CustomFont);
    }

    private static void ApplyColors(ResourceDictionary resources, Palette palette)
    {
        resources["Bg"] = ColorBrush(palette.Bg);
        resources["Low"] = ColorBrush(palette.Low);
        resources["Ink"] = ColorBrush(palette.Ink);
        resources["Card"] = ColorBrush(palette.Card);
        resources["Accent"] = ColorBrush(palette.Accent);
        resources["NavigationFocus"] = ColorBrush("33" + palette.Accent);
        resources["Shell"] = ColorBrush(palette.Shell);
        resources["Key"] = ColorBrush(palette.Key);
        bool light = palette.Name == "Arena";
        resources["Connected"] = ColorBrush(light ? "20734A" : "74D69B");
        resources["Connecting"] = ColorBrush(light ? "A55B08" : "F4BA58");
        resources["Disconnected"] = ColorBrush(light ? "B02E35" : "FF8585");
        resources["On"] = ColorBrush(palette.Name == "Arena" ? "ffffff" : "101512");
        foreach (var (name, alpha) in new[] { ("Line", "3d"), ("Rule", "82"), ("Muted", "ba"), ("Hover", "1a"), ("Edge", "14") })
            resources[name] = ColorBrush(alpha + palette.Ink);
    }

    private void ApplyTheme(Palette palette)
    {
        theme = palette;
        ApplyColors(Resources, palette);
        foreach (var (name, sample) in samples)
        {
            var (button, frame) = sample;
            bool active = name == theme.Name;
            button.SetResourceReference(ForegroundProperty, active ? "Accent" : "Ink");
            button.FontWeight = active ? FontWeights.SemiBold : FontWeights.Normal;
            frame.SetResourceReference(BorderBrushProperty, active ? "Accent" : "Card");
        }
    }

    private void SetFont(bool custom) => FontFamily = InterfaceFont(custom);

    private static FontFamily InterfaceFont(bool custom) => custom
        ? new FontFamily(new Uri("pack://application:,,,/PadPal;component/"), "./Fonts/#Geom")
        : SystemFonts.MessageFontFamily;

    private void ResizeLayout(object sender, SizeChangedEventArgs args)
    {
        double width = args.NewSize.Width;
        // Respect the same breakpoints as style.css in device-independent units.
        double scale = Math.Clamp(width * .0114, 14, 19) / 15;
        Scale.ScaleX = Scale.ScaleY = scale;
        diagramLimit = args.NewSize.Height * (args.NewSize.Height <= 820 ? .61 : .65) / scale;
        if (diagram != null) diagram.MaxHeight = diagramLimit;
        side.Width = new GridLength(width <= 1050 ? 220 / scale : Math.Clamp(width * .21, 238, 370) / scale);
        Nav.Width = width <= 780 ? double.NaN : (width <= 1050 ? 135 : Math.Clamp(width * .15, 165, 260)) / scale - 14;
        var mode = (width <= 1050, width <= 780, args.NewSize.Height <= 820);
        if (mode == (compact, narrow, shortWindow)) return;
        (compact, narrow, shortWindow) = mode;
        Grid.SetColumnSpan(StatusDetails, narrow ? 2 : 1);
        Grid.SetRow(Connection, narrow ? 1 : 0);
        Grid.SetColumn(Connection, narrow ? 0 : 1);
        Grid.SetColumnSpan(Connection, narrow ? 2 : 1);
        Connection.Margin = narrow ? new Thickness(0, 4, 0, 0) : new Thickness(12, 0, 0, 0);
        Navigate(section);
    }

    private void Navigate(int index)
    {
        if (index != section && (index == 3 || section == 3)) selection = null;
        displayFrame = null;
        section = index;
        if (index == 3) monitorRequest = monitorRequest is { InventoryOnly: false, Capture: false } ? monitorRequest : new();
        else RefreshCapture();
        UpdateChanges();
        Nav.Children.Clear();
        DockPanel.SetDock(Nav, narrow ? Dock.Top : Dock.Left);
        Nav.Margin = narrow ? new Thickness(4) : new Thickness(7, 18, 7, 18);
        Geometry[] icons =
        [
            Geometry.Parse("M10 2h4l1 3 3 1 3-1 2 4-3 2v3l2 2-2 4-3-1-2 1-1 3h-4l-1-3-3-1-3 1-2-4 3-2v-3L1 9l2-4 3 1 3-1z M16 12a4 4 0 1 1-8 0 4 4 0 1 1 8 0"),
            Geometry.Parse("M2 3h20v14H2zM12 17v4M7 21h10"),
            Geometry.Parse("M1 7l11-5 11 5-11 5zM1 12l11 5 11-5M1 17l11 5 11-5"),
            (Geometry)FindResource("Gamepad"),
            Geometry.Parse("M22 12a10 10 0 1 1-20 0 10 10 0 1 1 20 0M12 11v6M12 7v1")
        ];
        for (int i = 0; i < Titles.Length; i++)
        {
            int target = i;
            var icon = new Path { Style = (Style)FindResource("Icon"), Data = icons[i], Margin = new Thickness(0, 0, compact ? 6 : 15, 0) };
            var button = new Button
            {
                Content = Horizontal(icon, Label(Titles[i], compact ? 15 : 16, i == index)),
                HorizontalContentAlignment = HorizontalAlignment.Left,
                Padding = new Thickness(compact ? 6 : 14, compact ? 9 : 13, 4, compact ? 9 : 13),
                Style = (Style)FindResource("NavigationButton"),
                Margin = new Thickness(0, 0, 0, 4)
            };
            AutomationProperties.SetName(button, Titles[i]);
            if (i == index)
            {
                button.Tag = "Selected";
                button.SetResourceReference(BackgroundProperty, "Low");
                button.SetResourceReference(BorderBrushProperty, "Accent");
            }
            button.Click += (_, _) => { if (target != section && !MayLeave(false)) return; Navigate(target); ((Button)Nav.Children[target]).Focus(); };
            DockPanel.SetDock(button, narrow ? Dock.Left : i == 4 ? Dock.Bottom : Dock.Top);
            Nav.Children.Add(button);
        }
        samples.Clear();
        diagram = null;
        Page.Content = index switch { 0 => General(), 4 => About(), _ => Mapping() };
        Scroll.ScrollToTop();
    }

    private static StackPanel Horizontal(params UIElement[] children)
    {
        var row = new StackPanel { Orientation = Orientation.Horizontal };
        foreach (var item in children) row.Children.Add(item);
        return row;
    }

    private static TextBlock Label(string text, double size = 15, bool bold = false, bool muted = false)
    {
        var label = new TextBlock
        {
            Text = text,
            FontSize = size,
            TextWrapping = TextWrapping.Wrap,
            FontWeight = bold ? FontWeights.SemiBold : FontWeights.Normal,
            VerticalAlignment = VerticalAlignment.Center
        };
        if (muted) label.SetResourceReference(TextBlock.ForegroundProperty, "Muted");
        return label;
    }

    private CheckBox Toggle(string key)
    {
        if (key is "Desktop at startup" or "Shift")
        {
            bool shift = key == "Shift";
            var toggle = new CheckBox { IsChecked = shift ? Preview.ShiftEnabled : Preview.DesktopOnStart, IsEnabled = Editable };
            AutomationProperties.SetName(toggle, T(key));
            toggle.Click += (_, _) => Change(d => d.Edit(root => root[shift ? "shift" : "desktop"]!["enabled"] = toggle.IsChecked == true));
            return toggle;
        }
        throw new ArgumentOutOfRangeException(nameof(key));
    }
}
