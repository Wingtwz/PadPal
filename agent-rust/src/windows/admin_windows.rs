use super::{integrity, sdl::Sdl, tray, Foreground, Motion, Output, WindowsOutput};
use crate::{engine::Engine, profile::Profile};
use std::{
    collections::HashSet,
    path::Path,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{HANDLE, HWND, POINT, WAIT_OBJECT_0, WAIT_TIMEOUT},
    System::RemoteDesktop::WTSGetActiveConsoleSessionId,
    System::Threading::WaitForSingleObject,
    UI::{
        Input::KeyboardAndMouse::{MOUSEEVENTF_HWHEEL, MOUSEEVENTF_MOVE, MOUSEEVENTF_WHEEL},
        WindowsAndMessaging::{
            GetAncestor, GetCursorPos, GetForegroundWindow, GetWindowThreadProcessId,
            WindowFromPoint, GA_ROOT,
        },
    },
};

struct GuardedOutput {
    output: WindowsOutput,
    target: HWND,
    pid: u32,
    session: u32,
    stop: HANDLE,
    service: Option<HANDLE>,
}

impl GuardedOutput {
    fn wait(&self, milliseconds: u32) -> u32 {
        if let Some(service) = self.service {
            let handles = [self.stop, service];
            unsafe {
                windows_sys::Win32::System::Threading::WaitForMultipleObjects(
                    handles.len() as u32,
                    handles.as_ptr(),
                    0,
                    milliseconds,
                )
            }
        } else {
            unsafe { WaitForSingleObject(self.stop, milliseconds) }
        }
    }

    fn current(&self) -> bool {
        !self.target.is_null()
            && unsafe { GetForegroundWindow() == self.target }
            && window_pid(self.target) == self.pid
            && tray::input_desktop_is_default()
            && unsafe { WTSGetActiveConsoleSessionId() } == self.session
            && self.wait(0) == WAIT_TIMEOUT
    }

    fn cursor_over_target(&self) -> bool {
        let mut point = POINT::default();
        unsafe {
            GetCursorPos(&mut point) != 0
                && GetAncestor(WindowFromPoint(point), GA_ROOT) == self.target
        }
    }
}

impl Output for GuardedOutput {
    fn key(&mut self, key: u16, pressed: bool) -> bool {
        // Key-up may complete a previously accepted press after the focus leaves.
        (!pressed || self.current()) && self.output.key(key, pressed)
    }
    fn click(&mut self, button: crate::profile::MouseButton) {
        if self.current() && self.cursor_over_target() {
            self.output.click(button);
        }
    }
}

pub(crate) fn run_admin_windows(
    directory: &Path,
    stop: HANDLE,
    session: u32,
    service: Option<HANDLE>,
    ready: impl FnOnce(),
) -> Result<(), String> {
    let profile = Profile::load(&directory.join("Profile.json"))?;
    let sdl = Sdl::load(&directory.join("SDL3.dll"))?;
    let mut device = None;
    let mut rejected = HashSet::new();
    let mut down = vec![false; profile.controls.len()];
    let mut cursor = Motion::default();
    let mut scroll = Motion::default();
    let mut engine = Engine::new(&profile);
    let mut foreground = Foreground::default();
    let mut output = GuardedOutput {
        output: WindowsOutput::default(),
        target: std::ptr::null_mut(),
        pid: 0,
        session,
        stop,
        service,
    };
    let start = Instant::now();
    let mut previous = start;
    let mut next_discovery = start;
    let mut previous_pid = 0;
    let mut high = false;
    ready();

    let result = loop {
        match output.wait(0) {
            result if result == WAIT_OBJECT_0 || result == WAIT_OBJECT_0 + 1 => break Ok(()),
            WAIT_TIMEOUT => {}
            _ => {
                break Err(format!(
                    "Waiting for service stop: {}",
                    std::io::Error::last_os_error()
                ))
            }
        }
        let now = Instant::now();
        if unsafe { WTSGetActiveConsoleSessionId() } != session
            || (service.is_none() && start.elapsed() >= Duration::from_secs(90))
        {
            break Ok(());
        }
        let elapsed = now.duration_since(previous).as_secs_f64().min(0.016);
        previous = now;
        sdl.pump();
        if device
            .as_ref()
            .is_some_and(|pad: &super::sdl::Gamepad<'_>| !pad.connected())
        {
            device = None;
            down.fill(false);
            engine.reset(&mut output);
            next_discovery = now;
        }
        if device.is_none() && now >= next_discovery {
            match sdl.find_gamepad(&profile, "*", &mut rejected) {
                Ok(found) => device = found,
                Err(error) => break Err(error),
            }
            next_discovery = now + Duration::from_secs(1);
        }

        if let Some(pad) = &device {
            pad.poll_rumble();
        }
        let window = unsafe { GetForegroundWindow() };
        let pid = window_pid(window);
        if previous_pid != pid {
            previous_pid = pid;
            high = pid != 0
                && integrity::process_integrity(pid)
                    .is_ok_and(|level| (0x3000..0x4000).contains(&level));
        }
        let target = if high && tray::session_is_unlocked() && tray::input_desktop_is_default() {
            window
        } else {
            std::ptr::null_mut()
        };
        if output.target != target || output.pid != pid {
            engine.reset(&mut output);
            cursor.reset();
            scroll.reset();
            down.fill(false);
            output.target = target;
            output.pid = pid;
        }
        output.output.release_mouse();
        if let Some(pad) = device.as_ref().filter(|_| !target.is_null()) {
            pad.read(&mut down);
            foreground.refresh(pid, &profile, now);
            let (desktop, changed) = engine.update_with_fullscreen(
                &down,
                foreground.legacy,
                foreground.paused(engine.desktop_on),
                now,
                &mut output,
            );
            if changed {
                foreground.manual_change(engine.desktop_on);
                if profile.vibrate_on_toggle {
                    pad.toggle_rumble(engine.desktop_on);
                }
            }
            let shift = profile.shift.is_some_and(|index| down[index]);
            if desktop || shift {
                if let Some(mapping) = &profile.cursor {
                    let ([x, y], _) = cursor.read(pad, mapping, elapsed);
                    if (x != 0 || y != 0) && output.current() {
                        output.output.motion(MOUSEEVENTF_MOVE, x, y, 0);
                    }
                }
                if let Some(mapping) = &profile.scroll {
                    let ([x, y], _) = scroll.read_wheel(pad, mapping, elapsed);
                    if output.current() && output.cursor_over_target() {
                        if x != 0 {
                            output.output.motion(MOUSEEVENTF_HWHEEL, 0, 0, x);
                        }
                        if y != 0 && output.current() {
                            output.output.motion(MOUSEEVENTF_WHEEL, 0, 0, -y);
                        }
                    }
                }
            } else {
                cursor.reset();
                scroll.reset();
            }
        } else {
            engine.reset(&mut output);
            cursor.reset();
            scroll.reset();
        }
        match output.wait(if target.is_null() { 50 } else { 8 }) {
            result if result == WAIT_OBJECT_0 || result == WAIT_OBJECT_0 + 1 => break Ok(()),
            WAIT_TIMEOUT => {}
            _ => {
                break Err(format!(
                    "Waiting for service stop: {}",
                    std::io::Error::last_os_error()
                ))
            }
        }
    };
    engine.reset(&mut output);
    output.output.release_mouse();
    result
}

fn window_pid(window: HWND) -> u32 {
    let mut pid = 0;
    if !window.is_null() {
        unsafe { GetWindowThreadProcessId(window, &mut pid) };
    }
    pid
}
