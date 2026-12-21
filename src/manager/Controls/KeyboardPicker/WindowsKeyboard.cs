using System.Globalization;
using System.Runtime.InteropServices;

namespace PadPal;

// HKL belongs to the thread receiving keyboard input. Never activate another layout.
internal sealed class WindowsKeyboard(nint handle)
{
    internal static WindowsKeyboard Current => new(GetKeyboardLayout(0));
    internal nint Handle => handle;
    internal string Language
    {
        get
        {
            try { return CultureInfo.GetCultureInfo((int)(handle & 0xffff)).Name; }
            catch (CultureNotFoundException) { return $"HKL {handle:X}"; }
        }
    }

    // Windows exposes the logical layout, not the shape of the attached keyboard.
    // US also maps scan 56 on many machines, even without the physical key.
    internal bool Iso => ((handle >> 16) & 0xffff) != 0x0409 &&
        Map(0x56) != 0 && Symbol(0x56).Length != 0 && Symbol(0x56) != Symbol(0x2b);

    internal int Map(int scan) => (int)MapVirtualKeyExW((uint)scan, 3, handle);

    internal string Symbol(int scan, bool shift = false, bool altGr = false)
    {
        int vk = Map(scan);
        if (vk == 0) return "";
        byte[] state = new byte[256];
        if (shift) state[0x10] = 0x80;
        if (altGr) state[0x11] = state[0x12] = 0x80;
        char[] result = new char[16];
        // Bit 2 preserves the user's pending dead key. A negative count denotes an accent.
        int count = ToUnicodeEx((uint)vk, (uint)scan, state, result, result.Length, 4, handle);
        if (count == 0 || char.IsControl(result[0]) || char.IsWhiteSpace(result[0])) return "";
        return new string(result, 0, count < 0 ? 1 : count);
    }

    [DllImport("user32.dll")]
    private static extern nint GetKeyboardLayout(uint thread);
    [DllImport("user32.dll")]
    private static extern uint MapVirtualKeyExW(uint code, uint type, nint layout);
    [DllImport("user32.dll", CharSet = CharSet.Unicode, ExactSpelling = true)]
    private static extern int ToUnicodeEx(uint vk, uint scan, byte[] state, [Out] char[] buffer,
        int length, uint flags, nint layout);
}
