//! The mini player: a small window that stays on top while the main window is out of the way.
//! It is drawn by hand, so it costs next to nothing while it is there.

use std::cell::{Cell, RefCell};

use fjaer::bridge::{Art, Wish};
use fjaer::canvas::{Box2, Canvas};
use fjaer::face::{self, PARTS, Part, Pointer, Scene};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DWMWA_BORDER_COLOR, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DwmSetWindowAttribute,
};
use windows::Win32::Graphics::Gdi::{
    BITMAPINFO, BITMAPINFOHEADER, BeginPaint, BitBlt, CreateCompatibleDC, CreateDIBSection, CreateFontIndirectW,
    DIB_RGB_COLORS, DT_END_ELLIPSIS, DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER, DeleteDC, DeleteObject, DrawTextW,
    EndPaint, FW_NORMAL, FW_SEMIBOLD, GetMonitorInfoW, HDC, HFONT, InvalidateRect, MONITOR_DEFAULTTONEAREST,
    MONITORINFO, MonitorFromRect, PAINTSTRUCT, SRCCOPY, SelectObject, SetBkMode, SetTextColor, TRANSPARENT,
};
use windows::Win32::System::SystemServices::MK_LBUTTON;
use windows::Win32::UI::Controls::{
    ICC_BAR_CLASSES, INITCOMMONCONTROLSEX, InitCommonControlsEx, NMHDR, NMTTDISPINFOW, TOOLTIPS_CLASSW, TTF_SUBCLASS,
    TTM_ADDTOOLW, TTM_NEWTOOLRECTW, TTM_SETMAXTIPWIDTH, TTN_GETDISPINFOW, TTS_ALWAYSTIP, TTS_NOPREFIX, TTTOOLINFOW,
    WM_MOUSELEAVE,
};
use windows::Win32::UI::HiDpi::{GetDpiForWindow, SystemParametersInfoForDpi};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    ReleaseCapture, SetCapture, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CS_DBLCLKS, CreateWindowExW, DI_NORMAL, DefWindowProcW, DestroyIcon, DrawIconEx, GetClientRect, GetCursorPos,
    GetWindowRect, HTCAPTION, HWND_TOPMOST, IDC_ARROW, IDC_HAND, IsWindowVisible, LoadCursorW, MA_NOACTIVATE,
    NONCLIENTMETRICSW, RegisterClassW, SPI_GETNONCLIENTMETRICS, SW_HIDE, SWP_NOACTIVATE, SWP_NOZORDER, SWP_SHOWWINDOW,
    SendMessageW, SetCursor, SetWindowPos, SetWindowTextW, ShowWindow, WM_CLOSE, WM_DISPLAYCHANGE, WM_DPICHANGED,
    WM_ERASEBKGND, WM_EXITSIZEMOVE, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEACTIVATE, WM_MOUSEMOVE,
    WM_NCLBUTTONDOWN, WM_NOTIFY, WM_PAINT, WM_RBUTTONUP, WM_SETCURSOR, WM_SETTINGCHANGE, WNDCLASSW, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};
use windows::core::{HSTRING, PWSTR, Result, w};

use super::{App, app, system};

/// Distance from the screen's edge at first, and how close to an edge it snaps.
const MARGIN: i32 = 16;

/// Tells a tooltip to ask for its words each time it appears.
const ASK_FOR_WORDS: PWSTR = PWSTR(usize::MAX as *mut u16);

pub struct Mini {
    pub window: HWND,
    tips: HWND,
    tip: RefCell<Vec<u16>>,
    pointer: Cell<Pointer>,
    art: RefCell<Option<Art>>,
    fonts: Cell<[HFONT; 3]>,
}

pub fn create() -> Result<Mini> {
    let instance = Some(system::instance());
    unsafe {
        let class = WNDCLASSW {
            style: CS_DBLCLKS,
            lpfnWndProc: Some(on_message),
            hInstance: system::instance(),
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            lpszClassName: w!("FjaerMini"),
            ..Default::default()
        };
        RegisterClassW(&class);
        let style = WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
        let window =
            CreateWindowExW(style, w!("FjaerMini"), w!("Fjær"), WS_POPUP, 0, 0, 10, 10, None, None, instance, None)?;
        // Windows 11 rounds the corners; Windows 10 does not know these and keeps them square.
        let round = DWMWCP_ROUND;
        let _ = DwmSetWindowAttribute(window, DWMWA_WINDOW_CORNER_PREFERENCE, (&raw const round).cast(), 4);

        let _ = InitCommonControlsEx(&INITCOMMONCONTROLSEX {
            dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32,
            dwICC: ICC_BAR_CLASSES,
        });
        let style = WS_POPUP | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(TTS_ALWAYSTIP | TTS_NOPREFIX);
        let tips = CreateWindowExW(
            WS_EX_TOPMOST,
            TOOLTIPS_CLASSW,
            None,
            style,
            0,
            0,
            0,
            0,
            Some(window),
            None,
            instance,
            None,
        )?;
        SendMessageW(tips, TTM_SETMAXTIPWIDTH, None, Some(LPARAM(480)));

        let mini = Mini {
            window,
            tips,
            tip: RefCell::default(),
            pointer: Cell::default(),
            art: RefCell::default(),
            fonts: Cell::default(),
        };
        for id in 0..PARTS.len() {
            mini.tell_tips(TTM_ADDTOOLW, id);
        }
        mini.rescale();
        Ok(mini)
    }
}

impl Mini {
    fn scale(&self) -> f32 {
        unsafe { GetDpiForWindow(self.window) }.max(96) as f32 / 96.0
    }

    fn size(&self) -> (i32, i32) {
        ((face::WIDTH * self.scale()).round() as i32, (face::HEIGHT * self.scale()).round() as i32)
    }

    pub fn shown(&self) -> bool {
        unsafe { IsWindowVisible(self.window) }.as_bool()
    }

    pub fn hide(&self) {
        let _ = unsafe { ShowWindow(self.window, SW_HIDE) };
    }

    /// Shows it at `at`, or in the bottom right corner the first time, without taking the keyboard.
    pub fn show(&self, at: Option<[i32; 2]>) {
        let [x, y] = at.unwrap_or([i32::MAX / 2, i32::MAX / 2]);
        self.place(x, y);
    }

    /// Moves to a spot that is fully on a screen, sticking to edges that are close.
    fn place(&self, x: i32, y: i32) {
        // A screen with another scale changes the size on arrival, so then it takes a second try.
        for _ in 0..2 {
            let (w, h) = self.size();
            let wanted = RECT { left: x, top: y, right: x.saturating_add(w), bottom: y.saturating_add(h) };
            let mut monitor = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            unsafe {
                let _ = GetMonitorInfoW(MonitorFromRect(&wanted, MONITOR_DEFAULTTONEAREST), &mut monitor);
                let room = monitor.rcWork;
                let x = snap(x, room.left, room.right - w);
                let y = snap(y, room.top, room.bottom - h);
                let _ = SetWindowPos(self.window, Some(HWND_TOPMOST), x, y, w, h, SWP_NOACTIVATE | SWP_SHOWWINDOW);
            }
            if self.size() == (w, h) {
                break;
            }
        }
    }

    pub fn position(&self) -> [i32; 2] {
        let mut area = RECT::default();
        let _ = unsafe { GetWindowRect(self.window, &mut area) };
        [area.left, area.top]
    }

    pub fn repaint(&self) {
        let _ = unsafe { InvalidateRect(Some(self.window), None, false) };
    }

    pub fn rename(&self, name: &str) {
        let _ = unsafe { SetWindowTextW(self.window, &HSTRING::from(name)) };
        self.repaint();
    }

    /// Takes a new cover. If it has the wrong size for this screen, returns the right one to ask for.
    pub fn set_art(&self, art: Option<Art>) -> Option<Wish> {
        let wanted = face::cover_pixels(self.scale());
        if art.as_ref().is_some_and(|art| art.size != wanted) {
            return Some(Wish::Art(wanted));
        }
        self.art.replace(art);
        self.repaint();
        None
    }

    /// Fonts, colours and button places for the current screen and theme.
    pub fn rescale(&self) {
        let dpi = unsafe { GetDpiForWindow(self.window) }.max(96);
        let mut metrics = NONCLIENTMETRICSW { cbSize: size_of::<NONCLIENTMETRICSW>() as u32, ..Default::default() };
        unsafe {
            let (size, out) = (metrics.cbSize, (&raw mut metrics).cast());
            let _ = SystemParametersInfoForDpi(SPI_GETNONCLIENTMETRICS.0, size, Some(out), 0, dpi);
        }
        let font = |height: f32, weight| {
            let mut font = metrics.lfMessageFont;
            font.lfHeight = -(height * self.scale()).round() as i32;
            font.lfWeight = weight;
            unsafe { CreateFontIndirectW(&font) }
        };
        let new = [font(14.0, FW_SEMIBOLD.0 as i32), font(12.5, FW_NORMAL.0 as i32), font(11.0, FW_NORMAL.0 as i32)];
        for old in self.fonts.replace(new) {
            let _ = unsafe { DeleteObject(old.into()) };
        }
        for id in 0..PARTS.len() {
            self.tell_tips(TTM_NEWTOOLRECTW, id);
        }
        let edge = system::swapped(system::palette().edge);
        let _ = unsafe { DwmSetWindowAttribute(self.window, DWMWA_BORDER_COLOR, (&raw const edge).cast(), 4) };
        self.repaint();
    }

    fn tell_tips(&self, message: u32, id: usize) {
        let mut tool = TTTOOLINFOW {
            cbSize: size_of::<TTTOOLINFOW>() as u32,
            uFlags: TTF_SUBCLASS,
            hwnd: self.window,
            uId: id,
            rect: pixels(PARTS[id].area(), self.scale()),
            lpszText: ASK_FOR_WORDS,
            ..Default::default()
        };
        unsafe { SendMessageW(self.tips, message, None, Some(LPARAM((&raw mut tool).expose_provenance() as isize))) };
    }

    fn paint(&self, app: &App) {
        let mut paint = PAINTSTRUCT::default();
        unsafe {
            let screen = BeginPaint(self.window, &mut paint);
            let mut area = RECT::default();
            let _ = GetClientRect(self.window, &mut area);
            if area.right > 0 && area.bottom > 0 {
                let _ = self.compose(app, screen, area.right, area.bottom);
            }
            let _ = EndPaint(self.window, &paint);
        }
    }

    /// Draws into memory first, then copies the finished picture to the screen, so nothing flickers.
    unsafe fn compose(&self, app: &App, screen: HDC, width: i32, height: i32) -> Result<()> {
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height, // rows from the top
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits = std::ptr::null_mut();
        unsafe {
            let bitmap = CreateDIBSection(Some(screen), &info, DIB_RGB_COLORS, &mut bits, None, 0)?;
            let memory = CreateCompatibleDC(Some(screen));
            let before = SelectObject(memory, bitmap.into());

            let (scale, palette, track) = (self.scale(), system::palette(), app.track.borrow().clone());
            let art = self.art.borrow();
            let pixels = std::slice::from_raw_parts_mut(bits.cast::<u32>(), width as usize * height as usize);
            let scene = Scene { scale, palette, track: &track, art: art.as_ref(), pointer: self.pointer.get() };
            face::draw(&mut Canvas::new(width as usize, pixels), &scene);

            if art.is_none() {
                let (x, y, size) = face::cover_place(scale);
                let icon = system::icon(size);
                let _ = DrawIconEx(memory, x, y, icon, size, size, 0, None, DI_NORMAL);
                let _ = DestroyIcon(icon);
            }
            SetBkMode(memory, TRANSPARENT);
            let title = if track.title.is_empty() { "Nothing playing" } else { &track.title };
            let lines = [(face::TITLE, title, palette.text), (face::ARTIST, &track.artist, palette.quiet)];
            let source = [(face::SOURCE, "Spotify", palette.quiet)];
            for ((area, words, color), font) in lines.into_iter().chain(source).zip(self.fonts.get()) {
                SelectObject(memory, font.into());
                SetTextColor(memory, system::swapped(color));
                let mut words: Vec<u16> = words.encode_utf16().collect();
                if !words.is_empty() {
                    let mut area = self::pixels(area, scale);
                    DrawTextW(
                        memory,
                        &mut words,
                        &mut area,
                        DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX | DT_VCENTER,
                    );
                }
            }

            let copied = BitBlt(screen, 0, 0, width, height, Some(memory), 0, 0, SRCCOPY);
            SelectObject(memory, before);
            let _ = DeleteDC(memory);
            let _ = DeleteObject(bitmap.into());
            copied
        }
    }

    fn point(&self, pointer: Pointer) {
        if self.pointer.replace(pointer) != pointer {
            self.repaint();
        }
    }

    fn part(&self, l: LPARAM) -> Option<Part> {
        let (x, y) = (l.0 as i16, (l.0 >> 16) as i16);
        face::part_at(f32::from(x) / self.scale(), f32::from(y) / self.scale())
    }

    fn pressed(&self, part: Option<Part>) {
        unsafe {
            if let Some(part) = part.filter(|&part| part != Part::Names) {
                SetCapture(self.window);
                self.point(Pointer { on: Some(part), down: true });
            } else {
                // Everything that is not a button moves the window.
                let _ = ReleaseCapture();
                SendMessageW(self.window, WM_NCLBUTTONDOWN, Some(WPARAM(HTCAPTION as usize)), None);
            }
        }
    }
}

fn pixels(area: Box2, scale: f32) -> RECT {
    let area = face::scaled(area, scale);
    RECT {
        left: area.x.round() as i32,
        top: area.y.round() as i32,
        right: (area.x + area.w).round() as i32,
        bottom: (area.y + area.h).round() as i32,
    }
}

fn snap(value: i32, low: i32, high: i32) -> i32 {
    if value > high + 2 * MARGIN {
        (high - MARGIN).max(low)
    } else if value < low + MARGIN / 2 {
        low
    } else if value > high - MARGIN / 2 {
        high.max(low)
    } else {
        value
    }
}

extern "system" fn on_message(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let otherwise = || unsafe { DefWindowProcW(window, message, w, l) };
    let Some(app) = app().filter(|app| app.mini.window == window) else { return otherwise() };
    let mini = &app.mini;
    match message {
        WM_PAINT => mini.paint(app),
        WM_ERASEBKGND => return LRESULT(1),
        // A click on the mini player must not take you out of your game or document.
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        WM_MOUSEMOVE => {
            // A press lasts until the button is up, even if Windows takes the mouse away for a moment.
            if !(mini.pointer.get().down && w.0 & MK_LBUTTON.0 as usize != 0) {
                mini.point(Pointer { on: mini.part(l), down: false });
                let size = size_of::<TRACKMOUSEEVENT>() as u32;
                let mut leave =
                    TRACKMOUSEEVENT { cbSize: size, dwFlags: TME_LEAVE, hwndTrack: window, ..Default::default() };
                let _ = unsafe { TrackMouseEvent(&mut leave) };
            }
        }
        WM_MOUSELEAVE => mini.point(Pointer::default()),
        WM_LBUTTONDOWN => mini.pressed(mini.part(l)),
        WM_LBUTTONDBLCLK => match mini.part(l) {
            None | Some(Part::Names) => app.open(),
            button => mini.pressed(button),
        },
        WM_LBUTTONUP => {
            let Pointer { on, down } = mini.pointer.get();
            if down {
                let _ = unsafe { ReleaseCapture() };
                let part = mini.part(l);
                mini.point(Pointer { on: part, down: false });
                if let Some(part) = part.filter(|_| part == on) {
                    app.press(part);
                }
            }
        }
        WM_RBUTTONUP => {
            let mut at = POINT::default();
            let _ = unsafe { GetCursorPos(&mut at) };
            app.menu(at);
        }
        WM_SETCURSOR if mini.pointer.get().on == Some(Part::Cover) => {
            unsafe { SetCursor(LoadCursorW(None, IDC_HAND).ok()) };
            return LRESULT(1);
        }
        WM_NOTIFY => {
            let note = unsafe { &*(l.0 as *const NMHDR) };
            if note.code == TTN_GETDISPINFOW {
                let words = PARTS.get(note.idFrom).map(|part| part.tip(&app.track.borrow())).unwrap_or_default();
                let mut tip = mini.tip.borrow_mut();
                *tip = words.encode_utf16().chain([0]).collect();
                unsafe { (*(l.0 as *mut NMTTDISPINFOW)).lpszText = PWSTR(tip.as_mut_ptr()) };
            }
        }
        WM_EXITSIZEMOVE => {
            let [x, y] = mini.position();
            mini.place(x, y);
            app.settings.borrow_mut().mini_at = Some(mini.position());
        }
        WM_DPICHANGED => {
            let area = unsafe { &*(l.0 as *const RECT) };
            let (width, height) = mini.size();
            let _ = unsafe {
                SetWindowPos(window, None, area.left, area.top, width, height, SWP_NOZORDER | SWP_NOACTIVATE)
            };
            mini.rescale();
            app.engine.send(Wish::Art(face::cover_pixels(mini.scale())));
        }
        WM_DISPLAYCHANGE | WM_SETTINGCHANGE if mini.shown() => {
            let [x, y] = mini.position();
            mini.place(x, y);
        }
        WM_CLOSE => app.press(Part::Close),
        _ => return otherwise(),
    }
    LRESULT(0)
}
