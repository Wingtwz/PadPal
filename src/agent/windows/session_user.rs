use padpal_shared::windows::session::SessionUser;
use std::{
    io,
    os::windows::{
        ffi::OsStrExt,
        io::{AsHandle, AsRawHandle, FromRawHandle, OwnedHandle},
    },
    path::Path,
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, HANDLE},
    Security::{GetTokenInformation, TOKEN_QUERY},
    System::{
        Environment::{CreateEnvironmentBlock, DestroyEnvironmentBlock},
        Threading::{
            CreateProcessAsUserW, CREATE_UNICODE_ENVIRONMENT, PROCESS_INFORMATION, STARTUPINFOW,
        },
    },
};
pub(super) fn pipe_client_sid(pipe: HANDLE, session: u32) -> io::Result<String> {
    use windows_sys::Win32::{
        Security::{RevertToSelf, TokenSessionId},
        System::{
            Pipes::ImpersonateNamedPipeClient,
            Threading::{GetCurrentThread, OpenThreadToken},
        },
    };
    let mut token = null_mut();
    check(unsafe { ImpersonateNamedPipeClient(pipe) })?;
    // Only obtain a query handle under the identification token.
    let result = check(unsafe { OpenThreadToken(GetCurrentThread(), TOKEN_QUERY, 1, &mut token) });
    if unsafe { RevertToSelf() } == 0 {
        std::process::abort();
    }
    result?;
    let user = unsafe { OwnedHandle::from_raw_handle(token) };
    let mut id = 0u32;
    let mut size = 0;
    check(unsafe {
        GetTokenInformation(
            token,
            TokenSessionId,
            (&mut id as *mut u32).cast(),
            4,
            &mut size,
        )
    })?;
    if id != session {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    SessionUser::token_sid(user.as_handle())
}

// Start only fixed installed binaries with the console token. Do not
// inherit user-controlled CLR startup hooks or a caller's working directory.
pub(super) fn start_editor(
    user: &SessionUser,
    image: &Path,
    check_updates: bool,
) -> io::Result<OwnedHandle> {
    launch(
        user,
        image,
        if check_updates {
            "--check-updates"
        } else {
            "--resident-editor"
        },
        0,
    )
}

pub(super) fn start_direct_input(user: &SessionUser) -> io::Result<OwnedHandle> {
    use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;
    launch(
        user,
        &std::env::current_exe()?,
        "--prepare-directinput",
        CREATE_NO_WINDOW,
    )
}

fn launch(user: &SessionUser, image: &Path, argument: &str, flags: u32) -> io::Result<OwnedHandle> {
    let token = user.as_handle().as_raw_handle();
    let environment = editor_environment(token)?;
    let application: Vec<_> = image.as_os_str().encode_wide().chain([0]).collect();
    let directory: Vec<_> = image
        .parent()
        .unwrap()
        .as_os_str()
        .encode_wide()
        .chain([0])
        .collect();
    let mut command: Vec<_> = std::iter::once(34)
        .chain(image.as_os_str().encode_wide())
        .chain("\" ".encode_utf16())
        .chain(argument.encode_utf16())
        .chain([0])
        .collect();
    let mut desktop: Vec<_> = r"winsta0\Default".encode_utf16().chain([0]).collect();
    let start = STARTUPINFOW {
        cb: size_of::<STARTUPINFOW>() as u32,
        lpDesktop: desktop.as_mut_ptr(),
        ..Default::default()
    };
    let mut process = PROCESS_INFORMATION::default();
    let result = check(unsafe {
        CreateProcessAsUserW(
            token,
            application.as_ptr(),
            command.as_mut_ptr(),
            null(),
            null(),
            0,
            CREATE_UNICODE_ENVIRONMENT | flags,
            environment.as_ptr().cast(),
            directory.as_ptr(),
            &start,
            &mut process,
        )
    });
    result?;
    unsafe {
        CloseHandle(process.hThread);
        Ok(std::os::windows::io::OwnedHandle::from_raw_handle(
            process.hProcess,
        ))
    }
}
fn check(result: i32) -> io::Result<()> {
    if result == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

// Start with the system environment and replace only the account's data
// directories. In particular, never accept PATH, DOTNET_* or COR_* overrides.
fn editor_environment(user: HANDLE) -> io::Result<Vec<u16>> {
    let mut vars = std::collections::BTreeMap::new();
    for token in [null_mut(), user] {
        let mut block = null_mut();
        check(unsafe { CreateEnvironmentBlock(&mut block, token, 0) })?;
        let mut ptr = block.cast::<u16>();
        // CreateEnvironmentBlock returns NUL-separated UTF-16 strings,
        // followed by a second terminator.
        unsafe {
            while *ptr != 0 {
                let mut len = 0;
                while *ptr.add(len) != 0 {
                    len += 1;
                }
                let entry = std::slice::from_raw_parts(ptr, len);
                if let Some(eq) = entry.iter().position(|&ch| ch == 61) {
                    let key = String::from_utf16_lossy(&entry[..eq]).to_ascii_uppercase();
                    if !key.is_empty() && (token.is_null() || user_directory(&key)) {
                        vars.insert(key, entry.to_vec());
                    }
                }
                ptr = ptr.add(len + 1);
            }
            DestroyEnvironmentBlock(block);
        }
    }
    Ok(vars
        .into_values()
        .flat_map(|value| value.into_iter().chain([0]))
        .chain([0])
        .collect())
}

fn user_directory(key: &str) -> bool {
    matches!(
        key,
        "USERPROFILE" | "LOCALAPPDATA" | "APPDATA" | "TEMP" | "TMP" | "HOMEDRIVE" | "HOMEPATH"
    )
}

pub(super) fn console_dword(key: &str, name: &str) -> Option<u32> {
    use windows_sys::Win32::System::{Registry::*, RemoteDesktop::WTSGetActiveConsoleSessionId};
    let sid = unsafe { SessionUser::query(WTSGetActiveConsoleSessionId()) }
        .and_then(|u| u.sid())
        .or_else(|_| SessionUser::current_sid())
        .ok()?;
    let path: Vec<u16> = format!(r"{sid}\{key}").encode_utf16().chain([0]).collect();
    let name: Vec<u16> = name.encode_utf16().chain([0]).collect();
    let mut value = 0u32;
    let mut bytes = 4;
    let result = unsafe {
        RegGetValueW(
            HKEY_USERS,
            path.as_ptr(),
            name.as_ptr(),
            RRF_RT_REG_DWORD,
            null_mut(),
            (&mut value as *mut u32).cast(),
            &mut bytes,
        )
    };
    (result == 0 && bytes == 4).then_some(value)
}

#[cfg(test)]
mod tests {
    #[test]
    fn editor_imports_data_paths_only() {
        for name in ["LOCALAPPDATA", "USERPROFILE", "APPDATA", "TEMP", "TMP"] {
            assert!(super::user_directory(name));
        }
        for name in [
            "PATH",
            "DOTNET_STARTUP_HOOKS",
            "COR_ENABLE_PROFILING",
            "SYSTEMROOT",
        ] {
            assert!(!super::user_directory(name));
        }
    }
}
