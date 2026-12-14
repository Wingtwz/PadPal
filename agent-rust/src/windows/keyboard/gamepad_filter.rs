use std::{cell::Cell, ptr::null_mut};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, WPARAM},
    System::LibraryLoader::GetModuleHandleW,
    UI::{Input::KeyboardAndMouse::VK_GAMEPAD_A, WindowsAndMessaging::*},
};

// LowLevelKeyboardProc runs on the installing thread, which pumps tray messages.
// Only one overlay is open. Keep process queries out of the callback.
thread_local! {
    static TARGET: Cell<HWND> = const { Cell::new(null_mut()) };
    static HELD: Cell<bool> = const { Cell::new(false) };
}

pub(super) struct Filter(HHOOK);

fn shell_host(name: &str) -> bool {
    matches!(name, "startmenuexperiencehost.exe" | "searchhost.exe")
}

impl Filter {
    pub(super) fn install(target: HWND, overlay: HWND) -> Option<Self> {
        unsafe {
            if IsWindowVisible(overlay) == 0 || target != GetForegroundWindow() {
                return None;
            }
            let mut pid = 0;
            GetWindowThreadProcessId(target, &mut pid);
            if !shell_host(&super::super::exe_name(pid)?) {
                return None;
            }
            let hook = SetWindowsHookExW(
                WH_KEYBOARD_LL,
                Some(filter),
                GetModuleHandleW(null_mut()),
                0,
            );
            if hook.is_null() {
                eprintln!(
                    "Gamepad filter unavailable: {}",
                    std::io::Error::last_os_error()
                );
                return None;
            }
            TARGET.set(target);
            Some(Self(hook))
        }
    }
}

impl Drop for Filter {
    fn drop(&mut self) {
        TARGET.set(null_mut());
        HELD.set(false);
        unsafe {
            UnhookWindowsHookEx(self.0);
        }
    }
}

fn consume(msg: u32, focused: bool, held: bool) -> bool {
    match msg {
        WM_KEYDOWN => focused || held,
        WM_KEYUP => held,
        _ => false,
    }
}

unsafe extern "system" fn filter(code: i32, msg: WPARAM, param: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32
        && (*(param as *const KBDLLHOOKSTRUCT)).vkCode == u32::from(VK_GAMEPAD_A)
    {
        let target = TARGET.get();
        let focused = !target.is_null() && GetForegroundWindow() == target;
        if consume(msg as u32, focused, HELD.get()) {
            HELD.set(msg as u32 == WM_KEYDOWN);
            return 1;
        }
    }
    CallNextHookEx(null_mut(), code, msg, param)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn restrict_to_start_and_search() {
        assert!(shell_host("startmenuexperiencehost.exe"));
        assert!(shell_host("searchhost.exe"));
        assert!(!shell_host("explorer.exe"));
        assert!(!shell_host("mysearchhost.exe"));
    }

    #[test]
    fn pair_releases_only_with_consumed_presses() {
        assert!(!consume(WM_KEYDOWN, false, false));
        assert!(!consume(WM_KEYUP, true, false));
        assert!(consume(WM_KEYDOWN, true, false));
        assert!(consume(WM_KEYDOWN, true, true));
        assert!(consume(WM_KEYUP, false, true));
        assert!(!consume(WM_SYSKEYDOWN, true, false));
    }
}
