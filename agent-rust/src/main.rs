mod engine;
mod profile;
#[cfg(windows)]
mod windows;

use profile::Profile;
use std::{env, path::PathBuf, process::ExitCode, time::Duration};

const USAGE: &str = "desktop-controller-agent [--profile PATH [--validate-only | --sdl PATH [--seconds N] [--configurator PATH --powershell PATH]]]\ndesktop-controller-agent --diagnose-foreground";

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), String> {
    let mut arguments = env::args_os().skip(1);
    #[cfg(windows)]
    match (
        arguments.len(),
        env::args_os()
            .nth(1)
            .as_deref()
            .and_then(std::ffi::OsStr::to_str),
    ) {
        #[cfg(feature = "ipc-probe")]
        (1, Some("--read-probe")) => return windows::ipc_probe::read_probe(None),
        #[cfg(feature = "ipc-probe")]
        (3, Some("--local-apply-probe")) => {
            return windows::ipc_probe::apply_probe(
                &env::args().nth(2).ok_or(USAGE)?,
                env::args()
                    .nth(3)
                    .and_then(|v| v.parse().ok())
                    .ok_or(USAGE)?,
            )
        }
        #[cfg(feature = "ipc-probe")]
        (2, Some("--local-read-probe")) => {
            return windows::ipc_probe::read_probe(Some(&env::args().nth(2).ok_or(USAGE)?))
        }
        #[cfg(feature = "ipc-probe")]
        (3, Some("--ipc-probe")) => {
            let mut args = env::args().skip(2);
            let pid = args.next().and_then(|s| s.parse().ok()).ok_or(USAGE)?;
            return windows::ipc_probe::run(pid, &args.next().ok_or(USAGE)?);
        }
        (2, Some("--check-sdl")) => {
            return windows::check_sdl(&PathBuf::from(env::args_os().nth(2).ok_or(USAGE)?))
        }
        (2 | 4, Some("--manage-editor")) => {
            return windows::service_control::configure(env::args_os().skip(2).collect())
        }
        (0, _) => return windows::run_saved(),
        (1, Some("--unregister-service")) => return windows::unregister_service(),
        (4, Some("--winlogon-emitter")) => {
            let mut args = env::args().skip(2);
            return windows::run_winlogon_emitter(
                args.next()
                    .and_then(|value| value.parse().ok())
                    .ok_or("Invalid request handle.")?,
                args.next()
                    .and_then(|value| value.parse().ok())
                    .ok_or("Invalid response handle.")?,
                args.next()
                    .and_then(|value| value.parse().ok())
                    .ok_or("Invalid completion handle.")?,
            );
        }
        (2, Some("--probe-winlogon-output")) => {
            return match env::args().nth(2).as_deref() {
                Some("direct") => windows::probe_winlogon_output(true, "direct", "consent.exe"),
                Some("attached") => {
                    windows::probe_winlogon_output(false, "attached", "consent.exe")
                }
                Some("logon") => windows::probe_winlogon_output(true, "logon", "logonui.exe"),
                Some("boot") => windows::probe_winlogon_output(true, "boot", "logonui.exe"),
                Some("broker") => windows::probe_winlogon_output(false, "broker", "consent.exe"),
                _ => Err("Invalid Winlogon probe mode.".into()),
            };
        }
        (3, Some("--session-agent")) => {
            let nonce = env::args()
                .nth(2)
                .ok_or("Missing service launch identifier.")?;
            let owner = env::args().nth(3).ok_or("Missing service owner.")?;
            return windows::run_from_service(&nonce, owner);
        }
        _ => {}
    }
    let mut profile_path = None;
    let mut dll_path = None;
    let mut configurator = None;
    let mut powershell = None;
    let mut limit = None;
    let mut validate = false;
    while let Some(argument) = arguments.next() {
        match argument.to_str() {
            Some("--diagnose-foreground") => {
                if profile_path.is_some()
                    || dll_path.is_some()
                    || configurator.is_some()
                    || powershell.is_some()
                    || limit.is_some()
                    || validate
                    || arguments.next().is_some()
                {
                    return Err(USAGE.into());
                }
                #[cfg(windows)]
                return windows::diagnose_foreground();
                #[cfg(not(windows))]
                return Err("The foreground diagnostic requires Windows.".into());
            }
            Some("--profile") => profile_path = arguments.next().map(PathBuf::from),
            Some("--sdl") => dll_path = arguments.next().map(PathBuf::from),
            Some("--configurator") => {
                configurator = Some(PathBuf::from(arguments.next().ok_or(USAGE)?));
            }
            Some("--powershell") => {
                powershell = Some(PathBuf::from(arguments.next().ok_or(USAGE)?));
            }
            Some("--seconds") => {
                let seconds = arguments
                    .next()
                    .and_then(|value| value.to_str()?.parse::<u64>().ok())
                    .filter(|value| (1..=86400).contains(value))
                    .ok_or("--seconds requires an integer from 1 to 86400.")?;
                limit = Some(Duration::from_secs(seconds));
            }
            Some("--validate-only") => validate = true,
            Some("--help" | "-h") => {
                println!("{USAGE}");
                return Ok(());
            }
            _ => {
                return Err(format!(
                    "Unknown option: {}\n{USAGE}",
                    argument.to_string_lossy()
                ))
            }
        }
    }
    let path = profile_path.ok_or(USAGE)?;
    let profile = Profile::load(&path)?;
    if validate {
        describe_profile(&path, &profile);
        return Ok(());
    }
    let dll = dll_path.ok_or(USAGE)?;
    let configurator = match (configurator, powershell) {
        (Some(script), Some(shell)) => Some((script, shell)),
        (None, None) => None,
        _ => return Err("--configurator and --powershell must be used together.".into()),
    };
    #[cfg(windows)]
    return windows::run(&dll, &path, &profile, limit, configurator, None);
    #[cfg(not(windows))]
    {
        let _ = (dll, limit, configurator);
        Err("The resident agent requires Windows.".into())
    }
}

fn describe_profile(path: &std::path::Path, profile: &Profile) {
    println!("Profile: {} | JSON v1", path.display());
    println!(
        "Bindings: {} Desktop, {} Shift | suspension list: {} executable(s)",
        profile.desktop.len(),
        profile.shift_map.len(),
        profile.suspend.len()
    );
    match &profile.cursor {
        Some(cursor) => {
            let stick = if cursor.horizontal_axis == 0 {
                "left"
            } else {
                "right"
            };
            println!(
                "Cursor: {stick} stick | dead zone {} | speed {} px/s | acceleration {} | starts {}",
                cursor.dead_zone,
                cursor.speed,
                cursor.acceleration,
                if profile.desktop_on_start { "on" } else { "off" }
            );
        }
        None => eprintln!("The profile has no cursor mapping."),
    }
}
