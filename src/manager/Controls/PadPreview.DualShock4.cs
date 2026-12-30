using System.Globalization;
using System.Windows;
using System.Windows.Media;

namespace PadPal;

internal sealed partial class PadPreview
{
    private Diagram DualShockDiagram() => new(PadPalette.JetBlack, DualShockLayout, DualShockRoute, DrawDualShock,
        DualShockInk, PlayStationIcon, SplitDirections: true,
        LabelHeight: c => c.X <= 400 ? DefaultLabelHeight : 34);

    private PadControl DualShockLayout(PadControl c)
    {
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
        "Start" => [new(525,114), new(555,88), new(632,88)],
        "Touchpad" => [new(310,97), new(277,81), new(150,81)],
        "Up" => [new(207,145)],
        "Left" => [new(173,182)],
        "Right" => [new(261,193), new(234,237), new(151,237)],
        "Down" => [new(206,221), new(179,221)],
        // Clear L3 even when Share and the touchpad push its label down.
        "Guide" => [new(392,274), new(318,365), new(185,365)],
        "Y" => [new(598,130), new(632,119)],
        "X" => [new(552,175), new(595,159), new(632,156)],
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

    private void DrawDualShock(DrawingContext dc)
    {
        // Map the approved 1000-unit front view to the common preview canvas.
        dc.PushTransform(new MatrixTransform(.64, 0, 0, .64, 74.88, -49));
        void Draw(string path, Brush fill, Pen? pen = null) => dc.DrawGeometry(fill, pen, Geometry.Parse(path));
        Draw("M176 224 V209 Q225 181 288 201 V228 M840 224 V209 Q791 181 728 201 V228",
            Gradient("85868E", "212225"), new Pen(Solid("8D8E93"), 2));
        var body = Geometry.Parse("M165 222 Q168 213 226 213 Q286 212 298 220 Q302 224 317 224 H699 " +
            "Q714 224 718 220 Q730 212 790 213 Q848 213 851 222 C868 254 889 272 906 333 " +
            "C937 446 971 585 953 681 C944 730 911 755 864 754 C802 753 778 716 727 568 " +
            "Q724 558 711 555 Q652 603 588 552 H428 Q364 603 305 555 Q292 558 289 568 " +
            "C238 716 214 753 152 754 C105 755 72 730 63 681 C45 585 79 446 110 333 C127 272 148 254 165 222Z");
        dc.DrawGeometry(PadPalette.JetBlack.Shell, null, body);
        dc.PushClip(body);
        Draw("M48 626 C74 687 192 721 247 681 L299 556 Q244 730 220 775 H40Z " +
            "M968 626 C942 687 824 721 769 681 L717 556 Q772 730 796 775 H976Z",
            Gradient("303136", "131417"), new Pen(Solid("121316"), 1.6));
        Draw("M106 358 Q125 285 169 228 Q226 210 301 230 H715 Q790 210 847 228 " +
            "Q891 285 910 358 L900 171 H91Z", Gradient("74757C", "26272A"));
        Draw("M360 522 H656 V591 H360Z", Gradient("16171A", "090A0C"));
        dc.Pop();
        dc.DrawGeometry(null, new Pen(Gradient("85868E", "4A4C52"), 2), body);
        foreach (int x in new[] { 225, 791 })
            dc.DrawEllipse(Gradient("34353A", "232428"), new Pen(Gradient("494A4F", "131417"), 2), new Point(x, 361), 107, 107);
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
        foreach (var (id, inscription, x) in new[] { ("Back", "SHARE", 323), ("Start", "OPTIONS", 693) })
        {
            if (!buttons.ContainsKey(id)) continue;
            var text = new FormattedText(inscription, CultureInfo.InvariantCulture, FlowDirection.LeftToRight,
                new Typeface("Segoe UI"), 13, Brushes.WhiteSmoke, VisualTreeHelper.GetDpi(this).PixelsPerDip);
            dc.DrawText(text, new Point(x - text.Width / 2, 228));
        }
        dc.Pop();
    }
}
