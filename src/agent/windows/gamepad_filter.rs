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
    passed: u32,
    blocked: u32,
}

impl State {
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
    pub(super) fn update(&mut self, available: bool, active: bool) {
        self.configure(available, active, false);
    }

    fn configure(&mut self, available: bool, active: bool, persistent: bool) {
        if !available || (!active && !persistent) {
            self.failed = false;
            let mut state = STATE.get();
            state.active = false;
            STATE.set(state);
            // Drain only already blocked buttons. Never wait across desktop changes.
            if !available || state.blocked == 0 {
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
                let mut state = State::default();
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

unsafe extern "system" fn filter(code: i32, msg: WPARAM, param: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        let vk = (*(param as *const KBDLLHOOKSTRUCT)).vkCode;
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
