//! Read service configuration without depending on installation or upgrade code.
use super::SERVICE_NAME;
use std::{
    io,
    mem::size_of,
    ptr::{null, null_mut},
};
use windows_sys::Win32::System::Services::*;

pub struct ScHandle(SC_HANDLE);

impl ScHandle {
    /// # Safety
    /// The caller must transfer sole ownership of a valid service handle.
    pub unsafe fn from_raw(handle: SC_HANDLE) -> Self {
        Self(handle)
    }

    pub fn as_raw(&self) -> SC_HANDLE {
        self.0
    }
}

impl Drop for ScHandle {
    fn drop(&mut self) {
        unsafe { CloseServiceHandle(self.0) };
    }
}

pub fn manager(access: u32) -> io::Result<ScHandle> {
    let manager = unsafe { OpenSCManagerW(null(), null(), access) };
    if manager.is_null() {
        Err(io::Error::last_os_error())
    } else {
        Ok(ScHandle(manager))
    }
}

pub fn open_service(manager: &ScHandle, access: u32) -> io::Result<ScHandle> {
    let service = unsafe { OpenServiceW(manager.0, SERVICE_NAME, access) };
    if service.is_null() {
        Err(io::Error::last_os_error())
    } else {
        Ok(ScHandle(service))
    }
}

pub fn automatic() -> bool {
    manager(SC_MANAGER_CONNECT)
        .and_then(|m| open_service(&m, SERVICE_QUERY_CONFIG))
        .and_then(|s| installed_config(&s))
        .is_ok_and(|(_, mode)| mode == SERVICE_AUTO_START)
}

pub fn installed_config(service: &ScHandle) -> io::Result<(String, u32)> {
    let mut needed = 0;
    unsafe { QueryServiceConfigW(service.0, null_mut(), 0, &mut needed) };
    if (needed as usize) < size_of::<QUERY_SERVICE_CONFIGW>() {
        return Err(io::Error::last_os_error());
    }
    let mut buffer = vec![0usize; (needed as usize).div_ceil(size_of::<usize>())];
    let config = buffer.as_mut_ptr().cast::<QUERY_SERVICE_CONFIGW>();
    if unsafe { QueryServiceConfigW(service.0, config, needed, &mut needed) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let command = unsafe { (*config).lpBinaryPathName };
    if command.is_null() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Missing service command",
        ));
    }
    let mut len = 0;
    while unsafe { *command.add(len) } != 0 {
        len += 1;
    }
    Ok((
        String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(command, len) }),
        unsafe { (*config).dwStartType },
    ))
}
