public static partial class ControllerDiagnostic
{
    public const string ManagedStopName = @"Local\DesktopController.ManagedStop";
    public const string VibrationTestName = @"Local\DesktopController.VibrationTest";
    public const string CaptureName = @"Local\DesktopController.ControlCapture";

    public sealed class ControlCapture : IDisposable
    {
        private readonly string filter;
        private readonly bool buttonsOnly, generic, dedicatedSticks;
        private readonly List<ControlReader> readers = new List<ControlReader>();
        private readonly HashSet<string> previous = new HashSet<string>();
        private IntPtr module;
        private Sdl sdl;
        private Device device;
        private uint connected;
        private bool initialized;

        public string Version { get; private set; }
        public string DeviceName { get; private set; }

        public ControlCapture(string dll, string filter, bool buttonsOnly, bool generic)
            : this(dll, filter, buttonsOnly, generic, false) { }

        public ControlCapture(string dll, string filter, bool buttonsOnly, bool generic, bool dedicatedSticks)
        {
            this.filter = filter;
            this.buttonsOnly = buttonsOnly;
            this.generic = generic;
            this.dedicatedSticks = dedicatedSticks;
            module = LoadLibraryEx(dll, IntPtr.Zero, 0x900);
            if (module == IntPtr.Zero)
                throw new InvalidOperationException("Could not load SDL3: " + new Win32Exception().Message);
            try
            {
                sdl = new Sdl(module);
                Sdl.Bind<WaitEventFn>(module, "SDL_WaitEventTimeout");
                int version = sdl.Version();
                if (version / 1000000 != 3) throw new InvalidOperationException("The selected DLL must be SDL3.");
                Version = string.Format("{0}.{1}.{2}", version / 1000000, version / 1000 % 1000, version % 1000);
                sdl.Hint("SDL_JOYSTICK_ALLOW_BACKGROUND_EVENTS", "1");
                initialized = sdl.Init(0x2000) != 0;
                if (!initialized) throw new InvalidOperationException("SDL_Init: " + Utf8(sdl.Error()));
            }
            catch { Dispose(); throw; }
        }

        public string Poll()
        {
            sdl.Pump();
            sdl.FlushEvents(0, 0xFFFF);
            var ids = AgentDevices(sdl);
            if (device != null && !ids.Contains(connected)) Disconnect();
            if (device == null)
            {
                Connect(ids);
                foreach (var reader in readers)
                    if (reader.IsDown()) previous.Add(reader.Id);
                return null;
            }

            string detected = null;
            foreach (var reader in readers)
            {
                if (reader.IsDown())
                {
                    if (previous.Add(reader.Id) && detected == null) detected = reader.Id;
                }
                else previous.Remove(reader.Id);
            }
            return detected;
        }

        private void Connect(List<uint> ids)
        {
            foreach (uint id in ids)
            {
                IntPtr joystick = sdl.Open(id);
                if (joystick == IntPtr.Zero) continue;
                string name = Utf8(sdl.Name(joystick));
                if (filter != "*" && name.IndexOf(filter, StringComparison.OrdinalIgnoreCase) < 0)
                {
                    sdl.Close(joystick);
                    continue;
                }
                connected = id;
                DeviceName = name;
                device = new Device { Joystick = joystick };
                if ((!generic || dedicatedSticks) && sdl.IsPad(id) != 0) device.Gamepad = sdl.OpenPad(id);
                bool namedButtons = !generic && device.Gamepad != IntPtr.Zero;
                if (namedButtons) AddNamedControls(sdl.PadButtonName.Invoke, "pad:", false);
                else for (int i = 0; i < Math.Min(1000, sdl.Buttons(joystick)); i++) AddReader("button:" + i);
                if (!buttonsOnly)
                {
                    if (dedicatedSticks && device.Gamepad != IntPtr.Zero)
                    {
                        AddReader("padaxis:lefttrigger:+");
                        AddReader("padaxis:righttrigger:+");
                    }
                    else if (!dedicatedSticks && namedButtons) AddNamedControls(sdl.PadAxisName.Invoke, "padaxis:", true);
                    else if (!dedicatedSticks)
                        for (int i = 0; i < Math.Min(1000, sdl.Axes(joystick)); i++) AddAxis("axis:" + i);
                    AddHats();
                }
                return;
            }
        }

        private void AddNamedControls(Func<int, IntPtr> name, string prefix, bool axis)
        {
            for (int i = 0; ; i++)
            {
                IntPtr value = name(i);
                if (value == IntPtr.Zero) break;
                string control = prefix + Utf8(value);
                if (axis) AddAxis(control);
                else AddReader(control);
            }
        }

        private void AddHats()
        {
            for (int i = 0; i < Math.Min(1000, sdl.Hats(device.Joystick)); i++)
                foreach (string direction in new[] { "up", "right", "down", "left" })
                    AddReader("hat:" + i + ":" + direction);
        }

        private void AddAxis(string control)
        {
            AddReader(control + ":+");
            AddReader(control + ":-");
        }

        private void AddReader(string control)
        {
            var read = ResolveControl(sdl, device, control);
            if (read != null) readers.Add(new ControlReader { Id = control, IsDown = read });
        }

        private void Disconnect()
        {
            if (device != null) Close(sdl, device);
            device = null;
            DeviceName = null;
            readers.Clear();
            previous.Clear();
        }

        public void Dispose()
        {
            if (module == IntPtr.Zero) return;
            Disconnect();
            if (initialized) sdl.Quit();
            FreeLibrary(module);
            module = IntPtr.Zero;
        }
    }
}
