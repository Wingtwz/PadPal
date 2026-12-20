//! Administrative changes are separate from the resident pipe and profile writes.
use super::*;
use std::io::Read;
use windows_sys::Win32::{
    Security::Cryptography::CryptHashCertificate2,
    UI::WindowsAndMessaging::{MB_DEFBUTTON2, MB_ICONWARNING, MB_YESNO},
};

pub(crate) fn configure(args: Vec<OsString>) -> Result<(), String> {
    integrity::require_elevation()?;
    apply(&args).map_err(|e| {
        let message = format!(
            "{}\n{e}",
            localized(
                concat!("No se pudo actualizar ", env!("CARGO_PKG_NAME"), "."),
                concat!("Could not update ", env!("CARGO_PKG_NAME"), ".")
            )
        );
        if e.kind() != io::ErrorKind::Interrupted {
            show_error(&message);
        }
        message
    })
}

fn digest(bytes: &[u8]) -> io::Result<String> {
    let mut sha = [0u8; 32];
    let mut len = 32;
    check(unsafe {
        CryptHashCertificate2(
            w!("SHA256"),
            0,
            null(),
            bytes.as_ptr(),
            bytes.len() as u32,
            sha.as_mut_ptr(),
            &mut len,
        )
    })?;
    Ok(sha.iter().map(|b| format!("{b:02X}")).collect())
}

fn selected(path: &Path, expected: &OsStr) -> io::Result<Vec<u8>> {
    if !path.is_absolute()
        || !path
            .file_name()
            .is_some_and(|f| f.eq_ignore_ascii_case("SDL3.dll"))
        || !matches!(path.components().next(),Some(std::path::Component::Prefix(p)) if matches!(p.kind(),std::path::Prefix::Disk(_)))
    {
        return Err(io::Error::other(localized(
            "Selecciona una SDL3.dll de una unidad local.",
            "Select SDL3.dll on a local drive.",
        )));
    }
    const MAX: usize = 128 * 1024 * 1024;
    let mut bytes = Vec::new();
    fs::File::open(path)?
        .take(MAX as u64 + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() > MAX || !bytes.starts_with(b"MZ") || expected != OsStr::new(&digest(&bytes)?) {
        return Err(io::Error::other(localized(
            "SDL ha cambiado o no es válida. Vuelve a comprobar el archivo.",
            "SDL has changed or is invalid. Check the file again.",
        )));
    }
    Ok(bytes)
}

fn approve(path: &Path, sha: &OsStr, operation: &str) -> io::Result<()> {
    let details = match operation {
        "install" => localized(
            "Instalar el servicio sin acceso a escritorios protegidos.",
            "Install the service without access to protected desktops.",
        ),
        _ => localized(
            "Sustituir SDL y reiniciar el servicio.",
            "Replace SDL and restart the service.",
        ),
    };
    let message = wide(format!(
        "{details}\n\n{}\nSHA-256: {}\n\n{}",
        path.display(),
        sha.to_string_lossy(),
        localized(
            "El servicio ejecutará este archivo como SYSTEM. ¿Confías en su origen?",
            "The service will run this file as SYSTEM. Do you trust its source?"
        )
    ));
    if unsafe {
        MessageBoxW(
            null_mut(),
            message.as_ptr(),
            wide(concat!(env!("CARGO_PKG_NAME"), " · SDL3")).as_ptr(),
            MB_YESNO | MB_DEFBUTTON2 | MB_ICONWARNING,
        )
    } != IDYES
    {
        return Err(io::ErrorKind::Interrupted.into());
    }
    Ok(())
}

fn wait(service: &ScHandle, target: u32) -> io::Result<()> {
    let deadline = Instant::now() + Duration::from_secs(15);
    while status(service)?.dwCurrentState != target {
        if Instant::now() >= deadline {
            return Err(io::ErrorKind::TimedOut.into());
        }
        thread::sleep(Duration::from_millis(100));
    }
    Ok(())
}

pub(super) fn start(service: &ScHandle) -> io::Result<()> {
    if status(service)?.dwCurrentState == SERVICE_STOP_PENDING {
        wait(service, SERVICE_STOPPED)?;
    }
    if status(service)?.dwCurrentState == SERVICE_STOPPED {
        check(unsafe { StartServiceW(service.as_raw(), 0, null()) })?;
    }
    wait(service, SERVICE_RUNNING)
}

pub(super) fn stop(service: &ScHandle) -> io::Result<()> {
    if status(service)?.dwCurrentState != SERVICE_STOPPED {
        let mut state = SERVICE_STATUS::default();
        check(unsafe { ControlService(service.as_raw(), SERVICE_CONTROL_STOP, &mut state) })?;
    }
    wait(service, SERVICE_STOPPED)
}

pub(super) fn check_copy(root: &Path, file: &Path) -> io::Result<()> {
    let mut child = Command::new(root.join(AGENT_EXE))
        .arg("--check-sdl")
        .arg(file)
        .current_dir(root)
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()?;
    let deadline = Instant::now() + Duration::from_secs(12);
    loop {
        if let Some(result) = child.try_wait()? {
            return if result.success() {
                Ok(())
            } else {
                Err(io::Error::other(localized(
                    "La copia protegida de SDL no se pudo inicializar.",
                    "Could not initialize the protected copy of SDL.",
                )))
            };
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            return Err(io::ErrorKind::TimedOut.into());
        }
        thread::sleep(Duration::from_millis(100));
    }
}

pub(super) fn set_start_mode(service: &ScHandle, mode: u32) -> io::Result<()> {
    check(unsafe {
        ChangeServiceConfigW(
            service.as_raw(),
            SERVICE_NO_CHANGE,
            mode,
            SERVICE_NO_CHANGE,
            null(),
            null(),
            null_mut(),
            null(),
            null(),
            null(),
            null(),
        )
    })
}

fn apply(args: &[OsString]) -> io::Result<()> {
    let op = args.first().and_then(|v| v.to_str()).unwrap_or("");
    if args.len() == 1 && op == "uninstall-keep-profile" {
        return unregister(true);
    }
    if args.len() == 1 && op.starts_with("upgrade-") {
        return upgrade::run(op);
    }
    let installed = installed_editor()?;
    let package = installed.parent().unwrap();
    let default_dll = bundled(package);
    let manifest: serde_json::Value =
        serde_json::from_str(include_str!("../../../manager/SDL3.json"))?;
    let hash = manifest["dllSha256"]
        .as_str()
        .ok_or(io::ErrorKind::InvalidData)?;
    if op == "setup" && args.len() == 1 {
        if std::env::current_exe()? != package.join(AGENT_EXE) {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        let bytes = selected(&default_dll, OsStr::new(hash))?;
        return register(&default_dll, &bytes);
    }
    let selection = match (op, args) {
        ("install" | "sdl", [_, file, sha]) => {
            let path = Path::new(file);
            let bytes = selected(path, sha)?;
            if path != default_dll {
                approve(path, sha, op)?;
            } else if Some(hash) != sha.to_str() {
                return Err(io::ErrorKind::InvalidData.into());
            }
            if op == "install" {
                register(path, &bytes)?;
            }
            Some((path, bytes))
        }
        ("auto" | "manual" | "start" | "restart", [_]) => None,
        _ => return Err(io::ErrorKind::InvalidInput.into()),
    };
    let manager = manager(SC_MANAGER_CONNECT)?;
    let service = open_service(
        &manager,
        SERVICE_QUERY_CONFIG
            | SERVICE_QUERY_STATUS
            | SERVICE_CHANGE_CONFIG
            | SERVICE_START
            | SERVICE_STOP,
    )?;
    let (command, old_mode) = installed_config(&service)?;
    let root =
        owned_installation(&command, &known_folder(&FOLDERID_ProgramFiles)?).ok_or_else(|| {
            io::Error::other(localized(
                "Ruta de servicio desconocida.",
                "Unknown service path.",
            ))
        })?;
    let owner = SessionUser::current_sid()?;
    if !command.contains(&format!("\" {LAUNCH_AGENT} "))
        || command.split_ascii_whitespace().last() != Some(&owner)
        || fs::symlink_metadata(&root)?.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
    {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    if matches!(op, "start" | "install") {
        return start(&service);
    }
    let data = data_dir(&root);
    if fs::symlink_metadata(&data)?.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    let running = status(&service)?.dwCurrentState == SERVICE_RUNNING;
    let dll = data.join("SDL3.dll");
    let pending = data.join("SDL3.pending");
    let backup = data.join("SDL3.previous");
    let had_custom = dll.is_file();
    let mut restore_default = false;
    if let Some((path, bytes)) = selection {
        restore_default = root == package && path == default_dll;
        if restore_default {
            check_copy(&root, &default_dll)?;
        } else {
            fs::write(&pending, bytes)?;
            if let Err(e) = check_copy(&root, &pending) {
                let _ = fs::remove_file(&pending);
                return Err(e);
            }
        }
        if had_custom {
            fs::copy(&dll, &backup)?;
        }
    }
    let set_mode = |mode| set_start_mode(&service, mode);
    stop(&service)?;
    let result = (|| {
        match op {
            "auto" => set_mode(SERVICE_AUTO_START)?,
            "manual" => set_mode(SERVICE_DEMAND_START)?,
            "sdl" if !restore_default => fs::rename(&pending, &dll)?,
            "sdl" if had_custom => fs::remove_file(&dll)?,
            _ => {}
        }
        start(&service)
    })();
    if let Err(e) = result {
        stop(&service)?;
        if matches!(op, "auto" | "manual") {
            set_mode(old_mode)?;
        }
        if op == "sdl" {
            if had_custom {
                fs::rename(backup, dll)?;
            } else if dll.exists() {
                fs::remove_file(dll)?;
            }
        }
        if running {
            start(&service)?;
        }
        return Err(e);
    }
    if op == "sdl" && had_custom {
        fs::remove_file(backup)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn verifies_selection_before_service_changes() {
        assert_eq!(
            digest(b"abc").unwrap(),
            "BA7816BF8F01CFEA414140DE5DAE2223B00361A396177A9CB410FF61F20015AD"
        );
        assert!(selected(Path::new("SDL3.dll"), OsStr::new("")).is_err());
        assert!(apply(&["unknown".into()]).is_err());
        let dir = std::env::temp_dir().join(nonce().unwrap());
        fs::create_dir(&dir).unwrap();
        let file = dir.join("SDL3.dll");
        fs::write(&file, b"MZtest").unwrap();
        let hash = digest(b"MZtest").unwrap();
        assert_eq!(selected(&file, OsStr::new(&hash)).unwrap(), b"MZtest");
        fs::write(&file, b"MZchanged").unwrap();
        assert!(selected(&file, OsStr::new(&hash)).is_err());
        fs::remove_file(file).unwrap();
        fs::remove_dir(dir).unwrap();
    }
}
