use serde::Deserialize;
pub(crate) mod import;
use std::{
    collections::{HashMap, HashSet},
    fs,
    io::{self, Read},
    path::Path,
};

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Control {
    Pad(String),
    PadAxis(String, i32),
    Button(i32),
    Axis(i32, i32),
    Hat(i32, u8),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    Keyboard,
    Keys { keys: Vec<u16>, hold: bool },
    Click { button: MouseButton },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Profile {
    pub source: String,
    // Only enabled copies are needed at runtime. The full document stays in source.
    customizations: HashMap<String, Profile>,
    pub desktop_on_start: bool,
    pub vibrate_on_toggle: bool,
    pub cursor: Option<Cursor>,
    pub scroll: Option<Cursor>,
    pub controls: Vec<Control>,
    pub toggle: Vec<usize>,
    pub toggle_hold_ms: u64,
    pub shift_key: Option<u16>,
    pub shift: Option<usize>,
    pub desktop: HashMap<usize, Action>,
    pub shift_map: HashMap<usize, Action>,
    pub suspend: HashSet<String>,
    pub pause_on_fullscreen: bool,
    pub exclude_browsers: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Cursor {
    pub horizontal_axis: i32,
    pub dead_zone: f64,
    pub speed: f64,
    pub acceleration: f64,
}

impl Cursor {
    pub fn rate(&self, value: i16) -> f64 {
        let scale = if value < 0 { 32768.0 } else { 32767.0 };
        let normalized = f64::from(value) / scale;
        let travel = (normalized.abs() - self.dead_zone).max(0.0) / (1.0 - self.dead_zone);
        normalized.signum() * travel.powf(self.acceleration) * self.speed
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Document {
    #[serde(default)]
    customizations: Entries<Customization>,
    version: u32,
    name: String,
    #[serde(default)]
    dedicated_sticks: bool,
    desktop: Desktop,
    shift: Shift,
    #[serde(default)]
    foreground_suspension: Suspension,
    #[serde(default)]
    pause_on_fullscreen: bool,
    #[serde(default = "default_true")]
    exclude_browsers: bool,
}

#[derive(Deserialize)]
struct Customization {
    enabled: bool,
    #[serde(rename = "dedicatedSticks", default)]
    dedicated_sticks: bool,
    desktop: Desktop,
    shift: Shift,
}

#[derive(Deserialize)]
struct Desktop {
    enabled: bool,
    #[serde(rename = "vibrateOnToggle", default = "default_true")]
    vibrate_on_toggle: bool,
    toggle: Vec<String>,
    #[serde(rename = "toggleHoldMs", default = "default_toggle_hold_ms")]
    toggle_hold_ms: u64,
    cursor: Option<Stick>,
    scroll: Option<Stick>,
    bindings: Entries<Binding>,
}

#[derive(Deserialize)]
struct Shift {
    modifier: Option<Modifier>,
    #[serde(rename = "keyboardKey")]
    keyboard_key: Option<u16>,
    bindings: Entries<Binding>,
}

// Older profiles may store a pair. Only the first button is still reserved.
#[derive(Deserialize)]
#[serde(untagged)]
enum Modifier {
    Single(String),
    Legacy(Vec<String>),
}

#[derive(Default, Deserialize)]
struct Suspension {
    enabled: bool,
    executables: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Stick {
    stick: Side,
    dead_zone: f64,
    speed: f64,
    acceleration: f64,
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Side {
    Left,
    Right,
}

#[derive(Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum MouseButton {
    Left,
    Right,
    Middle,
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Mode {
    Hold,
    Tap,
}

#[derive(Deserialize)]
// Unknown action parameters could change what input is emitted.
#[serde(tag = "type", rename_all = "camelCase", deny_unknown_fields)]
enum Binding {
    Keyboard { keys: Vec<String>, mode: Mode },
    Mouse { button: MouseButton },
    OnScreenKeyboard {},
}

// Keep duplicates visible to validation for both bindings and gamepad GUIDs.
struct Entries<T>(Vec<(String, T)>);

impl<T> Default for Entries<T> {
    fn default() -> Self {
        Self(Vec::new())
    }
}

impl<'de, T: Deserialize<'de>> Deserialize<'de> for Entries<T> {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Visitor<T>(std::marker::PhantomData<T>);
        impl<'de, T: Deserialize<'de>> serde::de::Visitor<'de> for Visitor<T> {
            type Value = Entries<T>;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("a JSON object")
            }
            fn visit_map<A: serde::de::MapAccess<'de>>(
                self,
                mut map: A,
            ) -> Result<Self::Value, A::Error> {
                let mut entries = Vec::new();
                while let Some(entry) = map.next_entry()? {
                    entries.push(entry);
                }
                Ok(Entries(entries))
            }
        }
        deserializer.deserialize_map(Visitor(std::marker::PhantomData))
    }
}

impl Stick {
    fn validate(self, max_speed: f64) -> Result<Cursor, String> {
        if !(0.0..=0.95).contains(&self.dead_zone)
            || !(0.1..=max_speed).contains(&self.speed)
            || !(1.0..=4.0).contains(&self.acceleration)
        {
            return Err(format!("Invalid stick settings (deadZone 0–0.95, speed 0.1–{max_speed}, acceleration 1–4)."));
        }
        Ok(Cursor {
            horizontal_axis: match self.stick {
                Side::Left => 0,
                Side::Right => 2,
            },
            dead_zone: self.dead_zone,
            speed: self.speed,
            acceleration: self.acceleration,
        })
    }
}

fn default_toggle_hold_ms() -> u64 {
    700
}

fn default_true() -> bool {
    true
}

pub const MAX_PROFILE: usize = 256 * 1024;

pub(crate) fn valid_shift_key(vk: u16) -> bool {
    matches!(vk, 0x08..=0x09 | 0x0c..=0x0d | 0x13..=0x14 | 0x1b | 0x20..=0x28 | 0x2c..=0x2e | 0x30..=0x39 | 0x41..=0x5a | 0x5d | 0x60..=0x87 | 0x90..=0x91 | 0xa0..=0xb7 | 0xba..=0xc0 | 0xdb..=0xdf | 0xe2)
}

// Read one extra byte to distinguish an exact fit from a truncated profile.
pub(crate) fn read_profile(reader: impl Read) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    reader
        .take(MAX_PROFILE as u64 + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() > MAX_PROFILE {
        return Err(io::ErrorKind::FileTooLarge.into());
    }
    Ok(bytes)
}

fn valid_guid(id: &str) -> bool {
    id.len() == 32
        && id
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        && id != "00000000000000000000000000000000"
}

impl Profile {
    pub fn load(path: &Path) -> Result<Self, String> {
        let bytes = fs::File::open(path)
            .and_then(read_profile)
            .map_err(|error| match error.kind() {
                io::ErrorKind::FileTooLarge => {
                    format!("{}: The profile exceeds 256 KiB.", path.display())
                }
                _ => format!("{}: {error}", path.display()),
            })?;
        let source =
            std::str::from_utf8(&bytes).map_err(|error| format!("{}: {error}", path.display()))?;
        Self::parse(source).map_err(|error| format!("{}: {error}", path.display()))
    }

    pub fn active_key<'a>(&self, guid: Option<&'a str>) -> Option<&'a str> {
        guid.filter(|id| self.customizations.contains_key(*id))
    }

    pub(crate) fn parse(source: &str) -> Result<Self, String> {
        if source.len() > MAX_PROFILE {
            return Err("The profile exceeds 256 KiB.".into());
        }
        let source = source.strip_prefix('\u{feff}').unwrap_or(source);
        // Serde also accepts positional arrays for structs. The WPF schema uses
        // named objects only. Check the shape without losing duplicate keys in
        // the typed pass below.
        let root: serde_json::Value =
            serde_json::from_str(source).map_err(|e| format!("Invalid JSON profile: {e}"))?;
        let valid_layers = |root: &serde_json::Value| {
            root["desktop"].is_object()
                && root["shift"].is_object()
                && ["cursor", "scroll"].iter().all(|key| {
                    root["desktop"]
                        .get(key)
                        .is_none_or(|v| v.is_null() || v.is_object())
                })
        };
        if !valid_layers(&root)
            || root
                .get("foregroundSuspension")
                .is_some_and(|v| !v.is_object())
            || root.get("customizations").is_some_and(|v| {
                v.as_object().is_none_or(|entries| {
                    entries
                        .iter()
                        .any(|(guid, entry)| !valid_guid(guid) || !valid_layers(entry))
                })
            })
        {
            return Err("Expected named JSON profile sections.".into());
        }
        let doc: Document =
            serde_json::from_str(source).map_err(|e| format!("Invalid JSON profile: {e}"))?;
        if doc.version != 1 {
            return Err(format!("Unsupported profile version: {}", doc.version));
        }
        if doc.name.trim().is_empty() {
            return Err("Supply a profile name.".into());
        }
        let mut profile = Self::compile(doc.desktop, doc.shift, doc.dedicated_sticks)?;
        profile.source = source.to_owned();
        profile.pause_on_fullscreen = doc.pause_on_fullscreen;
        profile.exclude_browsers = doc.exclude_browsers;
        let suspension = doc.foreground_suspension;
        for exe in suspension.executables {
            let name = exe.trim().to_lowercase();
            if !valid_executable(&name) {
                return Err(format!("Invalid executable name: {name}"));
            }
            if suspension.enabled {
                profile.suspend.insert(name);
            }
        }
        if suspension.enabled && profile.suspend.is_empty() {
            return Err("Add at least one executable to enable suspension.".into());
        }
        if doc.customizations.0.len()
            != root["customizations"]
                .as_object()
                .map_or(0, |map| map.len())
        {
            return Err("Duplicate gamepad identifier.".into());
        }
        for (guid, entry) in doc.customizations.0 {
            let custom = Self::compile(entry.desktop, entry.shift, entry.dedicated_sticks)?;
            if entry.enabled {
                profile.customizations.insert(guid, custom);
            }
        }
        Ok(profile)
    }

    pub fn layers(&self, guid: Option<&str>) -> &Self {
        guid.and_then(|id| self.customizations.get(id))
            .unwrap_or(self)
    }

    pub fn resolve(&self, guid: Option<&str>) -> Self {
        let mut active = self.layers(guid).clone();
        active.suspend.clone_from(&self.suspend);
        active.pause_on_fullscreen = self.pause_on_fullscreen;
        active.exclude_browsers = self.exclude_browsers;
        active
    }

    fn compile(desktop: Desktop, shift: Shift, dedicated: bool) -> Result<Self, String> {
        if !(300..=2000).contains(&desktop.toggle_hold_ms) {
            return Err("Desktop hold time must be between 300 and 2000 ms.".into());
        }
        if shift.keyboard_key.is_some_and(|vk| !valid_shift_key(vk)) {
            return Err("Invalid Shift keyboard key.".into());
        }
        let mut profile = Self {
            source: String::new(),
            customizations: HashMap::new(),
            desktop_on_start: desktop.enabled,
            vibrate_on_toggle: desktop.vibrate_on_toggle,
            cursor: desktop.cursor.map(|s| s.validate(5000.0)).transpose()?,
            scroll: desktop.scroll.map(|s| s.validate(60.0)).transpose()?,
            controls: vec![],
            toggle: vec![],
            toggle_hold_ms: desktop.toggle_hold_ms,
            shift_key: shift.keyboard_key,
            shift: None,
            desktop: HashMap::new(),
            shift_map: HashMap::new(),
            suspend: HashSet::new(),
            pause_on_fullscreen: false,
            exclude_browsers: true,
        };
        for id in desktop.toggle {
            let index = intern(&mut profile.controls, parse_control(&id, dedicated)?);
            if profile.toggle.contains(&index) {
                return Err("Duplicate Desktop shortcut control.".into());
            }
            profile.toggle.push(index);
        }
        let modifier = match shift.modifier {
            Some(Modifier::Single(id)) => Some(id),
            Some(Modifier::Legacy(ids)) if (1..=2).contains(&ids.len()) => ids.into_iter().next(),
            None => None,
            _ => return Err("Choose one button for Shift.".into()),
        };
        if let Some(id) = modifier {
            let control = parse_control(&id, dedicated)?;
            if !matches!(control, Control::Pad(_) | Control::Button(_)) {
                return Err("Choose one button for Shift.".into());
            }
            profile.shift = Some(intern(&mut profile.controls, control));
        }
        for (bindings, map) in [
            (desktop.bindings, &mut profile.desktop),
            (shift.bindings, &mut profile.shift_map),
        ] {
            for (id, binding) in bindings.0 {
                let index = intern(&mut profile.controls, parse_control(&id, dedicated)?);
                let action = binding.action()?;
                if map.insert(index, action).is_some() {
                    return Err(format!("Duplicate binding: {id}"));
                }
            }
        }
        if profile.toggle.len() > 2
            || profile
                .shift
                .is_some_and(|index| profile.toggle.contains(&index))
        {
            return Err("Choose one or two Desktop controls distinct from Shift.".into());
        }
        if dedicated
            && !matches!((&profile.cursor, &profile.scroll), (Some(a), Some(b)) if a.horizontal_axis != b.horizontal_axis)
        {
            return Err("Use one stick for the cursor and the other for scrolling.".into());
        }
        let assigned = |index: &usize| {
            profile.desktop.contains_key(index) || profile.shift_map.contains_key(index)
        };
        if profile.toggle.len() == 1 && assigned(&profile.toggle[0]) {
            return Err("A single Desktop shortcut button must be unassigned.".into());
        }
        if profile.shift.as_ref().is_some_and(assigned) {
            return Err("A layer shortcut control is also assigned to an action.".into());
        }
        Ok(profile)
    }

    pub fn has_shift(&self) -> bool {
        self.shift_key.is_some() || self.shift.is_some()
    }

    pub fn control_is_needed(&self, index: usize, available_shift: bool) -> bool {
        self.desktop.contains_key(&index)
            || self.toggle.contains(&index)
            || (self.shift_key.is_some() && self.shift_map.contains_key(&index))
            || (available_shift
                && (self.shift == Some(index) || self.shift_map.contains_key(&index)))
    }
}

fn valid_executable(name: &str) -> bool {
    name.len() > 4
        && name.ends_with(".exe")
        && !name.chars().any(|c| c < ' ' || r#"<>:"/\|?*"#.contains(c))
}

impl Binding {
    fn action(self) -> Result<Action, String> {
        Ok(match self {
            Binding::OnScreenKeyboard {} => Action::Keyboard,
            Binding::Mouse { button } => Action::Click { button },
            Binding::Keyboard { keys, mode } => {
                let keys = keys
                    .iter()
                    .map(|k| parse_key(k))
                    .collect::<Result<Vec<_>, _>>()?;
                if keys.is_empty() || keys.iter().collect::<HashSet<_>>().len() != keys.len() {
                    return Err("A binding needs distinct keys.".into());
                }
                Action::Keys {
                    keys,
                    hold: matches!(mode, Mode::Hold),
                }
            }
        })
    }
}

fn intern(controls: &mut Vec<Control>, control: Control) -> usize {
    if let Some(index) = controls.iter().position(|candidate| *candidate == control) {
        return index;
    }
    controls.push(control);
    controls.len() - 1
}

fn parse_control(value: &str, dedicated: bool) -> Result<Control, String> {
    let bad = || format!("Invalid control: {value}.");
    let index = |text: &str| {
        if text.is_empty() || text.len() > 3 || !text.bytes().all(|c| c.is_ascii_digit()) {
            return Err(bad());
        }
        text.parse().map_err(|_| bad())
    };
    let direction = |text| match text {
        "+" => Ok(1),
        "-" => Ok(-1),
        _ => Err(bad()),
    };
    let named = |text: &str| {
        !text.is_empty()
            && text
                .bytes()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_')
    };
    let mut parts = value.split(':');
    let control = match (parts.next(), parts.next(), parts.next(), parts.next()) {
        (Some("pad"), Some(name), None, None) if named(name) => Control::Pad(name.to_owned()),
        (Some("padaxis"), Some(name), Some(sign), None) if named(name) => {
            if dedicated && !matches!(name, "lefttrigger" | "righttrigger") {
                return Err(format!("Stick axes are reserved: {value}."));
            }
            Control::PadAxis(name.to_owned(), direction(sign)?)
        }
        (Some("button"), Some(number), None, None) => Control::Button(index(number)?),
        (Some("axis"), Some(number), Some(sign), None) => {
            if dedicated {
                return Err(format!("Stick axes are reserved: {value}."));
            }
            Control::Axis(index(number)?, direction(sign)?)
        }
        (Some("hat"), Some(number), Some(dir), None) => Control::Hat(
            index(number)?,
            match dir {
                "up" => 1,
                "right" => 2,
                "down" => 4,
                "left" => 8,
                _ => return Err(bad()),
            },
        ),
        _ => return Err(bad()),
    };
    Ok(control)
}

fn parse_key(value: &str) -> Result<u16, String> {
    let name = value.trim().to_ascii_uppercase();
    if let [key] = name.as_bytes() {
        if key.is_ascii_alphanumeric() {
            return Ok(u16::from(*key));
        }
    }
    if let Some(number) = name.strip_prefix('F').and_then(|n| n.parse::<u16>().ok()) {
        if (1..=24).contains(&number) {
            return Ok(0x6f + number);
        }
    }
    Ok(match name.as_str() {
        "ALT" => 0xa4,
        "CTRL" => 0xa2,
        "SHIFT" => 0xa0,
        "WIN" => 0x5b,
        "CLEAR" => 0xc,
        "PAUSE" => 0x13,
        "CAPSLOCK" => 0x14,
        "PRINTSCREEN" => 0x2c,
        "APPS" => 0x5d,
        "NUMPAD0" => 0x60,
        "NUMPAD1" => 0x61,
        "NUMPAD2" => 0x62,
        "NUMPAD3" => 0x63,
        "NUMPAD4" => 0x64,
        "NUMPAD5" => 0x65,
        "NUMPAD6" => 0x66,
        "NUMPAD7" => 0x67,
        "NUMPAD8" => 0x68,
        "NUMPAD9" => 0x69,
        "MULTIPLY" => 0x6a,
        "ADD" => 0x6b,
        "SUBTRACT" => 0x6d,
        "DECIMAL" => 0x6e,
        "DIVIDE" => 0x6f,
        "NUMLOCK" => 0x90,
        "SCROLLLOCK" => 0x91,
        "ALTGR" => 0xa5,
        "OEM1" => 0xba,
        "OEMPLUS" => 0xbb,
        "OEMCOMMA" => 0xbc,
        "OEMMINUS" => 0xbd,
        "OEMPERIOD" => 0xbe,
        "OEM2" => 0xbf,
        "OEM3" => 0xc0,
        "OEM4" => 0xdb,
        "OEM5" => 0xdc,
        "OEM6" => 0xdd,
        "OEM7" => 0xde,
        "OEM8" => 0xdf,
        "OEM102" => 0xe2,
        "TAB" => 9,
        "SPACE" => 32,
        "ENTER" => 13,
        "ESC" => 27,
        "BACKSPACE" => 8,
        "PAGEUP" => 0x21,
        "PAGEDOWN" => 0x22,
        "END" => 0x23,
        "HOME" => 0x24,
        "LEFT" => 0x25,
        "UP" => 0x26,
        "RIGHT" => 0x27,
        "DOWN" => 0x28,
        "INSERT" => 0x2d,
        "DELETE" => 0x2e,
        "BROWSERBACK" => 0xa6,
        "BROWSERFORWARD" => 0xa7,
        "VOLUMEMUTE" => 0xad,
        "VOLUMEDOWN" => 0xae,
        "VOLUMEUP" => 0xaf,
        "MEDIANEXTTRACK" => 0xb0,
        "MEDIAPREVIOUSTRACK" => 0xb1,
        "MEDIASTOP" => 0xb2,
        "MEDIAPLAYPAUSE" => 0xb3,
        _ => return Err(format!("Invalid key: {value}.")),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    const BASE: &str = include_str!("../../profiles/Base.json");

    #[test]
    fn profile_read_stops_after_the_first_excess_byte() {
        let mut exact = BASE.as_bytes().to_vec();
        exact.resize(MAX_PROFILE, b' ');
        let bytes = read_profile(exact.as_slice()).unwrap();
        assert_eq!(bytes, exact);
        assert!(Profile::parse(std::str::from_utf8(&bytes).unwrap()).is_ok());
        let mut oversized = io::repeat(b' ').take((MAX_PROFILE + 10) as u64);
        assert_eq!(
            read_profile(&mut oversized).unwrap_err().kind(),
            io::ErrorKind::FileTooLarge
        );
        assert_eq!(oversized.limit(), 9);
    }

    #[test]
    fn fullscreen_enabled_in_base_and_opt_in_for_legacy_profiles() {
        let mut v: serde_json::Value = serde_json::from_str(BASE).unwrap();
        assert!(Profile::parse(BASE).unwrap().pause_on_fullscreen);
        v.as_object_mut().unwrap().remove("pauseOnFullscreen");
        assert!(!Profile::parse(&v.to_string()).unwrap().pause_on_fullscreen);
        v["pauseOnFullscreen"] = true.into();
        v.as_object_mut().unwrap().remove("excludeBrowsers");
        assert!(Profile::parse(&v.to_string()).unwrap().exclude_browsers);
        v["excludeBrowsers"] = false.into();
        assert!(!Profile::parse(&v.to_string()).unwrap().exclude_browsers);
        let enabled = Profile::parse(&v.to_string()).unwrap();
        assert!(enabled.pause_on_fullscreen && enabled.suspend.is_empty());
        v["pauseOnFullscreen"] = "true".into();
        assert!(Profile::parse(&v.to_string()).is_err());
    }

    fn profile_with_tap(keys: &[&str]) -> Profile {
        let mut v: serde_json::Value = serde_json::from_str(BASE).unwrap();
        v["desktop"]["bindings"]["pad:a"] = serde_json::json!({
            "type": "keyboard", "keys": keys, "mode": "tap"
        });
        Profile::parse(&v.to_string()).unwrap()
    }

    #[test]
    fn picker_keys_round_trip() {
        for (name, vk) in [
            ("Clear", 12),
            ("Pause", 19),
            ("CapsLock", 20),
            ("PrintScreen", 44),
            ("Apps", 93),
            ("NumPad0", 96),
            ("NumPad1", 97),
            ("NumPad2", 98),
            ("NumPad3", 99),
            ("NumPad4", 100),
            ("NumPad5", 101),
            ("NumPad6", 102),
            ("NumPad7", 103),
            ("NumPad8", 104),
            ("NumPad9", 105),
            ("Multiply", 106),
            ("Add", 107),
            ("Subtract", 109),
            ("Decimal", 110),
            ("Divide", 111),
            ("NumLock", 144),
            ("ScrollLock", 145),
            ("AltGr", 165),
            ("Oem1", 186),
            ("OemPlus", 187),
            ("OemComma", 188),
            ("OemMinus", 189),
            ("OemPeriod", 190),
            ("Oem2", 191),
            ("Oem3", 192),
            ("Oem4", 219),
            ("Oem5", 220),
            ("Oem6", 221),
            ("Oem7", 222),
            ("Oem8", 223),
            ("Oem102", 226),
        ] {
            assert_eq!(parse_key(name), Ok(vk));
            profile_with_tap(&["Ctrl", name]);
        }
    }

    #[test]
    fn navigation_keys_work_alone_and_in_chords() {
        for (name, code) in [
            ("PageUp", 0x21),
            ("PageDown", 0x22),
            ("End", 0x23),
            ("Home", 0x24),
            ("Insert", 0x2d),
        ] {
            assert_eq!(parse_key(name), Ok(code));
            let profile = profile_with_tap(&["Ctrl", name]);
            assert!(profile.desktop.values().any(|action| {
                matches!(action, Action::Keys { keys, hold: false } if keys == &[0xa2, code])
            }));
        }
    }

    #[test]
    fn multimedia_bindings_are_single_key_taps() {
        for (name, code) in [
            ("BrowserBack", 0xa6),
            ("BrowserForward", 0xa7),
            ("VolumeMute", 0xad),
            ("VolumeDown", 0xae),
            ("VolumeUp", 0xaf),
            ("MediaNextTrack", 0xb0),
            ("MediaPreviousTrack", 0xb1),
            ("MediaStop", 0xb2),
            ("MediaPlayPause", 0xb3),
        ] {
            let profile = profile_with_tap(&[name]);
            assert!(profile.desktop.values().any(|action| {
                matches!(action, Action::Keys { keys, hold: false } if keys == &[code])
            }));
        }
    }

    #[test]
    fn vibration_defaults_on_and_can_be_disabled() {
        assert!(Profile::parse(BASE).unwrap().vibrate_on_toggle);
        let mut value: serde_json::Value = serde_json::from_str(BASE).unwrap();
        value["desktop"]["vibrateOnToggle"] = serde_json::json!(false);
        assert!(
            !Profile::parse(&value.to_string())
                .unwrap()
                .vibrate_on_toggle
        );
    }
    #[test]
    fn loads_default_and_curve() {
        let base = Profile::parse(BASE).unwrap();
        assert_eq!(base.desktop.len(), 14);
        for (button, key) in [("a", 0x0d), ("b", 0x1b)] {
            let index = base
                .controls
                .iter()
                .position(|c| c == &Control::Pad(button.into()))
                .unwrap();
            assert_eq!(
                base.desktop[&index],
                Action::Keys {
                    keys: vec![key],
                    hold: true
                }
            );
        }
        assert_eq!(base.shift_map.len(), 5);
        assert_eq!(
            base.controls[base.shift.unwrap()],
            Control::Pad("guide".into())
        );
        assert_eq!(
            base.toggle
                .iter()
                .map(|&i| &base.controls[i])
                .collect::<Vec<_>>(),
            [&Control::Pad("back".into()), &Control::Pad("start".into())]
        );
        let scroll = base.scroll.unwrap();
        assert_eq!(scroll.horizontal_axis, 2);
        assert_eq!(scroll.speed, 20.0);
        assert_eq!(scroll.dead_zone, 0.1);
        let cursor = base.cursor.unwrap();
        assert_eq!(cursor.dead_zone, 0.1);
        assert_eq!(cursor.rate(1000), 0.0);
        assert_eq!(cursor.rate(-32768), -1600.0);
        let curved =
            Profile::parse(&BASE.replace("\"acceleration\": 1", "\"acceleration\": 2")).unwrap();
        let curved_rate = curved.cursor.unwrap().rate(16384);
        assert!(curved_rate > 0.0 && curved_rate < cursor.rate(16384));
    }

    #[test]
    fn preserves_unknown_settings_but_rejects_unknown_action_parameters() {
        use serde_json::json;
        let mut doc: serde_json::Value = serde_json::from_str(BASE).unwrap();
        doc["future"] = json!({"values": [1, 2]});
        doc["desktop"]["cursor"]["future"] = json!(42);
        doc["desktop"]["future"] = json!(true);
        doc["shift"]["enabled"] = json!(false);
        doc["foregroundSuspension"]["future"] = json!("value");
        let guid = "00112233445566778899aabbccddeeff";
        doc["customizations"] = json!({(guid): {
            "enabled": true, "future": true, "desktop": doc["desktop"], "shift": doc["shift"]
        }});
        doc["customizations"][guid]["dedicatedSticks"] = doc["dedicatedSticks"].clone();
        let source = doc.to_string();
        let profile = Profile::parse(&source).unwrap();
        assert_eq!(profile.source, source);
        assert!(profile.resolve(Some(guid)).has_shift());
        doc["desktop"]["bindings"]["pad:a"]["future"] = json!(true);
        assert!(Profile::parse(&doc.to_string()).is_err());
    }

    #[test]
    fn rejects_invalid_profiles() {
        for (old, new) in [
            ("\"version\": 1,", ""),
            ("\"version\": 1", "\"version\": 2"),
            ("\"name\":", "\"version\":1,\"name\":"),
            (
                "\"pad:a\":",
                "\"pad:a\":{\"type\":\"onScreenKeyboard\"},\"pad:a\":",
            ),
            ("\"pad:back\",\"pad:start\"", "\"pad:back\",\"pad:back\""),
            ("padaxis:righttrigger:+", "padaxis:leftx:+"),
            ("\"Enter\"", "\"Invalid\""),
            ("[\"Enter\"]", "[]"),
            ("[\"Enter\"]", "[\"Alt\",\"alt\"]"),
            ("\"tap\"", "\"repeat\""),
            ("0.1", "1.1"),
            ("\"acceleration\": 1", "\"acceleration\": 5"),
            ("\"speed\": 20", "\"speed\": 61"),
            ("\"stick\": \"right\"", "\"stick\": \"left\""),
        ] {
            assert!(
                BASE.contains(old) && Profile::parse(&BASE.replace(old, new)).is_err(),
                "{old} -> {new}"
            );
        }
        let mut v: serde_json::Value = serde_json::from_str(BASE).unwrap();
        v["shift"] = serde_json::json!([false, null, {}]);
        assert!(Profile::parse(&v.to_string()).is_err());
        assert!(Profile::parse("<profile/>").is_err());
        assert!(Profile::parse(&format!("{BASE}{}", " ".repeat(MAX_PROFILE))).is_err());
        assert_eq!(
            parse_control("button:000", false).unwrap(),
            Control::Button(0)
        );
    }

    #[test]
    fn shortcuts_validate_duration_length_and_exclusivity_in_both_layers() {
        use serde_json::json;
        let mut doc: serde_json::Value = serde_json::from_str(BASE).unwrap();
        assert_eq!(Profile::parse(BASE).unwrap().toggle_hold_ms, 700);
        for duration in [299, 2001] {
            doc["desktop"]["toggleHoldMs"] = json!(duration);
            assert!(Profile::parse(&doc.to_string()).is_err());
        }
        doc["desktop"]["toggleHoldMs"] = json!(850);
        doc["desktop"]["toggle"] = json!([]);
        assert!(Profile::parse(&doc.to_string()).unwrap().toggle.is_empty());
        for shortcut in [
            json!(["pad:a"]),
            json!(["pad:back"]),
            json!(["pad:guide"]),
            json!(["button:1", "button:2", "button:3"]),
        ] {
            doc["desktop"]["toggle"] = shortcut;
            assert!(Profile::parse(&doc.to_string()).is_err());
        }
        doc["desktop"]["toggle"] = json!(["button:0"]);
        for modifier in [
            json!([]),
            json!(["pad:a", "pad:guide"]),
            json!(["pad:back", "pad:guide"]),
            json!(["button:0", "button:1"]),
            json!(["button:1", "button:2", "button:3"]),
        ] {
            doc["shift"]["modifier"] = modifier;
            assert!(Profile::parse(&doc.to_string()).is_err());
        }
        doc["shift"]["modifier"] = json!(["pad:guide", "button:1"]);
        let p = Profile::parse(&doc.to_string()).unwrap();
        assert_eq!(p.toggle_hold_ms, 850);
        assert_eq!(p.controls[p.shift.unwrap()], Control::Pad("guide".into()));
        doc["shift"]["enabled"] = json!(false);
        let disabled = Profile::parse(&doc.to_string()).unwrap();
        assert_eq!(disabled.shift, p.shift);
    }

    #[test]
    fn ignores_legacy_shift_flag_and_validates_suspension() {
        let mut v: serde_json::Value = serde_json::from_str(BASE).unwrap();
        v["shift"] = serde_json::json!({"enabled":false,"modifier":"pad:misc1","bindings":{"pad:x":{"type":"onScreenKeyboard"}}});
        v["foregroundSuspension"] = serde_json::json!({"enabled":true,"executables":["GAME.EXE"]});
        let p = Profile::parse(&v.to_string()).unwrap();
        assert!(p.shift.is_some() && p.shift_map.len() == 1 && p.suspend.contains("game.exe"));
        v["foregroundSuspension"]["executables"][0] = serde_json::json!("folder/game.exe");
        assert!(Profile::parse(&v.to_string()).is_err());
    }
}
