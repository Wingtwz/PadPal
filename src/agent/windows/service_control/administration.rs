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

fn approve(path: &Path, sha: &OsStr) -> io::Result<()> {
    let details = localized(
        "Sustituir SDL y reiniciar el servicio.",
        "Replace SDL and restart the service.",
    );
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

fn bundled_hash() -> io::Result<String> {
    let manifest: serde_json::Value =
        serde_json::from_str(include_str!("../../../manager/SDL3.json"))?;
    let hash = manifest["dllSha256"]
        .as_str()
        .ok_or(io::ErrorKind::InvalidData)?;
    Ok(hash.to_owned())
}

pub(super) fn verify_bundled(root: &Path) -> io::Result<()> {
    selected(&bundled(root), OsStr::new(&bundled_hash()?)).map(|_| ())
}

fn recover_sdl(root: &Path, service: &ScHandle, replacement: Option<&[u8]>) -> io::Result<()> {
    storage::regular(root, true)?;
    storage::regular(&root.join("SDL"), true)?;
    verify_bundled(root)?;
    let staging = root.join("SDL").join(nonce()?);
    let dll = staging.join("SDL3.dll");
    if replacement.is_some() {
        storage::protected(&staging)?;
    }
    let result = (|| {
        if let Some(bytes) = replacement {
            fs::write(&dll, bytes)?;
            check_copy(root, &dll)?;
        } else {
            check_copy(root, &bundled(root))?;
        }
        let running = status(service)?.dwCurrentState == SERVICE_RUNNING;
        stop(service)?;
        let change = storage::replace_unsafe_custom(
            root,
            replacement.map(|_| staging.as_path()),
            || start(service),
            || stop(service),
        );
        if let Err(error) = change {
            if running {
                start(service)?;
            }
            return Err(io::Error::new(error.kind(), format!("{} {error}", localized(
                "No se pudo recuperar SDL\\Custom. Comprueba los permisos, los archivos adicionales y si la carpeta está en uso.",
                "Could not recover SDL\\Custom. Check permissions, unexpected files and whether the folder is in use."
            ))));
        }
        Ok(())
    })();
    if replacement.is_some() && result.is_err() {
        let _ = fs::remove_file(dll);
        let _ = fs::remove_dir(staging);
    }
    result
}

fn apply(args: &[OsString]) -> io::Result<()> {
    let op = args.first().and_then(|v| v.to_str()).unwrap_or("");
    if args.len() == 1 && op == "uninstall-keep-profile" {
        return unregister(true);
    }
    if args.len() == 1 && op.starts_with("upgrade-") {
        return upgrade::run(op);
    }
    let package = installed_root()?;
    let default_dll = bundled(&package);
    if op == "setup" && args.len() == 1 {
        verify_bundled(&package)?;
        return register(&package);
    }
    let selection = match (op, args) {
        ("sdl", [_, file, sha]) => {
            let path = Path::new(file);
            let bytes = selected(path, sha)?;
            if path != default_dll {
                approve(path, sha)?;
            } else if Some(bundled_hash()?.as_str()) != sha.to_str() {
                return Err(io::ErrorKind::InvalidData.into());
            }
            Some((path, bytes))
        }
        ("auto" | "manual" | "start" | "restart" | "repair-profile", [_]) => None,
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
    let owner = owner::interactive_sid()?;
    if !command.contains(&format!("\" {LAUNCH_AGENT} "))
        || command.split_ascii_whitespace().last() != Some(&owner)
        || fs::symlink_metadata(&root)?.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
    {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    if op == "start" {
        return start(&service);
    }
    let restore_default = selection
        .as_ref()
        .is_some_and(|(path, _)| *path == default_dll);
    let data = if let Some((_, bytes)) = &selection {
        match storage::custom_dir(&root, !restore_default) {
            Ok(dir) => dir,
            Err(e) if e.kind() == io::ErrorKind::PermissionDenied => {
                return recover_sdl(
                    &root,
                    &service,
                    (!restore_default).then_some(bytes.as_slice()),
                );
            }
            Err(e) => return Err(e),
        }
    } else {
        root.join("SDL/Custom")
    };
    let running = status(&service)?.dwCurrentState == SERVICE_RUNNING;
    let dll = data.join("SDL3.dll");
    let pending = data.join("SDL3.pending");
    let backup = data.join("SDL3.previous");
    let had_custom = selection.is_some() && dll.is_file();
    if let Some((_, bytes)) = selection {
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
            "repair-profile" => storage::repair_profile(&root)?,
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
    if restore_default {
        storage::remove_empty(&data)?;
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
