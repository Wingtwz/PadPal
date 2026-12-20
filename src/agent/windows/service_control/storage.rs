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
// new file is in place and preserve the original bytes without parsing them.
pub(super) fn repair_profile(root: &Path) -> io::Result<()> {
    use std::io::Write;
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
    if exists(&path)? {
        regular(&path, false)?;
        let backup = profiles.join(format!("Default-{}.json", nonce()?));
        check(unsafe {
            windows_sys::Win32::Storage::FileSystem::MoveFileW(
                wide(&path).as_ptr(),
                wide(&backup).as_ptr(),
            )
        })?;
    }
    fs::File::create_new(&path)?.write_all(include_bytes!("../../../../profiles/Base.json"))?;
    profile(root, false).map(|_| ())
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
        fs::write(&old, b"preserve").unwrap();
        fs::write(base.join("other.txt"), b"keep").unwrap();
        assert!(profile(&root, false).is_err());
        assert!(startup_profile(&root).unwrap().0.is_none());
        repair_profile(&root).unwrap();
        assert_eq!(startup_profile(&root).unwrap().0, Some(old));
        assert_eq!(fs::read(base.join("other.txt")).unwrap(), b"keep");
        assert!(fs::read_dir(profiles)
            .unwrap()
            .flatten()
            .any(|entry| fs::read(entry.path()).unwrap() == b"preserve"));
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
