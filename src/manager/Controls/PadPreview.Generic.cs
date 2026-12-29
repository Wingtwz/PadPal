using System.Windows;
using System.Windows.Media;
using Path = System.Windows.Shapes.Path;

namespace PadPal;

internal sealed partial class PadPreview
{
    private Diagram GenericDiagram(ResourceDictionary resources)
    {
        // The preview has not joined the window's resource tree yet.
        var shell = ((SolidColorBrush)resources["Shell"]).Color;
        var key = ((SolidColorBrush)resources["Key"]).Color;
        var ink = Solid("F5F2E9");
        var palette = PadPalette.Charcoal with
        {
            Shell = Shade(shell, .12, .23),
            Socket = Shade(shell, .19, .52),
            SocketEdge = Shade(shell, .4, .6),
            Thumb = Shade(key, .25, .3),
            ThumbFace = Shade(key, .09, .04),
            ThumbEdge = Gradient("141816", "626862"),
            Key = Shade(key, .24, .52),
            KeyFace = Shade(key, .085, .13)
        };
        var outline = new Pen(Shade(shell, .45, .08), 1.5);
        return new(palette, GenericLayout, GenericRoute, dc => DrawGeneric(dc, palette, outline),
            _ => ink, GenericIcon, LetterSize: 27, DrawKey: DrawKey);

        bool DrawKey(DrawingContext dc, PadControl c, Point center)
        {
            if (c.Id == "Guide")
                dc.DrawEllipse(palette.KeyFace, new Pen(CapBlack, 2), center, c.Radius, c.Radius);
            else if (c.Id is "Start" or "Back" or "Capture")
                dc.DrawRoundedRectangle(palette.Key, new Pen(CapBlack, 1.8),
                    new Rect(0, 0, c.Radius * 2, c.HalfHeight * 2), 12, 12);
            else return false;
            return true;
        }
    }

    private static LinearGradientBrush Shade(Color color, double highlight, double shadow)
    {
        Color Mix(int target, double amount)
        {
            byte Channel(byte value) => (byte)(value * (1 - amount) + target * amount);
            return Color.FromRgb(Channel(color.R), Channel(color.G), Channel(color.B));
        }
        var brush = new LinearGradientBrush(Mix(255, highlight), Mix(0, shadow), 90);
        brush.Freeze();
        return brush;
    }

    private Path? GenericIcon(string id)
    {
        if (model.IsPlayStation() && PlayStationIcon(id) is { } icon) return icon;
        if (id != "Guide") return XboxIcon(id);
        var mark = new Path
        {
            Width = 25, Height = 24, Stretch = Stretch.Uniform, StrokeThickness = 1.9,
            StrokeStartLineCap = PenLineCap.Round, StrokeEndLineCap = PenLineCap.Round,
            StrokeLineJoin = PenLineJoin.Round, HorizontalAlignment = HorizontalAlignment.Center,
            VerticalAlignment = VerticalAlignment.Center
        };
        mark.SetResourceReference(Path.DataProperty, "AppMark");
        return mark;
    }

    private static PadControl GenericLayout(PadControl c) => c.Id switch
    {
        "Guide" => c with { Y = 133, Radius = 19 },
        "Back" or "Start" => c with { X = c.Id == "Back" ? 359 : 441, Y = 184, Radius = 17, HalfHeight = 13 },
        "Capture" => c with { Y = 221, Radius = 18, HalfHeight = 12 },
        "LeftStick" or "L3" => c with { X = 247, Y = 186, Radius = c.IsMovement ? 46 : 33 },
        "RightStick" or "R3" => c with { X = 475, Y = 282, Radius = c.IsMovement ? 46 : 33 },
        "Up" => c with { X = 325, Y = 254, Radius = 14 },
        "Down" => c with { X = 325, Y = 310, Radius = 14 },
        "Left" => c with { X = 297, Y = 282, Radius = 14 },
        "Right" => c with { X = 353, Y = 282, Radius = 14 },
        "A" => c with { X = 553, Y = 227, Radius = 21 },
        "Y" => c with { X = 553, Y = 145, Radius = 21 },
        "X" => c with { X = 512, Y = 186, Radius = 21 },
        "B" => c with { X = 594, Y = 186, Radius = 21 },
        _ => XboxLayout(c)
    };

    private void DrawGeneric(DrawingContext dc, PadPalette palette, Pen outline)
    {
        var body = Geometry.Parse("M180 135 C201 95 242 86 295 86 H505 C558 86 599 95 620 135 " +
            "C649 190 679 324 675 386 C672 432 653 452 625 452 C582 452 558 360 509 360 H291 " +
            "C242 360 218 452 175 452 C147 452 128 432 125 386 C121 324 151 190 180 135Z");
        dc.DrawGeometry(palette.Shell, null, body);
        dc.PushClip(body);
        dc.DrawGeometry(Solid("5406090F"), null, Geometry.Parse("M120 365 Q142 480 214 404 Q249 350 291 350 " +
            "H509 Q551 350 586 404 Q658 480 680 365 V470 H120Z"));
        dc.DrawGeometry(Solid("40FFFFFF"), null, Geometry.Parse("M154 205 C193 97 220 92 295 92 H505 " +
            "C580 92 607 97 646 205 L651 70 H149Z"));
        dc.Pop();
        dc.DrawGeometry(null, outline, body);

        if (!buttons.Keys.Any(id => id is "Up" or "Down" or "Left" or "Right")) return;
        var cross = Geometry.Parse("M316 241 H334 Q339 241 339 246 V263 Q339 268 344 268 H361 " +
            "Q366 268 366 273 V291 Q366 296 361 296 H344 Q339 296 339 301 V318 Q339 323 334 323 H316 " +
            "Q311 323 311 318 V301 Q311 296 306 296 H289 Q284 296 284 291 V273 Q284 268 289 268 H306 " +
            "Q311 268 311 263 V246 Q311 241 316 241Z");
        dc.PushTransform(new TranslateTransform(0, 3));
        dc.DrawGeometry(CapBlack, new Pen(CapBlack, 6), cross);
        dc.Pop();
        dc.DrawGeometry(palette.ThumbFace, new Pen(palette.SocketEdge, 2), cross);
    }
}
