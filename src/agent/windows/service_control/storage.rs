//! Machine-wide data is writable only by administrators and SYSTEM.
use super::*;
mod profile_acl;

pub(super) const CUSTOM: &str = "SDL/Custom/SDL3.dll";
pub(super) const PROFILE: &str = "Profiles/Default.json";

pub(super) fn regular(path: &Path, directory: bool) -> io::Result<()> {
    let meta = fs::symlink_metadata(path)?;
    if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
        || if directory {
            !meta.is_dir()
        } else {
            !meta.is_file()
        }
    {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(())
}

pub(super) fn exists(path: &Path) -> io::Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 => {
            Err(io::ErrorKind::InvalidData.into())
        }
        Ok(_) => Ok(true),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
    }
}

fn program_data(_root: &Path) -> io::Result<PathBuf> {
    #[cfg(test)]
    {
        let dir = _root.parent().unwrap().join("ProgramData");
        fs::create_dir_all(&dir)?;
        Ok(dir.join(APP_DIR))
    }
    #[cfg(not(test))]
    Ok(known_folder(&windows_sys::Win32::UI::Shell::FOLDERID_ProgramData)?.join(APP_DIR))
}

// Keep the exact installer ACL for custom executable code.
fn check_acl(path: &Path) -> io::Result<()> {
    use windows_sys::Win32::Security::{
        Authorization::{
            ConvertSecurityDescriptorToStringSecurityDescriptorW, GetNamedSecurityInfoW,
            SE_FILE_OBJECT,
        },
        DACL_SECURITY_INFORMATION, OWNER_SECURITY_INFORMATION,
    };
    let flags = OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION;
    let mut descriptor = null_mut();
    let mut text = null_mut();
    unsafe {
        let status = GetNamedSecurityInfoW(
            wide(path).as_ptr(),
            SE_FILE_OBJECT,
            flags,
            null_mut(),
            null_mut(),
            null_mut(),
            null_mut(),
            &mut descriptor,
        );
        if status != 0 {
            return Err(io::Error::from_raw_os_error(status as i32));
        }
        let result = check(ConvertSecurityDescriptorToStringSecurityDescriptorW(
            descriptor,
            1,
            flags,
            &mut text,
            null_mut(),
        ));
        LocalFree(descriptor);
        result?;
        let acl = from_wide(text);
        LocalFree(text.cast());
        if acl != OsStr::new(&storage_acl()?) {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
    }
    Ok(())
}

fn storage_acl() -> io::Result<String> {
    let acl = String::from("O:BAD:P(A;OICI;FA;;;BA)(A;OICI;FA;;;SY)");
    // Non-elevated tests use the same protected ACL with the test account as owner.
    #[cfg(test)]
    let acl = {
        let sid = SessionUser::current_sid()?;
        acl.replacen("O:BA", &format!("O:{sid}"), 1) + &format!("(A;OICI;FA;;;{sid})")
    };
    Ok(acl)
}
pub(super) fn protected(path: &Path) -> io::Result<()> {
    create_with_acl(path, &storage_acl()?)
}

// Explicit elevated repair only. Keep both directory handles open until the
// validated replacement is in place. Never write through the old file's ACL.
pub(super) fn repair_profile(root: &Path) -> io::Result<()> {
    use crate::profile::{import, read_profile};
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Storage::FileSystem::{FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ};
    if profile(root, false).is_ok_and(|p| crate::profile::Profile::load(&p).is_ok()) {
        return Ok(());
    }
    let base = program_data(root)?;
    let profiles = base.join("Profiles");
    let mut guards = Vec::new();
    for dir in [&base, &profiles] {
        if !exists(dir)? {
            create_with_acl(dir, &profile_acl::permissions()?)?;
        }
        guards.push(profile_acl::repair_directory(dir)?);
    }
    let path = base.join(PROFILE);
    let mut source = import::BASE.to_owned();
    if exists(&path)? {
        regular(&path, false)?;
        let file = fs::File::options()
            .read(true)
            .share_mode(FILE_SHARE_READ)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
            .open(&path)?;
        if file.metadata()?.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let bytes = read_profile(file)?;
        if let Ok((recovered, _)) = import::merge(import::BASE, &bytes) {
            source = recovered.to_string();
        }
    }
    replace_profile(&path, &source)
}

// Setup also uses this after checking the existing directory permissions.
pub(super) fn replace_profile(path: &Path, source: &str) -> io::Result<()> {
    use std::io::Write;
    let temp = path.with_file_name(format!("{}.tmp", nonce()?));
    let mut file = fs::File::create_new(&temp)?;
    let result = (|| {
        file.write_all(source.as_bytes())?;
        file.sync_all()?;
        drop(file);
        profile_acl::check_path(&temp, false)?;
        crate::profile::Profile::load(&temp).map_err(io::Error::other)?;
        fs::rename(&temp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(temp);
    }
    result
}

pub(super) fn profile(root: &Path, create: bool) -> io::Result<PathBuf> {
    let base = program_data(root)?;
    for directory in [&base, &base.join("Profiles")] {
        if create && !exists(directory)? {
            create_with_acl(directory, &profile_acl::permissions()?)?;
        }
        regular(directory, true)?;
        profile_acl::check_path(directory, true)?;
    }
    let path = base.join(PROFILE);
    if exists(&path)? {
        profile_acl::check_path(&path, false)?;
    }
    Ok(path)
}

pub(super) fn custom_dir(root: &Path, create: bool) -> io::Result<PathBuf> {
    regular(root, true)?;
    let sdl = root.join("SDL");
    regular(&sdl, true)?;
    let dir = sdl.join("Custom");
    if create && !exists(&dir)? {
        protected(&dir)?;
    }
    if exists(&dir)? {
        regular(&dir, true)?;
        check_acl(&dir)?;
        for name in ["SDL3.dll", "SDL3.previous", "SDL3.pending"] {
            let path = dir.join(name);
            if exists(&path)? {
                regular(&path, false)?;
                profile_acl::check_path(&path, false)?;
            }
        }
    }
    Ok(dir)
}

// Only an explicit elevated SDL change may discard an unsafe copy. Never
// propagate permissions into the old tree or reuse its files for rollback.
fn discard_custom(root: &Path) -> io::Result<()> {
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_LIST_DIRECTORY,
        FILE_SHARE_READ, READ_CONTROL,
    };
    regular(root, true)?;
    regular(&root.join("SDL"), true)?;
    let dir = root.join("SDL/Custom");
    let guard = fs::File::options()
        .access_mode(READ_CONTROL | FILE_LIST_DIRECTORY)
        .share_mode(FILE_SHARE_READ)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS)
        .open(&dir)?;
    let meta = guard.metadata()?;
    if !meta.is_dir() || meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return Err(io::ErrorKind::InvalidData.into());
    }
    profile_acl::inspect(&guard, true, true)?;
    let mut files = Vec::new();
    for entry in fs::read_dir(&dir)? {
        let entry = entry?;
        if !matches!(
            entry.file_name().to_str(),
            Some("SDL3.dll" | "SDL3.previous" | "SDL3.pending")
        ) {
            return Err(io::ErrorKind::DirectoryNotEmpty.into());
        }
        regular(&entry.path(), false)?;
        files.push(entry.path());
    }
    for file in files {
        fs::remove_file(file)?;
    }
    drop(guard);
    fs::remove_dir(dir)
}

// The service is stopped and the bundled fallback has already been verified.
pub(super) fn replace_unsafe_custom(
    root: &Path,
    staging: Option<&Path>,
    start: impl FnOnce() -> io::Result<()>,
    stop: impl FnOnce() -> io::Result<()>,
) -> io::Result<()> {
    discard_custom(root)?;
    let dir = root.join("SDL/Custom");
    if let Some(source) = staging {
        fs::rename(source, &dir)?;
    }
    if let Err(error) = custom_dir(root, false).and_then(|_| start()) {
        stop()?;
        if let Some(source) = staging {
            fs::rename(dir, source)?;
        }
        return Err(error);
    }
    Ok(())
}

pub(super) fn remove_empty(path: &Path) -> io::Result<()> {
    match fs::remove_dir(path) {
        Err(e)
            if matches!(
                e.kind(),
                io::ErrorKind::NotFound | io::ErrorKind::DirectoryNotEmpty
            ) =>
        {
            Ok(())
        }
        result => result,
    }
}

pub(super) fn uninstall(root: &Path, keep: bool) -> io::Result<()> {
    let dir = custom_dir(root, false)?;
    for name in ["SDL3.dll", "SDL3.previous", "SDL3.pending"] {
        let file = dir.join(name);
        if exists(&file)? {
            fs::remove_file(file)?;
        }
    }
    remove_empty(&dir)?;
    if !keep {
        let base = program_data(root)?;
        if !exists(&base)? {
            return Ok(());
        }
        regular(&base, true)?;
        if profile_acl::check_path(&base, true).is_err() {
            return Ok(());
        }
        let profiles = base.join("Profiles");
        if exists(&profiles)? {
            let Ok(profile) = profile(root, false) else {
                return Ok(());
            };
            if exists(&profile)? {
                fs::remove_file(&profile)?;
            }
            remove_empty(&profiles)?;
        }
        remove_empty(&base)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn elevated_sdl_change_discards_unsafe_files_and_recreates_protection() {
        let root = std::env::temp_dir().join(nonce().unwrap());
        fs::create_dir_all(root.join("SDL")).unwrap();
        let dir = root.join("SDL/Custom");
        create_with_acl(&dir, &(storage_acl().unwrap() + "(A;OICI;FA;;;BU)")).unwrap();
        for name in ["SDL3.dll", "SDL3.previous", "SDL3.pending"] {
            fs::write(dir.join(name), b"untrusted").unwrap();
        }
        assert_eq!(
            custom_dir(&root, true).unwrap_err().kind(),
            io::ErrorKind::PermissionDenied
        );
        fs::write(dir.join("keep.txt"), b"keep").unwrap();
        assert!(discard_custom(&root).is_err());
        assert_eq!(fs::read(root.join(CUSTOM)).unwrap(), b"untrusted");
        fs::remove_file(dir.join("keep.txt")).unwrap();
        let staging = root.join("SDL").join(nonce().unwrap());
        protected(&staging).unwrap();
        fs::write(staging.join("SDL3.dll"), b"selected").unwrap();
        replace_unsafe_custom(&root, Some(&staging), || Ok(()), || unreachable!()).unwrap();
        assert_eq!(fs::read(sdl_path(&root).unwrap()).unwrap(), b"selected");
        assert_eq!(fs::read_dir(dir).unwrap().count(), 1);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn restore_and_failed_restart_leave_only_the_bundled_sdl_active() {
        for restore in [true, false] {
            let root = std::env::temp_dir().join(nonce().unwrap());
            fs::create_dir_all(root.join("SDL/Custom")).unwrap();
            fs::write(root.join(CUSTOM), b"untrusted").unwrap();
            let staging = root.join("SDL").join(nonce().unwrap());
            if !restore {
                protected(&staging).unwrap();
                fs::write(staging.join("SDL3.dll"), b"new").unwrap();
            }
            let mut stopped = false;
            let result = replace_unsafe_custom(
                &root,
                (!restore).then_some(staging.as_path()),
                || {
                    if restore {
                        assert_eq!(sdl_path(&root)?, bundled(&root));
                        Ok(())
                    } else {
                        assert_eq!(fs::read(sdl_path(&root)?)?, b"new");
                        Err(io::Error::other("restart failed"))
                    }
                },
                || {
                    stopped = true;
                    Ok(())
                },
            );
            assert_eq!(result.is_ok(), restore);
            assert_eq!(stopped, !restore);
            assert!(!root.join("SDL/Custom").exists());
            assert_eq!(sdl_path(&root).unwrap(), bundled(&root));
            fs::remove_dir_all(root).unwrap();
        }
    }

    #[test]
    fn untrusted_custom_dll_cannot_fall_back_to_an_unverified_binary() {
        let temp = std::env::temp_dir().join(nonce().unwrap());
        let root = temp.join(APP_DIR);
        fs::create_dir_all(root.join("SDL/Custom")).unwrap();
        fs::write(root.join(CUSTOM), b"invalid").unwrap();
        fs::write(bundled(&root), b"MZinvalid").unwrap();
        assert!(sdl_path(&root).is_err());
        fs::remove_dir_all(temp).unwrap();
    }

    #[test]
    fn read_permissions_and_reordered_grants_are_accepted() {
        let temp = std::env::temp_dir().join(nonce().unwrap());
        let root = temp.join(APP_DIR);
        let base = program_data(&root).unwrap();
        let acl = storage_acl().unwrap().replace(
            "(A;OICI;FA;;;BA)(A;OICI;FA;;;SY)",
            "(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)(A;OICI;FR;;;BU)",
        );
        create_with_acl(&base, &acl).unwrap();
        let path = profile(&root, true).unwrap();
        fs::write(&path, include_bytes!("../../../../profiles/Base.json")).unwrap();
        assert_eq!(startup_profile(&root).unwrap().0.as_ref(), Some(&path));
        fs::remove_dir_all(temp).unwrap();
    }

    #[test]
    fn unsafe_profile_uses_defaults_until_explicit_repair() {
        let temp = std::env::temp_dir().join(nonce().unwrap());
        let root = temp.join(APP_DIR);
        let base = program_data(&root).unwrap();
        let acl = storage_acl().unwrap() + "(A;OICI;FA;;;BU)";
        create_with_acl(&base, &acl).unwrap();
        let profiles = base.join("Profiles");
        create_with_acl(&profiles, &acl).unwrap();
        let old = base.join(PROFILE);
        let custom = crate::profile::import::BASE.replace("1600", "1875");
        fs::write(&old, custom).unwrap();
        fs::write(base.join("other.txt"), b"keep").unwrap();
        assert!(profile(&root, false).is_err());
        assert!(startup_profile(&root).unwrap().0.is_none());
        repair_profile(&root).unwrap();
        assert_eq!(startup_profile(&root).unwrap().0, Some(old.clone()));
        assert_eq!(
            crate::profile::Profile::load(&old)
                .unwrap()
                .cursor
                .unwrap()
                .speed,
            1875.
        );
        assert_eq!(fs::read(base.join("other.txt")).unwrap(), b"keep");
        assert_eq!(fs::read_dir(profiles).unwrap().count(), 1);
        fs::remove_dir_all(temp).unwrap();
    }

    #[test]
    fn failed_replacement_preserves_the_original_and_cleans_up() {
        use std::os::windows::fs::OpenOptionsExt;
        let temp = std::env::temp_dir().join(nonce().unwrap());
        let root = temp.join(APP_DIR);
        let path = profile(&root, true).unwrap();
        let input = br#"{"desktop":{"enabled":false,"toggleHoldMs":0}}"#;
        fs::write(&path, input).unwrap();
        let lock = fs::File::options()
            .read(true)
            .share_mode(1)
            .open(&path)
            .unwrap();
        assert!(repair_profile(&root).is_err());
        assert_eq!(fs::read(&path).unwrap(), input);
        assert_eq!(fs::read_dir(path.parent().unwrap()).unwrap().count(), 1);
        drop(lock);
        repair_profile(&root).unwrap();
        assert!(
            !crate::profile::Profile::load(&path)
                .unwrap()
                .desktop_on_start
        );
        assert_eq!(fs::read_dir(path.parent().unwrap()).unwrap().count(), 1);
        fs::remove_dir_all(temp).unwrap();
    }

    #[test]
    fn missing_and_malformed_profiles_are_read_only_until_repaired() {
        let temp = std::env::temp_dir().join(nonce().unwrap());
        let root = temp.join(APP_DIR);
        let path = profile(&root, true).unwrap();
        assert!(startup_profile(&root).unwrap().0.is_none());
        fs::write(&path, b"broken").unwrap();
        assert!(startup_profile(&root).unwrap().0.is_none());
        assert_eq!(fs::read(&path).unwrap(), b"broken");
        repair_profile(&root).unwrap();
        assert!(startup_profile(&root).unwrap().0.is_some());
        fs::remove_dir_all(temp).unwrap();
    }

    #[test]
    fn uninstall_can_retry_after_the_profile_directory_was_removed() {
        let temp = std::env::temp_dir().join(nonce().unwrap());
        let root = temp.join(APP_DIR);
        fs::create_dir_all(root.join("SDL")).unwrap();
        let file = profile(&root, true).unwrap();
        let unrelated = program_data(&root).unwrap().join("keep.txt");
        fs::write(&unrelated, b"keep").unwrap();
        fs::remove_dir(file.parent().unwrap()).unwrap();
        uninstall(&root, false).unwrap();
        uninstall(&root, false).unwrap();
        assert_eq!(fs::read(unrelated).unwrap(), b"keep");
        fs::remove_dir_all(temp).unwrap();
    }

    #[test]
    fn rejects_preexisting_unprotected_directories() {
        let temp = std::env::temp_dir().join(nonce().unwrap());
        let root = temp.join(APP_DIR);
        fs::create_dir_all(root.join("SDL/Custom")).unwrap();
        let base = program_data(&root).unwrap();
        fs::create_dir(&base).unwrap();
        assert_eq!(
            profile(&root, true).unwrap_err().kind(),
            io::ErrorKind::PermissionDenied
        );
        assert!(!base.join("Profiles").exists());
        assert_eq!(
            custom_dir(&root, true).unwrap_err().kind(),
            io::ErrorKind::PermissionDenied
        );
        fs::remove_dir_all(temp).unwrap();
    }
}
