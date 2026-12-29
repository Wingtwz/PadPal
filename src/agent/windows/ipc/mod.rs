//! Resident protocol. No pipe I/O or serialization on the SDL thread.
#[cfg(feature = "ipc-probe")]
pub(crate) mod probe;

use super::{editor::Editor, service_control, tray};
use padpal_shared::windows::session::SessionUser;
use serde_json::{json, Value};
use std::{
    fs::File,
    io::{self, Read, Write},
    mem::size_of,
    os::windows::io::{AsRawHandle, FromRawHandle},
    path::{Path, PathBuf},
    process,
    ptr::null_mut,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, SyncSender},
        Arc, Mutex,
    },
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{
        LocalFree, ERROR_NO_DATA, ERROR_PIPE_CONNECTED, ERROR_PIPE_LISTENING, INVALID_HANDLE_VALUE,
    },
    Security::{
        Authorization::ConvertStringSecurityDescriptorToSecurityDescriptorW, SECURITY_ATTRIBUTES,
    },
    Storage::FileSystem::{FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_DUPLEX},
    System::{
        Pipes::*,
        RemoteDesktop::{ProcessIdToSessionId, WTSGetActiveConsoleSessionId},
    },
};

const MAX_FRAME: usize = 512 * 1024;
use crate::profile::MAX_PROFILE;
const VERSION: u64 = 2;

pub(crate) struct Status {
    pub guid: Option<String>,
    pub manual: bool,
    pub effective: bool,
    pub shift: bool,
    pub reason: Option<&'static str>,
    pub device: Option<String>,
}

#[derive(Debug, PartialEq)]
pub enum Query {
    Status,
    Devices,
    Monitor(u32),
    Capture(u32, u32),
    Apply(Box<crate::profile::Profile>, Staged),
    Validate(Box<crate::profile::Profile>),
    Rumble(u32),
}

type Pending = (Query, SyncSender<(Status, Value)>, Instant);
pub(crate) struct Queries {
    editor: Arc<Mutex<Editor>>,
    incoming: Receiver<Pending>,
    stop: Arc<AtomicBool>,
}

impl Queries {
    pub fn open_editor(&self, session: u32, owner: &str) -> io::Result<()> {
        self.editor.lock().unwrap().open(session, owner).map(|_| ())
    }

    pub fn poll(&self, snapshot: impl FnOnce(Query) -> (Status, Value)) {
        if let Ok((query, reply, deadline)) = self.incoming.try_recv() {
            if Instant::now() < deadline {
                let _ = reply.try_send(snapshot(query));
            }
        }
    }
}
impl Drop for Queries {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
    }
}

#[derive(Debug, PartialEq)]
pub(crate) struct Staged {
    expected_guid: Option<String>,
    temp: PathBuf,
    target: PathBuf,
    original: String,
}
impl Staged {
    fn prepare(path: &Path, current: &str, source: &str) -> Result<Self, &'static str> {
        let active = crate::profile::Profile::load(path).map_err(|_| "ERR_SAVE")?;
        if active.source != current {
            return Err("ERR_CONFLICT");
        }
        let temp = path.with_file_name(format!(
            ".PadPal-{}.tmp",
            service_control::nonce().map_err(|_| "ERR_SAVE")?
        ));
        let mut file = File::create_new(&temp).map_err(|_| "ERR_SAVE")?;
        let staged = Self {
            expected_guid: None,
            temp,
            target: path.to_owned(),
            original: current.to_owned(),
        };
        let result = file
            .write_all(source.as_bytes())
            .and_then(|_| file.sync_all());
        drop(file);
        result.map_err(|_| "ERR_SAVE")?;
        Ok(staged)
    }
    // Older clients omit the field. An empty string explicitly targets no GUID.
    pub(super) fn check_gamepad(&self, guid: Option<&str>) -> Result<(), &'static str> {
        if self
            .expected_guid
            .as_deref()
            .is_some_and(|id| id != guid.unwrap_or(""))
        {
            return Err("ERR_CONFLICT");
        }
        Ok(())
    }

    pub(super) fn commit(self) -> Result<(), &'static str> {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::{FILE_SHARE_DELETE, FILE_SHARE_READ};
        let file = File::options()
            .read(true)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_DELETE)
            .open(&self.target)
            .map_err(|_| "ERR_SAVE")?;
        let bytes = crate::profile::read_profile(&file).map_err(|e| match e.kind() {
            io::ErrorKind::FileTooLarge => "ERR_CONFLICT",
            _ => "ERR_SAVE",
        })?;
        let source = std::str::from_utf8(&bytes).map_err(|_| "ERR_SAVE")?;
        if source.strip_prefix('\u{feff}').unwrap_or(source) != self.original {
            return Err("ERR_CONFLICT");
        }
        std::fs::rename(&self.temp, &self.target).map_err(|_| "ERR_SAVE")
    }
}
impl Drop for Staged {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.temp);
    }
}

struct Server {
    editor: Arc<Mutex<Editor>>,
    protected: bool,
    path: Option<PathBuf>,
    revision: u64,
    session: u32,
    service_owner: Option<String>,
    instance: String,
    profile: String,
    sdl: String,
    custom_sdl: Option<bool>,
    requests: SyncSender<Pending>,
    stop: Arc<AtomicBool>,
}

pub(crate) fn listen(
    manager: Option<&Path>,
    path: Option<&Path>,
    service_owner: Option<String>,
    profile: &str,
    sdl: &str,
    custom_sdl: Option<bool>,
) -> Option<Queries> {
    let editor = if service_owner.is_some() {
        Editor::installed(manager)
    } else {
        Editor::default()
    };
    start_listener(
        path,
        service_owner,
        profile,
        sdl,
        custom_sdl,
        "Agent",
        editor,
    )
}

#[cfg(feature = "ipc-probe")]
pub(super) fn listen_test(
    profile: &str,
    nonce: &str,
    custom_sdl: bool,
    path: Option<&Path>,
    editor: Editor,
) -> Option<Queries> {
    if nonce.len() != 32 || !nonce.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    start_listener(
        path,
        None,
        profile,
        "Test SDL",
        Some(custom_sdl),
        &format!("Test.{nonce}"),
        editor,
    )
}

fn start_listener(
    path: Option<&Path>,
    service_owner: Option<String>,
    profile: &str,
    sdl: &str,
    custom_sdl: Option<bool>,
    namespace: &str,
    editor: Editor,
) -> Option<Queries> {
    let mut session = 0;
    if unsafe { ProcessIdToSessionId(process::id(), &mut session) } == 0 {
        return None;
    }
    let (requests, incoming) = mpsc::sync_channel(1);
    let stop = Arc::new(AtomicBool::new(false));
    let editor = Arc::new(Mutex::new(editor));
    let mut server = Server {
        editor: editor.clone(),
        protected: service_owner.is_some() && padpal_shared::windows::service_config::automatic(),
        path: path.map(Path::to_owned),
        revision: 0,
        session,
        service_owner,
        instance: service_control::nonce().ok()?,
        profile: profile.to_owned(),
        custom_sdl,
        sdl: sdl.split(" | ").next()?.to_owned(),
        requests,
        stop: stop.clone(),
    };
    let path = format!(r"\\.\pipe\PadPal.{namespace}.{session}");
    thread::Builder::new()
        .name("manager".into())
        .spawn(move || {
            while !server.stop.load(Ordering::Acquire) {
                match server
                    .owner()
                    .and_then(|owner| server.listen_on(&owner, &path))
                {
                    Ok(()) => break,
                    Err(e) => {
                        eprintln!("Manager unavailable: {e}");
                        thread::sleep(Duration::from_secs(3));
                    }
                }
            }
        })
        .ok()?;
    Some(Queries {
        incoming,
        stop,
        editor,
    })
}

fn frame_size(prefix: [u8; 4]) -> io::Result<usize> {
    let len = u32::from_le_bytes(prefix) as usize;
    if !(1..=MAX_FRAME).contains(&len) {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(len)
}

fn operation(request: &Value) -> Result<(u64, &str), &'static str> {
    if request["version"].as_u64() != Some(VERSION) {
        return Err("ERR_VERSION");
    }
    let id = request["id"].as_u64().ok_or("ERR_REQUEST")?;
    match request["op"].as_str() {
        Some(
            op @ ("OpenEditor" | "Hello" | "Status" | "GetProfile" | "Apply" | "Validate"
            | "Devices" | "Monitor" | "RumbleTest"),
        ) => Ok((id, op)),
        _ => Err("ERR_OPERATION"),
    }
}

fn device_query(op: &str, request: &Value, selected: Option<u32>) -> Result<Query, &'static str> {
    match op {
        "Devices" => Ok(Query::Devices),
        "Monitor" | "RumbleTest" => {
            let id = request["device"]
                .as_u64()
                .and_then(|v| u32::try_from(v).ok())
                .filter(|v| *v != 0)
                .ok_or("ERR_REQUEST")?;
            if op == "Monitor" {
                Ok(Query::Monitor(id))
            } else if selected == Some(id) {
                Ok(Query::Rumble(id))
            } else {
                Err("ERR_DEVICE")
            }
        }
        _ => Ok(Query::Status),
    }
}

pub(super) fn create_pipe(path: &str, acl: &str) -> io::Result<File> {
    let name: Vec<_> = path.encode_utf16().chain([0]).collect();
    let acl: Vec<_> = acl.encode_utf16().chain([0]).collect();
    let mut sd = null_mut();
    if unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(acl.as_ptr(), 1, &mut sd, null_mut())
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    let attrs = SECURITY_ATTRIBUTES {
        nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: sd,
        bInheritHandle: 0,
    };
    let raw = unsafe {
        CreateNamedPipeW(
            name.as_ptr(),
            PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE,
            PIPE_TYPE_BYTE | PIPE_NOWAIT | PIPE_REJECT_REMOTE_CLIENTS,
            1,
            65536,
            4096,
            0,
            &attrs,
        )
    };
    let error = io::Error::last_os_error();
    unsafe { LocalFree(sd) };
    if raw == INVALID_HANDLE_VALUE {
        return Err(error);
    }

    Ok(unsafe { File::from_raw_handle(raw) })
}
impl Server {
    fn owner(&self) -> io::Result<String> {
        if let Some(expected) = &self.service_owner {
            let actual = SessionUser::query(self.session)?.sid()?;
            if &actual != expected {
                return Err(io::ErrorKind::PermissionDenied.into());
            }
            Ok(actual)
        } else {
            SessionUser::current_sid()
        }
    }

    fn listen_on(&mut self, owner: &str, path: &str) -> io::Result<()> {
        // CreateFileW also requests FILE_READ_ATTRIBUTES. No FILE_CREATE_PIPE_INSTANCE.
        // Label the pipe at medium integrity for the unelevated desktop client.
        let mut pipe = create_pipe(
            path,
            &format!("D:P(A;;GA;;;SY)(A;;GA;;;BA)(A;;0x100083;;;{owner})S:(ML;;NW;;;ME)"),
        )?;
        let raw = pipe.as_raw_handle();
        while !self.stop.load(Ordering::Acquire) {
            if unsafe { ConnectNamedPipe(raw, null_mut()) } == 0 {
                let err = io::Error::last_os_error();
                match err.raw_os_error().map(|n| n as u32) {
                    Some(ERROR_PIPE_LISTENING) => {
                        thread::sleep(Duration::from_millis(150));
                        continue;
                    }
                    Some(ERROR_PIPE_CONNECTED) => {}
                    Some(ERROR_NO_DATA) => {
                        unsafe { DisconnectNamedPipe(raw) };
                        continue;
                    }
                    _ => return Err(err),
                }
            }
            let _ = self.serve(&mut pipe, owner);
            unsafe { DisconnectNamedPipe(raw) };
        }
        Ok(())
    }

    fn authorize(&self, pipe: &File, owner: &str) -> io::Result<()> {
        let mut session = 0;
        let raw = pipe.as_raw_handle();
        if unsafe { GetNamedPipeClientSessionId(raw, &mut session) } == 0
            || session != self.session
            || unsafe { WTSGetActiveConsoleSessionId() } != session
            || !tray::session_is_unlocked()
            || !tray::input_desktop_is_default()
            || super::session_user::pipe_client_sid(raw, session)? != owner
            || (self.service_owner.is_some() && self.owner()? != owner)
        {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        Ok(())
    }

    // PIPE_NOWAIT keeps stalled clients bounded, including partial frames and slow readers.
    fn transfer(
        &self,
        mut count: usize,
        mut step: impl FnMut(usize) -> io::Result<usize>,
    ) -> io::Result<()> {
        let deadline = Instant::now() + Duration::from_secs(4);
        let mut offset = 0;
        while count != 0 {
            if self.stop.load(Ordering::Acquire) || Instant::now() >= deadline {
                return Err(io::ErrorKind::TimedOut.into());
            }
            match step(offset) {
                Ok(0) => {}
                Ok(n) => {
                    count -= n;
                    offset += n;
                    continue;
                }
                Err(e) if e.raw_os_error() == Some(ERROR_NO_DATA as i32) => {}
                Err(e) => return Err(e),
            }
            thread::sleep(Duration::from_millis(25));
        }
        Ok(())
    }

    fn read_exact(&self, pipe: &mut File, data: &mut [u8]) -> io::Result<()> {
        self.transfer(data.len(), |offset| {
            // File::read can return zero for both an empty nonblocking pipe
            // and a disconnect. Peek preserves the native disconnect error.
            let mut available = 0;
            if unsafe {
                PeekNamedPipe(
                    pipe.as_raw_handle(),
                    null_mut(),
                    0,
                    null_mut(),
                    &mut available,
                    null_mut(),
                )
            } == 0
            {
                return Err(io::Error::last_os_error());
            }
            if available == 0 {
                return Ok(0);
            }
            pipe.read(&mut data[offset..])
        })
    }

    fn serve(&mut self, pipe: &mut File, owner: &str) -> io::Result<()> {
        let mut selected = None;
        loop {
            let mut prefix = [0; 4];
            self.read_exact(pipe, &mut prefix)?;
            let mut data = vec![0; frame_size(prefix)?];
            self.read_exact(pipe, &mut data)?;
            self.authorize(pipe, owner)?;
            let request: Value = serde_json::from_slice(&data)?;
            let can_apply = self.path.is_some() && self.editor.lock().unwrap().owns(pipe);
            let mut result = json!({"version":VERSION,"id":request["id"].as_u64(),"instance":self.instance,
                "profileFallback":self.service_owner.is_some() && self.path.is_none(),"editor":true,"revision":self.revision,"apply":can_apply,"managedEditor":self.editor.lock().unwrap().available(),"protectedDesktops":self.protected,"pid":process::id(),"agent":super::APP_VERSION,"sdl":self.sdl,"customSdl":self.custom_sdl,
                "mode":if self.service_owner.is_some(){"service"}else{"manual"},"result":"OK"});
            if request["op"] == "Hello" && self.service_owner.is_some() {
                result["unsafeCustomSdl"] = json!(service_control::unsafe_custom_sdl());
            }
            match operation(&request) {
                Err(code) => result["result"] = json!(code),
                Ok((_, "OpenEditor")) => {
                    match self.editor.lock().unwrap().open(self.session, owner) {
                        Ok(pid) => result["data"] = json!(pid),
                        Err(_) => result["result"] = json!("ERR_EDITOR"),
                    }
                }
                Ok((_, "GetProfile")) => {
                    if self.profile.len() > MAX_PROFILE {
                        result["result"] = json!("ERR_PROFILE_SIZE")
                    } else {
                        result["profile"] = serde_json::from_str(&self.profile)?
                    }
                }
                Ok((_, "Apply"))
                    if request["instance"] != self.instance
                        || request["revision"] != self.revision =>
                {
                    result["result"] = json!("ERR_CONFLICT")
                }
                Ok((_, "Apply")) if !can_apply => result["result"] = json!("ERR_EDITOR"),
                Ok((_, op)) => match if op == "Validate" || op == "Apply" {
                    // Preserve duplicate keys until they reach the production parser.
                    match request["draft"]
                        .as_str()
                        .ok_or_else(|| "Missing draft.".to_string())
                        .and_then(crate::profile::Profile::parse)
                    {
                        Ok(profile) if op == "Apply" => match self.path.as_deref() {
                            None => Err("ERR_OPERATION"),
                            Some(path)
                                if self.service_owner.is_some()
                                    && service_control::check_save_path(path).is_err() =>
                            {
                                Err("ERR_SAVE")
                            }
                            Some(path) => Staged::prepare(path, &self.profile, &profile.source)
                                .map(|mut file| {
                                    file.expected_guid =
                                        request["guid"].as_str().map(str::to_owned);
                                    Query::Apply(Box::new(profile), file)
                                }),
                        },
                        Ok(profile) => Ok(Query::Validate(Box::new(profile))),
                        Err(error) => {
                            result["error"] = json!(error.chars().take(500).collect::<String>());
                            Err("ERR_PROFILE")
                        }
                    }
                } else {
                    device_query(op, &request, selected)
                } {
                    Err(code) => result["result"] = json!(code),
                    Ok(mut query) => {
                        let monitored = if let Query::Monitor(id) = query {
                            if request["capture"] == true {
                                let mut pid = 0;
                                if unsafe {
                                    GetNamedPipeClientProcessId(pipe.as_raw_handle(), &mut pid)
                                } == 0
                                    || pid == 0
                                {
                                    return Err(io::Error::last_os_error());
                                }
                                query = Query::Capture(id, pid);
                            }
                            Some(id)
                        } else {
                            None
                        };
                        if query == Query::Status {
                            selected = None;
                        }
                        let applying = if let Query::Apply(candidate, _) = &query {
                            self.authorize(pipe, owner)?;
                            if !self.editor.lock().unwrap().owns(pipe) {
                                return Err(io::ErrorKind::PermissionDenied.into());
                            }
                            Some(candidate.source.clone())
                        } else {
                            None
                        };
                        let (tx, rx) = mpsc::sync_channel(1);
                        self.requests
                            .try_send((query, tx, Instant::now() + Duration::from_millis(750)))
                            .map_err(|_| io::ErrorKind::WouldBlock)?;
                        let (status, data) = if applying.is_some() {
                            rx.recv().map_err(|_| mpsc::RecvTimeoutError::Disconnected)
                        } else {
                            rx.recv_timeout(Duration::from_secs(1))
                        }
                        .map_err(|_| io::ErrorKind::TimedOut)?;
                        if let Some(source) = applying {
                            result["result"] = json!(data.as_str().unwrap_or("ERR_SAVE"));
                            if data == "OK" {
                                self.profile = source;
                                self.revision += 1;
                                result["revision"] = json!(self.revision);
                            }
                        }
                        result["status"] = json!({"manual":status.manual,"effective":status.effective,"shift":status.shift,
                        "suspended":status.reason.is_some(),"reason":status.reason,"device":status.device,"guid":status.guid});
                        if let Some(id) = monitored {
                            selected = (!data.is_null()).then_some(id);
                        }
                        result["data"] = data;
                    }
                },
            }
            self.authorize(pipe, owner)?;
            let mut bytes = serde_json::to_vec(&result)?;
            if bytes.len() > MAX_FRAME {
                result.as_object_mut().unwrap().remove("profile");
                result.as_object_mut().unwrap().remove("data");
                result["result"] = json!("ERR_PROFILE_SIZE");
                bytes = serde_json::to_vec(&result)?;
            }
            self.send_bytes(pipe, &bytes)?;
        }
    }
    fn send_bytes(&self, mut pipe: &File, bytes: &[u8]) -> io::Result<()> {
        let prefix = (bytes.len() as u32).to_le_bytes();
        self.transfer(4, |offset| pipe.write(&prefix[offset..]))?;
        self.transfer(bytes.len(), |offset| pipe.write(&bytes[offset..]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn atomic_replace_preserves_the_original_on_conflict_or_sharing_failure() {
        use crate::profile::Profile;
        use std::os::windows::fs::OpenOptionsExt;
        let path = std::env::temp_dir().join(format!("{}.json", service_control::nonce().unwrap()));
        let base = include_str!("../../../../profiles/Base.json");
        let candidate = base.replace("Enter", "Esc");
        std::fs::write(&path, base).unwrap();
        let staged = Staged::prepare(&path, base, &candidate).unwrap();
        let temp = staged.temp.clone();
        let lock = File::options()
            .read(true)
            .share_mode(1)
            .open(&path)
            .unwrap();
        assert_eq!(staged.commit(), Err("ERR_SAVE"));
        assert!(!temp.exists());
        drop(lock);
        assert_eq!(Profile::load(&path).unwrap().source, base);
        let staged = Staged::prepare(&path, base, &candidate).unwrap();
        let oversized = vec![b' '; MAX_PROFILE + 1];
        std::fs::write(&path, &oversized).unwrap();
        assert_eq!(staged.commit(), Err("ERR_CONFLICT"));
        assert_eq!(std::fs::read(&path).unwrap(), oversized);
        std::fs::write(&path, base).unwrap();
        let staged = Staged::prepare(&path, base, &candidate).unwrap();
        std::fs::write(&path, format!("{base} ")).unwrap();
        assert_eq!(staged.commit(), Err("ERR_CONFLICT"));
        assert_eq!(
            Staged::prepare(&path, base, &candidate),
            Err("ERR_CONFLICT")
        );
        assert_eq!(std::fs::read_to_string(&path).unwrap(), format!("{base} "));
        Staged::prepare(&path, &format!("{base} "), &candidate)
            .unwrap()
            .commit()
            .unwrap();
        assert_eq!(Profile::load(&path).unwrap().source, candidate);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    #[ignore = "requires an unlocked Windows console session"]
    fn reconnect_after_client_close() {
        use std::{fs::OpenOptions, os::windows::fs::OpenOptionsExt};
        use windows_sys::Win32::Storage::FileSystem::{
            SECURITY_IDENTIFICATION, SECURITY_SQOS_PRESENT,
        };
        let mut session = 0;
        assert_ne!(
            unsafe { ProcessIdToSessionId(process::id(), &mut session) },
            0
        );
        let instance = service_control::nonce().unwrap();
        let name = format!(r"\\.\pipe\PadPal.Test.{instance}");
        let (requests, incoming) = mpsc::sync_channel(1);
        let stop = Arc::new(AtomicBool::new(false));
        let queries = Queries {
            editor: Arc::default(),
            incoming,
            stop: stop.clone(),
        };
        let profile = json!({"version":1,"name":"ñ".repeat(70000)}).to_string();
        let mut server = Server {
            editor: Arc::default(),
            protected: false,
            path: Some(std::env::temp_dir().join(format!("{instance}.json"))),
            revision: 0,
            session,
            service_owner: None,
            instance: instance.clone(),
            profile: profile.clone(),
            sdl: "SDL test".into(),
            custom_sdl: None,
            requests,
            stop: stop.clone(),
        };
        let path = name.clone();
        let worker = thread::spawn(move || server.listen_on(&server.owner()?, &path));
        let responder = thread::spawn(move || {
            while !queries.stop.load(Ordering::Acquire) {
                queries.poll(|_| {
                    (
                        Status {
                            guid: None,
                            manual: true,
                            effective: false,
                            shift: false,
                            reason: Some("foreground"),
                            device: None,
                        },
                        Value::Null,
                    )
                });
                thread::sleep(Duration::from_millis(10));
            }
        });
        for _ in 0..2 {
            let start = Instant::now();
            let mut pipe = loop {
                match OpenOptions::new()
                    .access_mode(0x100003)
                    .security_qos_flags(SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION)
                    .open(&name)
                {
                    Ok(pipe) => break pipe,
                    Err(_) if start.elapsed() < Duration::from_secs(1) => {
                        thread::sleep(Duration::from_millis(20))
                    }
                    Err(error) => panic!("connect: {error}"),
                }
            };
            for (id, op) in [
                "Hello",
                "GetProfile",
                "Validate",
                "Validate",
                "Validate",
                "Status",
                "Apply",
                "Apply",
                "GetProfile",
            ]
            .iter()
            .enumerate()
            {
                let draft = match id {
                    2 | 7 => include_str!("../../../../profiles/Base.json").replace("Enter", "Esc"),
                    3 => include_str!("../../../../profiles/Base.json").replace("Enter", "BadKey"),
                    _ => " ".repeat(if id == 4 { MAX_PROFILE + 1 } else { 0 }),
                };
                let request =
                    serde_json::to_vec(&json!({"version":VERSION,"id":id,"op":op,"draft":draft,"instance":instance,"revision":if id==7 {0}else{1}}))
                        .unwrap();
                pipe.write_all(&(request.len() as u32).to_le_bytes())
                    .unwrap();
                pipe.write_all(&request).unwrap();
                let mut prefix = [0; 4];
                pipe.read_exact(&mut prefix).unwrap();
                let mut data = vec![0; frame_size(prefix).unwrap()];
                pipe.read_exact(&mut data).unwrap();
                let reply: Value = serde_json::from_slice(&data).unwrap();
                assert_eq!(reply["instance"], instance);
                assert_eq!(reply["id"], id);
                match *op {
                    "GetProfile" => assert_eq!(reply["profile"].to_string(), profile),
                    "Validate" => {
                        assert_eq!(reply["result"], if id == 2 { "OK" } else { "ERR_PROFILE" });
                        assert_eq!(reply["revision"], 0);
                    }
                    "Apply" => assert_eq!(
                        reply["result"],
                        if id == 7 {
                            "ERR_EDITOR"
                        } else {
                            "ERR_CONFLICT"
                        }
                    ),
                    _ => assert_eq!(reply["status"]["reason"], "foreground"),
                }
                thread::sleep(Duration::from_millis(50));
            }
        }
        stop.store(true, Ordering::Release);
        worker.join().unwrap().unwrap();
        responder.join().unwrap();
    }
    #[test]
    fn limits_before_allocation() {
        for n in [0, u32::MAX, MAX_FRAME as u32 + 1] {
            assert!(frame_size(n.to_le_bytes()).is_err())
        }
        assert_eq!(
            frame_size((MAX_FRAME as u32).to_le_bytes()).unwrap(),
            MAX_FRAME
        );
    }
    #[test]
    fn vibration_requires_matching_monitor() {
        for id in [json!(0), json!(-1), json!(4294967296u64), Value::Null] {
            assert_eq!(
                device_query("Monitor", &json!({"device":id}), None),
                Err("ERR_REQUEST")
            );
        }
        let req = json!({"device":7});
        assert_eq!(device_query("RumbleTest", &req, None), Err("ERR_DEVICE"));
        assert_eq!(device_query("RumbleTest", &req, Some(8)), Err("ERR_DEVICE"));
        assert_eq!(
            device_query("RumbleTest", &req, Some(7)),
            Ok(Query::Rumble(7))
        );
    }
    #[test]
    fn supported_operations() {
        for op in [
            "Hello",
            "OpenEditor",
            "Status",
            "GetProfile",
            "Validate",
            "Apply",
            "Monitor",
            "Devices",
            "RumbleTest",
        ] {
            let req = json!({"version":VERSION,"id":23,"op":op});
            assert_eq!(operation(&req), Ok((23, op)));
        }
        assert_eq!(
            operation(&json!({"version":0,"id":1,"op":"Hello"})),
            Err("ERR_VERSION")
        );
        assert_eq!(
            operation(&json!({"version":VERSION,"id":1,"op":"Run"})),
            Err("ERR_OPERATION")
        );
        assert!(operation(&json!({"version":VERSION,"op":"Status"})).is_err());
    }
}
