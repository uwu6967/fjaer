//! Small helpers around Windows itself.

use std::path::PathBuf;

use fjaer::face::{DARK, LIGHT, Palette};
use webview2_com::take_pwstr;
use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND};
use windows::Win32::Graphics::Gdi::{
    COLOR_GRAYTEXT, COLOR_HIGHLIGHT, COLOR_HIGHLIGHTTEXT, COLOR_WINDOW, COLOR_WINDOWTEXT, GetSysColor, SYS_COLOR_INDEX,
};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, IPersistFile};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
use windows::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW};
use windows::Win32::UI::Shell::{
    FOLDERID_LocalAppData, FOLDERID_Programs, IShellLinkW, KF_FLAG_DEFAULT, SHGetKnownFolderPath, ShellExecuteW,
    ShellLink,
};
use windows::Win32::UI::WindowsAndMessaging::{
    HICON, IDYES, IMAGE_ICON, LR_DEFAULTCOLOR, LoadImageW, MB_ICONINFORMATION, MB_ICONWARNING, MB_OK, MB_YESNO,
    MESSAGEBOX_STYLE, MessageBoxW, SPI_GETHIGHCONTRAST, SW_SHOWNORMAL, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
    SystemParametersInfoW,
};
use windows::core::{GUID, HSTRING, Interface, PCWSTR, Result, w};

pub fn instance() -> HINSTANCE {
    unsafe { GetModuleHandleW(None) }.map(Into::into).unwrap_or_default()
}

fn known_folder(id: &GUID) -> Option<PathBuf> {
    let path = unsafe { SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None) }.ok()?;
    Some(take_pwstr(path).into())
}

/// Where Fjær keeps everything: `%LOCALAPPDATA%\Fjaer`. The only thing it ever puts anywhere else is
/// the Start menu shortcut, when you ask for it.
pub fn data_folder() -> Option<PathBuf> {
    known_folder(&FOLDERID_LocalAppData).map(|local| local.join("Fjaer"))
}

/// Opens a web address in the default browser. Callers pass only addresses that `links` approved.
pub fn open_in_browser(address: &str) {
    unsafe { ShellExecuteW(None, w!("open"), &HSTRING::from(address), None, None, SW_SHOWNORMAL) };
}

fn message(owner: Option<HWND>, text: &str, style: MESSAGEBOX_STYLE) -> bool {
    unsafe { MessageBoxW(owner, &HSTRING::from(text), w!("Fjær"), style) == IDYES }
}

pub fn tell(owner: Option<HWND>, text: &str) {
    message(owner, text, MB_OK | MB_ICONINFORMATION);
}

pub fn warn(owner: Option<HWND>, text: &str) {
    message(owner, text, MB_OK | MB_ICONWARNING);
}

pub fn ask(text: &str) -> bool {
    message(None, text, MB_YESNO | MB_ICONWARNING)
}

/// The app's icon from the exe, at the size asked for.
pub fn icon(size: i32) -> HICON {
    const ICON: PCWSTR = PCWSTR(std::ptr::without_provenance(1));
    let image = unsafe { LoadImageW(Some(instance()), ICON, IMAGE_ICON, size, size, LR_DEFAULTCOLOR) };
    image.map(|handle| HICON(handle.0)).unwrap_or_default()
}

/// `0xRRGGBB` to the order Windows wants, and back.
pub fn swapped(color: u32) -> COLORREF {
    COLORREF(color >> 16 & 0xff | color & 0xff00 | (color & 0xff) << 16)
}

/// Follows the contrast theme if one is on, and the light or dark app mode otherwise.
pub fn palette() -> Palette {
    if high_contrast() {
        let color = |index: SYS_COLOR_INDEX| swapped(unsafe { GetSysColor(index) }).0;
        return Palette {
            back: color(COLOR_WINDOW),
            edge: color(COLOR_WINDOWTEXT),
            text: color(COLOR_WINDOWTEXT),
            quiet: color(COLOR_GRAYTEXT),
            accent: color(COLOR_HIGHLIGHT),
            on_accent: color(COLOR_HIGHLIGHTTEXT),
        };
    }
    let mut light = 0u32;
    let mut size = size_of::<u32>() as u32;
    let found = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"),
            w!("AppsUseLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some((&raw mut light).cast()),
            Some(&raw mut size),
        )
    };
    if found.is_ok() && light == 1 { LIGHT } else { DARK }
}

fn high_contrast() -> bool {
    let size = size_of::<HIGHCONTRASTW>() as u32;
    let mut state = HIGHCONTRASTW { cbSize: size, ..Default::default() };
    let asked = unsafe {
        SystemParametersInfoW(
            SPI_GETHIGHCONTRAST,
            size,
            Some((&raw mut state).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS::default(),
        )
    };
    asked.is_ok() && state.dwFlags.contains(HCF_HIGHCONTRASTON)
}

fn start_menu_link() -> Option<PathBuf> {
    known_folder(&FOLDERID_Programs).map(|programs| programs.join("Fjær.lnk"))
}

pub fn in_start_menu() -> bool {
    start_menu_link().is_some_and(|link| link.exists())
}

/// Adds or removes the Start menu shortcut. Nothing happens here unless you pick it in the menu.
pub fn set_in_start_menu(wanted: bool) -> Result<()> {
    let link = start_menu_link().ok_or_else(windows::core::Error::from_thread)?;
    if !wanted {
        return std::fs::remove_file(link).map_err(Into::into);
    }
    let exe = std::env::current_exe()?;
    exe.metadata()?; // It may have been moved since it was started, and then the shortcut would lead nowhere.
    unsafe {
        let shortcut: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        shortcut.SetPath(&HSTRING::from(exe.as_os_str()))?;
        shortcut.SetDescription(w!("A feather-light window for Spotify's web player"))?;
        shortcut.cast::<IPersistFile>()?.Save(&HSTRING::from(link.as_os_str()), true)
    }
}
