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
