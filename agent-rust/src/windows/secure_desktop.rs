use super::{exe_name, integrity::foreground_pid, tray::input_desktop_is};
use std::{
    io,
    mem::size_of,
    ptr::{null, null_mut},
    sync::mpsc::{self, SyncSender},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
use windows_sys::{
    core::w,
    Win32::{
        System::{
            EventLog::{
                DeregisterEventSource, RegisterEventSourceW, ReportEventW,
                EVENTLOG_INFORMATION_TYPE, EVENTLOG_WARNING_TYPE,
            },
            StationsAndDesktops::{
                CloseDesktop, OpenDesktopW, SetThreadDesktop, DESKTOP_READOBJECTS,
                DESKTOP_WRITEOBJECTS,
            },
        },
        UI::Input::KeyboardAndMouse::{SendInput, INPUT},
    },
};

struct Request {
    inputs: Vec<INPUT>,
    result: SyncSender<u32>,
    expires: Instant,
}

pub(super) struct WinlogonOutput {
    sender: Option<SyncSender<Request>>,
    worker: Option<JoinHandle<()>>,
    desktop: usize,
}

impl WinlogonOutput {
    pub(super) fn start_on_winlogon(inherited: bool, target: &'static str) -> io::Result<Self> {
        Self::start_inner(inherited, Some(target))
    }

    fn start_inner(inherited: bool, target: Option<&'static str>) -> io::Result<Self> {
        let (sender, receiver) = mpsc::sync_channel::<Request>(1);
        let (ready, status) = mpsc::sync_channel(0);
        // Keep SDL and the notification window on their original desktop.
        let worker = thread::Builder::new()
            .name("Winlogon output".into())
            .spawn(move || {
                let desktop = if inherited { null_mut() } else { unsafe {
                    OpenDesktopW(
                        w!("Winlogon"),
                        0,
                        0,
                        DESKTOP_READOBJECTS | DESKTOP_WRITEOBJECTS,
                    )
                }};
                if !inherited && (desktop.is_null() || unsafe { SetThreadDesktop(desktop) } == 0) {
                    let error = io::Error::last_os_error();
                    if !desktop.is_null() {
                        unsafe { CloseDesktop(desktop) };
                    }
                    let _ = ready.send(Err(error));
                    return;
                }
                if ready.send(Ok(desktop as usize)).is_err() {
                    return;
                }
                let mut foreground = None;
                let mut process_name = None;
                let mut reported = false;
                let mut reported_skip = [false; 3];
                let mut reported_send_failure = false;
                while let Ok(request) = receiver.recv() {
                    let pid = foreground_pid();
                    if foreground != Some(pid) {
                        foreground = Some(pid);
                        process_name = exe_name(pid);
                        reported = false;
                        reported_skip = [false; 3];
                        reported_send_failure = false;
                    }
                    let skip = if Instant::now() >= request.expires {
                        Some((0, "Request expired before dispatch."))
                    } else if !input_desktop_is("Winlogon") {
                        Some((1, "Winlogon is no longer the active input desktop or could not be queried."))
                    } else if target.is_some_and(|target| process_name.as_deref() != Some(target)) || !matches!(
                        process_name.as_deref(),
                        Some("consent.exe" | "logonui.exe" | "osk.exe")
                    ) {
                        Some((2, "Foreground window was absent, unidentified, or outside the allowlist."))
                    } else {
                        None
                    };
                    let count = if let Some((reason, message)) = skip {
                        if !reported_skip[reason] {
                            reported_skip[reason] = true;
                            event(118, true, &format!(
                                "Skipped Winlogon output: {message} Foreground PID: {pid}; executable: {}.",
                                process_name.as_deref().unwrap_or("unknown")
                            ));
                        }
                        0
                    } else {
                        let requested = request.inputs.len() as u32;
                        let count = unsafe {
                            windows_sys::Win32::Foundation::SetLastError(0);
                            SendInput(
                                requested,
                                request.inputs.as_ptr(),
                                size_of::<INPUT>() as i32,
                            )
                        };
                        let error = io::Error::last_os_error().raw_os_error().unwrap_or(0);
                        if count != requested && !reported_send_failure {
                            reported_send_failure = true;
                            event(119, true, &format!(
                                "SendInput in Winlogon inserted {count}/{requested} events. Win32 error: {error}. Foreground PID: {pid}; executable: {}.",
                                process_name.as_deref().unwrap_or("unknown")
                            ));
                        }
                        count
                    };
                    if count != 0 && !reported {
                        event(112, false, "Windows accepted controller input in Winlogon.");
                        reported = true;
                    }
                    let _ = request.result.send(count);
                }
            })?;
        let desktop = status.recv().map_err(io::Error::other)??;
        Ok(Self {
            sender: Some(sender),
            worker: Some(worker),
            desktop,
        })
    }

    pub(super) fn send(&self, inputs: &[INPUT]) -> u32 {
        let (result, response) = mpsc::sync_channel(1);
        let timeout = Duration::from_millis(100);
        if self.sender.as_ref().is_some_and(|sender| {
            sender
                .try_send(Request {
                    inputs: inputs.to_vec(),
                    result,
                    expires: Instant::now() + timeout,
                })
                .is_ok()
        }) {
            response.recv_timeout(timeout).unwrap_or_default()
        } else {
            0
        }
    }
}

pub(super) fn event(id: u32, warning: bool, message: &str) {
    let message: Vec<u16> = message.encode_utf16().chain([0]).collect();
    unsafe {
        let source = RegisterEventSourceW(null(), w!("DesktopController"));
        if !source.is_null() {
            let kind = if warning {
                EVENTLOG_WARNING_TYPE
            } else {
                EVENTLOG_INFORMATION_TYPE
            };
            ReportEventW(
                source,
                kind,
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
}

impl Drop for WinlogonOutput {
    fn drop(&mut self) {
        drop(self.sender.take());
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
        if self.desktop != 0 {
            unsafe { CloseDesktop(self.desktop as _) };
        }
    }
}
