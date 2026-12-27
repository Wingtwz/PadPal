//! One Windows hotkey for the current profile. No keyboard hook on the
//! sign-in desktop and no stream of keyboard events to the resident agent.
use super::{check, event, HeldInput, INPUT, INPUT_KEYBOARD};
use crate::{
    profile::valid_shift_key,
    windows::{output::keyboard, tray},
};
use std::{io, ptr::null_mut};
use windows_sys::Win32::UI::{
    Input::KeyboardAndMouse::{
        GetAsyncKeyState, GetKeyState, RegisterHotKey, UnregisterHotKey, MOD_NOREPEAT, VK_CAPITAL,
        VK_F12, VK_NUMLOCK, VK_SCROLL,
    },
    WindowsAndMessaging::{PeekMessageW, MSG, PM_REMOVE, WM_HOTKEY},
};

const ID: i32 = 1;

#[derive(PartialEq, Debug)]
enum State {
    Idle,
    Failed,
    Ready,
    Held,
}

pub(super) struct ShiftShortcut {
    key: u16,
    state: State,
    toggle: Option<bool>,
}

impl ShiftShortcut {
    pub(super) fn new(key: u16) -> io::Result<Self> {
        if key != 0 && !valid_shift_key(key) {
            return Err(io::Error::other("Invalid Shift shortcut."));
        }
        Ok(Self {
            key,
            state: State::Idle,
            toggle: None,
        })
    }

    // Let PadPal output its own binding even when it uses the same key.
    pub(super) fn matches_output(&self, input: &INPUT) -> bool {
        self.key != 0
            && input.r#type == INPUT_KEYBOARD
            && unsafe { input.Anonymous.ki.wVk } == self.key
    }

    pub(super) fn update(&mut self, enabled: bool, held: &mut HeldInput) -> bool {
        if !enabled || self.key == 0 || held.0.values().any(|input| self.matches_output(input)) {
            self.release();
            return false;
        }
        match self.state {
            State::Failed => return false,
            State::Idle if !tray::confirmed_user_lock() => return false,
            State::Idle => {
                if let Err(error) = self.register() {
                    self.state = State::Failed;
                    event(
                        150,
                        true,
                        &format!("Shift shortcut unavailable during unlock: {error}"),
                    );
                    return false;
                }
            }
            State::Ready | State::Held => {}
        }
        // WM_HOTKEY signals the press only. Check for release only after
        // Windows delivers that shortcut, ignoring toggle and history bits.
        self.refresh(|vk| unsafe { GetAsyncKeyState(vk.into()) < 0 }, held)
    }

    fn refresh(&mut self, still_down: impl FnOnce(u16) -> bool, held: &mut HeldInput) -> bool {
        if !self.take_notification() && self.state != State::Held {
            return false;
        }
        if still_down(self.key) {
            self.state = State::Held;
            return true;
        }
        self.state = State::Ready;
        // Windows still flips lock indicators for registered shortcuts. Restore
        // them after key-up so the correction cannot end the physical hold.
        if self.toggle.is_some() && self.toggle != self.toggle_state() {
            let pair = [keyboard(self.key, true), keyboard(self.key, false)];
            if held.send(&pair) == 1 {
                held.send(&pair[1..]);
            }
            self.take_notification();
        }
        false
    }

    fn toggle_state(&self) -> Option<bool> {
        matches!(self.key, VK_CAPITAL | VK_NUMLOCK | VK_SCROLL)
            .then(|| unsafe { GetKeyState(self.key.into()) & 1 != 0 })
    }

    fn register(&mut self) -> io::Result<()> {
        // Windows reserves F12 for the debugger.
        if self.key == VK_F12 {
            return Err(io::Error::other("Reserved system shortcut."));
        }
        self.take_notification();
        check(unsafe { RegisterHotKey(null_mut(), ID, MOD_NOREPEAT, self.key.into()) })?;
        self.state = State::Ready;
        self.toggle = self.toggle_state();
        Ok(())
    }

    fn take_notification(&self) -> bool {
        let mut msg = MSG::default();
        let mut pressed = false;
        while unsafe { PeekMessageW(&mut msg, null_mut(), WM_HOTKEY, WM_HOTKEY, PM_REMOVE) } != 0 {
            pressed |= msg.message == WM_HOTKEY
                && msg.wParam == ID as usize
                && (msg.lParam >> 16) as u16 == self.key;
        }
        pressed
    }

    pub(super) fn release(&mut self) {
        if matches!(self.state, State::Ready | State::Held) {
            unsafe { UnregisterHotKey(null_mut(), ID) };
        }
        self.state = State::Idle;
        self.toggle = None;
    }
}

impl Drop for ShiftShortcut {
    fn drop(&mut self) {
        self.release();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{engine::Output, windows::output::WindowsOutput};
    use windows_sys::Win32::{
        System::Threading::GetCurrentThreadId,
        UI::{Input::KeyboardAndMouse::VK_F24, WindowsAndMessaging::PostThreadMessageW},
    };

    fn notify(id: i32, vk: u16) {
        let param = (vk as isize) << 16;
        assert_ne!(
            unsafe { PostThreadMessageW(GetCurrentThreadId(), WM_HOTKEY, id as usize, param) },
            0
        );
    }

    #[test]
    fn shortcut_requires_its_own_notification_and_stays_active_only_while_held() {
        for vk in [0x90, 0x41, 0x70, 0x61, 0xba] {
            let mut shortcut = ShiftShortcut::new(vk).unwrap();
            let mut held = HeldInput::default();
            // Create the thread queue. These messages never reach a keyboard or another app.
            assert!(!shortcut.take_notification());
            notify(ID + 1, vk);
            notify(ID, vk + 1);
            assert!(!shortcut.refresh(|_| panic!("Unrelated shortcut"), &mut held));
            notify(ID, vk);
            for down in [true, true, false] {
                let active = shortcut.refresh(
                    |key| {
                        assert_eq!(key, vk);
                        down
                    },
                    &mut held,
                );
                assert_eq!(active, down);
            }
            assert!(!shortcut.refresh(|_| panic!("Already released"), &mut held));
            notify(ID, vk);
            assert!(shortcut.refresh(|_| true, &mut held));
            assert!(!shortcut.update(false, &mut held));
            assert_eq!(shortcut.state, State::Idle);
            assert!(!shortcut.refresh(|_| panic!("Disconnected"), &mut held));
        }
    }

    #[test]
    fn disabled_invalid_and_synthetic_bindings_cannot_activate_shift() {
        assert!(ShiftShortcut::new(0x5b).is_err());
        assert!(ShiftShortcut::new(0x190).is_err());
        assert!(ShiftShortcut::new(VK_F12).unwrap().register().is_err());
        let mut held = HeldInput::default();
        assert!(!ShiftShortcut::new(0).unwrap().update(true, &mut held));
        let mut shortcut = ShiftShortcut::new(0x41).unwrap();
        let input = keyboard(0x41, true);
        assert!(shortcut.matches_output(&input));
        assert!(!shortcut.matches_output(&crate::windows::output::mouse(1, 0, 0, 0)));
        held.observe(input);
        assert!(!shortcut.update(true, &mut held));
        assert_eq!(shortcut.state, State::Idle);
        held.observe(keyboard(0x41, false));
        assert!(held.0.is_empty());
    }

    fn exercise_hotkey(vk: u16) {
        use std::time::{Duration, Instant};
        assert!(tray::session_is_unlocked() && tray::input_desktop_is_default());
        let mut shortcut = ShiftShortcut::new(vk).unwrap();
        shortcut.register().unwrap();
        let mut output = WindowsOutput::default();
        let mut held = HeldInput::default();
        assert!(!shortcut.update(true, &mut held));
        assert!(output.key(vk, true));
        let deadline = Instant::now() + Duration::from_millis(200);
        let pressed = loop {
            if shortcut.update(true, &mut held) {
                break true;
            }
            if Instant::now() >= deadline {
                break false;
            }
            std::thread::sleep(Duration::from_millis(2));
        };
        let repeated = shortcut.update(true, &mut held);
        assert!(output.key(vk, false));
        let released = !shortcut.update(true, &mut held);
        assert!(!shortcut.update(true, &mut held));
        assert!(!shortcut.update(false, &mut held));
        ShiftShortcut::new(vk).unwrap().register().unwrap();
        assert!(pressed && repeated && released);
    }

    #[test]
    #[ignore = "registers and sends F24 on an unlocked test desktop"]
    fn windows_delivers_a_registered_shortcut_and_releases_it_on_disconnect() {
        exercise_hotkey(VK_F24);
    }

    #[test]
    #[ignore = "registers and sends Num Lock on an unlocked test desktop"]
    fn windows_delivers_num_lock_as_a_hold() {
        assert!(tray::session_is_unlocked() && tray::input_desktop_is_default());
        // A fresh input queue sees the current toggle state. Restore it even
        // if the hotkey check failed, before propagating the test result.
        let toggled = || {
            std::thread::spawn(|| unsafe { GetKeyState(VK_NUMLOCK.into()) & 1 })
                .join()
                .unwrap()
        };
        let before = toggled();
        let result = std::panic::catch_unwind(|| exercise_hotkey(VK_NUMLOCK));
        let changed = toggled() != before;
        if changed {
            assert!(tray::session_is_unlocked() && tray::input_desktop_is_default());
            let mut output = WindowsOutput::default();
            assert!(output.key(VK_NUMLOCK, true));
            assert!(output.key(VK_NUMLOCK, false));
            assert_eq!(toggled(), before);
        }
        result.unwrap();
        assert!(!changed, "The registered shortcut changed Num Lock");
    }
}
