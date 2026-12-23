mod engine;
mod motion;
mod profile;
#[cfg(windows)]
mod windows;

use profile::Profile;
use std::{env, path::PathBuf, process::ExitCode, time::Duration};

const USAGE: &str = "PadPal-Agent [--profile PATH [--validate-only | --sdl PATH [--seconds N] [--manager PATH]]]\nPadPal-Agent --diagnose-foreground\nPadPal-Agent --version";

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
    if arguments.len() == 1
        && env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--import-profile"))
    {
        return profile::import::run();
    }
    #[cfg(windows)]
    match (
        arguments.len(),
        env::args_os()
            .nth(1)
            .as_deref()
            .and_then(std::ffi::OsStr::to_str),
    ) {
        (1, Some("--version")) => {
            println!("{}", windows::APP_VERSION);
            return Ok(());
        }
        #[cfg(feature = "ipc-probe")]
        (1, Some("--read-probe")) => return windows::ipc::probe::read_probe(None),
        #[cfg(feature = "ipc-probe")]
        (3, Some("--local-apply-probe")) => {
            return windows::ipc::probe::apply_probe(
                &env::args().nth(2).ok_or(USAGE)?,
                env::args()
                    .nth(3)
                    .and_then(|v| v.parse().ok())
                    .ok_or(USAGE)?,
            )
        }
        #[cfg(feature = "ipc-probe")]
        (2, Some("--local-read-probe")) => {
            return windows::ipc::probe::read_probe(Some(&env::args().nth(2).ok_or(USAGE)?))
        }
        #[cfg(feature = "ipc-probe")]
        (3, Some("--ipc-probe")) => {
            let mut args = env::args().skip(2);
            let pid = args.next().and_then(|s| s.parse().ok()).ok_or(USAGE)?;
            return windows::ipc::probe::run(pid, &args.next().ok_or(USAGE)?);
        }
        (2, Some("--check-sdl")) => {
            return windows::check_sdl(&PathBuf::from(env::args_os().nth(2).ok_or(USAGE)?))
        }
        (2 | 4, Some("--manage-editor")) => {
            return windows::service_control::configure(env::args_os().skip(2).collect())
        }
        (1, Some("--prepare-directinput")) => return windows::direct_input::prepare(),
        (1, Some("--start-installed")) => return windows::service_control::start_installed(),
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
        (
            3,
            Some(
                role @ (padpal_shared::protocol::SESSION_AGENT
                | padpal_shared::protocol::PRELOGIN_AGENT),
            ),
        ) => {
            let nonce = env::args()
                .nth(2)
                .ok_or("Missing service launch identifier.")?;
            let owner = env::args().nth(3).ok_or("Missing service owner.")?;
            return windows::run_from_service(
                &nonce,
                owner,
                role == padpal_shared::protocol::PRELOGIN_AGENT,
            );
        }
        _ => {}
    }
    let mut profile_path = None;
    let mut dll_path = None;
    let mut manager = None;
    let mut limit = None;
    let mut validate = false;
    while let Some(argument) = arguments.next() {
        match argument.to_str() {
            Some("--diagnose-foreground") => {
                if profile_path.is_some()
                    || dll_path.is_some()
                    || manager.is_some()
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
            Some("--manager") => {
                manager = Some(PathBuf::from(arguments.next().ok_or(USAGE)?));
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
    #[cfg(windows)]
    return windows::run(&dll, &path, &profile, limit, manager, None);
    #[cfg(not(windows))]
    {
        let _ = (dll, limit, manager);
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
