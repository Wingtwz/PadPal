public static partial class ControllerDiagnostic
{
    [UnmanagedFunctionPointer(CallingConvention.Cdecl)]
    private delegate byte WaitEventFn(IntPtr eventBuffer, int timeoutMilliseconds);
    [UnmanagedFunctionPointer(CallingConvention.Cdecl)]
    private delegate byte RumbleJoystickFn(IntPtr joystick, ushort lowFrequency, ushort highFrequency, uint milliseconds);
    [UnmanagedFunctionPointer(CallingConvention.Cdecl)]
    private delegate byte ClearErrorFn();

    private static void PlayDesktopPulse(Sdl sdl, Device device, RumbleJoystickFn rumble, ClearErrorFn clearError)
    {
        clearError();
        bool accepted = rumble(device.Joystick, 0xA000, 0xA000, 200) != 0;
        string error = accepted ? null : Utf8(sdl.Error());
        Console.WriteLine("Rumble | {0} | {1}", Utf8(sdl.Name(device.Joystick)),
            accepted ? "SDL accepted the pulse" :
            string.IsNullOrEmpty(error) ? "SDL rejected the pulse without an error message" : error);
    }

    private sealed class Binding
    {
        public string Control;
        public ushort[] Keys;
        public bool Hold;
        public uint MouseButtonDown;
    }

    private sealed class StickMapping
    {
        public int HorizontalAxis;
        public double DeadZone, Speed;
        public double Acceleration = 1;

        public double Rate(short value)
        {
            double normalized = value / (value < 0 ? 32768.0 : 32767.0);
            double travel = Math.Max(0, Math.Abs(normalized) - DeadZone) / (1 - DeadZone);
            return Math.Sign(normalized) * Math.Pow(travel, Acceleration) * Speed;
        }
    }

    private sealed class AgentProfile
    {
        public string Device, Shift;
        public bool StartsOn, DedicatedSticks, ShiftEnabled;
        public bool SuspendInForeground;
        public StickMapping Cursor, Scroll;
        public readonly List<string> Toggle = new List<string>();
        public readonly Dictionary<string, Binding> Desktop = new Dictionary<string, Binding>();
        public readonly Dictionary<string, Binding> ShiftMap = new Dictionary<string, Binding>();
        public readonly HashSet<string> Controls = new HashSet<string>();
        public readonly HashSet<string> SuspendExecutables = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
    }

    private static System.Xml.XmlElement ProfileElement(System.Xml.XmlNode node,
        string name, params string[] attributes)
    {
        var element = node as System.Xml.XmlElement;
        if (element == null || element.Name != name || element.Attributes.Count != attributes.Length)
            throw new FormatException("Invalid profile element: " + name);
        foreach (string attribute in attributes)
            if (string.IsNullOrWhiteSpace(element.GetAttribute(attribute)))
                throw new FormatException("Missing " + attribute + " in " + name);
        return element;
    }

    private static string ReadControl(AgentProfile profile, string control)
    {
        const string pattern = @"\A(?:pad:[a-z0-9_]+|button:[0-9]{1,3}|(?:axis:[0-9]{1,3}|padaxis:[a-z0-9_]+):[+-]|hat:[0-9]{1,3}:(?:up|down|left|right))\z";
        if (!System.Text.RegularExpressions.Regex.IsMatch(control, pattern))
            throw new FormatException("Invalid control: " + control);
        string[] parts = control.Split(':');
        if (profile.DedicatedSticks &&
            (parts[0] == "axis" || (parts[0] == "padaxis" && parts[1] != "lefttrigger" && parts[1] != "righttrigger")))
            throw new FormatException("Stick axes are reserved for the cursor and scrolling. Control: " + control);
        if (parts[0] == "button" || parts[0] == "axis" || parts[0] == "hat")
            control = parts[0] + ":" + int.Parse(parts[1]) + (parts.Length == 3 ? ":" + parts[2] : "");
        profile.Controls.Add(control);
        return control;
    }

    private static double ReadDecimal(System.Xml.XmlElement element, string attribute, double min, double max)
    {
        double value;
        if (!double.TryParse(element.GetAttribute(attribute), System.Globalization.NumberStyles.AllowDecimalPoint,
            System.Globalization.CultureInfo.InvariantCulture, out value) || !(value >= min && value <= max))
            throw new FormatException("Value out of range for " + attribute + " in " + element.Name);
        return value;
    }

    private static StickMapping ReadStickMapping(System.Xml.XmlNode node)
    {
        var element = (System.Xml.XmlElement)node;
        bool accelerated = element.HasAttribute("acceleration");
        ProfileElement(node, node.Name, accelerated
            ? new[] { "stick", "deadZone", "speed", "acceleration" } : new[] { "stick", "deadZone", "speed" });
        string stick = element.GetAttribute("stick");
        if (element.HasChildNodes || (stick != "left" && stick != "right"))
            throw new FormatException(node.Name + " requires a left or right stick and must have no child elements.");
        return new StickMapping {
            HorizontalAxis = stick == "left" ? 0 : 2,
            DeadZone = ReadDecimal(element, "deadZone", 0, 0.95),
            Speed = ReadDecimal(element, "speed", 0.1, node.Name == "cursor" ? 5000 : 60),
            Acceleration = accelerated ? ReadDecimal(element, "acceleration", 1, 4) : 1
        };
    }

    private static ushort ReadKey(string key)
    {
        key = key.Trim().ToUpperInvariant();
        if (key.Length == 1 && ((key[0] >= 'A' && key[0] <= 'Z') || (key[0] >= '0' && key[0] <= '9')))
            return key[0];
        int number;
        if (key.StartsWith("F", StringComparison.Ordinal) &&
            int.TryParse(key.Substring(1), out number) && number >= 1 && number <= 24)
            return (ushort)(0x6F + number);
        switch (key)
        {
            case "ALT": return 0xA4;
            case "CTRL": return 0xA2;
            case "SHIFT": return 0xA0;
            case "WIN": return 0x5B;
            case "TAB": return 0x09;
            case "SPACE": return 0x20;
            case "ENTER": return 0x0D;
            case "ESC": return 0x1B;
            case "BACKSPACE": return 0x08;
            case "LEFT": return 0x25;
            case "UP": return 0x26;
            case "RIGHT": return 0x27;
            case "DOWN": return 0x28;
            case "DELETE": return 0x2E;
            default: throw new FormatException("Invalid key: " + key);
        }
    }

    private static AgentProfile LoadAgentProfile(string path, bool validateOnly = false)
    {
        var xml = new System.Xml.XmlDocument { XmlResolver = null };
        var settings = new System.Xml.XmlReaderSettings { DtdProcessing = System.Xml.DtdProcessing.Prohibit,
            IgnoreComments = true, IgnoreWhitespace = true };
        using (var reader = System.Xml.XmlReader.Create(path, settings)) xml.Load(reader);
        bool dedicated = xml.DocumentElement != null && xml.DocumentElement.HasAttribute("dedicatedSticks");
        var root = ProfileElement(xml.DocumentElement, "profile", dedicated
            ? new[] { "desktopOnStart", "device", "dedicatedSticks" } : new[] { "desktopOnStart", "device" });
        var profile = new AgentProfile { Device = root.GetAttribute("device") };
        if (dedicated && !bool.TryParse(root.GetAttribute("dedicatedSticks"), out profile.DedicatedSticks))
            throw new FormatException("dedicatedSticks must be true or false.");
        if (!bool.TryParse(root.GetAttribute("desktopOnStart"), out profile.StartsOn))
            throw new FormatException("desktopOnStart must be true or false.");

        var sections = new HashSet<string>();
        foreach (System.Xml.XmlNode section in root.ChildNodes)
        {
            if (!sections.Add(section.Name)) throw new FormatException("Duplicate section: " + section.Name);
            switch (section.Name)
            {
                case "foregroundSuspension":
                    var suspension = ProfileElement(section, "foregroundSuspension", "enabled");
                    if (!bool.TryParse(suspension.GetAttribute("enabled"), out profile.SuspendInForeground))
                        throw new FormatException("Foreground suspension enabled must be true or false.");
                    foreach (System.Xml.XmlNode node in suspension.ChildNodes)
                    {
                        var executable = ProfileElement(node, "executable", "name");
                        string name = executable.GetAttribute("name").Trim();
                        if (executable.HasChildNodes || name.Length <= 4 ||
                            !name.EndsWith(".exe", StringComparison.OrdinalIgnoreCase) ||
                            name.IndexOfAny(System.IO.Path.GetInvalidFileNameChars()) != -1)
                            throw new FormatException("Enter an executable file name such as game.exe: " + name);
                        profile.SuspendExecutables.Add(name);
                    }
                    if (profile.SuspendInForeground && profile.SuspendExecutables.Count == 0)
                        throw new FormatException("Add at least one executable to enable foreground suspension.");
                    break;
                case "toggle":
                    ProfileElement(section, "toggle");
                    foreach (System.Xml.XmlNode node in section.ChildNodes)
                    {
                        var element = ProfileElement(node, "control", "id");
                        string control = ReadControl(profile, element.GetAttribute("id"));
                        if (element.HasChildNodes || profile.Toggle.Contains(control))
                            throw new FormatException("Invalid or duplicate Desktop shortcut control: " + control);
                        profile.Toggle.Add(control);
                    }
                    break;
                case "shift":
                    var shift = (System.Xml.XmlElement)section;
                    profile.ShiftEnabled = true;
                    if (shift.HasAttribute("enabled"))
                    {
                        if (!bool.TryParse(shift.GetAttribute("enabled"), out profile.ShiftEnabled))
                            throw new FormatException("Shift enabled must be true or false.");
                        ProfileElement(section, "shift", shift.HasAttribute("control")
                            ? new[] { "enabled", "control" } : new[] { "enabled" });
                    }
                    else ProfileElement(section, "shift", "control");
                    if (shift.HasAttribute("control")) profile.Shift = ReadControl(profile, shift.GetAttribute("control"));
                    if (shift.HasChildNodes || (profile.ShiftEnabled && profile.Shift == null) ||
                        (profile.Shift != null && !profile.Shift.StartsWith("pad:") && !profile.Shift.StartsWith("button:")))
                        throw new FormatException("Choose a button to hold for Shift.");
                    break;
                case "desktop":
                case "shiftMap":
                    ProfileElement(section, section.Name);
                    var map = section.Name == "desktop" ? profile.Desktop : profile.ShiftMap;
                    foreach (System.Xml.XmlNode node in section.ChildNodes)
                    {
                        if (section.Name == "desktop" && (node.Name == "leftStickMouse" || node.Name == "cursor"))
                        {
                            if (profile.Cursor != null) throw new FormatException("Duplicate cursor mapping.");
                            if (node.Name == "cursor") profile.Cursor = ReadStickMapping(node);
                            else
                            {
                                if (ProfileElement(node, "leftStickMouse").HasChildNodes)
                                    throw new FormatException("leftStickMouse must be empty.");
                                profile.Cursor = new StickMapping { HorizontalAxis = 0, DeadZone = 0.2, Speed = 900 };
                            }
                            continue;
                        }
                        if (section.Name == "desktop" && node.Name == "scroll")
                        {
                            if (profile.Scroll != null) throw new FormatException("Duplicate scroll mapping.");
                            profile.Scroll = ReadStickMapping(node);
                            continue;
                        }
                        if (node.Name == "keyboard")
                        {
                            var keyboard = ProfileElement(node, "keyboard", "control");
                            string button = ReadControl(profile, keyboard.GetAttribute("control"));
                            if (keyboard.HasChildNodes || map.ContainsKey(button))
                                throw new FormatException("Invalid or duplicate binding: " + button);
                            if (!validateOnly)
                                throw new NotSupportedException("The on-screen keyboard requires the native Rust agent.");
                            map.Add(button, new Binding { Control = button });
                            continue;
                        }
                        if (node.Name == "leftClick" || node.Name == "rightClick")
                        {
                            var click = ProfileElement(node, node.Name, "control");
                            string button = ReadControl(profile, click.GetAttribute("control"));
                            if (click.HasChildNodes || map.ContainsKey(button))
                                throw new FormatException("Invalid or duplicate binding: " + button);
                            map.Add(button, new Binding { Control = button,
                                MouseButtonDown = node.Name == "leftClick" ? 0x0002u : 0x0008u });
                            continue;
                        }
                        var element = ProfileElement(node, "bind", "control", "keys", "mode");
                        string control = ReadControl(profile, element.GetAttribute("control"));
                        string mode = element.GetAttribute("mode");
                        if (element.HasChildNodes || (mode != "tap" && mode != "hold") || map.ContainsKey(control))
                            throw new FormatException("Invalid or duplicate binding: " + control);
                        ushort[] keys = Array.ConvertAll(element.GetAttribute("keys").Split('+'), ReadKey);
                        if (new HashSet<ushort>(keys).Count != keys.Length)
                            throw new FormatException("Duplicate keys in the binding for " + control);
                        map.Add(control, new Binding { Control = control, Keys = keys, Hold = mode == "hold" });
                    }
                    break;
                default:
                    throw new FormatException("Unknown section: " + section.Name);
            }
        }
        if (profile.Toggle.Count < 2 || profile.Toggle.Contains(profile.Shift))
            throw new FormatException("The Desktop shortcut needs at least two different controls. Do not include the Shift button.");
        if (!sections.Contains("shift") && profile.ShiftMap.Count != 0)
            throw new FormatException("The Shift map requires Shift settings.");
        if (profile.DedicatedSticks && (profile.Cursor == null || profile.Scroll == null ||
            profile.Cursor.HorizontalAxis == profile.Scroll.HorizontalAxis))
            throw new FormatException("Use one stick for the cursor and the other for scrolling.");
        foreach (string control in profile.Controls)
            if ((profile.Toggle.Contains(control) || profile.Shift == control) &&
                (profile.Desktop.ContainsKey(control) || profile.ShiftMap.ContainsKey(control)))
                throw new FormatException("Control reserved for switching layers: " + control);
        if (!profile.ShiftEnabled)
            profile.Controls.RemoveWhere(control => !profile.Toggle.Contains(control) && !profile.Desktop.ContainsKey(control));
        return profile;
    }

    public static void ValidateAgentProfile(string path)
    {
        LoadAgentProfile(path, true);
        Console.WriteLine("Valid profile: " + path);
    }

    private sealed class ControlReader
    {
        public string Id;
        public Func<bool> IsDown;
    }

    private static Func<bool> ResolveControl(Sdl sdl, Device device, string control)
    {
        string[] parts = control.Split(':');
        var stick = device.Joystick;
        var pad = device.Gamepad;
        int index;
        switch (parts[0])
        {
            case "button":
                index = int.Parse(parts[1]);
                if (index < sdl.Buttons(stick)) return () => sdl.Button(stick, index) != 0;
                break;
            case "hat":
                index = int.Parse(parts[1]);
                int mask = 1 << Array.IndexOf(new[] { "up", "right", "down", "left" }, parts[2]);
                if (index < sdl.Hats(stick)) return () => (sdl.Hat(stick, index) & mask) != 0;
                break;
            case "axis":
                index = int.Parse(parts[1]);
                if (index < sdl.Axes(stick)) return AxisControl(() => sdl.Axis(stick, index), parts[2]);
                break;
            case "pad":
                index = NamedControl(sdl.PadButtonName.Invoke, parts[1]);
                if (pad != IntPtr.Zero && index >= 0 && sdl.HasPadButton(pad, index) != 0)
                    return () => sdl.PadButton(pad, index) != 0;
                break;
            case "padaxis":
                index = NamedControl(sdl.PadAxisName.Invoke, parts[1]);
                if (pad != IntPtr.Zero && index >= 0 && sdl.HasPadAxis(pad, index) != 0)
                    return AxisControl(() => sdl.PadAxis(pad, index), parts[2]);
                break;
        }
        return null;
    }

    private static int NamedControl(Func<int, IntPtr> name, string expected)
    {
        for (int i = 0; ; i++)
        {
            IntPtr value = name(i);
            if (value == IntPtr.Zero) return -1;
            if (Utf8(value) == expected) return i;
        }
    }

    private static Func<bool> AxisControl(Func<short> read, string direction)
    {
        bool down = false;
        int sign = direction == "+" ? 1 : -1;
        return () => down = read() * sign >= (down ? 12000 : 16000);
    }

    private sealed class KeyboardOutput
    {
        private readonly List<ushort> down = new List<ushort>();
        private readonly Action<ushort, bool> send;
        public KeyboardOutput(Action<ushort, bool> sendKey) { send = sendKey; }

        public void Apply(List<ushort> desired)
        {
            for (int i = down.Count - 1; i >= 0; i--)
            {
                ushort key = down[i];
                if (desired.Contains(key)) continue;
                send(key, false);
                down.RemoveAt(i);
            }
            foreach (ushort key in desired)
            {
                if (down.Contains(key)) continue;
                send(key, true);
                down.Add(key);
            }
        }

        public void Tap(List<ushort> held, ushort[] keys)
        {
            var desired = new List<ushort>(held);
            desired.AddRange(keys);
            Apply(desired);
            Apply(held);
        }

        public void Release()
        {
            Exception failure = null;
            for (int i = down.Count - 1; i >= 0; i--)
            {
                try { send(down[i], false); down.RemoveAt(i); }
                catch (InvalidOperationException error) { failure = error; }
            }
            if (failure != null) throw failure;
        }
    }

    private sealed class MapEngine
    {
        private readonly AgentProfile profile;
        private readonly KeyboardOutput output;
        private readonly Action<uint> click;
        private readonly List<Binding> activeHolds = new List<Binding>();
        private HashSet<string> previous;
        private bool toggleLatched;
        private double? toggleStartedAt;
        private bool desktopOn;

        public MapEngine(AgentProfile profile, KeyboardOutput output, Action<uint> click)
        {
            this.profile = profile;
            this.output = output;
            this.click = click;
            desktopOn = profile.StartsOn;
        }

        public void Reset()
        {
            previous = null;
            toggleStartedAt = null;
            activeHolds.Clear();
            output.Release();
        }

        public bool Update(HashSet<string> down, bool suspended, double now, out bool desktopChanged,
            bool foregroundSuspended = false)
        {
            desktopChanged = false;
            suspended |= foregroundSuspended;
            if (previous == null)
            {
                output.Release();
                previous = down;
                toggleLatched = profile.Toggle.Exists(down.Contains);
                return false;
            }

            bool shortcutPressed = profile.Toggle.Exists(down.Contains);
            if (foregroundSuspended || !shortcutPressed) toggleLatched = shortcutPressed;
            if (toggleLatched || !profile.Toggle.TrueForAll(down.Contains))
                toggleStartedAt = null;
            else
            {
                if (!toggleStartedAt.HasValue)
                {
                    toggleStartedAt = now;
                    Console.WriteLine("Desktop shortcut detected; hold for 1 second.");
                }
                if (now - toggleStartedAt.Value >= 1.0)
                {
                    toggleLatched = true;
                    desktopOn = !desktopOn;
                    desktopChanged = true;
                    Console.WriteLine("Desktop: " + (desktopOn ? "on" : "off"));
                }
            }

            bool shift = profile.ShiftEnabled && down.Contains(profile.Shift);
            var taps = new List<Binding>();
            activeHolds.RemoveAll(binding => !down.Contains(binding.Control) ||
                binding != FindBinding(binding.Control, shift, suspended));
            foreach (string control in down)
            {
                if (previous.Contains(control)) continue;
                Binding binding = FindBinding(control, shift, suspended);
                if (binding == null) continue;
                if (binding.Hold) activeHolds.Add(binding);
                else taps.Add(binding);
            }
            var held = new List<ushort>();
            foreach (Binding binding in activeHolds) held.AddRange(binding.Keys);
            output.Apply(held);
            foreach (Binding binding in taps)
            {
                if (binding.MouseButtonDown != 0) click(binding.MouseButtonDown);
                else output.Tap(held, binding.Keys);
            }
            previous = down;
            return desktopOn && !suspended;
        }

        private Binding FindBinding(string control, bool shift, bool suspended)
        {
            Binding binding;
            if (shift) return profile.ShiftMap.TryGetValue(control, out binding) ? binding : null;
            if (desktopOn && !suspended && profile.Desktop.TryGetValue(control, out binding)) return binding;
            return null;
        }
    }

    private sealed class ForegroundSuspension
    {
        private readonly AgentProfile profile;
        private uint previousProcess;
        private bool suspended;

        public ForegroundSuspension(AgentProfile profile) { this.profile = profile; }

        public bool Update()
        {
            if (!profile.SuspendInForeground) return false;
            IntPtr window = GetForegroundWindow();
            uint id = 0;
            if (window != IntPtr.Zero) GetWindowThreadProcessId(window, out id);
            if (previousProcess == id) return suspended;
            previousProcess = id;
            string executable = null;
            if (id != 0)
            {
                try
                {
                    using (Process process = Process.GetProcessById((int)id))
                        executable = process.ProcessName + ".exe";
                }
                catch (ArgumentException) { }
                catch (InvalidOperationException) { }
                catch (Win32Exception) { }
            }
            bool matches = profile.SuspendExecutables.Contains(executable);
            if (suspended != matches)
                Console.WriteLine(matches ? "Desktop suspended: foreground executable is " + executable
                    : "Desktop foreground suspension ended; restoring the manual state.");
            suspended = matches;
            return suspended;
        }
    }

    private sealed class AgentKeyOutputException : InvalidOperationException
    {
        public AgentKeyOutputException(int error) : base("SendInput: Win32 error " + error) { }
    }

    private static void SendAgentKey(ushort key, bool pressed)
    {
        uint flags = pressed ? 0u : 2u;
        if (key == 0x5B || key == 0x2E || (key >= 0x25 && key <= 0x28)) flags |= 1;
        var input = new Input { Type = 1, Payload = new InputPayload {
            Keyboard = new KeyboardInput { Key = key, Flags = flags } } };
        if (SendInput(1, new[] { input }, Marshal.SizeOf(typeof(Input))) != 1)
            throw new AgentKeyOutputException(Marshal.GetLastWin32Error());
    }

    private sealed class StickMotion
    {
        private double remainingX, remainingY;

        public void Reset() { remainingX = remainingY = 0; }

        public bool Read(Sdl sdl, Device device, StickMapping mapping, double elapsed, out int x, out int y)
        {
            double rateX = mapping.Rate(sdl.PadAxis(device.Gamepad, mapping.HorizontalAxis));
            double rateY = mapping.Rate(sdl.PadAxis(device.Gamepad, mapping.HorizontalAxis + 1));
            remainingX = rateX == 0 ? 0 : remainingX + rateX * elapsed;
            remainingY = rateY == 0 ? 0 : remainingY + rateY * elapsed;
            x = (int)remainingX;
            y = (int)remainingY;
            remainingX -= x;
            remainingY -= y;
            return rateX != 0 || rateY != 0;
        }
    }

    private static void AgentClick(Input[] events, uint down)
    {
        uint up = down == 0x0002 ? 0x0004u : 0x0010u;
        events[0] = new Input { Mouse = new MouseInput { Flags = down } };
        events[1] = new Input { Mouse = new MouseInput { Flags = up } };
        SendMouse(events, 2);
    }

    private static void AgentScroll(Input[] events, uint flag, int steps)
    {
        if (steps == 0) return;
        events[0] = new Input { Mouse = new MouseInput { Flags = flag, Data = unchecked((uint)(steps * 120)) } };
        SendMouse(events, 1);
    }

    private static List<uint> AgentDevices(Sdl sdl)
    {
        int count;
        IntPtr ids = sdl.Devices(out count);
        if (ids == IntPtr.Zero) throw new InvalidOperationException("SDL_GetJoysticks: " + Utf8(sdl.Error()));
        try
        {
            var result = new List<uint>(count);
            for (int i = 0; i < count; i++) result.Add(unchecked((uint)Marshal.ReadInt32(ids, i * sizeof(uint))));
            return result;
        }
        finally { sdl.Free(ids); }
    }

    public static void RunAgent(string dll, string profilePath, bool suspended, int seconds, bool managed = false,
        string launcherPath = null)
    {
        AgentProfile profile = LoadAgentProfile(profilePath);
        using (var mutex = new Mutex(false, @"Local\DesktopController.ResidentAgent"))
        {
            bool owns;
            try { owns = mutex.WaitOne(0); }
            catch (AbandonedMutexException) { owns = true; }
            if (!owns) throw new InvalidOperationException("An agent is already running in this session.");
            try
            {
                using (var stop = managed ? new EventWaitHandle(false, EventResetMode.ManualReset, ManagedStopName) : null)
                using (var vibrationTest = managed ? new EventWaitHandle(false, EventResetMode.AutoReset, VibrationTestName) : null)
                    RunAgentWithSdl(dll, profile, suspended, seconds, stop, vibrationTest, launcherPath);
            }
            finally { mutex.ReleaseMutex(); }
        }
    }

    private static void RunAgentWithSdl(string dll, AgentProfile profile, bool suspended, int seconds,
        EventWaitHandle managedStop, EventWaitHandle vibrationTest, string launcherPath)
    {
        IntPtr module = LoadLibraryEx(dll, IntPtr.Zero, 0x900);
        if (module == IntPtr.Zero)
            throw new InvalidOperationException("Could not load SDL3: " + new Win32Exception().Message);
        try
        {
            var sdl = new Sdl(module);
            int version = sdl.Version();
            if (version / 1000000 != 3) throw new InvalidOperationException("The selected DLL must be SDL3.");
            var wait = Sdl.Bind<WaitEventFn>(module, "SDL_WaitEventTimeout");
            var rumble = Sdl.Bind<RumbleJoystickFn>(module, "SDL_RumbleJoystick");
            var clearError = Sdl.Bind<ClearErrorFn>(module, "SDL_ClearError");
            sdl.Hint("SDL_JOYSTICK_ALLOW_BACKGROUND_EVENTS", "1");
            if (sdl.Init(0x2000) == 0)
                throw new InvalidOperationException("SDL_Init: " + Utf8(sdl.Error()));
            Console.WriteLine("SDL {0}.{1}.{2} | {3}", version / 1000000, version / 1000 % 1000, version % 1000, dll);
            using (Process process = Process.GetCurrentProcess())
                Console.WriteLine("Agent PID: {0} | started {1}", process.Id, process.StartTime.ToUniversalTime().Ticks);
            if (launcherPath != null) Console.WriteLine("Agent launcher: " + launcherPath);
            try { MonitorAgent(sdl, wait, device => PlayDesktopPulse(sdl, device, rumble, clearError),
                profile, suspended, seconds, managedStop, vibrationTest); }
            finally { sdl.Quit(); }
        }
        finally { FreeLibrary(module); }
    }

    private static void MonitorAgent(Sdl sdl, WaitEventFn wait, Action<Device> pulse, AgentProfile profile,
        bool suspended, int seconds, EventWaitHandle managedStop, EventWaitHandle vibrationTest)
    {
        var mouseEvents = new Input[2];
        var engine = new MapEngine(profile, new KeyboardOutput(SendAgentKey), down => AgentClick(mouseEvents, down));
        var foreground = new ForegroundSuspension(profile);
        var cursorMotion = new StickMotion();
        var scrollMotion = new StickMotion();
        var readers = new List<ControlReader>();
        var rejected = new HashSet<uint>();
        var clock = Stopwatch.StartNew();
        double lastUpdate = 0;
        bool keyboardBlocked = false;
        var eventBuffer = Marshal.AllocHGlobal(128);
        using (var stop = new ManualResetEvent(false))
        using (var capture = new Mutex(false, CaptureName))
        {
            ConsoleCancelEventHandler cancel = (sender, args) => { args.Cancel = true; stop.Set(); };
            Console.CancelKeyPress += cancel;
            Device device = null;
            uint connected = 0;
            try
            {
                Console.WriteLine("Agent running. Press Ctrl+C to exit. Desktop: " +
                    (suspended ? "suspended" : profile.StartsOn ? "on" : "off"));
                while (!stop.WaitOne(0) && (managedStop == null || !managedStop.WaitOne(0)) &&
                    (seconds == 0 || clock.Elapsed.TotalSeconds < seconds))
                {
                    sdl.Pump();
                    sdl.FlushEvents(0, 0xFFFF);
                    var ids = AgentDevices(sdl);
                    rejected.RemoveWhere(id => !ids.Contains(id));
                    if (device != null && !ids.Contains(connected))
                    {
                        Close(sdl, device);
                        device = null;
                        ResetAgentInput(engine);
                        cursorMotion.Reset();
                        scrollMotion.Reset();
                        Console.WriteLine("Controller disconnected.");
                    }
                    if (device == null)
                        device = FindAgentDevice(sdl, ids, profile, rejected, readers, out connected);
                    if (vibrationTest != null && vibrationTest.WaitOne(0))
                    {
                        if (device != null) pulse(device);
                        else Console.WriteLine("Rumble | No active controller");
                    }
                    double now = clock.Elapsed.TotalSeconds;
                    bool moving = false;
                    bool desktopEnabled = false;
                    bool accessDenied;
                    if (device != null && AgentInputAvailable(capture) &&
                        InputDesktop(out accessDenied) == "Default" && SessionLockState() == 1)
                    {
                        var down = new HashSet<string>();
                        foreach (ControlReader reader in readers)
                            if (reader.IsDown()) down.Add(reader.Id);
                        bool desktopChanged = false;
                        try
                        {
                            desktopEnabled = engine.Update(down, suspended, now, out desktopChanged, foreground.Update());
                            keyboardBlocked = false;
                        }
                        catch (AgentKeyOutputException error)
                        {
                            if (!keyboardBlocked) Console.Error.WriteLine(error.Message);
                            keyboardBlocked = true;
                            ResetAgentInput(engine);
                        }
                        if (desktopChanged) pulse(device);
                        double elapsed = Math.Min(now - lastUpdate, 0.016);
                        if (desktopEnabled && profile.Cursor != null)
                        {
                            int x, y;
                            moving = cursorMotion.Read(sdl, device, profile.Cursor, elapsed, out x, out y);
                            if (x != 0 || y != 0)
                            {
                                mouseEvents[0] = new Input { Mouse = new MouseInput { X = x, Y = y, Flags = 1 } };
                                SendMouse(mouseEvents, 1);
                            }
                        }
                        if (desktopEnabled && profile.Scroll != null)
                        {
                            int x, y;
                            moving |= scrollMotion.Read(sdl, device, profile.Scroll, elapsed, out x, out y);
                            AgentScroll(mouseEvents, 0x1000, x);
                            AgentScroll(mouseEvents, 0x0800, -y);
                        }
                    }
                    else ResetAgentInput(engine);
                    if (!desktopEnabled)
                    {
                        cursorMotion.Reset();
                        scrollMotion.Reset();
                    }
                    lastUpdate = now;
                    wait(eventBuffer, moving ? 8 : 100);
                }
            }
            finally
            {
                try { ResetAgentInput(engine); }
                finally
                {
                    if (device != null) Close(sdl, device);
                    Console.CancelKeyPress -= cancel;
                    Marshal.FreeHGlobal(eventBuffer);
                }
            }
        }
    }

    private static bool AgentInputAvailable(Mutex capture)
    {
        try { if (!capture.WaitOne(0)) return false; }
        catch (AbandonedMutexException) { }
        capture.ReleaseMutex();
        return true;
    }

    private static void ResetAgentInput(MapEngine engine)
    {
        // Windows can deny key-up events while a protected desktop is active.
        // KeyboardOutput retains failed releases and retries on the next update.
        try { engine.Reset(); }
        catch (InvalidOperationException) { }
    }

    private static Device FindAgentDevice(Sdl sdl, List<uint> ids, AgentProfile profile, HashSet<uint> rejected,
        List<ControlReader> readers, out uint connected)
    {
        connected = 0;
        foreach (uint id in ids)
        {
            if (rejected.Contains(id)) continue;
            IntPtr stick = sdl.Open(id);
            if (stick == IntPtr.Zero) continue;
            var device = new Device { Joystick = stick };
            bool accepted = false;
            try
            {
                string name = Utf8(sdl.Name(stick));
                if (profile.Device != "*" && name.IndexOf(profile.Device, StringComparison.OrdinalIgnoreCase) < 0)
                {
                    Console.WriteLine("[{0}] {1}: controller name does not match the profile filter '{2}'.", id, name, profile.Device);
                    rejected.Add(id);
                    continue;
                }
                if (sdl.IsPad(id) != 0) device.Gamepad = sdl.OpenPad(id);
                if (!HasAgentStick(sdl, device, profile.Cursor) || !HasAgentStick(sdl, device, profile.Scroll))
                {
                    Console.Error.WriteLine("[{0}] {1}: the profile requires an unavailable SDL stick.", id, name);
                    rejected.Add(id);
                    continue;
                }
                readers.Clear();
                foreach (string control in profile.Controls)
                {
                    Func<bool> read = ResolveControl(sdl, device, control);
                    if (read != null) readers.Add(new ControlReader { Id = control, IsDown = read });
                    else Console.Error.WriteLine("[{0}] {1}: control unavailable: {2}", id, name, control);
                }
                if (readers.Count != profile.Controls.Count)
                {
                    rejected.Add(id);
                    continue;
                }
                accepted = true;
                connected = id;
                Console.WriteLine("[{0}] Active controller: {1}", id, name);
                return device;
            }
            finally { if (!accepted) Close(sdl, device); }
        }
        return null;
    }

    private static bool HasAgentStick(Sdl sdl, Device device, StickMapping mapping)
    {
        return mapping == null || (device.Gamepad != IntPtr.Zero &&
            sdl.HasPadAxis(device.Gamepad, mapping.HorizontalAxis) != 0 &&
            sdl.HasPadAxis(device.Gamepad, mapping.HorizontalAxis + 1) != 0);
    }
}
