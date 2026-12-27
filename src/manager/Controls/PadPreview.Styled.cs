using System.Windows;
using System.Windows.Controls;
using System.Windows.Media;

namespace PadPal;

internal sealed partial class PadPreview
{
    private sealed record Diagram(PadPalette Palette, Func<PadControl, PadControl> Layout,
        Func<PadControl, Point[]> Route, Action<DrawingContext> Draw,
        Func<string, Brush> Ink, Func<string, System.Windows.Shapes.Path?> Icon,
        int Height = 462, int LetterSize = 26, int StickTravel = 6, bool FlatGuide = false, bool SplitDirections = false,
        Geometry? TouchSurface = null, bool LightKeys = false,
        Func<DrawingContext, PadControl, Point, bool>? DrawKey = null);

    private readonly Diagram diagram;

    private Diagram DiagramFor(PadModel kind, ResourceDictionary resources) => kind switch
    {
        PadModel.SwitchPro => new(PadPalette.Graphite, SwitchLayout, SwitchRoute, DrawSwitch,
            _ => Brushes.WhiteSmoke, SwitchIcon, LetterSize: 27),
        PadModel.Xbox360 => new(PadPalette.Ivory, Xbox360Layout, Xbox360Route, DrawXbox360,
            Xbox360Ink, Xbox360Icon, Height: 496, LetterSize: 27, DrawKey: DrawXbox360Key),
        PadModel.XboxOne or PadModel.XboxSeries => new(PadPalette.Charcoal, XboxLayout, XboxRoute, DrawXbox,
            XboxInk, XboxIcon, Height: 496, LetterSize: 27, FlatGuide: true),
        PadModel.DualShock4 => new(PadPalette.JetBlack, DualShockLayout, DualShockRoute, DrawDualShock,
            DualShockInk, PlayStationIcon, SplitDirections: true),
        PadModel.DualSense => new(PadPalette.White, DualSenseLayout, DualSenseRoute, DrawDualSense,
            DualSenseInk, id => id == "Guide" ? null : PlayStationIcon(id), Height: 488, SplitDirections: true, TouchSurface: SenseTouch, LightKeys: true),
        _ => GenericDiagram(resources)
    };

    internal static string ControlName(PadModel model, PadControl c) => model switch
    {
        PadModel.Xbox360 when c.Id == "Back" => model.Label(c.Id),
        PadModel.DualSense or PadModel.XboxSeries when c.Id == "Capture" => model.Label(c.Id),
        PadModel.DualShock4 or PadModel.DualSense => c.Id switch
        {
            "A" => "Cross button", "B" => "Circle button", "X" => "Square button", "Y" => "Triangle button",
            "LB" or "RB" or "LT" or "RT" => model.Label(c.Id) + " button",
            "Back" or "Start" or "Guide" => model.Label(c.Id),
            _ => c.Name
        },
        PadModel.SwitchPro => c.Id switch
        {
            "A" or "B" or "X" or "Y" or "LT" or "RT" or "LB" or "RB" => model.Label(c.Id) + " button",
            "Back" or "Start" or "Guide" => model.Label(c.Id),
            "Capture" => "Capture",
            _ => c.Name
        },
        _ => c.Name
    };

    private static SolidColorBrush Solid(string hex)
    {
        var brush = new SolidColorBrush((Color)ColorConverter.ConvertFromString("#" + hex));
        brush.Freeze();
        return brush;
    }

    private static LinearGradientBrush Gradient(string top, string bottom)
    {
        var brush = new LinearGradientBrush(Solid(top).Color, Solid(bottom).Color, 90);
        brush.Freeze();
        return brush;
    }

    private static readonly Brush CapRim = Gradient("D1D1D2", "91949A");
    private static readonly Brush CapBlack = Solid("06090F");

    private sealed record PadPalette(
        Brush Shell, Brush Socket, Brush SocketEdge, Brush Well, Brush Thumb, Brush ThumbFace,
        Brush ThumbEdge, Brush Key, Brush KeyFace, double WellInset = 5, bool OutlineThumb = true)
    {
        private static readonly Brush StandardShoulder = Gradient("272729", "101012");
        internal Brush Shoulder { get; init; } = StandardShoulder;

        internal static readonly PadPalette Graphite = new(
            Shell: Gradient("383C47", "22252D"),
            Socket: Gradient("494E58", "292D36"),
            SocketEdge: Gradient("707680", "191C24"),
            Well: Gradient("06070C", "171A22"),
            Thumb: Gradient("565B66", "20232B"),
            ThumbFace: Gradient("30333B", "292D38"),
            ThumbEdge: Gradient("14171E", "525661"),
            Key: Gradient("353943", "11141B"),
            KeyFace: Gradient("363944", "20232B"));

        internal static readonly PadPalette JetBlack = new(
            Shell: Gradient("393A3F", "17181B"),
            Socket: Gradient("47484E", "191A1E"),
            SocketEdge: Gradient("676870", "0F1012"),
            Well: Gradient("050506", "101113"),
            Thumb: Gradient("606166", "1A1B1E"),
            ThumbFace: Gradient("35363B", "26272B"),
            ThumbEdge: Gradient("0E0F12", "606168"),
            Key: Gradient("39393A", "0E0E0F"),
            KeyFace: Gradient("303135", "1A1B1E"),
            WellInset: 12, OutlineThumb: false);

        internal static readonly PadPalette White = JetBlack with
        {
            Shell = Gradient("F7F8FE", "B3B7C5"),
            Socket = Gradient("484B54", "18191E"),
            SocketEdge = Gradient("666974", "1D1E23"),
            Well = Gradient("05060A", "101115"),
            Thumb = Gradient("60636C", "141519"),
            ThumbFace = Gradient("33353D", "23252C"),
            Key = Gradient("FFFFFF", "939AA9"),
            KeyFace = Gradient("F7F8FE", "CFD4E1"),
            WellInset = 8
        };

        internal static readonly PadPalette Ivory = JetBlack with
        {
            Shoulder = Gradient("252628", "0D0E10"),
            Shell = Gradient("F9F7F1", "D6D3CE"),
            Socket = Gradient("FFFEFA", "B7B4AF"),
            SocketEdge = Gradient("E5E2DC", "C4C1BA"),
            Well = Gradient("292827", "141313"),
            Thumb = Gradient("858482", "444341"),
            ThumbFace = Gradient("51504F", "696866"),
            ThumbEdge = Gradient("494846", "696866"),
            WellInset = 10
        };

        internal static readonly PadPalette Charcoal = new(
            Shell: Gradient("434345", "171719"),
            Socket: Gradient("4B4B4E", "242426"),
            SocketEdge: Gradient("78787B", "151517"),
            Well: Gradient("070709", "141416"),
            Thumb: Gradient("565659", "1C1C1E"),
            ThumbFace: Gradient("2E2E31", "232325"),
            ThumbEdge: Gradient("121214", "525255"),
            Key: Gradient("323235", "101012"),
            KeyFace: Gradient("343437", "202022"));
    }

    private sealed class StyledFace(PadControl control, Diagram style) : Border
    {
        private readonly PadPalette palette = style.Palette;
        private bool selected, down, focused, active;

        public void Highlight(bool selection, bool pressed, bool keyboard, bool highlight)
        {
            if ((selected, down, focused, active) == (selection, pressed, keyboard, highlight)) return;
            (selected, down, focused, active) = (selection, pressed, keyboard, highlight);
            InvalidateVisual();
        }

        private void DrawDirection(DrawingContext dc, SolidColorBrush accent)
        {
            int angle = control.Id switch { "Right" => 90, "Down" => 180, "Left" => 270, _ => 0 };
            if (style.SplitDirections)
            {
                DrawSplitDirection(dc, angle, accent, down, active, focused, (Brush)FindResource("On"), style);
                return;
            }
            dc.DrawRectangle(Brushes.Transparent, null, new Rect(RenderSize));
            if (!active && !focused) return;
            dc.PushTransform(new RotateTransform(angle, 14, 14));
            // Stop at the inner corner so adjacent highlights never overlap.
            var color = accent.Color;
            var fade = new LinearGradientBrush(color, Color.FromArgb(0, color.R, color.G, color.B), 90);
            fade.GradientStops.Add(new GradientStop(color, down ? .38 : .18));
            const string arm = "M1 27 V6 Q1 2 5 2 H23 Q27 2 27 6 V27";
            dc.PushOpacity(down ? 1 : selected ? .8 : .5);
            dc.DrawGeometry(fade, null, Geometry.Parse(arm + "Z"));
            dc.Pop();
            if (!down || focused)
                dc.DrawGeometry(null, new Pen(fade, focused ? 4 : 2.5), Geometry.Parse(arm));
            if (down)
                dc.DrawGeometry(null, new Pen((Brush)FindResource("On"), 2.5), Geometry.Parse("M8 14 L14 8 20 14"));
            dc.Pop();
        }

        protected override void OnRender(DrawingContext dc)
        {
            var accent = (SolidColorBrush)FindResource("Accent");
            if (control.Id is "Left" or "Right" or "Up" or "Down")
            {
                DrawDirection(dc, accent);
                return;
            }
            double r = control.Radius;
            var center = new Point(r, ActualHeight / 2);
            void Disc(double radius, Brush fill, Pen? pen = null) =>
                dc.DrawEllipse(fill, pen, center, radius, radius);
            double corner = Math.Min(12, Math.Min(ActualWidth, ActualHeight) / 2);
            bool rectangular = control.HalfHeight != 0;
            if (style.DrawKey?.Invoke(dc, control, center) == true)
            {
                DrawHighlight(dc, accent, center, corner);
                return;
            }
            if (control.Id == "Touchpad" && style.TouchSurface is { } surface)
                dc.DrawGeometry(Brushes.Transparent, null, surface);
            else if (control.Id == "Touchpad")
                dc.DrawRectangle(Brushes.Transparent, null, new Rect(RenderSize));
            else if (style.LightKeys && control.Id == "Guide")
            {
                // Keep the full hit area even in the spaces between the logo strokes.
                dc.DrawRectangle(Brushes.Transparent, null, new Rect(RenderSize));
                DrawSenseGuide(dc, center, accent, active, down, focused);
                return;
            }
            else if (style.LightKeys && control.Id is "Back" or "Start" or "Capture")
                DrawSenseKey(dc, control.Id, new Rect(RenderSize));
            else if (style.Palette == PadPalette.Charcoal && control.Id == "Capture")
                DrawShareKey(dc, new Rect(RenderSize));
            else if (rectangular && control.Id is "Back" or "Start")
                dc.DrawRoundedRectangle(Gradient("48494E", "202125"), new Pen(CapBlack, 1.5), new Rect(RenderSize), corner, corner);
            else if (rectangular)
            {
                dc.DrawRoundedRectangle(palette.Shoulder, new Pen(CapRim, 1.6), new Rect(RenderSize), corner, corner);
            }
            else if (style.FlatGuide && control.Id == "Guide")
                Disc(r - 2, down ? accent : Brushes.WhiteSmoke, new Pen(CapBlack, 3));
            else if (control.IsMovement)
            {
                Disc(r, palette.Socket, new Pen(palette.SocketEdge, 2));
                Disc(r - palette.WellInset, palette.Well);
            }
            else if (control.Id is "L3" or "R3")
            {
                Disc(r, palette.Thumb, palette.OutlineThumb ? new Pen(CapBlack, 2) : null);
                Disc(r - 8, palette.ThumbFace, new Pen(palette.ThumbEdge, 3));
            }
            else
            {
                Disc(r, palette.Key, style.LightKeys ? new Pen(Solid("686D7B"), 1.6) : new Pen(CapBlack, 2.3));
                Disc(r - 2, palette.KeyFace);
            }
            DrawHighlight(dc, accent, center, corner);
        }

        private void DrawHighlight(DrawingContext dc, SolidColorBrush accent, Point center, double corner)
        {
            if (!active && !focused) return;
            double r = control.Radius;
            bool rectangular = control.HalfHeight != 0;
            var ring = new Pen(accent, selected || down ? 2.7 : 1.8);
            if (focused) ring.DashStyle = DashStyles.Dash;
            var backing = new Pen(CapBlack, ring.Thickness + 1.5);
            Brush? fill = down ? accent : null;
            if (down && control.Id == "Touchpad")
                fill = new SolidColorBrush(accent.Color) { Opacity = .26 };
            if (control.Id == "Touchpad" && style.TouchSurface is { } touch)
            {
                dc.DrawGeometry(null, backing, touch);
                dc.DrawGeometry(fill, ring, touch);
            }
            else if (rectangular)
            {
                dc.DrawRoundedRectangle(null, backing, new Rect(RenderSize), corner, corner);
                dc.DrawRoundedRectangle(fill, ring, new Rect(RenderSize), corner, corner);
            }
            else if ((style.LightKeys || palette == PadPalette.Ivory) && control.Id is "A" or "B" or "X" or "Y")
            {
                // Meet the cap directly and keep the contrast stroke on the outside only.
                double radius = r + ring.Thickness / 2;
                dc.DrawEllipse(fill, ring, center, radius, radius);
                double edge = r + ring.Thickness + .5;
                dc.DrawEllipse(null, new Pen(CapBlack, 1), center, edge, edge);
            }
            else
            {
                // Keep the click highlight inside the moving cap so the outer ring stays clickable.
                double radius = control.Id is "L3" or "R3" ? r - ring.Thickness / 2 : r + 3;
                dc.DrawEllipse(null, backing, center, radius, radius);
                dc.DrawEllipse(fill, ring, center, radius, radius);
            }
        }
    }

    private void DrawButtonShadows(DrawingContext dc, Diagram style)
    {
        foreach (var (id, button) in buttons)
        {
            if ((style.FlatGuide || style.LightKeys) && id == "Guide") continue;
            if (id is "Up" or "Down" or "Left" or "Right" or "L3" or "R3" || button.Width != button.Height) continue;
            double radius = button.Width / 2;
            var center = new Point(GetLeft(button) + radius, GetTop(button) + radius + 3);
            if (style.Palette == PadPalette.Ivory || style.LightKeys && id is "A" or "B" or "X" or "Y")
            {
                dc.DrawEllipse(Solid("26000000"), null, center, radius + 1, radius + 1);
                continue;
            }
            dc.DrawEllipse(Solid("44000000"), null, center, radius + 3, radius + 4);
            dc.DrawEllipse(CapBlack, null, center, radius + 1, radius + 1);
        }
    }
}
