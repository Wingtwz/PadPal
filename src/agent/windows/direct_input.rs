//! DirectInput's first caller determines the permissions of its session objects.
//! Keep a user instance alive across SDL_Init without changing SYSTEM's ACLs.
use super::{session_user, KernelHandle};
use padpal_shared::windows::session::SessionUser;
use std::{io, os::windows::io::AsRawHandle, ptr::null_mut, time::Instant};
use windows_sys::{
    core::GUID,
    Win32::{
        Foundation::WAIT_TIMEOUT,
        System::{
            Com::{CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED},
            RemoteDesktop::{ProcessIdToSessionId, WTSGetActiveConsoleSessionId},
            Threading::{
                GetCurrentProcessId, GetProcessId, OpenEventW, SetEvent, WaitForSingleObject,
                EVENT_MODIFY_STATE,
            },
        },
    },
};

fn event_name(pid: u32) -> Vec<u16> {
    format!(r"Local\PadPal.DirectInput.{pid}")
        .encode_utf16()
        .chain([0])
        .collect()
}

// Runs only in the short-lived user process. Process exit releases the COM
// instance even if the agent goes away before acknowledging startup.
pub(crate) fn prepare() -> Result<(), String> {
    let class = GUID::from_u128(0x25e609e4_b259_11cf_bfc7_444553540000);
    let interface = GUID::from_u128(0xbf798031_483a_4da2_aa99_5d64ed369700);
    let mut object = null_mut();
    unsafe {
        if CoInitializeEx(null_mut(), COINIT_MULTITHREADED as u32) < 0 {
            return Err("COM initialization failed".into());
        }
        let hr = CoCreateInstance(
            &class,
            null_mut(),
            CLSCTX_INPROC_SERVER,
            &interface,
            &mut object,
        );
        if hr < 0 || object.is_null() {
            return Err(format!("DirectInput initialization failed: {hr:#x}"));
        }
        let done = KernelHandle::event(event_name(GetCurrentProcessId()).as_ptr(), false)?;
        WaitForSingleObject(done.0, 10000);
    }
    Ok(())
}

pub(super) struct Ready {
    done: KernelHandle,
}

impl Drop for Ready {
    fn drop(&mut self) {
        unsafe {
            SetEvent(self.done.0);
        }
    }
}

pub(super) fn begin(owner: &str) -> io::Result<Ready> {
    let mut session = 0;
    if unsafe { ProcessIdToSessionId(GetCurrentProcessId(), &mut session) } == 0
        || session != unsafe { WTSGetActiveConsoleSessionId() }
    {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    let user = SessionUser::query(session)?;
    if user.sid()? != owner {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    let child = session_user::start_direct_input(&user)?;
    let process = child.as_raw_handle();
    let name = event_name(unsafe { GetProcessId(process) });
    let start = Instant::now();
    while start.elapsed().as_millis() < 2000 {
        let event = unsafe { OpenEventW(EVENT_MODIFY_STATE, 0, name.as_ptr()) };
        if !event.is_null() {
            return Ok(Ready {
                done: KernelHandle(event),
            });
        }
        if unsafe { WaitForSingleObject(process, 10) } != WAIT_TIMEOUT {
            return Err(io::Error::other(
                "DirectInput helper exited before initialization",
            ));
        }
    }
    Err(io::ErrorKind::TimedOut.into())
}
