use crate::profile::Profile;
use handles::KernelHandle;
use padpal_shared::windows::event_log;
use std::path::Path;

pub(crate) mod direct_input;
mod editor;
mod gamepad_filter;
mod games;
mod handles;
mod integrity;
pub(crate) mod ipc;
mod keyboard;
mod lock_state;
mod lock_xinput;
mod output;
mod runtime;
mod sdl;
pub(crate) mod service_control;
pub(crate) mod session_user;
mod tray;
mod winlogon_emitter;

pub use integrity::diagnose_foreground;
pub use runtime::{run, run_from_service, run_saved};
pub use winlogon_emitter::run as run_winlogon_emitter;

pub(crate) fn check_sdl(path: &Path) -> Result<(), String> {
    sdl::Sdl::load(path, false).map(|_| ())
}

pub fn unregister_service() -> Result<(), String> {
    service_control::unregister_command()
}

fn appearance_flags() -> u32 {
    session_user::console_dword(r"Software\PadPal", "KeyboardV1")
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

pub(crate) const PRODUCT_NAME: &str = env!("CARGO_PKG_NAME");

fn product_title() -> Vec<u16> {
    PRODUCT_NAME.encode_utf16().chain([0]).collect()
}

pub(crate) const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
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

fn exe_name(pid: u32) -> Option<String> {
    use windows_sys::Win32::{
        Foundation::CloseHandle,
        System::Threading::{
            OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
            PROCESS_QUERY_LIMITED_INFORMATION,
        },
    };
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
