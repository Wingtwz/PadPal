#[cfg(windows)]
mod runtime;

fn main() -> std::process::ExitCode {
    #[cfg(windows)]
    let result = runtime::run();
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
