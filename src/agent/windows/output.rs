use super::winlogon_emitter;
use crate::engine::Output;
use std::mem::size_of;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY,
    KEYEVENTF_KEYUP, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MIDDLEDOWN,
    MOUSEEVENTF_MIDDLEUP, MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP, MOUSEINPUT,
};

#[derive(Default)]
pub(super) struct WindowsOutput {
    blocked: bool,
    pub(super) winlogon: Option<winlogon_emitter::Emitter>,
}

pub(super) fn send_input(inputs: &[INPUT]) -> u32 {
    unsafe {
        SendInput(
            inputs.len() as u32,
            inputs.as_ptr(),
            size_of::<INPUT>() as i32,
        )
    }
}

impl WindowsOutput {
    fn send(&mut self, inputs: &[INPUT]) -> u32 {
        let count = if let Some(winlogon) = &mut self.winlogon {
            winlogon.send(inputs)
        } else {
            send_input(inputs)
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
}

impl Output for WindowsOutput {
    fn key(&mut self, key: u16, pressed: bool) -> bool {
        self.send(&[keyboard(key, pressed)]) == 1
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

pub(super) fn keyboard(key: u16, pressed: bool) -> INPUT {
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
    input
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
