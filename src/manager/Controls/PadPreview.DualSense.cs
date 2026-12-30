using System.Windows;
using System.Windows.Media;

namespace PadPal;

internal sealed partial class PadPreview
{
    private Diagram DualSenseDiagram(Func<string, bool> assigned)
    {
        bool compact = !assigned("Back") && !assigned("Touchpad");
        return new(PadPalette.White, DualSenseLayout, DualSenseRoute, DrawDualSense,
            DualSenseInk, id => id == "Guide" ? null : PlayStationIcon(id), Height: 488,
            SplitDirections: true, TouchSurface: SenseTouch, LightKeys: true,
            LabelHeight: c => c.Id switch
            {
                "A" => 33,
                "Up" or "Left" or "Down" or "Right" when compact => 27,
                _ => DefaultLabelHeight
            });
    }

    private PadControl DualSenseLayout(PadControl c)
    {
        return c.Id switch
        {
            "LT" or "RT" => c with { X = c.Id == "LT" ? 223 : 577, Y = 19, HalfHeight = 13 },
            "LB" or "RB" => c with { X = c.Id == "LB" ? 223 : 577, Y = 54, HalfHeight = 13 },
            "Back" or "Start" => c with { X = c.Id == "Back" ? 269 : 531, Y = 130, Radius = 8, HalfHeight = 14, Symbol = "" },
            "Guide" => c with { X = 400, Y = 265, Radius = 17, Symbol = "" },
            "Touchpad" => c with { X = 400, Y = 149, Radius = 110, HalfHeight = 61, Symbol = "" },
            "Capture" => c with { X = 400, Y = 295, Radius = 16, HalfHeight = 5, Symbol = "" },
            "LeftStick" or "L3" => c with { X = 311, Y = 270, Radius = c.IsMovement ? 47 : 33 },
            "RightStick" or "R3" => c with { X = 489, Y = 270, Radius = c.IsMovement ? 47 : 33 },
            "Up" => c with { X = 223, Y = 163, Radius = 21 },
            "Down" => c with { X = 223, Y = 223, Radius = 21 },
            "Left" => c with { X = 193, Y = 193, Radius = 21 },
            "Right" => c with { X = 253, Y = 193, Radius = 21 },
            "Y" => c with { X = 577, Y = 150, Radius = 19 },
            "B" => c with { X = 619, Y = 193, Radius = 19 },
            "A" => c with { X = 577, Y = 236, Radius = 19 },
            "X" => c with { X = 535, Y = 193, Radius = 19 },
            _ => c
        };
    }

    private static Point[] DualSenseRoute(PadControl c) => c.Id switch
    {
        "Back" => [new(262,123), new(229,105), new(162,105)],
        "Start" => [new(538,123), new(571,105), new(638,105)],
        "Touchpad" => [new(298,100), new(270,78), new(150,78)],
        "Up" => [new(210,156)],
        "Left" => [new(180,193)],
        "Right" => [new(265,203), new(250,237), new(232,249), new(169,249)],
        "Down" => [new(211,231), new(185,231)],
        "Guide" => [new(389,272), new(361,314), new(322,343), new(185,343)],
        "Capture" => [new(387,296), new(362,329), new(323,360), new(185,360)],
        "Y" => [new(593,141), new(632,131)],
        "X" => [new(550,185), new(595,168), new(632,160)],
        "L3" => [new(286,291), new(218,322)],
        "R3" => [new(514,291), new(582,322)],
        _ => [new(c.X + (c.X <= 400 ? -1 : 1) * (c.Radius - 2), c.Y)]
    };

    private static Brush DualSenseInk(string id) => id switch
    {
        "A" or "B" or "X" or "Y" => Solid("717681"),
        _ => Brushes.WhiteSmoke
    };

    // Use the same outline for the physical panel, pointer hit testing and the selection ring.
    private static readonly Geometry SenseTouch = Geometry.Parse(
        "M0 19 Q-1 6 13 5 Q110 -4 207 5 Q221 6 220 19 L204 99 Q199 122 174 122 " +
        "H46 Q21 122 16 99Z");

    // The shared logo is initialized in another part of PadPreview.
    private static readonly Lazy<Geometry> SenseGuideOutline = new(CreateSenseGuideOutline);

    private static Geometry CreateSenseGuideOutline() => Geometry.Combine(PlayStationLogo,
        PlayStationLogo.GetWidenedPathGeometry(new Pen(Brushes.Black, 2.7) { LineJoin = PenLineJoin.Round }),
        GeometryCombineMode.Union, null);

    private static void DrawSenseGuide(DrawingContext dc, Point center, Brush accent, bool active, bool down, bool focused)
    {
        var outline = SenseGuideOutline.Value;
        var bounds = PlayStationLogo.Bounds;
        dc.PushTransform(new TranslateTransform(center.X, center.Y));
        dc.PushTransform(new ScaleTransform(.94, .94));
        dc.PushTransform(new TranslateTransform(-bounds.X - bounds.Width / 2, -bounds.Y - bounds.Height / 2));

        dc.PushTransform(new TranslateTransform(0, down ? .4 : 1.1));
        var shadow = Solid("08090C");
        dc.DrawGeometry(shadow, new Pen(shadow, 1), outline);
        dc.Pop();
        var edge = Solid("090B10");
        dc.DrawGeometry(edge, new Pen(edge, .8), outline);
        if (focused || active && !down)
        {
            var ring = new Pen(accent, 1.6)
            {
                LineJoin = PenLineJoin.Round,
                DashStyle = focused ? new DashStyle(new double[] { 2.3, 1.7 }, 0) : DashStyles.Solid
            };
            dc.DrawGeometry(null, ring, outline);
        }
        if (!down)
        {
            dc.PushTransform(new TranslateTransform(0, -.55));
            dc.DrawGeometry(Solid("A6ABB6"), null, PlayStationLogo);
            dc.Pop();
        }
        dc.DrawGeometry(down ? accent : Gradient("696E7B", "363842"), null, PlayStationLogo);
        dc.Pop();
        dc.Pop();
        dc.Pop();
    }

    private static void DrawSenseKey(DrawingContext dc, string id, Rect bounds)
    {
        bool mute = id == "Capture";
        double radius = Math.Min(bounds.Width, bounds.Height) / 2;
        dc.DrawRoundedRectangle(mute ? Gradient("52555B", "25272D") : PadPalette.White.KeyFace,
            new Pen(mute ? CapBlack : Solid("4F525C"), 1.5), bounds, radius, radius);
    }

    private void DrawDualSense(DrawingContext dc)
    {
        void Draw(string path, Brush fill, Pen? edge = null) => dc.DrawGeometry(fill, edge, Geometry.Parse(path));
        var edge = new Pen(Gradient("949BAA", "707482"), 1);
        Draw("M181 115 L185 95 Q209 73 253 78 Q263 79 264 100Z " +
            "M619 115 L615 95 Q591 73 547 78 Q537 79 536 100Z", Gradient("454851", "0A0B0F"),
            new Pen(Solid("656874"), 1));
        Draw("M259 103 Q277 95 310 94 H490 Q523 95 541 103 L513 129 H287Z", Solid("D8DBE8"));
        Draw("M151 456 L233 219 L280 98 Q400 80 520 98 L567 219 L649 456 L612 465 " +
            "C598 469 557 350 537 339 Q520 324 493 330 H307 Q280 324 263 339 " +
            "C243 350 202 469 188 465Z", Gradient("393C43", "101115"), new Pen(Solid("42444E"), 1));
        for (int side = 0; side < 2; side++)
        {
            if (side == 1) dc.PushTransform(new ScaleTransform(-1, 1, 400, 0));
            var grip = Geometry.Parse("M173 113 Q218 100 262 96 Q279 94 285 110 L298 186 Q301 202 289 216 " +
                "C229 289 208 357 173 442 Q163 474 139 451 C110 425 105 307 123 241 " +
                "Q140 164 173 113Z");
            dc.DrawGeometry(PadPalette.White.Shell, edge, grip);
            dc.PushClip(grip);
            Draw("M109 305 C112 426 140 455 159 441 Q170 432 199 366 L173 442 Q163 474 139 451 C119 431 108 378 109 305Z",
                Gradient("00898FA0", "67898FA0"));
            dc.Pop();
            Draw("M173 113 Q218 100 262 96 Q279 94 285 110 Q277 99 262 100 Q218 104 173 117Z",
                Solid("CCFFFFFF"));
            if (side == 1) dc.Pop();
        }
        Draw("M284 116 Q285 95 310 94 H490 Q515 95 516 116 L502 193 Q496 218 467 218 H333 " +
            "Q304 218 298 193Z", Gradient("48494D", "141518"), new Pen(Solid("161719"), 1));
        dc.PushTransform(new TranslateTransform(290, 88));
        dc.DrawGeometry(Gradient("F6F7FF", "C6CAD8"), new Pen(Gradient("FFFFFF", "8A91A0"), 1), SenseTouch);
        dc.Pop();
        var marks = new Pen(Solid("7F8694"), 1.6);
        dc.DrawGeometry(null, marks, Geometry.Parse("M260 108 L263 113 M266 106 L267 112 M273 107 L271 113 " +
            "M526 102 H536 M526 106 H536 M526 110 H536"));
        for (int row = 0; row < 2; row++)
            for (int i = 0; i < 5 - row; i++)
                dc.DrawEllipse(CapBlack, null, new Point(400 + (i - 2) * 10 + row * 5, 229 + row * 9), 3, 3);
        if (!buttons.ContainsKey("Capture"))
            DrawSenseKey(dc, "Capture", new Rect(384, 290, 32, 10));
        dc.DrawGeometry(null, new Pen(Solid("777777"), 1.1),
            Geometry.Parse("M398 309 Q398 305 402 308 V312 M398 312 Q398 316 402 314 " +
                "M396 312 Q396 317 402 316 M400 316 V318 M397 318 H403 M395 307 L405 317"));
    }
}
