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
type Pad = *mut c_void;

pub struct Sdl {
    prefer_xinput: bool,
    pub description: String,
    init: unsafe extern "C" fn(u32) -> bool,
    set_hint: unsafe extern "C" fn(*const c_char, *const c_char) -> bool,
    quit: unsafe extern "C" fn(),
    error: unsafe extern "C" fn() -> *const c_char,
    pump_events: unsafe extern "C" fn(),
    flush_events: unsafe extern "C" fn(u32, u32),
    ids: unsafe extern "C" fn(*mut i32) -> *mut u32,
    free: unsafe extern "C" fn(*mut c_void),
    pad_mapping: unsafe extern "C" fn(Pad) -> *mut c_char,
    name: unsafe extern "C" fn(u32) -> *const c_char,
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
    pub fn load(path: &Path) -> Result<Self, String> {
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
            prefer_xinput: version >= 3_005_000,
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
        sdl.initialize_gamepads()?;
        println!("{}", sdl.description);
        Ok(sdl)
    }

    fn initialize_gamepads(&self) -> Result<(), String> {
        // SDL 3.5 can lose the Xbox Guide button via GameInput. SDL_Quit clears hints.
        if self.prefer_xinput {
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

    pub fn reopen_gamepads(&self) -> Result<(), String> {
        unsafe { (self.quit)() };
        self.initialize_gamepads()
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

    pub fn pump(&self) {
        unsafe {
            (self.pump_events)();
            (self.flush_events)(0, 0xffff);
        }
    }

    pub fn find_gamepad(
        &self,
        profile: &Profile,
        filter: &str,
        rejected: &mut HashSet<u32>,
    ) -> Result<Option<Gamepad<'_>>, String> {
        self.find_gamepad_with(profile, filter, rejected, |_| {})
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
            report("SDL enumerated no controllers.");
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
            let mut device = Gamepad {
                id,
                name: name.clone(),
                sdl: self,
                joystick,
                pad: unsafe { (self.open_pad)(id) },
                readers: Vec::new(),
                second_pulse: Cell::new(None),
            };
            device.readers = match device.prepare(profile, &mut report) {
                Ok(readers) => readers,
                Err(()) => {
                    rejected.insert(id);
                    return None;
                }
            };
            let message = format!("[{id}] Active controller: {name}");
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
    sdl: &'a Sdl,
    joystick: NonNull<c_void>,
    pad: Pad,
    pub(super) readers: Vec<Reader>,
    second_pulse: Cell<Option<Instant>>,
}

const TOGGLE_STRENGTH: u16 = u16::MAX;
const ON_MS: u32 = 180;
const OFF_MS: u32 = 100;
const GAP_MS: u32 = 100;

impl Gamepad<'_> {
    pub(super) fn prepare(
        &self,
        profile: &Profile,
        mut report: impl FnMut(&str),
    ) -> Result<Vec<Reader>, ()> {
        let (id, name) = (self.id, &self.name);
        let mut readers = Vec::with_capacity(profile.controls.len());
        let mut unavailable = Vec::new();
        let mut shift_available = !profile.shift.is_empty();
        for &index in &profile.shift {
            let control = &profile.controls[index];
            if self.resolve(control).is_none() {
                unavailable.push(format!("Shift disabled: {control:?}"));
                shift_available = false;
            }
        }
        for stick in [profile.cursor.as_ref(), profile.scroll.as_ref()]
            .into_iter()
            .flatten()
        {
            if self.pad.is_null()
                || !unsafe {
                    (self.sdl.has_axis)(self.pad, stick.horizontal_axis)
                        && (self.sdl.has_axis)(self.pad, stick.horizontal_axis + 1)
                }
            {
                let reason = if self.pad.is_null() {
                    "SDL could not open this device as a mapped gamepad"
                } else {
                    "the profile requires an unavailable SDL stick"
                };
                let message = format!("[{id}] {name}: {reason}.");
                eprintln!("{message}");
                report(&message);

                return Err(());
            }
        }
        for (index, control) in profile.controls.iter().enumerate() {
            let reader = if profile.control_is_needed(index, shift_available) {
                let Some(reader) = self.resolve(control) else {
                    if profile.toggle.contains(&index) {
                        let message =
                            format!("[{id}] {name}: Desktop shortcut requires {control:?}.");
                        eprintln!("{message}");
                        report(&message);

                        return Err(());
                    }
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

        Ok(readers)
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

    pub fn axis(&self, axis: i32) -> i16 {
        debug_assert!(!self.pad.is_null());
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

    // Keep the pending pulse on this controller so it cannot survive a disconnect.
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
