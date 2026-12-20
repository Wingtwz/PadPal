use std::ptr::null;
use windows_sys::Win32::{
    Foundation::{CloseHandle, HANDLE, WAIT_ABANDONED, WAIT_OBJECT_0},
    System::Threading::{CreateEventW, CreateMutexW, ReleaseMutex, WaitForSingleObject},
};
pub(super) struct KernelHandle(pub(super) HANDLE);

impl KernelHandle {
    fn checked(handle: HANDLE, action: &str) -> Result<Self, String> {
        if handle.is_null() {
            return Err(format!("{action}: {}", std::io::Error::last_os_error()));
        }
        Ok(Self(handle))
    }

    pub(super) fn event(name: *const u16, manual: bool) -> Result<Self, String> {
        Self::checked(
            unsafe { CreateEventW(null(), i32::from(manual), 0, name) },
            "CreateEventW",
        )
    }

    pub(super) fn mutex(name: *const u16) -> Result<Self, String> {
        Self::checked(unsafe { CreateMutexW(null(), 0, name) }, "CreateMutexW")
    }

    pub(super) fn try_acquire(&self) -> bool {
        matches!(
            unsafe { WaitForSingleObject(self.0, 0) },
            WAIT_OBJECT_0 | WAIT_ABANDONED
        )
    }

    pub(super) fn is_available(&self) -> bool {
        if !self.try_acquire() {
            return false;
        }
        unsafe { ReleaseMutex(self.0) };
        true
    }
}

impl Drop for KernelHandle {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.0) };
    }
}
