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
        Storage::FileSystem::{
            CreateDirectoryW, MoveFileExW, DELETE, FILE_ATTRIBUTE_REPARSE_POINT,
            MOVEFILE_DELAY_UNTIL_REBOOT,
        },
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

const INSTALL_PREFIX: &str = "PadPal-Service";
const SERVICE_EXE: &str = "PadPal-Service.exe";
const INSTALLED_FILES: &[&str] = &[
    SERVICE_EXE,
    AGENT_EXE,
    "Profile.json",
    "SDL3.dll",
    "ProtectedDesktops",
    "Instalar-Servicio.ps1",
    "SDL3.previous",
    "SDL3.pending",
];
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

fn register(dll: &Path, checked_dll: &[u8]) -> io::Result<()> {
    let agent = std::env::current_exe()?;
    let service_binary = agent.with_file_name(SERVICE_EXE);
    let manager_path = agent.with_file_name("PadPal.exe");
    let owner = owner::interactive_sid()?;
    let profile_bytes = include_bytes!("../../../../profiles/Base.json");
    let source = std::str::from_utf8(profile_bytes).map_err(io::Error::other)?;
    crate::profile::Profile::parse(source).map_err(io::Error::other)?;
    for path in [&service_binary, &manager_path, dll] {
        if !path.is_file() {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                format!(
                    "{}: {}",
                    localized("Archivo no encontrado", "File not found"),
                    path.display()
                ),
            ));
        }
    }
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
    let installed = installed_editor()?;
    let shared = agent == installed.with_file_name(AGENT_EXE);
    let root = if shared {
        installed.parent().unwrap().to_owned()
    } else {
        known_folder(&FOLDERID_ProgramFiles)?.join(format!("{INSTALL_PREFIX}-{nonce}"))
    };
    if shared && fs::symlink_metadata(&root)?.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
    {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    // Setup has already validated and backed up any retained data.
    let prepared = shared && root.join("UpgradeBackup/state").is_file();
    if prepared {
        upgrade::validate_prepared(&root)?;
    } else if !shared {
        create_protected_directory(&root, None)?;
    }
    let result = (|| {
        if !shared {
            fs::copy(&agent, root.join(AGENT_EXE))?;
            fs::copy(service_binary, root.join(SERVICE_EXE))?;
            install_editor(&root, agent.parent().unwrap(), &owner)?;
        }
        if !shared || dll != bundled(&root) {
            fs::write(
                storage::custom_dir(&root, true)?.join("SDL3.dll"),
                checked_dll,
            )?;
        }
        administration::check_copy(&root, &sdl_path(&root)?)?;
        if !prepared {
            let path = storage::profile(&root, true)?;
            if !path.try_exists()? {
                fs::write(path, profile_bytes)?;
            }
        }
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
    })();
    if result.is_err() && !shared {
        let _ = clean_installation(&root, false);
    }
    result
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
            if error.raw_os_error() != Some(ERROR_SERVICE_NOT_ACTIVE as i32) {
                if status(&service)?.dwCurrentState != SERVICE_STOP_PENDING {
                    return Err(error);
                }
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
    let name = directory.file_name()?.to_str()?;
    let fields: Vec<_> = args.split_ascii_whitespace().collect();
    let launch_nonce = match fields.as_slice() {
        [LAUNCH_AGENT, nonce, _] if valid_nonce(nonce) => nonce,
        _ => return None,
    };
    (name == APP_DIR || name.eq_ignore_ascii_case(&format!("{INSTALL_PREFIX}-{launch_nonce}")))
        .then(|| directory.to_owned())
}

fn clean_installation(directory: &Path, keep_profile: bool) -> io::Result<()> {
    match fs::symlink_metadata(directory) {
        Ok(meta) if meta.is_dir() && meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0 => {
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        _ => {
            return Err(io::Error::other(localized(
                "Carpeta de instalación del servicio inesperada.",
                "Unexpected service installation directory.",
            )))
        }
    }
    let running = std::env::current_exe()?;
    let mut deferred = false;
    let editor = directory.join("Editor");
    if let Ok(meta) = fs::symlink_metadata(&editor) {
        if !meta.is_dir() || meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return Err(io::Error::other(localized(
                "Carpeta del editor inesperada",
                "Unexpected editor directory",
            )));
        }
        for file in EDITOR_FILES {
            let path = editor.join(file);
            match fs::remove_file(&path) {
                Ok(()) => {}
                Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                Err(_) => {
                    check(unsafe {
                        MoveFileExW(wide(&path).as_ptr(), null(), MOVEFILE_DELAY_UNTIL_REBOOT)
                    })?;
                    deferred = true;
                }
            }
        }
        if deferred {
            check(unsafe {
                MoveFileExW(wide(&editor).as_ptr(), null(), MOVEFILE_DELAY_UNTIL_REBOOT)
            })?;
        } else {
            fs::remove_dir(editor)?;
        }
    }
    for name in INSTALLED_FILES {
        if keep_profile && *name == "Profile.json" {
            continue;
        }
        let file = directory.join(name);
        match fs::remove_file(&file) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(_) if file == running => {
                check(unsafe {
                    MoveFileExW(wide(&file).as_ptr(), null(), MOVEFILE_DELAY_UNTIL_REBOOT)
                })?;
                deferred = true;
            }
            Err(error) => return Err(error),
        }
    }
    if deferred {
        check(unsafe {
            MoveFileExW(
                wide(directory).as_ptr(),
                null(),
                MOVEFILE_DELAY_UNTIL_REBOOT,
            )
        })
    } else {
        match fs::remove_dir(directory) {
            Err(e) if e.kind() == io::ErrorKind::DirectoryNotEmpty => Ok(()),
            result => result,
        }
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

pub(super) fn installed_editor() -> io::Result<PathBuf> {
    Ok(known_folder(&FOLDERID_ProgramFiles)?
        .join(APP_DIR)
        .join("PadPal.exe"))
}

// A development service runs a protected copy, never the original build output.
pub(super) fn managed_editor(agent: &Path, nonce: &str) -> Option<PathBuf> {
    let parent = known_folder(&FOLDERID_ProgramFiles).ok()?;
    manager_for_agent(agent, &parent, nonce)
}

fn manager_for_agent(agent: &Path, parent: &Path, nonce: &str) -> Option<PathBuf> {
    let root = agent.parent()?;
    if agent.file_name()? != AGENT_EXE || root.parent()? != parent || !valid_nonce(nonce) {
        return None;
    }
    let folder = if root == parent.join(APP_DIR) {
        root.to_owned()
    } else if root == parent.join(format!("{INSTALL_PREFIX}-{nonce}")) {
        root.join("Editor")
    } else {
        return None;
    };
    for dir in [root, folder.as_path()] {
        let meta = fs::symlink_metadata(dir).ok()?;
        if !meta.is_dir() || meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return None;
        }
    }
    let image = folder.join("PadPal.exe");
    let meta = fs::symlink_metadata(&image).ok()?;
    (meta.is_file() && meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0).then_some(image)
}

pub(super) fn profile_path(root: &Path) -> io::Result<PathBuf> {
    storage::profile(root, false)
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

pub(super) fn sdl_path(root: &Path) -> io::Result<PathBuf> {
    let custom = storage::custom_dir(root, false)?.join("SDL3.dll");
    Ok(if custom.is_file() {
        custom
    } else {
        bundled(root)
    })
}

const EDITOR_FILES: &[&str] = &[
    AGENT_EXE,
    "PadPal.exe",
    "PadPal.dll",
    "PadPal.deps.json",
    "PadPal.runtimeconfig.json",
];
fn install_editor(directory: &Path, source: &Path, owner: &str) -> io::Result<()> {
    let path = directory.join("Editor");
    create_protected_directory(&path, Some(owner))?;
    for name in EDITOR_FILES {
        fs::copy(source.join(name), path.join(name))?;
    }
    Ok(())
}

fn directory_acl(editor_user: Option<&str>) -> String {
    let mut acl = String::from("O:BAD:P(A;OICI;FA;;;BA)(A;OICI;FA;;;SY)");
    if let Some(sid) = editor_user {
        acl.push_str(&format!("(A;OICI;FRFX;;;{sid})"));
    }
    acl
}

fn create_protected_directory(path: &Path, editor_user: Option<&str>) -> io::Result<()> {
    create_with_acl(path, &directory_acl(editor_user))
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
    fn only_editor_grants_user_read_and_execute() {
        let service = "O:BAD:P(A;OICI;FA;;;BA)(A;OICI;FA;;;SY)";
        assert_eq!(directory_acl(None), service);
        assert_eq!(
            directory_acl(Some("S-1-5-21-1-200")),
            format!("{service}(A;OICI;FRFX;;;S-1-5-21-1-200)")
        );
    }

    #[test]
    fn shared_install_keeps_data_and_sdl_separate_from_binaries() {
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
        let dev = parent.join(format!("{INSTALL_PREFIX}-{id}"));
        fs::create_dir_all(&app).unwrap();
        fs::create_dir_all(dev.join("Editor")).unwrap();
        let resolve = |root: &Path| manager_for_agent(&root.join(AGENT_EXE), &parent, &id);
        assert_eq!(resolve(&app), None);
        fs::write(app.join("PadPal.exe"), []).unwrap();
        assert_eq!(resolve(&app), Some(app.join("PadPal.exe")));
        fs::write(dev.join("PadPal.exe"), []).unwrap();
        assert_eq!(resolve(&dev), None);
        let protected = dev.join("Editor/PadPal.exe");
        fs::write(&protected, []).unwrap();
        assert_eq!(resolve(&dev), Some(protected));
        assert_eq!(
            manager_for_agent(&dev.join(AGENT_EXE), &parent, &nonce().unwrap()),
            None
        );
        assert_eq!(manager_for_agent(&app.join(AGENT_EXE), &dev, &id), None);
        fs::remove_dir_all(parent).unwrap();
    }

    #[test]
    fn uninstall_accepts_only_the_expected_service_path_and_arguments() {
        let parent = Path::new(r"C:\Program Files");
        let nonce = "0703ed32e71b4e1086ee8cfa5e326781";
        let directory = parent.join(format!("{INSTALL_PREFIX}-{nonce}"));
        let binary = directory.join(SERVICE_EXE);
        let command = service_command(&binary, nonce, "S-1-5-21-1-200");
        let command = String::from_utf16(&command[..command.len() - 1]).unwrap();
        assert_eq!(owned_installation(&command, parent), Some(directory));
        assert!(
            owned_installation(&command.replace("--launch-agent", "--service"), parent).is_none()
        );
        assert!(owned_installation(&command, Path::new(r"C:\Somewhere Else")).is_none());
        assert!(
            owned_installation(&command.replace("--launch-agent", "--handoff"), parent).is_none()
        );
        assert!(
            owned_installation(&command.replace(&format!("-{nonce}"), "-other"), parent).is_none()
        );
    }
}
