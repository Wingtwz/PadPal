use padpal_shared::protocol::{
    stop_event_name, valid_nonce, AGENT_EXE, LAUNCH_AGENT, PRELOGIN_AGENT, SESSION_AGENT,
};
use padpal_shared::windows::{event_log::event, SERVICE_NAME};
use std::{
    collections::HashSet,
    ffi::OsString,
    io,
    mem::size_of,
    os::windows::ffi::OsStrExt,
    path::Path,
    ptr::{null, null_mut},
    sync::atomic::{AtomicBool, Ordering::Relaxed},
    thread,
    time::{Duration, Instant},
};
use windows_sys::{
    core::w,
    Win32::{
        Foundation::{
            CloseHandle, GetLastError, LocalFree, SetLastError, ERROR_ALREADY_EXISTS, HANDLE, LUID,
            NO_ERROR, WAIT_OBJECT_0, WAIT_TIMEOUT,
        },
        Security::{
            AdjustTokenPrivileges,
            Authorization::ConvertStringSecurityDescriptorToSecurityDescriptorW, DuplicateTokenEx,
            GetTokenInformation, IsWellKnownSid, LookupPrivilegeValueW, SecurityImpersonation,
            SetTokenInformation, TokenPrimary, TokenSessionId, TokenUser, WinLocalSystemSid,
            LUID_AND_ATTRIBUTES, SECURITY_ATTRIBUTES, SE_PRIVILEGE_ENABLED, TOKEN_ADJUST_DEFAULT,
            TOKEN_ADJUST_PRIVILEGES, TOKEN_ADJUST_SESSIONID, TOKEN_ASSIGN_PRIMARY, TOKEN_DUPLICATE,
            TOKEN_PRIVILEGES, TOKEN_QUERY, TOKEN_USER,
        },
        System::{
            RemoteDesktop::{ProcessIdToSessionId, WTSGetActiveConsoleSessionId},
            Services::*,
            Threading::{
                CreateEventW, CreateProcessAsUserW, GetCurrentProcess, GetCurrentProcessId,
                GetExitCodeProcess, OpenProcessToken, SetEvent, TerminateProcess,
                WaitForSingleObject, CREATE_NO_WINDOW, PROCESS_INFORMATION, STARTUPINFOW,
            },
        },
    },
};

const NO_SESSION: u32 = u32::MAX;
static STOP: AtomicBool = AtomicBool::new(false);
struct LaunchConfig {
    nonce: String,
    owner: String,
}

fn launch_config(args: &[OsString]) -> Option<LaunchConfig> {
    let [arg, value, owner] = args else {
        return None;
    };
    let nonce = value.to_str()?;
    if arg != LAUNCH_AGENT || !valid_nonce(nonce) {
        return None;
    }
    Some(LaunchConfig {
        nonce: nonce.to_owned(),
        owner: owner.to_str()?.to_owned(),
    })
}

struct Handle(HANDLE);
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.0) };
    }
}

pub fn run() -> Result<(), String> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    launch_config(&args).ok_or("Unexpected service arguments.")?;
    let entries = [
        SERVICE_TABLE_ENTRYW {
            lpServiceName: SERVICE_NAME as *mut u16,
            lpServiceProc: Some(service_main),
        },
        SERVICE_TABLE_ENTRYW {
            lpServiceName: null_mut(),
            lpServiceProc: None,
        },
    ];
    if unsafe { StartServiceCtrlDispatcherW(entries.as_ptr()) } == 0 {
        return Err(format!(
            "Start the service through the Service Control Manager: {}",
            io::Error::last_os_error()
        ));
    }
    Ok(())
}

unsafe extern "system" fn control(
    code: u32,
    _: u32,
    _: *mut core::ffi::c_void,
    _: *mut core::ffi::c_void,
) -> u32 {
    if matches!(code, SERVICE_CONTROL_STOP | SERVICE_CONTROL_SHUTDOWN) {
        STOP.store(true, Relaxed);
    }
    NO_ERROR
}

unsafe extern "system" fn service_main(_: u32, _: *mut *mut u16) {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let Some(config) = launch_config(&args) else {
        return;
    };
    let status = unsafe { RegisterServiceCtrlHandlerExW(SERVICE_NAME, Some(control), null()) };
    if status.is_null() {
        return;
    }
    set_status(status, SERVICE_START_PENDING, 0, NO_ERROR);
    let code = match serve(status, &config) {
        Ok(()) => NO_ERROR,
        Err(error) => {
            event(
                102,
                true,
                &format!("Service initialization failed: {error}"),
            );
            error.raw_os_error().unwrap_or(1) as u32
        }
    };
    set_status(status, SERVICE_STOPPED, 0, code);
}

fn set_status(handle: SERVICE_STATUS_HANDLE, state: u32, controls: u32, error: u32) {
    let pending = matches!(state, SERVICE_START_PENDING | SERVICE_STOP_PENDING);
    let status = SERVICE_STATUS {
        dwServiceType: SERVICE_WIN32_OWN_PROCESS,
        dwCurrentState: state,
        dwControlsAccepted: controls,
        dwWin32ExitCode: error,
        dwCheckPoint: u32::from(pending),
        dwWaitHint: if pending { 6000 } else { 0 },
        ..Default::default()
    };
    unsafe { SetServiceStatus(handle, &status) };
}

#[derive(Default)]
struct AgentLaunches {
    // Before sign-in there is no logon LUID. Each new console session needs
    // its own attempt, even if the service has been running since boot.
    prelogin_sessions: HashSet<u32>,
    logons: HashSet<(i32, u32)>,
    last_failure: Option<(u32, Option<(i32, u32)>)>,
    failures: u8,
}

impl AgentLaunches {
    fn should_launch(&mut self, session: u32, logon: Option<(i32, u32)>, automatic: bool) -> bool {
        match logon {
            Some(id) => {
                // A later token outage must not start a prelogin agent here.
                // Only record the LUID after the actual postlogin launch ends.
                self.prelogin_sessions.insert(session);
                !self.logons.contains(&id)
            }
            None => automatic && !self.prelogin_sessions.contains(&session),
        }
    }

    // Only a deliberate stop or an exhausted retry budget suppresses this logon.
    fn retry_after_failure(
        &mut self,
        session: u32,
        logon: Option<(i32, u32)>,
        elapsed: Duration,
    ) -> bool {
        let key = (session, logon);
        if self.last_failure != Some(key) || elapsed >= Duration::from_secs(60) {
            self.failures = 0;
        }
        self.last_failure = Some(key);
        self.failures += 1;
        if self.failures > 3 {
            self.record(session, logon);
            return false;
        }
        true
    }

    fn record(&mut self, session: u32, logon: Option<(i32, u32)>) {
        if let Some(id) = logon {
            self.logons.insert(id);
        } else {
            self.prelogin_sessions.insert(session);
        }
    }
}

fn serve(status: SERVICE_STATUS_HANDLE, config: &LaunchConfig) -> io::Result<()> {
    let token = own_system_token(TOKEN_QUERY | TOKEN_DUPLICATE | TOKEN_ADJUST_PRIVILEGES)?;
    if process_session()? != 0 {
        return Err(io::Error::other("The service must run in session 0."));
    }
    let executable = std::env::current_exe()?;
    enable_session_privilege(&token)?;
    set_status(
        status,
        SERVICE_RUNNING,
        SERVICE_ACCEPT_STOP | SERVICE_ACCEPT_SHUTDOWN,
        NO_ERROR,
    );
    let mut launches = AgentLaunches::default();
    let mut failed = None;
    let mut next_retry = Instant::now();
    // Changing the startup mode restarts the service.
    let automatic = padpal_shared::windows::service_config::automatic();
    while !STOP.load(Relaxed) {
        let session = unsafe { WTSGetActiveConsoleSessionId() };
        if session != NO_SESSION && session != 0 && Instant::now() >= next_retry {
            let launch = console_logon(session, &config.owner)
                .ok()
                .filter(|&logon| launches.should_launch(session, logon, automatic));
            if let Some(logon) = launch {
                let started = Instant::now();
                let agent = executable.with_file_name(AGENT_EXE);
                if let Err(error) = launch_agent(&token, &agent, session, config, logon) {
                    let message = format!("Console agent at {}: {error}", agent.display());
                    if failed.as_ref() != Some(&message) {
                        event(101, true, &message);
                    }
                    failed = Some(message);
                    if launches.retry_after_failure(session, logon, started.elapsed()) {
                        next_retry = Instant::now() + Duration::from_secs(3);
                    } else {
                        event(110, true, "Agent retry limit reached for this session.");
                        if !automatic {
                            break;
                        }
                    }
                } else {
                    launches.record(session, logon);
                    if !automatic {
                        break;
                    }
                    failed = None;
                    if logon.is_none() {
                        // Re-read the active session, SID and LUID after the child exited.
                        continue;
                    }
                }
            }
        }
        thread::sleep(Duration::from_millis(250));
    }
    set_status(status, SERVICE_STOP_PENDING, 0, NO_ERROR);
    Ok(())
}

#[derive(Debug, PartialEq, Eq)]
enum LogonChange {
    Same,
    SignedIn,
    Replaced,
    Unavailable,
}

fn logon_change(initial: Option<(i32, u32)>, current: Option<(i32, u32)>) -> LogonChange {
    match (initial, current) {
        (before, after) if before == after => LogonChange::Same,
        (None, Some(_)) => LogonChange::SignedIn,
        (Some(_), Some(_)) => LogonChange::Replaced,
        (_, None) => LogonChange::Unavailable,
    }
}

fn launch_agent(
    source_token: &Handle,
    executable: &Path,
    session: u32,
    config: &LaunchConfig,
    logon: Option<(i32, u32)>,
) -> io::Result<()> {
    let mut token = null_mut();
    check_call("DuplicateTokenEx", unsafe {
        DuplicateTokenEx(
            source_token.0,
            TOKEN_ASSIGN_PRIMARY
                | TOKEN_DUPLICATE
                | TOKEN_QUERY
                | TOKEN_ADJUST_DEFAULT
                | TOKEN_ADJUST_SESSIONID,
            null(),
            SecurityImpersonation,
            TokenPrimary,
            &mut token,
        )
    })?;
    let token = Handle(token);
    check_call("SetTokenInformation(TokenSessionId)", unsafe {
        SetTokenInformation(
            token.0,
            TokenSessionId,
            (&session as *const u32).cast(),
            size_of::<u32>() as u32,
        )
    })?;
    let application: Vec<u16> = executable.as_os_str().encode_wide().chain([0]).collect();
    let directory: Vec<u16> = executable
        .parent()
        .ok_or_else(|| io::Error::other("The service executable has no parent directory."))?
        .as_os_str()
        .encode_wide()
        .chain([0])
        .collect();
    let LaunchConfig { nonce, owner } = config;
    let name = stop_event_name(nonce);
    let (handle, error) = unsafe {
        SetLastError(NO_ERROR);
        let handle = CreateEventW(null(), 1, 0, name.as_ptr());
        (handle, GetLastError())
    };
    if handle.is_null() {
        return Err(io::Error::from_raw_os_error(error as i32));
    }
    let stop = Handle(handle);
    if error == ERROR_ALREADY_EXISTS {
        return Err(io::Error::other("The stop event already exists."));
    }
    let role = if logon.is_none() {
        PRELOGIN_AGENT
    } else {
        SESSION_AGENT
    };
    let arguments = format!(" {role} {nonce} {owner}");
    let mut args: Vec<u16> = "\""
        .encode_utf16()
        .chain(executable.as_os_str().encode_wide())
        .chain("\"".encode_utf16())
        .chain(arguments.encode_utf16())
        .chain([0])
        .collect();
    let initial_desktop = r"winsta0\Default";
    let mut desktop: Vec<u16> = initial_desktop.encode_utf16().chain([0]).collect();
    let start = STARTUPINFOW {
        cb: size_of::<STARTUPINFOW>() as u32,
        lpDesktop: desktop.as_mut_ptr(),
        ..Default::default()
    };
    let mut process = PROCESS_INFORMATION::default();
    // Let the registered user verify the image behind the pipe with
    // PROCESS_QUERY_LIMITED_INFORMATION. Leave the thread and token ACLs alone.
    let mut attributes = SECURITY_ATTRIBUTES {
        nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: null_mut(),
        bInheritHandle: 0,
    };
    if !owner.starts_with("S-1-") || !owner[4..].bytes().all(|b| b.is_ascii_digit() || b == b'-') {
        return Err(io::Error::other("Invalid service owner SID"));
    }
    let acl: Vec<u16> = format!("D:P(A;;GA;;;SY)(A;;GA;;;BA)(A;;0x1000;;;{owner})")
        .encode_utf16()
        .chain([0])
        .collect();
    check_call("Agent process ACL", unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            acl.as_ptr(),
            1,
            &mut attributes.lpSecurityDescriptor,
            null_mut(),
        )
    })?;
    let created = check_call("CreateProcessAsUserW", unsafe {
        CreateProcessAsUserW(
            token.0,
            application.as_ptr(),
            args.as_mut_ptr(),
            &attributes,
            null(),
            0,
            CREATE_NO_WINDOW,
            null(),
            directory.as_ptr(),
            &start,
            &mut process,
        )
    });
    if !attributes.lpSecurityDescriptor.is_null() {
        unsafe { LocalFree(attributes.lpSecurityDescriptor) };
    }
    created?;
    let _thread = Handle(process.hThread);
    event(
        106,
        false,
        &format!(
            "Launched {role} PID {} in console session {session}.",
            process.dwProcessId
        ),
    );
    let process = Handle(process.hProcess);
    let mut transition = None;
    let result = loop {
        if STOP.load(Relaxed) {
            break Ok(());
        }
        let active = unsafe { WTSGetActiveConsoleSessionId() };
        if active != session && active != NO_SESSION {
            event(
                107,
                false,
                "Stopping the agent because the active console changed.",
            );
            break Ok(());
        }
        let change = match console_logon(session, &config.owner) {
            Ok(current) if active == session => logon_change(logon, current),
            Err(error) if error.kind() == io::ErrorKind::PermissionDenied => {
                event(
                    107,
                    true,
                    "Stopping the agent because the console account could not be verified.",
                );
                break Ok(());
            }
            _ => LogonChange::Unavailable,
        };
        match change {
            LogonChange::Same => transition = None,
            LogonChange::SignedIn => {
                event(
                    108,
                    false,
                    "Stopping the pre-sign-in agent before starting the registered user's agent.",
                );
                break Ok(());
            }
            LogonChange::Replaced => {
                event(107, false, "Stopping the agent because the logon changed.");
                break Ok(());
            }
            LogonChange::Unavailable => {
                // Windows can briefly detach the console or withhold the user token during sign-in.
                if transition.get_or_insert_with(Instant::now).elapsed() >= Duration::from_secs(5) {
                    event(
                        107,
                        false,
                        "Stopping the agent after the console or logon remained unavailable.",
                    );
                    break Ok(());
                }
            }
        }
        match unsafe { WaitForSingleObject(process.0, 100) } {
            WAIT_OBJECT_0 => {
                let mut code = 0;
                check(unsafe { GetExitCodeProcess(process.0, &mut code) })?;
                event(109, code != 0, &format!("Agent exited with code {code}."));
                return if code == 0 {
                    Ok(())
                } else {
                    Err(io::Error::other(format!("Agent exited with code {code}.")))
                };
            }
            WAIT_TIMEOUT => {}
            _ => break Err(io::Error::last_os_error()),
        }
    };
    if unsafe { SetEvent(stop.0) } != 0
        && unsafe { WaitForSingleObject(process.0, 3000) } == WAIT_OBJECT_0
    {
        return result;
    }
    // Reap only the child we created if it failed to exit on request.
    event(
        107,
        true,
        "Agent did not stop gracefully. Waiting for process termination.",
    );
    unsafe { TerminateProcess(process.0, 1) };
    // TerminateProcess is asynchronous. Never start a replacement while the
    // old process might still hold the stop event or DirectInput objects.
    if unsafe { WaitForSingleObject(process.0, 2000) } != WAIT_OBJECT_0 {
        STOP.store(true, Relaxed);
        return Err(io::Error::other("Could not confirm agent termination"));
    }
    result
}

fn console_logon(session: u32, owner: &str) -> io::Result<Option<(i32, u32)>> {
    let Some(user) = padpal_shared::windows::session::SessionUser::query_console(session)? else {
        return Ok(None);
    };
    if user.sid()? != owner {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "Different console account.",
        ));
    }
    user.logon().map(Some)
}

fn enable_session_privilege(token: &Handle) -> io::Result<()> {
    let mut luid = LUID::default();
    check_call("LookupPrivilegeValueW(SeTcbPrivilege)", unsafe {
        LookupPrivilegeValueW(null(), w!("SeTcbPrivilege"), &mut luid)
    })?;
    let privileges = TOKEN_PRIVILEGES {
        PrivilegeCount: 1,
        Privileges: [LUID_AND_ATTRIBUTES {
            Luid: luid,
            Attributes: SE_PRIVILEGE_ENABLED,
        }],
    };
    let (result, error) = unsafe {
        SetLastError(NO_ERROR);
        let result = AdjustTokenPrivileges(token.0, 0, &privileges, 0, null_mut(), null_mut());
        (result, GetLastError())
    };
    if result == 0 || error != NO_ERROR {
        return Err(io::Error::other(format!(
            "AdjustTokenPrivileges(SeTcbPrivilege): {}",
            io::Error::from_raw_os_error(error as i32)
        )));
    }
    Ok(())
}

fn check_call(operation: &str, result: i32) -> io::Result<()> {
    check(result).map_err(|error| io::Error::other(format!("{operation}: {error}")))
}

fn own_system_token(rights: u32) -> io::Result<Handle> {
    let mut token = null_mut();
    check(unsafe { OpenProcessToken(GetCurrentProcess(), rights, &mut token) })?;
    let token = Handle(token);
    let mut length = 0;
    unsafe { GetTokenInformation(token.0, TokenUser, null_mut(), 0, &mut length) };
    if length < size_of::<TOKEN_USER>() as u32 {
        return Err(io::Error::last_os_error());
    }
    let mut buffer = vec![0usize; (length as usize).div_ceil(size_of::<usize>())];
    check(unsafe {
        GetTokenInformation(
            token.0,
            TokenUser,
            buffer.as_mut_ptr().cast(),
            length,
            &mut length,
        )
    })?;
    let is_system = unsafe {
        IsWellKnownSid(
            (*buffer.as_ptr().cast::<TOKEN_USER>()).User.Sid,
            WinLocalSystemSid,
        ) != 0
    };
    if !is_system {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "The service requires LocalSystem.",
        ));
    }
    Ok(token)
}

fn process_session() -> io::Result<u32> {
    let mut session = 0;
    check(unsafe { ProcessIdToSessionId(GetCurrentProcessId(), &mut session) })?;
    Ok(session)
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
    use super::{launch_config, logon_change, AgentLaunches, LogonChange, OsString};
    use std::time::Duration;
    #[test]
    fn only_accepts_the_installed_agent_command() {
        let nonce = "0123456789abcdef0123456789abcdef";
        let owner = "S-1-5-21-1-200";
        let parse =
            |args: &[&str]| launch_config(&args.iter().map(OsString::from).collect::<Vec<_>>());
        let config = parse(&["--launch-agent", nonce, owner]).unwrap();
        assert_eq!(config.nonce, nonce);
        assert_eq!(config.owner, owner);
        for args in [
            &[][..],
            &["--service", nonce],
            &["--handoff", "1", "2"],
            &["--admin-windows", nonce],
            &["--winlogon-probe", nonce, "direct"],
            &["--probe-default", "1"],
            &["--launch-agent", nonce],
            &["--launch-agent", "invalid", owner],
            &["--launch-agent", nonce, owner, "extra"],
        ] {
            assert!(parse(args).is_none(), "{args:?}");
        }
    }

    #[test]
    fn retries_are_bounded_and_do_not_override_manual_stops() {
        let mut launches = AgentLaunches::default();
        let user = Some((0, 42));
        for _ in 0..3 {
            assert!(launches.retry_after_failure(1, user, Duration::ZERO));
            assert!(launches.should_launch(1, user, true));
        }
        assert!(launches.retry_after_failure(1, user, Duration::from_secs(60)));
        for _ in 0..2 {
            assert!(launches.retry_after_failure(1, user, Duration::ZERO));
        }
        assert!(!launches.retry_after_failure(1, user, Duration::ZERO));
        assert!(!launches.should_launch(1, user, true));
        let next = Some((0, 43));
        assert!(launches.should_launch(1, next, true));
        assert!(launches.retry_after_failure(1, next, Duration::ZERO));
        launches.record(1, next);
        assert!(!launches.should_launch(1, next, true));
    }

    #[test]
    fn prelogin_runs_once_per_console_session_across_repeated_sign_outs() {
        let mut launches = AgentLaunches::default();
        for session in [1, 2, 3] {
            assert!(launches.should_launch(session, None, true));
            launches.record(session, None);
            assert!(!launches.should_launch(session, None, true));

            // Stopping the prelogin process must not consume the user's LUID.
            let user = Some((0, 100 + session));
            assert!(launches.should_launch(session, user, true));
            assert!(!launches.should_launch(session, None, true));
            launches.record(session, user);
            assert!(!launches.should_launch(session, user, true));
            assert!(!launches.should_launch(session, None, true));
        }
        assert!(!launches.should_launch(1, None, true));
    }

    #[test]
    fn only_a_first_verified_logon_replaces_the_prelogin_agent() {
        let user = Some((1, 42));
        assert_eq!(logon_change(None, None), LogonChange::Same);
        assert_eq!(logon_change(None, user), LogonChange::SignedIn);
        assert_eq!(logon_change(user, None), LogonChange::Unavailable);
        assert_eq!(logon_change(user, user), LogonChange::Same);
        assert_eq!(logon_change(user, Some((2, 42))), LogonChange::Replaced);
    }

    #[test]
    fn a_token_outage_after_sign_in_never_reenables_prelogin() {
        let mut launches = AgentLaunches::default();
        let user = Some((0, 42));
        assert!(launches.should_launch(1, user, true));
        assert!(launches.retry_after_failure(1, user, Duration::ZERO));
        assert!(!launches.should_launch(1, None, true));
        assert!(launches.should_launch(1, user, true));
        launches.record(1, user);
        assert!(!launches.should_launch(1, None, true));
        assert!(!launches.should_launch(1, user, true));
    }

    #[test]
    fn service_started_after_sign_in_respects_manual_mode_and_logon_identity() {
        let mut launches = AgentLaunches::default();
        let user = Some((0, 42));
        assert!(launches.should_launch(1, user, false));
        launches.record(1, user);
        assert!(!launches.should_launch(1, user, false));
        assert!(launches.should_launch(1, Some((0, 43)), true));
        assert!(!launches.should_launch(2, None, false));
        assert!(launches.should_launch(2, None, true));
    }
}
