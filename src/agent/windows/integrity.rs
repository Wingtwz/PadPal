use std::{io, mem::size_of, ptr, thread, time::Duration};
use windows_sys::Win32::{
    Foundation::{CloseHandle, HANDLE},
    Security::{
        GetSidSubAuthority, GetSidSubAuthorityCount, GetTokenInformation, TokenIntegrityLevel,
        TokenUIAccess, TOKEN_MANDATORY_LABEL, TOKEN_QUERY,
    },
    System::Threading::{
        GetCurrentProcess, OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION,
    },
    UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId},
};

struct Handle(HANDLE);

impl Drop for Handle {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.0) };
    }
}

fn token(process: HANDLE) -> io::Result<Handle> {
    let mut handle = ptr::null_mut();
    if unsafe { OpenProcessToken(process, TOKEN_QUERY, &mut handle) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(Handle(handle))
}

fn integrity(token: &Handle) -> io::Result<u32> {
    let mut length = 0;
    unsafe {
        GetTokenInformation(
            token.0,
            TokenIntegrityLevel,
            ptr::null_mut(),
            0,
            &mut length,
        )
    };
    if length < size_of::<TOKEN_MANDATORY_LABEL>() as u32 {
        return Err(io::Error::last_os_error());
    }
    let mut buffer = vec![0usize; (length as usize).div_ceil(size_of::<usize>())];
    if unsafe {
        GetTokenInformation(
            token.0,
            TokenIntegrityLevel,
            buffer.as_mut_ptr().cast(),
            length,
            &mut length,
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    // The label's SID is part of the Windows buffer and is used before the buffer is dropped.
    unsafe {
        let label = &*buffer.as_ptr().cast::<TOKEN_MANDATORY_LABEL>();
        let count = *GetSidSubAuthorityCount(label.Label.Sid);
        if count == 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Empty integrity SID",
            ));
        }
        Ok(*GetSidSubAuthority(label.Label.Sid, u32::from(count - 1)))
    }
}

fn ui_access(token: &Handle) -> io::Result<bool> {
    let mut value = 0u32;
    let mut length = 0;
    if unsafe {
        GetTokenInformation(
            token.0,
            TokenUIAccess,
            (&mut value as *mut u32).cast(),
            size_of::<u32>() as u32,
            &mut length,
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(value != 0)
}

fn level(value: u32) -> &'static str {
    match value {
        0..=0xfff => "Untrusted",
        0x1000..=0x1fff => "Low",
        0x2000 => "Medium",
        0x2001..=0x2fff => "Medium+",
        0x3000..=0x3fff => "High",
        0x4000..=0x4fff => "System",
        _ => "Protected or higher",
    }
}

pub(super) fn foreground_pid() -> u32 {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(GetForegroundWindow(), &mut pid) };
    pid
}

pub(super) fn process_integrity(pid: u32) -> io::Result<u32> {
    let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if process.is_null() {
        return Err(io::Error::last_os_error());
    }
    let process = Handle(process);
    token(process.0).and_then(|token| integrity(&token))
}

pub(super) fn require_elevation() -> Result<(), String> {
    let level = token(unsafe { GetCurrentProcess() })
        .and_then(|token| integrity(&token))
        .map_err(|error| error.to_string())?;
    if level >= 0x3000 {
        Ok(())
    } else {
        Err("Desktop Controller requires administrator privileges. Open it with Run as administrator.".into())
    }
}

pub fn diagnose_foreground() -> Result<(), String> {
    let agent = token(unsafe { GetCurrentProcess() }).map_err(|e| format!("Agent token: {e}"))?;
    let own = integrity(&agent).map_err(|e| format!("Agent integrity: {e}"))?;
    let access = ui_access(&agent).map_err(|e| format!("Agent UIAccess: {e}"))?;
    println!("Agent: {} ({own:#x}); UIAccess: {access}", level(own));
    println!("Switch to the target window now. Reading the foreground in three seconds.");
    thread::sleep(Duration::from_secs(3));
    let mut pid = 0;
    if unsafe { GetWindowThreadProcessId(GetForegroundWindow(), &mut pid) } == 0 || pid == 0 {
        return Err("No foreground window is accessible from this desktop.".into());
    }
    let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if process.is_null() {
        return Err(format!(
            "Foreground PID {pid}: {}",
            io::Error::last_os_error()
        ));
    }
    let process = Handle(process);
    let target = token(process.0)
        .and_then(|token| integrity(&token))
        .map_err(|e| format!("Foreground PID {pid} integrity unavailable: {e}"))?;
    println!("Foreground PID {pid}: {} ({target:#x})", level(target));
    if own < target && !access {
        println!("The target has higher integrity; UIPI blocks SendInput from this agent.");
    } else {
        println!("This diagnostic compared tokens only. It sent no input.");
    }
    Ok(())
}
