use super::super::ipc::Query;
use super::*;
use serde_json::{json, Value};
use std::time::{Duration, Instant};

// SDL 3 stores the driver signature in GUID byte 14. A Windows HID path
// alone doesn't distinguish HIDAPI from DirectInput.
fn input_api(guid: [u8; 16], path: impl FnOnce() -> Option<CString>) -> Option<&'static str> {
    match guid[14] {
        b'h' => Some("HIDAPI"),
        b'x' => Some("XInput"),
        b'g' => Some("GameInput"),
        b'r' => Some("Raw Input"),
        b'w' => Some("Windows.Gaming.Input"),
        b'v' => Some("SDL Virtual"),
        0 if guid[15] == 0
            && path().is_some_and(|p| {
                p.as_bytes()
                    .get(..8)
                    .is_some_and(|s| s.eq_ignore_ascii_case(br"\\?\HID#"))
            }) =>
        {
            Some("DirectInput?")
        }
        _ => None,
    }
}

#[test]
fn identifies_input_api_without_guessing_from_hid_alone() {
    let path = || Some(c"\\\\?\\HID#VID_3537".to_owned());
    let mut guid = [0; 16];
    guid[0] = 3;
    assert_eq!(input_api(guid, path), Some("DirectInput?"));
    assert_eq!(input_api(guid, || None), None);
    for (signature, api) in [
        (b'h', "HIDAPI"),
        (b'x', "XInput"),
        (b'g', "GameInput"),
        (b'r', "Raw Input"),
        (b'w', "Windows.Gaming.Input"),
    ] {
        guid[14] = signature;
        assert_eq!(input_api(guid, path), Some(api));
    }
    guid[14] = b'?';
    assert_eq!(input_api(guid, path), None);
}

// Separate SDL references for diagnostics. Never switch the engine's gamepad.
#[derive(Default)]
pub struct Monitor<'a> {
    pads: Vec<Gamepad<'a>>,
    last: Option<Instant>,
    pulse: Option<Instant>,
}

impl<'a> Monitor<'a> {
    pub fn expire(&mut self, now: Instant, normal: bool) {
        if !normal
            || self
                .last
                .is_some_and(|last| now.duration_since(last) > Duration::from_secs(2))
        {
            self.pads.clear();
            self.last = None;
        }
    }

    pub fn active(&self) -> bool {
        !self.pads.is_empty()
    }

    pub fn query(
        &mut self,
        query: Query,
        sdl: &'a Sdl,
        profile: &Profile,
        active: Option<u32>,
        now: Instant,
    ) -> Value {
        match query {
            Query::Status => {
                self.pads.clear();
                Value::Null
            }
            Query::Devices => {
                self.last = Some(now);
                let mut count = 0;
                let ids = unsafe { (sdl.ids)(&mut count) };
                if ids.is_null() {
                    self.pads.clear();
                    return Value::Null;
                }
                let current =
                    unsafe { std::slice::from_raw_parts(ids, count.clamp(0, 64) as usize) };
                self.pads
                    .retain(|p| current.contains(&p.id) && p.connected());
                for &id in current {
                    if self.pads.iter().any(|p| p.id == id) {
                        continue;
                    }
                    unsafe {
                        let name = (sdl.name)(id);
                        if name.is_null() {
                            continue;
                        }
                        let name = CStr::from_ptr(name)
                            .to_string_lossy()
                            .chars()
                            .take(160)
                            .collect();
                        if let Some(joystick) = NonNull::new((sdl.open)(id)) {
                            self.pads.push(Gamepad {
                                id,
                                name,
                                sdl,
                                joystick,
                                pad: (sdl.open_pad)(id),
                                readers: vec![],
                                second_pulse: Default::default(),
                            });
                        }
                    }
                }
                unsafe { (sdl.free)(ids.cast()) };
                Value::Array(
                    self.pads
                        .iter()
                        .map(|p| p.description(profile, Some(p.id) == active))
                        .collect(),
                )
            }
            Query::Validate(_) | Query::Apply(..) => Value::Null,
            Query::Monitor(id) | Query::Capture(id, _) => {
                self.last = Some(now);
                self.pads
                    .iter()
                    .find(|p| p.id == id && p.connected())
                    .map_or(Value::Null, Gamepad::sample)
            }
            Query::Rumble(id) => {
                let Some(p) = self.pads.iter().find(|p| p.id == id && p.connected()) else {
                    return json!("absent");
                };
                if !p.can_rumble() {
                    return json!("unsupported");
                }
                if self
                    .pulse
                    .is_some_and(|last| now.duration_since(last) < Duration::from_secs(1))
                {
                    return json!("busy");
                }
                self.pulse = Some(now);
                if unsafe { (sdl.rumble)(p.joystick.as_ptr(), 0xa000, 0xa000, 200) } {
                    json!("accepted")
                } else {
                    json!("rejected")
                }
            }
        }
    }
}

fn control_id(c: &Control) -> String {
    let sign = |d: &i32| if *d > 0 { "+" } else { "-" };
    match c {
        Control::Pad(n) => format!("pad:{n}"),
        Control::PadAxis(n, d) => format!("padaxis:{n}:{}", sign(d)),
        Control::Button(n) => format!("button:{n}"),
        Control::Axis(n, d) => format!("axis:{n}:{}", sign(d)),
        Control::Hat(n, m) => format!(
            "hat:{n}:{}",
            match m {
                1 => "up",
                2 => "right",
                4 => "down",
                _ => "left",
            }
        ),
    }
}

impl Gamepad<'_> {
    fn can_rumble(&self) -> bool {
        unsafe {
            (self.sdl.boolean)(
                (self.sdl.properties)(self.joystick.as_ptr()),
                c"SDL.joystick.cap.rumble".as_ptr(),
                false,
            )
        }
    }

    fn counts(&self) -> [i32; 3] {
        let j = self.joystick.as_ptr();
        unsafe {
            [
                (self.sdl.num_buttons)(j),
                (self.sdl.num_axes)(j),
                (self.sdl.num_hats)(j),
            ]
            .map(|n| n.clamp(0, 512))
        }
    }

    pub(crate) fn missing(&self, profile: &Profile) -> Vec<String> {
        let mut missing: Vec<_> = profile
            .controls
            .iter()
            .filter(|c| self.resolve(c).is_none())
            .map(control_id)
            .collect();
        let has_axis = |i| !self.pad.is_null() && unsafe { (self.sdl.has_axis)(self.pad, i) };
        for stick in [&profile.cursor, &profile.scroll].into_iter().flatten() {
            let i = stick.horizontal_axis;
            if !has_axis(i) || !has_axis(i + 1) {
                missing.push(if i == 0 { "LeftStick" } else { "RightStick" }.into())
            }
        }
        missing
    }

    fn description(&self, profile: &Profile, active: bool) -> Value {
        let [buttons, axes, hats] = self.counts();
        let missing = self.missing(profile);
        let has_axis = |i| !self.pad.is_null() && unsafe { (self.sdl.has_axis)(self.pad, i) };
        let kind = if self.pad.is_null() {
            -1
        } else {
            unsafe { (self.sdl.kind)(self.pad) }
        };
        let mapped: Vec<_> = (0..26)
            .filter(|&i| kind >= 0 && unsafe { (self.sdl.has_button)(self.pad, i) })
            .collect();
        let mapped_axes: Vec<_> = (0..6).filter(|&i| has_axis(i)).collect();
        let joystick = self.joystick.as_ptr();
        let vendor = unsafe { (self.sdl.vendor)(joystick) };
        let product = unsafe { (self.sdl.product)(joystick) };
        let guid = unsafe { (self.sdl.guid)(joystick) };
        let api = input_api(guid.data, || self.sdl.joystick_path(self.id));
        json!({"id":self.id,"name":self.name,"active":active,"kind":kind,"buttons":buttons,"axes":axes,"hats":hats,
            "vendor":vendor,"product":product,"api":api,
            "mapped":mapped,"mappedAxes":mapped_axes,"rumble":self.can_rumble(),"missing":missing})
    }

    fn sample(&self) -> Value {
        let j = self.joystick.as_ptr();
        let [buttons, axes, hats] = self.counts();
        unsafe {
            let pressed: Vec<_> = (0..26)
                .filter(|&i| !self.pad.is_null() && (self.sdl.get_button)(self.pad, i))
                .collect();
            let standard: Vec<_> = if self.pad.is_null() {
                vec![]
            } else {
                (0..6).map(|i| self.axis(i)).collect()
            };
            let raw: Vec<_> = (0..buttons)
                .filter(|&i| (self.sdl.raw_button)(j, i))
                .collect();
            let values: Vec<_> = (0..axes).map(|i| (self.sdl.raw_axis)(j, i)).collect();
            let directions: Vec<_> = (0..hats).map(|i| (self.sdl.raw_hat)(j, i)).collect();
            json!({"id":self.id,"pressed":pressed,"standard":standard,"raw":raw,"values":values,"directions":directions})
        }
    }
}
