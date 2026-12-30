using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Media;
using System.Windows.Shapes;

namespace PadPal;


internal record PadControl(string Id, int X, int Y, int Radius, int HalfHeight = 0, string? Symbol = null)
{
    public bool IsMovement => Id is "LeftStick" or "RightStick";
    public bool Additional => Radius == 0;
}

internal sealed partial class PadPreview : Canvas
{
    // Same viewBox as controller.js. Draw movement rings before the centre buttons.
    internal static readonly PadControl[] Controls =
    [
        new("LT",245,28,40,16), new("RT",555,28,40,16),
        new("LB",250,69,46,16), new("RB",550,69,46,16),
        new("Guide",400,130,18),
        new("Back",358,186,19,14), new("Start",442,186,19,14,"☰"),
        new("LeftStick",242,191,53),
        new("L3",242,191,19),
        new("RightStick",475,295,53),
        new("R3",475,295,19),
        new("Y",555,146,25), new("X",511,190,25),
        new("B",599,190,25), new("A",555,234,25),
        new("Up",330,264,16,0,"↑"), new("Left",299,295,16,0,"←"),
        new("Right",361,295,16,0,"→"), new("Down",330,326,16,0,"↓"),
        new("Touchpad",400,147,96,55),
        new("Capture",400,217,20,13)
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
        diagram = DiagramFor(model, resources, id =>
            profile.Actions.ContainsKey((section, id)) && controls.Any(c => c.Id == id));
        Height = diagram.Height;
        this.select = select;
        AutomationProperties.SetName(this, T("Gamepad"));
        KeyboardNavigation.SetDirectionalNavigation(this, KeyboardNavigationMode.Contained);
        var visible = controls.Select(diagram.Layout).ToArray();
        PadAction? ActionFor(PadControl c) => profile.Actions.GetValueOrDefault((section, c.Id));
        var rows = new Dictionary<PadControl, int>();
        foreach (var side in visible.Where(c => ActionFor(c) != null).GroupBy(c => c.X <= 400))
        {
            var ordered = side.Select(c => (Control: c, Path: diagram.Route(c)))
                .OrderBy(item => item.Path[^1].Y).ToArray();
            // Adjacent label hit areas can differ in height.
            int GapAbove(int i) => i == 0 ? CalloutHeight(ordered[0].Control) :
                (CalloutHeight(ordered[i - 1].Control) + CalloutHeight(ordered[i].Control) + 1) / 2;
            int spacing = diagram.RowSpacing ?? (ordered.Length > 11 ? 36 : 39);
            // Reserve room above straight connectors so bent routes can fan upward.
            var limits = new int[ordered.Length];
            int limit = (int)Height - 36;
            for (int i = ordered.Length - 1; i >= 0; i--)
            {
                var (control, path) = ordered[i];
                // Keep the shoulder rows aligned even when the face buttons need more room.
                if (control.Id is "LT" or "RT" or "LB" or "RB")
                    limit = control.Y;
                // Some bent routes also need space reserved above lower buttons.
                else if (diagram.ReserveRouteHeight?.Invoke(control) == true)
                    limit = Math.Min(limit, (int)path[^1].Y);
                else if (path.Length == 1)
                    limit = Math.Min(limit, (int)path[0].Y);
                limits[i] = limit;
                limit -= GapAbove(i);
            }
            int previous = -CalloutHeight(ordered[0].Control) / 2;
            for (int i = 0; i < ordered.Length; i++)
            {
                var (control, path) = ordered[i];
                int preferred = Math.Max((int)path[^1].Y, previous + spacing);
                previous = Math.Max(previous + GapAbove(i), Math.Min(preferred, limits[i]));
                rows.Add(control, previous);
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
            Text = c.Symbol ?? model.Label(c.Id),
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
            ToolTip = model.ControlName(c.Id),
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
        AutomationProperties.SetName(button, model.ControlName(c.Id));
        AutomationProperties.SetAutomationId(button, "Pad." + c.Id);
        var description = ActionLabel(action);
        AutomationProperties.SetHelpText(button, description);
        button.Click += (_, _) => select(binding);
        buttons.Add(c.Id, button);
        Place(button, c.X - r, c.Y - h);

        var label = action == null ? null : AddCallout(c, description, button, row, binding);
        void Update()
        {
            bool down = !c.IsMovement && pressed.Contains(c.Id);
            bool active = down || binding == selected || button.IsMouseOver || label?.IsMouseOver == true;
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
    private int CalloutHeight(PadControl c) => diagram.LabelHeight?.Invoke(c) ?? DefaultLabelHeight;

    private Canvas AddCallout(PadControl c, string value, Button target, int row, PadControl binding)
    {
        bool left = c.X <= 400;
        double end = left ? 123 : 677;
        var callout = new Canvas
        {
            Width = 800,
            Height = this.Height,
            Cursor = Cursors.Hand,
            ToolTip = model.ControlName(c.Id) + " · " + value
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
            Height = CalloutHeight(c),
            Background = Brushes.Transparent,
            Child = label
        };
        SetLeft(hitArea, left ? 0 : end + 7);
        SetTop(hitArea, row - hitArea.Height / 2d);
        var points = new PointCollection(diagram.Route(c));
        if (diagram.AlignToRow?.Invoke(c, points[0], row) is Point bendPoint)
            points = [points[0], bendPoint];
        else if (c.Id == "L3")
        {
            // Extend the initial slope when nearby labels push the stick click down.
            var origin = points[0];
            var bend = points[1];
            double slope = (bend.X - origin.X) / (bend.Y - origin.Y);
            double x = bend.X + Math.Max(0, row - bend.Y) * slope;
            points[1] = new(Math.Max(136, x), row);
        }
        else if (c.Id is "X" or "Y")
        {
            // End the diagonal at the actual label height. Keep X clear of B
            // when a crowded layout pushes its label below the button cluster.
            if (c.Id == "Y" && points.Count > 2)
                points.RemoveAt(1);
            if (points.Count > 3 && points[^2].Y == points[^1].Y && row <= points[^1].Y)
                points.RemoveAt(points.Count - 1);
            if (c.Id == "X" && row > points[^1].Y)
                points.Add(new(664, row));
            else
                points[^1] = new(points[^1].X, row);
        }
        else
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
