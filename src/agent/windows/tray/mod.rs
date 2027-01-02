mod icon;
use std::{
    mem::size_of,
    ptr::{null, null_mut},
    sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
use windows_sys::{
    core::w,
    Win32::{
        Foundation::{HANDLE, HWND, LPARAM, LRESULT, POINT, WAIT_FAILED, WPARAM},
        System::{
            LibraryLoader::GetModuleHandleW,
            RemoteDesktop::{
                WTSFreeMemory, WTSQuerySessionInformationW, WTSRegisterSessionNotification,
                WTSSessionInfoEx, WTSUnRegisterSessionNotification, NOTIFY_FOR_THIS_SESSION,
                WTSINFOEXW, WTS_CURRENT_SERVER_HANDLE, WTS_CURRENT_SESSION, WTS_SESSIONSTATE_LOCK,
                WTS_SESSIONSTATE_UNLOCK,
            },
            StationsAndDesktops::{
                CloseDesktop, GetUserObjectInformationW, OpenInputDesktop, DESKTOP_READOBJECTS,
                UOI_NAME,
            },
        },
        UI::{
            Shell::{
                Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY,
                NOTIFYICONDATAW,
            },
            WindowsAndMessaging::{
                AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu,
                DestroyWindow, DispatchMessageW, EndMenu, GetCursorPos,
                MsgWaitForMultipleObjectsEx, PeekMessageW, PostMessageW, RegisterClassW,
                RegisterWindowMessageW, SetForegroundWindow, TrackPopupMenu, TranslateMessage,
                MF_CHECKED, MF_GRAYED, MF_SEPARATOR, MF_STRING, MSG, MWMO_INPUTAVAILABLE,
                PM_REMOVE, QS_ALLINPUT, TPM_RIGHTBUTTON, WM_APP, WM_CLOSE, WM_COMMAND, WM_DESTROY,
                WM_DPICHANGED, WM_LBUTTONDBLCLK, WM_NULL, WM_QUIT, WM_RBUTTONUP, WM_SETTINGCHANGE,
                WM_THEMECHANGED, WM_WTSSESSION_CHANGE, WNDCLASSW, WTS_SESSION_LOCK,
                WTS_SESSION_UNLOCK,
            },
        },
    },
};

const TRAY_MESSAGE: u32 = WM_APP + 1;
const STOP_TRAY: u32 = WM_APP + 2;
const TOGGLE_DESKTOP: i32 = 1;
const EXIT: i32 = 2;
const OPEN_MANAGER: i32 = 3;
const TOGGLE_SHIFT: i32 = 4;
static SHIFT_FLAGS: AtomicU32 = AtomicU32::new(MF_GRAYED);
static DESKTOP_ON: AtomicBool = AtomicBool::new(false);
static SESSION_UNLOCKED: AtomicBool = AtomicBool::new(false);
static EXIT_REQUESTED: AtomicBool = AtomicBool::new(false);
static OPEN_REQUESTED: AtomicBool = AtomicBool::new(false);
static HAS_MANAGER: AtomicBool = AtomicBool::new(false);
static ICON_REGISTERED: AtomicBool = AtomicBool::new(false);
static SETTINGS_CHANGED: AtomicBool = AtomicBool::new(false);
static ICON_DIRTY: AtomicBool = AtomicBool::new(false);
static TASKBAR_CREATED: AtomicU32 = AtomicU32::new(0);

pub struct Tray {
    window: HWND,
    worker: Option<JoinHandle<()>>,
    next_session_check: Instant,
}

struct TrayWindow {
    artwork: icon::Artwork,
    icon: NOTIFYICONDATAW,
    session_notifications: bool,
    next_icon_attempt: Instant,
    warned: bool,
}

impl Tray {
    pub fn new(desktop_on: bool, has_manager: bool, shift: Option<bool>) -> Result<Self, String> {
        DESKTOP_ON.store(desktop_on, Relaxed);
        SHIFT_FLAGS.store(layer_flags(shift), Relaxed);
        HAS_MANAGER.store(has_manager, Relaxed);
        // TrackPopupMenu runs a modal loop. Keep the window and all shell calls
        // on its own thread so SDL and input processing continue during menus.
        let (ready, started) = std::sync::mpsc::sync_channel(0);
        let worker = thread::Builder::new()
            .name("tray".into())
            .spawn(move || {
                let mut tray = match TrayWindow::new() {
                    Ok(tray) => tray,
                    Err(error) => {
                        let _ = ready.send(Err(error));
                        return;
                    }
                };
                if ready.send(Ok(tray.icon.hWnd as usize)).is_err() {
                    return;
                }
                if let Err(error) = tray.run() {
                    eprintln!("{error}");
                }
                Tray::request_exit();
            })
            .map_err(|error| error.to_string())?;
        let window = started.recv().map_err(|error| error.to_string())?? as HWND;
        Ok(Self {
            window,
            worker: Some(worker),
            next_session_check: Instant::now(),
        })
    }
}

impl TrayWindow {
    fn new() -> Result<Self, String> {
        TASKBAR_CREATED.store(
            unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) },
            Relaxed,
        );
        let instance = unsafe { GetModuleHandleW(null()) };
        let class = WNDCLASSW {
            hInstance: instance,
            lpfnWndProc: Some(window_proc),
            lpszClassName: w!("PadPalAgentTray"),
            ..Default::default()
        };
        if unsafe { RegisterClassW(&class) } == 0 {
            return Err(last_error("RegisterClassW"));
        }
        let window = unsafe {
            CreateWindowExW(
                0,
                class.lpszClassName,
                super::product_title().as_ptr(),
                0,
                0,
                0,
                0,
                0,
                null_mut(),
                null_mut(),
                instance,
                null(),
            )
        };
        if window.is_null() {
            return Err(last_error("CreateWindowExW"));
        }

        let artwork = icon::Artwork::load();
        let mut icon = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: window,
            uID: 1,
            uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
            uCallbackMessage: TRAY_MESSAGE,
            hIcon: artwork.handle,
            ..Default::default()
        };
        let title: Vec<_> = super::PRODUCT_NAME.encode_utf16().collect();
        icon.szTip[..title.len()].copy_from_slice(&title);
        let session_notifications =
            unsafe { WTSRegisterSessionNotification(window, NOTIFY_FOR_THIS_SESSION) != 0 };
        SESSION_UNLOCKED.store(session_is_unlocked(), Relaxed);
        Ok(Self {
            artwork,
            icon,
            session_notifications,
            next_icon_attempt: Instant::now(),
            warned: false,
        })
    }

    fn run(&mut self) -> Result<(), String> {
        while pump_messages() && !EXIT_REQUESTED.load(Relaxed) {
            self.refresh_icon(Instant::now());
            let timeout = if ICON_REGISTERED.load(Relaxed) {
                u32::MAX
            } else {
                let retry = self
                    .next_icon_attempt
                    .saturating_duration_since(Instant::now());
                retry.as_millis() as u32 + 1
            };
            wait_for_messages(timeout, &[])?;
        }
        Ok(())
    }

    fn refresh_icon(&mut self, now: Instant) {
        if ICON_DIRTY.swap(false, Relaxed) {
            let next = icon::Artwork::load();
            self.icon.hIcon = next.handle;
            self.artwork = next;
            if ICON_REGISTERED.load(Relaxed)
                && unsafe { Shell_NotifyIconW(NIM_MODIFY, &self.icon) } == 0
            {
                ICON_REGISTERED.store(false, Relaxed);
            }
        }
        if ICON_REGISTERED.load(Relaxed) || now < self.next_icon_attempt {
            return;
        }
        self.next_icon_attempt = now + Duration::from_secs(2);
        if unsafe { Shell_NotifyIconW(NIM_ADD, &self.icon) } != 0 {
            ICON_REGISTERED.store(true, Relaxed);
            println!("Notification area icon registered.");
        } else if !self.warned {
            self.warned = true;
            eprintln!("The notification area is unavailable. The agent will retry.");
        }
    }
}

impl Tray {
    pub fn desktop_enabled(&self) -> bool {
        DESKTOP_ON.load(Relaxed)
    }

    pub fn set_desktop_enabled(&self, enabled: bool) {
        DESKTOP_ON.store(enabled, Relaxed);
    }

    pub fn shift_enabled(&self) -> bool {
        SHIFT_FLAGS.load(Relaxed) & MF_CHECKED != 0
    }

    pub fn set_shift_enabled(&self, enabled: Option<bool>) {
        SHIFT_FLAGS.store(layer_flags(enabled), Relaxed);
    }

    pub fn request_exit() {
        EXIT_REQUESTED.store(true, Relaxed);
    }

    pub fn take_settings_change(&self) -> bool {
        SETTINGS_CHANGED.swap(false, Relaxed)
    }

    pub fn take_open_request(&self) -> bool {
        OPEN_REQUESTED.swap(false, Relaxed)
    }

    pub fn can_move(&mut self, now: Instant) -> bool {
        // A window created before sign-in may miss the initial unlock notification.
        if now >= self.next_session_check {
            SESSION_UNLOCKED.store(session_is_unlocked(), Relaxed);
            self.next_session_check = now + Duration::from_secs(1);
        }
        SESSION_UNLOCKED.load(Relaxed) && input_desktop_is_default()
    }

    pub fn session_locked(&self) -> bool {
        !SESSION_UNLOCKED.load(Relaxed)
    }

    pub fn keep_running(&self) -> bool {
        // The agent still owns the SDL and on-screen keyboard message queue.
        pump_messages() && !EXIT_REQUESTED.load(Relaxed)
    }

    pub fn wait(&self, milliseconds: u32, handles: &[HANDLE]) -> Result<u32, String> {
        wait_for_messages(milliseconds, handles)
    }
}

fn pump_messages() -> bool {
    let mut message = MSG::default();
    while unsafe { PeekMessageW(&mut message, null_mut(), 0, 0, PM_REMOVE) } != 0 {
        if message.message == WM_QUIT {
            return false;
        }
        unsafe {
            TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
    true
}

fn wait_for_messages(milliseconds: u32, handles: &[HANDLE]) -> Result<u32, String> {
    let result = unsafe {
        MsgWaitForMultipleObjectsEx(
            handles.len() as u32,
            handles.as_ptr(),
            milliseconds,
            QS_ALLINPUT,
            MWMO_INPUTAVAILABLE,
        )
    };
    if result == WAIT_FAILED {
        return Err(last_error("MsgWaitForMultipleObjectsEx"));
    }
    Ok(result)
}

impl Drop for Tray {
    fn drop(&mut self) {
        if let Some(worker) = self.worker.take() {
            if !worker.is_finished() {
                unsafe { PostMessageW(self.window, STOP_TRAY, 0, 0) };
            }
            let _ = worker.join();
        }
    }
}

impl Drop for TrayWindow {
    fn drop(&mut self) {
        unsafe {
            if ICON_REGISTERED.load(Relaxed) {
                Shell_NotifyIconW(NIM_DELETE, &self.icon);
            }
            if self.session_notifications {
                WTSUnRegisterSessionNotification(self.icon.hWnd);
            }
            DestroyWindow(self.icon.hWnd);
        }
    }
}

unsafe extern "system" fn window_proc(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        STOP_TRAY | WM_CLOSE => {
            unsafe { EndMenu() };
            Tray::request_exit();
            0
        }
        WM_DESTROY => {
            EXIT_REQUESTED.store(true, Relaxed);
            0
        }
        WM_WTSSESSION_CHANGE => {
            ICON_DIRTY.store(true, Relaxed);
            match wparam as u32 {
                WTS_SESSION_LOCK => SESSION_UNLOCKED.store(false, Relaxed),
                WTS_SESSION_UNLOCK => SESSION_UNLOCKED.store(true, Relaxed),
                _ => {}
            }
            0
        }
        TRAY_MESSAGE if lparam as u32 == WM_RBUTTONUP && !EXIT_REQUESTED.load(Relaxed) => {
            show_menu(window);
            0
        }
        TRAY_MESSAGE if lparam as u32 == WM_LBUTTONDBLCLK && HAS_MANAGER.load(Relaxed) => {
            OPEN_REQUESTED.store(true, Relaxed);
            0
        }
        WM_COMMAND => {
            match (wparam & 0xffff) as i32 {
                TOGGLE_DESKTOP => {
                    DESKTOP_ON.fetch_xor(true, Relaxed);
                }
                TOGGLE_SHIFT => {
                    let _ = SHIFT_FLAGS.try_update(Relaxed, Relaxed, |flags| {
                        (flags != MF_GRAYED).then_some(flags ^ MF_CHECKED)
                    });
                }
                EXIT => EXIT_REQUESTED.store(true, Relaxed),
                OPEN_MANAGER if HAS_MANAGER.load(Relaxed) => OPEN_REQUESTED.store(true, Relaxed),
                _ => {}
            }
            0
        }
        WM_SETTINGCHANGE | WM_THEMECHANGED | WM_DPICHANGED => {
            if message == WM_SETTINGCHANGE {
                SETTINGS_CHANGED.store(true, Relaxed);
            }
            ICON_DIRTY.store(true, Relaxed);
            0
        }
        message if message != 0 && message == TASKBAR_CREATED.load(Relaxed) => {
            ICON_DIRTY.store(true, Relaxed);
            ICON_REGISTERED.store(false, Relaxed);
            0
        }
        _ => unsafe { DefWindowProcW(window, message, wparam, lparam) },
    }
}

fn layer_flags(enabled: Option<bool>) -> u32 {
    match enabled {
        None => MF_GRAYED,
        Some(true) => MF_CHECKED,
        Some(false) => MF_STRING,
    }
}

#[test]
fn menu_distinguishes_unavailable_and_unchecked_layers() {
    assert_eq!(layer_flags(None), MF_GRAYED);
    assert_eq!(layer_flags(Some(false)), MF_STRING);
    assert_eq!(layer_flags(Some(true)), MF_CHECKED);
}

fn show_menu(window: HWND) {
    let menu = unsafe { CreatePopupMenu() };
    if menu.is_null() {
        return;
    }
    let mut point = POINT::default();
    let english = super::english();
    unsafe {
        if HAS_MANAGER.load(Relaxed) {
            AppendMenuW(
                menu,
                MF_STRING,
                OPEN_MANAGER as usize,
                if english {
                    w!("Open PadPal")
                } else {
                    w!("Abrir PadPal")
                },
            );
            AppendMenuW(menu, MF_SEPARATOR, 0, null());
        }
        AppendMenuW(
            menu,
            MF_STRING,
            TOGGLE_DESKTOP as usize,
            match (english, DESKTOP_ON.load(Relaxed)) {
                (true, true) => w!("Pause Desktop layer"),
                (true, false) => w!("Resume Desktop layer"),
                (false, true) => w!("Pausar capa Escritorio"),
                (false, false) => w!("Reanudar capa Escritorio"),
            },
        );
        let shift = SHIFT_FLAGS.load(Relaxed);
        AppendMenuW(
            menu,
            shift & MF_GRAYED,
            TOGGLE_SHIFT as usize,
            match (english, shift) {
                (true, MF_GRAYED) => w!("Shift layer unavailable"),
                (false, MF_GRAYED) => w!("Capa Shift no disponible"),
                (true, MF_CHECKED) => w!("Pause Shift layer"),
                (false, MF_CHECKED) => w!("Pausar capa Shift"),
                (true, _) => w!("Resume Shift layer"),
                (false, _) => w!("Reanudar capa Shift"),
            },
        );
        AppendMenuW(menu, MF_SEPARATOR, 0, null());
        AppendMenuW(
            menu,
            MF_STRING,
            EXIT as usize,
            if english {
                w!("Stop PadPal")
            } else {
                w!("Detener PadPal")
            },
        );
        GetCursorPos(&mut point);
        SetForegroundWindow(window);
        TrackPopupMenu(menu, TPM_RIGHTBUTTON, point.x, point.y, 0, window, null());
        PostMessageW(window, WM_NULL, 0, 0);
        DestroyMenu(menu);
    }
}

pub(super) fn session_is_unlocked() -> bool {
    session_flags().is_some_and(|(flags, _)| flags == WTS_SESSIONSTATE_UNLOCK)
}

// Only a confirmed user lock may trigger the locked-session DirectInput fallback.
pub(super) fn confirmed_user_lock() -> bool {
    session_flags() == Some((WTS_SESSIONSTATE_LOCK, true))
}

fn session_flags() -> Option<(u32, bool)> {
    let mut buffer = null_mut();
    let mut bytes = 0;
    let queried = unsafe {
        WTSQuerySessionInformationW(
            WTS_CURRENT_SERVER_HANDLE,
            WTS_CURRENT_SESSION,
            WTSSessionInfoEx,
            &mut buffer,
            &mut bytes,
        )
    };
    if queried == 0 || buffer.is_null() {
        return None;
    }
    let result = if bytes as usize >= size_of::<WTSINFOEXW>() {
        let info = unsafe { &*buffer.cast::<WTSINFOEXW>() };
        (info.Level == 1).then(|| unsafe {
            let session = &info.Data.WTSInfoExLevel1;
            (
                session.SessionFlags as u32,
                session.UserName[0] != 0
                    && session.SessionState == windows_sys::Win32::System::RemoteDesktop::WTSActive,
            )
        })
    } else {
        None
    };
    unsafe { WTSFreeMemory(buffer.cast()) };
    result
}

pub(super) fn input_desktop_is_default() -> bool {
    input_desktop_is("Default")
}

pub(super) fn input_desktop_is(name_expected: &str) -> bool {
    let desktop = unsafe { OpenInputDesktop(0, 0, DESKTOP_READOBJECTS) };
    if desktop.is_null() {
        return false;
    }
    let mut name = [0u16; 64];
    let mut needed = 0;
    let success = unsafe {
        let result = GetUserObjectInformationW(
            desktop,
            UOI_NAME,
            name.as_mut_ptr().cast(),
            size_of::<[u16; 64]>() as u32,
            &mut needed,
        );
        CloseDesktop(desktop);
        result != 0
    };
    success
        && name
            .into_iter()
            .take_while(|&unit| unit != 0)
            .eq(name_expected.encode_utf16())
}

fn last_error(call: &str) -> String {
    format!("{call}: {}", std::io::Error::last_os_error())
}

#[cfg(test)]
#[test]
#[ignore = "opens a real tray menu on the interactive Windows desktop"]
fn tray_menu_keeps_agent_responsive() {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetGUIThreadInfo, GetWindowThreadProcessId, GUITHREADINFO, GUI_INMENUMODE,
    };

    let tray = Tray::new(true, false, Some(true)).unwrap();
    let thread_id = unsafe { GetWindowThreadProcessId(tray.window, null_mut()) };
    assert_ne!(thread_id, 0);
    let menu_open = || {
        let mut info = GUITHREADINFO {
            cbSize: size_of::<GUITHREADINFO>() as u32,
            ..Default::default()
        };
        unsafe { GetGUIThreadInfo(thread_id, &mut info) != 0 && info.flags & GUI_INMENUMODE != 0 }
    };
    assert_ne!(
        unsafe { PostMessageW(tray.window, TRAY_MESSAGE, 1, WM_RBUTTONUP as isize) },
        0
    );
    let deadline = Instant::now() + Duration::from_secs(3);
    while !menu_open() {
        assert!(Instant::now() < deadline, "menu never opened");
        thread::sleep(Duration::from_millis(5));
    }
    for _ in 0..10 {
        assert!(tray.keep_running());
        tray.wait(8, &[]).unwrap();
        assert!(menu_open());
    }
    drop(tray);
    assert!(!menu_open());
}
