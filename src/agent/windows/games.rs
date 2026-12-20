use super::{exe_name, Profile};
use std::time::{Duration, Instant};
use windows_sys::Win32::{
    Foundation::{HWND, POINT, RECT},
    Graphics::Gdi::{
        ClientToScreen, GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONULL,
    },
    UI::WindowsAndMessaging::*,
};

// Use the client area: a maximized frame may extend beyond the monitor even
// though the taskbar and title bar are still visible.
fn covers(client: RECT, monitor: RECT) -> bool {
    monitor.right > monitor.left
        && monitor.bottom > monitor.top
        && client.left <= monitor.left + 1
        && client.top <= monitor.top + 1
        && client.right >= monitor.right - 1
        && client.bottom >= monitor.bottom - 1
}

pub(super) fn foreground_fullscreen() -> bool {
    fullscreen(unsafe { GetForegroundWindow() })
}

fn fullscreen(window: HWND) -> bool {
    unsafe {
        if window.is_null()
            || window == GetShellWindow()
            || window == GetDesktopWindow()
            || IsWindowVisible(window) == 0
            || IsIconic(window) != 0
        {
            return false;
        }
        let mut name = [0u16; 32];
        let len = GetClassNameW(window, name.as_mut_ptr(), name.len() as i32);
        if [
            "Progman",
            "WorkerW",
            "Shell_TrayWnd",
            "Shell_SecondaryTrayWnd",
        ]
        .iter()
        .any(|class| {
            name[..len as usize]
                .iter()
                .copied()
                .eq(class.encode_utf16())
        }) {
            return false;
        }
        let mut monitor = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        let mut client = RECT::default();
        let mut origin = POINT::default();
        let screen = MonitorFromWindow(window, MONITOR_DEFAULTTONULL);
        if screen.is_null()
            || GetMonitorInfoW(screen, &mut monitor) == 0
            || GetClientRect(window, &mut client) == 0
            || ClientToScreen(window, &mut origin) == 0
        {
            return false;
        }
        client.left = origin.x;
        client.top = origin.y;
        client.right += origin.x;
        client.bottom += origin.y;
        covers(client, monitor.rcMonitor)
    }
}

// Match the foreground executable, not the Chromium window class shared by
// many desktop apps. exe_name normalizes the basename to lowercase.
fn is_browser(name: &str) -> bool {
    matches!(
        name,
        "chrome.exe"
            | "msedge.exe"
            | "firefox.exe"
            | "brave.exe"
            | "opera.exe"
            | "opera_gx.exe"
            | "vivaldi.exe"
            | "chromium.exe"
            | "zen.exe"
            | "librewolf.exe"
            | "waterfox.exe"
            | "arc.exe"
            | "floorp.exe"
    )
}

#[derive(Default)]
pub(super) struct Foreground {
    pid: u32,
    window: usize,
    next_check: Option<Instant>,
    pub legacy: bool,
    browser: bool,
    full: bool,
    resumed: Option<(u32, usize)>,
}

impl Foreground {
    pub fn refresh(&mut self, pid: u32, profile: &Profile, now: Instant) {
        if !profile.pause_on_fullscreen && profile.suspend.is_empty() {
            return;
        }
        if self.pid == pid && self.next_check.is_some_and(|t| now < t) {
            return;
        }
        let window = unsafe { GetForegroundWindow() };
        let mut current = 0;
        unsafe {
            GetWindowThreadProcessId(window, &mut current);
        }
        if current != pid {
            return;
        }
        if self.pid != pid {
            let check_browser = profile.pause_on_fullscreen && profile.exclude_browsers;
            if check_browser || !profile.suspend.is_empty() {
                let name = exe_name(pid);
                self.legacy = name.as_ref().is_some_and(|n| profile.suspend.contains(n));
                self.browser = check_browser && name.as_deref().is_some_and(is_browser);
            }
        }
        // F11 and borderless transitions often keep the same window and process.
        self.next_check = Some(now + Duration::from_millis(150));
        self.observe(
            pid,
            window as usize,
            profile.pause_on_fullscreen && !self.legacy && !self.browser && fullscreen(window),
        );
    }

    fn observe(&mut self, pid: u32, window: usize, full: bool) {
        self.pid = pid;
        self.window = window;
        self.full = full;
        if !full && self.resumed == Some((pid, window)) {
            self.resumed = None;
        }
    }

    pub fn paused(&self, manual: bool) -> bool {
        manual && self.full && self.resumed != Some((self.pid, self.window))
    }
    pub fn manual_change(&mut self, enabled: bool) {
        self.resumed = (enabled && self.full).then_some((self.pid, self.window));
    }
    pub fn profile_changed(&mut self, enabled: bool) {
        let resumed = if enabled { self.resumed } else { None };
        *self = Self {
            resumed,
            ..Default::default()
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn browser_names_are_exact() {
        for name in [
            "chrome.exe",
            "firefox.exe",
            "brave.exe",
            "msedge.exe",
            "opera.exe",
            "vivaldi.exe",
        ] {
            assert!(is_browser(name));
        }
        for name in [
            "game.exe",
            "vlc.exe",
            "msedgewebview2.exe",
            "chromehelper.exe",
            "",
        ] {
            assert!(!is_browser(name));
        }
    }
    #[test]
    #[ignore = "Requires a Windows desktop"]
    fn native_window_transitions() {
        use std::ptr::{null, null_mut};
        unsafe {
            let hwnd = CreateWindowExW(
                WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_LAYERED | WS_EX_TRANSPARENT,
                windows_sys::core::w!("STATIC"),
                null(),
                WS_POPUP,
                40,
                40,
                320,
                240,
                null_mut(),
                null_mut(),
                null_mut(),
                null(),
            );
            assert!(!hwnd.is_null());
            assert_ne!(SetLayeredWindowAttributes(hwnd, 0, 0, LWA_ALPHA), 0);
            let mut monitor = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            assert_ne!(
                GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONULL), &mut monitor),
                0
            );
            let m = monitor.rcMonitor;
            let resize = |height| {
                assert_ne!(
                    SetWindowPos(
                        hwnd,
                        HWND_BOTTOM,
                        m.left,
                        m.top,
                        m.right - m.left,
                        height,
                        SWP_NOACTIVATE | SWP_SHOWWINDOW
                    ),
                    0
                );
            };
            resize(m.bottom - m.top - 40);
            assert!(!fullscreen(hwnd));
            resize(m.bottom - m.top);
            assert!(fullscreen(hwnd));
            resize(m.bottom - m.top - 40);
            assert!(!fullscreen(hwnd));
            ShowWindow(hwnd, SW_HIDE);
            assert!(!fullscreen(hwnd));
            assert!(!fullscreen(GetShellWindow()));
            DestroyWindow(hwnd);
        }
    }
    #[test]
    fn fullscreen_on_primary_or_secondary_monitor() {
        for (left, top) in [(0, 0), (-1920, 0), (1920, -1080)] {
            let m = RECT {
                left,
                top,
                right: left + 1920,
                bottom: top + 1080,
            };
            assert!(covers(m, m));
            assert!(covers(
                RECT {
                    left: left + 1,
                    ..m
                },
                m
            ));
            assert!(!covers(
                RECT {
                    bottom: m.bottom - 40,
                    ..m
                },
                m
            ));
            assert!(!covers(RECT { top: top + 32, ..m }, m));
            assert!(!covers(
                RECT {
                    right: left + 960,
                    ..m
                },
                m
            ));
        }
    }
    #[test]
    fn fullscreen_override_is_scoped_to_the_window() {
        let mut fg = Foreground::default();
        fg.observe(1, 10, true);
        assert!(fg.paused(true));
        assert!(!fg.paused(false));
        fg.observe(2, 20, false);
        assert!(!fg.paused(true));
        fg.observe(1, 10, true);
        assert!(fg.paused(true));
        fg.manual_change(true);
        assert!(!fg.paused(true));
        fg.profile_changed(true);
        fg.observe(1, 10, true);
        assert!(!fg.paused(true));
        fg.observe(2, 20, true);
        assert!(fg.paused(true));
        fg.observe(1, 10, true);
        assert!(!fg.paused(true));
        fg.observe(1, 10, false);
        fg.observe(1, 10, true);
        assert!(fg.paused(true));
    }

    #[test]
    fn disabled_setting_and_manual_off_never_enable_output() {
        let mut fg = Foreground::default();
        let mut profile = Profile::parse(include_str!("../../../profiles/Base.json")).unwrap();
        profile.pause_on_fullscreen = false;
        fg.refresh(0, &profile, Instant::now());
        assert!(fg.next_check.is_none());
        assert!(!fg.paused(true));
        fg.observe(1, 10, true);
        assert!(!fg.paused(false));
        fg.manual_change(true);
        assert!(!fg.paused(true));
        fg.manual_change(false);
        assert!(!fg.paused(false));
        fg.observe(2, 20, false);
        assert!(!fg.paused(false));
        fg.profile_changed(false);
        assert!(!fg.paused(true));
    }
}
