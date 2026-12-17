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
            CloseHandle, GetLastError, LocalFree, SetLastError, ERROR_ALREADY_EXISTS,
            ERROR_NO_TOKEN, HANDLE, LUID, NO_ERROR, WAIT_OBJECT_0, WAIT_TIMEOUT,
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
            EventLog::{
                DeregisterEventSource, RegisterEventSourceW, ReportEventW,
                EVENTLOG_INFORMATION_TYPE, EVENTLOG_WARNING_TYPE,
            },
            RemoteDesktop::{ProcessIdToSessionId, WTSGetActiveConsoleSessionId},
            Services::*,
            StationsAndDesktops::{GetThreadDesktop, GetUserObjectInformationW, UOI_NAME},
            Threading::{
                CreateEventW, CreateProcessAsUserW, GetCurrentProcess, GetCurrentProcessId,
                GetCurrentThreadId, GetExitCodeProcess, OpenEventW, OpenProcess, OpenProcessToken,
                SetEvent, TerminateProcess, WaitForSingleObject, CREATE_NO_WINDOW,
                PROCESS_INFORMATION, STARTUPINFOW, SYNCHRONIZATION_SYNCHRONIZE,
            },
        },
    },
};

const SERVICE: windows_sys::core::PCWSTR = w!("DesktopControllerSessionProbe");
const DESKTOP_SERVICE: windows_sys::core::PCWSTR = w!("DesktopController");
const NO_SESSION: u32 = u32::MAX;
static STOP: AtomicBool = AtomicBool::new(false);
static PERSISTENT: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Copy)]
struct Target {
    pid: u32,
    window: usize,
}

enum Mode {
    Session,
    Handoff(Target),
    AdminWindows {
        nonce: String,
        persistent: bool,
    },
    Agent {
        nonce: String,
        owner: String,
    },
    WinlogonProbe {
        nonce: String,
        variant: &'static str,
    },
}

impl Mode {
    fn service_name(&self) -> windows_sys::core::PCWSTR {
        match self {
            Self::AdminWindows {
                persistent: true, ..
            }
            | Self::Agent { .. } => DESKTOP_SERVICE,
            _ => SERVICE,
        }
    }
}

fn nonce(value: &OsString) -> Option<&str> {
    let value = value.to_str()?;
    (value.len() == 32 && value.bytes().all(|byte| byte.is_ascii_hexdigit())).then_some(value)
}

fn mode(args: &[OsString]) -> Option<Mode> {
    match args {
        [] => Some(Mode::Session),
        [arg, pid, window] if arg == "--handoff" => Some(Mode::Handoff(target_args(pid, window)?)),
        [arg, value] if arg == "--admin-windows" || arg == "--service" => {
            Some(Mode::AdminWindows {
                nonce: nonce(value)?.to_owned(),
                persistent: arg == "--service",
            })
        }
        [arg, value, owner] if arg == "--launch-agent" => Some(Mode::Agent {
            nonce: nonce(value)?.to_owned(),
            owner: owner.to_str()?.to_owned(),
        }),
        [arg, value, variant] if arg == "--winlogon-probe" => Some(Mode::WinlogonProbe {
            nonce: nonce(value)?.to_owned(),
            variant: match variant.to_str()? {
                "direct" => "direct",
                "attached" => "attached",
                "logon" => "logon",
                "boot" => "boot",
                "broker" => "broker",
                _ => return None,
            },
        }),
        _ => None,
    }
}

fn stop_event_name(value: &str) -> Vec<u16> {
    format!(r"Global\DesktopControllerAdminProbe-{value}")
        .encode_utf16()
        .chain([0])
        .collect()
}

fn target_args(pid: &OsString, window: &OsString) -> Option<Target> {
    let pid = pid.to_str()?.parse().ok()?;
    let window = window.to_str()?.parse().ok()?;
    (pid != 0 && window != 0).then_some(Target { pid, window })
}

struct Handle(HANDLE);
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.0) };
    }
}

pub fn run() -> Result<(), String> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    PERSISTENT.store(
        args.first().is_some_and(|arg| {
            arg == "--service" || arg == "--console-auxiliary" || arg == "--launch-agent"
        }),
        Relaxed,
    );
    if let [mode, session] = args.as_slice() {
        if mode == "--probe-default" {
            let session = session
                .to_str()
                .and_then(|value| value.parse::<u32>().ok())
                .ok_or("Invalid console session.")?;
            return probe_default(session).map_err(|error| error.to_string());
        }
    }
    if let [mode, session, pid, window] = args.as_slice() {
        if mode == "--probe-handoff" {
            let session = session
                .to_str()
                .and_then(|value| value.parse::<u32>().ok())
                .ok_or("Invalid console session.")?;
            let target = target_args(pid, window).ok_or("Invalid handoff test window.")?;
            probe_default(session).map_err(|error| error.to_string())?;
            let own = std::env::current_exe().map_err(|error| error.to_string())?;
            let path = own.with_file_name("SDL3.dll");
            return crate::windows::run_handoff_probe(&path, target.pid, target.window, || {
                event(
                    103,
                    false,
                    "Handoff probe ready for the elevated test window.",
                );
            })
            .inspect_err(|error| event(104, true, error));
        }
    }
    if let [arg, session, value, rest @ ..] = args.as_slice() {
        if arg == "--probe-admin-windows" || arg == "--console-auxiliary" {
            let session = session
                .to_str()
                .and_then(|value| value.parse::<u32>().ok())
                .ok_or("Invalid console session.")?;
            let value = nonce(value).ok_or("Invalid administrator-window test ID.")?;
            probe_default(session).map_err(|error| error.to_string())?;
            let service = match rest {
                [] if arg == "--probe-admin-windows" => None,
                [pid] if arg == "--console-auxiliary" => {
                    let pid = pid
                        .to_str()
                        .and_then(|value| value.parse::<u32>().ok())
                        .ok_or("Invalid service process ID.")?;
                    let handle = unsafe { OpenProcess(SYNCHRONIZATION_SYNCHRONIZE, 0, pid) };
                    if handle.is_null() {
                        return Err(format!("OpenProcess: {}", io::Error::last_os_error()));
                    }
                    Some(Handle(handle))
                }
                _ => return Err("Unexpected auxiliary arguments.".into()),
            };
            let event_name = stop_event_name(value);
            let handle = unsafe { OpenEventW(SYNCHRONIZATION_SYNCHRONIZE, 0, event_name.as_ptr()) };
            if handle.is_null() {
                return Err(format!("OpenEventW: {}", io::Error::last_os_error()));
            }
            let stop = Handle(handle);
            let own = std::env::current_exe().map_err(|error| error.to_string())?;
            let directory = own.parent().ok_or("Missing protected directory.")?;
            return crate::windows::run_admin_windows(
                directory,
                stop.0,
                session,
                service.as_ref().map(|handle| handle.0),
                || {
                    event(
                        105,
                        false,
                        "Administrator-window support ready in the console session.",
                    );
                },
            )
            .inspect_err(|error| event(104, true, error));
        }
    }
    let mode = mode(&args).ok_or("Unexpected service arguments.")?;
    let entries = [
        SERVICE_TABLE_ENTRYW {
            lpServiceName: mode.service_name() as *mut u16,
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
    let Some(mode) = mode(&args) else { return };
    let status =
        unsafe { RegisterServiceCtrlHandlerExW(mode.service_name(), Some(control), null()) };
    if status.is_null() {
        return;
    }
    set_status(status, SERVICE_START_PENDING, 0, NO_ERROR);
    let code = match serve(status, &mode) {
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
}

impl AgentLaunches {
    fn should_launch(&self, session: u32, logon: Option<(i32, u32)>, automatic: bool) -> bool {
        match logon {
            Some(id) => !self.logons.contains(&id),
            None => automatic && !self.prelogin_sessions.contains(&session),
        }
    }

    fn record(&mut self, session: u32, logon: Option<(i32, u32)>) {
        if let Some(id) = logon {
            self.logons.insert(id);
        } else {
            self.prelogin_sessions.insert(session);
        }
    }
}

fn serve(status: SERVICE_STATUS_HANDLE, mode: &Mode) -> io::Result<()> {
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
    let mut verified = NO_SESSION;
    let mut launches = AgentLaunches::default();
    let mut failed = None;
    let mut next_retry = Instant::now();
    let persistent = matches!(
        mode,
        Mode::AdminWindows {
            persistent: true,
            ..
        }
    );
    // Changing the startup mode restarts the service.
    let automatic =
        matches!(mode, Mode::Agent { .. }) && crate::windows::service_control::automatic();
    while !STOP.load(Relaxed) {
        let session = unsafe { WTSGetActiveConsoleSessionId() };
        if let Mode::Agent { owner, .. } = mode {
            if session != NO_SESSION && session != 0 && Instant::now() >= next_retry {
                let launch = console_logon(session, owner)
                    .ok()
                    .filter(|&logon| launches.should_launch(session, logon, automatic));
                if let Some(logon) = launch {
                    let agent = executable.with_file_name("desktop-controller-agent.exe");
                    if let Err(error) =
                        launch_probe(&token, &agent, session, mode, logon, &mut launches)
                    {
                        let message = format!("Console agent at {}: {error}", agent.display());
                        if failed.as_ref() != Some(&message) {
                            event(101, true, &message);
                        }
                        failed = Some(message);
                        next_retry = Instant::now() + Duration::from_secs(3);
                    } else if !automatic {
                        // End the manual run with its agent. The next app launch can start it again.
                        break;
                    } else {
                        failed = None;
                    }
                }
            }
        } else if session == NO_SESSION || session == 0 {
            verified = NO_SESSION;
        } else if session != verified && Instant::now() >= next_retry {
            let child = if matches!(mode, Mode::WinlogonProbe { .. }) {
                executable.with_file_name("desktop-controller-agent.exe")
            } else {
                executable.clone()
            };
            match launch_probe(&token, &child, session, mode, None, &mut launches) {
                Ok(true) if persistent => {
                    next_retry = Instant::now() + Duration::from_secs(5);
                }
                Ok(true) => {
                    verified = session;
                    failed = None;
                    event(100, false, &format!("Verified LocalSystem auxiliary on Default in console session {session}."));
                    if !matches!(mode, Mode::Session) {
                        break;
                    }
                }
                Ok(false) if persistent => {}
                Ok(false) => break,
                Err(error) => {
                    let message = format!("Console session {session}: {error}");
                    if failed.as_ref() != Some(&message) {
                        event(101, true, &message);
                    }
                    failed = Some(message);
                    next_retry = Instant::now() + Duration::from_secs(5);
                }
            }
        }
        thread::sleep(Duration::from_millis(250));
    }
    set_status(status, SERVICE_STOP_PENDING, 0, NO_ERROR);
    Ok(())
}

fn launch_probe(
    source_token: &Handle,
    executable: &Path,
    session: u32,
    mode: &Mode,
    mut logon: Option<(i32, u32)>,
    launches: &mut AgentLaunches,
) -> io::Result<bool> {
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
    let (arguments, stop, seconds) = match mode {
        Mode::Handoff(target) => (
            format!(
                " --probe-handoff {session} {} {}",
                target.pid, target.window
            ),
            None,
            Some(95),
        ),
        Mode::Session => (format!(" --probe-default {session}"), None, Some(5)),
        Mode::AdminWindows { nonce, .. }
        | Mode::Agent { nonce, .. }
        | Mode::WinlogonProbe { nonce, .. } => {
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
            let (arguments, timeout) = match mode {
                Mode::Agent { owner, .. } => (format!(" --session-agent {nonce} {owner}"), None),
                Mode::WinlogonProbe { variant, .. } => (
                    format!(" --probe-winlogon-output {variant}"),
                    Some(if *variant == "boot" { 130 } else { 70 }),
                ),
                Mode::AdminWindows {
                    persistent: true, ..
                } => {
                    let pid = unsafe { GetCurrentProcessId() };
                    (
                        format!(" --console-auxiliary {session} {nonce} {pid}"),
                        None,
                    )
                }
                _ => (
                    format!(" --probe-admin-windows {session} {nonce}"),
                    Some(95),
                ),
            };
            (arguments, Some(stop), timeout)
        }
    };
    let mut args: Vec<u16> = "\""
        .encode_utf16()
        .chain(executable.as_os_str().encode_wide())
        .chain("\"".encode_utf16())
        .chain(arguments.encode_utf16())
        .chain([0])
        .collect();
    let initial_desktop = if matches!(mode, Mode::WinlogonProbe { variant, .. } if !matches!(*variant, "attached" | "broker"))
    {
        r"winsta0\Winlogon"
    } else {
        r"winsta0\Default"
    };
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
    let security = if let Mode::Agent { owner, .. } = mode {
        if !owner.starts_with("S-1-")
            || !owner[4..].bytes().all(|b| b.is_ascii_digit() || b == b'-')
        {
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
        &attributes as *const SECURITY_ATTRIBUTES
    } else {
        null()
    };
    let created = check_call("CreateProcessAsUserW", unsafe {
        CreateProcessAsUserW(
            token.0,
            application.as_ptr(),
            args.as_mut_ptr(),
            security,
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
    if matches!(mode, Mode::Agent { .. }) {
        launches.record(session, logon);
        event(
            106,
            false,
            &format!(
                "Launched agent PID {} in console session {session}.",
                process.dwProcessId
            ),
        );
    }
    let process = Handle(process.hProcess);
    let expiry = seconds.map(|seconds| Instant::now() + Duration::from_secs(seconds));
    let mut transition = None;
    let result = loop {
        if STOP.load(Relaxed) {
            break Ok(false);
        }
        if let Mode::Agent { owner, .. } = mode {
            let active = unsafe { WTSGetActiveConsoleSessionId() };
            if active != session && active != NO_SESSION {
                event(
                    107,
                    false,
                    "Stopping the agent because the active console changed.",
                );
                break Ok(false);
            }
            match console_logon(session, owner) {
                Ok(current) if active == session && current == logon => transition = None,
                Ok(Some(current)) if active == session && logon.is_none() => {
                    launches.record(session, Some(current));
                    logon = Some(current);
                    transition = None;
                    event(
                        108,
                        false,
                        "The pre-sign-in agent continued into the registered user's session.",
                    );
                }
                Ok(Some(current)) if Some(current) != logon => {
                    event(107, false, "Stopping the agent because the logon changed.");
                    break Ok(false);
                }
                Err(error) if error.kind() == io::ErrorKind::PermissionDenied => {
                    event(
                        107,
                        false,
                        "Stopping the agent because the console account could not be verified.",
                    );
                    break Ok(false);
                }
                _ => {
                    // Windows can briefly detach the console or withhold the user token during sign-in.
                    if transition.get_or_insert_with(Instant::now).elapsed()
                        >= Duration::from_secs(5)
                    {
                        event(
                            107,
                            false,
                            "Stopping the agent after the console or logon remained unavailable.",
                        );
                        break Ok(false);
                    }
                }
            }
        } else if unsafe { WTSGetActiveConsoleSessionId() } != session {
            break Ok(false);
        }
        match unsafe { WaitForSingleObject(process.0, 100) } {
            WAIT_OBJECT_0 => {
                let mut code = 0;
                check(unsafe { GetExitCodeProcess(process.0, &mut code) })?;
                if matches!(mode, Mode::Agent { .. }) {
                    event(109, code != 0, &format!("Agent exited with code {code}."));
                }
                return if code == 0 {
                    Ok(true)
                } else {
                    Err(io::Error::other(format!(
                        "Auxiliary exited with code {code}."
                    )))
                };
            }
            WAIT_TIMEOUT if expiry.is_none_or(|expiry| Instant::now() < expiry) => {}
            WAIT_TIMEOUT => {
                break Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "Auxiliary timed out.",
                ))
            }
            _ => break Err(io::Error::last_os_error()),
        }
    };
    if let Some(stop) = stop {
        if unsafe { SetEvent(stop.0) } != 0
            && unsafe { WaitForSingleObject(process.0, 1000) } == WAIT_OBJECT_0
        {
            return result;
        }
    }
    // Reap only the child we created if it failed to exit on request.
    unsafe {
        TerminateProcess(process.0, 1);
        WaitForSingleObject(process.0, 500);
    }
    result
}

fn console_logon(session: u32, owner: &str) -> io::Result<Option<(i32, u32)>> {
    let user = match crate::windows::session_user::SessionUser::query(session) {
        Ok(user) => user,
        Err(error) if error.raw_os_error() == Some(ERROR_NO_TOKEN as i32) => return Ok(None),
        Err(error) => return Err(error),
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

fn probe_default(expected: u32) -> io::Result<()> {
    let _token = own_system_token(TOKEN_QUERY)?;
    if expected == 0
        || process_session()? != expected
        || unsafe { WTSGetActiveConsoleSessionId() } != expected
    {
        return Err(io::Error::other(
            "The auxiliary is outside the expected console session.",
        ));
    }
    let desktop = unsafe { GetThreadDesktop(GetCurrentThreadId()) };
    let mut name = [0u16; 64];
    let mut returned = 0;
    check(unsafe {
        GetUserObjectInformationW(
            desktop,
            UOI_NAME,
            name.as_mut_ptr().cast(),
            size_of::<[u16; 64]>() as u32,
            &mut returned,
        )
    })?;
    if !name
        .into_iter()
        .take_while(|&unit| unit != 0)
        .eq("Default".encode_utf16())
    {
        return Err(io::Error::other(
            "The auxiliary is outside the Default desktop.",
        ));
    }
    Ok(())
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

fn event(id: u32, warning: bool, message: &str) {
    let message: Vec<u16> = message.encode_utf16().chain([0]).collect();
    let name = if PERSISTENT.load(Relaxed) {
        DESKTOP_SERVICE
    } else {
        SERVICE
    };
    let source = unsafe { RegisterEventSourceW(null(), name) };
    if source.is_null() {
        return;
    }
    unsafe {
        ReportEventW(
            source,
            if warning {
                EVENTLOG_WARNING_TYPE
            } else {
                EVENTLOG_INFORMATION_TYPE
            },
            0,
            id,
            null_mut(),
            1,
            0,
            &message.as_ptr(),
            null(),
        );
        DeregisterEventSource(source);
    }
}

#[cfg(test)]
mod tests {
    use super::AgentLaunches;

    #[test]
    fn prelogin_runs_once_per_console_session_across_repeated_sign_outs() {
        let mut launches = AgentLaunches::default();
        for session in [1, 2, 3] {
            assert!(launches.should_launch(session, None, true));
            launches.record(session, None);
            assert!(!launches.should_launch(session, None, true));

            // The same agent continues when the registered user signs in.
            let user = Some((0, 100 + session));
            launches.record(session, user);
            assert!(!launches.should_launch(session, user, true));
            assert!(!launches.should_launch(session, None, true));
        }
        assert!(!launches.should_launch(1, None, true));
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
