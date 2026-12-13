using System.Windows;
using System.Runtime.InteropServices;
using System.Windows.Automation;
using System.Windows.Interop;
using System.Windows.Controls;
using System.Windows.Media;
using System.Windows.Shapes;

namespace DesktopController;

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
    private static string[] SectionTitles() => ["General", T("Escritorio"), "Shift", T("Mando"), T("Acerca de")];
    private readonly Dictionary<string, (Button Button, Border Ring)> samples = new();
    private Palette theme = Themes[0];
    private int section = 1;
    private bool compact, narrow, shortWindow, rear;
    private ColumnDefinition side = new();
    private Viewbox? diagram;
    private double diagramLimit = 424;
    private bool darkTaskbar;
    private nint captionIcon;

    private const uint SetIconMessage = 0x0080;

    [DllImport("shell32.dll", EntryPoint = "ExtractIconExW", CharSet = CharSet.Unicode)]
    private static extern uint ExtractSmallIcon(string file, int index, nint largeIcon, out nint smallIcon, uint count);

    [DllImport("user32.dll", EntryPoint = "SendMessageW")]
    private static extern nint SendWindowMessage(nint window, uint message, nint wParam, nint lParam);

    [DllImport("user32.dll")]
    private static extern bool DestroyIcon(nint icon);

    public MainWindow()
    {
        InitializeComponent();
        ContentRendered += StartMonitoring;
        Activated += (_, _) => RefreshCapture();
        Deactivated += (_, _) => RefreshCapture();
        Closing += (_, args) => args.Cancel = !MayLeave(true);
        PreviewKeyDown += EditorKeys;
        UndoButton.Click += (_, _) => Change(d => d.Step(-1));
        RedoButton.Click += (_, _) => Change(d => d.Step(1));
        DiscardButton.Click += (_, _) =>
        {
            if (draft?.Dirty != true || Prompt(T("Descartar cambios"), T("Se recuperará el perfil activo y se borrará el historial del borrador."), ["Cancelar", "Descartar"]) == "Descartar") Discard();
        };
        ApplyButton.Click += (_, _) => SaveDraft();
        ValidateButton.Click += (_, _) => ValidateDraft();
        Closed += (_, _) => lifetime.Cancel();
        UpdateWindowIcon();
        SourceInitialized += (_, _) => SetCaptionIcon();
        DpiChanged += (_, _) => Dispatcher.InvokeAsync(SetCaptionIcon);
        Closed += (_, _) =>
        {
            if (captionIcon != 0) DestroyIcon(captionIcon);
        };
        Microsoft.Win32.SystemEvents.UserPreferenceChanged += OnPreferenceChanged;
        Closed += (_, _) => Microsoft.Win32.SystemEvents.UserPreferenceChanged -= OnPreferenceChanged;
        SizeChanged += ResizeLayout;
        preferences = LocalSettings.Load(LocalSettings.FileName, out notice);
        SetLanguage();
        if (notice == null) PublishKeyboard();
        ApplyTheme(Themes.FirstOrDefault(t => t.Name == preferences.Theme) ?? Themes[0]);
        SetFont(preferences.CustomFont);
        Navigate(StartupMode is null || !Environment.GetCommandLineArgs().Contains("--resident-editor") ? 0 : 1);
    }

    private void OnPreferenceChanged(object sender, Microsoft.Win32.UserPreferenceChangedEventArgs args)
        => Dispatcher.InvokeAsync(UpdateWindowIcon);

    private void UpdateWindowIcon()
    {
        // The taskbar follows the Windows system theme, independently of the app palette.
        const string key = @"HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";
        bool dark = Microsoft.Win32.Registry.GetValue(key, "SystemUsesLightTheme", 1) is 0;
        if (dark == darkTaskbar) return;
        string file = dark ? "DesktopController.Dark.ico" : "DesktopController.ico";
        var uri = new Uri($"pack://application:,,,/DesktopController;component/Assets/{file}");
        Icon = System.Windows.Media.Imaging.BitmapFrame.Create(uri);
        darkTaskbar = dark;
        SetCaptionIcon();
    }

    private void SetCaptionIcon()
    {
        // WPF's Icon sets both native icon slots. The taskbar uses the system
        // theme, but this window keeps the standard light Windows caption.
        // Set only ICON_SMALL to the original dark artwork.
        nint window = new WindowInteropHelper(this).Handle;
        if (window == 0) return;
        if (captionIcon == 0 && Environment.ProcessPath is { } exe)
            ExtractSmallIcon(exe, 0, 0, out captionIcon, 1);
        if (captionIcon != 0)
            SendWindowMessage(window, SetIconMessage, 0, captionIcon);
    }

    private static SolidColorBrush ColorBrush(string hex) =>
        new((Color)ColorConverter.ConvertFromString("#" + hex));

    private Brush Paint(string key) => (Brush)FindResource(key);

    private void ApplyTheme(Palette palette)
    {
        theme = palette;
        Resources["Bg"] = ColorBrush(theme.Bg);
        Resources["Low"] = ColorBrush(theme.Low);
        Resources["Ink"] = ColorBrush(theme.Ink);
        Resources["Card"] = ColorBrush(theme.Card);
        Resources["Accent"] = ColorBrush(theme.Accent);
        Resources["NavigationFocus"] = ColorBrush("33" + theme.Accent);
        Resources["Shell"] = ColorBrush(theme.Shell);
        Resources["Key"] = ColorBrush(theme.Key);
        bool light = palette.Name == "Arena";
        Resources["Connected"] = ColorBrush(light ? "20734A" : "74D69B");
        Resources["Connecting"] = ColorBrush(light ? "A55B08" : "F4BA58");
        Resources["Disconnected"] = ColorBrush(light ? "B02E35" : "FF8585");
        Resources["On"] = ColorBrush(theme.Name == "Arena" ? "ffffff" : "101512");
        foreach (var (name, alpha) in new[] { ("Line", "3d"), ("Rule", "82"), ("Muted", "ba"), ("Hover", "1a"), ("Edge", "14") })
            Resources[name] = ColorBrush(alpha + theme.Ink);
        foreach (var (name, sample) in samples)
        {
            var (button, frame) = sample;
            bool active = name == theme.Name;
            button.SetResourceReference(ForegroundProperty, active ? "Accent" : "Ink");
            button.FontWeight = active ? FontWeights.SemiBold : FontWeights.Normal;
            frame.SetResourceReference(BorderBrushProperty, active ? "Accent" : "Card");
        }
    }

    private void SetFont(bool custom) => FontFamily = custom
        ? new FontFamily(new Uri("pack://application:,,,/DesktopController;component/"), "./Fonts/#Geom")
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
        if (key is "Escritorio al iniciar" or "Shift")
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
