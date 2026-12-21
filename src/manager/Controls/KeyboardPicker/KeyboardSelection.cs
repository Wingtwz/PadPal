namespace PadPal;

internal enum KeyboardPickerMode { SingleKey, Combination }

internal sealed class KeyboardSelection(KeyboardPickerMode mode)
{
    private static readonly string[] Modifiers = ["Win", "Ctrl", "Alt", "AltGr", "Shift"];
    private readonly List<string> selected = [];
    private readonly HashSet<string> pinned = [];
    internal bool Single => mode == KeyboardPickerMode.SingleKey;
    internal int? Vk { get; private set; }
    internal string Value => string.Join("+", selected);
    internal const int MaxKeys = 5;
    internal bool LimitReached { get; private set; }
    internal bool CanAccept => Single || selected.Count is > 0 and <= MaxKeys;
    internal bool HasModifier(string name) => selected.Contains(name);
    internal bool Highlight(KeyboardKey key) => Single ? Vk == key.Vk : selected.Contains(key.Name);

    internal void Clear()
    {
        LimitReached = false;
        pinned.Clear();
        selected.Clear();
        Vk = null;
    }

    internal void Initialize(IEnumerable<KeyboardKey> keys, string? value, int? vk)
    {
        Clear();
        if (Single) { Vk = vk; return; }
        foreach (var token in (value ?? "").Split('+', StringSplitOptions.TrimEntries | StringSplitOptions.RemoveEmptyEntries))
        {
            // Keep the original order, including OEM keys absent from the current layout.
            var name = keys.FirstOrDefault(k => k.Name.Equals(token, StringComparison.OrdinalIgnoreCase))?.Name
                ?? Enumerable.Range(1, 254).Select(KeyboardLayout.Name)
                    .FirstOrDefault(n => token.Equals(n, StringComparison.OrdinalIgnoreCase)) ?? token;
            if (!selected.Contains(name)) selected.Add(name);
            LimitReached = selected.Count > MaxKeys;
        }
    }

    private void Add(string name)
    {
        if (selected.Contains(name)) return;
        int rank = Array.IndexOf(Modifiers, name);
        int before = rank < 0 ? -1 : selected.FindIndex(n =>
        {
            int other = Array.IndexOf(Modifiers, n);
            return other < 0 || other > rank;
        });
        if (before < 0) selected.Add(name);
        else selected.Insert(before, name);
    }

    internal void Click(KeyboardKey key)
    {
        if (Single) { Vk = key.Vk; return; }
        if (selected.Remove(key.Name)) pinned.Remove(key.Name);
        else if (selected.Count < MaxKeys) { Add(key.Name); pinned.Add(key.Name); }
        else { LimitReached = true; return; }
        LimitReached = selected.Count > MaxKeys;
    }

    internal void Physical(int vk, IEnumerable<int> held)
    {
        if (Single) { Vk = vk; return; }
        // Replace the previous physical chord, retaining keys explicitly added by mouse.

        var names = held.Append(vk).Select(KeyboardLayout.Name).OfType<string>().Distinct().ToList();
        if (names.Contains("AltGr")) names.Remove("Ctrl");
        LimitReached = pinned.Union(names).Count() > MaxKeys;
        if (LimitReached) return;
        selected.RemoveAll(name => !pinned.Contains(name));
        foreach (var name in names) Add(name);
    }
}
