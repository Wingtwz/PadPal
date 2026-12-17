//! Digital gamepad fallback for an XInput device in a locked console session.
//! Only gamepad VKs are eligible. No keyboard hooks, history or input logging.
use super::sdl::Reader;
use std::ptr::null_mut;
use windows_sys::Win32::UI::{
    Input::KeyboardAndMouse::{
        GetAsyncKeyState, RegisterHotKey, UnregisterHotKey, MOD_NOREPEAT, VK_GAMEPAD_A,
        VK_GAMEPAD_RIGHT_THUMBSTICK_LEFT,
    },
    WindowsAndMessaging::{PeekMessageW, MSG, PM_REMOVE, WM_HOTKEY},
};

const FIRST: u16 = VK_GAMEPAD_A;
const LAST: u16 = VK_GAMEPAD_RIGHT_THUMBSTICK_LEFT;
const COUNT: u16 = LAST - FIRST + 1;
const ID: i32 = 0x4700;

#[derive(Default, Clone, Copy)]
pub(super) struct Buttons(u32);

impl Buttons {
    pub(super) fn from_bytes(bytes: [u8; 3]) -> Self {
        Self(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], 0]))
    }

    fn pressed(self, bit: u32) -> bool {
        self.0 & (1 << bit) != 0
    }

    pub(super) fn stick(self, horizontal: i32) -> Option<[i16; 2]> {
        let axes = [self.axis(horizontal), self.axis(horizontal + 1)];
        (axes != [0, 0]).then_some(axes)
    }

    fn axis(self, index: i32) -> i16 {
        let (negative, positive) = match index {
            0 => (19, 18),
            1 => (16, 17),
            2 => (23, 22),
            3 => (20, 21),
            4 => return if self.pressed(6) { i16::MAX } else { 0 },
            5 => return if self.pressed(7) { i16::MAX } else { 0 },
            _ => return 0,
        };
        (i16::from(self.pressed(positive)) - i16::from(self.pressed(negative))) * i16::MAX
    }

    pub(super) fn matches(self, reader: &Reader) -> bool {
        // SDL gamepad order. Guide and raw joystick controls have no VK equivalent.
        let bit = match *reader {
            Reader::PadButton(i @ 0..=3) => i,
            Reader::PadButton(4) => 13,
            Reader::PadButton(6) => 12,
            Reader::PadButton(i @ 7..=8) => i + 7,
            Reader::PadButton(9) => 5,
            Reader::PadButton(10) => 4,
            Reader::PadButton(i @ 11..=14) => i - 3,
            Reader::PadAxis(i, sign) => return i32::from(self.axis(i)) * sign > 0,
            _ => return false,
        };
        self.pressed(bit as u32)
    }
}

#[derive(Default)]
pub(super) struct Reservation {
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

    fn drain_hotkeys(&self) -> u32 {
        let mut bits = 0u32;
        // The emitter owns this thread. Drain only the fixed gamepad registrations.
        let mut msg = MSG::default();
        while unsafe { PeekMessageW(&mut msg, null_mut(), WM_HOTKEY, WM_HOTKEY, PM_REMOVE) } != 0 {
            if let Some(i) = msg
                .wParam
                .checked_sub(ID as usize)
                .filter(|&i| i < self.count as usize)
            {
                if (msg.lParam as u32 >> 16) == u32::from(FIRST) + i as u32 {
                    bits |= 1 << i;
                }
            }
        }
        bits
    }

    pub(super) fn poll(&mut self, enabled: bool, exclusive: bool) -> [u8; 3] {
        if !enabled || !exclusive {
            self.release();
            self.failed = false;
        }
        if !enabled || (exclusive && !self.reserve()) {
            return [0; 3];
        }
        let mut bits = self.drain_hotkeys();
        for key in FIRST..=LAST {
            if unsafe { GetAsyncKeyState(i32::from(key)) } < 0 {
                bits |= 1 << (key - FIRST);
            }
        }
        let [a, b, c, _] = bits.to_le_bytes();
        [a, b, c]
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
        keys.poll(false, false);
        assert_eq!(keys.count, 0);
        assert!(keys.reserve());
        keys.poll(true, false);
        assert_eq!(keys.count, 0);
    }

    #[test]
    fn only_standard_gamepad_controls_are_mapped() {
        assert_eq!(COUNT, 24);
        for (index, bit) in [0, 1, 2, 3, 13, -1, 12, 14, 15, 5, 4, 8, 9, 10, 11]
            .into_iter()
            .enumerate()
        {
            for i in 0..24 {
                assert_eq!(
                    Buttons(1 << i).matches(&Reader::PadButton(index as i32)),
                    i == bit
                );
            }
        }
        let all = Buttons::from_bytes([255; 3]);
        assert!(!all.matches(&Reader::Button(0)));
        assert!(!all.matches(&Reader::PadButton(15)));
        assert_eq!(all.axis(0), 0);
        assert!(all.matches(&Reader::PadAxis(4, 1)));
        assert!(Buttons(1 << 23).matches(&Reader::PadAxis(2, -1)));
        assert_eq!(Buttons(1 << 16).axis(1), -32767);
        assert_eq!(Buttons(1 << 21).axis(3), 32767);
    }
}
