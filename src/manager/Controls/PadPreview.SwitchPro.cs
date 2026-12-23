using System.Windows;
using System.Windows.Media;

namespace PadPal;

internal sealed partial class PadPreview
{
    private bool IsSwitch => model == PadModel.SwitchPro;

    internal static string ControlName(PadModel model, PadControl c) => model != PadModel.SwitchPro ? c.Name : c.Id switch
    {
        "A" or "B" or "X" or "Y" or "LT" or "RT" or "LB" or "RB" => model.Label(c.Id) + " button",
        "Back" or "Start" or "Guide" => model.Label(c.Id),
        "Capture" => "Capture",
        _ => c.Name
    };

    private PadControl SwitchLayout(PadControl c)
    {
        var control = c with { Name = ControlName(model, c), Symbol = model.Label(c.Id) };
        return c.Id switch
        {
            "LT" or "RT" => control with { Y = 19, HalfHeight = 13 },
            "LB" or "RB" => control with { Y = 54, HalfHeight = 13 },
            "Back" => control with { X = 328, Y = 136, Radius = 15, HalfHeight = 0 },
            "Start" => control with { X = 477, Y = 136, Radius = 15, HalfHeight = 0 },
            "Capture" => control with { X = 359, Y = 183, Radius = 16, HalfHeight = 0 },
            "Guide" => control with { X = 445, Y = 183, Radius = 16 },
            "LeftStick" or "L3" => control with { X = 248, Y = 178, Radius = c.IsMovement ? 46 : 33 },
            "RightStick" or "R3" => control with { X = 472, Y = 259, Radius = c.IsMovement ? 46 : 33 },
            "Y" => control with { X = 550, Y = 141, Radius = 21 },
            "X" => control with { X = 511, Y = 179, Radius = 21 },
            "B" => control with { X = 590, Y = 179, Radius = 21 },
            "A" => control with { X = 551, Y = 221, Radius = 21 },
            "Up" => control with { X = 317, Y = 226, Radius = 14 },
            "Down" => control with { X = 317, Y = 284, Radius = 14 },
            "Left" => control with { X = 288, Y = 255, Radius = 14 },
            "Right" => control with { X = 346, Y = 255, Radius = 14 },
            _ => control
        };
    }

    private static Point[] SwitchRoute(PadControl c) => c.Id switch
    {
        "Back" => [new(314,132), new(276,112), new(184,112)],
        "Start" => [new(488,131), new(521,109), new(632,109)],
        "Guide" => [new(459,180), new(518,121), new(632,121)],
        "Y" => [new(569,133), new(596,126), new(632,126)],
        "X" => [new(531,174), new(559,174), new(588,146), new(632,146)],
        "L3" => [new(220,195), new(184,224)],
        "Capture" => [new(345,190), new(301,217), new(271,232), new(184,232)],
        "Up" => [new(307,226), new(184,248)],
        "Left" => [new(276,255), new(184,278)],
        "Down" => [new(307,284), new(184,292)],
        "Right" => [new(346,265), new(346,293), new(328,309), new(184,309)],
        "R3" => [new(500,276), new(578,338)],
        _ => [new(c.X + (c.X <= 400 ? -1 : 1) * (c.Radius - 2), c.Y)]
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

    private static readonly Brush SwitchRim = Gradient("D1D1D2", "91949A");
    private static readonly Brush SwitchBlack = Solid("06090F");

    private sealed class SwitchFace(PadControl control) : System.Windows.Controls.Border
    {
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
                dc.DrawRoundedRectangle(Gradient("252C34", "10151D"), new Pen(SwitchRim, 1.6), new Rect(RenderSize), corner, corner);
            }
            else if (control.IsMovement)
            {
                Disc(r, Gradient("565C69", "292D36"), new Pen(Gradient("858B9B", "191C24"), 2));
                Disc(r - 5, Gradient("06070C", "171A22"));
            }
            else if (control.Id is "L3" or "R3")
            {
                Disc(r, Gradient("626877", "20232B"), new Pen(SwitchBlack, 2));
                Disc(r - 8, Gradient("323743", "292D38"), new Pen(Gradient("14171E", "5A606E"), 3));
            }
            else
            {
                Disc(r, Gradient("353943", "11141B"), new Pen(SwitchBlack, 2.3));
                Disc(r - 2, Gradient("363944", "20232B"));
            }
            if (!active && !focused) return;
            var ring = new Pen(accent, selected || down ? 4.5 : 1.8);
            if (focused) ring.DashStyle = DashStyles.Dash;
            var backing = new Pen(SwitchBlack, ring.Thickness + 2.5);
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

    private void DrawSwitch(DrawingContext dc)
    {
        // Reference coordinates of the 662-pixel Switch Pro illustration.
        dc.PushTransform(new MatrixTransform(.89, 0, 0, .89, 98, 62));
        var shell = Gradient("383C47", "22252D");
        var outline = new Pen(Gradient("A8ADBA", "363A44"), 1.4);
        void Draw(string path, Brush? fill, Pen? pen = null) => dc.DrawGeometry(fill, pen, Geometry.Parse(path));
        Draw("M114 55 Q128 19 209 14 Q221 12 235 24 Q151 26 114 55Z " +
             "M444 24 Q458 12 470 14 Q551 19 565 55 Q528 26 444 24Z", Gradient("828998", "323642"), outline);
        var body = Geometry.Parse("M102 71 C146 28 216 27 339 27 C462 27 532 28 576 71 " +
            "C605 110 637 258 637 323 C637 379 620 407 586 408 C563 408 552 389 511 316 " +
            "Q497 294 467 294 H211 Q181 294 167 316 C126 389 115 408 92 408 " +
            "C58 407 41 379 41 323 C41 258 73 110 102 71Z");
        dc.DrawGeometry(shell, null, body);
        dc.PushClip(body);
        Draw("M70 154 Q104 228 167 316 L114 422 H20 V154Z M608 154 Q574 228 511 316 L564 422 H658 V154Z",
            Gradient("565B67", "474C58"));
        Draw("M70 154 Q104 228 167 316 M608 154 Q574 228 511 316", null, new Pen(Solid("666B78"), 2));
        Draw("M40 339 Q62 425 129 344 L157 303 Q177 281 211 281 H467 Q501 281 521 303 " +
             "L549 344 Q616 425 638 339 V422 H40Z", Gradient("7710141C", "4110141C"));
        Draw("M40 356 C35 275 70 127 101 76 C150 38 216 35 339 35 C462 35 528 38 577 76 " +
             "C608 127 643 275 638 356 L652 350 V8 H26 V350Z", Gradient("868C9B", "505562"));
        dc.Pop();
        dc.DrawGeometry(null, outline, body);
        Draw("M338 52 H331 Q323 52 323 60 V79 Q323 87 331 87 H338Z", null, new Pen(Brushes.WhiteSmoke, 3.5));
        dc.DrawEllipse(Brushes.WhiteSmoke, null, new Point(331, 62), 3.5, 3.5);
        Draw("M344 50 H351 Q362 50 362 61 V78 Q362 89 351 89 H344Z", Brushes.WhiteSmoke);
        dc.DrawEllipse(shell, null, new Point(354, 72), 4, 4);
        if (buttons.Keys.Any(id => id is "Up" or "Down" or "Left" or "Right"))
        {
            var cross = Geometry.Parse("M236 169 H256 Q262 169 262 175 V197 Q262 201 266 201 H288 Q294 201 294 207 " +
                "V227 Q294 233 288 233 H266 Q262 233 262 237 V259 Q262 265 256 265 H236 Q230 265 230 259 V237 " +
                "Q230 233 226 233 H204 Q198 233 198 227 V207 Q198 201 204 201 H226 Q230 201 230 197 V175 Q230 169 236 169Z");
            dc.PushTransform(new TranslateTransform(0, 4));
            dc.DrawGeometry(SwitchBlack, new Pen(Solid("6606090F"), 10), cross);
            dc.Pop();
            dc.DrawGeometry(SwitchBlack, new Pen(SwitchBlack, 9), cross);
            dc.DrawGeometry(Gradient("9298A6", "181B23"), null, cross);
            dc.PushTransform(new TranslateTransform(0, 2));
            dc.PushTransform(new ScaleTransform(.97, .97, 246, 217));
            dc.DrawGeometry(Gradient("383B46", "454954"), new Pen(Gradient("535865", "151820"), 2), cross);
            dc.Pop();
            dc.Pop();
        }
        dc.Pop();
        foreach (var (id, button) in buttons)
        {
            if (id is "Up" or "Down" or "Left" or "Right" or "L3" or "R3" || button.Width != button.Height) continue;
            double radius = button.Width / 2;
            var center = new Point(GetLeft(button) + radius, GetTop(button) + radius + 3);
            dc.DrawEllipse(Solid("44000000"), null, center, radius + 3, radius + 4);
            dc.DrawEllipse(SwitchBlack, null, center, radius + 1, radius + 1);
        }
    }
}
