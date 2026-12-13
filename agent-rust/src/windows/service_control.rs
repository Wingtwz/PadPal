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
    sync::atomic::{AtomicBool, Ordering::Relaxed},
    thread,
    time::{Duration, Instant},
};
use windows_sys::{
    core::{w, GUID, PCWSTR},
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
            Shell::{FOLDERID_ProgramFiles, FOLDERID_System, SHGetKnownFolderPath, ShellExecuteW},
            WindowsAndMessaging::{
                MessageBoxW, IDNO, IDYES, MB_ICONERROR, MB_ICONQUESTION, MB_YESNOCANCEL,
                SW_SHOWNORMAL,
            },
        },
    },
};

const NAME: PCWSTR = w!("DesktopController");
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
static MANAGING: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Copy)]
pub(super) enum ServiceChange {
    Register,
    Remove,
}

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

pub(super) fn state() -> Option<u32> {
    let service = open_service(&manager(SC_MANAGER_CONNECT).ok()?, SERVICE_QUERY_STATUS).ok()?;
    Some(status(&service).ok()?.dwCurrentState)
}

pub(super) fn open_elevated(exe: &Path) -> io::Result<()> {
    let exe = wide(exe);
    let result = unsafe {
        ShellExecuteW(
            null_mut(),
            w!("runas"),
            exe.as_ptr(),
            null(),
            null(),
            SW_SHOWNORMAL,
        )
    };
    if result as isize <= 32 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

pub(super) fn manage(
    change: ServiceChange,
    profile: &Path,
    dll: &Path,
    configurator: Option<&Path>,
) {
    if MANAGING.swap(true, Relaxed) {
        return;
    }
    match change {
        ServiceChange::Register => {
            let answer = unsafe {
                MessageBoxW(
                    null_mut(),
                    if english() {
                        w!("Enable controller input on UAC prompts and the sign-in screen?\n\nYes: include protected desktops.\nNo: normal and elevated windows only.")
                    } else {
                        w!("¿Permitir el mando en UAC y en la pantalla de inicio de sesión?\n\nSí: incluir escritorios protegidos.\nNo: solo ventanas normales y elevadas.")
                    },
                    if english() {
                        w!("Register Desktop Controller service")
                    } else {
                        w!("Registrar el servicio de Desktop Controller")
                    },
                    MB_YESNOCANCEL | MB_ICONQUESTION,
                )
            };
            if matches!(answer, IDYES | IDNO) {
                let profile = profile.to_owned();
                let dll = dll.to_owned();
                let configurator = configurator.map(Path::to_owned);
                thread::spawn(move || {
                    if let Err(error) = register(
                        Some(&profile),
                        &dll,
                        configurator.as_deref(),
                        answer == IDYES,
                        None,
                    ) {
                        show_error(&format!(
                            "{}: {error}",
                            localized(
                                "No se pudo registrar el servicio",
                                "Could not register the service"
                            )
                        ));
                    }
                    MANAGING.store(false, Relaxed);
                });
                return;
            }
        }
        ServiceChange::Remove => {
            if let Err(error) = spawn_removal() {
                show_error(&error.to_string());
            }
        }
    }
    MANAGING.store(false, Relaxed);
}

fn spawn_removal() -> io::Result<()> {
    Command::new(std::env::current_exe()?)
        .arg("--unregister-service")
        .current_dir(known_folder(&FOLDERID_System)?)
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()?;
    Ok(())
}

pub(super) fn unregister_command() -> Result<(), String> {
    integrity::require_elevation()?;
    unregister().map_err(|error| {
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
pub(crate) use administration::configure;

fn register(
    profile: Option<&Path>,
    dll: &Path,
    configurator: Option<&Path>,
    protected: bool,
    checked_dll: Option<&[u8]>,
) -> io::Result<()> {
    let agent = std::env::current_exe()?;
    let service_binary = agent.with_file_name(SERVICE_EXE);
    let configurator = configurator.ok_or_else(|| {
        io::Error::other(localized(
            "Falta la ruta del configurador.",
            "The configurator path is missing.",
        ))
    })?;
    let owner = SessionUser::current_sid()?;
    let profile_bytes = match profile {
        Some(path) => crate::profile::read_profile(fs::File::open(path)?).map_err(|error| {
            if error.kind() == io::ErrorKind::FileTooLarge {
                io::Error::other(localized(
                    "El perfil supera los 256 KiB.",
                    "The profile exceeds 256 KiB.",
                ))
            } else {
                error
            }
        })?,
        None => include_bytes!("../../../agent/Base.json").to_vec(),
    };
    let source = std::str::from_utf8(&profile_bytes).map_err(io::Error::other)?;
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
    // Uninstall can schedule deleting an in-use executable at reboot. Never reuse that path.
    let directory = known_folder(&FOLDERID_ProgramFiles)?.join(format!("{INSTALL_PREFIX}-{nonce}"));
    create_protected_directory(&directory, None)?;
    let result = (|| {
        fs::copy(agent, directory.join(AGENT_EXE))?;
        if Path::new(configurator)
            .file_name()
            .is_some_and(|f| f.eq_ignore_ascii_case("Abrir.ps1"))
        {
            install_editor(
                &directory,
                Path::new(configurator).parent().unwrap(),
                &owner,
            )?;
        }
        fs::copy(service_binary, directory.join(SERVICE_EXE))?;
        if let Some(bytes) = checked_dll {
            fs::write(directory.join("SDL3.dll"), bytes)?;
            administration::check_copy(&directory, &directory.join("SDL3.dll"))?;
        } else {
            fs::copy(dll, directory.join("SDL3.dll"))?;
        }
        fs::write(directory.join("Profile.json"), profile_bytes)?;
        fs::write(directory.join("ConfiguratorPath.txt"), configurator)?;
        if protected {
            fs::write(directory.join("ProtectedDesktops"), [])?;
        }
        let binary = directory.join(SERVICE_EXE);
        let command = service_command(&binary, &nonce, &owner);
        let service = unsafe {
            CreateServiceW(
                manager.0,
                NAME,
                NAME,
                SERVICE_QUERY_STATUS,
                SERVICE_WIN32_OWN_PROCESS,
                SERVICE_AUTO_START,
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
        drop(ScHandle(service));
        Ok(())
    })();
    if result.is_err() {
        let _ = clean_installation(&directory);
    }
    result
}

fn unregister() -> io::Result<()> {
    let manager = manager(SC_MANAGER_CONNECT)?;
    let service = open_service(
        &manager,
        DELETE | SERVICE_STOP | SERVICE_QUERY_STATUS | SERVICE_QUERY_CONFIG,
    )?;
    let command = installed_command(&service)?;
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
    clean_installation(&directory)
}

fn installed_command(service: &ScHandle) -> io::Result<String> {
    let mut needed = 0;
    unsafe { QueryServiceConfigW(service.0, null_mut(), 0, &mut needed) };
    if (needed as usize) < size_of::<QUERY_SERVICE_CONFIGW>() {
        return Err(io::Error::last_os_error());
    }
    let mut buffer = vec![0usize; (needed as usize).div_ceil(size_of::<usize>())];
    let config = buffer.as_mut_ptr().cast::<QUERY_SERVICE_CONFIGW>();
    check(unsafe { QueryServiceConfigW(service.0, config, needed, &mut needed) })?;
    let command = unsafe { (*config).lpBinaryPathName };
    Ok(unsafe { from_wide(command) }.to_string_lossy().into_owned())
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
    (name.eq_ignore_ascii_case(INSTALL_PREFIX)
        || name.eq_ignore_ascii_case(&format!("{INSTALL_PREFIX}-{launch_nonce}")))
    .then(|| directory.to_owned())
}

fn clean_installation(directory: &Path) -> io::Result<()> {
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
        fs::remove_dir(directory)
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
