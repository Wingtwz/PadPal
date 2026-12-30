using System.Diagnostics;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Media;

namespace PadPal;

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

    private Border Card(string heading, params UIElement[] rows) =>
        Card(heading.Length > 0 ? Label(heading, 18.5, true) : null, rows);

    private Border Card(UIElement? heading, params UIElement[] rows)
    {
        var stack = new StackPanel();
        if (heading != null) stack.Children.Add(heading);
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

    private (Grid Grid, StackPanel Left, StackPanel Right) SettingsColumns()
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
        return (grid, left, right);
    }

    private DockPanel General()
    {
        var (grid, left, right) = SettingsColumns();
        var mode = StartupMode;
        left.Children.Add(ServiceCard(mode));
        var startup = Setting(T("Enable layer when PadPal starts"), Preview.DesktopOnStart,
            Editable ? enabled => Change(d => d.Edit(root => root["desktop"]!["enabled"] = enabled)) : null);
        var vibration = Setting(T("Vibrate on toggle"), Preview.VibrateOnToggle,
            Editable ? enabled => Change(d => d.Edit(root => root["desktop"]!["vibrateOnToggle"] = enabled)) : null);
        var games = Setting(T("Pause in full screen"), Preview.PauseOnFullscreen,
            Editable ? enabled => Change(d => d.EditDocument(root => root["pauseOnFullscreen"] = enabled)) : null);
        var browsers = Setting(T("Exclude browsers"), Preview.ExcludeBrowsers,
            Editable && Preview.PauseOnFullscreen
                ? enabled => Change(d => d.EditDocument(root => root["excludeBrowsers"] = enabled)) : null);
        var browserRow = Row(T("Exclude browsers"), browsers);
        browserRow.Margin = new Thickness(18, 0, 0, 0);
        browserRow.Opacity = browsers.IsEnabled ? 1 : .65;
        left.Children.Add(Card(T("Desktop"),
            Row(T("Enable layer when PadPal starts"), startup),
            Row(T("Vibrate on toggle"), vibration),
            Row(T("Pause in full screen"), games, T("Shift remains available.")),
            browserRow));
        var advanced = new List<UIElement>
        {
            Row(T("Advanced"), CommandButton(T("Options    ›"), Advanced),
                T("Local settings and diagnostics"))
        };
        if (mode != null && agent?.UnsafeCustomSdl == true)
            advanced.Add(Label(T("Custom SDL permissions have changed. Open Advanced to review SDL3."), 14));
        if (!string.IsNullOrEmpty(notice)) advanced.Add(Label(T(notice), 14));
        left.Children.Add(Card("", advanced.ToArray()));

        var appearance = new StackPanel();
        appearance.Children.Add(Label(T("Theme")));
        var previews = new System.Windows.Controls.Primitives.UniformGrid { Rows = 1, Margin = new Thickness(-4, 7, -4, 16) };
        foreach (var palette in Themes) previews.Children.Add(ThemeButton(palette));
        appearance.Children.Add(previews);
        ApplyTheme(theme);
        var font = Setting(T("Custom font"), preferences.CustomFont, value => SavePreferences(preferences with { CustomFont = value }));
        string FontName() => font.IsChecked == true ? "Geom" : T("System font");
        var fontRow = Row(T("Custom font"), font);
        var fontHint = Label(FontName(), 13, false, true);
        ((StackPanel)fontRow.Children[1]).Children.Add(fontHint);
        font.Click += (_, _) =>
        {
            SetFont(font.IsChecked == true);
            fontHint.Text = FontName();
        };
        appearance.Children.Add(fontRow);
        var language = new ComboBox { Style = (Style)FindResource("SelectionComboBox"), MinWidth = 120,
            ItemsSource = new[] { "Español", "English" }, SelectedIndex = preferences.Language == "en" ? 1 : 0 };
        System.Windows.Automation.AutomationProperties.SetName(language, T("Language"));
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
        var languageRow = Row(T("Language"), language, T("The on-screen keyboard updates next time it opens."));
        languageRow.Margin = new Thickness(0, 14, 0, 0);
        appearance.Children.Add(languageRow);
        right.Children.Add(Card(T("Appearance"), appearance));
        right.Children.Add(UpdateCard());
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
            Tag = ThemeLabel(palette.Name)
        };
        AutomationProperties.SetName(button, ThemeLabel(palette.Name));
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
        static DockPanel Detail(string name, string value) => Row(T(name), Label(value, muted: true));

        var (grid, left, right) = SettingsColumns();
        var icon = (Viewbox)FindResource("AppMarkView");
        icon.Margin = new Thickness(0, 0, 8, 0);
        var title = Horizontal(icon, Label(ProductInfo.Name, 18.5, true));
        left.Children.Add(Card(title,
            Detail("Version", CurrentVersion),
            Detail("Platform", "Windows x64"),
            Detail("Profile format", "JSON v1")));

        var status = new List<UIElement>
        {
            Detail("Status", T(agent == null ? "Disconnected" : "Connected"))
        };
        if (agent != null)
        {
            if (agent.Agent != CurrentVersion) status.Add(Detail("Agent version", agent.Agent));
            status.Add(Detail("SDL", agent.Sdl.StartsWith("SDL ", StringComparison.Ordinal) ? agent.Sdl[4..] : agent.Sdl));
            status.Add(Detail("Execution", T(agent.Mode == "service" ? "Windows service" : "Manual startup")));
            status.Add(Detail("Access", T(agent.Apply ? "Direct editing" : "Read only")));
        }
        else status.Add(Label(T("Check the Windows service in General."), 14, muted: true));
        left.Children.Add(Card(T("Agent status"), status.ToArray()));

        var licenses = System.IO.Path.Combine(AppContext.BaseDirectory, "Licenses");
        var links = new Grid();
        links.ColumnDefinitions.Add(new ColumnDefinition());
        links.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(8) });
        links.ColumnDefinitions.Add(new ColumnDefinition());
        string repository = $"https://github.com/{InstallerRelease.Repository}";
        var license = CommandButton("PadPal license", () => OpenAboutLink($"{repository}/blob/main/LICENSE"));
        var source = CommandButton("Source code on GitHub", () => OpenAboutLink(repository));
        Grid.SetColumn(source, 2);
        links.Children.Add(license);
        links.Children.Add(source);
        right.Children.Add(Card(T("License"), Label("GNU General Public License v3.0"),
            Label(T("You may redistribute PadPal under the GNU GPL version 3. PadPal comes without warranty.")), links));

        var components = new List<UIElement>
        {
            Label(T("SDL3 · External library · zlib license")),
            Label("Geom · SIL Open Font License 1.1")
        };
        if (System.IO.Directory.Exists(licenses))
            components.Add(CommandButton("Open licenses folder", () => OpenAboutLink(licenses)));
        right.Children.Add(Card(T("Components"), components.ToArray()));
        return SettingsPage(grid);
    }

    private void OpenAboutLink(string target)
    {
        try
        {
            using var process = Process.Start(new ProcessStartInfo(target) { UseShellExecute = true });
        }
        catch (Exception ex) when (ex is System.ComponentModel.Win32Exception or InvalidOperationException)
        {
            Prompt(T("Could not open the link or folder."), target, ["Close"]);
        }
    }
}
