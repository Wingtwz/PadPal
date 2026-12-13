use super::service_control::{self, ServiceChange};
mod icon;
use std::{
    mem::size_of,
    ptr::{null, null_mut},
    sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed},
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
                WTSINFOEXW, WTS_CURRENT_SERVER_HANDLE, WTS_CURRENT_SESSION,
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
                DestroyWindow, DispatchMessageW, GetCursorPos, MsgWaitForMultipleObjectsEx,
                PeekMessageW, PostMessageW, RegisterClassW, RegisterWindowMessageW,
                SetForegroundWindow, TrackPopupMenu, TranslateMessage, MF_SEPARATOR, MF_STRING,
                MSG, MWMO_INPUTAVAILABLE, PM_REMOVE, QS_ALLINPUT, TPM_RIGHTBUTTON, WM_APP,
                WM_CLOSE, WM_COMMAND, WM_DESTROY, WM_DPICHANGED, WM_LBUTTONDBLCLK, WM_NULL,
                WM_QUIT, WM_RBUTTONUP, WM_SETTINGCHANGE, WM_THEMECHANGED, WM_WTSSESSION_CHANGE,
                WNDCLASSW, WTS_SESSION_LOCK, WTS_SESSION_UNLOCK,
            },
        },
    },
};

const TRAY_MESSAGE: u32 = WM_APP + 1;
const TOGGLE_DESKTOP: i32 = 1;
const EXIT: i32 = 2;
const OPEN_CONFIGURATOR: i32 = 3;
const REGISTER_SERVICE: i32 = 4;
const REMOVE_SERVICE: i32 = 5;
static DESKTOP_ON: AtomicBool = AtomicBool::new(false);
static SESSION_UNLOCKED: AtomicBool = AtomicBool::new(false);
static EXIT_REQUESTED: AtomicBool = AtomicBool::new(false);
static OPEN_REQUESTED: AtomicBool = AtomicBool::new(false);
static SERVICE_REQUESTED: AtomicU32 = AtomicU32::new(0);
static HAS_CONFIGURATOR: AtomicBool = AtomicBool::new(false);
static ICON_REGISTERED: AtomicBool = AtomicBool::new(false);
static ICON_DIRTY: AtomicBool = AtomicBool::new(false);
static TASKBAR_CREATED: AtomicU32 = AtomicU32::new(0);

pub struct Tray {
    artwork: icon::Artwork,
    icon: NOTIFYICONDATAW,
    session_notifications: bool,
    next_icon_attempt: Instant,
    next_session_check: Instant,
    warned: bool,
}

impl Tray {
    pub fn new(desktop_on: bool, has_configurator: bool) -> Result<Self, String> {
        DESKTOP_ON.store(desktop_on, Relaxed);
        HAS_CONFIGURATOR.store(has_configurator, Relaxed);
        TASKBAR_CREATED.store(
            unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) },
            Relaxed,
        );
        let instance = unsafe { GetModuleHandleW(null()) };
        let class = WNDCLASSW {
            hInstance: instance,
            lpfnWndProc: Some(window_proc),
            lpszClassName: w!("DesktopControllerRustPrototype"),
            ..Default::default()
        };
        if unsafe { RegisterClassW(&class) } == 0 {
            return Err(last_error("RegisterClassW"));
        }
        let window = unsafe {
            CreateWindowExW(
                0,
                class.lpszClassName,
                w!("Desktop Controller Rust prototype"),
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
        let title: Vec<_> = "Desktop Controller".encode_utf16().collect();
        icon.szTip[..title.len()].copy_from_slice(&title);
        let session_notifications =
            unsafe { WTSRegisterSessionNotification(window, NOTIFY_FOR_THIS_SESSION) != 0 };
        SESSION_UNLOCKED.store(session_is_unlocked(), Relaxed);
        Ok(Self {
            artwork,
            icon,
            session_notifications,
            next_icon_attempt: Instant::now(),
            next_session_check: Instant::now(),
            warned: false,
        })
    }

    pub fn refresh_icon(&mut self, now: Instant) {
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
            eprintln!("The notification area is unavailable. The prototype will retry.");
        }
    }

    pub fn desktop_enabled(&self) -> bool {
        DESKTOP_ON.load(Relaxed)
    }

    pub fn set_desktop_enabled(&self, enabled: bool) {
        DESKTOP_ON.store(enabled, Relaxed);
    }

    pub fn request_exit() {
        EXIT_REQUESTED.store(true, Relaxed);
    }

    pub fn take_open_request(&self) -> bool {
        OPEN_REQUESTED.swap(false, Relaxed)
    }

    pub fn take_service_request(&self) -> Option<ServiceChange> {
        match SERVICE_REQUESTED.swap(0, Relaxed) {
            1 => Some(ServiceChange::Register),
            2 => Some(ServiceChange::Remove),
            _ => None,
        }
    }

    pub fn can_move(&mut self, now: Instant) -> bool {
        // A window created before sign-in may miss the initial unlock notification.
        if now >= self.next_session_check {
            SESSION_UNLOCKED.store(session_is_unlocked(), Relaxed);
            self.next_session_check = now + Duration::from_secs(1);
        }
        SESSION_UNLOCKED.load(Relaxed) && input_desktop_is_default()
    }

    pub fn keep_running(&self) -> bool {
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
        !EXIT_REQUESTED.load(Relaxed)
    }

    pub fn wait(&self, milliseconds: u32, handles: &[HANDLE]) -> Result<u32, String> {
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
}

impl Drop for Tray {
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
        WM_CLOSE | WM_DESTROY => {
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
        TRAY_MESSAGE if lparam as u32 == WM_RBUTTONUP => {
            show_menu(window);
            0
        }
        TRAY_MESSAGE if lparam as u32 == WM_LBUTTONDBLCLK && HAS_CONFIGURATOR.load(Relaxed) => {
            OPEN_REQUESTED.store(true, Relaxed);
            0
        }
        WM_COMMAND => {
            match (wparam & 0xffff) as i32 {
                TOGGLE_DESKTOP => {
                    DESKTOP_ON.fetch_xor(true, Relaxed);
                }
                EXIT => EXIT_REQUESTED.store(true, Relaxed),
                OPEN_CONFIGURATOR if HAS_CONFIGURATOR.load(Relaxed) => {
                    OPEN_REQUESTED.store(true, Relaxed)
                }
                REGISTER_SERVICE => {
                    SERVICE_REQUESTED.store(1, Relaxed);
                }
                REMOVE_SERVICE => {
                    SERVICE_REQUESTED.store(2, Relaxed);
                }
                _ => {}
            }
            0
        }
        WM_SETTINGCHANGE | WM_THEMECHANGED | WM_DPICHANGED => {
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

fn show_menu(window: HWND) {
    let menu = unsafe { CreatePopupMenu() };
    if menu.is_null() {
        return;
    }
    let mut point = POINT::default();
    let english = super::english();
    let cursor = if DESKTOP_ON.load(Relaxed) {
        if english {
            w!("Pause Desktop")
        } else {
            w!("Pausar Escritorio")
        }
    } else {
        if english {
            w!("Resume Desktop")
        } else {
            w!("Reanudar Escritorio")
        }
    };
    unsafe {
        if HAS_CONFIGURATOR.load(Relaxed) {
            AppendMenuW(
                menu,
                MF_STRING,
                OPEN_CONFIGURATOR as usize,
                if english {
                    w!("Open configurator")
                } else {
                    w!("Abrir configurador")
                },
            );
        }
        AppendMenuW(menu, MF_STRING, TOGGLE_DESKTOP as usize, cursor);
        AppendMenuW(menu, MF_SEPARATOR, 0, null());
        if service_control::state().is_some() {
            AppendMenuW(
                menu,
                MF_STRING,
                REMOVE_SERVICE as usize,
                if english {
                    w!("Unregister service")
                } else {
                    w!("Quitar servicio")
                },
            );
        } else {
            AppendMenuW(
                menu,
                MF_STRING,
                REGISTER_SERVICE as usize,
                if english {
                    w!("Register service")
                } else {
                    w!("Registrar servicio")
                },
            );
        }
        AppendMenuW(menu, MF_SEPARATOR, 0, null());
        AppendMenuW(
            menu,
            MF_STRING,
            EXIT as usize,
            if english {
                w!("Stop agent")
            } else {
                w!("Detener agente")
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
        return false;
    }
    let unlocked = if bytes as usize >= size_of::<WTSINFOEXW>() {
        let info = unsafe { &*buffer.cast::<WTSINFOEXW>() };
        info.Level == 1
            && unsafe { info.Data.WTSInfoExLevel1.SessionFlags as u32 == WTS_SESSIONSTATE_UNLOCK }
    } else {
        false
    };
    unsafe { WTSFreeMemory(buffer.cast()) };
    unlocked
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
