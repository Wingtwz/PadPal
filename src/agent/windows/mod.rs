#[allow(dead_code)]
fn appearance_flags() -> u32 {
    session_user::console_dword(r"Software\DesktopController", "KeyboardV1")
        .filter(|v| *v < 16)
        .unwrap_or_default()
}

fn english() -> bool {
    appearance_flags() & 8 != 0
}

fn localized(es: &'static str, en: &'static str) -> &'static str {
    if english() {
        en
    } else {
        es
    }
}

// Shift shares the Desktop stick settings even when Desktop is paused.
// The on-screen keyboard keeps the cursor and reserves the scroll stick.
fn stick_outputs(desktop: bool, shift: bool, keyboard_open: bool) -> (bool, bool) {
    let active = desktop || shift;
    (active || keyboard_open, active && !keyboard_open)
}

#[cfg(test)]
#[test]
fn shift_keeps_both_sticks_available_while_desktop_is_off() {
    assert_eq!(stick_outputs(false, false, false), (false, false));
    assert_eq!(stick_outputs(false, true, false), (true, true));
    assert_eq!(stick_outputs(true, false, false), (true, true));
    assert_eq!(stick_outputs(false, true, true), (true, false));
    assert_eq!(stick_outputs(false, false, true), (true, false));
}

pub(crate) const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
#[allow(dead_code)]
pub(crate) const DEV: bool = is_dev_version(APP_VERSION);

const fn is_dev_version(version: &str) -> bool {
    let mut bytes = version.as_bytes();
    while let Some(prefix) = bytes.first_chunk::<3>() {
        if prefix.eq_ignore_ascii_case(b"dev") {
            return true;
        }
        bytes = bytes.split_at(1).1;
    }
    false
}

#[cfg(test)]
#[test]
fn development_flag_matches_version() {
    assert_eq!(DEV, APP_VERSION.to_ascii_lowercase().contains("dev"));
    for version in ["0.1.3-dev", "0.1.3-dev-winlogon", "0.1.3-test.DeV.2"] {
        assert!(is_dev_version(version));
    }
    assert!(!is_dev_version("0.1.3"));
    assert!(!is_dev_version("0.1.3-beta.1"));
}

#[allow(
    dead_code,
    reason = "Only the service calls this module through the shared Windows code"
)]
mod admin_windows;
mod editor;
mod gamepad_filter;
mod games;
use games::Foreground;
#[path = "handoff_probe.rs"]
#[allow(dead_code)]
mod handoff_probe;
mod integrity;
pub(crate) mod ipc;
#[cfg(feature = "ipc-probe")]
pub(crate) mod ipc_probe;
mod keyboard;
mod lock_xinput;
mod sdl;
mod secure_desktop;
pub(crate) mod service_control;
pub(crate) fn check_sdl(path: &Path) -> Result<(), String> {
    Sdl::load(path).map(|_| ())
}
pub(crate) mod session_user;
mod tray;
mod winlogon_emitter;

#[allow(unused_imports)]
pub use winlogon_emitter::run as run_winlogon_emitter;

#[allow(dead_code)]
pub fn unregister_service() -> Result<(), String> {
    service_control::unregister_command()
}

#[allow(dead_code)]
pub fn probe_winlogon_output(
    direct: bool,
    variant: &str,
    target: &'static str,
) -> Result<(), String> {
    integrity::require_elevation()?;
    let exe = std::env::current_exe().map_err(|error| error.to_string())?;
    let profile =
        Profile::load(&service_control::data_dir(exe.parent().unwrap()).join("Profile.json"))?;
    let sdl = Sdl::load(&service_control::sdl_path(exe.parent().unwrap()))?;
    let emitter = if variant == "broker" {
        None
    } else {
        Some(
            secure_desktop::WinlogonOutput::start_on_winlogon(direct, target)
                .map_err(|error| error.to_string())?,
        )
    };
    let axis = profile
        .cursor
        .as_ref()
        .map(|cursor| cursor.horizontal_axis)
        .ok_or("The probe requires a cursor stick.")?;

    secure_desktop::event(121, false, &format!("Winlogon {variant} probe ready."));
    let mut device = None;
    let mut rejected = HashSet::new();
    let mut armed = false;
    let start = Instant::now();
    let mut discovery = start;
    while start.elapsed() < Duration::from_secs(if variant == "boot" { 120 } else { 60 }) {
        sdl.pump();
        if device
            .as_ref()
            .is_some_and(|pad: &Gamepad<'_>| !pad.connected())
        {
            device = None;
            armed = false;
        }
        let now = Instant::now();
        if device.is_none() && now >= discovery {
            discovery = now + Duration::from_secs(1);
            rejected.clear();
            device = sdl.find_gamepad(&profile, "*", &mut rejected)?;
        }
        if tray::input_desktop_is("Winlogon")
            && (target != "logonui.exe"
                || exe_name(integrity::foreground_pid()).as_deref() == Some(target))
        {
            if let Some(pad) = device.as_ref() {
                let value = pad.axis(axis).unsigned_abs();
                if value < 5000 {
                    armed = true;
                } else if armed && value > 16000 {
                    let inputs = [mouse(MOUSEEVENTF_MOVE, 15, 0, 0)];
                    let sent = if let Some(emitter) = &emitter {
                        emitter.send(&inputs)
                    } else {
                        match winlogon_emitter::Emitter::start() {
                            Ok(mut emitter) => emitter.send(&inputs),
                            Err(error) => {
                                secure_desktop::event(111, true, &format!("Winlogon broker probe could not start the emitter: {error}"));
                                return Err(error.to_string());
                            }
                        }
                    };
                    secure_desktop::event(
                        122,
                        sent == 0,
                        &format!(
                            "Winlogon {variant} probe: SendInput accepted {sent}/1 pointer events."
                        ),
                    );
                    return Ok(());
                }
            }
        } else {
            armed = false;
        }
        std::thread::sleep(Duration::from_millis(16));
    }
    secure_desktop::event(
        123,
        true,
        &format!("Winlogon {variant} probe timed out before sending pointer input."),
    );
    Ok(())
}

#[allow(unused_imports)]
pub(crate) use admin_windows::run_admin_windows;
#[allow(unused_imports)]
pub(crate) use handoff_probe::run_handoff_probe;
pub use integrity::diagnose_foreground;

use crate::{
    engine::{Engine, Output},
    profile::{Cursor, Profile},
};
use sdl::{Gamepad, Sdl};
use std::{
    collections::HashSet,
    mem::size_of,
    path::{Path, PathBuf},
    process::Command,
    ptr::null,
    time::{Duration, Instant},
};
use tray::Tray;
use windows_sys::{
    core::w,
    Win32::{
        Foundation::{CloseHandle, FILETIME, HANDLE, WAIT_ABANDONED, WAIT_OBJECT_0},
        System::{
            Console::{SetConsoleCtrlHandler, CTRL_BREAK_EVENT, CTRL_C_EVENT},
            RemoteDesktop::{ProcessIdToSessionId, WTSGetActiveConsoleSessionId},
            Threading::{
                CreateEventW, CreateMutexW, GetCurrentProcess, GetCurrentProcessId,
                GetProcessTimes, OpenEventW, OpenProcess, QueryFullProcessImageNameW, ReleaseMutex,
                WaitForSingleObject, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
                SYNCHRONIZATION_SYNCHRONIZE,
            },
        },
        UI::Input::KeyboardAndMouse::{
            SendInput, INPUT, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY,
            KEYEVENTF_KEYUP, MOUSEEVENTF_HWHEEL, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP,
            MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP, MOUSEEVENTF_MOVE, MOUSEEVENTF_RIGHTDOWN,
            MOUSEEVENTF_RIGHTUP, MOUSEEVENTF_WHEEL, MOUSEINPUT,
        },
    },
};

pub fn run(
    dll: &Path,
    profile_path: &Path,
    profile: &Profile,
    limit: Option<Duration>,
    configurator: Option<PathBuf>,
    log: Option<&Path>,
) -> Result<(), String> {
    run_agent(dll, profile_path, profile, limit, configurator, log, None)
}

#[derive(Default)]
struct LockInput {
    saw_lock_app: bool,
    since: Option<Instant>,
    attempted: bool,
    direct: bool,
}

impl LockInput {
    fn requested(&mut self, locked: bool, xinput: bool, now: Instant) -> bool {
        if !locked {
            self.since = None;
            self.attempted = false;
            return false;
        }
        // Wait for LockApp on the first Winlogon hop. Some installations go straight to PIN.
        let elapsed = now.duration_since(*self.since.get_or_insert(now));
        self.direct
            || (xinput
                && !self.attempted
                && (self.saw_lock_app || elapsed >= Duration::from_secs(1)))
    }
}

#[test]
fn skip_transient_winlogon_before_lock_app() {
    let now = Instant::now();
    let mut mode = LockInput::default();
    assert!(!mode.requested(true, true, now));
    assert!(!mode.requested(true, true, now + Duration::from_millis(750)));
    assert!(!mode.requested(false, true, now));
    mode.saw_lock_app = true;
    assert!(mode.requested(true, true, now));
    assert!(!mode.requested(false, true, now));
}

fn login_navigation(secure: bool, seen_default: bool, locked: bool) -> bool {
    secure && (!seen_default || locked)
}

// LockApp can lose foreground before the input desktop changes to Winlogon.
// This grace period only preserves filtering. It never authorizes output.
#[derive(Default)]
struct LockAppTransition {
    last_active: Option<Instant>,
}

impl LockAppTransition {
    fn retain(&mut self, now: Instant, eligible: bool, lock_app: bool, unavailable: bool) -> bool {
        if !eligible || (!lock_app && !unavailable) {
            self.last_active = None;
        } else if lock_app {
            self.last_active = Some(now);
        } else if let Some(last) = self.last_active {
            // Observed gaps were 33-40 ms. Never renew the deadline in the gap.
            if now.duration_since(last) < Duration::from_millis(150) {
                return true;
            }
            self.last_active = None;
        }
        false
    }
}

#[test]
fn filter_bridges_only_the_gap_after_active_lock_app() {
    let mut transition = LockAppTransition::default();
    let start = Instant::now();
    let at = |ms| start + Duration::from_millis(ms);
    assert!(!transition.retain(start, true, false, true));
    assert!(!transition.retain(start, true, true, false));
    for ms in [16, 33, 40, 80, 149] {
        assert!(transition.retain(at(ms), true, false, true));
    }
    assert!(!transition.retain(at(150), true, false, true));
    assert!(!transition.retain(at(151), true, false, true));
    // A recognized destination cancels the bridge, even if the emitter then fails.
    assert!(!transition.retain(at(200), true, true, false));
    assert!(!transition.retain(at(230), true, false, false));
    assert!(!transition.retain(at(240), true, false, true));
    // Layer off, unlock or disconnect must cancel immediately.
    assert!(!transition.retain(at(300), true, true, false));
    assert!(!transition.retain(at(310), false, false, true));
    assert!(!transition.retain(at(320), true, false, true));
    assert!(!transition.retain(at(330), false, true, false));
    assert!(!transition.retain(at(340), true, false, true));
}

fn layer_filter(
    normal: bool,
    login: bool,
    lock_screen: bool,
    output_ready: bool,
    desktop: bool,
    layer: bool,
) -> bool {
    if lock_screen {
        // LockApp uses the desktop layer to dismiss the curtain before the PIN.
        desktop
    } else {
        output_ready && ((normal && layer) || (login && (desktop || layer)))
    }
}

#[test]
fn default_filter_follows_layers_on_every_lock() {
    for initial in [false, true, true, false] {
        assert_eq!(
            layer_filter(false, false, true, false, initial, false),
            initial
        );
        for desktop in [initial, !initial, initial] {
            assert_eq!(
                layer_filter(false, true, false, true, desktop, false),
                desktop
            );
            assert!(layer_filter(false, true, false, true, desktop, true)); // Shift
            assert!(!layer_filter(false, true, false, false, desktop, true));
        }
        assert!(!layer_filter(false, false, false, true, true, true)); // unrelated desktop
        assert!(!layer_filter(true, false, false, true, true, false)); // paused
        assert!(layer_filter(true, false, false, true, true, true));
    }
}

#[test]
fn login_navigation_covers_boot_and_lock_only() {
    assert!(login_navigation(true, false, false)); // first sign-in
    assert!(login_navigation(true, true, true)); // locked session
    assert!(!login_navigation(true, true, false)); // UAC or Ctrl+Alt+Del
    assert!(!login_navigation(false, true, true)); // LockApp
    assert!(!login_navigation(false, false, false));
}

fn lock_candidate(secure: bool, seen_default: bool, session_locked: bool) -> bool {
    secure && seen_default && session_locked
}

#[test]
fn direct_input_only_during_confirmed_lock() {
    assert!(!lock_candidate(false, true, false)); // Desktop
    assert!(!lock_candidate(false, true, true)); // LockApp
    assert!(!lock_candidate(true, false, true)); // Before sign-in or new console agent
    assert!(!lock_candidate(true, true, false)); // UAC and Ctrl+Alt+Del
    assert!(lock_candidate(true, true, true));
    let now = Instant::now();
    let later = now + Duration::from_secs(1);
    let mut mode = LockInput::default();
    for _ in 0..2 {
        assert!(!mode.requested(true, true, now));
        assert!(!mode.requested(true, false, later));
        assert!(mode.requested(true, true, later));
        mode.direct = true;
        mode.attempted = true;
        assert!(mode.requested(true, false, later));
        assert!(!mode.requested(false, false, later));
        mode.direct = false;
        assert!(!mode.attempted && mode.since.is_none());
    }
}

fn run_agent(
    dll: &Path,
    profile_path: &Path,
    profile: &Profile,
    limit: Option<Duration>,
    configurator: Option<PathBuf>,
    log: Option<&Path>,
    service: Option<(KernelHandle, String)>,
) -> Result<(), String> {
    let (service_stop, service_owner) = service.unzip();
    integrity::require_elevation()?;
    let _resident = ResidentGuard::acquire()?;
    let sdl = Sdl::load(dll)?;
    let identity = agent_identity()?;
    let mut tray = Tray::new(profile.desktop_on_start, configurator.is_some())?;
    let stop = KernelHandle::event(w!(r"Local\DesktopController.ManagedStop"), true)?;
    let vibration = KernelHandle::event(w!(r"Local\DesktopController.VibrationTest"), false)?;
    let capture = KernelHandle::mutex(w!(r"Local\DesktopController.ControlCapture"))?;
    let _console = ConsoleHandler::install();
    print!("{identity}");
    if let Some(log) = log {
        std::fs::write(log, format!("{}\n{identity}", sdl.description))
            .map_err(|error| error.to_string())?;
    }
    println!(
        "Rust agent running. Desktop: {}",
        if profile.desktop_on_start {
            "on"
        } else {
            "off"
        }
    );

    let start = Instant::now();
    println!("Waiting for a compatible SDL controller.");
    let mut previous = start;
    let mut next_discovery = start;
    let mut retry_rejected = start;
    let mut device: Option<Gamepad<'_>> = None;
    let mut rejected = HashSet::new();
    let mut down = vec![false; profile.controls.len()];
    let mut desktop_down = down.clone();
    let mut keyboard_reserved = Vec::new();
    let mut engine = Engine::new(profile);
    let mut keyboard = keyboard::Keyboard::default();
    let mut gamepad_filter = gamepad_filter::Filter::default();
    let mut output = WindowsOutput::default();
    let protected = service_stop.is_some() && service_control::automatic();
    let mut secure_requested = false;
    let mut lock_input = LockInput::default();
    let mut companion: Option<lock_xinput::Companion> = None;
    let mut check_lock = start;
    let mut confirmed = false;
    let mut started_in_winlogon = false;
    let mut seen_default = false;
    let mut discovery_reports = HashSet::new();
    let mut retry_secure = start;
    let mut lock_button = None;
    let mut lock_transition = LockAppTransition::default();
    let mut cursor = Motion::default();
    let mut scroll = Motion::default();
    let mut foreground = Foreground::default();
    let mut test_rumble = false;
    let mut monitor = sdl::Monitor::default();
    let mut update_owner = service_owner.clone().filter(|_| !DEV);
    let mut next_update_check = start + Duration::from_secs(30);
    let mut editor_capture: Option<(u32, Instant)> = None;
    let queries = ipc::listen(
        Some(profile_path),
        service_owner.clone(),
        &profile.source,
        &sdl.description,
    );
    let result = loop {
        if !tray.keep_running() {
            break Ok(());
        }
        let now = Instant::now();
        if limit.is_some_and(|duration| now.duration_since(start) >= duration) {
            break Ok(());
        }
        if tray.take_open_request() {
            if let Some(image) = configurator.as_ref() {
                let result = if let Some(owner) = service_owner.as_deref() {
                    let mut session = 0;
                    if unsafe { ProcessIdToSessionId(GetCurrentProcessId(), &mut session) } == 0
                        || unsafe { WTSGetActiveConsoleSessionId() } != session
                    {
                        Err(std::io::Error::other(
                            "The agent is outside the active console session.",
                        ))
                    } else {
                        queries
                            .as_ref()
                            .ok_or_else(|| std::io::Error::other("Editor unavailable"))
                            .and_then(|q| q.open_editor(session, owner))
                    }
                } else {
                    Command::new(image).spawn().map(|_| ())
                };
                if let Err(error) = result {
                    eprintln!("Notification area: {error}");
                }
            }
        }
        let elapsed = now.duration_since(previous).as_secs_f64().min(0.016);
        previous = now;
        let normal = tray.can_move(now);
        if normal && update_owner.is_some() && now >= next_update_check {
            next_update_check = now + Duration::from_secs(3);
            let mut session = 0;
            if unsafe { ProcessIdToSessionId(GetCurrentProcessId(), &mut session) } != 0
                && unsafe { WTSGetActiveConsoleSessionId() } == session
                && !games::foreground_fullscreen()
            {
                let profile_path = profile_path.to_owned();
                let owner = update_owner.take().unwrap();
                let _ = std::thread::Builder::new()
                    .name("update-check".into())
                    .spawn(move || {
                        let _ = editor::Editor::check_updates(&profile_path, session, &owner);
                    });
            }
        }
        let secure = protected && !normal && tray::input_desktop_is("Winlogon");
        started_in_winlogon |= secure;
        let first_default = normal && started_in_winlogon && !seen_default;
        if normal || !tray.session_locked() {
            lock_input.saw_lock_app = false;
        }
        let candidate = lock_candidate(secure, seen_default, tray.session_locked());
        if !candidate {
            confirmed = false;
            check_lock = now;
        } else if now >= check_lock {
            confirmed = tray::confirmed_user_lock();
            check_lock = now + Duration::from_millis(250);
        }
        let locked = candidate && confirmed;
        let slot = device
            .as_ref()
            .filter(|_| locked && !lock_input.direct)
            .and_then(Gamepad::xinput_slot);
        let xinput = slot.is_some();
        let next_direct = lock_input.requested(locked, xinput, now);
        let reopen = first_default || next_direct != lock_input.direct;
        monitor.expire(now, normal && !reopen);
        if reopen {
            companion = None;
            keyboard.close();
            lock_button = None;
            cursor.reset();
            scroll.reset();
            device = None;
            rejected.clear();
            discovery_reports.clear();
            next_discovery = now;
            down.fill(false);
            engine.reset(&mut output);
            output.release_mouse();
            lock_input.direct = next_direct;
            if lock_input.direct {
                lock_input.attempted = true;
                if let Err(error) = sdl.restart(sdl::InputMode::DirectInput) {
                    secure_desktop::event(
                        114,
                        true,
                        &format!("Locked DirectInput unavailable: {error}"),
                    );
                    lock_input.direct = false;
                } else {
                    companion = slot.and_then(lock_xinput::Companion::open);
                }
            }
            if !lock_input.direct {
                if let Err(error) = sdl.restart(sdl::InputMode::Default) {
                    secure_desktop::event(
                        114,
                        true,
                        &format!("SDL could not restore defaults: {error}"),
                    );
                    break Err(error);
                }
            }
        }
        seen_default |= normal;
        sdl.pump();
        if device.as_ref().is_some_and(|pad| !pad.connected()) {
            companion = None;
            keyboard.close();
            device = None;
            next_discovery = now;
            down.fill(false);
            discovery_reports.clear();
            cursor.reset();
            scroll.reset();
            engine.reset(&mut output);
            println!("Controller disconnected.");
        }
        if device.is_none() && now >= next_discovery {
            if now >= retry_rejected {
                rejected.clear();
                retry_rejected = now + Duration::from_secs(8);
            }
            match sdl.find_gamepad_with(&engine.profile, "*", &mut rejected, |message| {
                if service_stop.is_some() && discovery_reports.insert(message.to_owned()) {
                    secure_desktop::event(114, false, message);
                }
            }) {
                Ok(found) => device = found,
                Err(error) => break Err(error),
            }
            next_discovery = now + Duration::from_secs(1);
        }
        if let Some(pad) = &device {
            pad.poll_rumble();
        }
        if test_rumble {
            test_rumble = false;
            if let Some(pad) = device.as_ref() {
                pad.rumble();
            } else {
                println!("Rumble | No active controller");
            }
        }

        let desktop_enabled = tray.desktop_enabled();
        let manual_change = engine.desktop_on != desktop_enabled;
        engine.desktop_on = desktop_enabled;
        if manual_change {
            foreground.manual_change(engine.desktop_on);
        }
        if secure != secure_requested {
            engine.reset(&mut output);
            output.release_mouse();
            output.winlogon = None;
            secure_requested = secure;
            retry_secure = now;
            cursor.reset();
            scroll.reset();
        }
        if output
            .winlogon
            .as_ref()
            .is_some_and(|emitter| !emitter.is_alive())
        {
            engine.reset(&mut output);
            output.winlogon = None;
            retry_secure = now + Duration::from_secs(2);
        }
        if secure && output.winlogon.is_none() && now >= retry_secure {
            match winlogon_emitter::Emitter::start() {
                Ok(emitter) => output.winlogon = Some(emitter),
                Err(error) => {
                    secure_desktop::event(
                        111,
                        true,
                        &format!("Winlogon emitter could not start: {error}"),
                    );
                    retry_secure = now + Duration::from_secs(2);
                }
            }
        }
        let mut moving = false;
        output.release_mouse();
        let foreground_pid = if device.is_some() {
            integrity::foreground_pid()
        } else {
            0
        };
        let lock_screen = protected
            && !secure
            && !normal
            && tray::input_desktop_is_default()
            && exe_name(foreground_pid).as_deref() == Some("lockapp.exe");
        if lock_screen && seen_default && tray.session_locked() {
            lock_input.saw_lock_app = true;
        }
        // Only the foreground pipe client can briefly suspend Default output.
        if !normal
            || editor_capture.is_some_and(|(pid, until)| pid != foreground_pid || now >= until)
        {
            editor_capture = None;
        }
        let output_ready = (output.winlogon.is_some() || normal)
            && editor_capture.is_none()
            && capture.is_available();
        if !normal || !output_ready {
            keyboard.close();
        }
        if let Some(aux) = companion.as_mut() {
            if locked && output_ready && device.is_some() {
                aux.poll(Instant::now());
            } else {
                aux.stop();
            }
        }
        if let Some(pad) = device.as_ref() {
            pad.read(&mut down);
        }
        if device.is_some() && lock_screen {
            engine.reset(&mut output);
            let pressed = down.iter().any(|button| *button);
            if engine.desktop_on
                && pressed
                && lock_button == Some(false)
                && tray::input_desktop_is_default()
                && integrity::foreground_pid() == foreground_pid
            {
                output.key(0x20, true);
                output.key(0x20, false);
            }
            lock_button = Some(pressed);
        } else {
            lock_button = None;
        }
        let mut effective = false;
        let mut paused = false;
        let mut fullscreen_paused = false;
        let mut shift = false;
        if let Some(pad) = device.as_ref().filter(|_| output_ready) {
            if normal {
                foreground.refresh(foreground_pid, &engine.profile, now);
            }
            let suspended = normal && foreground.legacy;
            fullscreen_paused = normal && foreground.paused(engine.desktop_on);
            let trigger = if normal {
                engine.keyboard_trigger(&down, suspended || fullscreen_paused)
            } else {
                None
            };
            let was_open = keyboard.is_open();
            let intercepted = keyboard.consume(pad, &engine.profile, &down, trigger);
            let (desktop, changed) = if let Some(opening_control) = keyboard.opening_control() {
                if !was_open {
                    keyboard_reserved = pad.keyboard_reserved();
                }
                for (i, state) in desktop_down.iter_mut().enumerate() {
                    *state = down[i] && !keyboard_reserved[i] && i != opening_control;
                }
                engine.update_with_fullscreen(
                    &desktop_down,
                    suspended,
                    fullscreen_paused,
                    now,
                    &mut output,
                )
            } else if intercepted {
                engine.reset(&mut output);
                (false, false)
            } else {
                engine.update_with_fullscreen(&down, suspended, fullscreen_paused, now, &mut output)
            };
            effective = desktop;
            paused = suspended;
            shift = if keyboard.opening_control().is_some() {
                engine.profile.shift_active(&desktop_down)
            } else {
                !intercepted && engine.profile.shift_active(&down)
            };
            if changed {
                foreground.manual_change(engine.desktop_on);
                fullscreen_paused = false;
                tray.set_desktop_enabled(engine.desktop_on);
                if !locked {
                    println!("Desktop: {}", if engine.desktop_on { "on" } else { "off" });
                }
                if engine.profile.vibrate_on_toggle {
                    if let Some(aux) = companion.as_mut() {
                        aux.toggle(engine.desktop_on);
                    } else {
                        pad.toggle_rumble(engine.desktop_on);
                    }
                }
            }
            let (cursor_enabled, scroll_enabled) =
                stick_outputs(desktop, shift, keyboard.is_open());
            if cursor_enabled {
                if let Some(mapping) = &engine.profile.cursor {
                    let ([x, y], active) = cursor.read(pad, mapping, elapsed);
                    moving |= active;
                    if x != 0 || y != 0 {
                        output.motion(MOUSEEVENTF_MOVE, x, y, 0);
                    }
                }
            } else {
                cursor.reset();
            }
            if scroll_enabled {
                if let Some(mapping) = &engine.profile.scroll {
                    let ([x, y], active) = scroll.read_wheel(pad, mapping, elapsed);
                    moving |= active;
                    if x != 0 {
                        output.motion(MOUSEEVENTF_HWHEEL, 0, 0, x);
                    }
                    if y != 0 {
                        output.motion(MOUSEEVENTF_WHEEL, 0, 0, -y);
                    }
                }
            } else {
                scroll.reset();
            }
        } else {
            cursor.reset();
            scroll.reset();
            engine.reset(&mut output);
        }

        if let Some(queries) = &queries {
            queries.poll(|query| {
                if let ipc::Query::Apply(candidate, staged) = query {
                    let result = (|| {
                        if !normal
                            || !tray::session_is_unlocked()
                            || !tray::input_desktop_is_default()
                        {
                            return Err("ERR_SESSION");
                        }
                        let readers = device
                            .as_ref()
                            .map(|pad| pad.prepare(&candidate, |_| {}))
                            .transpose()
                            .map_err(|_| "ERR_DEVICE")?;
                        let next = Engine::new(&candidate);
                        let buttons = vec![false; candidate.controls.len()];
                        let desktop_buttons = buttons.clone();
                        editor_capture = None;
                        keyboard.close();
                        cursor.reset();
                        scroll.reset();
                        engine.replace(next, &mut output, || staged.commit())?;
                        if let (Some(pad), Some(readers)) = (&mut device, readers) {
                            pad.readers = readers;
                        }
                        down = buttons;
                        desktop_down = desktop_buttons;
                        foreground.profile_changed(engine.profile.pause_on_fullscreen);
                        rejected.clear();
                        next_discovery = now;
                        Ok("OK")
                    })();
                    return (
                        ipc::Status {
                            manual: engine.desktop_on,
                            effective: false,
                            shift: false,
                            device: device.as_ref().map(|p| p.name.clone()),
                            reason: None,
                        },
                        serde_json::json!(result.unwrap_or_else(|e| e)),
                    );
                }
                if let ipc::Query::Capture(id, pid) = &query {
                    if normal
                        && *pid == foreground_pid
                        && device.as_ref().is_some_and(|pad| pad.id == *id)
                    {
                        editor_capture = Some((*pid, now + Duration::from_millis(500)));
                    }
                } else if matches!(query, ipc::Query::Status | ipc::Query::Monitor(_)) {
                    editor_capture = None;
                }
                (
                    ipc::Status {
                        manual: engine.desktop_on,
                        effective,
                        shift,
                        device: device.as_ref().map(|pad| pad.name.clone()),
                        reason: if !normal {
                            Some("desktop")
                        } else if !output_ready {
                            Some("capture")
                        } else if paused {
                            Some("foreground")
                        } else if fullscreen_paused {
                            Some("fullscreen")
                        } else {
                            None
                        },
                    },
                    if let ipc::Query::Validate(candidate) = query {
                        device
                            .as_ref()
                            .filter(|_| normal)
                            .map_or(serde_json::Value::Null, |pad| {
                                serde_json::json!(pad.missing(&candidate))
                            })
                    } else if normal {
                        monitor.query(
                            query,
                            &sdl,
                            &engine.profile,
                            device.as_ref().map(|p| p.id),
                            now,
                        )
                    } else {
                        serde_json::Value::Null
                    },
                )
            });
        }
        let layer = effective || shift || keyboard.is_open();
        if protected {
            let active = layer_filter(
                normal,
                login_navigation(secure, seen_default, locked),
                lock_screen,
                output_ready && editor_capture.is_none(),
                engine.desktop_on,
                layer,
            );
            let retain = lock_transition.retain(
                Instant::now(),
                seen_default && tray.session_locked() && engine.desktop_on && device.is_some(),
                lock_screen,
                !normal && !secure && !lock_screen,
            );
            gamepad_filter.update_persistent(device.is_some(), normal, active || retain);
        } else {
            gamepad_filter.update(
                normal && output_ready && device.is_some() && editor_capture.is_none(),
                layer,
            );
        }
        let wait = if moving {
            8
        } else if device.is_some() || monitor.active() {
            16
        } else {
            250
        };
        let wait = device.as_ref().map_or(wait, |pad| pad.rumble_wait(wait));
        let handles = [
            stop.0,
            vibration.0,
            service_stop
                .as_ref()
                .map_or(std::ptr::null_mut(), |stop| stop.0),
        ];
        match tray.wait(wait, &handles[..if service_stop.is_some() { 3 } else { 2 }]) {
            Ok(WAIT_OBJECT_0) => break Ok(()),
            Ok(1) => test_rumble = true,
            Ok(2) if service_stop.is_some() => break Ok(()),
            Ok(_) => {}
            Err(error) => break Err(error),
        }
    };
    drop(companion);
    if !engine.shutdown(&mut output) {
        return result.and(Err("Unable to release all inputs at shutdown.".into()));
    }
    result
}

#[allow(dead_code)]
pub fn run_from_service(nonce: &str, owner: String) -> Result<(), String> {
    if nonce.len() != 32 || !nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err("Invalid service launch identifier.".into());
    }
    let exe = std::env::current_exe().map_err(|error| error.to_string())?;
    let folder = exe.parent().ok_or("Missing service directory.")?;
    let event: Vec<u16> = format!(r"Global\DesktopControllerAdminProbe-{nonce}")
        .encode_utf16()
        .chain([0])
        .collect();
    let handle = unsafe { OpenEventW(SYNCHRONIZATION_SYNCHRONIZE, 0, event.as_ptr()) };
    if handle.is_null() {
        return Err(std::io::Error::last_os_error().to_string());
    }
    let stop = KernelHandle(handle);
    let data = service_control::data_dir(folder);
    let image = std::fs::read_to_string(data.join("ConfiguratorPath.txt"))
        .map_err(|error| error.to_string())?;
    let profile = data.join("Profile.json");
    let settings = Profile::load(&profile)?;
    run_agent(
        &service_control::sdl_path(folder),
        &profile,
        &settings,
        None,
        Some(PathBuf::from(image.trim())),
        None,
        Some((stop, owner)),
    )
}

#[allow(dead_code)]
pub fn run_saved() -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|error| error.to_string())?;
    let editor = exe.with_file_name("DesktopController.exe");
    if editor.is_file() {
        return Command::new(editor)
            .spawn()
            .map(|_| ())
            .map_err(|error| error.to_string());
    }
    Err("Missing DesktopController.exe.".into())
}

fn agent_identity() -> Result<String, String> {
    let mut created = FILETIME::default();
    let mut exited = FILETIME::default();
    let mut kernel = FILETIME::default();
    let mut user = FILETIME::default();
    if unsafe {
        GetProcessTimes(
            GetCurrentProcess(),
            &mut created,
            &mut exited,
            &mut kernel,
            &mut user,
        )
    } == 0
    {
        return Err(format!(
            "GetProcessTimes: {}",
            std::io::Error::last_os_error()
        ));
    }
    let ticks = (u64::from(created.dwHighDateTime) << 32) | u64::from(created.dwLowDateTime);
    // FILETIME starts in 1601. DateTime.Ticks in the PowerShell launcher starts in year 1.
    let exe = std::env::current_exe().map_err(|error| error.to_string())?;
    Ok(format!(
        "Agent PID: {} | started {}\nAgent launcher: {}\n",
        unsafe { GetCurrentProcessId() },
        ticks + 504_911_232_000_000_000,
        exe.display()
    ))
}

#[derive(Default)]
struct Motion([f64; 2]);

impl Motion {
    fn reset(&mut self) {
        self.0 = [0.0; 2];
    }
    fn read(&mut self, pad: &Gamepad<'_>, stick: &Cursor, elapsed: f64) -> ([i32; 2], bool) {
        let rates = [
            stick.rate(pad.axis(stick.horizontal_axis)),
            stick.rate(pad.axis(stick.horizontal_axis + 1)),
        ];
        self.advance(rates, elapsed)
    }

    fn read_wheel(&mut self, pad: &Gamepad<'_>, stick: &Cursor, elapsed: f64) -> ([i32; 2], bool) {
        let axes = [
            pad.axis(stick.horizontal_axis),
            pad.axis(stick.horizontal_axis + 1),
        ];
        self.wheel_delta(axes, stick, elapsed)
    }

    fn wheel_delta(&mut self, axes: [i16; 2], stick: &Cursor, elapsed: f64) -> ([i32; 2], bool) {
        // Profile speeds are in notches/s. Quantize only after converting to
        // Windows high-resolution wheel units, preserving sub-unit motion.
        const UNITS_PER_NOTCH: f64 = 120.0;
        let rates = axes.map(|value| stick.rate(value) * UNITS_PER_NOTCH);
        for (residual, rate) in self.0.iter_mut().zip(rates) {
            if rate == 0.0 || rate.signum() != residual.signum() {
                *residual = 0.0;
            }
        }
        self.advance(rates, elapsed)
    }

    fn advance(&mut self, rates: [f64; 2], elapsed: f64) -> ([i32; 2], bool) {
        if rates == [0.0; 2] {
            self.reset();
            return ([0, 0], false);
        }
        let delta = std::array::from_fn(|axis| {
            self.0[axis] += rates[axis] * elapsed;
            let steps = self.0[axis] as i32;
            self.0[axis] -= f64::from(steps);
            steps
        });
        (delta, true)
    }
}

#[cfg(test)]
mod wheel_tests {
    use super::*;

    fn stick() -> Cursor {
        Cursor {
            horizontal_axis: 2,
            dead_zone: 0.1,
            speed: 20.0,
            acceleration: 1.0,
        }
    }

    #[test]
    fn wheel_sends_small_deltas_at_the_poll_rate_without_losing_distance() {
        let stick = stick();
        let mut motion = Motion::default();
        let mut total = [0; 2];
        for _ in 0..125 {
            let ([x, y], active) = motion.wheel_delta([i16::MAX, i16::MIN], &stick, 0.008);
            assert!(active && (19..=20).contains(&x) && y == -x);
            total[0] += x;
            total[1] += y;
        }
        // A fraction of a unit may still be queued for the next poll.
        for (axis, expected) in [2400.0, -2400.0].into_iter().enumerate() {
            let pending = motion.0[axis];
            assert!(pending.abs() < 1.0);
            assert!((f64::from(total[axis]) + pending - expected).abs() < 1e-9);
        }
    }

    #[test]
    fn wheel_tracks_tilt_and_resets_each_axis_on_release_or_reversal() {
        let stick = stick();
        let mut motion = Motion::default();
        let ([slow, fast], _) = motion.wheel_delta([6000, 18000], &stick, 0.008);
        assert!(slow > 0 && slow < fast && fast < 19);
        assert_eq!(
            motion.wheel_delta([100, -100], &stick, 0.008),
            ([0, 0], false)
        );
        let tiny = [4000, 4000];
        assert_eq!(motion.wheel_delta(tiny, &stick, 0.008), ([0, 0], true));
        motion.wheel_delta([0, -4000], &stick, 0.008);
        assert_eq!(motion.0[0], 0.0);
        assert!(motion.0[1] < -0.4);
        assert_eq!(motion.wheel_delta([4000, -4000], &stick, 0.008).0, [0, 0]);
        assert_eq!(motion.wheel_delta([4000, -4000], &stick, 0.008).0, [0, -1]);
    }
}

#[derive(Default)]
struct WindowsOutput {
    blocked: bool,
    mouse_release: Option<u32>,
    winlogon: Option<winlogon_emitter::Emitter>,
}

impl WindowsOutput {
    fn send(&mut self, inputs: &[INPUT]) -> u32 {
        let count = if let Some(winlogon) = &mut self.winlogon {
            winlogon.send(inputs)
        } else {
            unsafe {
                SendInput(
                    inputs.len() as u32,
                    inputs.as_ptr(),
                    size_of::<INPUT>() as i32,
                )
            }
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

    fn motion(&mut self, flags: u32, x: i32, y: i32, data: i32) {
        self.send(&[mouse(flags, x, y, data)]);
    }

    fn release_mouse(&mut self) {
        if let Some(flags) = self.mouse_release {
            if self.send(&[mouse(flags, 0, 0, 0)]) == 1 {
                self.mouse_release = None;
            }
        }
    }
}

impl Output for WindowsOutput {
    fn release_pointer(&mut self) -> bool {
        self.release_mouse();
        self.mouse_release.is_none()
    }
    fn key(&mut self, key: u16, pressed: bool) -> bool {
        let mut flags = if pressed { 0 } else { KEYEVENTF_KEYUP };
        if matches!(key, 0x5b | 0x2d..=0x2e | 0x21..=0x28 | 0xa6 | 0xa7 | 0xad..=0xb3) {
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
        self.send(&[input]) == 1
    }
    fn click(&mut self, button: crate::profile::MouseButton) {
        self.release_mouse();
        if self.mouse_release.is_some() {
            return;
        }
        use crate::profile::MouseButton;
        let (down, up) = match button {
            MouseButton::Right => (MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP),
            MouseButton::Middle => (MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP),
            MouseButton::Left => (MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP),
        };
        if self.send(&[mouse(down, 0, 0, 0), mouse(up, 0, 0, 0)]) == 1 {
            self.mouse_release = Some(up);
        }
    }
}

fn mouse(flags: u32, dx: i32, dy: i32, data: i32) -> INPUT {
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

fn exe_name(pid: u32) -> Option<String> {
    if pid == 0 {
        return None;
    }
    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if handle.is_null() {
        return None;
    }
    let mut path = vec![0u16; 32768];
    let mut size = path.len() as u32;
    let ok = unsafe {
        let result =
            QueryFullProcessImageNameW(handle, PROCESS_NAME_WIN32, path.as_mut_ptr(), &mut size);
        CloseHandle(handle);
        result != 0
    };
    if !ok {
        return None;
    }
    let filename = path[..size as usize]
        .rsplit(|&part| part == u16::from(b'\\') || part == u16::from(b'/'))
        .next()?;
    Some(String::from_utf16_lossy(filename).to_lowercase())
}

struct ConsoleHandler(bool);
impl ConsoleHandler {
    fn install() -> Self {
        Self(unsafe { SetConsoleCtrlHandler(Some(console_control), 1) != 0 })
    }
}
impl Drop for ConsoleHandler {
    fn drop(&mut self) {
        if self.0 {
            unsafe { SetConsoleCtrlHandler(Some(console_control), 0) };
        }
    }
}
unsafe extern "system" fn console_control(event: u32) -> i32 {
    if matches!(event, CTRL_C_EVENT | CTRL_BREAK_EVENT) {
        Tray::request_exit();
        1
    } else {
        0
    }
}

struct KernelHandle(HANDLE);

impl KernelHandle {
    fn checked(handle: HANDLE, action: &str) -> Result<Self, String> {
        if handle.is_null() {
            return Err(format!("{action}: {}", std::io::Error::last_os_error()));
        }
        Ok(Self(handle))
    }

    fn event(name: *const u16, manual: bool) -> Result<Self, String> {
        Self::checked(
            unsafe { CreateEventW(null(), i32::from(manual), 0, name) },
            "CreateEventW",
        )
    }

    fn mutex(name: *const u16) -> Result<Self, String> {
        Self::checked(unsafe { CreateMutexW(null(), 0, name) }, "CreateMutexW")
    }

    fn try_acquire(&self) -> bool {
        matches!(
            unsafe { WaitForSingleObject(self.0, 0) },
            WAIT_OBJECT_0 | WAIT_ABANDONED
        )
    }

    fn is_available(&self) -> bool {
        if !self.try_acquire() {
            return false;
        }
        unsafe { ReleaseMutex(self.0) };
        true
    }
}

impl Drop for KernelHandle {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.0) };
    }
}

struct ResidentGuard(KernelHandle);

impl ResidentGuard {
    fn acquire() -> Result<Self, String> {
        let mutex = KernelHandle::mutex(w!(r"Local\DesktopController.ResidentAgent"))?;
        if mutex.try_acquire() {
            Ok(Self(mutex))
        } else {
            Err("Stop the current Desktop Controller agent first.".into())
        }
    }
}

impl Drop for ResidentGuard {
    fn drop(&mut self) {
        unsafe { ReleaseMutex(self.0 .0) };
    }
}
