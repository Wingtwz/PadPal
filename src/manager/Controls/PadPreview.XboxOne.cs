using System.Windows;
using System.Windows.Media;
using Path = System.Windows.Shapes.Path;

namespace PadPal;

internal sealed partial class PadPreview
{
    private Diagram XboxDiagram() => new(PadPalette.Charcoal, XboxLayout, XboxRoute, DrawXbox,
        XboxInk, XboxIcon, Height: 496, LetterSize: 27, FlatGuide: true,
        LabelHeight: c => c.X <= 400 ? DefaultLabelHeight : 32,
        AlignToRow: (c, origin, row) => c.Id == "Start" ? new Point(origin.X + origin.Y - row, row) : null);

    private static Path? XboxIcon(string id) => id switch
    {
        "Guide" => XboxLogo(),
        "Capture" => Icon("M1 6 V10 H15 V6 M8 7 V1 M5 4 L8 1 11 4", 16, 11, 1.45),
        "Start" => Icon("M2 4 H18 M2 9 H18 M2 14 H18"),
        _ => DefaultIcon(id)
    };

    private static PadControl XboxLayout(PadControl c) => c.Id switch
    {
        "LT" or "RT" => c with { X = c.Id == "LT" ? 251 : 549, Y = 19, HalfHeight = 13 },
        "LB" or "RB" => c with { X = c.Id == "LB" ? 251 : 549, Y = 54, HalfHeight = 13 },
        "Capture" => c with { X = 400, Y = 215, Radius = 17, HalfHeight = 9 },
        "Guide" => c with { Y = 126, Radius = 22 },
        "Back" or "Start" => c with { X = c.Id == "Back" ? 359 : 441, Y = 183, Radius = 13, HalfHeight = 0 },
        "LeftStick" or "L3" => c with { X = 256, Y = 183, Radius = c.IsMovement ? 43 : 32 },
        "RightStick" or "R3" => c with { X = 474, Y = 269, Radius = c.IsMovement ? 43 : 32 },
        "A" => c with { X = 545, Y = 222, Radius = 20 },
        "B" => c with { X = 583, Y = 184, Radius = 20 },
        "X" => c with { X = 507, Y = 184, Radius = 20 },
        "Y" => c with { X = 545, Y = 146, Radius = 20 },
        "Up" => c with { X = 326, Y = 245, Radius = 14 },
        "Down" => c with { X = 326, Y = 301, Radius = 14 },
        "Left" => c with { X = 298, Y = 273, Radius = 14 },
        "Right" => c with { X = 354, Y = 273, Radius = 14 },
        _ => c
    };

    private static Point[] XboxRoute(PadControl c) => c.Id switch
    {
        "Capture" => [new(386,215), new(313,215), new(284,238), new(184,238)],
        "Guide" => [new(381,120), new(333,96), new(184,96)],
        "Back" => [new(349,177), new(286,124), new(184,124)],
        "Start" => [new(451,177), new(516,110), new(632,110)],
        "Y" => [new(563,137), new(632,127)],
        "X" => [new(525,177), new(562,170), new(590,151), new(632,151)],
        "L3" => [new(229,199), new(184,232)],
        "Up" => [new(315,245), new(184,245)],
        "Left" => [new(287,273), new(184,273)],
        "Down" => [new(315,301), new(184,301)],
        "Right" => [new(354,283), new(354,314), new(330,330), new(184,350)],
        "R3" => [new(501,288), new(583,345)],
        _ => [new(c.X + (c.X <= 400 ? -1 : 1) * (c.Radius - 2), c.Y)]
    };

    private static Brush XboxInk(string id) => id switch
    {
        "A" => Solid("8CDC49"),
        "B" => Solid("FF574A"),
        "X" => Solid("38B5FF"),
        "Y" => Solid("FFCF29"),
        "Guide" => Solid("141720"),
        _ => Brushes.WhiteSmoke
    };

    private static System.Windows.Shapes.Path XboxLogo(int width = 32, int height = 30) => new()
    {
        StrokeThickness = 0, Width = width, Height = height, Stretch = Stretch.Fill,
        Data = Geometry.Parse("M386 106 Q391 103 400 109 Q409 103 414 106 Q409 106 404 112 " +
            "Q416 125 415 133 Q411 125 400 117 Q389 125 385 133 Q384 125 396 112 Q391 106 386 106Z")
    };

    private static void DrawShareKey(DrawingContext dc, Rect bounds)
    {
        dc.DrawRoundedRectangle(Gradient("414144", "212123"), new Pen(CapBlack, 2), bounds, 9, 9);
    }

    private void DrawXbox(DrawingContext dc)
    {
        bool series = model == PadModel.XboxSeries;
        void Draw(string path, Brush fill, Pen? pen = null) => dc.DrawGeometry(fill, pen, Geometry.Parse(path));
        Draw("M202 124 Q221 76 295 76 Q301 76 317 93 H483 Q499 76 505 76 Q579 76 598 124Z",
            Gradient("5B5B5E", "171719"), new Pen(Solid("747477"), 1.4));
        var body = Geometry.Parse("M194 130 C211 95 258 87 313 87 H487 C542 87 589 95 606 130 C632 189 678 325 679 386 " +
            (series ? "Q680 453 624 464 C594 451 558 383 536 367 " : "C679 436 657 463 627 463 C596 463 558 385 536 367 ") +
            "Q521 354 493 354 H307 Q279 354 264 367 " +
            (series ? "C242 383 206 451 176 464 Q120 453 121 386 " : "C242 385 204 463 173 463 C143 463 121 436 121 386 ") +
            "C122 325 168 189 194 130Z");
        dc.DrawGeometry(PadPalette.Charcoal.Shell, null, body);
        dc.PushClip(body);
        Draw(series
            ? "M121 373 Q136 452 176 464 Q212 410 257 364 Q275 348 305 348 H495 Q525 348 543 364 Q588 410 624 464 Q664 452 679 373 V480 H121Z"
            : "M119 378 Q150 495 216 405 L258 357 Q277 345 307 345 H493 Q523 345 542 357 L584 405 Q650 495 681 378 V485 H119Z",
            Gradient("141416", "0B0B0D"));
        if (!series)
            Draw("M286 87 L338 147 Q347 157 362 157 H438 Q453 157 462 147 L514 87Z",
                Gradient("141416", "252527"), new Pen(Solid("161618"), 1.4));
        Draw("M122 379 C124 332 170 198 199 134 Q224 94 313 93 H487 Q576 94 601 134 " +
            "C630 198 676 332 678 379 L702 386 V70 H98 V386Z", Gradient("737375", "343436"));
        dc.Pop();
        dc.DrawGeometry(null, new Pen(Gradient("939395", "343435"), 1.4), body);
        if (!buttons.Keys.Any(id => id is "Up" or "Down" or "Left" or "Right")) return;
        if (series)
        {
            DrawHybridPad(dc);
            return;
        }
        var cross = Geometry.Parse("M316 232 H336 Q340 232 340 236 V256 Q340 259 343 259 H363 Q367 259 367 263 " +
            "V283 Q367 287 363 287 H343 Q340 287 340 290 V310 Q340 314 336 314 H316 Q312 314 312 310 " +
            "V290 Q312 287 309 287 H289 Q285 287 285 283 V263 Q285 259 289 259 H309 Q312 259 312 256 V236 Q312 232 316 232Z");
        dc.PushTransform(new TranslateTransform(0, 3));
        dc.DrawGeometry(CapBlack, new Pen(Solid("60050506"), 9), cross);
        dc.Pop();
        dc.DrawGeometry(Solid("868689"), new Pen(CapBlack, 7), cross);
        dc.PushTransform(new TranslateTransform(0, 1.5));
        dc.DrawGeometry(Gradient("343436", "48484A"), new Pen(Solid("242426"), 1), cross);
        dc.Pop();
    }

    private static void DrawHybridPad(DrawingContext dc)
    {
        var center = new Point(326, 273);
        dc.DrawEllipse(Solid("55000000"), null, new Point(326, 275), 47, 47);
        dc.DrawEllipse(Solid("0B0B0D"), new Pen(Gradient("515153", "101012"), 2), center, 46, 46);
        dc.DrawEllipse(Gradient("28282B", "454548"), null, center, 42, 42);
        var arm = Geometry.Parse("M312 259 L311 236 Q326 230 341 236 L340 259Z");
        var rim = Geometry.Parse("M311 236 Q326 230 341 236");
        Brush[] faces = [Gradient("29292B", "363638"), Gradient("414143", "303032"),
            Gradient("606063", "414143"), Gradient("38383A", "2C2C2F")];
        for (int i = 0; i < faces.Length; i++)
        {
            dc.PushTransform(new RotateTransform(i * 90, center.X, center.Y));
            dc.DrawGeometry(faces[i], new Pen(Solid("19191B"), 1.2), arm);
            dc.DrawGeometry(null, new Pen(Solid("636365"), 1.2), rim);
            dc.Pop();
        }
        dc.DrawRoundedRectangle(Gradient("353537", "404042"), null, new Rect(312, 259, 28, 28), 1, 1);
    }
}
