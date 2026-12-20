use super::super::session_user::console_dword;
use std::ptr::null_mut;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const LIGHT: &[u8] = include_bytes!("../../../../configurador/Assets/DesktopController.ico");
const DARK: &[u8] = include_bytes!("../../../../configurador/Assets/DesktopController.Dark.ico");

fn dark_taskbar() -> bool {
    console_dword(
        r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize",
        "SystemUsesLightTheme",
    ) == Some(0)
}

// The build script stores each ICO frame as a PNG. Prefer the next larger
// frame at fractional scales so the shell never has to enlarge a tiny icon.
fn frame(ico: &[u8], size: i32) -> Option<&[u8]> {
    let count = u16::from_le_bytes(ico.get(4..6)?.try_into().ok()?) as usize;
    let entry = ico
        .get(6..6 + count * 16)?
        .chunks_exact(16)
        .min_by_key(|e| {
            let width = if e[0] == 0 { 256 } else { e[0] as i32 };
            (width < size, (width - size).abs())
        })?;
    let len = u32::from_le_bytes(entry[8..12].try_into().ok()?) as usize;
    let offset = u32::from_le_bytes(entry[12..16].try_into().ok()?) as usize;
    ico.get(offset..offset.checked_add(len)?)
}

pub(super) struct Artwork {
    pub handle: HICON,
    owned: bool,
}
impl Artwork {
    pub fn load() -> Self {
        Self::create(
            if dark_taskbar() { DARK } else { LIGHT },
            unsafe { GetSystemMetrics(SM_CXSMICON) }.max(16),
        )
    }
    fn create(ico: &[u8], size: i32) -> Self {
        if let Some(data) = frame(ico, size) {
            let handle = unsafe {
                CreateIconFromResourceEx(
                    data.as_ptr(),
                    data.len() as u32,
                    1,
                    0x30000,
                    size,
                    size,
                    0,
                )
            };
            if !handle.is_null() {
                return Self {
                    handle,
                    owned: true,
                };
            }
        }
        Self {
            handle: unsafe { LoadIconW(null_mut(), IDI_APPLICATION) },
            owned: false,
        }
    }
}
impl Drop for Artwork {
    fn drop(&mut self) {
        if self.owned {
            unsafe {
                DestroyIcon(self.handle);
            }
        }
    }
}

#[test]
fn both_themes_load_at_tray_sizes() {
    for size in [16, 20, 24, 28, 32, 40, 48] {
        for data in [LIGHT, DARK] {
            assert!(Artwork::create(data, size).owned);
        }
    }
    assert_ne!(frame(LIGHT, 16), frame(DARK, 16));
}
