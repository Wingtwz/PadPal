using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Media;
using System.Windows.Shapes;

namespace PadPal;


internal record PadControl(string Id, string Name, int X, int Y, int Radius, int HalfHeight = 0, string? Symbol = null)
{
    public bool IsMovement => Id is "LeftStick" or "RightStick";
    public bool Additional => Radius == 0;
}

internal sealed partial class PadPreview : Canvas
{
    // Same viewBox as controller.js. Draw movement rings before the centre buttons.
    internal static readonly PadControl[] Controls =
    [
        new("LT","LT button",245,28,40,16), new("RT","RT button",555,28,40,16),
        new("LB","LB button",250,69,46,16), new("RB","RB button",550,69,46,16),
        new("Guide","Guide",400,130,18),
        new("Back","View",358,186,19,14), new("Start","Start",442,186,19,14,"☰"),
        new("LeftStick","Left stick · movement",242,191,53),
        new("L3","Left stick · click",242,191,19),
        new("RightStick","Right stick · movement",475,295,53),
        new("R3","Right stick · click",475,295,19),
        new("Y","Y button",555,146,25), new("X","X button",511,190,25),
        new("B","B button",599,190,25), new("A","A button",555,234,25),
        new("Up","Up",330,264,16,0,"↑"), new("Left","Left",299,295,16,0,"←"),
        new("Right","Right",361,295,16,0,"→"), new("Down","Down",330,326,16,0,"↓"),
        new("Touchpad","Touchpad",400,147,96,55),
        new("Capture","Capture · misc1",400,217,20,13)
    ];

    // The drawing defines positions, not capabilities. SDL reports stick clicks
    // independently from the two axes that make up each movement control.
    internal static PadControl[] ForDevice(GamepadInfo? pad) =>
        Controls.Where(c => pad == null
            ? c.Id is not ("Capture" or "Touchpad")
            : c.Id switch
            {
                "Capture" when pad.Model == PadModel.DualShock4 => false,
                "Touchpad" when pad.Model is not (PadModel.DualShock4 or PadModel.DualSense) => false,
                "LeftStick" => pad.MappedAxes.Contains(0) && pad.MappedAxes.Contains(1),
                "RightStick" => pad.MappedAxes.Contains(2) && pad.MappedAxes.Contains(3),
                "LT" => pad.MappedAxes.Contains(4),
                "RT" => pad.MappedAxes.Contains(5),
                _ => pad.Mapped.Contains(Array.IndexOf(AppliedProfile.StandardButtons, c.Id))
            }).ToArray();

    private readonly Dictionary<string, Button> buttons = new();
    private readonly PadModel model;
    private readonly Action<PadControl> select;
    private PadControl? selected;
    private HashSet<string> pressed = [];
    private readonly Dictionary<string, TranslateTransform> thumbs = new();
    internal void ShowPressed(HashSet<string> next, short[] axes)
    {
        foreach (var (id, offset) in thumbs)
        {
            int i = id == "LeftStick" ? 0 : 2;
            var x = axes.ElementAtOrDefault(i) * 14d / 32768;
            var y = axes.ElementAtOrDefault(i + 1) * 14d / 32768;
            // Keep the resting indicator centered despite small sensor fluctuations.
            var atRest = x * x + y * y <= 1;
            var scale = diagram.StickTravel / Math.Max(14, Math.Sqrt(x * x + y * y));
            offset.X = atRest ? 0 : x * scale;
            offset.Y = atRest ? 0 : y * scale;
        }
        if (pressed.SetEquals(next)) return;
        pressed = next;
        Refresh?.Invoke();
    }
    private event Action? Refresh;

    public PadPreview(int section, Action<PadControl> select, AppliedProfile profile, PadControl[] controls,
        PadModel model, ResourceDictionary resources)
    {
        Width = 800;
        this.model = model;
        diagram = DiagramFor(model, resources);
        Height = diagram.Height;
        this.select = select;
        AutomationProperties.SetName(this, T("Gamepad"));
        KeyboardNavigation.SetDirectionalNavigation(this, KeyboardNavigationMode.Contained);
        var visible = controls.Select(diagram.Layout).ToArray();
        PadAction? ActionFor(PadControl c) => profile.Actions.GetValueOrDefault((section, c.Id));
        var rows = new Dictionary<PadControl, int>();
        foreach (var side in visible.Where(c => ActionFor(c) != null).GroupBy(c => c.X <= 400))
        {
            var ordered = side.OrderBy(c => Route(c)[^1].Y).ToArray();
            int spacing = ordered.Length > 11 ? 36 : 39;
            int previous = -15;
            for (int i = 0; i < ordered.Length; i++)
            {
                var c = ordered[i];
                int preferred = (int)Route(c)[^1].Y;
                int last = (int)Height - 36 - (ordered.Length - i - 1) * spacing;
                previous = Math.Min(last, Math.Max(preferred, previous + spacing));
                rows.Add(c, previous);
            }
        }
        foreach (var control in visible)
        {
            bool movingCap = control.IsMovement &&
                visible.Any(c => c.Id == (control.Id == "LeftStick" ? "L3" : "R3"));
            AddControl(control, ActionFor(control), rows.GetValueOrDefault(control),
                controls.First(c => c.Id == control.Id), movingCap);
        }
    }

    public void Highlight(PadControl? control)
    {
        selected = control;
        Refresh?.Invoke();
    }

    public void FocusControl(PadControl control) => buttons[control.Id].Focus();

    private void Place(FrameworkElement element, double x, double y)
    {
        SetLeft(element, x);
        SetTop(element, y);
        Children.Add(element);
    }

    private static Path Icon(string data, double width = 20, double height = 18, double stroke = 1.7) => new()
    {
        Data = Geometry.Parse(data), StrokeThickness = stroke, StrokeLineJoin = PenLineJoin.Round,
        StrokeStartLineCap = PenLineCap.Round, StrokeEndLineCap = PenLineCap.Round,
        Width = width, Height = height, HorizontalAlignment = HorizontalAlignment.Center,
        VerticalAlignment = VerticalAlignment.Center
    };

    private static Path? DefaultIcon(string id) => id switch
    {
        "Back" => Icon("M5 12 H1 V2 H14 V5 M6 6 H19 V16 H6 Z"),
        "Guide" => Icon("M1 8 L10 1 L19 8 M3.5 6.5 V17 H8 V11 H12 V17 H16.5 V6.5"),
        "Capture" => Icon("M2 9 V15 Q2 17 4 17 H16 Q18 17 18 15 V9 M10 12 V1 M6 5 L10 1 L14 5"),
        _ => null
    };

    private static Path? SwitchIcon(string id) => id switch
    {
        "Back" => Icon("M2 9 H18"),
        "Start" => Icon("M2 9 H18 M10 1 V17"),
        "Capture" => Icon("M3 2 H17 V16 H3 Z"),
        _ => DefaultIcon(id)
    };

    private static Path? XboxIcon(string id) => id switch
    {
        "Guide" => XboxLogo(),
        "Capture" => Icon("M1 6 V10 H15 V6 M8 7 V1 M5 4 L8 1 11 4", 16, 11, 1.45),
        "Start" => Icon("M2 4 H18 M2 9 H18 M2 14 H18"),
        _ => DefaultIcon(id)
    };

    internal static string ActionLabel(PadAction? action) =>
        action?.Kind == "Keyboard" ? AppliedProfile.KeyboardLabel(action.Value) : T(action?.Value ?? "Unassigned");

    private void AddControl(PadControl c, PadAction? action, int row, PadControl binding, bool movingCap)
    {
        int r = c.Radius, h = c.HalfHeight == 0 ? r : c.HalfHeight;
        bool direction = c.Id is "Left" or "Right" or "Up" or "Down";
        var radius = direction ? 4 : c.HalfHeight == 0 ? r : 12;
        var face = new StyledFace(c, diagram);
        face.CornerRadius = new CornerRadius(radius);
        face.BorderThickness = new Thickness(1.6);
        bool stickClick = c.Id is "L3" or "R3";
        if (c.IsMovement && !movingCap)
        {
            face.Child = new Ellipse
            {
                RenderTransform = thumbs[c.Id] = new TranslateTransform(),
                Width = 70,
                Height = 70,
                StrokeThickness = 3,
                Fill = new SolidColorBrush(Color.FromArgb(28, 255, 255, 255)),
                Stroke = new SolidColorBrush(Color.FromArgb(112, 255, 255, 255))
            };
        }
        else if (diagram.Icon(c.Id) is { } icon)
            face.Child = icon;
        else if (!direction && !movingCap && !stickClick && c.Symbol != "") face.Child = new TextBlock
        {
            Text = c.Symbol ?? c.Id,
            FontSize = c.Id is "A" or "B" or "X" or "Y" ? diagram.LetterSize : 15,
            FontWeight = FontWeights.SemiBold,
            VerticalAlignment = VerticalAlignment.Center,
            HorizontalAlignment = HorizontalAlignment.Center
        };

        var button = new Button
        {
            Content = face,
            Width = 2 * r,
            Height = 2 * h,
            ToolTip = T(c.Name),
            UseLayoutRounding = false
        };
        if (stickClick)
            button.RenderTransform = thumbs[c.Id == "L3" ? "LeftStick" : "RightStick"] = new TranslateTransform();
        if (diagram.LightKeys && c.Id is "Back" or "Start")
        {
            button.RenderTransformOrigin = new Point(.5, .5);
            button.RenderTransform = new RotateTransform(c.Id == "Back" ? -11 : 11);
        }
        if (face.Child is Path glyph)
            glyph.SetBinding(glyph.StrokeThickness == 0 ? Shape.FillProperty : Shape.StrokeProperty,
                new System.Windows.Data.Binding("Foreground") { Source = button });
        button.SetResourceReference(StyleProperty, "PadButton");
        AutomationProperties.SetName(button, T(c.Name));
        AutomationProperties.SetAutomationId(button, "Pad." + c.Id);
        var description = ActionLabel(action);
        AutomationProperties.SetHelpText(button, description);
        button.Click += (_, _) => select(binding);
        buttons.Add(c.Id, button);
        Place(button, c.X - r, c.Y - h);

        var label = action == null ? null : AddCallout(c, description, button, row, binding);
        void Update()
        {
            bool active = pressed.Contains(c.Id) || binding == selected || button.IsMouseOver || label?.IsMouseOver == true;
            bool down = pressed.Contains(c.Id);
            face.Highlight(binding == selected, down, button.IsKeyboardFocused, active);
            if (down) button.SetResourceReference(Button.ForegroundProperty, "On");
            else button.Foreground = diagram.Ink(c.Id);
            label?.SetResourceReference(TextBlock.ForegroundProperty, active ? "Accent" : "Ink");
        }
        Refresh += Update;
        button.MouseEnter += (_, _) => Update();
        button.MouseLeave += (_, _) => Update();
        button.IsKeyboardFocusedChanged += (_, _) => Update();
        if (label != null)
        {
            label.MouseEnter += (_, _) => Update();
            label.MouseLeave += (_, _) => Update();
        }
        Update();
    }

    // Exit the button cluster before fanning out to the dynamic label rows.
    private Point[] Route(PadControl c) => diagram.Route(c);

    private static Point[] GenericRoute(PadControl c) => c.Id switch
    {
        "Guide" => [new(385, 123), new(348, 108), new(185, 108)],
        "Back" => [new(342, 180), new(274, 112), new(185, 112)],
        "Start" => [new(458, 180), new(528, 110), new(632, 110)],
        "Y" => [new(575, 136), new(596, 126), new(632, 126)],
        "X" => [new(531, 181), new(548, 169), new(572, 169), new(593, 154), new(632, 154)],
        "L3" => [new(219, 201), new(184, 222)],
        "Capture" => [new(384, 221), new(326, 236), new(184, 236)],
        "Up" => [new(314, 254), new(184, 254)],
        "Left" => [new(286, 282), new(184, 282)],
        "Down" => [new(314, 310), new(184, 310)],
        "Right" => [new(353, 293), new(353, 329), new(332, 350), new(184, 350)],
        "R3" => [new(501, 299), new(578, 358)],
        _ => [new(c.X + (c.X <= 400 ? -1 : 1) * (c.Radius - 3), c.Y)]
    };

    private Canvas AddCallout(PadControl c, string value, Button target, int row, PadControl binding)
    {
        bool left = c.X <= 400;
        double end = left ? 123 : 677;
        var callout = new Canvas
        {
            Width = 800,
            Height = this.Height,
            Cursor = Cursors.Hand,
            ToolTip = T(c.Name) + " · " + value
        };
        var label = new TextBlock
        {
            Text = value,
            Width = 116,
            VerticalAlignment = VerticalAlignment.Center,
            TextAlignment = left ? TextAlignment.Right : TextAlignment.Left,
            FontSize = value.Length > 9 ? 13 : 17,
            FontWeight = FontWeights.SemiBold,
            TextTrimming = TextTrimming.CharacterEllipsis
        };
        var hitArea = new Border
        {
            Width = 116,
            Height = 36,
            Background = Brushes.Transparent,
            Child = label
        };
        SetLeft(hitArea, left ? 0 : end + 7);
        SetTop(hitArea, row - 18);
        var points = new PointCollection(Route(c));
        points.Add(new(left ? 136 : 664, row));
        points.Add(new(end, row));
        var line = new Polyline { Points = points, StrokeThickness = 1.1, Opacity = .8 };
        const double diameter = 5;
        var dot = new Ellipse { Width = diameter, Height = diameter };
        SetLeft(dot, points[0].X - diameter / 2);
        SetTop(dot, points[0].Y - diameter / 2);
        if (target.RenderTransform is TranslateTransform motion)
        {
            var origin = points[0];
            dot.RenderTransform = motion;
            motion.Changed += (_, _) => points[0] = motion.Transform(origin);
        }
        line.SetBinding(Shape.StrokeProperty, new System.Windows.Data.Binding("Foreground") { Source = label });
        dot.SetBinding(Shape.FillProperty, new System.Windows.Data.Binding("Foreground") { Source = label });
        callout.Children.Add(new Polyline { Points = points, StrokeThickness = 12, Stroke = Brushes.Transparent });
        // Separate the theme's dark leader lines from the shell in light mode.
        var halo = new Polyline { Points = points, StrokeThickness = 3, Opacity = .65 };
        halo.SetResourceReference(Shape.StrokeProperty, "Bg");
        callout.Children.Add(halo);
        callout.Children.Add(line);
        callout.Children.Add(dot);
        callout.Children.Add(hitArea);
        Place(callout, 0, 0);
        callout.MouseLeftButtonDown += (_, args) => { target.Focus(); select(binding); args.Handled = true; };
        return callout;
    }

    protected override void OnRender(DrawingContext dc)
    {
        diagram.Draw(dc);
        DrawButtonShadows(dc, diagram);
    }
}
