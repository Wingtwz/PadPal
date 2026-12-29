use super::output::WindowsOutput;
use super::sdl::{self, Gamepad, Sdl};
use super::tray::Tray;
use super::{
    editor, event_log, exe_name, gamepad_filter,
    games::{self, Foreground},
    integrity, ipc, keyboard,
    lock_state::{layer_filter, lock_candidate, login_navigation, LockAppTransition, LockInput},
    lock_xinput, service_control, tray, winlogon_emitter, KernelHandle, DEV,
};
use crate::{
    engine::{Engine, Output},
    motion::Motion,
    profile::Profile,
};
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    process::Command,
    time::{Duration, Instant},
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    MOUSEEVENTF_HWHEEL, MOUSEEVENTF_MOVE, MOUSEEVENTF_WHEEL,
};
use windows_sys::{
    core::w,
    Win32::{
        Foundation::{FILETIME, WAIT_OBJECT_0},
        System::{
            Console::{SetConsoleCtrlHandler, CTRL_BREAK_EVENT, CTRL_C_EVENT},
            RemoteDesktop::{ProcessIdToSessionId, WTSGetActiveConsoleSessionId},
            Threading::{
                GetCurrentProcess, GetCurrentProcessId, GetProcessTimes, OpenEventW, ReleaseMutex,
                SYNCHRONIZATION_SYNCHRONIZE,
            },
        },
    },
};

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

pub fn run(
    dll: &Path,
    profile_path: &Path,
    profile: &Profile,
    limit: Option<Duration>,
    manager: Option<PathBuf>,
    log: Option<&Path>,
) -> Result<(), String> {
    run_agent(dll, Some(profile_path), profile, limit, manager, log, None)
}

struct ServiceLaunch {
    stop: KernelHandle,
    owner: String,
    prelogin: bool,
}

fn run_agent(
    dll: &Path,
    profile_path: Option<&Path>,
    profile: &Profile,
    limit: Option<Duration>,
    manager: Option<PathBuf>,
    log: Option<&Path>,
    service: Option<ServiceLaunch>,
) -> Result<(), String> {
    let prelogin = service.as_ref().is_some_and(|launch| launch.prelogin);
    let (service_stop, service_owner) = service.map(|launch| (launch.stop, launch.owner)).unzip();
    integrity::require_elevation()?;
    let _resident = ResidentGuard::acquire()?;
    // The user may have signed in between the service's query and process startup.
    // Leave the new logon to the service instead of opening DirectInput as SYSTEM.
    if prelogin && !still_before_sign_in()? {
        return Ok(());
    }
    let sdl = Sdl::load(dll, service_owner.is_some() && !prelogin)?;
    let identity = agent_identity()?;
    let mut tray = Tray::new(
        profile.desktop_on_start,
        manager.is_some(),
        profile.has_shift().then_some(profile.shift_enabled),
    )?;
    let stop = KernelHandle::event(w!(r"Local\PadPal.ManagedStop"), true)?;
    let vibration = KernelHandle::event(w!(r"Local\PadPal.VibrationTest"), false)?;
    let capture = KernelHandle::mutex(w!(r"Local\PadPal.ControlCapture"))?;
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
    println!("Waiting for a compatible SDL gamepad.");
    let mut previous = start;
    let mut next_discovery = start;
    let mut retry_rejected = start;
    let mut device: Option<Gamepad<'_>> = None;
    let mut rejected = HashSet::new();
    let mut down = vec![false; profile.controls.len()];
    let mut desktop_down = down.clone();
    let mut keyboard_reserved = Vec::new();
    let mut saved = profile.clone();
    let mut active_key: Option<String> = None;
    let mut engine = Engine::new(profile);
    let mut keyboard = keyboard::Keyboard::default();
    let mut gamepad_filter = gamepad_filter::Filter::default();
    let mut output = WindowsOutput::default();
    let protected = service_stop.is_some() && padpal_shared::windows::service_config::automatic();
    let mut secure_requested = false;
    let mut lock_input = LockInput::default();
    let mut companion: Option<lock_xinput::Companion> = None;
    let mut check_lock = start;
    let mut confirmed = false;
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
    let mut update = service_owner.clone().filter(|_| !DEV).zip(manager.clone());
    let mut next_update_check = start + Duration::from_secs(30);
    let mut editor_capture: Option<(u32, Instant)> = None;
    let queries = if prelogin {
        None
    } else {
        ipc::listen(
            manager.as_deref(),
            profile_path,
            service_owner.clone(),
            &profile.source,
            &sdl.description,
            sdl.custom,
        )
    };
    let result = loop {
        if !tray.keep_running() {
            break Ok(());
        }
        let now = Instant::now();
        if limit.is_some_and(|duration| now.duration_since(start) >= duration) {
            break Ok(());
        }
        if tray.take_open_request() {
            if let Some(image) = manager.as_ref() {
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
        let normal = !prelogin && tray.can_move(now);
        if normal && update.is_some() && now >= next_update_check {
            next_update_check = now + Duration::from_secs(3);
            let mut session = 0;
            if unsafe { ProcessIdToSessionId(GetCurrentProcessId(), &mut session) } != 0
                && unsafe { WTSGetActiveConsoleSessionId() } == session
                && !games::foreground_fullscreen()
            {
                let (owner, image) = update.take().unwrap();
                let _ = std::thread::Builder::new()
                    .name("update-check".into())
                    .spawn(move || {
                        let _ = editor::Editor::check_updates(&image, session, &owner);
                    });
            }
        }
        let secure = protected && !normal && tray::input_desktop_is("Winlogon");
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
        let reopen = (normal && !seen_default && service_owner.is_some())
            || next_direct != lock_input.direct;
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
            let ready = service_owner.as_deref().and_then(|owner| {
                super::direct_input::begin(owner)
                    .map_err(|error| {
                        event_log::event(114, true, &format!("DirectInput unavailable: {error}"));
                    })
                    .ok()
            });
            let allow_direct = service_owner.is_none() || ready.is_some();
            if next_direct {
                lock_input.attempted = true;
            }
            lock_input.direct = next_direct && allow_direct;
            if lock_input.direct {
                if let Err(error) = sdl.restart(sdl::InputMode::DirectInput, true) {
                    event_log::event(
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
                if let Err(error) = sdl.restart(sdl::InputMode::Default, allow_direct) {
                    event_log::event(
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
            println!("Gamepad disconnected.");
        }
        if device.is_none() && now >= next_discovery {
            if now >= retry_rejected {
                rejected.clear();
                retry_rejected = now + Duration::from_secs(8);
            }
            match sdl.find_gamepad_with(&saved, "*", &mut rejected, |message| {
                if service_stop.is_some() && discovery_reports.insert(message.to_owned()) {
                    event_log::event(114, false, message);
                }
            }) {
                Ok(found) => device = found,
                Err(error) => break Err(error),
            }
            next_discovery = now + Duration::from_secs(1);
        }
        let guid = device.as_ref().and_then(|pad| pad.guid.as_deref());
        let next_key = saved.active_key(guid);
        if active_key.as_deref() != next_key {
            let selected = saved.resolve(guid);
            if engine
                .replace(Engine::new(&selected), &mut output, || Ok(()))
                .is_err()
            {
                std::thread::sleep(Duration::from_millis(8));
                continue;
            }
            active_key = next_key.map(str::to_owned);
            down = vec![false; selected.controls.len()];
            desktop_down = down.clone();
            engine.desktop_on = selected.desktop_on_start;
            engine.shift_on = selected.shift_enabled;
            tray.set_desktop_enabled(engine.desktop_on);
            tray.set_shift_enabled(selected.has_shift().then_some(engine.shift_on));
            foreground.profile_changed(selected.pause_on_fullscreen);
            editor_capture = None;
            output.winlogon = None;
            retry_secure = now;
        }
        if let Some(pad) = &device {
            pad.poll_rumble();
        }
        if test_rumble {
            test_rumble = false;
            if let Some(pad) = device.as_ref() {
                pad.rumble();
            } else {
                println!("Rumble | No active gamepad");
            }
        }

        let desktop_enabled = tray.desktop_enabled();
        let manual_change = engine.desktop_on != desktop_enabled;
        engine.desktop_on = desktop_enabled;
        engine.shift_on = tray.shift_enabled();
        if manual_change {
            foreground.manual_change(engine.desktop_on);
        }
        if secure != secure_requested {
            engine.reset(&mut output);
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
            // Recreate the emitter on profile changes. Bind one shortcut for
            // this emitter's lifetime, never for a pre-login agent.
            let shortcut = engine
                .profile
                .shift_key
                .filter(|_| seen_default && engine.shift_on);
            match winlogon_emitter::Emitter::start(shortcut) {
                Ok(emitter) => output.winlogon = Some(emitter),
                Err(error) => {
                    event_log::event(
                        111,
                        true,
                        &format!("Winlogon emitter could not start: {error}"),
                    );
                    retry_secure = now + Duration::from_secs(2);
                }
            }
        }
        let mut moving = false;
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
        let locked_app = lock_screen && seen_default && tray.session_locked();
        if locked_app {
            lock_input.saw_lock_app = true;
        }
        // Only the foreground pipe client can briefly suspend Default output.
        if !normal
            || editor_capture.is_some_and(|(pid, until)| pid != foreground_pid || now >= until)
        {
            editor_capture = None;
        }
        let input_ready = (output.winlogon.is_some() || normal || locked_app)
            && editor_capture.is_none()
            && capture.is_available();
        // LockApp is on Default, but can only receive the curtain dismissal.
        let output_ready = input_ready && !locked_app;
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
        let key = engine
            .profile
            .shift_key
            .filter(|_| engine.shift_on && input_ready && device.is_some() && !keyboard.is_open());
        let desktop_shift = gamepad_filter.shift_key(normal || locked_app, key);
        let unlock_shift = output
            .winlogon
            .as_mut()
            .is_some_and(|emitter| emitter.shift_active(locked && key.is_some()));
        engine.shift_key_down = desktop_shift || unlock_shift;
        let mut shift = locked_app && input_ready && engine.shift_active(&down);
        if device.is_some() && lock_screen {
            engine.reset(&mut output);
            let pressed = down.iter().any(|button| *button);
            if (engine.desktop_on || shift)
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
                engine.shift_active(&desktop_down)
            } else {
                !intercepted && engine.shift_active(&down)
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
                    let ([x, y], active) = cursor.cursor_delta(
                        pad.stick_axes(mapping.horizontal_axis),
                        mapping,
                        elapsed,
                    );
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
                    let ([x, y], active) = scroll.wheel_delta(
                        pad.stick_axes(mapping.horizontal_axis),
                        mapping,
                        elapsed,
                    );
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
                        let guid = device.as_ref().and_then(|pad| pad.guid.as_deref());
                        staged.check_gamepad(guid)?;
                        let selected = candidate.resolve(guid);
                        let readers = device.as_ref().map(|pad| pad.prepare(&selected, |_| {}));
                        let next = Engine::new(&selected);
                        let buttons = vec![false; selected.controls.len()];
                        let desktop_buttons = buttons.clone();
                        editor_capture = None;
                        keyboard.close();
                        cursor.reset();
                        scroll.reset();
                        engine.replace(next, &mut output, || staged.commit())?;
                        saved = *candidate;
                        let next_key = saved.active_key(guid);
                        if active_key.as_deref() != next_key {
                            active_key = next_key.map(str::to_owned);
                            engine.desktop_on = selected.desktop_on_start;
                            engine.shift_on = selected.shift_enabled;
                            tray.set_desktop_enabled(engine.desktop_on);
                        }
                        tray.set_shift_enabled(
                            engine.profile.has_shift().then_some(engine.shift_on),
                        );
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
                            guid: device.as_ref().and_then(|p| p.guid.clone()),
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
                        guid: device.as_ref().and_then(|p| p.guid.clone()),
                        manual: engine.desktop_on,
                        effective,
                        shift: normal && shift,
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
                                serde_json::json!(pad.missing(candidate.layers(pad.guid.as_deref())))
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

fn still_before_sign_in() -> Result<bool, String> {
    use padpal_shared::windows::session::SessionUser;
    let mut session = 0;
    if unsafe { ProcessIdToSessionId(GetCurrentProcessId(), &mut session) } == 0
        || unsafe { WTSGetActiveConsoleSessionId() } != session
    {
        return Err("Prelogin console unavailable".into());
    }
    SessionUser::query_console(session)
        .map(|user| user.is_none())
        .map_err(|error| error.to_string())
}

pub fn run_from_service(nonce: &str, owner: String, prelogin: bool) -> Result<(), String> {
    use padpal_shared::protocol::{stop_event_name, valid_nonce};
    if !valid_nonce(nonce) {
        return Err("Invalid service launch identifier.".into());
    }
    let exe = std::env::current_exe().map_err(|error| error.to_string())?;
    let root = service_control::installed_root().map_err(|error| error.to_string())?;
    if exe != root.join(padpal_shared::protocol::AGENT_EXE) {
        return Err("Unexpected installed agent path.".into());
    }
    let folder = root.as_path();
    let event = stop_event_name(nonce);
    let handle = unsafe { OpenEventW(SYNCHRONIZATION_SYNCHRONIZE, 0, event.as_ptr()) };
    if handle.is_null() {
        return Err(std::io::Error::last_os_error().to_string());
    }
    let stop = KernelHandle(handle);
    let (profile, settings) = service_control::startup_profile(folder)?;
    run_agent(
        &service_control::sdl_path(folder).map_err(|e| e.to_string())?,
        profile.as_deref(),
        &settings,
        None,
        service_control::managed_editor(folder),
        None,
        Some(ServiceLaunch {
            stop,
            owner,
            prelogin,
        }),
    )
}

pub fn run_saved() -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|error| error.to_string())?;
    let editor = exe.with_file_name("PadPal.exe");
    if editor.is_file() {
        return Command::new(editor)
            .spawn()
            .map(|_| ())
            .map_err(|error| error.to_string());
    }
    Err("Missing PadPal.exe.".into())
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

struct ResidentGuard(KernelHandle);

impl ResidentGuard {
    fn acquire() -> Result<Self, String> {
        let mutex = KernelHandle::mutex(w!(r"Local\PadPal.ResidentAgent"))?;
        if mutex.try_acquire() {
            Ok(Self(mutex))
        } else {
            Err(concat!("Stop the current ", env!("CARGO_PKG_NAME"), " agent first.").into())
        }
    }
}

impl Drop for ResidentGuard {
    fn drop(&mut self) {
        unsafe { ReleaseMutex(self.0 .0) };
    }
}
