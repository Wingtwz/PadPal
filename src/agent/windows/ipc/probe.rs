//! Opt-in integration probe. Never opens SDL, the installed profile, the resident
//! mutex or the Windows output path. Apply uses a disposable file.
use crate::windows::integrity;
use crate::{
    engine::{Engine, Output},
    profile::{Control, Profile},
};
use std::{
    fs::{File, OpenOptions},
    io::{self, BufRead, BufReader, Read, Write},
    os::windows::{fs::OpenOptionsExt, io::AsRawHandle},
    process, thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{ERROR_BROKEN_PIPE, ERROR_NO_DATA, ERROR_PIPE_NOT_CONNECTED},
    Storage::FileSystem::{SECURITY_ANONYMOUS, SECURITY_SQOS_PRESENT},
    System::{Pipes::GetNamedPipeServerProcessId, RemoteDesktop::ProcessIdToSessionId},
};

/// Exercise the production server without opening SDL, the service or Windows output.
pub(crate) fn read_probe(test_name: Option<&str>) -> Result<(), String> {
    const GUID: &str = "00112233445566778899aabbccddeeff";
    let profile = Profile::parse(
        include_str!("../../../../profiles/Base.json").trim_start_matches('\u{feff}'),
    )?;
    let queries = match test_name {
        Some(name) => super::listen_test(&profile.source, name, false, None, Default::default()),
        None => {
            integrity::require_elevation()?;
            super::listen(None, None, None, &profile.source, "Test SDL", Some(false))
        }
    }
    .ok_or("IPC unavailable")?;
    let duration = if test_name.is_some() { 8 } else { 60 };
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(duration) {
        use super::Query;
        use serde_json::json;
        queries.poll(|q| (super::Status {
            guid: Some(GUID.into()),
            manual: false,
            effective: false,
            shift: false,
            reason: None,
            device: Some("Simulated G7".into()),
        },match q {
            Query::Validate(_)=>json!(["pad:misc1"]),
            Query::Devices => json!([1,2].map(|id|json!({"id":id,"name":"Simulated G7","active":id==1,"guid":if id==1 {Some(GUID)} else {None},"kind":2,"buttons":12,"axes":6,"hats":1,"mapped":[0,1],"mappedAxes":[0,1,2,3,4,5],"rumble":id==1,"missing":["pad:misc1"]}))),
            Query::Monitor(id @ (1|2))=>json!({"id":id,"pressed":[id-1],"standard":[18000,0,0,0,0,0],"raw":[id-1],"values":[18000,0,0,0,-32768,-32768],"directions":[1]}),
            Query::Rumble(1)=>json!("accepted"),
            Query::Rumble(_)=>json!("unsupported"),
            _=>serde_json::Value::Null
        }));
        thread::sleep(Duration::from_millis(15));
    }
    Ok(())
}

pub(crate) fn apply_probe(nonce: &str, pid: u32) -> Result<(), String> {
    let editor = crate::windows::editor::Editor::test_client(pid).map_err(|e| e.to_string())?;
    let base = candidate("Enter")?;
    let mut engine = Engine::new(&base);
    engine.desktop_on = false;
    let mut output = Recorder::default();
    let path = std::env::temp_dir().join(format!(
        "PadPal-{}.json",
        crate::windows::service_control::nonce().map_err(|e| e.to_string())?
    ));
    File::create_new(&path)
        .and_then(|mut f| f.write_all(base.source.as_bytes()))
        .map_err(|e| e.to_string())?;
    let result = (|| {
        let queries = super::listen_test(&base.source, nonce, true, Some(&path), editor)
            .ok_or("IPC unavailable")?;
        let mut deadline = Instant::now() + Duration::from_secs(12);
        while Instant::now() < deadline {
            queries.poll(|q| {
                let mut data = serde_json::Value::Null;
                if let super::Query::Apply(profile, staged) = q {
                    let result = staged.check_gamepad(None).and_then(|_| {
                        engine.replace(Engine::new(&profile), &mut output, || staged.commit())
                    });
                    data = serde_json::json!(result.err().unwrap_or("OK"));
                    deadline = Instant::now() + Duration::from_secs(4);
                }
                (
                    super::Status {
                        guid: None,
                        manual: engine.desktop_on,
                        effective: false,
                        shift: false,
                        reason: None,
                        device: None,
                    },
                    data,
                )
            });
            thread::sleep(Duration::from_millis(10));
        }
        if Profile::load(&path)? != engine.profile
            || engine.desktop_on
            || engine.profile != candidate("Esc")?
        {
            return Err("Persistence failure".into());
        }
        Ok(())
    })();
    std::fs::remove_file(path).map_err(|e| e.to_string())?;
    result
}

fn candidate(key: &str) -> Result<Profile, String> {
    if key.is_empty() || key.len() > 24 || !key.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return Err("invalid key syntax".into());
    }
    Profile::parse(
        &serde_json::json!({
            "version":1,"name":"Probe",
            "desktop":{"enabled":true,"toggle":["pad:back","pad:dpdown"],
                "bindings":{"pad:a":{"type":"keyboard","keys":[key],"mode":"hold"}}},
            "shift":{"enabled":false,"bindings":{}}
        })
        .to_string(),
    )
}

#[derive(Default)]
struct Recorder(Vec<(u16, bool)>);
impl Output for Recorder {
    fn key(&mut self, key: u16, down: bool) -> bool {
        self.0.push((key, down));
        true
    }
    fn mouse_button(&mut self, _: crate::profile::MouseButton, _: bool) -> bool {
        unreachable!("keyboard-only fixture")
    }
}

fn session(pid: u32) -> io::Result<u32> {
    let mut id = 0;
    if unsafe { ProcessIdToSessionId(pid, &mut id) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(id)
}

fn connect(pid: u32, nonce: &str) -> io::Result<File> {
    let name = format!(r"\\.\pipe\PadPal.Probe.{nonce}");
    // An unprivileged listener must never impersonate the elevated peer.
    let pipe = OpenOptions::new()
        .read(true)
        .write(true)
        .security_qos_flags(SECURITY_SQOS_PRESENT | SECURITY_ANONYMOUS)
        .open(name)?;
    let mut peer = 0;
    if unsafe { GetNamedPipeServerProcessId(pipe.as_raw_handle(), &mut peer) } == 0
        || peer != pid
        || session(peer)? != session(process::id())?
    {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "unexpected listener",
        ));
    }
    Ok(pipe)
}

fn request(input: &mut impl BufRead) -> io::Result<Option<String>> {
    let mut frame = String::new();
    if input.take(128).read_line(&mut frame)? == 0 {
        return Ok(None);
    }
    if !frame.ends_with('\n') || !frame.is_ascii() {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "bad frame"));
    }
    frame.pop();
    Ok(Some(frame))
}

struct State {
    profile: Profile,
    revision: u32,
    key: String,
}

impl State {
    fn new() -> Result<Self, String> {
        Ok(Self {
            profile: candidate("Enter")?,
            revision: 0,
            key: "Enter".into(),
        })
    }

    fn serve(&mut self, mut input: impl BufRead, mut reply: impl Write) -> io::Result<()> {
        let mut engine = Engine::new(&self.profile);
        let mut output = Recorder::default();
        let mut down = vec![false; self.profile.controls.len()];
        let a = self
            .profile
            .controls
            .iter()
            .position(|c| matches!(c, Control::Pad(s) if s == "a"))
            .unwrap();
        while let Some(frame) = request(&mut input)? {
            let fields: Vec<_> = frame.split(' ').collect();
            match fields.as_slice() {
                ["1", "STATUS"] => writeln!(
                    reply,
                    "OK pid={} version={} rev={} desktop={} device=fixture controls=A,Back,Down A={}",
                    process::id(), crate::windows::APP_VERSION, self.revision,
                    engine.desktop_on, self.key
                )?,
                ["1", "TEST_A"] => {
                    output.0.clear();
                    for pressed in [false, true, false] {
                        down[a] = pressed;
                        engine.update(&down, false, Instant::now(), &mut output);
                    }
                    match output.0.as_slice() {
                        [(k, true), (up, false)] if k == up => writeln!(reply, "OK down={k} up={up}")?,
                        _ => writeln!(reply, "ERR_OUTPUT")?,
                    }
                }
                ["1", "APPLY", rev, key] => {
                    if rev.parse().ok() != Some(self.revision) {
                        writeln!(reply, "ERR_CONFLICT")?;
                    } else if let Ok(next) = candidate(key) {
                        // This fixture never changes control indices or device state.
                        let enabled = engine.desktop_on;
                        engine.reset(&mut output);
                        self.profile = next;
                        engine = Engine::new(&self.profile);
                        engine.desktop_on = enabled;
                        self.key = key.to_string();
                        self.revision += 1;
                        writeln!(reply, "OK rev={}", self.revision)?;
                    } else {
                        writeln!(reply, "ERR_PROFILE")?;
                    }
                }
                ["1", ..] => writeln!(reply, "ERR_OPERATION")?,
                _ => writeln!(reply, "ERR_VERSION")?,
            }
        }
        Ok(())
    }
}

fn exchange(state: &mut State, pipe: File) -> Result<(), String> {
    // DisconnectNamedPipe can end an outstanding read with an error instead of EOF.
    match state.serve(BufReader::new(&pipe), &pipe) {
        Err(e)
            if matches!(
                e.raw_os_error().map(|n| n as u32),
                Some(ERROR_PIPE_NOT_CONNECTED | ERROR_BROKEN_PIPE | ERROR_NO_DATA)
            ) =>
        {
            Ok(())
        }
        result => result.map_err(|e| e.to_string()),
    }
}

pub fn run(pid: u32, nonce: &str) -> Result<(), String> {
    integrity::require_elevation()?;
    if nonce.len() != 32 || !nonce.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("Invalid pipe identifier".into());
    }
    // Hard upper bound even for a listener stalled halfway through a frame.
    thread::spawn(|| {
        thread::sleep(Duration::from_secs(30));
        process::exit(2)
    });
    let mut state = State::new()?;
    exchange(&mut state, connect(pid, nonce).map_err(|e| e.to_string())?)?;
    // Allow one reconnect to the same process, retaining the active revision.
    let start = Instant::now();
    loop {
        match connect(pid, nonce) {
            Ok(next) => return exchange(&mut state, next),
            Err(e) if start.elapsed() > Duration::from_secs(3) => return Err(e.to_string()),
            Err(_) => thread::sleep(Duration::from_millis(25)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn commits_only_valid_revisions_and_reconnects() {
        let mut state = State::new().unwrap();
        let mut out = vec![];
        state
            .serve(
                &b"1 TEST_A\n1 APPLY 0 Esc\n1 APPLY 1 BadKey\n1 APPLY 0 Enter\n"[..],
                &mut out,
            )
            .unwrap();
        state
            .serve(&b"2 STATUS\n1 RUN\n1 TEST_A\n"[..], &mut out)
            .unwrap();
        assert_eq!(
            String::from_utf8(out).unwrap(),
            "OK down=13 up=13\nOK rev=1\nERR_PROFILE\nERR_CONFLICT\nERR_VERSION\nERR_OPERATION\nOK down=27 up=27\n"
        );
        assert_eq!(state.revision, 1);
    }
    #[test]
    fn rejects_incomplete_and_oversized_frames() {
        for data in [b"1 APPLY 0 Esc".as_slice(), &[b'x'; 128]] {
            let mut state = State::new().unwrap();
            assert!(state.serve(data, io::sink()).is_err());
            assert_eq!(state.revision, 0);
        }
    }
}
