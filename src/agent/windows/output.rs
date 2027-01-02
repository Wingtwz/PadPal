use super::winlogon_emitter;
use crate::engine::Output;
use std::mem::size_of;
use std::time::Duration;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY,
    KEYEVENTF_KEYUP, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MIDDLEDOWN,
    MOUSEEVENTF_MIDDLEUP, MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP, MOUSEINPUT,
};

pub(super) struct WindowsOutput {
    repeat: (Duration, Duration),
    blocked: bool,
    pub(super) winlogon: Option<winlogon_emitter::Emitter>,
}

impl WindowsOutput {
    pub(super) fn new() -> Self {
        Self {
            repeat: Self::read_repeat_timing(),
            blocked: false,
            winlogon: None,
        }
    }

    pub(super) fn refresh_repeat_timing(&mut self) {
        self.repeat = Self::read_repeat_timing();
    }

    fn send(&mut self, inputs: &[INPUT]) -> u32 {
        let count = if let Some(winlogon) = &mut self.winlogon {
            winlogon.send(inputs)
        } else {
            unsafe {
                SendInput(
                    inputs.len() as u32,
                    inputs.as_ptr(),
                    size_of::<INPUT>() as i32,
                )
            }
        };
        let success = count == inputs.len() as u32;
        if !success && !self.blocked {
            eprintln!(
                "Windows rejected an input event: {}",
                std::io::Error::last_os_error()
            );
        }
        self.blocked = !success;
        count
    }

    pub(super) fn motion(&mut self, flags: u32, x: i32, y: i32, data: i32) {
        self.send(&[mouse(flags, x, y, data)]);
    }

    fn read_repeat_timing() -> (Duration, Duration) {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            SystemParametersInfoW, SPI_GETKEYBOARDDELAY, SPI_GETKEYBOARDSPEED,
        };

        fn setting(action: u32, fallback: u32) -> u32 {
            let mut value = 0u32;
            if unsafe { SystemParametersInfoW(action, 0, (&raw mut value).cast(), 0) } != 0 {
                value
            } else {
                fallback
            }
        }

        let delay = setting(SPI_GETKEYBOARDDELAY, 1).min(3);
        let speed = setting(SPI_GETKEYBOARDSPEED, 31).min(31);
        // Windows specifies approximate endpoints of 2.5 and 30 repeats per second.
        let rate = 2.5 + f64::from(speed) * 27.5 / 31.0;
        (
            Duration::from_millis(250 * u64::from(delay + 1)),
            Duration::from_secs_f64(1.0 / rate),
        )
    }
}

impl Output for WindowsOutput {
    fn repeat_timing(&self) -> (Duration, Duration) {
        self.repeat
    }

    fn key(&mut self, key: u16, pressed: bool) -> bool {
        let mut flags = if pressed { 0 } else { KEYEVENTF_KEYUP };
        if matches!(key, 0x5b | 0x5d | 0x6f | 0x90 | 0xa5 | 0x2c..=0x2e | 0x21..=0x28 | 0xa6 | 0xa7 | 0xad..=0xb3)
        {
            flags |= KEYEVENTF_EXTENDEDKEY;
        }
        let mut input = INPUT {
            r#type: INPUT_KEYBOARD,
            ..Default::default()
        };
        input.Anonymous.ki = KEYBDINPUT {
            wVk: key,
            dwFlags: flags,
            ..Default::default()
        };
        self.send(&[input]) == 1
    }
    fn mouse_button(&mut self, button: crate::profile::MouseButton, pressed: bool) -> bool {
        use crate::profile::MouseButton;
        let (down, up) = match button {
            MouseButton::Right => (MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP),
            MouseButton::Middle => (MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP),
            MouseButton::Left => (MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP),
        };
        self.send(&[mouse(if pressed { down } else { up }, 0, 0, 0)]) == 1
    }
}

pub(super) fn mouse(flags: u32, dx: i32, dy: i32, data: i32) -> INPUT {
    let mut input = INPUT {
        r#type: INPUT_MOUSE,
        ..Default::default()
    };
    input.Anonymous.mi = MOUSEINPUT {
        dx,
        dy,
        mouseData: data as u32,
        dwFlags: flags,
        ..Default::default()
    };
    input
}

#[cfg(test)]
mod repeat_tests {
    use super::*;

    #[test]
    fn repeat_timing_uses_cached_values_until_refresh() {
        let mut output = WindowsOutput::new();
        let cached = (Duration::from_secs(2), Duration::from_secs(1));
        output.repeat = cached;
        assert_eq!(output.repeat_timing(), cached);
        output.refresh_repeat_timing();
        let (delay, interval) = output.repeat_timing();
        assert!((Duration::from_millis(250)..=Duration::from_secs(1)).contains(&delay));
        assert!((Duration::from_millis(33)..=Duration::from_millis(400)).contains(&interval));
    }
}
