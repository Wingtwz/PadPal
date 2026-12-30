using System.Windows;
using System.Windows.Media;
using Path = System.Windows.Shapes.Path;

namespace PadPal;

internal sealed partial class PadPreview
{
    private Diagram SwitchDiagram() => new(PadPalette.Graphite, SwitchLayout, SwitchRoute, DrawSwitch,
        _ => Brushes.WhiteSmoke, SwitchIcon, LetterSize: 27, RowSpacing: 32,
        LabelHeight: c => c.X <= 400 ? 32 : 27);

    private static Path? SwitchIcon(string id) => id switch
    {
        "Back" => Icon("M2 9 H18"),
        "Start" => Icon("M2 9 H18 M10 1 V17"),
        "Capture" => Icon("M3 2 H17 V16 H3 Z"),
        _ => DefaultIcon(id)
    };

    private static PadControl SwitchLayout(PadControl c)
    {
        return c.Id switch
        {
            "LT" or "RT" => c with { Y = 19, HalfHeight = 13 },
            "LB" or "RB" => c with { Y = 54, HalfHeight = 13 },
            "Back" => c with { X = 328, Y = 136, Radius = 15, HalfHeight = 0 },
            "Start" => c with { X = 477, Y = 136, Radius = 15, HalfHeight = 0 },
            "Capture" => c with { X = 359, Y = 183, Radius = 16, HalfHeight = 0 },
            "Guide" => c with { X = 445, Y = 183, Radius = 16 },
            "LeftStick" or "L3" => c with { X = 248, Y = 178, Radius = c.IsMovement ? 46 : 33 },
            "RightStick" or "R3" => c with { X = 472, Y = 259, Radius = c.IsMovement ? 46 : 33 },
            "Y" => c with { X = 550, Y = 141, Radius = 21 },
            "X" => c with { X = 511, Y = 179, Radius = 21 },
            "B" => c with { X = 590, Y = 179, Radius = 21 },
            "A" => c with { X = 551, Y = 221, Radius = 21 },
            "Up" => c with { X = 317, Y = 226, Radius = 14 },
            "Down" => c with { X = 317, Y = 284, Radius = 14 },
            "Left" => c with { X = 288, Y = 255, Radius = 14 },
            "Right" => c with { X = 346, Y = 255, Radius = 14 },
            _ => c
        };
    }

    private static Point[] SwitchRoute(PadControl c) => c.Id switch
    {
        "Back" => [new(314,132), new(276,112), new(184,112)],
        "Start" => [new(488,131), new(538,81), new(632,81)],
        "Guide" => [new(459,180), new(499,150), new(541,108), new(632,108)],
        "Y" => [new(569,135), new(611,126)],
        "X" => [new(531,174), new(543,166), new(563,166), new(582,152), new(616,152)],
        "L3" => [new(220,195), new(184,224)],
        "Capture" => [new(345,190), new(299,202), new(273,228), new(214,228)],
        "Up" => [new(307,226), new(292,226), new(266,241), new(214,241)],
        "Left" => [new(276,255), new(214,264)],
        "Down" => [new(307,284), new(214,284)],
        "Right" => [new(346,265), new(346,293), new(328,309), new(214,309)],
        "R3" => [new(500,276), new(578,338)],
        _ => [new(c.X + (c.X <= 400 ? -1 : 1) * (c.Radius - 2), c.Y)]
    };

    private void DrawSwitch(DrawingContext dc)
    {
        // Reference coordinates of the 662-pixel Switch Pro illustration.
        dc.PushTransform(new MatrixTransform(.89, 0, 0, .89, 98, 62));
        var shell = PadPalette.Graphite.Shell;
        var outline = new Pen(Gradient("808692", "363A44"), 1.4);
        void Draw(string path, Brush? fill, Pen? pen = null) => dc.DrawGeometry(fill, pen, Geometry.Parse(path));
        Draw("M114 55 Q128 19 209 14 Q221 12 235 24 Q151 26 114 55Z " +
             "M444 24 Q458 12 470 14 Q551 19 565 55 Q528 26 444 24Z", Gradient("656A76", "323642"), outline);
        var body = Geometry.Parse("M102 71 C146 28 216 27 339 27 C462 27 532 28 576 71 " +
            "C605 110 637 258 637 323 C637 379 620 407 586 408 C563 408 552 389 511 316 " +
            "Q497 294 467 294 H211 Q181 294 167 316 C126 389 115 408 92 408 " +
            "C58 407 41 379 41 323 C41 258 73 110 102 71Z");
        dc.DrawGeometry(shell, null, body);
        dc.PushClip(body);
        Draw("M70 154 Q104 228 167 316 L114 422 H20 V154Z M608 154 Q574 228 511 316 L564 422 H658 V154Z",
            Gradient("484D58", "363A45"));
        Draw("M70 154 Q104 228 167 316 M608 154 Q574 228 511 316", null, new Pen(Solid("575C68"), 2));
        Draw("M40 339 Q62 425 129 344 L157 303 Q177 281 211 281 H467 Q501 281 521 303 " +
             "L549 344 Q616 425 638 339 V422 H40Z", Gradient("7710141C", "4110141C"));
        Draw("M40 356 C35 275 70 127 101 76 C150 38 216 33 339 33 C462 33 528 38 577 76 " +
             "C608 127 643 275 638 356 L652 350 V8 H26 V350Z", Gradient("676E7B", "363B46"));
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
            dc.PushTransform(new TranslateTransform(0, 3));
            dc.DrawGeometry(CapBlack, new Pen(Solid("4406090F"), 10), cross);
            dc.Pop();
            dc.DrawGeometry(CapBlack, new Pen(CapBlack, 9), cross);
            dc.DrawGeometry(Gradient("747A88", "181B23"), null, cross);
            dc.PushTransform(new TranslateTransform(0, 2));
            dc.PushTransform(new ScaleTransform(.97, .97, 246, 217));
            dc.DrawGeometry(Gradient("383B46", "454954"), new Pen(Gradient("535865", "151820"), 2), cross);
            dc.Pop();
            dc.Pop();
        }
        dc.Pop();
    }
}
