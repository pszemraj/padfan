//! Windows light/dark mode and the colors of padfan's own windows.

use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::{ERROR_SUCCESS, HWND};
use windows_sys::Win32::Graphics::Dwm::{DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute};
use windows_sys::Win32::System::LibraryLoader::{
    GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
};
use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
use windows_sys::Win32::UI::Controls::SetWindowTheme;

use crate::hardware::wide;

/// An opaque red, green, blue color.
pub(crate) type Rgb = [u8; 3];

/// Colors for one Windows app theme.
#[derive(Debug, PartialEq)]
pub(crate) struct Palette {
    pub(crate) dark: bool,
    pub(crate) window: Rgb,
    pub(crate) card: Rgb,
    pub(crate) hover: Rgb,
    pub(crate) grid: Rgb,
    pub(crate) text: Rgb,
    pub(crate) muted: Rgb,
    pub(crate) accent: Rgb,
    pub(crate) on_accent: Rgb,
    pub(crate) warning: Rgb,
}

static DARK: Palette = Palette {
    dark: true,
    window: [24, 29, 36],
    card: [33, 40, 49],
    hover: [46, 56, 68],
    grid: [55, 66, 79],
    text: [240, 246, 250],
    muted: [156, 171, 184],
    accent: [69, 201, 225],
    on_accent: [8, 28, 38],
    warning: [255, 176, 32],
};

static LIGHT: Palette = Palette {
    dark: false,
    window: [244, 247, 249],
    card: [255, 255, 255],
    hover: [226, 235, 240],
    grid: [221, 228, 233],
    text: [20, 31, 41],
    muted: [91, 107, 120],
    accent: [0, 122, 153],
    on_accent: [255, 255, 255],
    warning: [168, 92, 0],
};

/// Selects the colors for the user's current Windows app theme.
///
/// # Returns
///
/// The dark palette if apps are set to dark mode, otherwise the light palette.
pub(crate) fn palette() -> &'static Palette {
    let mut light = 1u32;
    let mut size = size_of::<u32>() as u32;
    // SAFETY: NUL-terminated names and a DWORD output with its exact size.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            wide(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize").as_ptr(),
            wide("AppsUseLightTheme").as_ptr(),
            RRF_RT_REG_DWORD,
            null_mut(),
            (&raw mut light).cast(),
            &mut size,
        )
    };
    if status == ERROR_SUCCESS && light == 0 {
        &DARK
    } else {
        &LIGHT
    }
}

/// Lets native menus follow the Windows app theme, now and after it changes.
///
/// Windows has no documented call for this. The uxtheme ordinals have been stable
/// since Windows 10 1903; if they are missing, menus stay light.
pub(crate) fn follow_system_menus() {
    const REFRESH_COLOR_POLICY: usize = 104;
    const SET_PREFERRED_APP_MODE: usize = 135;
    const FLUSH_MENU_THEMES: usize = 136;
    const ALLOW_DARK: i32 = 1;
    // SAFETY: uxtheme is loaded from System32 and stays loaded for the process.
    // Both exports take the argument and return types given here.
    unsafe {
        let module = LoadLibraryExW(
            wide("uxtheme.dll").as_ptr(),
            null_mut(),
            LOAD_LIBRARY_SEARCH_SYSTEM32,
        );
        if module.is_null() {
            return;
        }
        // GetProcAddress accepts an ordinal in place of a name pointer.
        let refresh = GetProcAddress(module, REFRESH_COLOR_POLICY as *const u8);
        let set_mode = GetProcAddress(module, SET_PREFERRED_APP_MODE as *const u8);
        let flush = GetProcAddress(module, FLUSH_MENU_THEMES as *const u8);
        if let (Some(refresh), Some(set_mode), Some(flush)) = (refresh, set_mode, flush) {
            let refresh: unsafe extern "system" fn() = std::mem::transmute(refresh);
            let set_mode: unsafe extern "system" fn(i32) -> i32 = std::mem::transmute(set_mode);
            let flush: unsafe extern "system" fn() = std::mem::transmute(flush);
            refresh();
            set_mode(ALLOW_DARK);
            flush();
        }
    }
}

/// Matches a window's title bar to a theme. Unsupported systems keep the default.
///
/// # Arguments
///
/// * `window` - A top-level window owned by the calling thread.
/// * `palette` - The theme to match.
pub(crate) fn style_frame(window: HWND, palette: &Palette) {
    let dark = i32::from(palette.dark);
    // SAFETY: the attribute is a BOOL supplied with its exact size.
    unsafe {
        DwmSetWindowAttribute(
            window,
            DWMWA_USE_IMMERSIVE_DARK_MODE as u32,
            (&raw const dark).cast(),
            size_of::<i32>() as u32,
        )
    };
}

/// Matches a native child control to a theme.
///
/// # Arguments
///
/// * `control` - A control owned by the calling thread.
/// * `palette` - The theme to match.
pub(crate) fn style_control(control: HWND, palette: &Palette) {
    let name = wide(if palette.dark {
        "DarkMode_Explorer"
    } else {
        "Explorer"
    });
    // SAFETY: the NUL-terminated theme name is live for the call.
    unsafe { SetWindowTheme(control, name.as_ptr(), null()) };
}

#[cfg(test)]
mod tests {
    use super::*;

    fn luminance(color: Rgb) -> f64 {
        let [r, g, b] = color.map(|channel| {
            let value = f64::from(channel) / 255.0;
            if value <= 0.04045 {
                value / 12.92
            } else {
                ((value + 0.055) / 1.055).powf(2.4)
            }
        });
        0.2126 * r + 0.7152 * g + 0.0722 * b
    }

    fn contrast(a: Rgb, b: Rgb) -> f64 {
        let (a, b) = (luminance(a), luminance(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    #[test]
    fn text_meets_wcag_aa_contrast_in_both_themes() {
        for palette in [&DARK, &LIGHT] {
            for (text, background) in [
                (palette.text, palette.window),
                (palette.text, palette.card),
                (palette.text, palette.hover),
                (palette.muted, palette.window),
                (palette.muted, palette.card),
                (palette.warning, palette.window),
                (palette.on_accent, palette.accent),
                (palette.accent, palette.card),
            ] {
                let ratio = contrast(text, background);
                assert!(ratio >= 4.5, "{text:?} on {background:?}: {ratio:.2}");
            }
        }
    }
}
