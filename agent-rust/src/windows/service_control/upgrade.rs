//! Setup runs the embedded agent from its temporary directory so the installed
//! agent, service and editor can all be replaced while the service is stopped.
use super::*;
use std::os::windows::fs::OpenOptionsExt;

const LEGACY: &str = "Desktop Controller Alpha";
const SNAPSHOT: &str = "Data/UpgradeBackup";
const FILES: &[&str] = &[
    AGENT_EXE,
    SERVICE_EXE,
    "DesktopController.exe",
    "DesktopController.dll",
    "DesktopController.deps.json",
    "DesktopController.runtimeconfig.json",
    "Fonts/OFL.txt",
    "SDL/SDL3.dll",
    "SDL/LICENSE.txt",
    "Data/Profile.json",
    "Data/ConfiguratorPath.txt",
];
const OPTIONAL: &[&str] = &[
    "Data/SDL3.dll",
    "unins000.exe",
    "unins000.dat",
    "unins000.msg",
];

fn invalid() -> io::Error {
    io::Error::other(localized(
        "No se reconoce la instalación o los datos del servicio. Se ha cancelado la actualización.",
        "Unrecognized installation or service data. Update cancelled.",
    ))
}

fn regular(path: &Path, directory: bool) -> io::Result<()> {
    let meta = fs::symlink_metadata(path)?;
    if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
        || if directory {
            !meta.is_dir()
        } else {
            !meta.is_file()
        }
    {
        return Err(invalid());
    }
    Ok(())
}

fn check_dirs(root: &Path) -> io::Result<()> {
    regular(root, true)?;
    for dir in ["Data", "SDL", "Fonts"] {
        regular(&root.join(dir), true)?;
    }
    Ok(())
}

fn editor_path(root: &Path) -> String {
    root.join("DesktopController.exe")
        .to_string_lossy()
        .into_owned()
}

fn validate_profile(root: &Path) -> io::Result<()> {
    crate::profile::Profile::load(&root.join("Data/Profile.json")).map_err(io::Error::other)?;
    if fs::read_to_string(root.join("Data/ConfiguratorPath.txt"))? != editor_path(root) {
        return Err(invalid());
    }
    Ok(())
}

fn check_editor(root: &Path) -> io::Result<()> {
    for name in ["DesktopController.exe", "DesktopController.dll"] {
        fs::OpenOptions::new()
            .read(true)
            .write(true)
            .share_mode(0)
            .open(root.join(name))
            .map_err(|_| {
                io::Error::other(localized(
                    "Guarda los cambios y cierra el configurador antes de actualizar.",
                    "Save your changes and close the configurator before updating.",
                ))
            })?;
    }
    Ok(())
}

fn files() -> impl Iterator<Item = (usize, &'static str)> {
    FILES.iter().chain(OPTIONAL).copied().enumerate()
}

fn verify_user_data(root: &Path) -> io::Result<()> {
    for (i, name) in files() {
        if !matches!(name, "Data/Profile.json" | "Data/SDL3.dll") {
            continue;
        }
        let current = root.join(name);
        let saved = root.join(SNAPSHOT).join(i.to_string());
        if name == "Data/SDL3.dll" && !saved.try_exists()? && !current.try_exists()? {
            continue;
        }
        regular(&current, false)?;
        regular(&saved, false)?;
        if fs::read(saved)? != fs::read(current)? {
            return Err(invalid());
        }
    }
    Ok(())
}

fn copy_checked(from: &Path, to: &Path) -> io::Result<()> {
    regular(from, false)?;
    if to.try_exists()? {
        regular(to, false)?;
    }
    fs::copy(from, to)?;
    if fs::read(from)? != fs::read(to)? {
        return Err(io::Error::other("Update backup verification failed"));
    }
    Ok(())
}

fn discard(root: &Path) -> io::Result<()> {
    let backup = root.join(SNAPSHOT);
    regular(&backup, true)?;
    for (i, _) in files() {
        let path = backup.join(i.to_string());
        if path.try_exists()? {
            fs::remove_file(path)?;
        }
    }
    let marker = backup.join("state");
    if marker.try_exists()? {
        fs::remove_file(marker)?;
    }
    fs::remove_dir(backup)
}

fn snapshot(root: &Path, state: &str) -> io::Result<()> {
    let backup = root.join(SNAPSHOT);
    // Data already has an inheritable administrators/SYSTEM-only ACL.
    fs::create_dir(&backup)?;
    let result = (|| {
        for (i, name) in files() {
            let from = root.join(name);
            if i < FILES.len() || from.try_exists()? {
                copy_checked(&from, &backup.join(i.to_string()))?;
            }
        }
        fs::write(backup.join("state"), state)
    })();
    if result.is_err() {
        let _ = discard(root);
    }
    result
}

fn restore(root: &Path) -> io::Result<()> {
    let backup = root.join(SNAPSHOT);
    regular(&backup, true)?;
    for (i, name) in files() {
        let from = backup.join(i.to_string());
        let target = root.join(name);
        if (i < FILES.len() || from.try_exists()?)
            && (!target.try_exists()? || fs::read(&target)? != fs::read(&from)?)
        {
            copy_checked(&from, &target)?;
        }
    }
    Ok(())
}

// Keep the original account, launch nonce, startup mode and service ACL.
fn command_for(root: &Path, args: &str) -> String {
    format!("\"{}\" {args}", root.join(SERVICE_EXE).display())
}

fn change_path(service: &ScHandle, command: &str) -> io::Result<()> {
    check(unsafe {
        ChangeServiceConfigW(
            service.0,
            SERVICE_NO_CHANGE,
            SERVICE_NO_CHANGE,
            SERVICE_NO_CHANGE,
            wide(command).as_ptr(),
            null(),
            null_mut(),
            null(),
            null(),
            null(),
            null(),
        )
    })
}

trait Resident {
    fn config(&self) -> io::Result<(String, u32)>;
    fn running(&self) -> io::Result<bool>;
    fn stop(&self) -> io::Result<()>;
    fn start(&self) -> io::Result<()>;
    fn point_to(&self, command: &str) -> io::Result<()>;
    fn verify(&self, root: &Path) -> io::Result<()>;
}

impl Resident for ScHandle {
    fn config(&self) -> io::Result<(String, u32)> {
        installed_config(self)
    }
    fn running(&self) -> io::Result<bool> {
        match status(self)?.dwCurrentState {
            SERVICE_RUNNING => Ok(true),
            SERVICE_STOPPED => Ok(false),
            _ => Err(invalid()),
        }
    }
    fn stop(&self) -> io::Result<()> {
        administration::stop(self)
    }
    fn start(&self) -> io::Result<()> {
        administration::start(self)
    }
    fn point_to(&self, command: &str) -> io::Result<()> {
        change_path(self, command)
    }
    fn verify(&self, root: &Path) -> io::Result<()> {
        if fs::read(root.join(AGENT_EXE))? != fs::read(std::env::current_exe()?)? {
            return Err(invalid());
        }
        administration::check_copy(root, &sdl_path(root))
    }
}

pub(super) fn run(op: &str) -> io::Result<()> {
    let service = open_service(
        &manager(SC_MANAGER_CONNECT)?,
        SERVICE_QUERY_CONFIG
            | SERVICE_QUERY_STATUS
            | SERVICE_CHANGE_CONFIG
            | SERVICE_START
            | SERVICE_STOP,
    )?;
    update(
        op,
        &known_folder(&FOLDERID_ProgramFiles)?,
        &SessionUser::current_sid()?,
        &service,
    )
}

fn update(op: &str, parent: &Path, owner: &str, service: &impl Resident) -> io::Result<()> {
    let target = parent.join(APP_DIR);
    let legacy = parent.join(LEGACY);
    let (command, mode) = service.config()?;
    let (_, args) = command.split_once("\" ").ok_or_else(invalid)?;
    let fields = args.split_ascii_whitespace().collect::<Vec<_>>();
    if !matches!(fields.as_slice(), ["--launch-agent", id, sid]
        if id.len() == 32 && id.bytes().all(|c| c.is_ascii_hexdigit()) && *sid == owner)
        || !matches!(mode, SERVICE_AUTO_START | SERVICE_DEMAND_START)
    {
        return Err(invalid());
    }
    let old = command == command_for(&legacy, args);
    if !old && command != command_for(&target, args) {
        return Err(invalid());
    }

    if matches!(op, "upgrade-alpha2" | "upgrade-prepare") {
        let root = if old { &legacy } else { &target };
        if old != (op == "upgrade-alpha2") || (if old { &target } else { &legacy }).try_exists()? {
            return Err(invalid());
        }
        check_dirs(root)?;
        check_editor(root)?;
        validate_profile(root)?;
        let running = service.running()?;
        let state = format!("{} {} {mode} {args}", u8::from(old), u8::from(running));
        if running {
            service.stop()?;
        }
        let result = (|| {
            check_editor(root)?;
            snapshot(root, &state)?;
            if old {
                if let Err(error) = fs::rename(root, &target) {
                    let _ = discard(root);
                    return Err(error);
                }
            }
            Ok(())
        })();
        if result.is_err() && running {
            service.start()?;
        }
        return result;
    }

    check_dirs(&target)?;
    let backup = target.join(SNAPSHOT);
    regular(&backup, true)?;
    let state = fs::read_to_string(backup.join("state"))?;
    let (origin, rest) = state.split_once(' ').ok_or_else(invalid)?;
    let (active, identity) = rest.split_once(' ').ok_or_else(invalid)?;
    if identity != format!("{mode} {args}")
        || !matches!(origin, "0" | "1")
        || !matches!(active, "0" | "1")
        || legacy.try_exists()?
    {
        return Err(invalid());
    }
    let migrated = origin == "1";
    let running = active == "1";
    match op {
        "upgrade-activate" => {
            if old != migrated || service.running()? {
                return Err(invalid());
            }
            for file in FILES {
                regular(&target.join(file), false)?;
            }
            verify_user_data(&target)?;
            if migrated {
                fs::write(
                    target.join("Data/ConfiguratorPath.txt"),
                    editor_path(&target),
                )?;
            }
            validate_profile(&target)?;
            service.verify(&target)?;
            if migrated {
                service.point_to(&command_for(&target, args))?;
            }
            if running {
                service.start()?;
            }
            Ok(())
        }
        "upgrade-rollback" => {
            service.stop()?;
            restore(&target)?;
            let original = if migrated { &legacy } else { &target };
            if migrated {
                if !old {
                    service.point_to(&command_for(&legacy, args))?;
                }
                fs::rename(&target, &legacy)?;
            }
            if running {
                service.start()?;
            }
            discard(original)
        }
        "upgrade-finish" if !old => discard(&target),
        _ => Err(invalid()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};

    const OWNER: &str = "S-1-5-21-1-200";
    const ARGS: &str = "--launch-agent 0123456789abcdef0123456789abcdef S-1-5-21-1-200";

    struct FakeService {
        command: RefCell<String>,
        mode: u32,
        active: Cell<bool>,
        fail_start: Cell<bool>,
    }

    impl Resident for FakeService {
        fn config(&self) -> io::Result<(String, u32)> {
            Ok((self.command.borrow().clone(), self.mode))
        }
        fn running(&self) -> io::Result<bool> {
            Ok(self.active.get())
        }
        fn stop(&self) -> io::Result<()> {
            self.active.set(false);
            Ok(())
        }
        fn start(&self) -> io::Result<()> {
            if self.fail_start.replace(false) {
                return Err(io::Error::other("start failed"));
            }
            self.active.set(true);
            Ok(())
        }
        fn point_to(&self, command: &str) -> io::Result<()> {
            self.command.replace(command.to_owned());
            Ok(())
        }
        fn verify(&self, root: &Path) -> io::Result<()> {
            assert_eq!(fs::read(root.join(AGENT_EXE))?, b"new");
            Ok(())
        }
    }

    fn fixture(alpha: bool, active: bool) -> (PathBuf, FakeService) {
        let parent = std::env::temp_dir().join(nonce().unwrap());
        let root = parent.join(if alpha { LEGACY } else { APP_DIR });
        for dir in ["Data", "SDL", "Fonts"] {
            fs::create_dir_all(root.join(dir)).unwrap();
        }
        for file in FILES {
            fs::write(root.join(file), b"old").unwrap();
        }
        fs::write(
            root.join("Data/Profile.json"),
            include_bytes!("../../../../agent/Base.json"),
        )
        .unwrap();
        fs::write(root.join("Data/ConfiguratorPath.txt"), editor_path(&root)).unwrap();
        fs::write(root.join("Data/SDL3.dll"), b"custom").unwrap();
        fs::write(root.join("user.txt"), b"keep").unwrap();
        (
            parent,
            FakeService {
                command: RefCell::new(command_for(&root, ARGS)),
                mode: if active {
                    SERVICE_AUTO_START
                } else {
                    SERVICE_DEMAND_START
                },
                active: Cell::new(active),
                fail_start: Cell::new(false),
            },
        )
    }

    #[test]
    fn updates_both_layouts_and_preserves_service_and_data() {
        for alpha in [true, false] {
            for active in [true, false] {
                let (parent, service) = fixture(alpha, active);
                let root = parent.join(APP_DIR);
                let run = |op| update(op, &parent, OWNER, &service).unwrap();
                run(if alpha {
                    "upgrade-alpha2"
                } else {
                    "upgrade-prepare"
                });
                assert!(!service.active.get());
                assert!(!parent.join(LEGACY).exists());
                fs::write(root.join(AGENT_EXE), b"new").unwrap();
                run("upgrade-activate");
                run("upgrade-finish");
                assert_eq!(service.active.get(), active);
                assert_eq!(*service.command.borrow(), command_for(&root, ARGS));
                assert_eq!(fs::read(sdl_path(&root)).unwrap(), b"custom");
                assert_eq!(
                    fs::read(root.join("Data/Profile.json")).unwrap(),
                    include_bytes!("../../../../agent/Base.json")
                );
                assert_eq!(fs::read(root.join("user.txt")).unwrap(), b"keep");
                assert!(!root.join(SNAPSHOT).exists());
                validate_profile(&root).unwrap();
                fs::remove_dir_all(parent).unwrap();
            }
        }
    }

    #[test]
    fn rolls_back_partial_copy_and_failed_restart() {
        for alpha in [true, false] {
            for partial in [true, false] {
                let (parent, service) = fixture(alpha, true);
                let original = parent.join(if alpha { LEGACY } else { APP_DIR });
                let root = parent.join(APP_DIR);
                let run = |op| update(op, &parent, OWNER, &service);
                run(if alpha {
                    "upgrade-alpha2"
                } else {
                    "upgrade-prepare"
                })
                .unwrap();
                fs::write(root.join(AGENT_EXE), b"new").unwrap();
                if partial {
                    fs::remove_file(root.join(SERVICE_EXE)).unwrap();
                } else {
                    service.fail_start.set(true);
                    assert!(run("upgrade-activate").is_err());
                }
                run("upgrade-rollback").unwrap();
                assert!(service.active.get());
                assert_eq!(*service.command.borrow(), command_for(&original, ARGS));
                assert_eq!(fs::read(original.join(AGENT_EXE)).unwrap(), b"old");
                assert_eq!(fs::read(original.join(SERVICE_EXE)).unwrap(), b"old");
                validate_profile(&original).unwrap();
                assert!(!original.join(SNAPSHOT).exists());
                fs::remove_dir_all(parent).unwrap();
            }
        }
    }

    #[test]
    fn refuses_changed_data_and_restores_the_original_library() {
        let (parent, service) = fixture(false, true);
        let root = parent.join(APP_DIR);
        let run = |op| update(op, &parent, OWNER, &service);
        run("upgrade-prepare").unwrap();
        fs::write(root.join(AGENT_EXE), b"new").unwrap();
        fs::write(root.join("Data/SDL3.dll"), b"modified").unwrap();
        assert!(run("upgrade-activate").is_err());
        assert!(!service.active.get());
        run("upgrade-rollback").unwrap();
        assert_eq!(fs::read(sdl_path(&root)).unwrap(), b"custom");
        fs::remove_dir_all(parent).unwrap();
    }

    #[test]
    fn inconsistent_or_busy_installations_are_left_alone() {
        let (parent, service) = fixture(true, true);
        let root = parent.join(LEGACY);
        let run = || update("upgrade-alpha2", &parent, OWNER, &service);
        assert!(update("upgrade-alpha2", &parent, "another", &service).is_err());
        let open = fs::File::open(root.join("DesktopController.exe")).unwrap();
        assert!(run().is_err());
        drop(open);
        fs::create_dir(parent.join(APP_DIR)).unwrap();
        assert!(run().is_err());
        fs::remove_dir(parent.join(APP_DIR)).unwrap();
        fs::write(root.join("Data/Profile.json"), b"bad").unwrap();
        assert!(run().is_err());
        assert!(service.active.get());
        assert!(!root.join(SNAPSHOT).exists());
        fs::remove_dir_all(parent).unwrap();
    }
}
