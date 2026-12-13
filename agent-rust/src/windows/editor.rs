//! Bind writes to a live process, never to an executable name supplied by IPC.
use super::session_user::SessionUser;
use std::{
    fs::File,
    io,
    os::windows::io::{AsRawHandle, OwnedHandle},
    path::{Path, PathBuf},
};
use windows_sys::Win32::{
    Foundation::WAIT_TIMEOUT,
    System::{
        Pipes::GetNamedPipeClientProcessId,
        Threading::{GetProcessId, WaitForSingleObject},
    },
};

#[derive(Default)]
pub(super) struct Editor {
    image: Option<PathBuf>,
    child: Option<OwnedHandle>,
}

impl Editor {
    pub fn installed(profile: &Path) -> Self {
        let path = profile
            .with_file_name("Editor")
            .join("DesktopController.exe");
        Self {
            image: path.is_file().then_some(path),
            child: None,
        }
    }

    pub fn available(&self) -> bool {
        self.image.is_some()
    }

    fn live_pid(&self) -> Option<u32> {
        let process = self.child.as_ref()?.as_raw_handle();
        if unsafe { WaitForSingleObject(process, 0) } != WAIT_TIMEOUT {
            return None;
        }
        let pid = unsafe { GetProcessId(process) };
        (pid != 0).then_some(pid)
    }

    pub fn open(&mut self, session: u32, owner: &str) -> io::Result<u32> {
        if let Some(pid) = self.live_pid() {
            return Ok(pid);
        }
        let image = self.image.as_deref().ok_or(io::ErrorKind::NotFound)?;
        let user = SessionUser::query(session)?;
        if user.sid()? != owner {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        self.child = Some(user.start_editor(image)?);
        self.live_pid().ok_or(io::ErrorKind::BrokenPipe.into())
    }

    pub fn owns(&self, pipe: &File) -> bool {
        let mut pid = 0;
        unsafe {
            GetNamedPipeClientProcessId(pipe.as_raw_handle(), &mut pid) != 0
                && self.live_pid() == Some(pid)
        }
    }

    #[cfg(feature = "ipc-probe")]
    pub fn test_client(pid: u32) -> io::Result<Self> {
        use std::os::windows::io::FromRawHandle;
        use windows_sys::Win32::System::Threading::{
            OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, SYNCHRONIZATION_SYNCHRONIZE,
        };
        let raw = unsafe {
            OpenProcess(
                PROCESS_QUERY_LIMITED_INFORMATION | SYNCHRONIZATION_SYNCHRONIZE,
                0,
                pid,
            )
        };
        if raw.is_null() {
            return Err(io::Error::last_os_error());
        }
        Ok(Self {
            image: None,
            child: Some(unsafe { OwnedHandle::from_raw_handle(raw) }),
        })
    }
}
