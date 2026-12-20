//! Bind writes to a live process, never to an executable name supplied by IPC.
use super::session_user::start_editor;
use padpal_shared::windows::session::SessionUser;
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
    pub fn installed(image: Option<&Path>) -> Self {
        Self {
            image: image.map(Path::to_owned),
            child: None,
        }
    }

    // Keep the updater separate from the editor authorized to write profiles.
    pub(super) fn check_updates(image: &Path, session: u32, owner: &str) -> io::Result<()> {
        let user = SessionUser::query(session)?;
        if user.sid()? != owner {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        start_editor(&user, image, true)?;
        Ok(())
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
        let image = self.image.as_deref().ok_or(io::ErrorKind::NotFound)?;
        let user = SessionUser::query(session)?;
        if user.sid()? != owner {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        if let Some(pid) = self.live_pid() {
            show_existing(pid);
            return Ok(pid);
        }
        self.child = Some(start_editor(&user, image, false)?);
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

fn show_existing(pid: u32) {
    use windows_sys::Win32::{
        Foundation::{HWND, LPARAM},
        UI::WindowsAndMessaging::{
            EnumWindows, GetWindowThreadProcessId, IsIconic, IsWindowVisible, SetForegroundWindow,
            ShowWindowAsync, SW_RESTORE,
        },
    };
    unsafe extern "system" fn visit(window: HWND, expected: LPARAM) -> i32 {
        let mut actual = 0;
        GetWindowThreadProcessId(window, &mut actual);
        if actual != expected as u32 || IsWindowVisible(window) == 0 {
            return 1;
        }
        if IsIconic(window) != 0 {
            ShowWindowAsync(window, SW_RESTORE);
        }
        SetForegroundWindow(window);
        0
    }
    unsafe {
        EnumWindows(Some(visit), pid as LPARAM);
    }
}
