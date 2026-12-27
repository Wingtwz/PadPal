use std::{cell::Cell, ptr::null_mut};
use windows_sys::Win32::{
    Foundation::{LPARAM, LRESULT, WPARAM},
    System::LibraryLoader::GetModuleHandleW,
    UI::{
        Input::KeyboardAndMouse::{
            GetAsyncKeyState, VK_GAMEPAD_A, VK_GAMEPAD_RIGHT_THUMBSTICK_LEFT,
        },
        WindowsAndMessaging::*,
    },
};

const FIRST: u32 = VK_GAMEPAD_A as u32;
const LAST: u32 = VK_GAMEPAD_RIGHT_THUMBSTICK_LEFT as u32;

#[derive(Default, Clone, Copy)]
struct State {
    active: bool,
    shift_key: Option<u16>,
    held: Option<u16>,
    shift_down: bool,
    passed_key: Option<u16>,
    passed: u32,
    blocked: u32,
}

impl State {
    fn keyboard(&mut self, vk: u16, message: u32) -> bool {
        if self.passed_key == Some(vk) {
            if matches!(message, WM_KEYUP | WM_SYSKEYUP) {
                self.passed_key = None;
            }
            return false;
        }
        if self.held == Some(vk) {
            if matches!(message, WM_KEYUP | WM_SYSKEYUP) {
                self.held = None;
                self.shift_down = false;
            }
            return true;
        }
        if self.held.is_none()
            && self.shift_key == Some(vk)
            && matches!(message, WM_KEYDOWN | WM_SYSKEYDOWN)
        {
            self.held = Some(vk);
            self.shift_down = true;
            return true;
        }
        false
    }

    fn consume(&mut self, vk: u32, message: u32) -> bool {
        if !(FIRST..=LAST).contains(&vk) {
            return false;
        }
        let bit = 1 << (vk - FIRST);
        match message {
            WM_KEYDOWN | WM_SYSKEYDOWN => {
                // Repeats and releases follow the original down across layer changes.
                if (self.passed | self.blocked) & bit == 0 {
                    if self.active {
                        self.blocked |= bit;
                    } else {
                        self.passed |= bit;
                    }
                }
                self.blocked & bit != 0
            }
            WM_KEYUP | WM_SYSKEYUP => {
                let consumed = self.blocked & bit != 0;
                self.passed &= !bit;
                self.blocked &= !bit;
                consumed
            }
            _ => false,
        }
    }
}

// Windows runs the callback on the thread that pumps the tray messages.
thread_local! {
    static STATE: Cell<State> = Cell::new(State::default());
}

#[derive(Default)]
pub(super) struct Filter {
    hook: Option<HHOOK>,
    failed: bool,
}

impl Filter {
    pub(super) fn shift_key(&self, on_default: bool, key: Option<u16>) -> bool {
        let mut state = STATE.get();
        if !on_default {
            // Releases on another desktop never reach this hook. Keep only the
            // independent VK_GAMEPAD filter across the desktop transition.
            state.shift_key = None;
            state.held = None;
            state.passed_key = None;
            state.shift_down = false;
            STATE.set(state);
        } else if key != state.shift_key {
            // A key already down when armed must still deliver its release to Windows.
            state.passed_key = key
                .filter(|&vk| state.held != Some(vk) && unsafe { GetAsyncKeyState(vk as i32) < 0 });
            state.shift_key = key;
            state.shift_down = false;
            STATE.set(state);
        } else if let Some(vk) = state.passed_key {
            // The release may have happened on the other desktop before our hook ran.
            if unsafe { GetAsyncKeyState(vk.into()) } >= 0 {
                state.passed_key = None;
                STATE.set(state);
            }
        }
        state.shift_down
    }

    pub(super) fn update(&mut self, available: bool, active: bool) {
        self.configure(available, active, false);
    }

    fn configure(&mut self, available: bool, active: bool, persistent: bool) {
        if !available || (!active && !persistent && STATE.get().shift_key.is_none()) {
            self.failed = false;
            let mut state = STATE.get();
            state.active = false;
            STATE.set(state);
            // Drain only already blocked buttons. Never wait across desktop changes.
            if !available || (state.blocked == 0 && state.held.is_none()) {
                self.stop();
            }
            return;
        }
        if self.failed {
            return;
        }
        if self.hook.is_none() {
            unsafe {
                let hook = SetWindowsHookExW(
                    WH_KEYBOARD_LL,
                    Some(filter),
                    GetModuleHandleW(null_mut()),
                    0,
                );
                if hook.is_null() {
                    self.failed = true;
                    eprintln!(
                        "Gamepad filter unavailable: {}",
                        std::io::Error::last_os_error()
                    );
                    return;
                }
                self.hook = Some(hook);
                let mut state = STATE.get();
                for vk in FIRST..=LAST {
                    if GetAsyncKeyState(vk as i32) < 0 {
                        state.passed |= 1 << (vk - FIRST);
                    }
                }
                STATE.set(state);
            }
        }
        STATE.set(State {
            active,
            ..STATE.get()
        });
    }

    // Keep an existing hook while SDL reopens the device on a desktop change.
    pub(super) fn update_persistent(&mut self, connected: bool, normal: bool, active: bool) {
        let available = connected || (!normal && self.hook.is_some());
        self.configure(available, connected && active, true);
    }

    fn stop(&mut self) {
        if let Some(hook) = self.hook.take() {
            STATE.set(State::default());
            unsafe {
                UnhookWindowsHookEx(hook);
            }
        }
    }
}

impl Drop for Filter {
    fn drop(&mut self) {
        self.stop();
    }
}

fn filter_keyboard(vk: u16, message: u32) -> bool {
    let mut state = STATE.get();
    // A forwarded key-up also clears the key that was down when we armed.
    let block = state.keyboard(vk, message);
    STATE.set(state);
    block
}

unsafe extern "system" fn filter(code: i32, msg: WPARAM, param: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        let event = &*(param as *const KBDLLHOOKSTRUCT);
        let vk = event.vkCode;
        // Never feed PadPal's own synthetic output back into Shift.
        if event.flags & LLKHF_INJECTED == 0 && filter_keyboard(vk as u16, msg as u32) {
            return 1;
        }
        if (FIRST..=LAST).contains(&vk) {
            let mut state = STATE.get();
            let block = state.consume(vk, msg as u32);
            STATE.set(state);
            if block {
                return 1;
            }
        }
    }
    CallNextHookEx(null_mut(), code, msg, param)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shift_rearms_after_a_key_held_across_unlock_is_released() {
        for (vk, down, up) in [
            (0x43, WM_KEYDOWN, WM_KEYUP),
            (0x77, WM_SYSKEYDOWN, WM_SYSKEYUP),
        ] {
            STATE.set(State {
                shift_key: Some(vk),
                passed_key: Some(vk),
                ..Default::default()
            });
            assert!(!filter_keyboard(vk, down));
            assert!(!filter_keyboard(vk, up));
            assert!(filter_keyboard(vk, down));
            assert!(STATE.get().shift_down);
            assert!(filter_keyboard(vk, up));
            assert!(!STATE.take().shift_down);
        }
    }

    #[test]
    fn leaving_default_forgets_keyboard_holds_but_preserves_gamepad_pairs() {
        let mut state = State {
            shift_key: Some(0x41),
            active: true,
            ..Default::default()
        };
        assert!(state.keyboard(0x41, WM_KEYDOWN));
        assert!(state.consume(FIRST, WM_KEYDOWN));
        STATE.set(state);
        assert!(!Filter::default().shift_key(false, Some(0x41)));
        let mut after = STATE.take();
        assert_eq!(after.held, None);
        assert!(!after.keyboard(0x41, WM_KEYDOWN));
        assert!(after.consume(FIRST, WM_KEYUP));
    }

    #[test]
    fn keyboard_shift_drains_repeats_and_release_after_disable() {
        let mut state = State {
            shift_key: Some(145),
            ..Default::default()
        };
        assert!(!state.keyboard(27, WM_KEYDOWN));
        assert!(state.keyboard(145, WM_KEYDOWN));
        assert!(state.shift_down);
        state.shift_key = None;
        state.shift_down = false;
        assert!(state.keyboard(145, WM_KEYDOWN));
        assert!(!state.shift_down);
        assert!(state.keyboard(145, WM_KEYUP));
        assert!(!state.keyboard(145, WM_KEYDOWN));
    }

    #[test]
    fn only_gamepad_virtual_keys() {
        let mut state = State {
            active: true,
            ..Default::default()
        };
        for vk in 0..=255 {
            let expected = (0xc3..=0xda).contains(&vk);
            assert_eq!(state.consume(vk, WM_KEYDOWN), expected);
            assert_eq!(state.consume(vk, WM_KEYUP), expected);
        }
    }

    #[test]
    fn preserve_paired_events_across_layer_changes() {
        let mut state = State::default();
        assert!(!state.consume(FIRST, WM_KEYDOWN));
        state.active = true;
        assert!(!state.consume(FIRST, WM_KEYDOWN));
        assert!(state.consume(LAST, WM_SYSKEYDOWN));
        assert!(!state.consume(FIRST, WM_KEYUP));
        assert!(state.consume(FIRST, WM_KEYDOWN));
        state.active = false;
        assert!(state.consume(LAST, WM_SYSKEYUP));
        assert!(!state.consume(FIRST + 1, WM_KEYDOWN));
        assert!(state.consume(FIRST, WM_KEYDOWN));
        assert!(state.consume(FIRST, WM_KEYUP));
        assert_eq!(state.blocked, 0);
        assert!(!state.consume(FIRST + 1, WM_KEYUP));
        assert!(!state.consume(FIRST, WM_KEYUP));
    }
}
