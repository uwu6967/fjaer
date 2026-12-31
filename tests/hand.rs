//! The hand and eyes of the tests: moves the real mouse and looks at the real windows.
//! Reads one command per line and answers each with one line. It is never part of a release.

#[cfg(not(windows))]
fn main() {}

#[cfg(windows)]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    use std::io::{BufRead, Write};
    use windows::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext};
    let _ = unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    for line in std::io::stdin().lock().lines() {
        let line = line?;
        let words: Vec<&str> = line.trim_end().splitn(6, ' ').collect();
        let answer = hand::obey(&words).unwrap_or_else(|error| format!("error: {error}"));
        println!("{answer}");
        std::io::stdout().flush()?;
    }
    Ok(())
}

#[cfg(windows)]
mod hand {
    use std::error::Error;
    use std::thread::sleep;
    use std::time::Duration;

    use windows::Win32::Foundation::{HWND, LPARAM, RECT, WPARAM};
    use windows::Win32::Graphics::Gdi::{
        BITMAPINFO, BITMAPINFOHEADER, BitBlt, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC,
        DeleteObject, GetDC, GetMonitorInfoW, MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MonitorFromWindow, ReleaseDC,
        SRCCOPY, SelectObject,
    };
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBD_EVENT_FLAGS, KEYBDINPUT, KEYEVENTF_KEYUP, MOUSE_EVENT_FLAGS,
        MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP, MOUSEINPUT, SendInput,
        VIRTUAL_KEY,
    };
    use windows::Win32::UI::Shell::{NIN_SELECT, NINF_KEY, NOTIFYICONIDENTIFIER, Shell_NotifyIconGetRect};
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, FindWindowW, GWL_EXSTYLE, GetClassNameW, GetForegroundWindow, GetLastActivePopup,
        GetWindowLongPtrW, GetWindowRect, GetWindowTextW, GetWindowThreadProcessId, IsIconic, IsWindowVisible,
        PostMessageW, SC_CLOSE, SC_MAXIMIZE, SC_MINIMIZE, SC_RESTORE, SetCursorPos, SetForegroundWindow, WM_APP,
        WM_CONTEXTMENU, WM_SYSCOMMAND, WS_EX_TOPMOST,
    };
    use windows::core::{BOOL, w};

    type Answer = Result<String, Box<dyn Error>>;

    pub fn obey(words: &[&str]) -> Answer {
        let number = |at: usize| -> Result<i32, Box<dyn Error>> { Ok(words.get(at).ok_or("too short")?.parse()?) };
        match words.first().copied().unwrap_or_default() {
            "windows" => windows(),
            "screen" => screen(),
            "system" => system(words.get(1).copied().unwrap_or_default()),
            "tray" => tray(words.get(1).copied().unwrap_or_default()),
            "key" => key(number(1)? as u16),
            "front" => front(),
            "look" => look([number(1)?, number(2)?, number(3)?, number(4)?], words.get(5).ok_or("no file")?),
            "move" => point(number(1)?, number(2)?),
            "click" => {
                point(number(1)?, number(2)?)?;
                button(&[MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP])
            }
            "right" => {
                point(number(1)?, number(2)?)?;
                button(&[MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP])
            }
            "double" => {
                point(number(1)?, number(2)?)?;
                button(&[MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP])
            }
            "drag" => {
                let (x, y, right, down) = (number(1)?, number(2)?, number(3)?, number(4)?);
                point(x, y)?;
                button(&[MOUSEEVENTF_LEFTDOWN])?;
                for step in 1..=10 {
                    point(x + right * step / 10, y + down * step / 10)?;
                }
                button(&[MOUSEEVENTF_LEFTUP])
            }
            other => Err(format!("unknown command {other:?}").into()),
        }
    }

    fn main_window() -> Result<HWND, Box<dyn Error>> {
        Ok(unsafe { FindWindowW(w!("Fjaer"), None) }?)
    }

    /// Every top-level window of Fjær, one after the other. Other programs have boxes and menus of the same kinds.
    fn windows() -> Answer {
        fn process(window: HWND) -> u32 {
            let mut id = 0;
            unsafe { GetWindowThreadProcessId(window, Some(&mut id)) };
            id
        }
        unsafe extern "system" fn visit(window: HWND, list: LPARAM) -> BOOL {
            let (fjaer, list) = unsafe { &mut *(list.0 as *mut (u32, Vec<String>)) };
            if process(window) != *fjaer {
                return BOOL(1);
            }
            let (mut class, mut title, mut at) = ([0u16; 64], [0u16; 512], RECT::default());
            unsafe {
                let length = GetClassNameW(window, &mut class) as usize;
                let class = String::from_utf16_lossy(&class[..length]);
                if !["Fjaer", "FjaerMini", "#32770", "#32768", "tooltips_class32"].contains(&class.as_str()) {
                    return BOOL(1);
                }
                let length = GetWindowTextW(window, &mut title) as usize;
                let title = String::from_utf16_lossy(&title[..length]);
                let on = |yes: bool| if yes { "1" } else { "" }.to_owned();
                let above = GetWindowLongPtrW(window, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 != 0;
                let state = [
                    on(IsWindowVisible(window).as_bool()),
                    on(IsIconic(window).as_bool()),
                    on(above),
                    on(GetForegroundWindow() == window),
                ];
                // Its place comes last. The other way round, a window that shows up in between has its old one.
                let _ = GetWindowRect(window, &mut at);
                let place = [at.left, at.top, at.right - at.left, at.bottom - at.top].map(|v| v.to_string());
                list.push([vec![class, title], state.to_vec(), place.to_vec()].concat().join("\x1f"));
            }
            BOOL(1)
        }
        let mut found: (u32, Vec<String>) = (process(main_window()?), Vec::new());
        unsafe { EnumWindows(Some(visit), LPARAM((&raw mut found) as isize)) }?;
        Ok(found.1.join("\x1e"))
    }

    /// The main screen without the taskbar, then all of it.
    fn screen() -> Answer {
        let mut monitor = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        unsafe {
            GetMonitorInfoW(MonitorFromWindow(HWND::default(), MONITOR_DEFAULTTOPRIMARY), &mut monitor).ok()?;
        }
        let list = [monitor.rcWork, monitor.rcMonitor].map(|r| [r.left, r.top, r.right, r.bottom]).concat();
        Ok(list.iter().map(ToString::to_string).collect::<Vec<_>>().join(" "))
    }

    /// The same message a title bar button sends.
    fn system(button: &str) -> Answer {
        let command = match button {
            "minimize" => SC_MINIMIZE,
            "maximize" => SC_MAXIMIZE,
            "restore" => SC_RESTORE,
            "close" => SC_CLOSE,
            _ => return Err("unknown button".into()),
        };
        unsafe { PostMessageW(Some(main_window()?), WM_SYSCOMMAND, WPARAM(command as usize), LPARAM(0)) }?;
        Ok("ok".into())
    }

    /// The tray icon can sit behind an arrow, so this sends what a click on it would send.
    fn tray(what: &str) -> Answer {
        let window = main_window()?;
        let id = NOTIFYICONIDENTIFIER {
            cbSize: size_of::<NOTIFYICONIDENTIFIER>() as u32,
            hWnd: window,
            uID: 1,
            ..Default::default()
        };
        let event = match what {
            "exists" => return Ok(unsafe { Shell_NotifyIconGetRect(&id) }.is_ok().to_string()),
            "click" => NIN_SELECT,
            "enter" => NIN_SELECT | NINF_KEY,
            "menu" => WM_CONTEXTMENU,
            _ => return Err("unknown event".into()),
        };
        let at = 300 | 300 << 16;
        unsafe { PostMessageW(Some(window), WM_APP + 1, WPARAM(at), LPARAM(event as isize | 1 << 16)) }?;
        Ok("ok".into())
    }

    /// Brings Fjær or its message to the front, and says whether it got there. Windows refuses that to a program that
    /// had no part in the last input, so this sends an empty one first.
    fn front() -> Answer {
        let window = unsafe { GetLastActivePopup(main_window()?) };
        send(INPUT::default())?;
        let _ = unsafe { SetForegroundWindow(window) };
        sleep(Duration::from_millis(40));
        Ok((unsafe { GetForegroundWindow() } == window).to_string())
    }

    fn send(input: INPUT) -> Result<(), Box<dyn Error>> {
        if unsafe { SendInput(&[input], size_of::<INPUT>() as i32) } == 1 { Ok(()) } else { Err("not sent".into()) }
    }

    fn point(x: i32, y: i32) -> Answer {
        unsafe { SetCursorPos(x, y) }?;
        sleep(Duration::from_millis(30));
        Ok("ok".into())
    }

    fn button(events: &[MOUSE_EVENT_FLAGS]) -> Answer {
        for &event in events {
            let mi = MOUSEINPUT { dwFlags: event, ..Default::default() };
            send(INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi } })?;
            sleep(Duration::from_millis(40));
        }
        Ok("ok".into())
    }

    fn key(code: u16) -> Answer {
        for event in [KEYBD_EVENT_FLAGS(0), KEYEVENTF_KEYUP] {
            let ki = KEYBDINPUT { wVk: VIRTUAL_KEY(code), dwFlags: event, ..Default::default() };
            send(INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki } })?;
            sleep(Duration::from_millis(40));
        }
        Ok("ok".into())
    }

    /// Saves what a part of the screen shows: rows from the top, four bytes per pixel (B, G, R, unused).
    fn look([x, y, w, h]: [i32; 4], file: &str) -> Answer {
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits = std::ptr::null_mut();
        unsafe {
            let screen = GetDC(None);
            let bitmap = CreateDIBSection(Some(screen), &info, DIB_RGB_COLORS, &mut bits, None, 0)?;
            let memory = CreateCompatibleDC(Some(screen));
            let before = SelectObject(memory, bitmap.into());
            let copied = BitBlt(memory, 0, 0, w, h, Some(screen), x, y, SRCCOPY);
            if copied.is_ok() {
                std::fs::write(file, std::slice::from_raw_parts(bits.cast::<u8>(), w as usize * h as usize * 4))?;
            }
            SelectObject(memory, before);
            let _ = DeleteDC(memory);
            let _ = DeleteObject(bitmap.into());
            ReleaseDC(None, screen);
            copied?;
        }
        Ok("ok".into())
    }
}
