mod shortcut;
use super::{
    event_log::event, exe_name, integrity::foreground_pid, output::send_input,
    tray::input_desktop_is,
};
use padpal_shared::windows::session::SessionUser;
use shortcut::ShiftShortcut;
use std::{
    collections::HashMap,
    fs::File,
    io::{self, Read, Write},
    mem::size_of,
    os::windows::{
        ffi::OsStrExt,
        io::{AsRawHandle, FromRawHandle},
    },
    ptr::{null, null_mut},
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{
        CloseHandle, SetHandleInformation, HANDLE, HANDLE_FLAG_INHERIT, WAIT_OBJECT_0, WAIT_TIMEOUT,
    },
    Security::SECURITY_ATTRIBUTES,
    System::{
        Pipes::CreatePipe,
        Threading::{
            CreateEventW, CreateProcessW, DeleteProcThreadAttributeList,
            InitializeProcThreadAttributeList, SetEvent, TerminateProcess,
            UpdateProcThreadAttribute, WaitForSingleObject, CREATE_NO_WINDOW,
            EXTENDED_STARTUPINFO_PRESENT, PROCESS_INFORMATION, PROC_THREAD_ATTRIBUTE_HANDLE_LIST,
            STARTUPINFOEXW,
        },
    },
    UI::Input::KeyboardAndMouse::{
        INPUT, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP,
        MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP,
        MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP, MOUSEINPUT,
    },
};

use windows_sys::Win32::UI::WindowsAndMessaging::{
    MsgWaitForMultipleObjectsEx, PeekMessageW, MSG, MWMO_INPUTAVAILABLE, PM_NOREMOVE,
    PM_QS_SENDMESSAGE, QS_SENDMESSAGE,
};

const FRAME_LEN: usize = 5 * size_of::<u32>();
const PACKET_LEN: usize = 1 + 2 * FRAME_LEN;
// Output packets start with their input count (1 or 2). The shortcut is
// fixed at startup. Neither control message accepts a key or other payload.
const SHIFT_OFF: u8 = 0x80;
const SHIFT_POLL: u8 = 0x81;

struct Process(HANDLE);

impl Drop for Process {
    fn drop(&mut self) {
        unsafe {
            if WaitForSingleObject(self.0, 100) != WAIT_OBJECT_0 {
                TerminateProcess(self.0, 1);
            }
            CloseHandle(self.0);
        }
    }
}

struct Attributes(Vec<usize>);

impl Drop for Attributes {
    fn drop(&mut self) {
        unsafe { DeleteProcThreadAttributeList(self.0.as_mut_ptr().cast()) };
    }
}

pub(super) struct Emitter {
    // Drop the request pipe before Process so the child sees EOF and can clean up.
    requests: Option<File>,
    responses: File,
    completion: super::KernelHandle,
    process: Process,
    polling_shift: bool,
}

impl Emitter {
    pub(super) fn start(shortcut: Option<u16>) -> io::Result<Self> {
        let (child_read, mut requests) = pipe()?;
        let (responses, child_write) = pipe()?;
        requests.write_all(&shortcut.unwrap_or_default().to_le_bytes())?;
        for file in [&requests, &responses] {
            check(unsafe { SetHandleInformation(file.as_raw_handle(), HANDLE_FLAG_INHERIT, 0) })?;
        }
        let attributes = SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: null_mut(),
            bInheritHandle: 1,
        };
        let completion = unsafe { CreateEventW(&attributes, 0, 0, null()) };
        if completion.is_null() {
            return Err(io::Error::last_os_error());
        }
        let completion = super::KernelHandle(completion);
        let handles = [
            child_read.as_raw_handle(),
            child_write.as_raw_handle(),
            completion.0,
        ];
        let mut bytes = 0;
        unsafe { InitializeProcThreadAttributeList(null_mut(), 1, 0, &mut bytes) };
        let mut storage = vec![0usize; bytes.div_ceil(size_of::<usize>())];
        check(unsafe {
            InitializeProcThreadAttributeList(storage.as_mut_ptr().cast(), 1, 0, &mut bytes)
        })?;
        let mut attributes = Attributes(storage);
        let list = attributes.0.as_mut_ptr().cast();
        check(unsafe {
            UpdateProcThreadAttribute(
                list,
                0,
                PROC_THREAD_ATTRIBUTE_HANDLE_LIST as usize,
                handles.as_ptr().cast(),
                size_of::<[HANDLE; 3]>(),
                null_mut(),
                null_mut(),
            )
        })?;
        let exe = std::env::current_exe()?;
        let application: Vec<_> = exe.as_os_str().encode_wide().chain([0]).collect();
        let mut command: Vec<_> = "\""
            .encode_utf16()
            .chain(exe.as_os_str().encode_wide())
            .chain(
                format!(
                    "\" --winlogon-emitter {} {} {}",
                    handles[0] as usize, handles[1] as usize, handles[2] as usize
                )
                .encode_utf16(),
            )
            .chain([0])
            .collect();
        let mut desktop: Vec<_> = r"winsta0\Winlogon".encode_utf16().chain([0]).collect();
        let mut startup = STARTUPINFOEXW::default();
        startup.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
        startup.StartupInfo.lpDesktop = desktop.as_mut_ptr();
        startup.lpAttributeList = list;
        let mut process = PROCESS_INFORMATION::default();
        check(unsafe {
            CreateProcessW(
                application.as_ptr(),
                command.as_mut_ptr(),
                null(),
                null(),
                1,
                CREATE_NO_WINDOW | EXTENDED_STARTUPINFO_PRESENT,
                null(),
                null(),
                &startup.StartupInfo,
                &mut process,
            )
        })?;
        unsafe { CloseHandle(process.hThread) };
        drop(child_read);
        drop(child_write);
        let mut emitter = Self {
            requests: Some(requests),
            responses,
            completion,
            process: Process(process.hProcess),
            polling_shift: false,
        };
        if emitter.response(500)? != 0xff {
            return Err(io::Error::other("Unexpected Winlogon emitter handshake."));
        }
        Ok(emitter)
    }

    pub(super) fn is_alive(&self) -> bool {
        self.requests.is_some()
            && unsafe { WaitForSingleObject(self.process.0, 0) } != WAIT_OBJECT_0
    }

    pub(super) fn send(&mut self, inputs: &[INPUT]) -> u32 {
        let Some(packet) = encode(inputs) else {
            return 0;
        };
        self.exchange(&packet, inputs.len() as u8).into()
    }

    pub(super) fn shift_active(&mut self, enabled: bool) -> bool {
        if !enabled && !self.polling_shift {
            return false;
        }
        self.polling_shift = enabled;
        let mut packet = [0; PACKET_LEN];
        packet[0] = if enabled { SHIFT_POLL } else { SHIFT_OFF };
        self.exchange(&packet, u8::from(enabled)) == 1
    }

    fn exchange(&mut self, packet: &[u8; PACKET_LEN], max: u8) -> u8 {
        let Some(requests) = self.requests.as_mut() else {
            return 0;
        };
        let result = requests.write_all(packet).and_then(|_| self.response(100));
        match result {
            Ok(value) if value <= max => value,
            result => {
                self.requests = None;
                let reason = result
                    .err()
                    .map_or_else(|| "invalid response".into(), |e| e.to_string());
                event(
                    149,
                    true,
                    &format!("Winlogon emitter request failed: {reason}"),
                );
                0
            }
        }
    }

    fn response(&mut self, timeout_ms: u32) -> io::Result<u8> {
        wait_for_reply(&[self.completion.0, self.process.0], timeout_ms)?;
        let mut byte = [0];
        self.responses.read_exact(&mut byte)?;
        Ok(byte[0])
    }
}

// SendInput may depend on a sent callback to the Default hook on this thread.
// Service sent messages without consuming posted UI work or extending the deadline.
fn wait_for_reply(handles: &[HANDLE; 2], timeout_ms: u32) -> io::Result<()> {
    let deadline = Instant::now() + Duration::from_millis(timeout_ms.into());
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        let ms = remaining.as_nanos().div_ceil(1_000_000) as u32;
        match unsafe {
            MsgWaitForMultipleObjectsEx(
                2,
                handles.as_ptr(),
                ms,
                QS_SENDMESSAGE,
                MWMO_INPUTAVAILABLE,
            )
        } {
            WAIT_OBJECT_0 => return Ok(()),
            value if value == WAIT_OBJECT_0 + 1 => {
                return Err(io::Error::other("Winlogon emitter exited."));
            }
            value if value == WAIT_OBJECT_0 + 2 && ms > 0 => unsafe {
                PeekMessageW(
                    &mut MSG::default(),
                    null_mut(),
                    0,
                    0,
                    PM_NOREMOVE | PM_QS_SENDMESSAGE,
                );
            },
            value if value == WAIT_TIMEOUT || value == WAIT_OBJECT_0 + 2 => {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    format!("Winlogon emitter did not respond in {timeout_ms} ms."),
                ));
            }
            _ => return Err(io::Error::last_os_error()),
        }
    }
}

pub fn run(request: usize, response: usize, completion: usize) -> Result<(), String> {
    if SessionUser::current_sid().as_deref().ok() != Some("S-1-5-18")
        || request == 0
        || response == 0
        || request == response
        || completion == 0
        || completion == request
        || completion == response
    {
        return Err("The Winlogon emitter requires LocalSystem and private pipe handles.".into());
    }
    // The handles are inherited directly from the agent.
    let requests = unsafe { File::from_raw_handle(request as HANDLE) };
    let responses = unsafe { File::from_raw_handle(response as HANDLE) };
    let completion = super::KernelHandle(completion as HANDLE);
    serve(requests, responses, completion.0).map_err(|error| error.to_string())
}

fn serve(mut requests: File, mut responses: File, completion: HANDLE) -> io::Result<()> {
    let mut binding = [0; 2];
    requests.read_exact(&mut binding)?;
    let mut shortcut = ShiftShortcut::new(u16::from_le_bytes(binding))?;
    respond(&mut responses, completion, 0xff)?;
    let mut packet = [0; PACKET_LEN];
    let mut pid = None;
    let mut foreground = None;
    let mut held = HeldInput::default();
    loop {
        match requests.read_exact(&mut packet) {
            Ok(()) => {}
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::UnexpectedEof | io::ErrorKind::BrokenPipe
                ) =>
            {
                return Ok(())
            }
            Err(error) => return Err(error),
        }
        let current = foreground_pid();
        if pid != Some(current) {
            pid = Some(current);
            foreground = exe_name(current);
        }
        let winlogon = input_desktop_is("Winlogon");
        let unlock = winlogon && matches!(foreground.as_deref(), Some("logonui.exe" | "osk.exe"));
        if let Some(poll) = shift_request(&packet) {
            let active = shortcut.update(poll && unlock, &mut held);
            respond(&mut responses, completion, active.into())?;
            continue;
        }
        let Some((inputs, len)) = decode(&packet) else {
            return Err(io::Error::other("Invalid Winlogon input packet."));
        };
        let inputs = &inputs[..len];
        if !unlock || inputs.iter().any(|i| shortcut.matches_output(i)) {
            shortcut.release();
        }
        let allowed = unlock || (winlogon && foreground.as_deref() == Some("consent.exe"));
        let sent = if allowed { held.send(inputs) } else { 0 };
        respond(&mut responses, completion, sent as u8)?;
    }
}

fn shift_request(packet: &[u8; PACKET_LEN]) -> Option<bool> {
    (matches!(packet[0], SHIFT_OFF | SHIFT_POLL) && packet[1..].iter().all(|&b| b == 0))
        .then_some(packet[0] == SHIFT_POLL)
}

#[derive(Default)]
struct HeldInput(HashMap<u32, INPUT>);

impl HeldInput {
    fn send(&mut self, inputs: &[INPUT]) -> u32 {
        let sent = send_input(inputs);
        for input in &inputs[..sent as usize] {
            self.observe(*input);
        }
        sent
    }

    fn observe(&mut self, mut input: INPUT) {
        let (id, released) = match input.r#type {
            INPUT_KEYBOARD => {
                let mut key = unsafe { input.Anonymous.ki };
                let id = (u32::from(key.wVk) << 1) | (key.dwFlags & KEYEVENTF_EXTENDEDKEY);
                let released = key.dwFlags & KEYEVENTF_KEYUP != 0;
                key.dwFlags |= KEYEVENTF_KEYUP;
                input.Anonymous.ki = key;
                (id, released)
            }
            INPUT_MOUSE => {
                let flags = unsafe { input.Anonymous.mi.dwFlags };
                let (up, id) = match flags {
                    MOUSEEVENTF_LEFTDOWN | MOUSEEVENTF_LEFTUP => (MOUSEEVENTF_LEFTUP, 0x20000),
                    MOUSEEVENTF_RIGHTDOWN | MOUSEEVENTF_RIGHTUP => (MOUSEEVENTF_RIGHTUP, 0x20001),
                    MOUSEEVENTF_MIDDLEDOWN | MOUSEEVENTF_MIDDLEUP => {
                        (MOUSEEVENTF_MIDDLEUP, 0x20002)
                    }
                    _ => return,
                };
                input.Anonymous.mi = MOUSEINPUT {
                    dwFlags: up,
                    ..Default::default()
                };
                (id, flags == up)
            }
            _ => return,
        };
        if released {
            self.0.remove(&id);
        } else {
            self.0.insert(id, input);
        }
    }
}

impl Drop for HeldInput {
    fn drop(&mut self) {
        if self.0.is_empty() || !input_desktop_is("Winlogon") {
            return;
        }
        let releases: Vec<_> = self.0.values().copied().collect();
        send_input(&releases);
    }
}

fn respond(pipe: &mut File, event: HANDLE, value: u8) -> io::Result<()> {
    pipe.write_all(&[value])?;
    check(unsafe { SetEvent(event) })
}

fn encode(inputs: &[INPUT]) -> Option<[u8; PACKET_LEN]> {
    if !(1..=2).contains(&inputs.len()) {
        return None;
    }
    let mut packet = [0; PACKET_LEN];
    packet[0] = inputs.len() as u8;
    let (frames, _) = packet[1..].as_chunks_mut::<FRAME_LEN>();
    for (input, frame) in inputs.iter().zip(frames) {
        let words = match input.r#type {
            INPUT_MOUSE => {
                let data = unsafe { input.Anonymous.mi };
                [
                    INPUT_MOUSE,
                    data.dwFlags,
                    data.dx as u32,
                    data.dy as u32,
                    data.mouseData,
                ]
            }
            INPUT_KEYBOARD => {
                let data = unsafe { input.Anonymous.ki };
                [
                    INPUT_KEYBOARD,
                    data.dwFlags,
                    u32::from(data.wVk),
                    u32::from(data.wScan),
                    0,
                ]
            }
            _ => return None,
        };
        let (fields, _) = frame.as_chunks_mut::<4>();
        for (field, word) in fields.iter_mut().zip(words) {
            *field = word.to_le_bytes();
        }
    }
    Some(packet)
}

fn decode(packet: &[u8; PACKET_LEN]) -> Option<([INPUT; 2], usize)> {
    let len = usize::from(packet[0]);
    if !(1..=2).contains(&len) {
        return None;
    }
    let mut inputs = [INPUT::default(); 2];
    let (frames, _) = packet[1..].as_chunks::<FRAME_LEN>();
    for (input, frame) in inputs[..len].iter_mut().zip(frames) {
        let (fields, _) = frame.as_chunks::<4>();
        let word = |index: usize| u32::from_le_bytes(fields[index]);
        input.r#type = word(0);
        match input.r#type {
            INPUT_MOUSE => {
                input.Anonymous.mi = MOUSEINPUT {
                    dwFlags: word(1),
                    dx: word(2) as i32,
                    dy: word(3) as i32,
                    mouseData: word(4),
                    ..Default::default()
                }
            }
            INPUT_KEYBOARD => {
                input.Anonymous.ki = KEYBDINPUT {
                    dwFlags: word(1),
                    wVk: u16::try_from(word(2)).ok()?,
                    wScan: u16::try_from(word(3)).ok()?,
                    ..Default::default()
                }
            }
            _ => return None,
        }
    }
    Some((inputs, len))
}

fn pipe() -> io::Result<(File, File)> {
    let mut read = null_mut();
    let mut write = null_mut();
    let attributes = SECURITY_ATTRIBUTES {
        nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: null_mut(),
        bInheritHandle: 1,
    };
    check(unsafe { CreatePipe(&mut read, &mut write, &attributes, 0) })?;
    Ok(unsafe { (File::from_raw_handle(read), File::from_raw_handle(write)) })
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
    use super::*;

    #[test]
    fn shortcut_requests_accept_no_payload_and_never_decode_as_output() {
        for opcode in [SHIFT_OFF, SHIFT_POLL] {
            let mut packet = [0; PACKET_LEN];
            packet[0] = opcode;
            assert_eq!(shift_request(&packet), Some(opcode == SHIFT_POLL));
            assert!(decode(&packet).is_none());
            for index in 1..PACKET_LEN {
                packet[index] = 0x41;
                assert!(shift_request(&packet).is_none());
                packet[index] = 0;
            }
        }
        assert!(shift_request(&[0; PACKET_LEN]).is_none());
    }

    #[test]
    fn private_pipe_disarms_on_default_and_rejects_rebinding() {
        let (reader, mut requests) = pipe().unwrap();
        let (mut responses, writer) = pipe().unwrap();
        let completion = super::super::KernelHandle(unsafe { CreateEventW(null(), 0, 0, null()) });
        assert!(!completion.0.is_null());
        let event = completion.0 as usize;
        std::thread::scope(|scope| {
            let child = scope.spawn(move || serve(reader, writer, event as HANDLE));
            let mut receive = || {
                assert_eq!(
                    unsafe { WaitForSingleObject(completion.0, 2000) },
                    WAIT_OBJECT_0
                );
                let mut reply = [0];
                responses.read_exact(&mut reply).unwrap();
                reply[0]
            };
            requests.write_all(&0x87u16.to_le_bytes()).unwrap();
            assert_eq!(receive(), 0xff);
            let mut packet = [0; PACKET_LEN];
            for opcode in [SHIFT_POLL, SHIFT_POLL, SHIFT_OFF] {
                packet[0] = opcode;
                requests.write_all(&packet).unwrap();
                assert_eq!(receive(), 0);
            }
            packet[0] = SHIFT_POLL;
            packet[1] = 0x41;
            requests.write_all(&packet).unwrap();
            drop(requests);
            assert!(child.join().unwrap().is_err());
        });
    }

    #[test]
    fn reply_wait_services_sent_messages_and_preserves_posted_messages() {
        use windows_sys::{
            core::w,
            Win32::UI::WindowsAndMessaging::{
                CreateWindowExW, DestroyWindow, PostMessageW, SendMessageTimeoutW, HWND_MESSAGE,
                PM_REMOVE, SMTO_ABORTIFHUNG, WM_APP, WM_NULL,
            },
        };
        unsafe {
            let hwnd = CreateWindowExW(
                0,
                w!("STATIC"),
                null(),
                0,
                0,
                0,
                0,
                0,
                HWND_MESSAGE,
                null_mut(),
                null_mut(),
                null(),
            );
            assert!(!hwnd.is_null());
            let reply = super::super::KernelHandle(CreateEventW(null(), 0, 0, null()));
            let exit = super::super::KernelHandle(CreateEventW(null(), 0, 0, null()));
            let handles = [reply.0, exit.0];
            assert!(!reply.0.is_null() && !exit.0.is_null());
            assert_ne!(PostMessageW(hwnd, WM_APP, 0, 0), 0);
            let target = hwnd as usize;
            let completion = reply.0 as usize;
            let sender = std::thread::spawn(move || {
                let sent = SendMessageTimeoutW(
                    target as _,
                    WM_NULL,
                    0,
                    0,
                    SMTO_ABORTIFHUNG,
                    1000,
                    null_mut(),
                );
                SetEvent(completion as _);
                sent
            });
            let result = wait_for_reply(&handles, 2000);
            let sent = sender.join().unwrap();
            let posted = PeekMessageW(&mut MSG::default(), hwnd, WM_APP, WM_APP, PM_REMOVE);
            DestroyWindow(hwnd);
            result.unwrap();
            assert_ne!(sent, 0);
            assert_ne!(posted, 0);
            assert_eq!(
                wait_for_reply(&handles, 10).unwrap_err().kind(),
                io::ErrorKind::TimedOut
            );
            SetEvent(exit.0);
            assert!(wait_for_reply(&handles, 100)
                .unwrap_err()
                .to_string()
                .contains("exited"));
        }
    }

    #[test]
    fn pipe_packets_preserve_input_values_and_reject_invalid_counts() {
        let inputs = [
            super::super::output::mouse(1, -27, 8, 0),
            INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: windows_sys::Win32::UI::Input::KeyboardAndMouse::INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: 0x1b,
                        dwFlags: KEYEVENTF_KEYUP,
                        ..Default::default()
                    },
                },
            },
        ];
        let packet = encode(&inputs).unwrap();
        // Pin the wire layout independently of the decoder: count, mouse, keyboard.
        let mut expected = [0u8; 41];
        expected[0] = 2;
        expected[5] = 1;
        expected[9..13].copy_from_slice(&(-27i32).to_le_bytes());
        expected[13] = 8;
        expected[21] = 1;
        expected[25] = 2;
        expected[29] = 0x1b;
        assert_eq!(packet, expected);
        let (decoded, count) = decode(&packet).unwrap();
        assert_eq!(count, 2);
        assert_eq!(encode(&decoded).unwrap(), packet);
        assert!(encode(&[]).is_none());
        let mut malformed = packet;
        malformed[0] = 3;
        assert!(decode(&malformed).is_none());
    }
}
