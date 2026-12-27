using System.Windows.Media;

namespace PadPal;

internal sealed partial class PadPreview
{
    private static readonly Geometry PlayStationLogo = Geometry.Parse(
        "M10 0 C12.8 .55 16.7 1.65 18.6 2.55 C21.4 3.85 22.2 5.3 22.2 8.6 " +
        "C22.2 12.1 20.25 13.45 16.85 11.85 V5.1 C16.85 3.6 15.05 3.2 15.05 4.65 V22 L10 20.4Z " +
        "M8.8 11.1 L1.95 13.55 C-.7 14.55 -.55 16.15 1.7 17.05 " +
        "Q4.7 18.25 8.8 18.55 V16.55 L6.35 16.45 C4.95 16.3 4.85 15.7 6.05 15.25 L8.8 14.25Z " +
        "M16.25 14.4 Q21.3 12.45 26.85 14.25 C30.9 15.55 30.9 17.1 27.1 18.5 L16.25 22.35 " +
        "V19.35 L23.85 16.65 C25.5 16 24.15 15.4 22.35 15.55 Q21 15.6 19.9 16.05 L16.25 17.35Z");

    private static readonly Geometry SenseGuideOutline = Geometry.Combine(PlayStationLogo,
        PlayStationLogo.GetWidenedPathGeometry(new Pen(Brushes.Black, 2.7) { LineJoin = PenLineJoin.Round }),
        GeometryCombineMode.Union, null);

    private static System.Windows.Shapes.Path? PlayStationIcon(string id) => id switch
    {
        "Y" => Icon("M13 2 L25 23 H1Z", 26, 26, 2.6),
        "B" => Icon("M2.5 13 A10.5 10.5 0 1 1 23.5 13 A10.5 10.5 0 1 1 2.5 13Z", 26, 26, 2.8),
        "X" => Icon("M3.5 3.5 H22.5 V22.5 H3.5Z", 26, 26, 2.6),
        "A" => Icon("M4 4 L22 22 M4 22 L22 4", 26, 26, 3),
        "Guide" => new()
        {
            Width = 21, Height = 16, Stretch = Stretch.Uniform, StrokeThickness = 0,
            Data = PlayStationLogo
        },
        _ => null
    };

    private static void DrawSplitDirection(DrawingContext dc, int angle, SolidColorBrush accent, bool down,
        bool active, bool focused, Brush on, Diagram style)
    {
        dc.PushTransform(new RotateTransform(angle, 21, 21));
        Geometry key;
        if (style.LightKeys)
        {
            key = Geometry.Parse("M12 2 Q21 1 30 2 Q36 3 36 10 L35 26 Q35 29 32 32 L24 40 Q21 43 18 40 " +
                "L10 32 Q7 29 7 26 L6 10 Q6 3 12 2Z");
            dc.DrawGeometry(style.Palette.KeyFace, new Pen(Solid("737786"), 2.5), key);
            dc.DrawGeometry(null, new Pen(Brushes.White, 1.2), Geometry.Parse("M9 22 V11 Q9 5 14 5 H28 Q33 5 33 11 V22"));
            if (!down) dc.DrawGeometry(Solid("828794"), null, Geometry.Parse("M16 17 L21 12 26 17Z"));
        }
        else
        {
            key = Geometry.Parse("M11 2 H31 Q36 2 36 7 V27 Q36 30 33 33 L24 41 Q21 44 18 41 " +
                "L9 33 Q6 30 6 27 V7 Q6 2 11 2Z");
            dc.DrawGeometry(Gradient("353639", "1E1F21"), new Pen(CapBlack, 3.7), key);
            if (!down) dc.DrawGeometry(null, new Pen(Gradient("696A6D", "28292C"), 1.5),
                Geometry.Parse("M9 28 V8 Q9 5 12 5 H30 Q33 5 33 8 V28"));
            dc.DrawGeometry(Solid("393A3E"), null, Geometry.Parse("M14 -6 L21 -13 28 -6Z"));
        }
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
}
