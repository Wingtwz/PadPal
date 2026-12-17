//! Optional XInput companion for the DirectInput pad on a locked session only.
use super::sdl::{GAP_MS, OFF_MS, ON_MS, TOGGLE_STRENGTH};
use std::time::Instant;
use windows_sys::{
    core::{s, w},
    Win32::{
        Foundation::{FreeLibrary, HMODULE},
        System::LibraryLoader::{GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32},
        UI::Input::XboxController::{XINPUT_CAPABILITIES, XINPUT_VIBRATION},
    },
};

type SetState = unsafe extern "system" fn(u32, *const XINPUT_VIBRATION) -> u32;
type Capabilities = unsafe extern "system" fn(u32, u32, *mut XINPUT_CAPABILITIES) -> u32;

struct Library(HMODULE);
impl Drop for Library {
    fn drop(&mut self) {
        unsafe { FreeLibrary(self.0) };
    }
}

// SDL keeps a zero-based path even when it replaces the display name with the model.
pub(super) fn slot(path: Option<&str>, name: &str) -> Option<u32> {
    if let Some(index) = path.and_then(|p| p.strip_prefix("XInput#")) {
        return index.parse::<u32>().ok().filter(|i| *i < 4);
    }
    let n: u32 = name.strip_prefix("XInput Controller #")?.parse().ok()?;
    n.checked_sub(1).filter(|i| *i < 4)
}

struct Pulse {
    start: Instant,
    double: bool,
}

impl Pulse {
    // Absolute deadlines avoid playing a late second pulse after a stall.
    fn phase(&self, now: Instant) -> Option<bool> {
        let ms = now.saturating_duration_since(self.start).as_millis();
        if !self.double {
            return (ms < ON_MS.into()).then_some(true);
        }
        let second = OFF_MS + GAP_MS;
        (ms < (second + OFF_MS).into()).then_some(ms < OFF_MS.into() || ms >= second.into())
    }
}

pub(super) struct Companion {
    _dll: Option<Library>,
    index: u32,
    caps: Capabilities,
    set: Option<SetState>,
    pulse: Option<Pulse>,
    running: bool,
}

impl Companion {
    pub(super) fn open(index: u32) -> Option<Self> {
        unsafe {
            let handle = LoadLibraryExW(
                w!("xinput1_4.dll"),
                std::ptr::null_mut(),
                LOAD_LIBRARY_SEARCH_SYSTEM32,
            );
            if handle.is_null() {
                return None;
            }
            let dll = Library(handle);
            let caps = GetProcAddress(handle, s!("XInputGetCapabilities"))?;
            let set = GetProcAddress(handle, s!("XInputSetState"))
                .map(|p| std::mem::transmute::<unsafe extern "system" fn() -> isize, SetState>(p));
            let pad = Self {
                _dll: Some(dll),
                index,
                caps: std::mem::transmute::<unsafe extern "system" fn() -> isize, Capabilities>(
                    caps,
                ),
                set,
                pulse: None,
                running: false,
            };
            pad.unambiguous().then_some(pad)
        }
    }

    fn unambiguous(&self) -> bool {
        // Do not guess which DirectInput interface corresponds to a second XInput pad.
        (0..4).all(|i| {
            let connected = unsafe { (self.caps)(i, 0, &mut XINPUT_CAPABILITIES::default()) } == 0;
            connected == (i == self.index)
        })
    }

    pub(super) fn toggle(&mut self, on: bool) {
        self.stop();
        if self.set.is_some() && self.unambiguous() {
            let start = Instant::now();
            self.pulse = Some(Pulse { start, double: !on });
            self.poll(start);
        }
    }

    fn motor(&mut self, active: bool) -> bool {
        let Some(set) = self.set else {
            return false;
        };
        let speed = if active { TOGGLE_STRENGTH } else { 0 };
        let vibration = XINPUT_VIBRATION {
            wLeftMotorSpeed: speed,
            wRightMotorSpeed: speed,
        };
        let ok = unsafe { set(self.index, &vibration) } == 0;
        if ok {
            self.running = active;
        }
        ok
    }

    pub(super) fn poll(&mut self, now: Instant) {
        let Some(pulse) = &self.pulse else {
            if self.running {
                self.stop();
            }
            return;
        };
        match pulse.phase(now) {
            None => self.stop(),
            Some(active) if active != self.running => {
                if !self.motor(active) {
                    self.stop();
                }
            }
            _ => {}
        }
    }

    pub(super) fn stop(&mut self) {
        self.pulse = None;
        if self.running {
            self.motor(false);
        }
    }
}

impl Drop for Companion {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;
    #[test]
    fn bounded_pulses() {
        let start = Instant::now();
        let phase = |double, ms| Pulse { start, double }.phase(start + Duration::from_millis(ms));
        assert_eq!(phase(false, 0), Some(true));
        assert_eq!(phase(false, 180), None);
        assert_eq!(phase(true, 99), Some(true));
        assert_eq!(phase(true, 100), Some(false));
        assert_eq!(phase(true, 199), Some(false));
        assert_eq!(phase(true, 200), Some(true));
        assert_eq!(phase(true, 300), None);
        assert_eq!(phase(true, 5000), None);
    }
    #[test]
    fn simulated_motor_shutdown() {
        use std::sync::atomic::{AtomicU16, Ordering::Relaxed};
        static MOTOR: AtomicU16 = AtomicU16::new(0);
        unsafe extern "system" fn caps(slot: u32, _: u32, _: *mut XINPUT_CAPABILITIES) -> u32 {
            if slot == 1 {
                0
            } else {
                1167
            }
        }
        unsafe extern "system" fn set(_: u32, v: *const XINPUT_VIBRATION) -> u32 {
            MOTOR.store((*v).wLeftMotorSpeed, Relaxed);
            0
        }
        let mut pad = Companion {
            _dll: None,
            index: 1,
            caps,
            set: Some(set),
            pulse: None,
            running: false,
        };
        pad.toggle(false);
        let start = pad.pulse.as_ref().unwrap().start;
        assert_eq!(MOTOR.load(Relaxed), TOGGLE_STRENGTH);
        pad.poll(start + Duration::from_millis(100));
        assert_eq!(MOTOR.load(Relaxed), 0);
        pad.stop();
        pad.poll(start + Duration::from_millis(210));
        assert_eq!(MOTOR.load(Relaxed), 0);
        pad.toggle(true);
        assert_eq!(MOTOR.load(Relaxed), TOGGLE_STRENGTH);
        drop(pad);
        assert_eq!(MOTOR.load(Relaxed), 0);
    }

    #[test]
    fn only_known_sdl_slots() {
        assert_eq!(slot(Some("XInput#0"), "Xbox 360 Controller"), Some(0));
        assert_eq!(slot(Some("XInput#3"), "Xbox One Controller"), Some(3));
        assert_eq!(slot(Some("XInput#4"), "Xbox One Controller"), None);
        assert_eq!(slot(Some("HID#foo"), "PS4 Controller"), None);
        assert_eq!(slot(None, "XInput Controller #1"), Some(0));
        assert_eq!(slot(None, "XInput Controller #4"), Some(3));
        for name in [
            "XInput Controller #0",
            "XInput Controller #5",
            "Generic Controller",
        ] {
            assert_eq!(slot(None, name), None);
        }
    }
}
