//! Setup runs the embedded agent from its temporary directory so the installed
//! agent, service and editor can all be replaced while the service is stopped.
use super::*;
use storage::{exists, regular, CUSTOM, PROFILE};

const SNAPSHOT: &str = "UpgradeBackup";
const PAYLOAD: &[&str] = &[
    AGENT_EXE,
    SERVICE_EXE,
    "PadPal.exe",
    "PadPal.dll",
    "PadPal.deps.json",
    "PadPal.runtimeconfig.json",
    "Fonts/OFL.txt",
    "SDL/SDL3.dll",
    "SDL/LICENSE.txt",
];
const DATA: &[&str] = &[PROFILE, CUSTOM];
const OPTIONAL: &[&str] = &["unins000.exe", "unins000.dat", "unins000.msg"];

fn invalid() -> io::Error {
    io::Error::other(localized(
        "No se reconoce la instalación o los datos del servicio. Se ha cancelado la actualización.",
        "Unrecognized installation or service data. Update cancelled.",
    ))
}

fn check_dirs(root: &Path) -> io::Result<()> {
    regular(root, true)?;
    for dir in ["SDL", "Fonts"] {
        regular(&root.join(dir), true)?;
    }
    Ok(())
}

fn target(root: &Path, name: &str) -> io::Result<PathBuf> {
    match name {
        PROFILE => storage::profile(root, false),
        CUSTOM => Ok(storage::custom_dir(root, false)?.join("SDL3.dll")),
        _ => Ok(root.join(name)),
    }
}

// Older PadPal builds kept both files under Data. Keep those originals until
// activation succeeds so rollback can always restart the previous agent.
fn migrate(root: &Path, committed: bool) -> io::Result<()> {
    let old = root.join("Data");
    if !exists(&old)? {
        return Ok(());
    }
    regular(&old, true)?;
    for (name, destination) in [("Profile.json", PROFILE), ("SDL3.dll", CUSTOM)] {
        let source = old.join(name);
        if !exists(&source)? {
            continue;
        }
        regular(&source, false)?;
        let file = target(root, destination)?;
        if committed {
            if exists(&file)? && fs::read(&source)? == fs::read(&file)? {
                fs::remove_file(source)?;
            }
        } else if !exists(&file)? {
            if destination == CUSTOM {
                storage::custom_dir(root, true)?;
            }
            copy_checked(&source, &file)?;
        }
    }
    if committed {
        storage::remove_empty(&old)?;
    }
    Ok(())
}

fn validate_profile(root: &Path) -> io::Result<()> {
    crate::profile::Profile::load(&storage::profile(root, false)?).map_err(io::Error::other)?;
    Ok(())
}

pub(super) fn validate_prepared(root: &Path) -> io::Result<()> {
    check_dirs(root)?;
    regular(&root.join(SNAPSHOT), true)?;
    let marker = root.join(SNAPSHOT).join("state");
    regular(&marker, false)?;
    if fs::read_to_string(marker)? != "0 new" {
        return Err(invalid());
    }
    for file in DATA {
        let path = target(root, file)?;
        if *file != CUSTOM || exists(&path)? {
            regular(&path, false)?;
        }
    }
    validate_profile(root)
}

fn prepare_dirs(root: &Path) -> io::Result<()> {
    if !exists(root)? {
        fs::create_dir(root)?;
    }
    regular(root, true)?;
    for dir in ["SDL", "Fonts"] {
        let path = root.join(dir);
        if !exists(&path)? {
            fs::create_dir(&path)?;
        }
        regular(&path, true)?;
    }
    storage::profile(root, true)?;
    for (_, name) in files() {
        let path = target(root, name)?;
        if exists(&path)? {
            regular(&path, false)?;
        }
    }
    Ok(())
}

fn repair_data(root: &Path) -> io::Result<()> {
    let profile = storage::profile(root, false)?;
    if exists(&profile)? {
        regular(&profile, false)?;
        // Never discard an unreadable or incompatible user profile.
        let bytes = fs::read(&profile)?;
        if std::str::from_utf8(&bytes)
            .ok()
            .and_then(|s| crate::profile::Profile::parse(s).ok())
            .is_none()
        {
            fs::rename(
                &profile,
                profile.with_file_name(format!("Default-{}.json", nonce()?)),
            )?;
        }
    }
    if !exists(&profile)? {
        fs::write(&profile, include_bytes!("../../../../profiles/Base.json"))?;
    }
    validate_profile(root)
}

fn files() -> impl Iterator<Item = (usize, &'static str)> {
    PAYLOAD
        .iter()
        .chain(DATA)
        .chain(OPTIONAL)
        .copied()
        .enumerate()
}

fn verify_user_data(root: &Path) -> io::Result<()> {
    for (i, name) in files() {
        if !DATA.contains(&name) {
            continue;
        }
        let current = target(root, name)?;
        let saved = root.join(SNAPSHOT).join(i.to_string());
        if !exists(&saved)? && !exists(&current)? {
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
    let missing = backup.join("missing");
    if exists(&missing)? {
        fs::remove_file(missing)?;
    }
    let marker = backup.join("state");
    if marker.try_exists()? {
        fs::remove_file(marker)?;
    }
    fs::remove_dir(backup)
}

fn snapshot(root: &Path, state: &str) -> io::Result<()> {
    let backup = root.join(SNAPSHOT);
    storage::protected(&backup)?;
    let result = (|| {
        let mut missing = Vec::new();
        for (i, name) in files() {
            let from = target(root, name)?;
            if exists(&from)? {
                copy_checked(&from, &backup.join(i.to_string()))?;
            } else {
                missing.push(i as u8);
            }
        }
        fs::write(backup.join("missing"), missing)?;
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
    regular(&backup.join("missing"), false)?;
    let missing = fs::read(backup.join("missing"))?;
    for (i, name) in files() {
        let from = backup.join(i.to_string());
        let target = target(root, name)?;
        if !missing.contains(&(i as u8)) {
            regular(&from, false)?;
            if !exists(&target)? || fs::read(&target)? != fs::read(&from)? {
                copy_checked(&from, &target)?;
            }
        } else if (PAYLOAD.contains(&name) || DATA.contains(&name)) && exists(&target)? {
            regular(&target, false)?;
            fs::remove_file(&target)?;
        }
    }
    Ok(())
}

#[cfg(test)]
fn command_for(root: &Path, args: &str) -> String {
    format!("\"{}\" {args}", root.join(SERVICE_EXE).display())
}

trait Resident {
    fn config(&self) -> io::Result<(String, u32)>;
    fn running(&self) -> io::Result<bool>;
    fn stop(&self) -> io::Result<()>;
    fn start(&self) -> io::Result<()>;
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
        if self.config()?.1 != SERVICE_DISABLED {
            return administration::start(self);
        }
        // A running service can have been disabled after it started.
        administration::set_start_mode(self, SERVICE_DEMAND_START)?;
        let result = administration::start(self);
        administration::set_start_mode(self, SERVICE_DISABLED)?;
        result
    }
    fn verify(&self, root: &Path) -> io::Result<()> {
        if fs::read(root.join(AGENT_EXE))? != fs::read(std::env::current_exe()?)? {
            return Err(invalid());
        }
        administration::check_copy(root, &sdl_path(root)?)
    }
}

pub(super) fn run(op: &str) -> io::Result<()> {
    let parent = known_folder(&FOLDERID_ProgramFiles)?;
    let root = parent.join(APP_DIR);
    if op == "upgrade-finish" {
        check_dirs(&root)?;
        migrate(&root, true)?;
        return discard(&root);
    }
    let manager = manager(SC_MANAGER_CONNECT)?;
    let service = match open_service(
        &manager,
        SERVICE_QUERY_CONFIG
            | SERVICE_QUERY_STATUS
            | SERVICE_START
            | SERVICE_STOP
            | SERVICE_CHANGE_CONFIG,
    ) {
        Ok(s) => Some(s),
        Err(e) if e.raw_os_error() == Some(ERROR_SERVICE_DOES_NOT_EXIST as i32) => None,
        Err(e) => return Err(e),
    };
    update(op, &parent, service.as_ref().map(|s| s as &dyn Resident))
}

fn update(op: &str, parent: &Path, service: Option<&dyn Resident>) -> io::Result<()> {
    let root = parent.join(APP_DIR);
    // Keep the registered owner, even when a different administrator runs Setup.
    let identity = if let Some(s) = service {
        let (command, mode) = s.config()?;
        let owner = command.split_ascii_whitespace().last().unwrap_or_default();
        if !owner.starts_with("S-1-")
            || !owner[4..]
                .split('-')
                .all(|field| !field.is_empty() && field.bytes().all(|c| c.is_ascii_digit()))
            || owned_installation(&command, parent).as_ref() != Some(&root)
            || !matches!(
                mode,
                SERVICE_AUTO_START | SERVICE_DEMAND_START | SERVICE_DISABLED
            )
        {
            return Err(invalid());
        }
        format!("{mode} {command}")
    } else {
        "new".to_owned()
    };
    let backup = root.join(SNAPSHOT);
    if matches!(op, "upgrade-prepare" | "upgrade-prepare-new") {
        if service.is_none() != (op == "upgrade-prepare-new") {
            return Err(invalid());
        }
        prepare_dirs(&root)?;
        if exists(&backup)? {
            regular(&backup, true)?;
            fs::rename(&backup, root.join(format!("UpgradeBackup-{}", nonce()?)))?;
        }
        let running = service.map_or(Ok(false), |s| s.running())?;
        if let Some(s) = service.filter(|_| running) {
            s.stop()?;
        }
        if let Err(e) = snapshot(&root, &format!("{} {identity}", u8::from(running))) {
            if let Some(s) = service.filter(|_| running) {
                s.start()?;
            }
            return Err(e);
        }
        return Ok(());
    }

    check_dirs(&root)?;
    regular(&backup, true)?;
    regular(&backup.join("state"), false)?;
    let state = fs::read_to_string(backup.join("state"))?;
    let (active, original) = state.split_once(' ').ok_or_else(invalid)?;
    if original != identity || !matches!(active, "0" | "1") {
        return Err(invalid());
    }
    let running = active == "1";
    match op {
        "upgrade-activate" | "upgrade-activate-new" => {
            if service.is_none() != (op == "upgrade-activate-new")
                || service.map_or(Ok(false), |s| s.running())?
            {
                return Err(invalid());
            }
            for file in PAYLOAD {
                regular(&root.join(file), false)?;
            }
            verify_user_data(&root)?;
            migrate(&root, false)?;
            repair_data(&root)?;
            if let Some(s) = service {
                s.verify(&root)?;
                if running {
                    s.start()?;
                }
            }
            Ok(())
        }
        "upgrade-rollback" => {
            if let Some(s) = service {
                s.stop()?;
            }
            restore(&root)?;
            storage::remove_empty(&root.join("SDL/Custom"))?;
            if let Some(s) = service.filter(|_| running) {
                s.start()?;
            }
            discard(&root)
        }
        _ => Err(invalid()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};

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
        fn verify(&self, root: &Path) -> io::Result<()> {
            assert_eq!(fs::read(root.join(AGENT_EXE))?, b"new");
            Ok(())
        }
    }

    fn fixture(active: bool) -> (PathBuf, FakeService) {
        let parent = std::env::temp_dir().join(nonce().unwrap());
        let root = parent.join(APP_DIR);
        for dir in ["SDL", "Fonts"] {
            fs::create_dir_all(root.join(dir)).unwrap();
        }
        storage::profile(&root, true).unwrap();
        storage::custom_dir(&root, true).unwrap();
        for file in PAYLOAD {
            fs::write(root.join(file), b"old").unwrap();
        }
        fs::write(
            storage::profile(&root, false).unwrap(),
            include_bytes!("../../../../profiles/Base.json"),
        )
        .unwrap();
        fs::write(root.join(CUSTOM), b"custom").unwrap();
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
    fn previous_layout_is_preserved_until_commit_and_restored_on_rollback() {
        for rollback in [false, true] {
            let (parent, service) = fixture(true);
            let root = parent.join(APP_DIR);
            let old = root.join("Data");
            fs::create_dir(&old).unwrap();
            let profile = storage::profile(&root, false).unwrap();
            let mut original = fs::read(&profile).unwrap();
            original.push(b' ');
            fs::write(old.join("Profile.json"), &original).unwrap();
            fs::remove_file(&profile).unwrap();
            fs::rename(root.join(CUSTOM), old.join("SDL3.dll")).unwrap();
            fs::remove_dir(root.join("SDL/Custom")).unwrap();
            let run = |op| update(op, &parent, Some(&service)).unwrap();
            run("upgrade-prepare");
            fs::write(root.join(AGENT_EXE), b"new").unwrap();
            run("upgrade-activate");
            assert_eq!(fs::read(&profile).unwrap(), original);
            assert_eq!(fs::read(root.join(CUSTOM)).unwrap(), b"custom");
            assert!(old.join("Profile.json").is_file());
            if rollback {
                run("upgrade-rollback");
                assert_eq!(fs::read(old.join("Profile.json")).unwrap(), original);
                assert_eq!(fs::read(old.join("SDL3.dll")).unwrap(), b"custom");
                assert!(!profile.exists());
                assert!(!root.join("SDL/Custom").exists());
            } else {
                migrate(&root, true).unwrap();
                discard(&root).unwrap();
                assert!(!old.exists());
                assert_eq!(fs::read(&profile).unwrap(), original);
            }
            fs::remove_dir_all(parent).unwrap();
        }
    }

    #[test]
    fn new_install_does_not_create_a_custom_library_directory() {
        let parent = std::env::temp_dir().join(nonce().unwrap());
        fs::create_dir(&parent).unwrap();
        let root = parent.join(APP_DIR);
        update("upgrade-prepare-new", &parent, None).unwrap();
        for file in PAYLOAD {
            fs::write(root.join(file), b"new").unwrap();
        }
        update("upgrade-activate-new", &parent, None).unwrap();
        validate_prepared(&root).unwrap();
        discard(&root).unwrap();
        assert!(!root.join("Data").exists());
        assert!(!root.join("SDL/Custom").exists());
        assert!(storage::profile(&root, false).unwrap().is_file());
        fs::remove_dir_all(parent).unwrap();
    }

    #[test]
    fn updates_preserve_service_and_data() {
        for active in [true, false] {
            let (parent, service) = fixture(active);
            let root = parent.join(APP_DIR);
            let run = |op| update(op, &parent, Some(&service)).unwrap();
            run("upgrade-prepare");
            assert!(!service.active.get());
            fs::write(root.join(AGENT_EXE), b"new").unwrap();
            run("upgrade-activate");
            discard(&root).unwrap();
            assert_eq!(service.active.get(), active);
            assert_eq!(*service.command.borrow(), command_for(&root, ARGS));
            assert_eq!(fs::read(sdl_path(&root).unwrap()).unwrap(), b"custom");
            assert_eq!(
                fs::read(storage::profile(&root, false).unwrap()).unwrap(),
                include_bytes!("../../../../profiles/Base.json")
            );
            assert_eq!(fs::read(root.join("user.txt")).unwrap(), b"keep");
            assert!(!root.join(SNAPSHOT).exists());
            validate_profile(&root).unwrap();
            fs::remove_dir_all(parent).unwrap();
        }
    }

    #[test]
    fn rolls_back_partial_copy_and_failed_restart() {
        for partial in [true, false] {
            let (parent, service) = fixture(true);
            let original = parent.join(APP_DIR);
            let root = parent.join(APP_DIR);
            let run = |op| update(op, &parent, Some(&service));
            run("upgrade-prepare").unwrap();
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

    #[test]
    fn refuses_changed_data_and_restores_the_original_library() {
        let (parent, service) = fixture(true);
        let root = parent.join(APP_DIR);
        let run = |op| update(op, &parent, Some(&service));
        run("upgrade-prepare").unwrap();
        fs::write(root.join(AGENT_EXE), b"new").unwrap();
        fs::write(root.join(CUSTOM), b"modified").unwrap();
        assert!(run("upgrade-activate").is_err());
        assert!(!service.active.get());
        run("upgrade-rollback").unwrap();
        assert_eq!(fs::read(sdl_path(&root).unwrap()).unwrap(), b"custom");
        fs::remove_dir_all(parent).unwrap();
    }

    #[test]
    fn reinstall_preserves_disabled_service_and_recovers_missing_files() {
        let (parent, mut service) = fixture(false);
        service.mode = SERVICE_DISABLED;
        let root = parent.join(APP_DIR);
        fs::remove_file(root.join("Fonts/OFL.txt")).unwrap();
        fs::create_dir(root.join(SNAPSHOT)).unwrap();
        update("upgrade-prepare", &parent, Some(&service)).unwrap();
        fs::write(root.join("Fonts/OFL.txt"), b"license").unwrap();
        fs::write(root.join(AGENT_EXE), b"new").unwrap();
        update("upgrade-activate", &parent, Some(&service)).unwrap();
        validate_profile(&root).unwrap();
        assert!(!service.active.get());
        assert_eq!(service.mode, SERVICE_DISABLED);
        assert!(fs::read_dir(&root).unwrap().flatten().any(|e| e
            .file_name()
            .to_string_lossy()
            .starts_with("UpgradeBackup-")));
        fs::remove_dir_all(parent).unwrap();
    }

    #[test]
    fn retained_profile_survives_reinstall_without_service() {
        let (parent, _) = fixture(false);
        let root = parent.join(APP_DIR);
        let profile = storage::profile(&root, false).unwrap();
        let mut bytes = fs::read(&profile).unwrap();
        bytes.push(b' ');
        fs::write(&profile, &bytes).unwrap();
        update("upgrade-prepare-new", &parent, None).unwrap();
        update("upgrade-activate-new", &parent, None).unwrap();
        validate_prepared(&root).unwrap();
        assert_eq!(fs::read(profile).unwrap(), bytes);
        fs::remove_dir_all(parent).unwrap();
    }

    #[test]
    fn invalid_profile_is_saved_and_missing_profile_is_recreated() {
        let (parent, _) = fixture(false);
        let root = parent.join(APP_DIR);
        let file = storage::profile(&root, false).unwrap();
        fs::write(&file, b"broken").unwrap();
        repair_data(&root).unwrap();
        assert!(fs::read_dir(file.parent().unwrap())
            .unwrap()
            .flatten()
            .any(|e| fs::read(e.path()).is_ok_and(|v| v == b"broken")));
        fs::remove_file(file).unwrap();
        repair_data(&root).unwrap();
        validate_profile(&root).unwrap();
        fs::remove_dir_all(parent).unwrap();
    }

    #[test]
    fn service_outside_the_installation_is_rejected() {
        let (parent, service) = fixture(true);
        service
            .command
            .replace(command_for(&parent.join("Other"), ARGS));
        assert!(update("upgrade-prepare", &parent, Some(&service)).is_err());
        assert!(service.active.get());
        fs::remove_dir_all(parent).unwrap();
    }
}
