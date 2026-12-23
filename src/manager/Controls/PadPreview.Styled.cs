using System.Windows;
using System.Windows.Media;

namespace PadPal;

internal sealed partial class PadPreview
{
    private bool IsStyled => IsSwitch || IsXboxOne;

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
        Brush ThumbEdge, Brush Key, Brush KeyFace, Brush Shoulder)
    {
        internal static readonly PadPalette Graphite = new(
            Shell: Gradient("383C47", "22252D"),
            Socket: Gradient("565C69", "292D36"),
            SocketEdge: Gradient("858B9B", "191C24"),
            Well: Gradient("06070C", "171A22"),
            Thumb: Gradient("626877", "20232B"),
            ThumbFace: Gradient("323743", "292D38"),
            ThumbEdge: Gradient("14171E", "5A606E"),
            Key: Gradient("353943", "11141B"),
            KeyFace: Gradient("363944", "20232B"),
            Shoulder: Gradient("252C34", "10151D"));

        internal static readonly PadPalette Charcoal = new(
            Shell: Gradient("303033", "19191B"),
            Socket: Gradient("4B4B4E", "242426"),
            SocketEdge: Gradient("78787B", "151517"),
            Well: Gradient("070709", "141416"),
            Thumb: Gradient("565659", "1C1C1E"),
            ThumbFace: Gradient("2E2E31", "232325"),
            ThumbEdge: Gradient("121214", "525255"),
            Key: Gradient("323235", "101012"),
            KeyFace: Gradient("343437", "202022"),
            Shoulder: Gradient("272729", "101012"));
    }

    private sealed class StyledFace(PadControl control, bool xbox) : ControlFace
    {
        private readonly PadPalette palette = xbox ? PadPalette.Charcoal : PadPalette.Graphite;
        private bool selected, down, focused, active;

        public void Highlight(bool selection, bool pressed, bool keyboard, bool highlight)
        {
            if ((selected, down, focused, active) == (selection, pressed, keyboard, highlight)) return;
            (selected, down, focused, active) = (selection, pressed, keyboard, highlight);
            InvalidateVisual();
        }

        private void DrawDirection(DrawingContext dc, SolidColorBrush accent)
        {
            dc.DrawRectangle(Brushes.Transparent, null, new Rect(RenderSize));
            if (!active && !focused) return;
            int angle = control.Id switch { "Right" => 90, "Down" => 180, "Left" => 270, _ => 0 };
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
            const double corner = 12;
            bool rectangular = control.HalfHeight != 0;
            if (rectangular)
            {
                dc.DrawRoundedRectangle(palette.Shoulder, new Pen(CapRim, 1.6), new Rect(RenderSize), corner, corner);
            }
            else if (xbox && control.Id == "Guide")
                Disc(r - 2, down ? accent : Brushes.WhiteSmoke, new Pen(CapBlack, 3));
            else if (control.IsMovement)
            {
                Disc(r, palette.Socket, new Pen(palette.SocketEdge, 2));
                Disc(r - 5, palette.Well);
            }
            else if (control.Id is "L3" or "R3")
            {
                Disc(r, palette.Thumb, new Pen(CapBlack, 2));
                Disc(r - 8, palette.ThumbFace, new Pen(palette.ThumbEdge, 3));
            }
            else
            {
                Disc(r, palette.Key, new Pen(CapBlack, 2.3));
                Disc(r - 2, palette.KeyFace);
            }
            if (!active && !focused) return;
            var ring = new Pen(accent, selected || down ? 2.7 : 1.8);
            if (focused) ring.DashStyle = DashStyles.Dash;
            var backing = new Pen(CapBlack, ring.Thickness + 1.5);
            Brush? fill = down ? accent : null;
            if (rectangular)
            {
                dc.DrawRoundedRectangle(null, backing, new Rect(RenderSize), corner, corner);
                dc.DrawRoundedRectangle(fill, ring, new Rect(RenderSize), corner, corner);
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

    private void DrawButtonShadows(DrawingContext dc)
    {
        foreach (var (id, button) in buttons)
        {
            if (IsXboxOne && id == "Guide") continue;
            if (id is "Up" or "Down" or "Left" or "Right" or "L3" or "R3" || button.Width != button.Height) continue;
            double radius = button.Width / 2;
            var center = new Point(GetLeft(button) + radius, GetTop(button) + radius + 3);
            dc.DrawEllipse(Solid("44000000"), null, center, radius + 3, radius + 4);
            dc.DrawEllipse(CapBlack, null, center, radius + 1, radius + 1);
        }
    }
}
