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

const LETTERS: [&str; 5] = [
    "1234567890",
    "qwertyuiop",
    "asdfghjklñ",
    "zxcvbnm,.-",
    "\0\t \r\u{8}",
];
const SYMBOLS: [&str; 5] = [
    "1234567890",
    "áéíóúü¿?¡!",
    "@#€$%&/()=",
    "ªºçÇ´^`~:;",
    "\0\t \r\u{8}",
];
const EXTRA_SYMBOLS: [&str; 5] = [
    "1234567890",
    "ÁÉÍÓÚÜçÇªº",
    "[]{}<>+-*_",
    "\\|~^`´:;'\"",
    "\0\t \r\u{8}",
];
const ACTION_WIDTHS: [i32; 5] = [2, 1, 4, 1, 2];

fn rows(symbols: bool, upper: bool) -> &'static [&'static str; 5] {
    match (symbols, upper) {
        (false, _) => &LETTERS,
        (true, false) => &SYMBOLS,
        (true, true) => &EXTRA_SYMBOLS,
    }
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
                match Overlay::open(index, buttons) {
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
}

impl Overlay {
    fn open(trigger: usize, previous: [bool; 8]) -> Result<Self, std::io::Error> {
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
            let width = (work.right - work.left).min(860);
            let height = (work.bottom - work.top).min(310);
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
            SetWindowLongPtrW(window, GWLP_USERDATA, 16);
            ShowWindow(window, SW_SHOWNOACTIVATE);
            Ok(Self {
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
            .min(LETTERS.len() - 1);
        if previous_row != self.row {
            let action_row = LETTERS.len() - 1;
            if self.row == action_row {
                self.col = [0, 0, 1, 2, 2, 2, 2, 3, 4, 4][self.col];
            } else if previous_row == action_row {
                self.col = [0, 2, 4, 7, 8][self.col];
            }
        }
        let row = rows(self.symbols, self.upper)[self.row];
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
            let selection = (self.row * 16 + self.col) as isize
                | ((self.upper as isize) << 8)
                | ((self.symbols as isize) << 9);
            if GetWindowLongPtrW(self.window, GWLP_USERDATA) != selection {
                SetWindowLongPtrW(self.window, GWLP_USERDATA, selection);
                InvalidateRect(self.window, null(), 0);
            }
            if let Some(key) = key {
                let virtual_key = matches!(key, '\t' | '\r' | '\u{8}');
                let code = if self.upper && !self.symbols {
                    key.to_uppercase().next().unwrap_or(key) as u16
                } else {
                    key as u16
                };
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
            let brush = GetStockObject(DC_BRUSH);
            SetDCBrushColor(dc, 0x211c19);
            FillRect(dc, &area, brush);
            let state = GetWindowLongPtrW(window, GWLP_USERDATA) as usize;
            let selected = state & 0xff;
            let upper = state & 0x100 != 0;
            let symbols = state & 0x200 != 0;
            SetBkMode(dc, TRANSPARENT as i32);
            let key_font = CreateFontW(-22, 0, 0, 0, 600, 0, 0, 0, 1, 0, 0, 5, 0, w!("Segoe UI"));
            let font = SelectObject(dc, GetStockObject(DEFAULT_GUI_FONT));
            let mode = match (symbols, upper) {
                (true, true) => "Más símbolos",
                (true, false) => "Números y símbolos",
                (false, true) => "Español · Mayúsculas",
                (false, false) => "Español",
            };
            SetTextColor(dc, 0xe9ddd2);
            let heading: Vec<u16> = mode.encode_utf16().collect();
            TextOutW(dc, 16, 10, heading.as_ptr(), heading.len() as i32);
            let hint: Vec<u16> = "Cruceta  Navegar     A  Escribir     B  Borrar     X  Espacio     Y  Mayús. / Más símbolos".encode_utf16().collect();
            TextOutW(dc, 16, area.bottom - 23, hint.as_ptr(), hint.len() as i32);
            if !key_font.is_null() {
                SelectObject(dc, key_font);
            }
            let cell = (area.right - 26) / 10;
            let height = (area.bottom - 62) / LETTERS.len() as i32;
            for (row, letters) in rows(symbols, upper).iter().enumerate() {
                let actions = row == LETTERS.len() - 1;
                let mut x = (area.right - 10 * cell) / 2;
                for (col, letter) in letters.chars().enumerate() {
                    let width = cell * if actions { ACTION_WIDTHS[col] } else { 1 };
                    let y = 33 + row as i32 * height;
                    let mut rect = RECT {
                        left: x,
                        top: y,
                        right: x + width - 5,
                        bottom: y + height - 5,
                    };
                    let active = row * 16 + col == selected;
                    SetDCBrushColor(
                        dc,
                        if active {
                            0xd9f282
                        } else if actions {
                            0x49403b
                        } else {
                            0x39312d
                        },
                    );
                    FillRect(dc, &rect, brush);
                    SetTextColor(dc, if active { 0x211c16 } else { 0xf7f2eb });
                    let label: Vec<u16> = match letter {
                        '\0' if symbols => "ABC".encode_utf16().collect(),
                        '\0' => "123 / #".encode_utf16().collect(),
                        '\t' => "Tab".encode_utf16().collect(),
                        ' ' => "Espacio".encode_utf16().collect(),
                        '\r' => "Intro".encode_utf16().collect(),
                        '\u{8}' => "Borrar".encode_utf16().collect(),
                        ch if upper && !symbols => ch.to_uppercase().map(|ch| ch as u16).collect(),
                        ch => vec![ch as u16],
                    };
                    DrawTextW(
                        dc,
                        label.as_ptr(),
                        label.len() as i32,
                        &mut rect,
                        DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                    );
                    x += width;
                }
            }
            SelectObject(dc, font);
            if !key_font.is_null() {
                DeleteObject(key_font);
            }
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
