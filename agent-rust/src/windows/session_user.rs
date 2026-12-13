use std::{
    io,
    mem::size_of,
    os::windows::ffi::OsStrExt,
    path::Path,
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, LocalFree, HANDLE},
    Security::{
        Authorization::ConvertSidToStringSidW, GetTokenInformation, TokenStatistics, TokenUser,
        TOKEN_QUERY, TOKEN_STATISTICS, TOKEN_USER,
    },
    System::{
        Environment::{CreateEnvironmentBlock, DestroyEnvironmentBlock},
        RemoteDesktop::WTSQueryUserToken,
        Threading::{
            CreateProcessAsUserW, GetCurrentProcess, OpenProcessToken, CREATE_NO_WINDOW,
            CREATE_UNICODE_ENVIRONMENT, PROCESS_INFORMATION, STARTUPINFOW,
        },
    },
};

pub(crate) struct SessionUser(HANDLE);

impl Drop for SessionUser {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.0) };
    }
}

impl SessionUser {
    pub(super) fn pipe_client(pipe: HANDLE, session: u32) -> io::Result<Self> {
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
        let result =
            check(unsafe { OpenThreadToken(GetCurrentThread(), TOKEN_QUERY, 1, &mut token) });
        if unsafe { RevertToSelf() } == 0 {
            std::process::abort();
        }
        result?;
        let user = Self(token);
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
        Ok(user)
    }

    pub(crate) fn query(session: u32) -> io::Result<Self> {
        let mut token = null_mut();
        check(unsafe { WTSQueryUserToken(session, &mut token) })?;
        Ok(Self(token))
    }

    #[allow(dead_code)]
    pub(crate) fn sid(&self) -> io::Result<String> {
        self.token_sid()
    }

    pub(super) fn current_sid() -> io::Result<String> {
        let mut token = null_mut();
        check(unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) })?;
        Self(token).token_sid()
    }

    fn token_sid(&self) -> io::Result<String> {
        let mut size = 0;
        unsafe { GetTokenInformation(self.0, TokenUser, null_mut(), 0, &mut size) };
        let mut buffer = vec![0usize; (size as usize).div_ceil(size_of::<usize>())];
        check(unsafe {
            GetTokenInformation(
                self.0,
                TokenUser,
                buffer.as_mut_ptr().cast(),
                size,
                &mut size,
            )
        })?;
        let mut sid = null_mut();
        check(unsafe {
            ConvertSidToStringSidW((*buffer.as_ptr().cast::<TOKEN_USER>()).User.Sid, &mut sid)
        })?;
        let mut len = 0;
        unsafe {
            while *sid.add(len) != 0 {
                len += 1;
            }
            let value = String::from_utf16_lossy(std::slice::from_raw_parts(sid, len));
            LocalFree(sid.cast());
            Ok(value)
        }
    }

    #[allow(dead_code)]
    pub(crate) fn logon(&self) -> io::Result<(i32, u32)> {
        let mut size = 0;
        let mut statistics = TOKEN_STATISTICS::default();
        check(unsafe {
            GetTokenInformation(
                self.0,
                TokenStatistics,
                (&mut statistics as *mut TOKEN_STATISTICS).cast(),
                size_of::<TOKEN_STATISTICS>() as u32,
                &mut size,
            )
        })?;
        Ok((
            statistics.AuthenticationId.HighPart,
            statistics.AuthenticationId.LowPart,
        ))
    }

    // Start only the fixed installed editor with the console token. Do not
    // inherit user-controlled CLR startup hooks or a caller's working directory.
    pub(super) fn start_editor(
        &self,
        image: &Path,
    ) -> io::Result<std::os::windows::io::OwnedHandle> {
        use std::os::windows::io::FromRawHandle;
        let environment = editor_environment(self.0)?;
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
            .chain("\" --resident-editor".encode_utf16())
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
                self.0,
                application.as_ptr(),
                command.as_mut_ptr(),
                null(),
                null(),
                0,
                CREATE_UNICODE_ENVIRONMENT,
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

    pub(super) fn open_configurator(&self, script: &Path, shell: &Path) -> io::Result<()> {
        let mut environment = null_mut();
        check(unsafe { CreateEnvironmentBlock(&mut environment, self.0, 0) })?;
        let application: Vec<_> = shell.as_os_str().encode_wide().chain([0]).collect();
        let mut command: Vec<_> = "\""
            .encode_utf16()
            .chain(shell.as_os_str().encode_wide())
            .chain("\" -NoProfile -STA -File \"".encode_utf16())
            .chain(script.as_os_str().encode_wide())
            .chain(['"' as u16, 0])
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
                self.0,
                application.as_ptr(),
                command.as_mut_ptr(),
                null(),
                null(),
                0,
                CREATE_NO_WINDOW | CREATE_UNICODE_ENVIRONMENT,
                environment,
                null(),
                &start,
                &mut process,
            )
        });
        unsafe { DestroyEnvironmentBlock(environment) };
        result?;
        unsafe {
            CloseHandle(process.hThread);
            CloseHandle(process.hProcess);
        }
        Ok(())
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
