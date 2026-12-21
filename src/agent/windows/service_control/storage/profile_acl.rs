//! Profile data can be readable by users, but only administrators and SYSTEM
//! may control the directory tree or write mappings used on secure desktops.
use super::*;
use std::os::windows::{fs::OpenOptionsExt, io::AsRawHandle};
use windows_sys::Win32::Security::{
    Authorization::{GetSecurityInfo, SE_FILE_OBJECT},
    GetAce, GetSecurityDescriptorControl, IsWellKnownSid, SetKernelObjectSecurity,
    WinBuiltinAdministratorsSid, WinLocalSystemSid, ACCESS_ALLOWED_ACE, ACL,
    DACL_SECURITY_INFORMATION, OWNER_SECURITY_INFORMATION, SE_DACL_PROTECTED,
};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_GENERIC_EXECUTE,
    FILE_GENERIC_READ, FILE_SHARE_READ, FILE_SHARE_WRITE, READ_CONTROL, WRITE_DAC,
};

fn trusted(sid: *mut std::ffi::c_void) -> bool {
    if sid.is_null() {
        return false;
    }
    unsafe {
        #[cfg(test)]
        {
            use windows_sys::Win32::Security::Authorization::ConvertSidToStringSidW;
            let mut text = null_mut();
            if ConvertSidToStringSidW(sid, &mut text) != 0 {
                let value = from_wide(text);
                LocalFree(text.cast());
                if SessionUser::current_sid().is_ok_and(|s| value == OsStr::new(&s)) {
                    return true;
                }
            }
        }
        IsWellKnownSid(sid, WinBuiltinAdministratorsSid) != 0
            || IsWellKnownSid(sid, WinLocalSystemSid) != 0
    }
}

fn open(path: &Path, directory: bool, repair: bool) -> io::Result<fs::File> {
    let file = fs::File::options()
        .access_mode(READ_CONTROL | if repair { WRITE_DAC } else { 0 })
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS)
        .open(path)?;
    let meta = file.metadata()?;
    if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 || meta.is_dir() != directory {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(file)
}

pub(super) fn inspect(file: &fs::File, directory: bool, owner_only: bool) -> io::Result<()> {
    let mut descriptor = null_mut();
    let mut owner = null_mut();
    let mut acl: *mut ACL = null_mut();
    // The owner SID and ACL point into descriptor, which stays alive until after the walk.
    unsafe {
        let status = GetSecurityInfo(
            file.as_raw_handle(),
            SE_FILE_OBJECT,
            OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION,
            &mut owner,
            null_mut(),
            &mut acl,
            null_mut(),
            &mut descriptor,
        );
        if status != 0 {
            return Err(io::Error::from_raw_os_error(status as i32));
        }
        let result = (|| {
            if !trusted(owner) {
                return Err(io::ErrorKind::PermissionDenied.into());
            }
            if owner_only {
                return Ok(());
            }
            let mut control = 0;
            let mut revision = 0;
            check(GetSecurityDescriptorControl(
                descriptor,
                &mut control,
                &mut revision,
            ))?;
            if acl.is_null() || (directory && control & SE_DACL_PROTECTED == 0) {
                return Err(io::ErrorKind::PermissionDenied.into());
            }
            use windows_sys::Win32::Foundation::{GENERIC_EXECUTE, GENERIC_READ};
            let read = FILE_GENERIC_READ | FILE_GENERIC_EXECUTE | GENERIC_READ | GENERIC_EXECUTE;
            for i in 0..(*acl).AceCount {
                let mut raw = null_mut();
                check(GetAce(acl, i.into(), &mut raw))?;
                let ace = raw.cast::<ACCESS_ALLOWED_ACE>();
                // A deny cannot grant write access. Fail closed on unfamiliar ACEs.
                const ALLOW: u8 = 0;
                const DENY: u8 = 1;
                match (*ace).Header.AceType {
                    DENY => continue,
                    ALLOW
                        if (*ace).Mask & !read == 0
                            || trusted(std::ptr::addr_of_mut!((*ace).SidStart).cast()) => {}
                    _ => return Err(io::ErrorKind::PermissionDenied.into()),
                }
            }
            Ok(())
        })();
        LocalFree(descriptor);
        result
    }
}

pub(super) fn check_path(path: &Path, directory: bool) -> io::Result<()> {
    inspect(&open(path, directory, false)?, directory, false)
}

pub(super) fn permissions() -> io::Result<String> {
    Ok(storage_acl()? + "(A;OICI;FR;;;BU)")
}

// Repair only the directory identified by this handle. Never propagate a DACL
// through an untrusted tree, take ownership, or follow a reparse point.
pub(super) fn repair_directory(path: &Path) -> io::Result<fs::File> {
    let file = open(path, true, true)?;
    inspect(&file, true, true)?;
    let mut descriptor = null_mut();
    unsafe {
        check(ConvertStringSecurityDescriptorToSecurityDescriptorW(
            wide(permissions()?).as_ptr(),
            1,
            &mut descriptor,
            null_mut(),
        ))?;
        let result = check(SetKernelObjectSecurity(
            file.as_raw_handle(),
            DACL_SECURITY_INFORMATION,
            descriptor,
        ));
        LocalFree(descriptor);
        result?;
    }
    inspect(&file, true, false)?;
    Ok(file)
}
