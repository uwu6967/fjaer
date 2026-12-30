//! The feather next to the clock, and its menu.

use fjaer::bridge::{Track, Wish};
use fjaer::settings::Settings;
use windows::Win32::Foundation::{HWND, LPARAM, POINT, WPARAM};
use windows::Win32::UI::Shell::{
    NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIIF_USER, NIM_ADD, NIM_DELETE, NIM_MODIFY, NIM_SETVERSION,
    NOTIFYICON_VERSION_4, NOTIFYICONDATAW, Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DestroyMenu, GetForegroundWindow, GetSystemMetrics, MENU_ITEM_FLAGS, MF_CHECKED,
    MF_GRAYED, MF_SEPARATOR, MF_STRING, PostMessageW, SM_CXSMICON, SetForegroundWindow, SetMenuDefaultItem,
    TPM_NONOTIFY, TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenuEx, WM_APP, WM_NULL,
};
use windows::core::{HSTRING, PCWSTR};

use super::system;

/// Sent to the main window when something happens to the tray icon.
pub const MESSAGE: u32 = WM_APP + 1;

fn icon(window: HWND) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW { cbSize: size_of::<NOTIFYICONDATAW>() as u32, hWnd: window, uID: 1, ..Default::default() }
}

fn copy(text: &str, field: &mut [u16]) {
    let room = field.len() - 1;
    let mut length = 0;
    for c in text.chars() {
        if length + c.len_utf16() > room {
            break;
        }
        length += c.encode_utf16(&mut field[length..]).len();
    }
    field[length] = 0;
}

pub fn add(window: HWND, tip: &str) {
    let mut data = icon(window);
    data.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP;
    data.uCallbackMessage = MESSAGE;
    data.hIcon = system::icon(unsafe { GetSystemMetrics(SM_CXSMICON) });
    copy(tip, &mut data.szTip);
    data.Anonymous.uVersion = NOTIFYICON_VERSION_4;
    unsafe {
        let _ = Shell_NotifyIconW(NIM_ADD, &data);
        let _ = Shell_NotifyIconW(NIM_SETVERSION, &data);
    }
}

pub fn rename(window: HWND, tip: &str) {
    let mut data = icon(window);
    data.uFlags = NIF_TIP | NIF_SHOWTIP;
    copy(tip, &mut data.szTip);
    let _ = unsafe { Shell_NotifyIconW(NIM_MODIFY, &data) };
}

pub fn hint(window: HWND, title: &str, text: &str) {
    let mut data = icon(window);
    data.uFlags = NIF_INFO;
    data.dwInfoFlags = NIIF_USER;
    copy(title, &mut data.szInfoTitle);
    copy(text, &mut data.szInfo);
    let _ = unsafe { Shell_NotifyIconW(NIM_MODIFY, &data) };
}

pub fn remove(window: HWND) {
    let _ = unsafe { Shell_NotifyIconW(NIM_DELETE, &icon(window)) };
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Choice {
    Wish(Wish),
    Open,
    Mini,
    KeepPlaying,
    StartMenu,
    Reload,
    About,
    Quit,
}

/// Shows the menu and waits for a choice. `owner` gets the keyboard meanwhile. It must not be the main
/// window: that one passes the keyboard on to the page, and it would jump in front of other windows.
pub fn menu(owner: HWND, at: POINT, track: &Track, settings: &Settings, in_start_menu: bool) -> Option<Choice> {
    let when = |on: bool, flag: MENU_ITEM_FLAGS| if on { flag } else { MF_STRING };
    let any = track.line().is_some();
    let items = [
        Some((Choice::Open, "&Open Fjær", MF_STRING)),
        None,
        Some((Choice::Wish(Wish::Toggle), if track.playing { "&Pause" } else { "&Play" }, when(!any, MF_GRAYED))),
        Some((Choice::Wish(Wish::Next), "&Next", when(!track.can_next, MF_GRAYED))),
        Some((Choice::Wish(Wish::Previous), "P&revious", when(!track.can_previous, MF_GRAYED))),
        None,
        Some((Choice::Mini, "&Mini player", when(settings.mini, MF_CHECKED))),
        Some((Choice::KeepPlaying, "&Keep playing when closed", when(settings.keep_playing, MF_CHECKED))),
        Some((Choice::StartMenu, "&Show in Start menu", when(in_start_menu, MF_CHECKED))),
        None,
        Some((Choice::Reload, "Re&load Spotify", MF_STRING)),
        Some((Choice::About, "&About", MF_STRING)),
        Some((Choice::Quit, "&Quit", MF_STRING)),
    ];
    unsafe {
        let menu = CreatePopupMenu().ok()?;
        for (i, item) in items.iter().enumerate() {
            let _ = match item {
                Some((_, text, flags)) => AppendMenuW(menu, *flags, i + 1, &HSTRING::from(*text)),
                None => AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null()),
            };
        }
        let _ = SetMenuDefaultItem(menu, 1, 0);
        // Without the foreground and the empty message, the menu stays open when you click elsewhere.
        let before = GetForegroundWindow();
        let _ = SetForegroundWindow(owner);
        let flags = (TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON).0;
        let picked = TrackPopupMenuEx(menu, flags, at.x, at.y, owner, None).0 as usize;
        let _ = PostMessageW(Some(owner), WM_NULL, WPARAM(0), LPARAM(0));
        // Give the keyboard back, unless you closed the menu by clicking on another window.
        if GetForegroundWindow() == owner {
            let _ = SetForegroundWindow(before);
        }
        let _ = DestroyMenu(menu);
        items.get(picked.checked_sub(1)?)?.map(|(choice, ..)| choice)
    }
}
