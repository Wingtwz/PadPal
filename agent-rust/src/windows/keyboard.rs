use super::{sdl::Gamepad, tray};
use crate::profile::Profile;
use std::{
    mem::size_of,
    ptr::{null, null_mut},
    time::{Duration, Instant},
};
use windows_sys::{
    core::w,
    Win32::{
        Foundation::{
            GetLastError, ERROR_CLASS_ALREADY_EXISTS, HWND, LPARAM, LRESULT, RECT, WPARAM,
        },
        Graphics::Gdi::*,
        System::LibraryLoader::GetModuleHandleW,
        UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    },
};

mod gamepad_filter;
mod visual;

const ACTIONS: &str = "\0\t \r\u{8}";
const LAYOUTS: [[[&str; 5]; 4]; 2] = [
    [
        [
            "1234567890",
            "qwertyuiop",
            "asdfghjklñ",
            "zxcvbnm,.-",
            ACTIONS,
        ],
        [
            "!\"·$%&/()=",
            "QWERTYUIOP",
            "ASDFGHJKLÑ",
            "ZXCVBNM;:_",
            ACTIONS,
        ],
        [
            "1234567890",
            "áéíóúü¿?¡!",
            "@#€$%&/()=",
            "ªºçÇ´^`~:;",
            ACTIONS,
        ],
        [
            "1234567890",
            "ÁÉÍÓÚÜçÇªº",
            "[]{}<>+-*_",
            "\\|~^`´:;'\"",
            ACTIONS,
        ],
    ],
    [
        [
            "1234567890",
            "qwertyuiop",
            "asdfghjkl;",
            "zxcvbnm,./",
            ACTIONS,
        ],
        [
            "!@#$%^&*()",
            "QWERTYUIOP",
            "ASDFGHJKL:",
            "ZXCVBNM<>?",
            ACTIONS,
        ],
        [
            "1234567890",
            "!@#$%^&*()",
            "-_=+[]{}\\|",
            "`~'\";:,./?",
            ACTIONS,
        ],
        [
            "1234567890",
            "<>€£¥¢©®™°",
            "±×÷≠≈≤≥∞µπ",
            "…–—“”‘’•·§",
            ACTIONS,
        ],
    ],
];
const ACTION_WIDTHS: [i32; 5] = [2, 1, 4, 1, 2];

fn rows(english: bool, symbols: bool, upper: bool) -> &'static [&'static str; 5] {
    &LAYOUTS[english as usize][2 * symbols as usize + upper as usize]
}

#[derive(Default)]
pub(super) enum Keyboard {
    #[default]
    Idle,
    Open(Overlay),
    AwaitRelease,
}

impl Keyboard {
    pub fn close(&mut self) {
        if matches!(self, Self::Open(_)) {
            *self = Self::AwaitRelease;
        }
    }

    pub fn is_open(&self) -> bool {
        matches!(self, Self::Open(_))
    }

    pub fn opening_control(&self) -> Option<usize> {
        match self {
            Self::Open(overlay) => Some(overlay.trigger),
            _ => None,
        }
    }

    // Intercept bindings from the opening edge through release.
    pub fn consume(
        &mut self,
        pad: &Gamepad,
        profile: &Profile,
        down: &[bool],
        trigger: Option<usize>,
    ) -> bool {
        let position_axis = profile.scroll.as_ref().map_or_else(
            || {
                profile
                    .cursor
                    .as_ref()
                    .map_or(2, |stick| 2 - stick.horizontal_axis)
            },
            |stick| stick.horizontal_axis,
        );
        match self {
            Self::Idle => {
                let Some(index) = trigger else { return false };
                let Some(buttons) = pad.keyboard_buttons() else {
                    return false;
                };
                match Overlay::open(index, buttons, position_axis) {
                    Ok(overlay) => *self = Self::Open(overlay),
                    Err(error) => eprintln!("Could not open keyboard: {error}"),
                }
            }
            Self::Open(overlay) => {
                if !overlay.update(down, pad.keyboard_buttons().unwrap_or_default()) {
                    *self = Self::AwaitRelease;
                } else {
                    overlay.reposition([pad.axis(position_axis), pad.axis(position_axis + 1)]);
                }
            }
            Self::AwaitRelease => {
                let sticks_idle = [profile.cursor.as_ref(), profile.scroll.as_ref()]
                    .into_iter()
                    .flatten()
                    .all(|stick| {
                        [stick.horizontal_axis, stick.horizontal_axis + 1]
                            .into_iter()
                            .all(|axis| stick.rate(pad.axis(axis)) == 0.0)
                    });
                if sticks_idle
                    && !down.contains(&true)
                    && !pad.keyboard_buttons().unwrap_or_default().contains(&true)
                {
                    *self = Self::Idle;
                    return false; // Seed the engine with this neutral frame before the next press.
                }
            }
        }
        true
    }
}

pub(super) struct Overlay {
    _filter: Option<gamepad_filter::Filter>,
    window: HWND,
    target: HWND,
    trigger: usize,
    trigger_down: bool,
    previous: [bool; 8],
    repeat_at: [Option<Instant>; 8],
    symbols: bool,
    upper: bool,
    row: usize,
    col: usize,
    work: RECT,
    size: [i32; 2],
    position_latched: bool,
    appearance: visual::Appearance,
}

impl Overlay {
    fn open(
        trigger: usize,
        previous: [bool; 8],
        position_axis: i32,
    ) -> Result<Self, std::io::Error> {
        unsafe {
            let target = GetForegroundWindow();
            if target.is_null() || !tray::session_is_unlocked() || !tray::input_desktop_is_default()
            {
                return Err(std::io::Error::other("No active desktop window"));
            }
            let instance = GetModuleHandleW(null());
            let class = WNDCLASSW {
                hInstance: instance,
                lpfnWndProc: Some(window_proc),
                lpszClassName: w!("DesktopControllerKeyboard"),
                ..Default::default()
            };
            if RegisterClassW(&class) == 0 && GetLastError() != ERROR_CLASS_ALREADY_EXISTS {
                return Err(std::io::Error::last_os_error());
            }
            let mut monitor = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if GetMonitorInfoW(
                MonitorFromWindow(target, MONITOR_DEFAULTTONEAREST),
                &mut monitor,
            ) == 0
            {
                return Err(std::io::Error::last_os_error());
            }
            let work = monitor.rcWork;
            let [width, height] = visual::size(work.right - work.left, work.bottom - work.top);
            let window = CreateWindowExW(
                WS_EX_NOACTIVATE | WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
                class.lpszClassName,
                w!("Desktop Controller"),
                WS_POPUP,
                (work.left + work.right - width) / 2,
                (work.bottom - height - 12).max(work.top),
                width,
                height,
                null_mut(),
                null_mut(),
                instance,
                null(),
            );
            if window.is_null() {
                return Err(std::io::Error::last_os_error());
            }
            let appearance = visual::Appearance::load(position_axis);
            SetWindowLongPtrW(window, GWLP_USERDATA, appearance.state() | 16);
            let radius = (width / 25).max(1);
            let region = CreateRoundRectRgn(0, 0, width + 1, height + 1, radius, radius);
            if !region.is_null() && SetWindowRgn(window, region, 0) == 0 {
                DeleteObject(region);
            }
            #[cfg(not(test))]
            ShowWindow(window, SW_SHOWNOACTIVATE);
            Ok(Self {
                _filter: gamepad_filter::Filter::install(target, window),
                window,
                target,
                trigger,
                trigger_down: true,
                previous,
                repeat_at: [None; 8],
                symbols: false,
                upper: false,
                row: 1,
                col: 0,
                work,
                size: [width, height],
                position_latched: false,
                appearance,
            })
        }
    }

    fn reposition(&mut self, [x, y]: [i16; 2]) {
        let travel = x.unsigned_abs().max(y.unsigned_abs());
        if travel < 9000 {
            self.position_latched = false;
        }
        if travel < 16000 || self.position_latched {
            return;
        }
        self.position_latched = true;
        let [width, height] = self.size;
        let work = self.work;
        let center_x = work.left + (work.right - work.left - width) / 2;
        let center_y = work.top + (work.bottom - work.top - height) / 2;
        let (left, top) = if x.unsigned_abs() > y.unsigned_abs() {
            let left = if x < 0 {
                (work.left + 12).min(work.right - width)
            } else {
                (work.right - width - 12).max(work.left)
            };
            (left, center_y)
        } else {
            let top = if y < 0 {
                (work.top + 12).min(work.bottom - height)
            } else {
                (work.bottom - height - 12).max(work.top)
            };
            (center_x, top)
        };
        unsafe {
            SetWindowPos(
                self.window,
                null_mut(),
                left,
                top,
                0,
                0,
                SWP_NOACTIVATE | SWP_NOSIZE | SWP_NOZORDER,
            );
        }
    }

    fn update(&mut self, down: &[bool], buttons: [bool; 8]) -> bool {
        let close = down[self.trigger] && !self.trigger_down;
        self.trigger_down = down[self.trigger];
        if close || unsafe { GetForegroundWindow() } != self.target {
            return false;
        }
        let now = Instant::now();
        let [select, up, lower, left, right, backspace, space, shift] = std::array::from_fn(|i| {
            if !buttons[i] {
                self.repeat_at[i] = None;
                return false;
            }
            if !self.previous[i] {
                if (1..=5).contains(&i) {
                    self.repeat_at[i] = Some(now + Duration::from_millis(360));
                }
                return true;
            }
            if self.repeat_at[i].is_some_and(|next| now >= next) {
                self.repeat_at[i] = Some(now + Duration::from_millis(85));
                return true;
            }
            false
        });
        self.previous = buttons;
        self.upper ^= shift;
        let previous_row = self.row;
        self.row = (self.row + usize::from(lower))
            .saturating_sub(usize::from(up))
            .min(LAYOUTS[0][0].len() - 1);
        if previous_row != self.row {
            let action_row = LAYOUTS[0][0].len() - 1;
            if self.row == action_row {
                self.col = [0, 0, 1, 2, 2, 2, 2, 3, 4, 4][self.col];
            } else if previous_row == action_row {
                self.col = [0, 2, 4, 7, 8][self.col];
            }
        }
        let row = rows(self.appearance.english(), self.symbols, self.upper)[self.row];
        self.col = (self.col + usize::from(right))
            .saturating_sub(usize::from(left))
            .min(row.chars().count() - 1);
        let mut key = if select {
            row.chars().nth(self.col)
        } else {
            None
        };
        if key == Some('\0') {
            self.symbols = !self.symbols;
            self.upper = false;
            key = None;
        }
        if backspace {
            key = Some('\u{8}');
        }
        if space {
            key = Some(' ');
        }
        unsafe {
            let selection = self.appearance.state()
                | (self.row * 16 + self.col) as isize
                | ((self.upper as isize) << 8)
                | ((self.symbols as isize) << 9);
            if GetWindowLongPtrW(self.window, GWLP_USERDATA) != selection {
                SetWindowLongPtrW(self.window, GWLP_USERDATA, selection);
                InvalidateRect(self.window, null(), 0);
            }
            if let Some(key) = key {
                let virtual_key = matches!(key, '\t' | '\r' | '\u{8}');
                let code = key as u16;
                let inputs = [0, KEYEVENTF_KEYUP].map(|flags| INPUT {
                    r#type: INPUT_KEYBOARD,
                    Anonymous: INPUT_0 {
                        ki: KEYBDINPUT {
                            wVk: if virtual_key { code } else { 0 },
                            wScan: if virtual_key { 0 } else { code },
                            dwFlags: if virtual_key {
                                flags
                            } else {
                                KEYEVENTF_UNICODE | flags
                            },
                            ..Default::default()
                        },
                    },
                });
                if !tray::session_is_unlocked()
                    || !tray::input_desktop_is_default()
                    || GetForegroundWindow() != self.target
                {
                    return false;
                }
                let count = SendInput(2, inputs.as_ptr(), size_of::<INPUT>() as i32);
                if count == 1 {
                    SendInput(1, &inputs[1], size_of::<INPUT>() as i32);
                }
                if count != 2 {
                    return false;
                }
            }
        }
        true
    }
}

impl Drop for Overlay {
    fn drop(&mut self) {
        unsafe {
            DestroyWindow(self.window);
        }
    }
}

#[cfg(test)]
#[test]
#[ignore = "Run alone in an unlocked Windows session with a foreground window"]
fn keyboard_window_cycles() {
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetGuiResources};
    let counts = || unsafe {
        let process = GetCurrentProcess();
        (GetGuiResources(process, 0), GetGuiResources(process, 1))
    };
    let mut warm = (0, 0);
    for cycle in 0..68 {
        // Test builds keep the real window hidden. Never send input to the foreground app.
        let overlay = Overlay::open(0, [false; 8], 2).unwrap();
        let hwnd = overlay.window;
        let mut keyboard = Keyboard::Open(overlay);
        unsafe {
            assert_ne!(IsWindow(hwnd), 0);
            assert_eq!(IsWindowVisible(hwnd), 0);
            InvalidateRect(hwnd, null(), 0);
            SendMessageW(hwnd, WM_PAINT, 0, 0);
        }
        keyboard.close();
        assert!(matches!(keyboard, Keyboard::AwaitRelease));
        assert_eq!(unsafe { IsWindow(hwnd) }, 0);
        if cycle == 3 {
            warm = counts();
        }
    }
    println!(
        "GDI/USER after warmup: {warm:?}, after 64 cycles: {:?}",
        counts()
    );
    assert_eq!(counts(), warm);
}

unsafe extern "system" fn window_proc(window: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_MOUSEACTIVATE => MA_NOACTIVATEANDEAT as LRESULT,
        WM_CLOSE => 0,      // Lifetime belongs to the controller loop.
        WM_ERASEBKGND => 1, // WM_PAINT draws the entire client area.
        WM_PAINT => {
            let mut paint = PAINTSTRUCT::default();
            let screen = BeginPaint(window, &mut paint);
            let mut area = RECT::default();
            GetClientRect(window, &mut area);
            let buffer = CreateCompatibleDC(screen);
            let bitmap = if buffer.is_null() || area.right <= 0 || area.bottom <= 0 {
                null_mut()
            } else {
                CreateCompatibleBitmap(screen, area.right, area.bottom)
            };
            let previous_bitmap = if bitmap.is_null() {
                null_mut()
            } else {
                SelectObject(buffer, bitmap)
            };
            let dc = if previous_bitmap.is_null() {
                screen
            } else {
                buffer
            };
            visual::paint(dc, area, GetWindowLongPtrW(window, GWLP_USERDATA) as usize);
            if dc == buffer {
                BitBlt(screen, 0, 0, area.right, area.bottom, buffer, 0, 0, SRCCOPY);
                SelectObject(buffer, previous_bitmap);
            }
            if !bitmap.is_null() {
                DeleteObject(bitmap);
            }
            if !buffer.is_null() {
                DeleteDC(buffer);
            }
            EndPaint(window, &paint);
            0
        }
        _ => DefWindowProcW(window, msg, wp, lp),
    }
}
