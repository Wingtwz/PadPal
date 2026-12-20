using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Media;

namespace DesktopController;

public partial class MainWindow
{
    private static Border Frame(UIElement child, string color, Thickness thickness, double radius = 0)
    {
        var frame = new Border { Child = child, BorderThickness = thickness, CornerRadius = new CornerRadius(radius) };
        frame.SetResourceReference(BorderBrushProperty, color);
        return frame;
    }

    private DockPanel SettingsPage(UIElement content)
    {
        var page = new DockPanel
        {
            Margin = new Thickness(compact ? 15 : 27, shortWindow ? 15 : 20, compact ? 15 : 27, 15),
            MaxWidth = 1450
        };
        var title = Frame(Label(Titles[section], 30, true), "Rule", new Thickness(0, 0, 0, 1));
        title.Padding = new Thickness(0, 0, 0, 12);
        title.Margin = new Thickness(0, 0, 0, 15);
        DockPanel.SetDock(title, Dock.Top);
        page.Children.Add(title);
        page.Children.Add(content);
        return page;
    }

    private Border Card(string heading, params UIElement[] rows)
    {
        var stack = new StackPanel();
        if (heading.Length > 0) stack.Children.Add(Label(heading, 18.5, true));
        double gap = shortWindow ? 11 : 14;
        for (int i = 0; i < rows.Length; i++)
        {
            bool first = stack.Children.Count == 0;
            var row = Frame(rows[i], "Line", new Thickness(0, first ? 0 : 1, 0, 0));
            row.Padding = new Thickness(0, first ? 4 : gap, 0, i == rows.Length - 1 ? 4 : gap);
            if (i == 0 && !first) row.Margin = new Thickness(0, 12, 0, 0);
            stack.Children.Add(row);
        }
        var card = Frame(stack, "Edge", new Thickness(1), 14);
        card.SetResourceReference(BackgroundProperty, "Card");
        card.Padding = new Thickness(18, shortWindow ? 13 : 16, 18, shortWindow ? 13 : 16);
        card.Margin = new Thickness(0, 0, 0, 16);
        card.VerticalAlignment = VerticalAlignment.Top;
        return card;
    }

    private static DockPanel Row(string title, FrameworkElement control, string? hint = null) =>
        RowWithHint(title, control, hint == null ? null : Label(hint, 13, false, true));

    private static DockPanel RowWithHint(string title, FrameworkElement control, TextBlock? hint)
    {
        var row = new DockPanel();
        DockPanel.SetDock(control, Dock.Right);
        control.Margin = new Thickness(12, 0, 0, 0);
        row.Children.Add(control);
        var labels = new StackPanel { VerticalAlignment = VerticalAlignment.Center };
        labels.Children.Add(Label(title));
        if (hint != null) labels.Children.Add(hint);
        row.Children.Add(labels);
        return row;
    }

    private DockPanel General()
    {
        var grid = new Grid();
        grid.ColumnDefinitions.Add(new ColumnDefinition());
        if (!compact) grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1.1, GridUnitType.Star) });
        grid.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        if (compact) grid.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        var left = new StackPanel { Margin = new Thickness(0, 0, compact ? 0 : 10, 0) };
        var right = new StackPanel { Margin = new Thickness(compact ? 0 : 10, 0, 0, 0) };
        Grid.SetColumn(right, compact ? 0 : 1);
        Grid.SetRow(right, compact ? 1 : 0);
        grid.Children.Add(left);
        grid.Children.Add(right);
        var mode = StartupMode;
        left.Children.Add(ServiceCard(mode));
        var vibration = Setting(T("Vibrar al cambiar de estado"), Preview.VibrateOnToggle,
            Editable ? enabled => Change(d => d.Edit(root => root["desktop"]!["vibrateOnToggle"] = enabled)) : null);
        var games = Setting(T("Suspender en pantalla completa"), Preview.PauseOnFullscreen,
            Editable ? enabled => Change(d => d.Edit(root => root["pauseOnFullscreen"] = enabled)) : null);
        var browsers = Setting(T("Exceptuar navegadores"), Preview.ExcludeBrowsers,
            Editable && Preview.PauseOnFullscreen
                ? enabled => Change(d => d.Edit(root => root["excludeBrowsers"] = enabled)) : null);
        var browserRow = Row(T("Exceptuar navegadores"), browsers);
        browserRow.Margin = new Thickness(18, 0, 0, 0);
        browserRow.Opacity = browsers.IsEnabled ? 1 : .65;
        left.Children.Add(Card(T("Escritorio"),
            Row(T("Activar al iniciar el agente"), Toggle("Escritorio al iniciar")),
            Row(T("Vibrar al cambiar de estado"), vibration),
            Row(T("Suspender en pantalla completa"), games, T("Shift sigue disponible.")),
            browserRow));
        left.Children.Add(UpdateCard());
        if (mode == null) left.Children.Insert(1, LibraryCard(false));

        var appearance = new StackPanel();
        appearance.Children.Add(Label(T("Tema")));
        var previews = new System.Windows.Controls.Primitives.UniformGrid { Rows = 1, Margin = new Thickness(-4, 7, -4, 16) };
        foreach (var palette in Themes) previews.Children.Add(ThemeButton(palette));
        appearance.Children.Add(previews);
        ApplyTheme(theme);
        var font = Setting(T("Fuente personalizada"), preferences.CustomFont, value => SavePreferences(preferences with { CustomFont = value }));
        string FontName() => font.IsChecked == true ? "Geom" : T("Fuente del sistema");
        var fontRow = Row(T("Fuente personalizada"), font);
        var fontHint = Label(FontName(), 13, false, true);
        ((StackPanel)fontRow.Children[1]).Children.Add(fontHint);
        font.Click += (_, _) =>
        {
            SetFont(font.IsChecked == true);
            fontHint.Text = FontName();
        };
        appearance.Children.Add(fontRow);
        var language = new ComboBox { Style = (Style)FindResource("ControllerSelector"), MinWidth = 120,
            ItemsSource = new[] { "Español", "English" }, SelectedIndex = preferences.Language == "en" ? 1 : 0 };
        System.Windows.Automation.AutomationProperties.SetName(language, T("Idioma"));
        if (restoreLanguageFocus)
        {
            restoreLanguageFocus = false;
            language.Loaded += (_, _) => { language.Focus(); language.BringIntoView(); };
        }
        language.SelectionChanged += (_, _) =>
        {
            if (language.SelectedIndex < 0) return;
            restoreLanguageFocus = language.IsKeyboardFocusWithin || language.IsDropDownOpen;
            SavePreferences(preferences with { Language = language.SelectedIndex == 1 ? "en" : "es" });
            ResetValidation();
            SetLanguage();
            Navigate(section);
        };
        var languageRow = Row(T("Idioma"), language, T("El teclado en pantalla se actualiza al volver a abrirlo."));
        languageRow.Margin = new Thickness(0, 14, 0, 0);
        appearance.Children.Add(languageRow);
        right.Children.Add(Card(T("Apariencia"), appearance));
        if (mode != null) right.Children.Add(LibraryCard(true));
        right.Children.Add(Card("", Row(T("Avanzado"), CommandButton(T("Opciones    ›"), Advanced), T("Configuración local y diagnóstico"))));
        return SettingsPage(grid);
    }

    private Button ThemeButton(Palette palette)
    {
        var preview = new Grid { Height = 65 };
        var lines = new StackPanel { VerticalAlignment = VerticalAlignment.Center };
        foreach (var color in new[] { palette.Accent, palette.Shell })
            lines.Children.Add(new Border { Background = ColorBrush(color), Height = 7, CornerRadius = new CornerRadius(4), Margin = new Thickness(9, 4, 9, 4) });
        preview.ColumnDefinitions.Add(new ColumnDefinition());
        preview.ColumnDefinitions.Add(new ColumnDefinition());
        preview.Children.Add(lines);
        var block = new Border { Background = ColorBrush(palette.Shell), Height = 23, CornerRadius = new CornerRadius(4), Margin = new Thickness(0, 8, 9, 0) };
        Grid.SetColumn(block, 1);
        preview.Children.Add(block);
        var tile = new Border
        {
            Child = preview,
            CornerRadius = new CornerRadius(9),
            Background = ColorBrush(palette.Bg),
            BorderBrush = ColorBrush("99888888"),
            BorderThickness = new Thickness(1)
        };
        var ring = Frame(tile, "Accent", new Thickness(2), 13);
        ring.Padding = new Thickness(2);
        var button = new Button
        {
            Style = (Style)FindResource("ThemeButton"),
            Content = ring,
            Tag = T(palette.Name)
        };
        AutomationProperties.SetName(button, T(palette.Name));
        button.Click += (_, _) =>
        {
            ApplyTheme(palette);
            SavePreferences(preferences with { Theme = palette.Name });
        };
        samples.Add(palette.Name, (button, ring));
        return button;
    }

    private DockPanel About()
    {
        var stack = new StackPanel();
        stack.Children.Add(Card("Desktop Controller",
            Label($"{T("Configurador")} {CurrentVersion} · Windows x64 · {T("Perfil JSON v1")}"),
            Label(T("Ctrl + S   Guardar y aplicar     ·     Ctrl + Z   Deshacer     ·     Ctrl + Y   Rehacer"), 14)));
        stack.Children.Add(Card(T("Estado del agente"), Label(agent == null
            ? T("Sin conexión. Consulta General para comprobar la biblioteca y el servicio.")
            : $"{T("Agente")} {agent.Agent} · PID {agent.Pid} · {agent.Sdl} · {T("Revisión")} {agent.Revision}\n" +
              $"{(agent.Mode == "service" ? T("Servicio de Windows") : T("Inicio manual"))} · {(agent.Apply ? T("Edición directa") : T("Solo consulta"))}\n" +
              $"{T("Instancia")} {agent.Instance}")));
        stack.Children.Add(Card(T("Componentes"), Label(T("SDL3 · Biblioteca externa · Licencia zlib")),
            Label("Geom · SIL Open Font License 1.1"),
            CommandButton(T("Licencia de Geom"), () =>
            {
                using var stream = typeof(MainWindow).Assembly.GetManifestResourceStream("DesktopController.OFL.txt")!;
                using var reader = new System.IO.StreamReader(stream);
                Prompt("Geom", reader.ReadToEnd(), ["Cerrar"]);
            })));
        return SettingsPage(stack);
    }
}
