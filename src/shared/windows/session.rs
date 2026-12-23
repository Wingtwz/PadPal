use std::{
    io,
    mem::size_of,
    os::windows::io::{AsHandle, AsRawHandle, BorrowedHandle, FromRawHandle, OwnedHandle},
    ptr::null_mut,
};
use windows_sys::Win32::{
    Foundation::{LocalFree, ERROR_NO_TOKEN},
    Security::{
        Authorization::ConvertSidToStringSidW, GetTokenInformation, TokenStatistics, TokenUser,
        TOKEN_QUERY, TOKEN_STATISTICS, TOKEN_USER,
    },
    System::{
        RemoteDesktop::{
            WTSFreeMemory, WTSQuerySessionInformationW, WTSQueryUserToken, WTSSessionInfoEx,
            WTSINFOEXW, WTS_CURRENT_SERVER_HANDLE,
        },
        Threading::{GetCurrentProcess, OpenProcessToken},
    },
};

pub struct SessionUser(OwnedHandle);

impl AsHandle for SessionUser {
    fn as_handle(&self) -> BorrowedHandle<'_> {
        self.0.as_handle()
    }
}

impl SessionUser {
    // ERROR_NO_TOKEN alone can also mean a temporarily unavailable user.
    pub fn query_console(session: u32) -> io::Result<Option<Self>> {
        let missing = match Self::query(session) {
            Ok(user) => return Ok(Some(user)),
            Err(error) if error.raw_os_error() == Some(ERROR_NO_TOKEN as i32) => error,
            Err(error) => return Err(error),
        };
        let mut buffer = null_mut();
        let mut bytes = 0;
        check(unsafe {
            WTSQuerySessionInformationW(
                WTS_CURRENT_SERVER_HANDLE,
                session,
                WTSSessionInfoEx,
                &mut buffer,
                &mut bytes,
            )
        })?;
        if buffer.is_null() {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let empty = bytes as usize >= size_of::<WTSINFOEXW>()
            && unsafe {
                let info = &*buffer.cast::<WTSINFOEXW>();
                info.Level == 1 && info.Data.WTSInfoExLevel1.UserName[0] == 0
            };
        unsafe { WTSFreeMemory(buffer.cast()) };
        if empty {
            Ok(None)
        } else {
            Err(missing)
        }
    }

    pub fn query(session: u32) -> io::Result<Self> {
        let mut token = null_mut();
        check(unsafe { WTSQueryUserToken(session, &mut token) })?;
        Ok(Self(unsafe { OwnedHandle::from_raw_handle(token) }))
    }

    pub fn sid(&self) -> io::Result<String> {
        Self::token_sid(self.as_handle())
    }

    pub fn current_sid() -> io::Result<String> {
        let mut token = null_mut();
        check(unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) })?;
        let token = unsafe { OwnedHandle::from_raw_handle(token) };
        Self::token_sid(token.as_handle())
    }

    pub fn token_sid(token: BorrowedHandle<'_>) -> io::Result<String> {
        let mut size = 0;
        unsafe { GetTokenInformation(token.as_raw_handle(), TokenUser, null_mut(), 0, &mut size) };
        let mut buffer = vec![0usize; (size as usize).div_ceil(size_of::<usize>())];
        check(unsafe {
            GetTokenInformation(
                token.as_raw_handle(),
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

    pub fn logon(&self) -> io::Result<(i32, u32)> {
        let mut size = 0;
        let mut statistics = TOKEN_STATISTICS::default();
        check(unsafe {
            GetTokenInformation(
                self.0.as_raw_handle(),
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
}
fn check(result: i32) -> io::Result<()> {
    if result == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::SessionUser;

    #[test]
    fn current_process_identity_is_stable() {
        let sid = SessionUser::current_sid().unwrap();
        assert!(sid.starts_with("S-1-"));
        assert_eq!(SessionUser::current_sid().unwrap(), sid);
    }
}
