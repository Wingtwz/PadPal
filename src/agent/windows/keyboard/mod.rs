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
    Open(Box<Overlay>),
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
        timing: (Duration, Duration),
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
                    Ok(overlay) => *self = Self::Open(Box::new(overlay)),
                    Err(error) => eprintln!("Could not open keyboard: {error}"),
                }
            }
            Self::Open(overlay) => {
                if !overlay.update(down, pad.keyboard_buttons().unwrap_or_default(), timing) {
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

struct KeyboardInput {
    previous: [bool; 8],
    repeat_at: [Option<Instant>; 8],
    symbols: bool,
    upper: bool,
    row: usize,
    col: usize,
}

impl KeyboardInput {
    fn new(previous: [bool; 8]) -> Self {
        Self {
            previous,
            repeat_at: [None; 8],
            symbols: false,
            upper: false,
            row: 1,
            col: 0,
        }
    }

    fn press(
        &mut self,
        buttons: [bool; 8],
        now: Instant,
        timing: (Duration, Duration),
        english: bool,
    ) -> Option<char> {
        let held_select = self.previous[0];
        let previous_col = self.col;
        let [select, up, lower, left, right, backspace, space, shift] = std::array::from_fn(|i| {
            if !buttons[i] {
                self.repeat_at[i] = None;
                return false;
            }
            let (delay, interval) = match i {
                1..=4 => (Duration::from_millis(360), Duration::from_millis(85)),
                7 => return !self.previous[i], // Shift toggles once per press.
                _ => timing,
            };
            if !self.previous[i] {
                self.repeat_at[i] = Some(now + delay);
                return true;
            }
            if let Some(next) = self.repeat_at[i].filter(|&next| now >= next) {
                // Keep the typing cadence without replaying missed events.
                self.repeat_at[i] = Some(if (1..=4).contains(&i) || next + interval <= now {
                    now + interval
                } else {
                    next + interval
                });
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
        let row = rows(english, self.symbols, self.upper)[self.row];
        self.col = (self.col + usize::from(right))
            .saturating_sub(usize::from(left))
            .min(row.chars().count() - 1);
        // Movement takes priority even on the frame a repeat is due.
        let cancel = held_select && (previous_row, previous_col) != (self.row, self.col);
        if cancel {
            self.repeat_at[0] = None;
        }
        let mut key = if select && !cancel {
            row.chars().nth(self.col)
        } else {
            None
        };
        if key == Some('\0') {
            self.repeat_at[0] = None;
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
        key
    }
}

#[cfg(test)]
mod input_tests {
    use super::*;

    fn press(input: &mut KeyboardInput, start: Instant, ms: u64, held: &[usize]) -> Option<char> {
        input.press(
            std::array::from_fn(|i| held.contains(&i)),
            start + Duration::from_millis(ms),
            (Duration::from_millis(500), Duration::from_millis(40)),
            false,
        )
    }

    #[test]
    fn typing_and_shortcuts_use_keyboard_timing() {
        let start = Instant::now();
        for (button, row, col, key) in [
            (0, 1, 0, 'q'),
            (0, 4, 1, '\t'),
            (0, 4, 2, ' '),
            (0, 4, 3, '\r'),
            (0, 4, 4, '\u{8}'),
            (5, 1, 0, '\u{8}'),
            (6, 1, 0, ' '),
        ] {
            let mut input = KeyboardInput::new([false; 8]);
            input.row = row;
            input.col = col;
            for (ms, expected) in [
                (0, true),
                (499, false),
                (500, true),
                (539, false),
                (540, true),
                (900, true),
                (901, false),
            ] {
                assert_eq!(
                    press(&mut input, start, ms, &[button]),
                    expected.then_some(key)
                );
            }
            assert_eq!(press(&mut input, start, 940, &[]), None);
            assert_eq!(press(&mut input, start, 941, &[button]), Some(key));
        }
    }

    #[test]
    fn movement_cancels_select_until_release_and_keeps_navigation_timing() {
        let mut input = KeyboardInput::new([false; 8]);
        let start = Instant::now();
        assert_eq!(press(&mut input, start, 0, &[0]), Some('q'));
        for (ms, col) in [(500, 1), (859, 1), (860, 2), (944, 2), (945, 3)] {
            assert_eq!(press(&mut input, start, ms, &[0, 4]), None);
            assert_eq!(input.col, col);
        }
        assert_eq!(press(&mut input, start, 1100, &[0]), None);
        press(&mut input, start, 1101, &[]);
        assert_eq!(press(&mut input, start, 1102, &[0]), Some('r'));
    }

    #[test]
    fn opening_buttons_and_layout_toggles_never_repeat() {
        let start = Instant::now();
        let mut input = KeyboardInput::new([true; 8]);
        for ms in [0, 600] {
            assert_eq!(press(&mut input, start, ms, &[0]), None);
        }
        input.row = 4;
        press(&mut input, start, 601, &[]);
        for ms in [602, 1102] {
            assert_eq!(press(&mut input, start, ms, &[0]), None);
            assert!(input.symbols);
        }
        for ms in [1103, 1603] {
            assert_eq!(press(&mut input, start, ms, &[7]), None);
            assert!(input.upper);
        }
    }
}

pub(super) struct Overlay {
    window: HWND,
    target: HWND,
    trigger: usize,
    trigger_down: bool,
    input: KeyboardInput,
    work: RECT,
    size: [i32; 2],
    position_sector: Option<i32>,
    appearance: visual::Appearance,
}

// Clockwise from right. Keep the current sector an extra 5° past either edge.
fn stick_sector([x, y]: [i16; 2], current: Option<i32>) -> Option<i32> {
    let (x, y) = (f32::from(x), f32::from(y));
    let radius = x * x + y * y;
    if radius < 9000.0 * 9000.0 {
        return None;
    }
    if radius < 16000.0 * 16000.0 {
        return current;
    }
    let angle = y.atan2(x).to_degrees();
    if let Some(sector) = current {
        let delta = (angle - sector as f32 * 45.0 + 180.0).rem_euclid(360.0) - 180.0;
        if delta.abs() <= 27.5 {
            return current;
        }
    }
    Some(((angle / 45.0).round() as i32).rem_euclid(8))
}

fn placement(work: RECT, [width, height]: [i32; 2], sector: i32) -> (i32, i32) {
    let (x, y) = [
        (1, 0),
        (1, 1),
        (0, 1),
        (-1, 1),
        (-1, 0),
        (-1, -1),
        (0, -1),
        (1, -1),
    ][sector as usize];
    let axis = |start: i32, end: i32, value: i32| {
        if value == 0 {
            start + (end - start) / 2
        } else if value < 0 {
            (start + 12).min(end)
        } else {
            (end - 12).max(start)
        }
    };
    (
        axis(work.left, work.right - width, x),
        axis(work.top, work.bottom - height, y),
    )
}

#[test]
fn keyboard_placement_eight_directions() {
    let work = RECT {
        left: -1920,
        top: 40,
        right: 0,
        bottom: 1080,
    };
    let position = |x, y| placement(work, [920, 342], stick_sector([x, y], None).unwrap());
    assert_eq!(position(0, i16::MIN), (-1420, 52));
    assert_eq!(position(30000, -8000), (-932, 389));
    assert_eq!(position(0, 30000), (-1420, 726));
    assert_eq!(position(-30000, 8000), (-1908, 389));
    assert_eq!(position(-22000, -22000), (-1908, 52));
    assert_eq!(position(18000, -24000), (-932, 52));
    assert_eq!(position(-24000, 18000), (-1908, 726));
    assert_eq!(position(22000, 22000), (-932, 726));
}

#[test]
fn rotate_without_recentering() {
    let mut current = None;
    for step in (0..=8).chain((0..8).rev()) {
        let angle = (step as f32 * 45.0).to_radians();
        current = stick_sector(
            [(angle.cos() * 20000.) as i16, (angle.sin() * 20000.) as i16],
            current,
        );
        assert_eq!(current, Some(step % 8));
    }
    assert_eq!(stick_sector([24000, 11000], Some(0)), Some(0));
    assert_eq!(stick_sector([24000, 14000], Some(0)), Some(1));
    assert_eq!(stick_sector([24000, 9500], Some(1)), Some(1));
    assert_eq!(stick_sector([24000, 6000], Some(1)), Some(0));
    assert_eq!(stick_sector([0, 11000], Some(0)), Some(0));
    assert_eq!(stick_sector([0, 0], Some(0)), None);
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
                lpszClassName: w!("PadPalKeyboard"),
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
                super::product_title().as_ptr(),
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
                window,
                target,
                trigger,
                trigger_down: true,
                input: KeyboardInput::new(previous),
                work,
                size: [width, height],
                position_sector: None,
                appearance,
            })
        }
    }

    fn reposition(&mut self, stick: [i16; 2]) {
        let next = stick_sector(stick, self.position_sector);
        if next == self.position_sector {
            return;
        }
        self.position_sector = next;
        let Some(sector) = next else { return };
        let (left, top) = placement(self.work, self.size, sector);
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

    fn update(&mut self, down: &[bool], buttons: [bool; 8], timing: (Duration, Duration)) -> bool {
        let close = down[self.trigger] && !self.trigger_down;
        self.trigger_down = down[self.trigger];
        if close || unsafe { GetForegroundWindow() } != self.target {
            return false;
        }
        let key = self
            .input
            .press(buttons, Instant::now(), timing, self.appearance.english());
        unsafe {
            let selection = self.appearance.state()
                | (self.input.row * 16 + self.input.col) as isize
                | ((self.input.upper as isize) << 8)
                | ((self.input.symbols as isize) << 9);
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
        let mut keyboard = Keyboard::Open(Box::new(overlay));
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
        WM_CLOSE => 0,      // Lifetime belongs to the agent loop.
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
