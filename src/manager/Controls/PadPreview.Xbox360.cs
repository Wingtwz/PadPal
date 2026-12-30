using System.Windows;
using System.Windows.Media;
using Path = System.Windows.Shapes.Path;

namespace PadPal;

internal sealed partial class PadPreview
{
    private Diagram Xbox360Diagram() => new(PadPalette.Ivory, Xbox360Layout, Xbox360Route, DrawXbox360,
        Xbox360Ink, Xbox360Icon, Height: 496, LetterSize: 27, DrawKey: DrawXbox360Key,
        LabelHeight: c => c.X <= 400 ? DefaultLabelHeight : 29,
        ReserveRouteHeight: c => c.Id is "X" or "Y");

    private static PadControl Xbox360Layout(PadControl c) => c.Id switch
    {
        "Guide" => c with { Y = 170, Radius = 32 },
        "Back" or "Start" => c with { X = c.Id == "Back" ? 340 : 460, Y = 170,
            Radius = 17, HalfHeight = 10 },
        "LeftStick" or "L3" => c with { X = 253, Y = 170, Radius = c.IsMovement ? 53 : 36 },
        "RightStick" or "R3" => c with { X = 474, Y = 263, Radius = c.IsMovement ? 53 : 36 },
        "A" => c with { X = 550, Y = 210, Radius = 19 },
        "B" => c with { X = 588, Y = 172, Radius = 19 },
        "X" => c with { X = 512, Y = 172, Radius = 19 },
        "Y" => c with { X = 550, Y = 134, Radius = 19 },
        "Up" => c with { X = 319, Y = 235, Radius = 14 },
        "Down" => c with { X = 319, Y = 291, Radius = 14 },
        "Left" => c with { X = 291, Y = 263, Radius = 14 },
        "Right" => c with { X = 347, Y = 263, Radius = 14 },
        _ => XboxLayout(c)
    };

    private static Point[] Xbox360Route(PadControl c) => c.Id switch
    {
        "Guide" => [new(380,147), new(335,102), new(184,102)],
        "Back" => [new(329,165), new(276,112), new(184,112)],
        "Start" => [new(470,165), new(531,104), new(632,104)],
        "Y" => [new(564,123), new(602,123)],
        "X" => [new(529,167), new(544,157), new(560,157), new(577,143)],
        "L3" => [new(223,188), new(184,211)],
        "Up" => [new(308,235), new(184,235)],
        "Left" => [new(280,263), new(184,263)],
        "Down" => [new(308,291), new(184,291)],
        "Right" => [new(347,273), new(347,313), new(330,330), new(184,350)],
        "R3" => [new(503,282), new(593,341)],
        _ => XboxRoute(c)
    };

    private static Brush Xbox360Ink(string id) => id switch
    {
        "Guide" => Gradient("55960D", "94CC20"),
        "A" or "B" or "X" or "Y" or "Back" or "Start" => Solid("201E1B"),
        _ => Brushes.WhiteSmoke
    };

    private static Path? Xbox360Icon(string id) => id switch
    {
        "Guide" => XboxLogo(44, 40),
        "Back" or "Start" => Icon(id == "Back" ? "M10 0 L0 5 10 10Z" : "M0 0 L10 5 0 10Z", 10, 10, 0),
        _ => DefaultIcon(id)
    };

    private void DrawXbox360(DrawingContext dc)
    {
        var ivory = PadPalette.Ivory;
        var shoulders = Geometry.Parse("M205 111 Q209 79 265 76 Q293 74 298 97 L298 114Z " +
            "M595 111 Q591 79 535 76 Q507 74 502 97 L502 114Z");
        dc.DrawGeometry(Gradient("FFFEFA", "C8C5C0"), new Pen(Solid("D5D2CD"), 1), shoulders);
        var shell = Geometry.Parse("M191 127 C204 96 264 75 305 96 C344 116 349 112 400 112 " +
            "C451 112 456 116 495 96 C536 75 596 96 609 127 C637 195 671 308 670 373 " +
            "C669 427 651 464 618 464 C576 464 551 387 507 365 Q484 352 448 352 H352 " +
            "Q316 352 293 365 C249 387 224 464 182 464 C149 464 131 427 130 373 C129 308 163 195 191 127Z");
        dc.DrawGeometry(ivory.Shell, new Pen(Solid("BDBAB4"), 1.4), shell);
        dc.PushClip(shell);
        dc.DrawGeometry(Gradient("A7A7A9", "56565A"), new Pen(Solid("BDBBBB"), 1.5),
            Geometry.Parse("M170 469 C218 456 241 357 312 337 Q339 330 400 330 Q461 330 488 337 " +
                "C559 357 582 456 630 469 V480 H170Z"));
        dc.DrawGeometry(null, new Pen(Solid("ACFFFFFF"), 2.5),
            Geometry.Parse("M192 129 C211 99 264 82 304 103 C342 123 350 119 400 119 C450 119 458 123 496 103 C536 82 589 99 608 129"));
        dc.Pop();

        if (!buttons.Keys.Any(id => id is "Up" or "Down" or "Left" or "Right")) return;
        var center = new Point(319, 263);
        dc.DrawEllipse(ivory.Socket, new Pen(ivory.SocketEdge, 2), center, 55, 55);
        dc.DrawEllipse(Gradient("585757", "838180"), new Pen(Solid("393838"), 2), center, 46, 46);
        var cross = Geometry.Parse("M309 222 H329 Q333 222 333 226 V242 Q333 249 340 249 H356 Q360 249 360 253 " +
            "V273 Q360 277 356 277 H340 Q333 277 333 284 V300 Q333 304 329 304 H309 Q305 304 305 300 " +
            "V284 Q305 277 298 277 H282 Q278 277 278 273 V253 Q278 249 282 249 H298 Q305 249 305 242 V226 Q305 222 309 222Z");
        dc.PushTransform(new TranslateTransform(0, 2));
        dc.DrawGeometry(Solid("474644"), new Pen(Solid("80474644"), 3), cross);
        dc.Pop();
        dc.DrawGeometry(Gradient("B9B8B8", "969597"), new Pen(Gradient("EAE9E8", "828181"), 1.8), cross);
    }

    private static bool DrawXbox360Key(DrawingContext dc, PadControl c, Point center)
    {
        double r = c.Radius;
        if (c.Id is "Back" or "Start")
        {
            dc.DrawRoundedRectangle(Gradient("FFFFFF", "CCC8C0"), new Pen(Solid("504D49"), 1.4),
                new Rect(0, 0, r * 2, c.HalfHeight * 2), 10, 10);
            return true;
        }
        if (c.Id == "Guide")
        {
            dc.DrawEllipse(Solid("484847"), new Pen(Solid("BDBCB9"), 2), center, r, r);
            var gap = new Pen(Solid("F6F4EF"), 1.6);
            dc.DrawLine(gap, new Point(r, 0), new Point(r, 2 * r));
            dc.DrawLine(gap, new Point(0, r), new Point(2 * r, r));
            var chrome = Gradient("A4A4A5", "656567").Clone();
            chrome.GradientStops.Add(new GradientStop(Colors.White, .35));
            chrome.GradientStops.Add(new GradientStop(Colors.LightGray, .64));
            dc.DrawEllipse(chrome, new Pen(Solid("C1C1C1"), 1), center, 28, 28);
            return true;
        }
        if (c.Id is "L3" or "R3")
        {
            var p = PadPalette.Ivory;
            dc.DrawEllipse(p.Thumb, null, center, r, r);
            dc.DrawEllipse(p.ThumbFace, new Pen(p.ThumbEdge, 2), center, r - 7, r - 7);
            var dot = Gradient("B0AFAD", "494847");
            var rim = new Pen(Solid("383735"), .8);
            foreach (var offset in new Vector[] { new(0, -23), new(23, 0), new(0, 23), new(-23, 0) })
                dc.DrawEllipse(dot, rim, center + offset, 2.4, 2.4);
            return true;
        }
        if (c.Id is not ("A" or "B" or "X" or "Y")) return false;
        var (top, bottom, edge) = c.Id switch
        {
            "A" => ("C0EF49", "6CB20C", "416803"),
            "B" => ("FF8274", "D82019", "76130B"),
            "X" => ("69BDFE", "1674CF", "0C3C6E"),
            _ => ("FFEA56", "ECAE00", "845800")
        };
        dc.DrawEllipse(Solid(edge), null, center, r, r);
        dc.DrawEllipse(Gradient(top, bottom), new Pen(Gradient("A0FFFFFF", "40000000"), 1.4),
            new Point(r, r - 1), r - 2, r - 2);
        return true;
    }
}
