use crate::profile::{Control, Profile};
use std::{
    cell::Cell,
    collections::HashSet,
    ffi::{c_char, c_void, CStr, CString},
    os::windows::ffi::OsStrExt,
    path::Path,
    ptr::NonNull,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{FreeLibrary, HMODULE},
    System::LibraryLoader::{
        GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_DEFAULT_DIRS,
        LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR,
    },
};

mod monitor;
pub use monitor::Monitor;
struct Library(HMODULE);

impl Drop for Library {
    fn drop(&mut self) {
        unsafe { FreeLibrary(self.0) };
    }
}

const SDL_INIT_GAMEPAD: u32 = 0x2000;
const SDL_HINT_OVERRIDE: i32 = 2;
type Pad = *mut c_void;

#[repr(C)]
struct JoystickGuid {
    data: [u8; 16],
}

impl JoystickGuid {
    fn profile_key(self) -> Option<String> {
        let mut bytes = self.data;
        // SDL includes the player slot in the XInput name. Ignore its CRC
        // only for profile lookup, keeping the driver and device subtype.
        if bytes[14] == b'x' {
            bytes[2..4].fill(0);
        }
        (bytes != [0; 16]).then(|| format!("{:032x}", u128::from_be_bytes(bytes)))
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum InputMode {
    #[default]
    Default,
    DirectInput,
}

// Windows exposes Xbox gamepads to DirectInput with a shared Z trigger axis.
// The IG_ interface and axis layout distinguish them from other HID devices.
fn xbox_mapping(path: &[u8], axes: i32, buttons: i32, hats: i32) -> Option<&'static CStr> {
    (axes == 5 && buttons >= 10 && hats == 1
        && path.windows(4).any(|s| s.eq_ignore_ascii_case(b"&IG_")))
        .then_some(c"*,*,a:b0,b:b1,x:b2,y:b3,leftshoulder:b4,rightshoulder:b5,back:b6,start:b7,leftstick:b8,rightstick:b9,dpup:h0.1,dpright:h0.2,dpdown:h0.4,dpleft:h0.8,leftx:a0,lefty:a1,rightx:a3,righty:a4,lefttrigger:+a2,righttrigger:-a2,")
}

pub struct Sdl {
    mode: Cell<InputMode>,
    prefer_xinput: bool,
    pub description: String,
    pub custom: Option<bool>,
    init: unsafe extern "C" fn(u32) -> bool,
    set_hint: unsafe extern "C" fn(*const c_char, *const c_char) -> bool,
    set_hint_with_priority: unsafe extern "C" fn(*const c_char, *const c_char, i32) -> bool,
    quit: unsafe extern "C" fn(),
    error: unsafe extern "C" fn() -> *const c_char,
    pump_events: unsafe extern "C" fn(),
    flush_events: unsafe extern "C" fn(u32, u32),
    ids: unsafe extern "C" fn(*mut i32) -> *mut u32,
    free: unsafe extern "C" fn(*mut c_void),
    pad_mapping: unsafe extern "C" fn(Pad) -> *mut c_char,
    name: unsafe extern "C" fn(u32) -> *const c_char,
    vendor: unsafe extern "C" fn(Pad) -> u16,
    guid: unsafe extern "C" fn(Pad) -> JoystickGuid,
    product: unsafe extern "C" fn(Pad) -> u16,
    open: unsafe extern "C" fn(u32) -> Pad,
    close: unsafe extern "C" fn(Pad),
    connected: unsafe extern "C" fn(Pad) -> bool,
    has_axis: unsafe extern "C" fn(Pad, i32) -> bool,
    get_axis: unsafe extern "C" fn(Pad, i32) -> i16,
    open_pad: unsafe extern "C" fn(u32) -> Pad,
    close_pad: unsafe extern "C" fn(Pad),
    has_button: unsafe extern "C" fn(Pad, i32) -> bool,
    get_button: unsafe extern "C" fn(Pad, i32) -> bool,
    button_name: unsafe extern "C" fn(*const c_char) -> i32,
    axis_name: unsafe extern "C" fn(*const c_char) -> i32,
    num_buttons: unsafe extern "C" fn(Pad) -> i32,
    num_axes: unsafe extern "C" fn(Pad) -> i32,
    num_hats: unsafe extern "C" fn(Pad) -> i32,
    raw_button: unsafe extern "C" fn(Pad, i32) -> bool,
    raw_axis: unsafe extern "C" fn(Pad, i32) -> i16,
    raw_hat: unsafe extern "C" fn(Pad, i32) -> u8,
    properties: unsafe extern "C" fn(Pad) -> u32,
    boolean: unsafe extern "C" fn(u32, *const c_char, bool) -> bool,
    kind: unsafe extern "C" fn(Pad) -> i32,
    rumble: unsafe extern "C" fn(Pad, u16, u16, u32) -> bool,
    _library: Library,
}

impl Sdl {
    pub fn load(path: &Path, defer_direct_input: bool) -> Result<Self, String> {
        let path = path
            .canonicalize()
            .map_err(|error| format!("{}: {error}", path.display()))?;
        let wide_path: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
        let handle = unsafe {
            LoadLibraryExW(
                wide_path.as_ptr(),
                std::ptr::null_mut(),
                LOAD_LIBRARY_SEARCH_DEFAULT_DIRS | LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR,
            )
        };
        if handle.is_null() {
            return Err(format!(
                "SDL3 could not be loaded: {}",
                std::io::Error::last_os_error()
            ));
        }
        let library = Library(handle);

        // The declarations match the SDL3 headers. The Library stays alive until after SDL_Quit.
        macro_rules! function {
            ($symbol:literal, $signature:ty) => {{
                let address = unsafe { GetProcAddress(handle, concat!($symbol, "\0").as_ptr()) }
                    .ok_or(concat!("Missing export in SDL3.dll: ", $symbol))?;
                unsafe {
                    std::mem::transmute::<unsafe extern "system" fn() -> isize, $signature>(address)
                }
            }};
        }

        let version = function!("SDL_GetVersion", unsafe extern "C" fn() -> i32);
        let version = unsafe { version() };
        if version / 1_000_000 != 3 {
            return Err("Expected SDL version 3.".into());
        }
        let sdl = Self {
            mode: Cell::new(InputMode::Default),
            prefer_xinput: version >= 3_005_000,
            custom: super::service_control::custom_sdl_loaded(&path),
            description: format!(
                "SDL {}.{}.{} | {}",
                version / 1_000_000,
                version / 1000 % 1000,
                version % 1000,
                path.display()
            ),
            init: function!("SDL_Init", unsafe extern "C" fn(u32) -> bool),
            set_hint: function!(
                "SDL_SetHint",
                unsafe extern "C" fn(*const c_char, *const c_char) -> bool
            ),
            set_hint_with_priority: function!(
                "SDL_SetHintWithPriority",
                unsafe extern "C" fn(*const c_char, *const c_char, i32) -> bool
            ),
            quit: function!("SDL_Quit", unsafe extern "C" fn()),
            error: function!("SDL_GetError", unsafe extern "C" fn() -> *const c_char),
            pump_events: function!("SDL_PumpEvents", unsafe extern "C" fn()),
            flush_events: function!("SDL_FlushEvents", unsafe extern "C" fn(u32, u32)),
            ids: function!(
                "SDL_GetJoysticks",
                unsafe extern "C" fn(*mut i32) -> *mut u32
            ),
            free: function!("SDL_free", unsafe extern "C" fn(*mut c_void)),
            pad_mapping: function!(
                "SDL_GetGamepadMapping",
                unsafe extern "C" fn(Pad) -> *mut c_char
            ),
            name: function!(
                "SDL_GetJoystickNameForID",
                unsafe extern "C" fn(u32) -> *const c_char
            ),
            open: function!("SDL_OpenJoystick", unsafe extern "C" fn(u32) -> Pad),
            vendor: function!("SDL_GetJoystickVendor", unsafe extern "C" fn(Pad) -> u16),
            guid: function!(
                "SDL_GetJoystickGUID",
                unsafe extern "C" fn(Pad) -> JoystickGuid
            ),
            product: function!("SDL_GetJoystickProduct", unsafe extern "C" fn(Pad) -> u16),
            close: function!("SDL_CloseJoystick", unsafe extern "C" fn(Pad)),
            connected: function!("SDL_JoystickConnected", unsafe extern "C" fn(Pad) -> bool),
            has_axis: function!("SDL_GamepadHasAxis", unsafe extern "C" fn(Pad, i32) -> bool),
            get_axis: function!("SDL_GetGamepadAxis", unsafe extern "C" fn(Pad, i32) -> i16),
            open_pad: function!("SDL_OpenGamepad", unsafe extern "C" fn(u32) -> Pad),
            close_pad: function!("SDL_CloseGamepad", unsafe extern "C" fn(Pad)),
            has_button: function!(
                "SDL_GamepadHasButton",
                unsafe extern "C" fn(Pad, i32) -> bool
            ),
            get_button: function!(
                "SDL_GetGamepadButton",
                unsafe extern "C" fn(Pad, i32) -> bool
            ),
            button_name: function!(
                "SDL_GetGamepadButtonFromString",
                unsafe extern "C" fn(*const c_char) -> i32
            ),
            axis_name: function!(
                "SDL_GetGamepadAxisFromString",
                unsafe extern "C" fn(*const c_char) -> i32
            ),
            num_buttons: function!(
                "SDL_GetNumJoystickButtons",
                unsafe extern "C" fn(Pad) -> i32
            ),
            num_axes: function!("SDL_GetNumJoystickAxes", unsafe extern "C" fn(Pad) -> i32),
            num_hats: function!("SDL_GetNumJoystickHats", unsafe extern "C" fn(Pad) -> i32),
            raw_button: function!(
                "SDL_GetJoystickButton",
                unsafe extern "C" fn(Pad, i32) -> bool
            ),
            raw_axis: function!("SDL_GetJoystickAxis", unsafe extern "C" fn(Pad, i32) -> i16),
            raw_hat: function!("SDL_GetJoystickHat", unsafe extern "C" fn(Pad, i32) -> u8),
            properties: function!(
                "SDL_GetJoystickProperties",
                unsafe extern "C" fn(Pad) -> u32
            ),
            boolean: function!(
                "SDL_GetBooleanProperty",
                unsafe extern "C" fn(u32, *const c_char, bool) -> bool
            ),
            kind: function!("SDL_GetGamepadType", unsafe extern "C" fn(Pad) -> i32),
            rumble: function!(
                "SDL_RumbleJoystick",
                unsafe extern "C" fn(Pad, u16, u16, u32) -> bool
            ),
            _library: library,
        };
        sdl.initialize_gamepads(InputMode::Default, !defer_direct_input)?;
        println!("{}", sdl.description);
        Ok(sdl)
    }

    fn initialize_gamepads(&self, mode: InputMode, allow_direct: bool) -> Result<(), String> {
        // After sign-in SYSTEM must wait for the user helper. Only the
        // separate prelogin process may open DirectInput before a user exists.
        if !allow_direct || mode == InputMode::DirectInput {
            let value = if allow_direct { c"1" } else { c"0" };
            if !unsafe {
                (self.set_hint_with_priority)(
                    c"SDL_JOYSTICK_DIRECTINPUT".as_ptr(),
                    value.as_ptr(),
                    SDL_HINT_OVERRIDE,
                )
            } {
                return Err(format!("SDL rejected SDL_JOYSTICK_DIRECTINPUT={value:?}"));
            }
        }
        // SDL 3.5 can lose the Xbox Guide button via GameInput. SDL_Quit clears hints.
        if mode == InputMode::Default && self.prefer_xinput {
            for (hint, value) in [
                (c"SDL_JOYSTICK_GAMEINPUT", c"0"),
                (c"SDL_JOYSTICK_GAMEINPUT_RAW", c"0"),
                (c"SDL_XINPUT_ENABLED", c"1"),
            ] {
                if !unsafe { (self.set_hint)(hint.as_ptr(), value.as_ptr()) } {
                    eprintln!("SDL hint overridden: {hint:?}");
                }
            }
        }
        unsafe {
            (self.set_hint)(
                c"SDL_JOYSTICK_ALLOW_BACKGROUND_EVENTS".as_ptr(),
                c"1".as_ptr(),
            );
            if !(self.init)(SDL_INIT_GAMEPAD) {
                return Err(format!("SDL_Init: {}", self.last_error()));
            }
        }
        Ok(())
    }

    pub(super) fn restart(&self, mode: InputMode, allow_direct: bool) -> Result<(), String> {
        // SDL_Quit clears process-local hints and mappings. Default uses the
        // same initialization as startup, including any environment overrides.
        unsafe { (self.quit)() };
        if mode == InputMode::DirectInput {
            for (hint, value) in [
                (c"SDL_JOYSTICK_GAMEINPUT", c"0"),
                (c"SDL_JOYSTICK_GAMEINPUT_RAW", c"0"),
                (c"SDL_XINPUT_ENABLED", c"0"),
            ] {
                if !unsafe { (self.set_hint)(hint.as_ptr(), value.as_ptr()) } {
                    return Err(format!("SDL rejected {hint:?}"));
                }
            }
        }
        self.initialize_gamepads(mode, allow_direct)?;
        self.mode.set(mode);
        Ok(())
    }

    fn last_error(&self) -> String {
        let pointer = unsafe { (self.error)() };
        if pointer.is_null() {
            "unknown SDL error".into()
        } else {
            unsafe { CStr::from_ptr(pointer) }
                .to_string_lossy()
                .into_owned()
        }
    }

    fn joystick_path(&self, id: u32) -> Option<CString> {
        unsafe {
            let path_for_id: unsafe extern "C" fn(u32) -> *const c_char = std::mem::transmute(
                GetProcAddress(self._library.0, c"SDL_GetJoystickPathForID".as_ptr().cast())?,
            );
            let path = path_for_id(id);
            if path.is_null() {
                None
            } else {
                Some(CStr::from_ptr(path).to_owned())
            }
        }
    }

    pub fn pump(&self) {
        unsafe {
            (self.pump_events)();
            (self.flush_events)(0, 0xffff);
        }
    }

    pub fn find_gamepad_with(
        &self,
        profile: &Profile,
        filter: &str,
        rejected: &mut HashSet<u32>,
        mut report: impl FnMut(&str),
    ) -> Result<Option<Gamepad<'_>>, String> {
        let mut count = 0;
        let ids = unsafe { (self.ids)(&mut count) };
        if ids.is_null() {
            return Err(format!("SDL_GetJoysticks: {}", self.last_error()));
        }
        let current = unsafe { std::slice::from_raw_parts(ids, count.max(0) as usize) };
        if current.is_empty() {
            report("SDL enumerated no gamepads.");
        }
        rejected.retain(|id| current.contains(id));
        let result = current.iter().find_map(|&id| {
            if rejected.contains(&id) {
                return None;
            }
            let name = unsafe { (self.name)(id) };
            if name.is_null() {
                return None;
            }
            let name = unsafe { CStr::from_ptr(name) }
                .to_string_lossy()
                .into_owned();
            if filter != "*" && !name.to_lowercase().contains(filter) {
                report(&format!("[{id}] {name}: excluded by the profile filter."));
                rejected.insert(id);
                return None;
            }
            let Some(joystick) = NonNull::new(unsafe { (self.open)(id) }) else {
                report(&format!(
                    "[{id}] {name}: SDL_OpenJoystick failed: {}",
                    self.last_error()
                ));
                return None;
            };
            if self.mode.get() == InputMode::DirectInput {
                let raw = joystick.as_ptr();
                // Only resolve the additional SDL exports for the locked-session path.
                let mapped = unsafe {
                    let path = self.joystick_path(id);
                    let map_fn =
                        GetProcAddress(self._library.0, c"SDL_SetGamepadMapping".as_ptr().cast());
                    if let (Some(path), Some(map_fn)) = (path, map_fn) {
                        let set_mapping: unsafe extern "C" fn(u32, *const c_char) -> bool =
                            std::mem::transmute(map_fn);
                        let mapping = xbox_mapping(
                            path.to_bytes(),
                            (self.num_axes)(raw),
                            (self.num_buttons)(raw),
                            (self.num_hats)(raw),
                        );
                        mapping.is_some_and(|mapping| set_mapping(id, mapping.as_ptr()))
                    } else {
                        false
                    }
                };
                if !mapped {
                    unsafe { (self.close)(raw) };
                    rejected.insert(id);
                    return None;
                }
            }
            let mut device = Gamepad::open(self, id, name.clone(), joystick);
            // Only a mapped gamepad can become active, even if it lacks some controls.
            if device.pad.is_null() {
                rejected.insert(id);
                return None;
            }
            device.readers = device.prepare(profile.layers(device.guid.as_deref()), &mut report);
            let message = format!("[{id}] Active gamepad: {name}");
            println!("{message}");
            report(&message);
            Some(device)
        });
        unsafe { (self.free)(ids.cast()) };
        Ok(result)
    }
}

impl Drop for Sdl {
    fn drop(&mut self) {
        unsafe { (self.quit)() };
    }
}

const KEYBOARD_BUTTONS: [i32; 8] = [0, 11, 12, 13, 14, 2, 1, 3];

fn raw_mapping(input: &str) -> Vec<Reader> {
    let number = |value: &str| value.trim_end_matches('~').parse::<i32>().ok();
    if let Some(button) = input.strip_prefix('b').and_then(number) {
        return vec![Reader::Button(button)];
    }
    if let Some((hat, mask)) = input
        .strip_prefix('h')
        .and_then(|value| value.split_once('.'))
    {
        if let (Ok(hat), Ok(mask)) = (hat.parse(), mask.parse()) {
            return vec![Reader::Hat(hat, mask)];
        }
    }
    for (prefix, directions) in [("+a", &[1][..]), ("-a", &[-1][..]), ("a", &[-1, 1][..])] {
        if let Some(axis) = input.strip_prefix(prefix).and_then(number) {
            return directions
                .iter()
                .map(|&direction| Reader::Axis(axis, direction))
                .collect();
        }
    }
    Vec::new()
}

#[derive(PartialEq, Eq)]
pub(super) enum Reader {
    Button(i32),
    PadButton(i32),
    Axis(i32, i32),
    PadAxis(i32, i32),
    Hat(i32, u8),
    Unused,
}

pub struct Gamepad<'a> {
    pub id: u32,
    pub name: String,
    pub guid: Option<String>,
    sdl: &'a Sdl,
    joystick: NonNull<c_void>,
    pad: Pad,
    sticks: [bool; 2],
    pub(super) readers: Vec<Reader>,
    second_pulse: Cell<Option<Instant>>,
}

pub(super) const TOGGLE_STRENGTH: u16 = u16::MAX;
pub(super) const ON_MS: u32 = 180;
pub(super) const OFF_MS: u32 = 100;
pub(super) const GAP_MS: u32 = 100;

impl<'a> Gamepad<'a> {
    fn open(sdl: &'a Sdl, id: u32, name: String, joystick: NonNull<c_void>) -> Self {
        let pad = unsafe { (sdl.open_pad)(id) };
        let sticks = [0, 2].map(|i| {
            !pad.is_null() && unsafe { (sdl.has_axis)(pad, i) && (sdl.has_axis)(pad, i + 1) }
        });
        Self {
            id,
            name,
            sdl,
            guid: unsafe { (sdl.guid)(joystick.as_ptr()) }.profile_key(),
            joystick,
            pad,
            sticks,
            readers: Vec::new(),
            second_pulse: Cell::new(None),
        }
    }

    pub(super) fn xinput_slot(&self) -> Option<u32> {
        let path = self.sdl.joystick_path(self.id);
        super::lock_xinput::slot(path.as_deref().and_then(|p| p.to_str().ok()), &self.name)
    }

    pub(super) fn prepare(&self, profile: &Profile, mut report: impl FnMut(&str)) -> Vec<Reader> {
        let (id, name) = (self.id, &self.name);
        let mut readers = Vec::with_capacity(profile.controls.len());
        let mut unavailable = Vec::new();
        let shift_available = profile.shift.is_some_and(|index| {
            let control = &profile.controls[index];
            if self.resolve(control).is_none() {
                unavailable.push(format!("Shift gamepad modifier unavailable: {control:?}"));
                return false;
            }
            true
        });
        for (index, control) in profile.controls.iter().enumerate() {
            let reader = if profile.control_is_needed(index, shift_available) {
                let Some(reader) = self.resolve(control) else {
                    unavailable.push(format!("{control:?}"));
                    readers.push(Reader::Unused);
                    continue;
                };
                reader
            } else {
                Reader::Unused
            };
            readers.push(reader);
        }
        if !unavailable.is_empty() {
            let message = format!(
                "[{id}] {name}: unavailable profile controls skipped: {}.",
                unavailable.join(", ")
            );
            eprintln!("{message}");
            report(&message);
        }

        readers
    }

    pub fn keyboard_reserved(&self) -> Vec<bool> {
        let mut reserved: Vec<_> = KEYBOARD_BUTTONS
            .into_iter()
            .map(Reader::PadButton)
            .collect();
        if !self.pad.is_null() {
            unsafe {
                let mapping = (self.sdl.pad_mapping)(self.pad);
                if !mapping.is_null() {
                    for field in CStr::from_ptr(mapping).to_string_lossy().split(',').skip(2) {
                        if let Some((button, input)) = field.split_once(':') {
                            if matches!(
                                button,
                                "a" | "b" | "x" | "y" | "dpup" | "dpdown" | "dpleft" | "dpright"
                            ) {
                                reserved.extend(raw_mapping(input));
                            }
                        }
                    }
                    (self.sdl.free)(mapping.cast());
                }
            }
        }
        self.readers
            .iter()
            .map(|reader| reserved.contains(reader))
            .collect()
    }

    pub fn keyboard_buttons(&self) -> Option<[bool; 8]> {
        if self.pad.is_null() {
            return None;
        }
        // SDL_GamepadButton: SOUTH, DPAD_UP, DOWN, LEFT, RIGHT, WEST (X, erase), EAST (B, space), NORTH.
        Some(KEYBOARD_BUTTONS.map(|button| unsafe { (self.sdl.get_button)(self.pad, button) }))
    }

    pub fn connected(&self) -> bool {
        unsafe { (self.sdl.connected)(self.joystick.as_ptr()) }
    }

    fn has_stick(&self, horizontal: i32) -> bool {
        self.sticks[(horizontal / 2) as usize]
    }

    pub fn stick_axes(&self, horizontal: i32) -> [i16; 2] {
        if !self.has_stick(horizontal) {
            return [0; 2];
        }
        [self.axis(horizontal), self.axis(horizontal + 1)]
    }

    pub fn axis(&self, axis: i32) -> i16 {
        if self.pad.is_null() {
            return 0;
        }
        unsafe { (self.sdl.get_axis)(self.pad, axis) }
    }

    pub fn rumble(&self) {
        self.second_pulse.set(None);
        self.pulse(0xa000, 200);
    }

    pub fn toggle_rumble(&self, enabled: bool) {
        let accepted = self.pulse(TOGGLE_STRENGTH, if enabled { ON_MS } else { OFF_MS });
        self.second_pulse.set(
            (accepted && !enabled)
                .then(|| Instant::now() + Duration::from_millis(u64::from(OFF_MS + GAP_MS))),
        );
    }

    // Keep the pending pulse on this gamepad so it cannot survive a disconnect.
    pub fn poll_rumble(&self) {
        if let Some(due) = self.second_pulse.get() {
            let now = Instant::now();
            if now >= due {
                self.second_pulse.set(None);
                if now.duration_since(due) < Duration::from_millis(OFF_MS.into()) {
                    self.pulse(TOGGLE_STRENGTH, OFF_MS);
                }
            }
        }
    }

    pub fn rumble_wait(&self, wait: u32) -> u32 {
        self.second_pulse.get().map_or(wait, |due| {
            let remaining = due.saturating_duration_since(Instant::now());
            wait.min(remaining.as_micros().div_ceil(1000) as u32)
        })
    }

    fn pulse(&self, strength: u16, ms: u32) -> bool {
        let accepted = unsafe { (self.sdl.rumble)(self.joystick.as_ptr(), strength, strength, ms) };
        if accepted {
            println!("Rumble | SDL accepted the pulse");
        } else {
            eprintln!(
                "SDL did not accept the Desktop shortcut vibration: {}",
                self.sdl.last_error()
            );
        }
        accepted
    }

    pub fn read(&self, down: &mut [bool]) {
        let joystick = self.joystick.as_ptr();
        for (reader, state) in self.readers.iter().zip(down) {
            let threshold = if *state { 12000 } else { 16000 };
            *state = unsafe {
                match *reader {
                    Reader::Button(index) => (self.sdl.raw_button)(joystick, index),
                    Reader::PadButton(index) => (self.sdl.get_button)(self.pad, index),
                    Reader::Axis(index, direction) => {
                        i32::from((self.sdl.raw_axis)(joystick, index)) * direction >= threshold
                    }
                    Reader::PadAxis(index, direction) => {
                        i32::from(self.axis(index)) * direction >= threshold
                    }
                    Reader::Hat(index, mask) => (self.sdl.raw_hat)(joystick, index) & mask != 0,
                    Reader::Unused => false,
                }
            };
        }
    }

    fn resolve(&self, control: &Control) -> Option<Reader> {
        let joystick = self.joystick.as_ptr();
        unsafe {
            match control {
                Control::Button(index) if *index < (self.sdl.num_buttons)(joystick) => {
                    Some(Reader::Button(*index))
                }
                Control::Axis(index, direction) if *index < (self.sdl.num_axes)(joystick) => {
                    Some(Reader::Axis(*index, *direction))
                }
                Control::Hat(index, mask) if *index < (self.sdl.num_hats)(joystick) => {
                    Some(Reader::Hat(*index, *mask))
                }
                Control::Pad(name) if !self.pad.is_null() => {
                    let name = CString::new(name.as_bytes()).ok()?;
                    let index = (self.sdl.button_name)(name.as_ptr());
                    (index >= 0 && (self.sdl.has_button)(self.pad, index))
                        .then_some(Reader::PadButton(index))
                }
                Control::PadAxis(name, direction) if !self.pad.is_null() => {
                    let name = CString::new(name.as_bytes()).ok()?;
                    let index = (self.sdl.axis_name)(name.as_ptr());
                    (index >= 0 && (self.sdl.has_axis)(self.pad, index))
                        .then_some(Reader::PadAxis(index, *direction))
                }
                _ => None,
            }
        }
    }
}

impl Drop for Gamepad<'_> {
    fn drop(&mut self) {
        unsafe {
            if !self.pad.is_null() {
                (self.sdl.close_pad)(self.pad);
            }
            (self.sdl.close)(self.joystick.as_ptr());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xinput_profile_keys_ignore_only_the_player_name_crc() {
        let xbox = 0x0300fa675e0400008e02000014017801_u128.to_be_bytes();
        let gamesir = 0x0300fa6737350000c810000035017801_u128.to_be_bytes();
        for (mut data, expected) in [
            (xbox, "030000005e0400008e02000014017801"),
            (gamesir, "0300000037350000c810000035017801"),
        ] {
            for crc in [0xfa67_u16, 0xba66, 0x7ba6, 0x3a64, 0] {
                data[2..4].copy_from_slice(&crc.to_be_bytes());
                assert_eq!(
                    JoystickGuid { data }.profile_key().as_deref(),
                    Some(expected)
                );
            }
        }
        let mut data = xbox;
        data[15] = 2;
        assert_ne!(
            JoystickGuid { data }.profile_key(),
            JoystickGuid { data: xbox }.profile_key()
        );
    }

    #[test]
    fn other_profile_keys_preserve_the_entire_guid() {
        let mut data = 0x0300fa675e0400008e02000014017801_u128.to_be_bytes();
        for signature in [0, b'h', b'g', b'r', b'w', b'v', b'?'] {
            data[14] = signature;
            let expected = format!("{:032x}", u128::from_be_bytes(data));
            assert_eq!(JoystickGuid { data }.profile_key(), Some(expected));
        }
        assert_eq!(JoystickGuid { data: [0; 16] }.profile_key(), None);
    }

    #[test]
    fn only_maps_xbox_interfaces_with_the_expected_layout() {
        let path = b"hid#vid_045e&pid_02ff&ig_00";
        for buttons in [10, 16] {
            let mapping = xbox_mapping(path, 5, buttons, 1).unwrap().to_str().unwrap();
            assert!(mapping.contains("back:b6,start:b7,"));
            assert!(mapping.contains("lefttrigger:+a2,righttrigger:-a2,"));
        }
        assert!(xbox_mapping(b"hid#vid_045e&pid_02ff", 5, 10, 1).is_none());
        assert!(xbox_mapping(path, 6, 10, 1).is_none());
        assert!(xbox_mapping(path, 5, 8, 1).is_none());
        assert!(xbox_mapping(path, 5, 10, 0).is_none());
    }

    #[test]
    #[ignore = "set TEST_SDL_DLL to an existing SDL3.dll"]
    fn prelogin_does_not_disable_direct_input() {
        let path = std::env::var_os("TEST_SDL_DLL").unwrap();
        let sdl = Sdl::load(Path::new(&path), false).unwrap();
        sdl.pump();
        assert!(!unsafe {
            windows_sys::Win32::System::LibraryLoader::GetModuleHandleA(
                c"dinput8.dll".as_ptr().cast(),
            )
        }
        .is_null());
    }

    #[test]
    #[ignore = "set TEST_SDL_DLL to an existing SDL3.dll"]
    fn installed_sdl_restores_hints() {
        let path = std::env::var_os("TEST_SDL_DLL").unwrap();
        let sdl = Sdl::load(Path::new(&path), true).unwrap();
        let get: unsafe extern "C" fn(*const c_char) -> *const c_char = unsafe {
            std::mem::transmute(
                GetProcAddress(sdl._library.0, c"SDL_GetHint".as_ptr().cast()).unwrap(),
            )
        };
        let hints = || {
            [
                c"SDL_JOYSTICK_GAMEINPUT",
                c"SDL_JOYSTICK_GAMEINPUT_RAW",
                c"SDL_XINPUT_ENABLED",
                c"SDL_JOYSTICK_DIRECTINPUT",
            ]
            .map(|key| unsafe {
                let ptr = get(key.as_ptr());
                (!ptr.is_null()).then(|| CStr::from_ptr(ptr).to_owned())
            })
        };
        let original = hints();
        assert_eq!(original[3].as_deref(), Some(c"0"));
        let direct_input_loaded = || unsafe {
            !windows_sys::Win32::System::LibraryLoader::GetModuleHandleA(
                c"dinput8.dll".as_ptr().cast(),
            )
            .is_null()
        };
        assert!(!direct_input_loaded());
        sdl.restart(InputMode::Default, true).unwrap();
        assert_ne!(hints()[3].as_deref(), Some(c"0"));
        let profile = Profile::parse(include_str!("../../../../profiles/Base.json")).unwrap();
        for _ in 0..2 {
            sdl.restart(InputMode::DirectInput, true).unwrap();
            assert!(direct_input_loaded());
            assert_eq!(
                hints(),
                [c"0", c"0", c"0", c"1"].map(|v| Some(v.to_owned()))
            );
            sdl.pump();
            drop(
                sdl.find_gamepad_with(&profile, "*", &mut HashSet::new(), |msg| println!("{msg}"))
                    .unwrap(),
            );
            sdl.restart(InputMode::Default, false).unwrap();
            assert_eq!(hints(), original);
        }
    }
}
