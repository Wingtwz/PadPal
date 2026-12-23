using System.Globalization;
using System.Windows;
using System.Windows.Media;

namespace PadPal;

internal sealed partial class PadPreview
{
    private PadControl DualShockLayout(PadControl binding)
    {
        var c = binding with { Name = ControlName(model, binding), Symbol = model.Label(binding.Id) };
        return c.Id switch
        {
            "LT" or "RT" => c with { X = c.Id == "LT" ? 223 : 577, Y = 19, HalfHeight = 13 },
            "LB" or "RB" => c with { X = c.Id == "LB" ? 223 : 577, Y = 54, HalfHeight = 13 },
            "Back" or "Start" => c with { X = c.Id == "Back" ? 282 : 518, Y = 124, Radius = 9, HalfHeight = 16, Symbol = "" },
            "Guide" => c with { X = 400, Y = 264, Radius = 15 },
            "Touchpad" => c with { Symbol = "" },
            "LeftStick" or "L3" => c with { X = 307, Y = 262, Radius = c.IsMovement ? 53 : 34 },
            "RightStick" or "R3" => c with { X = 493, Y = 262, Radius = c.IsMovement ? 53 : 34 },
            "Up" => c with { X = 219, Y = 153, Radius = 21 },
            "Down" => c with { X = 219, Y = 211, Radius = 21 },
            "Left" => c with { X = 190, Y = 182, Radius = 21 },
            "Right" => c with { X = 248, Y = 182, Radius = 21 },
            "Y" => c with { X = 581, Y = 138, Radius = 20 },
            "B" => c with { X = 625, Y = 182, Radius = 20 },
            "A" => c with { X = 581, Y = 226, Radius = 20 },
            "X" => c with { X = 537, Y = 182, Radius = 20 },
            _ => c
        };
    }

    private static Point[] DualShockRoute(PadControl c) => c.Id switch
    {
        "Back" => [new(275,114), new(253,95), new(183,95)],
        "Start" => [new(525,114), new(547,95), new(632,95)],
        "Touchpad" => [new(310,97), new(277,81), new(150,81)],
        "Up" => [new(207,145), new(166,129)],
        "Left" => [new(173,182)],
        "Right" => [new(261,193), new(246,220), new(232,237), new(169,237)],
        "Down" => [new(206,221), new(174,222)],
        "Guide" => [new(392,274), new(361,314), new(332,332), new(185,332)],
        "Y" => [new(598,130), new(632,119)],
        "X" => [new(552,175), new(595,159), new(632,151)],
        "L3" => [new(282,283), new(222,315)],
        "R3" => [new(518,283), new(578,315)],
        _ => [new(c.X + (c.X <= 400 ? -1 : 1) * (c.Radius - 2), c.Y)]
    };

    private static Brush DualShockInk(string id) => id switch
    {
        "Y" => Solid("65D9BE"),
        "B" => Solid("FF707C"),
        "X" => Solid("E594C4"),
        "A" => Solid("86B6FF"),
        _ => Brushes.WhiteSmoke
    };

    private static System.Windows.Shapes.Path? DualShockIcon(string id) => id switch
    {
        "Y" => Icon("M13 2 L25 23 H1Z", 26, 26, 2.6),
        "B" => Icon("M2.5 13 A10.5 10.5 0 1 1 23.5 13 A10.5 10.5 0 1 1 2.5 13Z", 26, 26, 2.8),
        "X" => Icon("M3.5 3.5 H22.5 V22.5 H3.5Z", 26, 26, 2.6),
        "A" => Icon("M4 4 L22 22 M4 22 L22 4", 26, 26, 3),
        "Guide" => new()
        {
            Width = 21, Height = 16, Stretch = Stretch.Uniform, StrokeThickness = 0,
            Data = Geometry.Parse(
                "M10 0 C12.8 .55 16.7 1.65 18.6 2.55 C21.4 3.85 22.2 5.3 22.2 8.6 " +
                "C22.2 12.1 20.25 13.45 16.85 11.85 V5.1 C16.85 3.6 15.05 3.2 15.05 4.65 V22 L10 20.4Z " +
                "M8.8 11.1 L1.95 13.55 C-.7 14.55 -.55 16.15 1.7 17.05 " +
                "Q4.7 18.25 8.8 18.55 V16.55 L6.35 16.45 C4.95 16.3 4.85 15.7 6.05 15.25 L8.8 14.25Z " +
                "M16.25 14.4 Q21.3 12.45 26.85 14.25 C30.9 15.55 30.9 17.1 27.1 18.5 L16.25 22.35 " +
                "V19.35 L23.85 16.65 C25.5 16 24.15 15.4 22.35 15.55 Q21 15.6 19.9 16.05 L16.25 17.35Z")
        },
        _ => null
    };

    private static void DrawSplitDirection(DrawingContext dc, int angle, SolidColorBrush accent, bool down,
        bool active, bool focused, Brush on)
    {
        dc.PushTransform(new RotateTransform(angle, 21, 21));
        var key = Geometry.Parse("M11 2 H31 Q36 2 36 7 V27 Q36 30 33 33 L24 41 Q21 44 18 41 " +
            "L9 33 Q6 30 6 27 V7 Q6 2 11 2Z");
        dc.DrawGeometry(Gradient("353639", "1E1F21"), new Pen(CapBlack, 3.7), key);
        if (!down) dc.DrawGeometry(null, new Pen(Gradient("696A6D", "28292C"), 1.5),
            Geometry.Parse("M9 28 V8 Q9 5 12 5 H30 Q33 5 33 8 V28"));
        dc.DrawGeometry(Solid("393A3E"), null, Geometry.Parse("M14 -6 L21 -13 28 -6Z"));
        if (down)
        {
            var color = accent.Color;
            var fade = new LinearGradientBrush(color, Color.FromArgb(0, color.R, color.G, color.B), 90);
            fade.GradientStops.Add(new GradientStop(color, .32));
            dc.DrawGeometry(fade, null, key);
            dc.DrawGeometry(null, new Pen(on, 2.4), Geometry.Parse("M15 17 L21 11 27 17"));
        }
        if (active && !down || focused)
            dc.DrawGeometry(null, new Pen(accent, 2.7) { DashStyle = focused ? DashStyles.Dash : DashStyles.Solid }, key);
        dc.Pop();
    }

    private void DrawDualShock(DrawingContext dc)
    {
        // Map the approved 1000-unit front view to the common preview canvas.
        dc.PushTransform(new MatrixTransform(.64, 0, 0, .64, 74.88, -49));
        void Draw(string path, Brush fill, Pen? pen = null) => dc.DrawGeometry(fill, pen, Geometry.Parse(path));
        Draw("M176 224 V209 Q225 181 288 201 V228 M840 224 V209 Q791 181 728 201 V228",
            Gradient("77787E", "212225"), new Pen(Solid("8D8E93"), 2));
        var body = Geometry.Parse("M165 222 Q168 213 226 213 Q286 212 298 220 Q302 224 317 224 H699 " +
            "Q714 224 718 220 Q730 212 790 213 Q848 213 851 222 C868 254 889 272 906 333 " +
            "C937 446 971 585 953 681 C944 730 911 755 864 754 C802 753 778 716 727 568 " +
            "Q724 558 711 555 Q652 603 588 552 H428 Q364 603 305 555 Q292 558 289 568 " +
            "C238 716 214 753 152 754 C105 755 72 730 63 681 C45 585 79 446 110 333 C127 272 148 254 165 222Z");
        dc.DrawGeometry(PadPalette.JetBlack.Shell, null, body);
        dc.PushClip(body);
        Draw("M48 626 C74 687 192 721 247 681 L299 556 Q244 730 220 775 H40Z " +
            "M968 626 C942 687 824 721 769 681 L717 556 Q772 730 796 775 H976Z",
            Gradient("292A2E", "131417"), new Pen(Solid("121316"), 1.6));
        Draw("M106 358 Q125 285 169 228 Q226 210 301 230 H715 Q790 210 847 228 " +
            "Q891 285 910 358 L900 171 H91Z", Gradient("66676C", "26272A"));
        Draw("M360 522 H656 V591 H360Z", Gradient("16171A", "090A0C"));
        dc.Pop();
        dc.DrawGeometry(null, new Pen(Gradient("77787E", "393B40"), 2), body);
        foreach (int x in new[] { 225, 791 })
            dc.DrawEllipse(Gradient("2B2C30", "202125"), new Pen(Gradient("494A4F", "131417"), 2), new Point(x, 361), 107, 107);
        Draw("M358 232 Q358 221 370 221 H646 Q658 221 658 232 V372 Q658 392 637 392 H379 Q358 392 358 372Z",
            Gradient("1B1C20", "101114"), new Pen(Solid("060709"), 4));
        Draw("M360 249 V233 Q360 222 371 222 H645 Q656 222 656 233 V249Z", Gradient("55565E", "1D1E23"));
        dc.DrawRoundedRectangle(Solid("4768B1"), null, new Rect(383, 248, 250, 4), 2, 2);
        var dot = Solid("38393D");
        for (int i = 0; i < 37; i++)
            for (int j = 0; j < 17; j++)
                dc.DrawRectangle(dot, null, new Rect(369 + i * 7.7, 260 + j * 7.5, 1.8, 1.8));
        for (int j = 0; j < 3; j++)
            for (int i = 0; i < 5 - j; i++)
                dc.DrawEllipse(CapBlack, null, new Point(508 + (i - (4 - j) / 2d) * 16, 415 + j * 12), 4.7, 4.7);
        foreach (var (id, x) in new[] { ("Back", 323), ("Start", 693) })
        {
            if (!buttons.ContainsKey(id)) continue;
            var text = new FormattedText(model.Label(id), CultureInfo.InvariantCulture, FlowDirection.LeftToRight,
                new Typeface("Segoe UI"), 13, Brushes.WhiteSmoke, VisualTreeHelper.GetDpi(this).PixelsPerDip);
            dc.DrawText(text, new Point(x - text.Width / 2, 228));
        }
        dc.Pop();
    }
}
