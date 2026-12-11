#[cfg(windows)]
#[path = "../engine.rs"]
#[allow(dead_code)]
mod engine;
#[cfg(windows)]
#[path = "../profile.rs"]
#[allow(dead_code)]
mod profile;
#[cfg(windows)]
#[path = "../windows/service_probe.rs"]
mod service_probe;
#[cfg(windows)]
#[path = "../windows/mod.rs"]
#[allow(dead_code, unused_imports)]
mod windows;

fn main() -> std::process::ExitCode {
    #[cfg(windows)]
    let result = service_probe::run();
    #[cfg(not(windows))]
    let result: Result<(), String> = Err("This service requires Windows.".into());
    match result {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            std::process::ExitCode::FAILURE
        }
    }
}
