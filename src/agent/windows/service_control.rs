use super::{integrity, session_user::SessionUser};
use std::{
    ffi::{OsStr, OsString},
    fs, io,
    mem::size_of,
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

use desktop_controller_shared::windows::SERVICE_NAME as NAME;
const INSTALL_PREFIX: &str = "DesktopController-Service";
const SERVICE_EXE: &str = "desktop-controller-service.exe";
const AGENT_EXE: &str = "desktop-controller-agent.exe";
const INSTALLED_FILES: &[&str] = &[
    SERVICE_EXE,
    AGENT_EXE,
    "Profile.json",
    "SDL3.dll",
    "ConfiguratorPath.txt",
    "ProtectedDesktops",
    "Instalar-Servicio.ps1",
    "SDL3.previous",
    "SDL3.pending",
];
const APP_DIR: &str = "Desktop Controller";

struct ScHandle(SC_HANDLE);

impl Drop for ScHandle {
    fn drop(&mut self) {
        unsafe { CloseServiceHandle(self.0) };
    }
}

fn manager(access: u32) -> io::Result<ScHandle> {
    let manager = unsafe { OpenSCManagerW(null(), null(), access) };
    if manager.is_null() {
        Err(io::Error::last_os_error())
    } else {
        Ok(ScHandle(manager))
    }
}

fn open_service(manager: &ScHandle, access: u32) -> io::Result<ScHandle> {
    let service = unsafe { OpenServiceW(manager.0, NAME, access) };
    if service.is_null() {
        Err(io::Error::last_os_error())
    } else {
        Ok(ScHandle(service))
    }
}

fn status(service: &ScHandle) -> io::Result<SERVICE_STATUS> {
    let mut status = SERVICE_STATUS::default();
    check(unsafe { QueryServiceStatus(service.0, &mut status) })?;
    Ok(status)
}

pub(crate) fn automatic() -> bool {
    manager(SC_MANAGER_CONNECT)
        .and_then(|m| open_service(&m, SERVICE_QUERY_CONFIG))
        .and_then(|s| installed_config(&s))
        .is_ok_and(|(_, mode)| mode == SERVICE_AUTO_START)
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
mod upgrade;
pub(crate) use administration::configure;

fn register(dll: &Path, checked_dll: &[u8]) -> io::Result<()> {
    let agent = std::env::current_exe()?;
    let service_binary = agent.with_file_name(SERVICE_EXE);
    let configurator = agent.with_file_name("DesktopController.exe");
    let owner = SessionUser::current_sid()?;
    let profile_bytes = include_bytes!("../../../profiles/Base.json");
    let source = std::str::from_utf8(profile_bytes).map_err(io::Error::other)?;
    crate::profile::Profile::parse(source).map_err(io::Error::other)?;
    let configurator = std::path::absolute(configurator)?;
    for path in [&service_binary, &configurator, dll] {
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
    let configurator = configurator.to_str().ok_or_else(|| {
        io::Error::other(localized(
            "Ruta del configurador no válida.",
            "Invalid configurator path.",
        ))
    })?;
    let manager = manager(SC_MANAGER_CREATE_SERVICE | SC_MANAGER_CONNECT)?;
    match open_service(&manager, SERVICE_QUERY_STATUS) {
        Ok(_) => {
            return Err(io::Error::other(localized(
                "DesktopController ya está registrado.",
                "DesktopController is already registered.",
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
    let directory = data_dir(&root);
    // Setup has already validated and backed up any retained data.
    let prepared = shared && directory.join("UpgradeBackup/state").is_file();
    if prepared {
        upgrade::validate_prepared(&root)?;
    } else {
        create_protected_directory(&directory, None)?;
    }
    let result = (|| {
        if !shared {
            fs::copy(&agent, root.join(AGENT_EXE))?;
            fs::copy(service_binary, root.join(SERVICE_EXE))?;
            install_editor(&directory, agent.parent().unwrap(), &owner)?;
        }
        if !shared || dll != bundled(&root) {
            fs::write(directory.join("SDL3.dll"), checked_dll)?;
        }
        administration::check_copy(&root, &sdl_path(&root))?;
        if !prepared {
            fs::write(directory.join("Profile.json"), profile_bytes)?;
        }
        fs::write(directory.join("ConfiguratorPath.txt"), configurator)?;
        let binary = root.join(SERVICE_EXE);
        let command = service_command(&binary, &nonce, &owner);
        let service = unsafe {
            CreateServiceW(
                manager.0,
                NAME,
                NAME,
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
        let service = ScHandle(service);
        if let Err(error) = allow_owner_start(&service, &owner) {
            unsafe {
                DeleteService(service.0);
            }
            return Err(error);
        }
        Ok(())
    })();
    if result.is_err() && !prepared {
        let _ = clean_installation(&directory, false);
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
            service.0,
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
            || !command.contains("\" --launch-agent ")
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
                "DesktopController apunta a un ejecutable inesperado.",
                "DesktopController points to an unexpected executable.",
            ))
        })?;
    if status(&service)?.dwCurrentState != SERVICE_STOPPED {
        let mut state = SERVICE_STATUS::default();
        if unsafe { ControlService(service.0, SERVICE_CONTROL_STOP, &mut state) } == 0 {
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
    check(unsafe { DeleteService(service.0) })?;
    drop(service);
    clean_installation(&data_dir(&directory), keep_profile)
}

fn installed_config(service: &ScHandle) -> io::Result<(String, u32)> {
    let mut needed = 0;
    unsafe { QueryServiceConfigW(service.0, null_mut(), 0, &mut needed) };
    if (needed as usize) < size_of::<QUERY_SERVICE_CONFIGW>() {
        return Err(io::Error::last_os_error());
    }
    let mut buffer = vec![0usize; (needed as usize).div_ceil(size_of::<usize>())];
    let config = buffer.as_mut_ptr().cast::<QUERY_SERVICE_CONFIGW>();
    check(unsafe { QueryServiceConfigW(service.0, config, needed, &mut needed) })?;
    let command = unsafe { (*config).lpBinaryPathName };
    Ok((
        unsafe { from_wide(command) }.to_string_lossy().into_owned(),
        unsafe { (*config).dwStartType },
    ))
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
        ["--service", nonce] | ["--launch-agent", nonce, _]
            if nonce.len() == 32 && nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) =>
        {
            nonce
        }
        _ => return None,
    };
    ((name == APP_DIR && matches!(fields.as_slice(), ["--launch-agent", _, _]))
        || name.eq_ignore_ascii_case(INSTALL_PREFIX)
        || name.eq_ignore_ascii_case(&format!("{INSTALL_PREFIX}-{launch_nonce}")))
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
        .join("DesktopController.exe"))
}

pub(super) fn data_dir(root: &Path) -> PathBuf {
    if root.file_name() == Some(OsStr::new(APP_DIR)) {
        root.join("Data")
    } else {
        root.to_owned()
    }
}

fn bundled(root: &Path) -> PathBuf {
    root.join("SDL").join("SDL3.dll")
}

pub(super) fn sdl_path(root: &Path) -> PathBuf {
    let custom = data_dir(root).join("SDL3.dll");
    if custom.is_file() {
        custom
    } else {
        bundled(root)
    }
}

const EDITOR_FILES: &[&str] = &[
    AGENT_EXE,
    "DesktopController.exe",
    "DesktopController.dll",
    "DesktopController.deps.json",
    "DesktopController.runtimeconfig.json",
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
    let acl = wide(directory_acl(editor_user));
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
        .chain(format!("\" --launch-agent {nonce} {owner}").encode_utf16())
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
    unsafe {
        MessageBoxW(
            null_mut(),
            wide(message).as_ptr(),
            if english() {
                w!("Desktop Controller service")
            } else {
                w!("Servicio de Desktop Controller")
            },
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
        assert_eq!(data_dir(&root), root.join("Data"));
        assert!(owned_installation(&command.replace(APP_DIR, "Other"), parent).is_none());
        let temp = std::env::temp_dir().join(super::nonce().unwrap());
        let app = temp.join(APP_DIR);
        let data = data_dir(&app);
        fs::create_dir_all(&data).unwrap();
        let agent = app.join(AGENT_EXE);
        fs::write(&agent, []).unwrap();
        assert_eq!(sdl_path(&app), app.join("SDL").join("SDL3.dll"));
        fs::write(data.join("SDL3.dll"), []).unwrap();
        assert_eq!(sdl_path(&app), data.join("SDL3.dll"));
        fs::write(data.join("Profile.json"), b"keep").unwrap();
        clean_installation(&data, true).unwrap();
        assert_eq!(fs::read(data.join("Profile.json")).unwrap(), b"keep");
        assert!(!data.join("SDL3.dll").exists());
        clean_installation(&data, false).unwrap();
        assert!(!data.exists());
        assert!(agent.is_file());
        assert_eq!(sdl_path(&app), bundled(&app));
        fs::remove_dir_all(temp).unwrap();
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
        let legacy = parent.join(INSTALL_PREFIX);
        let legacy_command = format!(
            "\"{}\" --service {nonce}",
            legacy.join(SERVICE_EXE).display()
        );
        assert_eq!(owned_installation(&legacy_command, parent), Some(legacy));
        assert!(owned_installation(&command, Path::new(r"C:\Somewhere Else")).is_none());
        assert!(
            owned_installation(&command.replace("--launch-agent", "--handoff"), parent).is_none()
        );
        assert!(
            owned_installation(&command.replace(&format!("-{nonce}"), "-other"), parent).is_none()
        );
    }
}
