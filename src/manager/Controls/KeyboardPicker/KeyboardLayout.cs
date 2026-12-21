namespace PadPal;

internal record KeyboardKey(int Vk, string Name, string Label, double X, double Y, double Width, double Height, string? Shift = null, string? AltGr = null);

internal static class KeyboardLayout
{
    internal static string? Name(int vk) => vk switch
    {
        >= 48 and <= 57 or >= 65 and <= 90 => ((char)vk).ToString(),
        >= 112 and <= 135 => "F" + (vk - 111),
        8 => "Backspace",
        9 => "Tab",
        12 => "Clear",
        13 => "Enter",
        19 => "Pause",
        20 => "CapsLock",
        27 => "Esc",
        32 => "Space",
        33 => "PageUp",
        34 => "PageDown",
        35 => "End",
        36 => "Home",
        37 => "Left",
        38 => "Up",
        39 => "Right",
        40 => "Down",
        44 => "PrintScreen",
        45 => "Insert",
        46 => "Delete",
        91 => "Win",
        92 => "Win",
        93 => "Apps",
        96 => "NumPad0",
        97 => "NumPad1",
        98 => "NumPad2",
        99 => "NumPad3",
        100 => "NumPad4",
        101 => "NumPad5",
        102 => "NumPad6",
        103 => "NumPad7",
        104 => "NumPad8",
        105 => "NumPad9",
        106 => "Multiply",
        107 => "Add",
        109 => "Subtract",
        110 => "Decimal",
        111 => "Divide",
        144 => "NumLock",
        145 => "ScrollLock",
        160 => "Shift",
        161 => "Shift",
        162 => "Ctrl",
        163 => "Ctrl",
        164 => "Alt",
        165 => "AltGr",
        166 => "BrowserBack",
        167 => "BrowserForward",
        173 => "VolumeMute",
        174 => "VolumeDown",
        175 => "VolumeUp",
        176 => "MediaNextTrack",
        177 => "MediaPreviousTrack",
        178 => "MediaStop",
        179 => "MediaPlayPause",
        186 => "Oem1",
        187 => "OemPlus",
        188 => "OemComma",
        189 => "OemMinus",
        190 => "OemPeriod",
        191 => "Oem2",
        192 => "Oem3",
        219 => "Oem4",
        220 => "Oem5",
        221 => "Oem6",
        222 => "Oem7",
        223 => "Oem8",
        226 => "Oem102",
        _ => null
    };

    internal static List<KeyboardKey> Build(bool english, WindowsKeyboard? input = null, bool? geometry = null)
    {
        input ??= WindowsKeyboard.Current;
        bool iso = geometry ?? input.Iso;
        var keys = new List<KeyboardKey>();
        double x = 0, y = 0;
        void At(double left, double top) { x = left; y = top; }
        void Add(int vk, string? text = null, double w = 1, double h = 1)
        {
            string name = Name(vk) ?? throw new ArgumentOutOfRangeException(nameof(vk));
            keys.Add(new(vk, name, text ?? name, x, y, w, h));
            x += w;
        }
        void Printable(int scan, double width = 1)
        {
            int vk = input.Map(scan);
            string symbol = input.Symbol(scan);
            string shifted = input.Symbol(scan, shift: true);
            string altGr = input.Symbol(scan, altGr: true);
            string? name = Name(vk);
            if (symbol.Length == 0) symbol = name ?? "—";
            if (symbol.Length == 1 && char.IsLower(symbol[0]) && shifted.Length == 1 && char.IsUpper(shifted[0]))
                symbol = shifted;
            keys.Add(new(name == null ? 0 : vk, name ?? "", symbol, x, y, width, 1,
                shifted.Length > 0 && shifted != symbol ? shifted : null,
                altGr.Length > 0 && altGr != symbol ? altGr : null));
            x += width;
        }
        void Row(int first, int last)
        {
            for (int scan = first; scan <= last; scan++) Printable(scan);
        }

        Add(27);
        for (int i = 0; i < 12; i++)
        {
            if (i % 4 == 0) x += i == 0 ? 1 : .5;
            Add(112 + i);
        }
        At(0, 1.3);
        Printable(0x29);
        Row(0x02, 0x0d);
        Add(8, "←", 2);
        At(0, 2.3);
        Add(9, "Tab", 1.5);
        Row(0x10, 0x1b);
        if (iso) Add(13, "↵", 1.5, 2);
        else Printable(0x2b, 1.5);
        At(0, 3.3);
        Add(20, english ? "Caps Lock" : "Bloq Mayús", 1.75);
        Row(0x1e, 0x28);
        if (iso) Printable(0x2b, .75);
        else Add(13, "Enter", 2.25);
        At(0, 4.3);
        Add(160, "Shift", iso ? 1.25 : 2.25);
        if (iso) Printable(0x56);
        Row(0x2c, 0x35);
        Add(161, "Shift", 2.75);
        At(0, 5.3);
        Add(162, "Ctrl", 1.25); Add(91, "Win", 1.25); Add(164, "Alt", 1.25);
        Add(32, english ? "Space" : "Espacio", 6.25);
        Add(165, keys.Any(k => k.AltGr != null) ? "AltGr" : "R Alt", 1.25); Add(92, "Win", 1.25);
        Add(93, english ? "Menu" : "Menú", 1.25); Add(163, "Ctrl", 1.25);

        At(15.35, 0);
        Add(44, english ? "Print\nScreen" : "Impr\nPant");
        Add(145, english ? "Scroll\nLock" : "Bloq\nDespl"); Add(19, english ? "Pause" : "Pausa");
        At(15.35, 1.3);
        Add(45, "Ins"); Add(36, english ? "Home" : "Inicio"); Add(33, english ? "PgUp" : "RePág");
        At(15.35, 2.3);
        Add(46, english ? "Del" : "Supr"); Add(35, english ? "End" : "Fin"); Add(34, english ? "PgDn" : "AvPág");
        At(16.35, 4.3); Add(38, "↑");
        At(15.35, 5.3); Add(37, "←"); Add(40, "↓"); Add(39, "→");

        At(18.7, 1.3);
        Add(144, english ? "Num\nLock" : "Bloq\nNum"); Add(111, "/"); Add(106, "*"); Add(109, "−");
        for (int row = 0; row < 3; row++)
        {
            At(18.7, 2.3 + row);
            for (int i = 7 - 3 * row; i < 10 - 3 * row; i++) Add(96 + i, i.ToString());
            if (row == 0) Add(107, "+", 1, 2);
            if (row == 2) Add(13, "Enter", 1, 2);
        }
        At(18.7, 5.3); Add(96, "0", 2); Add(110, ".");
        At(0, 6.6);
        for (int i = 124; i <= 135; i++) Add(i);
        At(12.35, 6.6);
        foreach (var (vk, text) in new (int, string)[] {
            (166,"←"), (167,"→"), (177,"|◀"), (179,"▶Ⅱ"), (178,"■"), (176,"▶|"),
            (173,english ? "Mute" : "Sil."), (174,"Vol−"), (175,"Vol+") })
            Add(vk, text, 1.15);
        return keys;
    }
}
