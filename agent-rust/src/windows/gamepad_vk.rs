//! Suppress native controller navigation only. Never read or translate key state.
use std::ptr::null_mut;
use windows_sys::Win32::UI::{
    Input::KeyboardAndMouse::{
        RegisterHotKey, UnregisterHotKey, MOD_NOREPEAT, VK_GAMEPAD_A,
        VK_GAMEPAD_RIGHT_THUMBSTICK_LEFT,
    },
    WindowsAndMessaging::{PeekMessageW, MSG, PM_REMOVE, WM_HOTKEY},
};

const FIRST: u16 = VK_GAMEPAD_A;
const LAST: u16 = VK_GAMEPAD_RIGHT_THUMBSTICK_LEFT;
const COUNT: u16 = LAST - FIRST + 1;
const ID: i32 = 0x4700;

// Match the configurator: only an explicit zero disables native navigation.
fn native_navigation_enabled() -> bool {
    use windows_sys::{
        core::w,
        Win32::System::Registry::{RegGetValueW, HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD},
    };
    let mut enabled = 1u32;
    let mut size = 4;
    let status = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            w!("SOFTWARE\\Microsoft\\Input\\Settings\\ControllerProcessor\\ControllerToVKMapping"),
            w!("Enabled"),
            RRF_RT_REG_DWORD,
            null_mut(),
            (&mut enabled as *mut u32).cast(),
            &mut size,
        )
    };
    status != 0 || size != 4 || enabled != 0
}

#[derive(Default)]
pub(super) struct Reservation {
    native: Option<bool>,
    count: u16,
    failed: bool,
}

impl Reservation {
    fn release(&mut self) {
        if self.count == 0 {
            return;
        }
        while self.count > 0 {
            self.count -= 1;
            unsafe { UnregisterHotKey(null_mut(), ID + i32::from(self.count)) };
        }
        // Discard pending taps before another layer can acquire the controls.
        self.drain_hotkeys();
    }

    // All or nothing: never layer profile actions on top of unreserved navigation.
    fn reserve(&mut self) -> bool {
        if self.failed {
            return false;
        }
        while self.count < COUNT {
            let ok = unsafe {
                RegisterHotKey(
                    null_mut(),
                    ID + i32::from(self.count),
                    MOD_NOREPEAT,
                    u32::from(FIRST + self.count),
                )
            };
            if ok == 0 {
                self.release();
                self.failed = true;
                return false;
            }
            self.count += 1;
        }
        true
    }

    fn drain_hotkeys(&self) {
        // This private emitter thread only registers the 24 gamepad hotkeys.
        let mut msg = MSG::default();
        while unsafe { PeekMessageW(&mut msg, null_mut(), WM_HOTKEY, WM_HOTKEY, PM_REMOVE) } != 0 {}
    }

    pub(super) fn update(&mut self, active: bool) -> bool {
        if !active {
            self.release();
            self.failed = false;
            return true;
        }
        if !*self.native.get_or_insert_with(native_navigation_enabled) {
            return true;
        }
        let reserved = self.reserve();
        self.drain_hotkeys();
        reserved
    }
}

impl Drop for Reservation {
    fn drop(&mut self) {
        self.release();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "temporarily reserves only gamepad VKs on the test desktop"]
    fn reserve_and_restore_gamepad_navigation() {
        let mut keys = Reservation::default();
        assert!(keys.reserve());
        assert_eq!(keys.count, 24);
        // A second thread must fail cleanly if even the last VK is in use.
        keys.release();

        let registered =
            unsafe { RegisterHotKey(null_mut(), ID + 100, MOD_NOREPEAT, u32::from(LAST)) };
        assert_ne!(registered, 0);
        let (success, count) = std::thread::spawn(|| {
            let mut other = Reservation::default();
            (other.reserve(), other.count)
        })
        .join()
        .unwrap();
        unsafe { UnregisterHotKey(null_mut(), ID + 100) };
        assert_eq!((success, count), (false, 0));
        assert!(keys.reserve());
        assert!(keys.update(false));
        assert_eq!(keys.count, 0);
        assert!(keys.reserve());
        assert!(keys.update(false));
        assert_eq!(keys.count, 0);
    }
}
