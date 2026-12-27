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
    public bool Rear => Id is "L4" or "R4";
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
        new("L5","L5 · Upper left",332,60,26,14),
        new("R5","R5 · Upper right",468,60,26,14),
        new("Touchpad","Touchpad",400,147,96,55),
        new("Capture","Capture · misc1",400,217,20,13),
        // Viewed from the back, the player's right hand is on the left of the drawing.
        new("L4","L4 · Rear left",532,235,30,53),
        new("R4","R4 · Rear right",268,235,30,53)
    ];

    // The drawing defines positions, not capabilities. SDL reports stick clicks
    // independently from the two axes that make up each movement control.
    internal static PadControl[] ForDevice(GamepadInfo? pad) =>
        Controls.Where(c => pad == null
            ? c.Id is not ("L4" or "R4" or "L5" or "R5" or "Capture" or "Touchpad")
            : c.Id switch
            {
                "Capture" or "L5" or "R5" when pad.Model == PadModel.DualShock4 => false,
                "L5" or "R5" when pad.Model == PadModel.DualSense => false,
                "Touchpad" when pad.Model is not (PadModel.DualShock4 or PadModel.DualSense) => false,
                "LeftStick" => pad.MappedAxes.Contains(0) && pad.MappedAxes.Contains(1),
                "RightStick" => pad.MappedAxes.Contains(2) && pad.MappedAxes.Contains(3),
                "LT" => pad.MappedAxes.Contains(4),
                "RT" => pad.MappedAxes.Contains(5),
                _ => pad.Mapped.Contains(Array.IndexOf(AppliedProfile.StandardButtons, c.Id))
            }).ToArray();

    private readonly Dictionary<string, Button> buttons = new();
    private readonly bool rear;
    private readonly PadModel model;
    private readonly Action<PadControl> select;
    private readonly Brush edge = new SolidColorBrush(Color.FromRgb(238, 233, 226));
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
            var scale = diagram != null ? diagram.StickTravel / Math.Max(14, Math.Sqrt(x * x + y * y)) : 1;
            offset.X = atRest ? 0 : x * scale;
            offset.Y = atRest ? 0 : y * scale;
        }
        if (pressed.SetEquals(next)) return;
        pressed = next;
        Refresh?.Invoke();
    }
    private event Action? Refresh;

    public PadPreview(int section, bool rear, Action<PadControl> select, AppliedProfile profile, PadControl[] controls, PadModel model)
    {
        Width = 800;
        this.rear = rear;
        this.model = rear ? PadModel.Generic : model;
        diagram = DiagramFor(this.model);
        Height = diagram?.Height ?? 462;
        this.select = select;
        AutomationProperties.SetName(this, rear ? T("Gamepad · Rear") : T("Gamepad · Front"));
        KeyboardNavigation.SetDirectionalNavigation(this, KeyboardNavigationMode.Contained);
        var visible = controls.Where(c => c.Rear == rear)
            .Select(c => diagram?.Layout(c) ?? c).ToArray();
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
            bool movingCap = IsStyled && control.IsMovement &&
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

    // Keep the entire stroke inside the face. A second rounded clip at the same
    // edge cuts into the antialiasing when the Viewbox scales the diagram.
    private class ControlFace : Border
    {
        protected override void OnRender(DrawingContext dc)
        {
            double width = BorderThickness.Left;
            double inset = width / 2;
            var bounds = new Rect(RenderSize);
            bounds.Inflate(-inset, -inset);
            if (bounds.IsEmpty) return;
            double radius = CornerRadius.TopLeft - inset;
            dc.DrawRoundedRectangle(Background, new Pen(BorderBrush, width), bounds, radius, radius);
        }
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

    private void AddControl(PadControl c, PadAction? action, int row, PadControl binding, bool movingCap)
    {
        int r = c.Radius, h = c.HalfHeight == 0 ? r : c.HalfHeight;
        bool direction = IsStyled && c.Id is "Left" or "Right" or "Up" or "Down";
        var radius = direction ? 4 : c.HalfHeight == 0 ? r : 12;
        ControlFace face = diagram != null ? new StyledFace(c, diagram) : new ControlFace();
        face.CornerRadius = new CornerRadius(radius);
        face.BorderThickness = new Thickness(1.6);
        bool stickClick = IsStyled && c.Id is "L3" or "R3";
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
        else if ((diagram == null ? DefaultIcon(c.Id) : diagram.Icon(c.Id)) is { } icon)
            face.Child = icon;
        else if (!direction && !movingCap && !stickClick && c.Symbol != "") face.Child = new TextBlock
        {
            Text = c.Symbol ?? c.Id,
            FontSize = c.Id is "A" or "B" or "X" or "Y" ? (diagram?.LetterSize ?? 26) : 15,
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
        if (diagram?.LightKeys == true && c.Id is "Back" or "Start")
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
        var description = action?.Kind == "Keyboard" ? AppliedProfile.KeyboardLabel(action.Value) : T(action?.Value ?? "Unassigned");
        AutomationProperties.SetHelpText(button, description);
        button.Click += (_, _) => select(binding);
        buttons.Add(c.Id, button);
        Place(button, c.X - r, c.Y - h);

        var label = action == null ? null : AddCallout(c, description, button, row, binding);
        void Update()
        {
            bool active = pressed.Contains(c.Id) || binding == selected || button.IsMouseOver || label?.IsMouseOver == true;
            if (face is StyledFace cap)
            {
                bool down = pressed.Contains(c.Id);
                cap.Highlight(binding == selected, down, button.IsKeyboardFocused, active);
                if (down) button.SetResourceReference(Button.ForegroundProperty, "On");
                else button.Foreground = diagram!.Ink(c.Id);
                label?.SetResourceReference(TextBlock.ForegroundProperty, active ? "Accent" : "Ink");
                return;
            }
            face.SetResourceReference(Border.BackgroundProperty, active ? "Accent" : "Key");
            face.BorderThickness = new Thickness(pressed.Contains(c.Id) ? 4 : button.IsKeyboardFocused ? 3.5 : 1.6);
            if (pressed.Contains(c.Id)) face.BorderBrush = Brushes.White;
            else if (button.IsKeyboardFocused) face.SetResourceReference(Border.BorderBrushProperty, "Ink");
            else if (active) face.SetResourceReference(Border.BorderBrushProperty, "Accent");
            else face.BorderBrush = edge;
            if (active) button.SetResourceReference(Button.ForegroundProperty, "On");
            else button.Foreground = Brushes.FloralWhite;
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
    private Point[] Route(PadControl c) => diagram?.Route(c) ?? c.Id switch
    {
        "L5" => [new(314, 70), new(314, 81), new(301, 94), new(185, 94)],
        "R5" => [new(486, 70), new(486, 81), new(499, 94), new(632, 94)],
        "Guide" => [new(385, 123), new(348, 108), new(185, 108)],
        "Back" => [new(342, 180), new(284, 122), new(185, 122)],
        "Start" => [new(458, 180), new(528, 110), new(632, 110)],
        "Y" => [new(575, 136), new(596, 126), new(632, 126)],
        "X" => [new(532, 182), new(564, 182), new(591, 155), new(632, 155)],
        "L3" => [new(228, 199), new(184, 225)],
        "Capture" => [new(383, 217), new(326, 239), new(261, 257), new(184, 257)],
        "Up" => [new(317, 264), new(184, 277)],
        "Left" => [new(286, 295), new(184, 300)],
        "Down" => [new(317, 326), new(184, 333)],
        "Right" => [new(368, 306), new(368, 336), new(346, 358), new(184, 358)],
        "R3" => [new(489, 303), new(578, 358)],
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
        var line = new Polyline { Points = points, StrokeThickness = IsStyled ? 1.1 : 1.8, Opacity = .8 };
        double diameter = IsStyled ? 5 : 7.4;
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
        if (IsStyled)
        {
            // Separate the theme's dark leader lines from the shell in light mode.
            var halo = new Polyline { Points = points, StrokeThickness = 3, Opacity = .65 };
            halo.SetResourceReference(Shape.StrokeProperty, "Bg");
            callout.Children.Add(halo);
        }
        callout.Children.Add(line);
        callout.Children.Add(dot);
        callout.Children.Add(hitArea);
        Place(callout, 0, 0);
        callout.MouseLeftButtonDown += (_, args) => { target.Focus(); select(binding); args.Handled = true; };
        return callout;
    }

    protected override void OnRender(DrawingContext dc)
    {
        if (diagram != null)
        {
            diagram.Draw(dc);
            DrawButtonShadows(dc, diagram);
            return;
        }
        dc.DrawGeometry((Brush)FindResource("Shell"), new Pen(edge, 2), Geometry.Parse("M260 78 H540 C615 78 644 136 668 239 C693 346 687 438 632 438 C583 438 568 364 507 364 H293 C232 364 217 438 168 438 C113 438 107 346 132 239 C156 136 185 78 260 78Z"));
        dc.DrawGeometry(null, new Pen(edge, 1.5), Geometry.Parse("M298 78 C320 78 322 103 344 103 H456 C478 103 480 78 502 78"));
        if (rear) dc.DrawRoundedRectangle(null, new Pen(Brushes.Gray, 1), new Rect(348, 146, 104, 73), 8, 8);
        else if (buttons.ContainsKey("Up") || buttons.ContainsKey("Down") || buttons.ContainsKey("Left") || buttons.ContainsKey("Right"))
            dc.DrawEllipse((Brush)FindResource("Key"), new Pen(edge, 1), new Point(330, 295), 55, 55);
    }
}
