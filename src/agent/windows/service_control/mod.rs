use super::integrity;
use padpal_shared::protocol::{valid_nonce, AGENT_EXE, LAUNCH_AGENT};
use padpal_shared::windows::service_config::{installed_config, manager, open_service, ScHandle};
use padpal_shared::windows::session::SessionUser;
use padpal_shared::windows::SERVICE_NAME as NAME;
use std::{
    ffi::{OsStr, OsString},
    fs, io,
    os::windows::{
        ffi::{OsStrExt, OsStringExt},
        fs::MetadataExt,
        process::CommandExt,
    },
    path::{Path, PathBuf},
    process::Command,
    ptr::{null, null_mut},
    thread,
    time::{Duration, Instant},
};
use windows_sys::{
    core::{w, GUID},
    Win32::{
        Foundation::{LocalFree, ERROR_SERVICE_DOES_NOT_EXIST, ERROR_SERVICE_NOT_ACTIVE},
        Security::{
            Authorization::ConvertStringSecurityDescriptorToSecurityDescriptorW,
            SECURITY_ATTRIBUTES,
        },
        Storage::FileSystem::{CreateDirectoryW, DELETE, FILE_ATTRIBUTE_REPARSE_POINT},
        System::{
            Com::{CoCreateGuid, CoTaskMemFree},
            Services::*,
            Threading::CREATE_NO_WINDOW,
        },
        UI::{
            Shell::{FOLDERID_ProgramFiles, SHGetKnownFolderPath},
            WindowsAndMessaging::{MessageBoxW, IDYES, MB_ICONERROR},
        },
    },
};

const SERVICE_EXE: &str = "PadPal-Service.exe";
const APP_DIR: &str = "PadPal";

fn status(service: &ScHandle) -> io::Result<SERVICE_STATUS> {
    let mut status = SERVICE_STATUS::default();
    check(unsafe { QueryServiceStatus(service.as_raw(), &mut status) })?;
    Ok(status)
}

pub(super) fn unregister_command() -> Result<(), String> {
    integrity::require_elevation()?;
    unregister(false).map_err(|error| {
        let message = format!(
            "{}: {error}",
            localized(
                "No se pudo quitar el servicio",
                "Could not unregister the service"
            )
        );
        show_error(&message);
        message
    })
}

use super::{english, localized};
mod administration;
mod owner;
mod storage;
mod upgrade;
pub(crate) use administration::configure;

fn register(root: &Path) -> io::Result<()> {
    if std::env::current_exe()? != root.join(AGENT_EXE) {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    upgrade::validate_prepared(root)?;
    for name in [SERVICE_EXE, "PadPal.exe"] {
        storage::regular(&root.join(name), false)?;
    }
    let owner = owner::interactive_sid()?;
    administration::check_copy(root, &sdl_path(root)?)?;
    let manager = manager(SC_MANAGER_CREATE_SERVICE | SC_MANAGER_CONNECT)?;
    match open_service(&manager, SERVICE_QUERY_STATUS) {
        Ok(_) => {
            return Err(io::Error::other(localized(
                concat!(env!("CARGO_PKG_NAME"), " ya está registrado."),
                concat!(env!("CARGO_PKG_NAME"), " is already registered."),
            )))
        }
        Err(error) if error.raw_os_error() == Some(ERROR_SERVICE_DOES_NOT_EXIST as i32) => {}
        Err(error) => return Err(error),
    }
    let nonce = nonce()?;
    let binary = root.join(SERVICE_EXE);
    let command = service_command(&binary, &nonce, &owner);
    let service = unsafe {
        CreateServiceW(
            manager.as_raw(),
            NAME,
            wide(super::PRODUCT_NAME).as_ptr(),
            SERVICE_QUERY_STATUS | DELETE | 0x40000, // WRITE_DAC
            SERVICE_WIN32_OWN_PROCESS,
            SERVICE_DEMAND_START,
            SERVICE_ERROR_NORMAL,
            command.as_ptr(),
            null(),
            null_mut(),
            null(),
            null(),
            null(),
        )
    };
    if service.is_null() {
        return Err(io::Error::last_os_error());
    }
    let service = unsafe { ScHandle::from_raw(service) };
    if let Err(error) = allow_owner_start(&service, &owner) {
        unsafe {
            DeleteService(service.as_raw());
        }
        return Err(error);
    }
    Ok(())
}

// The registered account can query and start the service without elevating WPF.
fn allow_owner_start(service: &ScHandle, owner: &str) -> io::Result<()> {
    let acl = wide(format!(
        "D:(A;;0xF01FF;;;SY)(A;;0xF01FF;;;BA)(A;;CCLCRP;;;{owner})"
    ));
    let mut descriptor = null_mut();
    check(unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            acl.as_ptr(),
            1,
            &mut descriptor,
            null_mut(),
        )
    })?;
    let result = check(unsafe {
        SetServiceObjectSecurity(
            service.as_raw(),
            windows_sys::Win32::Security::DACL_SECURITY_INFORMATION,
            descriptor,
        )
    });
    unsafe {
        LocalFree(descriptor);
    }
    result
}

pub(crate) fn start_installed() -> Result<(), String> {
    let run = || -> io::Result<()> {
        let service = open_service(
            &manager(SC_MANAGER_CONNECT)?,
            SERVICE_QUERY_CONFIG | SERVICE_QUERY_STATUS | SERVICE_START,
        )?;
        let (command, mode) = installed_config(&service)?;
        let root = owned_installation(&command, &known_folder(&FOLDERID_ProgramFiles)?)
            .ok_or(io::ErrorKind::PermissionDenied)?;
        let owner = SessionUser::current_sid()?;
        if command.split_ascii_whitespace().last() != Some(owner.as_str())
            || !command.contains(&format!("\" {LAUNCH_AGENT} "))
            || !matches!(mode, SERVICE_AUTO_START | SERVICE_DEMAND_START)
            || !root.join(SERVICE_EXE).is_file()
        {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        administration::start(&service)
    };
    run().map_err(|error| error.to_string())
}

fn unregister(keep_profile: bool) -> io::Result<()> {
    let manager = manager(SC_MANAGER_CONNECT)?;
    let service = open_service(
        &manager,
        DELETE | SERVICE_STOP | SERVICE_QUERY_STATUS | SERVICE_QUERY_CONFIG,
    )?;
    let (command, _) = installed_config(&service)?;
    let directory = owned_installation(&command, &known_folder(&FOLDERID_ProgramFiles)?)
        .ok_or_else(|| {
            io::Error::other(localized(
                concat!(
                    env!("CARGO_PKG_NAME"),
                    " apunta a un ejecutable inesperado."
                ),
                concat!(
                    env!("CARGO_PKG_NAME"),
                    " points to an unexpected executable."
                ),
            ))
        })?;
    if status(&service)?.dwCurrentState != SERVICE_STOPPED {
        let mut state = SERVICE_STATUS::default();
        if unsafe { ControlService(service.as_raw(), SERVICE_CONTROL_STOP, &mut state) } == 0 {
            let error = io::Error::last_os_error();
            if error.raw_os_error() != Some(ERROR_SERVICE_NOT_ACTIVE as i32)
                && status(&service)?.dwCurrentState != SERVICE_STOP_PENDING
            {
                return Err(error);
            }
        }
        let until = Instant::now() + Duration::from_secs(12);
        while status(&service)?.dwCurrentState != SERVICE_STOPPED {
            if Instant::now() >= until {
                return Err(io::Error::other(localized(
                    "El servicio no se detuvo a tiempo.",
                    "Timed out waiting for the service to stop.",
                )));
            }
            thread::sleep(Duration::from_millis(100));
        }
    }
    // Keep the registration available for a retry if cleanup fails.
    storage::uninstall(&directory, keep_profile)?;
    check(unsafe { DeleteService(service.as_raw()) })
}

fn owned_installation(command: &str, program_files: &Path) -> Option<PathBuf> {
    let (path, args) = command
        .strip_prefix('"')
        .and_then(|value| value.split_once("\" "))?;
    let binary = Path::new(path);
    if !binary
        .file_name()?
        .to_str()?
        .eq_ignore_ascii_case(SERVICE_EXE)
    {
        return None;
    }
    let directory = binary.parent()?;
    if !directory
        .parent()?
        .to_str()?
        .eq_ignore_ascii_case(program_files.to_str()?)
    {
        return None;
    }
    let fields: Vec<_> = args.split_ascii_whitespace().collect();
    match fields.as_slice() {
        [LAUNCH_AGENT, nonce, _] if valid_nonce(nonce) && directory.file_name()? == APP_DIR => {
            Some(directory.to_owned())
        }
        _ => None,
    }
}

fn known_folder(id: &GUID) -> io::Result<PathBuf> {
    let mut path = null_mut();
    let result = unsafe { SHGetKnownFolderPath(id, 0, null_mut(), &mut path) };
    if result < 0 {
        return Err(io::Error::from_raw_os_error(result));
    }
    let directory = PathBuf::from(unsafe { from_wide(path) });
    unsafe { CoTaskMemFree(path.cast()) };
    Ok(directory)
}

pub(super) fn installed_root() -> io::Result<PathBuf> {
    Ok(known_folder(&FOLDERID_ProgramFiles)?.join(APP_DIR))
}

pub(super) fn managed_editor(root: &Path) -> Option<PathBuf> {
    storage::regular(root, true).ok()?;
    let image = root.join("PadPal.exe");
    let meta = fs::symlink_metadata(&image).ok()?;
    (meta.is_file() && meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0).then_some(image)
}

pub(super) fn startup_profile(
    root: &Path,
) -> Result<(Option<PathBuf>, crate::profile::Profile), String> {
    let saved = storage::profile(root, false)
        .map_err(|e| e.to_string())
        .and_then(|path| crate::profile::Profile::load(&path).map(|p| (Some(path), p)));
    saved.or_else(|_| {
        #[cfg(not(test))]
        super::event_log::event(
            115,
            true,
            "Saved profile unavailable or unsafe. Using the built-in profile read-only.",
        );
        crate::profile::Profile::parse(include_str!("../../../../profiles/Base.json"))
            .map(|p| (None, p))
    })
}

pub(super) fn check_save_path(path: &Path) -> io::Result<()> {
    if storage::profile(&installed_root()?, false)? != path {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    Ok(())
}

fn bundled(root: &Path) -> PathBuf {
    root.join("SDL").join("SDL3.dll")
}

pub(super) fn custom_sdl_loaded(dll: &Path) -> Option<bool> {
    let agent = std::env::current_exe().ok()?;
    let default = bundled(agent.parent()?);
    match default.canonicalize() {
        Ok(path) => Some(path != dll),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Some(true),
        Err(_) => None,
    }
}

pub(super) fn unsafe_custom_sdl() -> bool {
    std::env::current_exe()
        .ok()
        .and_then(|exe| storage::custom_dir(exe.parent()?, false).err())
        .is_some_and(|e| e.kind() == io::ErrorKind::PermissionDenied)
}

pub(super) fn sdl_path(root: &Path) -> io::Result<PathBuf> {
    match storage::custom_dir(root, false) {
        Ok(dir) if dir.join("SDL3.dll").is_file() => return Ok(dir.join("SDL3.dll")),
        Ok(_) => (),
        Err(_) => {
            storage::regular(root, true)?;
            storage::regular(&root.join("SDL"), true)?;
            storage::regular(&bundled(root), false)?;
            administration::verify_bundled(root)?;
            #[cfg(not(test))]
            super::event_log::event(
                116,
                true,
                "Unsafe custom SDL ignored. Using the verified bundled library.",
            );
        }
    }
    Ok(bundled(root))
}

fn create_with_acl(path: &Path, acl: &str) -> io::Result<()> {
    let acl = wide(acl);
    let path = wide(path);
    let mut descriptor = null_mut();
    // Both strings are NUL-terminated. The descriptor must outlive CreateDirectoryW
    // and be freed on both outcomes after capturing the Windows error.
    check(unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            acl.as_ptr(),
            1,
            &mut descriptor,
            null_mut(),
        )
    })?;
    let attributes = SECURITY_ATTRIBUTES {
        nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: descriptor,
        bInheritHandle: 0,
    };
    let result = check(unsafe { CreateDirectoryW(path.as_ptr(), &attributes) });
    unsafe { LocalFree(descriptor) };
    result
}

pub(super) fn nonce() -> io::Result<String> {
    let mut guid = GUID::from_u128(0);
    let result = unsafe { CoCreateGuid(&mut guid) };
    if result < 0 {
        return Err(io::Error::from_raw_os_error(result));
    }
    Ok(format!(
        "{:08x}{:04x}{:04x}{:016x}",
        guid.data1,
        guid.data2,
        guid.data3,
        u64::from_be_bytes(guid.data4)
    ))
}

fn service_command(binary: &Path, nonce: &str, owner: &str) -> Vec<u16> {
    std::iter::once(b'"' as u16)
        .chain(binary.as_os_str().encode_wide())
        .chain(format!("\" {LAUNCH_AGENT} {nonce} {owner}").encode_utf16())
        .chain([0])
        .collect()
}

fn wide(text: impl AsRef<OsStr>) -> Vec<u16> {
    text.as_ref().encode_wide().chain([0]).collect()
}

unsafe fn from_wide(value: *const u16) -> OsString {
    let mut len = 0;
    while unsafe { *value.add(len) } != 0 {
        len += 1;
    }
    OsString::from_wide(unsafe { std::slice::from_raw_parts(value, len) })
}

fn check(result: i32) -> io::Result<()> {
    if result == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

fn show_error(message: &str) {
    let title = wide(if english() {
        concat!(env!("CARGO_PKG_NAME"), " service")
    } else {
        concat!("Servicio de ", env!("CARGO_PKG_NAME"))
    });
    unsafe {
        MessageBoxW(
            null_mut(),
            wide(message).as_ptr(),
            title.as_ptr(),
            MB_ICONERROR,
        )
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn install_keeps_data_and_sdl_separate_from_binaries() {
        let parent = Path::new(r"C:\Program Files");
        let root = parent.join(APP_DIR);
        let nonce = "0703ed32e71b4e1086ee8cfa5e326781";
        let command = format!(
            "\"{}\" --launch-agent {nonce} S-1-5-21-1",
            root.join(SERVICE_EXE).display()
        );
        assert_eq!(owned_installation(&command, parent), Some(root.clone()));
        assert!(owned_installation(&command.replace(APP_DIR, "Other"), parent).is_none());
        let temp = std::env::temp_dir().join(super::nonce().unwrap());
        let app = temp.join(APP_DIR);
        fs::create_dir_all(app.join("SDL")).unwrap();
        let agent = app.join(AGENT_EXE);
        fs::write(&agent, []).unwrap();
        assert_eq!(sdl_path(&app).unwrap(), bundled(&app));
        assert!(!app.join("SDL/Custom").exists());
        let custom = storage::custom_dir(&app, true).unwrap().join("SDL3.dll");
        fs::write(&custom, []).unwrap();
        assert_eq!(sdl_path(&app).unwrap(), custom);
        let profile = storage::profile(&app, true).unwrap();
        assert_eq!(
            profile,
            temp.join("ProgramData/PadPal/Profiles/Default.json")
        );
        fs::write(&profile, b"keep").unwrap();
        storage::uninstall(&app, true).unwrap();
        assert_eq!(fs::read(&profile).unwrap(), b"keep");
        assert!(!app.join("SDL/Custom").exists());
        storage::uninstall(&app, false).unwrap();
        assert!(!profile.exists());
        assert!(agent.is_file());
        assert_eq!(sdl_path(&app).unwrap(), bundled(&app));
        fs::remove_dir_all(temp).unwrap();
    }

    #[test]
    fn manager_is_bound_to_the_service_installation() {
        let id = nonce().unwrap();
        let parent = std::env::temp_dir().join(format!("padpal-manager-{id}"));
        let app = parent.join(APP_DIR);
        fs::create_dir_all(&app).unwrap();
        assert_eq!(managed_editor(&app), None);
        fs::write(app.join("PadPal.exe"), []).unwrap();
        assert_eq!(managed_editor(&app), Some(app.join("PadPal.exe")));
        fs::remove_dir_all(parent).unwrap();
    }

    #[test]
    fn uninstall_accepts_only_the_expected_service_path_and_arguments() {
        let parent = Path::new(r"C:\Program Files");
        let nonce = "0703ed32e71b4e1086ee8cfa5e326781";
        let directory = parent.join(APP_DIR);
        let binary = directory.join(SERVICE_EXE);
        let command = service_command(&binary, nonce, "S-1-5-21-1-200");
        let command = String::from_utf16(&command[..command.len() - 1]).unwrap();
        assert_eq!(owned_installation(&command, parent), Some(directory));
        let alternate = parent
            .join(format!("PadPal-Service-{nonce}"))
            .join(SERVICE_EXE);
        let other = command.replace(binary.to_str().unwrap(), alternate.to_str().unwrap());
        assert!(owned_installation(&other, parent).is_none());
        assert!(
            owned_installation(&command.replace("--launch-agent", "--service"), parent).is_none()
        );
        assert!(owned_installation(&command, Path::new(r"C:\Somewhere Else")).is_none());
        assert!(
            owned_installation(&command.replace("--launch-agent", "--handoff"), parent).is_none()
        );
        assert!(owned_installation(&command.replace(nonce, "invalid"), parent).is_none());
    }
}
