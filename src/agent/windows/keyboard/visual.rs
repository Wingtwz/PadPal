use super::*;
use windows_sys::Win32::Foundation::HANDLE;

const GEOM: &[u8] = include_bytes!("../../../manager/Fonts/Geom.ttf");

// LocalSettings.KeyboardFlags: low two bits select palette, then system font and English.
// The stick comes from the active profile and is only part of the window state.
const LEFT_STICK: u32 = 16;

pub(super) struct Appearance {
    flags: u32,
    font: HANDLE,
}
impl Appearance {
    pub fn load(position_axis: i32) -> Self {
        let flags = super::super::appearance_flags() & 15;
        Self::new(flags | if position_axis == 0 { LEFT_STICK } else { 0 })
    }
    fn new(mut flags: u32) -> Self {
        let mut count = 0;
        let font = if flags & 4 == 0 {
            unsafe {
                AddFontMemResourceEx(
                    GEOM.as_ptr().cast(),
                    GEOM.len() as u32,
                    null(),
                    &raw mut count,
                )
            }
        } else {
            null_mut()
        };
        if font.is_null() {
            flags |= 4;
        }
        Self { flags, font }
    }
    pub fn state(&self) -> isize {
        (self.flags as isize) << 10
    }
    pub fn english(&self) -> bool {
        self.flags & 8 != 0
    }
}
impl Drop for Appearance {
    fn drop(&mut self) {
        if !self.font.is_null() {
            unsafe {
                RemoveFontMemResourceEx(self.font);
            }
        }
    }
}

// Windows supplies the work area in the window's DPI coordinate space.
pub(super) fn size(w: i32, h: i32) -> [i32; 2] {
    let width = 920.min((w - 24).max(1)).min(((h - 24) * 920 / 342).max(1));
    [width, (width * 342 / 920).max(1)]
}

fn rgb(hex: u32) -> u32 {
    hex.swap_bytes() >> 8
}
const PALETTES: [[u32; 6]; 4] = [
    [0x202925, 0x303b34, 0x414741, 0xfaf3e6, 0xabd29c, 0x101512],
    [0x212337, 0x32354c, 0x41435b, 0xf7f6ff, 0xb9a7ff, 0x101512],
    [0xf8eddf, 0xfff9f2, 0xdacfc1, 0x30201a, 0xac3e10, 0xffffff],
    [0x18191b, 0x292b2e, 0x393a3c, 0xf5f6f7, 0x96dafa, 0x101512],
];

unsafe fn label(dc: HDC, mut rect: RECT, color: u32, value: &str) {
    let mut buf = [0u16; 32];
    let mut len = 0;
    for (out, ch) in buf.iter_mut().zip(value.encode_utf16()) {
        *out = ch;
        len += 1;
    }
    SetTextColor(dc, color);
    DrawTextW(
        dc,
        buf.as_ptr(),
        len,
        &mut rect,
        DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
    );
}

// GDI's Ellipse has a hard one-pixel edge. Blend the two edges of the
// stroke against the panel once per paint, then reuse it for all four hints.
fn hint_ring(diameter: i32, bg: u32, accent: u32) -> Vec<u32> {
    let center = diameter as f32 * 0.5;
    let stroke = (diameter as f32 / 16.0).max(1.0);
    let radius = center - stroke * 0.5;
    let mut pixels = Vec::with_capacity((diameter * diameter) as usize);
    for y in 0..diameter {
        for x in 0..diameter {
            let dx = x as f32 + 0.5 - center;
            let dy = y as f32 + 0.5 - center;
            let distance = ((dx * dx + dy * dy).sqrt() - radius).abs();
            let alpha = (stroke * 0.5 + 0.5 - distance).clamp(0.0, 1.0);
            let channel = |shift: u32| {
                let a = ((bg >> shift) & 255) as f32;
                let b = ((accent >> shift) & 255) as f32;
                (a + (b - a) * alpha).round() as u32
            };
            // COLORREF is 0x00BBGGRR, a 32-bit BI_RGB pixel is 0x00RRGGBB.
            pixels.push(channel(0) << 16 | channel(8) << 8 | channel(16));
        }
    }
    pixels
}

pub(super) unsafe fn paint(dc: HDC, area: RECT, state: usize) {
    if area.right <= 0 || area.bottom <= 0 {
        return;
    }
    let selected = state & 255;
    let upper = state & 256 != 0;
    let symbols = state & 512 != 0;
    let flags = state >> 10;
    let english = flags & 8 != 0;
    let [bg, key, action, ink, accent, on] = PALETTES[flags & 3].map(rgb);
    let scale = |v: i32| (v * area.right + 460) / 920;
    let rect = |x: i32, y: i32, w: i32, h: i32| RECT {
        left: scale(x),
        top: scale(y),
        right: scale(x + w),
        bottom: scale(y + h),
    };
    let saved = SaveDC(dc);
    if saved == 0 {
        return;
    }
    SetBkMode(dc, TRANSPARENT as i32);
    let brush = GetStockObject(DC_BRUSH);
    SelectObject(dc, brush);
    SelectObject(dc, GetStockObject(DC_PEN));
    SetDCBrushColor(dc, bg);
    FillRect(dc, &area, brush);
    SetDCPenColor(dc, rgb([0x535953, 0x55556a, 0xc8bcad, 0x4d4e50][flags & 3]));
    RoundRect(dc, 0, 0, area.right, area.bottom, scale(36), scale(36));
    let family = if flags & 4 == 0 {
        w!("Geom")
    } else {
        w!("Segoe UI")
    };
    let fonts = [24, 17, 15].map(|px| {
        CreateFontW(
            -scale(px).max(1),
            0,
            0,
            0,
            550,
            0,
            0,
            0,
            DEFAULT_CHARSET as u32,
            0,
            0,
            CLEARTYPE_QUALITY as u32,
            0,
            family,
        )
    });
    let actions = if english {
        ["123 / #", "Tab", "Space", "Enter", "Backspace"]
    } else {
        ["123 / #", "Tab", "Espacio", "Intro", "Borrar"]
    };
    for (r, line) in rows(english, symbols, upper).iter().enumerate() {
        let special = r == 4;
        SelectObject(dc, fonts[special as usize]);
        let mut x = 18;
        for (c, ch) in line.chars().enumerate() {
            let width = 89 * if special { ACTION_WIDTHS[c] } else { 1 };
            let cell = rect(x, 16 + 54 * r as i32, width - 6, 48);
            let active = r * 16 + c == selected;
            if active {
                SetDCBrushColor(dc, bg);
                SetDCPenColor(dc, accent);
                RoundRect(
                    dc,
                    cell.left - 2,
                    cell.top - 2,
                    cell.right + 2,
                    cell.bottom + 2,
                    scale(16) + 4,
                    scale(16) + 4,
                );
            }
            let fill = if active {
                accent
            } else if special {
                action
            } else {
                key
            };
            SetDCBrushColor(dc, fill);
            SetDCPenColor(dc, fill);
            RoundRect(
                dc,
                cell.left,
                cell.top,
                cell.right,
                cell.bottom,
                scale(16),
                scale(16),
            );
            let mut utf8 = [0; 4];
            let value = if !special {
                ch.encode_utf8(&mut utf8) as &str
            } else if symbols && c == 0 {
                "ABC"
            } else {
                actions[c]
            };
            label(dc, cell, if active { on } else { ink }, value);
            x += width;
        }
    }
    SelectObject(dc, fonts[2]);
    let shift = match (english, symbols, upper) {
        (true, false, _) => "Shift",
        (true, true, false) => "More symbols",
        (true, true, true) => "Symbols",
        (false, false, _) => "Mayús",
        (false, true, false) => "Más símbolos",
        (false, true, true) => "Símbolos",
    };
    let hints = if english {
        ["Navigate", "Type", "Backspace", "Space", shift, "Move"]
    } else {
        ["Navegar", "Escribir", "Borrar", "Espacio", shift, "Mover"]
    };
    SetDCPenColor(dc, accent);
    SetDCBrushColor(dc, bg);
    let diameter = scale(24).max(1);
    let ring = hint_ring(diameter, bg, accent);
    let mut info = BITMAPINFO::default();
    info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
    info.bmiHeader.biWidth = diameter;
    info.bmiHeader.biHeight = -diameter;
    info.bmiHeader.biPlanes = 1;
    info.bmiHeader.biBitCount = 32;
    let stick = if flags & LEFT_STICK as usize != 0 {
        "LS"
    } else {
        "RS"
    };
    let widths = hints.map(|hint| {
        let mut extent = Default::default();
        let text: Vec<_> = hint.encode_utf16().collect();
        GetTextExtentPoint32W(dc, text.as_ptr(), text.len() as i32, &mut extent);
        extent.cx + scale(4)
    });
    let span = scale(884) - widths.iter().sum::<i32>() - scale(32) * hints.len() as i32;
    let mut offset = scale(18);
    for (i, (hint, width)) in hints.iter().zip(widths).enumerate() {
        let x = offset + span * i as i32 / (hints.len() as i32 - 1);
        offset += width + scale(32);
        let y = scale(299);
        if i == 0 {
            let coords = [
                (-4, -10),
                (4, -10),
                (4, -4),
                (10, -4),
                (10, 4),
                (4, 4),
                (4, 10),
                (-4, 10),
                (-4, 4),
                (-10, 4),
                (-10, -4),
                (-4, -4),
            ];
            let points = coords.map(|(dx, dy)| windows_sys::Win32::Foundation::POINT {
                x: x + scale(12 + dx),
                y: y + scale(12 + dy),
            });
            Polygon(dc, points.as_ptr(), points.len() as i32);
        } else {
            let circle = RECT {
                left: x,
                top: y,
                right: x + scale(24),
                bottom: y + scale(24),
            };
            let d = diameter as u32;
            if SetDIBitsToDevice(
                dc,
                x,
                y,
                d,
                d,
                0,
                0,
                0,
                d,
                ring.as_ptr().cast(),
                &info,
                DIB_RGB_COLORS,
            ) == 0
            {
                Ellipse(dc, circle.left, circle.top, circle.right, circle.bottom);
            }
            label(dc, circle, accent, ["", "A", "X", "B", "Y", stick][i]);
        }
        let left = x + scale(32);
        label(
            dc,
            RECT {
                left,
                top: y,
                right: left + width,
                bottom: y + scale(24),
            },
            ink,
            hint,
        );
    }
    RestoreDC(dc, saved);
    for font in fonts {
        if !font.is_null() {
            DeleteObject(font);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hint_ring_has_symmetric_soft_edges() {
        for d in [16usize, 17, 24] {
            let ring = hint_ring(d as i32, rgb(0x202925), rgb(0xabd29c));
            assert_eq!(ring[0], 0x202925);
            assert_eq!(ring[d / 2 * d + d / 2], 0x202925);
            assert!(ring.iter().any(|&p| p > 0x202925 && p < 0xabd29c));
            for y in 0..d {
                for x in 0..d {
                    assert_eq!(ring[y * d + x], ring[y * d + d - 1 - x]);
                    assert_eq!(ring[y * d + x], ring[x * d + y]);
                }
            }
        }
    }
    #[test]
    fn layout_matches_navigation() {
        for english in [false, true] {
            for symbols in [false, true] {
                for upper in [false, true] {
                    let page = rows(english, symbols, upper);
                    assert!(page[..4].iter().all(|s| s.chars().count() == 10));
                    assert_eq!(page[4], ACTIONS);
                }
            }
        }
        assert_eq!(rows(false, false, true)[2], "ASDFGHJKLÑ");
        assert_eq!(rows(true, false, true)[0], "!@#$%^&*()");
        assert_eq!(ACTION_WIDTHS.iter().sum::<i32>(), 10);
        for (w, h) in [(640, 480), (800, 300), (1920, 1080)] {
            let [x, y] = size(w, h);
            assert!(x <= w - 24 && y <= h - 24 && x <= 920);
        }
    }

    #[test]
    #[ignore = "Run in isolation on Windows to count process-wide GDI objects"]
    fn keyboard_graphics_cycles() {
        use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetGuiResources};
        unsafe {
            let count = || GetGuiResources(GetCurrentProcess(), 0);
            let mut initial = 0;
            for n in 0..=64 {
                let flags = n % 16;
                let appearance = Appearance::new(flags);
                assert_eq!(appearance.flags, flags);
                let dc = CreateCompatibleDC(null_mut());
                assert!(!dc.is_null());
                let (w, h) = if n % 2 == 0 { (920, 342) } else { (640, 238) };
                let mut info = BITMAPINFO::default();
                info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
                info.bmiHeader.biWidth = w;
                info.bmiHeader.biHeight = -h;
                info.bmiHeader.biPlanes = 1;
                info.bmiHeader.biBitCount = 32;
                let mut pixels = null_mut();
                let bitmap =
                    CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut pixels, null_mut(), 0);
                assert!(!bitmap.is_null());
                let old = SelectObject(dc, bitmap);
                paint(
                    dc,
                    RECT {
                        left: 0,
                        top: 0,
                        right: w,
                        bottom: h,
                    },
                    appearance.state() as usize | (n as usize / 16 % 4) << 8 | 36,
                );
                GdiFlush();
                if let Some(dir) = std::env::var_os("KEYBOARD_RENDER_DIR") {
                    if n < 16 {
                        let data =
                            std::slice::from_raw_parts(pixels.cast::<u8>(), (w * h * 4) as usize);
                        std::fs::write(
                            std::path::PathBuf::from(dir).join(format!("{n}.bgra")),
                            data,
                        )
                        .unwrap();
                    }
                }
                SelectObject(dc, old);
                DeleteObject(bitmap);
                DeleteDC(dc);
                drop(appearance);
                if n == 0 {
                    initial = count();
                }
            }
            println!(
                "GDI objects after warmup: {initial}, after 64 cycles: {}",
                count()
            );
            assert_eq!(initial, count());
        }
    }
}
