use super::{integrity, sdl::Sdl, tray, KernelHandle, Motion, Output, WindowsOutput};
use crate::profile::Profile;
use std::{
    collections::HashSet,
    mem::size_of,
    path::Path,
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{HWND, POINT, WAIT_TIMEOUT},
    System::Threading::{
        OpenProcess, WaitForSingleObject, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
    },
    UI::{
        Input::KeyboardAndMouse::{
            SendInput, INPUT, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, MOUSEEVENTF_MOVE,
        },
        WindowsAndMessaging::{
            GetAncestor, GetCursorPos, GetForegroundWindow, GetWindowThreadProcessId, IsWindow,
            WindowFromPoint, GA_ROOT,
        },
    },
};

const PROFILE: &str = r#"{
    "version":1,"name":"Handoff",
    "desktop":{"enabled":true,"toggle":["pad:back","pad:dpdown"],
        "cursor":{"stick":"left","deadZone":0.2,"speed":900,"acceleration":1},
        "bindings":{"padaxis:righttrigger:+":{"type":"mouse","button":"left"},
                    "pad:a":{"type":"keyboard","keys":["Space"],"mode":"tap"}}},
    "shift":{"enabled":false,"bindings":{}}
}"#;

pub(crate) fn run_handoff_probe(
    dll: &Path,
    target_pid: u32,
    target: usize,
    ready: impl FnOnce(),
) -> Result<(), String> {
    let target = target as HWND;
    let process = unsafe {
        OpenProcess(
            PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE,
            0,
            target_pid,
        )
    };
    let process = KernelHandle::checked(process, "OpenProcess for test window")?;
    if !matches!(integrity::process_integrity(target_pid), Ok(0x3000))
        || !same_window(target, target_pid)
    {
        return Err("The test window must belong to the designated elevated process.".into());
    }

    let profile = Profile::parse(PROFILE)?;
    let cursor = profile
        .cursor
        .as_ref()
        .ok_or("Missing probe cursor mapping.")?;
    let click = profile
        .controls
        .iter()
        .position(|control| matches!(control, crate::profile::Control::PadAxis(_, _)))
        .ok_or("Missing probe click.")?;
    let space = profile
        .controls
        .iter()
        .position(|control| matches!(control, crate::profile::Control::Pad(name) if name == "a"))
        .ok_or("Missing probe key.")?;
    let sdl = Sdl::load(dll)?;
    let mut pad = None;
    let mut rejected = HashSet::new();
    let mut down = vec![false; profile.controls.len()];
    let start = Instant::now();
    let mut previous = start;
    let mut next_discovery = start;
    let mut motion = Motion::default();
    let mut output = WindowsOutput::default();
    let mut armed = false;
    let mut was_click = false;
    let mut was_space = false;
    ready();

    while start.elapsed() < Duration::from_secs(90)
        && unsafe { WaitForSingleObject(process.0, 0) } == WAIT_TIMEOUT
        && same_window(target, target_pid)
    {
        let now = Instant::now();
        let elapsed = now.duration_since(previous).as_secs_f64().min(0.016);
        previous = now;
        sdl.pump();
        if pad
            .as_ref()
            .is_some_and(|controller: &super::sdl::Gamepad<'_>| !controller.connected())
        {
            pad = None;
            down.fill(false);
            armed = false;
        }
        if pad.is_none() && now >= next_discovery {
            pad = sdl.find_gamepad(&profile, "gamesir", &mut rejected)?;
            next_discovery = now + Duration::from_secs(1);
        }
        output.release_mouse();
        if let Some(controller) = pad.as_ref().filter(|_| {
            focused(target, target_pid)
                && tray::session_is_unlocked()
                && tray::input_desktop_is_default()
        }) {
            controller.read(&mut down);
            let ([x, y], moving) = motion.read(controller, cursor, elapsed);
            if armed {
                if (x != 0 || y != 0) && focused(target, target_pid) {
                    output.motion(MOUSEEVENTF_MOVE, x, y, 0);
                }
                if down[click] && !was_click && focused(target, target_pid) && cursor_over(target) {
                    output.click(crate::profile::MouseButton::Left);
                }
                if down[space] && !was_space && focused(target, target_pid) {
                    tap_space();
                }
            } else {
                armed = !moving && !down[click] && !down[space];
                motion.reset();
            }
            was_click = down[click];
            was_space = down[space];
        } else {
            armed = false;
            motion.reset();
        }
        thread::sleep(Duration::from_millis(if pad.is_some() { 8 } else { 100 }));
    }
    output.release_mouse();
    Ok(())
}

fn same_window(target: HWND, pid: u32) -> bool {
    let mut owner = 0;
    unsafe {
        IsWindow(target) != 0 && GetWindowThreadProcessId(target, &mut owner) != 0 && owner == pid
    }
}

fn focused(target: HWND, pid: u32) -> bool {
    unsafe { GetForegroundWindow() == target && same_window(target, pid) }
}

fn cursor_over(target: HWND) -> bool {
    let mut point = POINT::default();
    unsafe {
        GetCursorPos(&mut point) != 0 && GetAncestor(WindowFromPoint(point), GA_ROOT) == target
    }
}

fn tap_space() {
    let inputs = [0, KEYEVENTF_KEYUP].map(|flags| {
        let mut input = INPUT {
            r#type: INPUT_KEYBOARD,
            ..Default::default()
        };
        input.Anonymous.ki = KEYBDINPUT {
            wVk: 0x20,
            dwFlags: flags,
            ..Default::default()
        };
        input
    });
    let sent = unsafe { SendInput(2, inputs.as_ptr(), size_of::<INPUT>() as i32) };
    if sent == 1 {
        unsafe { SendInput(1, &inputs[1], size_of::<INPUT>() as i32) };
    }
}
