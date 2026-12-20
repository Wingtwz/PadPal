//! UAC may run setup as a different administrator. Bind the service to the
//! interactive account of this process's session, never to a caller-supplied SID.
use super::*;
use windows_sys::Win32::{
    Security::{Authorization::ConvertSidToStringSidW, LookupAccountNameW, SidTypeUser},
    System::RemoteDesktop::{
        WTSDomainName, WTSFreeMemory, WTSQuerySessionInformationW, WTSUserName,
        WTS_CURRENT_SESSION, WTS_INFO_CLASS,
    },
};

fn session_field(field: WTS_INFO_CLASS) -> io::Result<OsString> {
    let mut buffer = null_mut();
    let mut bytes = 0;
    check(unsafe {
        WTSQuerySessionInformationW(
            null_mut(),
            WTS_CURRENT_SESSION,
            field,
            &mut buffer,
            &mut bytes,
        )
    })?;
    if buffer.is_null() {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let value = unsafe {
        let data = std::slice::from_raw_parts(buffer, bytes as usize / 2);
        let value = data.strip_suffix(&[0]).map(OsString::from_wide);
        WTSFreeMemory(buffer.cast());
        value.ok_or(io::ErrorKind::InvalidData)?
    };
    if value.is_empty() || value.encode_wide().any(|c| c == 0 || c == 92) {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(value)
}

pub(super) fn interactive_sid() -> io::Result<String> {
    let mut account = session_field(WTSDomainName)?;
    account.push("\\");
    account.push(session_field(WTSUserName)?);
    let account = wide(account);
    let mut sid = [0u32; 17]; // SECURITY_MAX_SID_SIZE (68 bytes)
    let mut bytes = size_of_val(&sid) as u32;
    let mut domain = [0u16; 256];
    let mut chars = domain.len() as u32;
    let mut kind = 0;
    check(unsafe {
        LookupAccountNameW(
            null(),
            account.as_ptr(),
            sid.as_mut_ptr().cast(),
            &mut bytes,
            domain.as_mut_ptr(),
            &mut chars,
            &mut kind,
        )
    })?;
    if kind != SidTypeUser {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    let mut text = null_mut();
    unsafe {
        check(ConvertSidToStringSidW(
            sid.as_ptr().cast_mut().cast(),
            &mut text,
        ))?;
        let sid = from_wide(text);
        LocalFree(text.cast());
        sid.into_string()
            .map_err(|_| io::ErrorKind::InvalidData.into())
    }
}

#[cfg(test)]
#[test]
#[ignore = "requires an interactive session running as the signed-in user"]
fn interactive_account_matches_unelevated_user() {
    assert_eq!(
        interactive_sid().unwrap(),
        SessionUser::current_sid().unwrap()
    );
}
