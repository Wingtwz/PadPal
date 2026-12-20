//! Machine-wide data is writable only by administrators and SYSTEM.
//! A development service keeps its own private directory and never shares live data.
use super::*;

pub(super) const CUSTOM: &str = "SDL/Custom/SDL3.dll";
pub(super) const PROFILE: &str = "Profiles/Default.json";

pub(super) fn installed(root: &Path) -> bool {
    root.file_name() == Some(OsStr::new(APP_DIR))
}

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
        return Ok(dir.join(APP_DIR));
    }
    #[cfg(not(test))]
    Ok(known_folder(&windows_sys::Win32::UI::Shell::FOLDERID_ProgramData)?.join(APP_DIR))
}

// ProgramData allows users to create directories. Reject a pre-existing directory
// unless its owner and protected DACL match the ones we create.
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
    let acl = directory_acl(None);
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

pub(super) fn profile(root: &Path, create: bool) -> io::Result<PathBuf> {
    if !installed(root) {
        return Ok(root.join("Profile.json"));
    }
    let base = program_data(root)?;
    for directory in [&base, &base.join("Profiles")] {
        if create && !exists(directory)? {
            protected(directory)?;
        }
        regular(directory, true)?;
        check_acl(directory)?;
    }
    let path = base.join(PROFILE);
    if exists(&path)? {
        regular(&path, false)?;
    }
    Ok(path)
}

pub(super) fn custom_dir(root: &Path, create: bool) -> io::Result<PathBuf> {
    regular(root, true)?;
    if !installed(root) {
        return Ok(root.to_owned());
    }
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
    if !installed(root) {
        return clean_installation(root, keep);
    }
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
        check_acl(&base)?;
        let profiles = base.join("Profiles");
        if exists(&profiles)? {
            let profile = profile(root, false)?;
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
