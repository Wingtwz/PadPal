using System.Windows;
using System.Windows.Media;

namespace PadPal;

internal sealed partial class PadPreview
{
    private bool IsXboxOne => model == PadModel.XboxOne;

    private static PadControl XboxLayout(PadControl c) => c.Id switch
    {
        "LT" or "RT" => c with { Y = 19, HalfHeight = 13 },
        "LB" or "RB" => c with { Y = 54, HalfHeight = 13 },
        "Guide" => c with { Y = 120, Radius = 22 },
        "Back" or "Start" => c with { X = c.Id == "Back" ? 356 : 444, Y = 187, Radius = 16, HalfHeight = 0 },
        "LeftStick" or "L3" => c with { X = 251, Y = 181, Radius = c.IsMovement ? 48 : 34 },
        "RightStick" or "R3" => c with { X = 477, Y = 293, Radius = c.IsMovement ? 48 : 34 },
        "A" => c with { X = 550, Y = 228, Radius = 21 },
        "B" => c with { X = 593, Y = 186, Radius = 21 },
        "X" => c with { X = 507, Y = 186, Radius = 21 },
        "Y" => c with { X = 550, Y = 144, Radius = 21 },
        "Up" => c with { X = 323, Y = 264, Radius = 14 },
        "Down" => c with { X = 323, Y = 322, Radius = 14 },
        "Left" => c with { X = 294, Y = 293, Radius = 14 },
        "Right" => c with { X = 352, Y = 293, Radius = 14 },
        _ => c
    };

    private static Point[] XboxRoute(PadControl c) => c.Id switch
    {
        "Guide" => [new(381,115), new(333,96), new(184,96)],
        "Back" => [new(343,179), new(286,124), new(184,124)],
        "Start" => [new(456,177), new(516,110), new(632,110)],
        "Y" => [new(569,137), new(632,127)],
        "X" => [new(525,179), new(566,170), new(590,151), new(632,151)],
        "L3" => [new(223,199), new(184,232)],
        "Up" => [new(312,264), new(184,264)],
        "Left" => [new(283,293), new(184,293)],
        "Down" => [new(312,322), new(184,322)],
        "Right" => [new(352,303), new(352,332), new(330,350), new(184,350)],
        "R3" => [new(505,311), new(583,363)],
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

    private static System.Windows.Shapes.Path XboxLogo() => new()
    {
        Width = 32, Height = 30, Stretch = Stretch.Fill,
        Data = Geometry.Parse("M386 106 Q391 103 400 109 Q409 103 414 106 Q409 106 404 112 " +
            "Q416 125 415 133 Q411 125 400 117 Q389 125 385 133 Q384 125 396 112 Q391 106 386 106Z")
    };

    private void DrawXboxOne(DrawingContext dc)
    {
        var outline = new Pen(Gradient("A8ADBA", "363A44"), 1.5);
        void Draw(string path, Brush fill, Pen? pen = null) => dc.DrawGeometry(fill, pen, Geometry.Parse(path));
        Draw("M186 123 Q193 80 273 76 Q290 74 308 97 H492 Q510 74 527 76 Q607 80 614 123Z",
            Gradient("828998", "323642"), outline);
        var body = Geometry.Parse("M187 124 C214 89 255 88 307 88 H493 C545 88 586 89 613 124 " +
            "C638 162 683 321 678 387 C675 432 656 461 625 461 C589 461 562 405 529 378 " +
            "Q513 364 488 364 H312 Q287 364 271 378 C238 405 211 461 175 461 " +
            "C144 461 125 432 122 387 C117 321 162 162 187 124Z");
        dc.DrawGeometry(Gradient("383C47", "22252D"), null, body);
        dc.PushClip(body);
        Draw("M112 375 Q132 474 199 412 L259 362 Q280 346 312 346 H488 Q520 346 541 362 " +
             "L601 412 Q668 474 688 375 V480 H112Z", Gradient("252933", "343944"));
        Draw("M286 87 L338 142 Q347 152 362 152 H438 Q453 152 462 142 L514 87Z",
            Gradient("222630", "303440"), new Pen(Solid("191D25"), 1.4));
        Draw("M121 380 Q145 207 192 127 Q223 95 306 95 H494 Q577 95 608 127 Q655 207 679 380 " +
             "H698 V70 H102 V380Z", Gradient("868C9B", "505562"));
        dc.Pop();
        dc.DrawGeometry(null, outline, body);
        if (!buttons.Keys.Any(id => id is "Up" or "Down" or "Left" or "Right")) return;
        dc.PushTransform(new TranslateTransform(4, 34));
        var cross = Geometry.Parse("M309 216 H329 Q333 216 333 220 V242 Q333 245 336 245 H358 Q362 245 362 249 " +
            "V269 Q362 273 358 273 H336 Q333 273 333 276 V298 Q333 302 329 302 H309 Q305 302 305 298 " +
            "V276 Q305 273 302 273 H280 Q276 273 276 269 V249 Q276 245 280 245 H302 Q305 245 305 242 V220 Q305 216 309 216Z");
        dc.PushTransform(new TranslateTransform(0, 4));
        dc.DrawGeometry(CapBlack, new Pen(Solid("6606090F"), 9), cross);
        dc.Pop();
        dc.DrawGeometry(Gradient("9298A6", "181B23"), new Pen(CapBlack, 8), cross);
        dc.PushTransform(new TranslateTransform(0, 2));
        dc.DrawGeometry(Gradient("383B46", "454954"), new Pen(Gradient("535865", "151820"), 1.6), cross);
        dc.Pop();
        dc.Pop();
    }
}
