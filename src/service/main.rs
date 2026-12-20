#[cfg(windows)]
#[path = "../agent/engine.rs"]
#[allow(dead_code)]
mod engine;
#[cfg(windows)]
#[path = "../agent/profile.rs"]
#[allow(dead_code)]
mod profile;
#[cfg(windows)]
mod service_probe;
#[cfg(windows)]
#[path = "../agent/windows/mod.rs"]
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
