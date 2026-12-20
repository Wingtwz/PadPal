//! Bind writes to a live process, never to an executable name supplied by IPC.
use super::session_user::start_editor;
use desktop_controller_shared::windows::session::SessionUser;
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
        let path = if path.is_file() {
            path
        } else {
            let Ok(installed) = super::service_control::installed_editor() else {
                return Self::default();
            };
            let recorded = std::fs::read_to_string(profile.with_file_name("ConfiguratorPath.txt"));
            if recorded.as_deref().map(Path::new).ok() != Some(installed.as_path()) {
                return Self::default();
            }
            installed
        };
        Self {
            image: path.is_file().then_some(path),
            child: None,
        }
    }

    // Keep the updater separate from the editor authorized to write profiles.
    pub(super) fn check_updates(profile: &Path, session: u32, owner: &str) -> io::Result<()> {
        let user = SessionUser::query(session)?;
        if user.sid()? != owner {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        let image = Self::installed(profile)
            .image
            .ok_or(io::ErrorKind::NotFound)?;
        start_editor(&user, &image, true)?;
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn portable_install_never_launches_the_recorded_user_writable_image() {
        let root = std::env::temp_dir().join(format!("dc-editor-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let profile = root.join("Profile.json");
        let portable = root.join("DesktopController.exe");
        fs::write(&portable, []).unwrap();
        fs::write(
            root.join("ConfiguratorPath.txt"),
            portable.to_str().unwrap(),
        )
        .unwrap();
        assert!(!Editor::installed(&profile).available());
        let protected = root.join("Editor").join("DesktopController.exe");
        fs::create_dir(root.join("Editor")).unwrap();
        fs::write(&protected, []).unwrap();
        assert_eq!(Editor::installed(&profile).image, Some(protected));
        fs::remove_dir_all(root).unwrap();
    }
}
