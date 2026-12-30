//! The app: one main window with Spotify's web player in it, a tray icon and the mini player.
//!
//! Everything runs on one thread. State sits in cells, and no borrow is ever held across a call into
//! Windows, because Windows may call straight back into this code.

mod engine;
mod mini;
mod system;
mod tray;

use std::cell::{Cell, RefCell};

use fjaer::bridge::{Message, Track, Wish};
use fjaer::face::Part;
use fjaer::links;
use fjaer::settings::Settings;
use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DWMWA_CAPTION_COLOR, DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute};
use windows::Win32::Graphics::Gdi::{
    CreateSolidBrush, GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow,
};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
use windows::Win32::System::LibraryLoader::{LOAD_LIBRARY_SEARCH_SYSTEM32, SetDefaultDllDirectories};
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Shell::{NIN_BALLOONUSERCLICK, NIN_SELECT, NINF_KEY};
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, CW_USEDEFAULT, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW,
    FindWindowW, GWL_STYLE, GetMessageW, GetSystemMetrics, GetWindowLongPtrW, GetWindowPlacement,
    GetWindowThreadProcessId, HWND_TOP, ICON_BIG, ICON_SMALL, IDC_ARROW, IsIconic, IsWindowVisible, LoadCursorW,
    MINMAXINFO, MSG, PostMessageW, PostQuitMessage, RegisterClassW, RegisterWindowMessageW, SC_MINIMIZE,
    SIZE_MINIMIZED, SM_CXICON, SM_CXSMICON, SW_HIDE, SW_MINIMIZE, SW_RESTORE, SW_SHOW, SW_SHOWMAXIMIZED,
    SW_SHOWMINIMIZED, SW_SHOWMINNOACTIVE, SW_SHOWNORMAL, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOOWNERZORDER,
    SWP_NOZORDER, SendMessageW, SetForegroundWindow, SetWindowLongPtrW, SetWindowPlacement, SetWindowPos,
    SetWindowTextW, ShowWindow, TranslateMessage, WINDOW_EX_STYLE, WINDOWPLACEMENT, WM_APP, WM_CLOSE, WM_CONTEXTMENU,
    WM_DESTROY, WM_DPICHANGED, WM_ENDSESSION, WM_GETMINMAXINFO, WM_MOVE, WM_SETFOCUS, WM_SETICON, WM_SETTINGCHANGE,
    WM_SIZE, WM_SYSCOMMAND, WM_THEMECHANGED, WNDCLASSW, WPF_RESTORETOMAXIMIZED, WS_MAXIMIZE, WS_OVERLAPPEDWINDOW,
};
use windows::core::{HSTRING, Result, w};

use engine::Engine;
use mini::Mini;
use tray::Choice;

/// Sent to ourselves when the whole engine went down.
const ENGINE_STOPPED: u32 = WM_APP + 2;

/// Enter or Space on the tray icon. The `windows` crate has its two halves, but not the whole.
const NIN_KEYSELECT: u32 = NIN_SELECT | NINF_KEY;

pub struct App {
    pub window: HWND,
    pub engine: Engine,
    pub mini: Mini,
    pub settings: RefCell<Settings>,
    pub track: RefCell<Track>,
    /// This page has played something. Before that, the engine must not treat it as hidden:
    /// a page that has never been visible does not get to start its first song.
    played: Cell<bool>,
    /// Where the window was before the page went fullscreen.
    windowed: Cell<Option<WINDOWPLACEMENT>>,
}

thread_local! {
    static APP: Cell<Option<&'static App>> = const { Cell::new(None) };
}

fn app() -> Option<&'static App> {
    APP.get()
}

pub fn run() {
    if let Err(error) = start() {
        system::warn(None, &format!("Fjær could not start.\n\n{}\n({:?})", error.message(), error.code()));
    }
}

fn start() -> Result<()> {
    unsafe {
        // The exe may be started from a downloads folder, so never load a library that lies next to it.
        let _ = SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32);
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;

        // Only one Fjær at a time: a second start just brings the first one forward.
        let _only = CreateMutexW(None, true, w!("Local\\Fjaer"));
        if GetLastError() == ERROR_ALREADY_EXISTS {
            if let Ok(window) = FindWindowW(w!("Fjaer"), None) {
                let mut process = 0;
                GetWindowThreadProcessId(window, Some(&mut process));
                let _ = AllowSetForegroundWindow(process);
                let _ = PostMessageW(Some(window), open_message(), WPARAM(0), LPARAM(0));
            }
            return Ok(());
        }
        if engine::version().is_none() {
            if system::ask(
                "Fjær shows Spotify with Microsoft Edge WebView2, a free part of Windows that is missing on this PC.\n\n\
                 Open Microsoft's download page?",
            ) {
                system::open_in_browser("https://developer.microsoft.com/microsoft-edge/webview2/consumer/");
            }
            return Ok(());
        }

        let settings = load_settings();
        let window = create_window()?;
        let app: &'static App = Box::leak(Box::new(App {
            window,
            engine: Engine::default(),
            mini: mini::create()?,
            settings: RefCell::new(settings),
            track: RefCell::default(),
            played: Cell::new(false),
            windowed: Cell::new(None),
        }));
        APP.set(Some(app));
        app.show_first_time();
        tray::add(window, "Fjær");
        app.engine.start(window)?;

        let mut message = MSG::default();
        while GetMessageW(&mut message, None, 0, 0).0 > 0 {
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
    Ok(())
}

fn create_window() -> Result<HWND> {
    let instance = system::instance();
    unsafe {
        let class = WNDCLASSW {
            lpfnWndProc: Some(on_message),
            hInstance: instance,
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            hbrBackground: CreateSolidBrush(system::swapped(fjaer::face::DARK.back)),
            lpszClassName: w!("Fjaer"),
            ..Default::default()
        };
        RegisterClassW(&class);
        let window = CreateWindowExW(
            WINDOW_EX_STYLE::default(),
            w!("Fjaer"),
            w!("Fjær"),
            WS_OVERLAPPEDWINDOW,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            None,
            None,
            Some(instance),
            None,
        )?;
        for (which, size) in [(ICON_SMALL, SM_CXSMICON), (ICON_BIG, SM_CXICON)] {
            let icon = system::icon(GetSystemMetrics(size));
            SendMessageW(window, WM_SETICON, Some(WPARAM(which as usize)), Some(LPARAM(icon.0 as isize)));
        }
        // A dark title bar, black on Windows 11, so that the frame and the page look like one thing.
        let (dark, black) = (1i32, 0u32);
        let _ = DwmSetWindowAttribute(window, DWMWA_USE_IMMERSIVE_DARK_MODE, (&raw const dark).cast(), 4);
        let _ = DwmSetWindowAttribute(window, DWMWA_CAPTION_COLOR, (&raw const black).cast(), 4);
        Ok(window)
    }
}

fn settings_file() -> Option<std::path::PathBuf> {
    system::data_folder().map(|folder| folder.join("settings.txt"))
}

fn load_settings() -> Settings {
    let text = settings_file().and_then(|file| std::fs::read_to_string(file).ok());
    Settings::parse(&text.unwrap_or_default())
}

fn open_message() -> u32 {
    unsafe { RegisterWindowMessageW(w!("Fjaer.Open")) }
}

fn taskbar_created() -> u32 {
    unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) }
}

impl App {
    // --- what the page says ---------------------------------------------------------------------

    /// A new document is loading, so everything the last one said is out of date.
    fn new_page(&self) {
        self.played.set(false);
        self.track.replace(Track::default());
        let _ = self.mini.set_art(None);
        self.rename();
        self.settle();
    }

    fn hear(&self, message: Message) {
        match message {
            Message::Track(track) => {
                if track.playing {
                    self.played.set(true);
                }
                self.track.replace(track);
                self.rename();
                self.settle();
            }
            Message::Art(art) => {
                if let Some(wish) = self.mini.set_art(art) {
                    self.engine.send(wish);
                }
            }
        }
    }

    /// Puts the song in the title bar, the tray and the mini player. On any page that is not the
    /// player, such as a sign-in page, the title shows the site instead, since there is no address bar.
    fn rename(&self) {
        let source = self.engine.source();
        let song = self.track.borrow().line();
        let site = links::https_host(&source).filter(|_| !links::is_player(&source));
        let title = match (site, &song) {
            (Some(site), _) => format!("{site} – Fjær"),
            (None, Some(song)) => format!("{song} – Fjær"),
            (None, None) => "Fjær".to_owned(),
        };
        let _ = unsafe { SetWindowTextW(self.window, &HSTRING::from(title)) };
        let song = song.as_deref().unwrap_or("Fjær");
        tray::rename(self.window, song);
        self.mini.rename(song);
    }

    // --- what you do ----------------------------------------------------------------------------

    fn press(&self, part: Part) {
        match part {
            Part::Cover => self.open(),
            Part::Previous => self.engine.send(Wish::Previous),
            Part::Toggle => self.engine.send(Wish::Toggle),
            Part::Next => self.engine.send(Wish::Next),
            Part::Close => {
                self.settings.borrow_mut().mini = false;
                self.settle();
            }
            Part::Names => {}
        }
    }

    /// The page's own miniplayer button. The engine is waiting for an answer at this point, and hiding
    /// its page meanwhile would lock both up, so the window only asks to be minimised.
    fn mini_instead(&self) {
        self.settings.borrow_mut().mini = true;
        let minimise = WPARAM(SC_MINIMIZE as usize);
        let _ = unsafe { PostMessageW(Some(self.window), WM_SYSCOMMAND, minimise, LPARAM(0)) };
    }

    fn menu(&self, at: POINT) {
        let (track, settings) = (self.track.borrow().clone(), self.settings.borrow().clone());
        let choice = tray::menu(self.mini.window, at, &track, &settings, system::in_start_menu());
        match choice {
            Some(Choice::Open) => self.open(),
            Some(Choice::Wish(wish)) => self.engine.send(wish),
            Some(Choice::Mini) => {
                self.settings.borrow_mut().mini = !settings.mini;
                if !settings.mini && self.visible() && track.line().is_some() {
                    let _ = unsafe { ShowWindow(self.window, SW_MINIMIZE) };
                }
                self.settle();
            }
            Some(Choice::KeepPlaying) => self.settings.borrow_mut().keep_playing = !settings.keep_playing,
            Some(Choice::StartMenu) => {
                if let Err(error) = system::set_in_start_menu(!system::in_start_menu()) {
                    system::warn(Some(self.window), &format!("That did not work.\n\n{}", error.message()));
                }
            }
            Some(Choice::Reload) => {
                self.engine.go_home();
                self.open();
            }
            Some(Choice::About) => system::tell(
                Some(self.window),
                &format!(
                    "Fjær {}\nA feather-light window for Spotify's web player.\n\n\
                     Web engine: Microsoft WebView2 {}\nSettings and sign-in: {}\n\n\
                     The engine includes Microsoft Defender SmartScreen, which sends information to Microsoft \
                     as described in the Microsoft Privacy Statement (aka.ms/privacy).\n\n\
                     Fjær is not made, approved or supported by Spotify.",
                    env!("CARGO_PKG_VERSION"),
                    engine::version().unwrap_or_default(),
                    system::data_folder().unwrap_or_default().display(),
                ),
            ),
            Some(Choice::Quit) => self.quit(),
            None => {}
        }
    }

    // --- windows --------------------------------------------------------------------------------

    fn visible(&self) -> bool {
        unsafe { IsWindowVisible(self.window).as_bool() && !IsIconic(self.window).as_bool() }
    }

    /// The screen the window is on: all of it, and the part without the taskbar.
    fn screen(&self) -> Option<MONITORINFO> {
        let mut screen = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let found = unsafe { GetMonitorInfoW(MonitorFromWindow(self.window, MONITOR_DEFAULTTONEAREST), &mut screen) };
        found.as_bool().then_some(screen)
    }

    /// Brings everything in line with whether the main window can be seen and a song is playing.
    fn settle(&self) {
        let visible = self.visible();
        let (playing, song) = (self.track.borrow().playing, self.track.borrow().line().is_some());

        let (mini, at) = (self.settings.borrow().mini, self.settings.borrow().mini_at);
        let shown = self.mini.shown();
        // It appears with the first song and then stays, also when the page is quiet for a moment.
        let wanted = mini && !visible && (song || shown);
        if wanted && !shown {
            self.mini.show(at);
        } else if !wanted && shown {
            self.mini.hide();
        }
        self.engine.rest(visible || !self.played.get(), !visible && !playing && self.played.get());
    }

    fn show_first_time(&self) {
        let settings = self.settings.borrow().clone();
        unsafe {
            if let Some([x, y, w, h]) = settings.window {
                let placement = WINDOWPLACEMENT {
                    length: size_of::<WINDOWPLACEMENT>() as u32,
                    showCmd: (if settings.maximized { SW_SHOWMAXIMIZED } else { SW_SHOWNORMAL }).0 as u32,
                    rcNormalPosition: RECT { left: x, top: y, right: x.saturating_add(w), bottom: y.saturating_add(h) },
                    ..Default::default()
                };
                // On a screen with another scale, Windows resizes the window as it arrives there. So it goes there
                // unseen first, and gets the size that was saved after that. Not with SW_HIDE: a shortcut that says
                // "Run: Minimized" only counts for the first call that shows or hides the window.
                let _ = SetWindowPos(self.window, None, x, y, w, h, SWP_NOZORDER | SWP_NOACTIVATE);
                let _ = SetWindowPlacement(self.window, &placement);
            } else {
                if let Some(screen) = self.screen() {
                    let room = screen.rcWork;
                    let scaled = |size: u32| (size * GetDpiForWindow(self.window).max(96) / 96) as i32;
                    let w = scaled(1180).min((room.right - room.left) * 9 / 10);
                    let h = scaled(780).min((room.bottom - room.top) * 9 / 10);
                    let (x, y) = ((room.left + room.right - w) / 2, (room.top + room.bottom - h) / 2);
                    let _ = SetWindowPos(self.window, None, x, y, w, h, SWP_NOZORDER | SWP_NOACTIVATE);
                }
                let _ = ShowWindow(self.window, SW_SHOWNORMAL);
            }
        }
    }

    pub fn open(&self) {
        unsafe {
            let _ = ShowWindow(self.window, if IsIconic(self.window).as_bool() { SW_RESTORE } else { SW_SHOW });
            let _ = SetForegroundWindow(self.window);
        }
        self.settle();
    }

    /// The close button: out of the way while a song plays, gone for good otherwise.
    fn close(&self) {
        let (playing, keep) = (self.track.borrow().playing, self.settings.borrow().keep_playing);
        if !(playing && keep) {
            return self.quit();
        }
        self.set_fullscreen(false);
        let _ = unsafe { ShowWindow(self.window, SW_HIDE) };
        self.settle();
        if !self.settings.replace_with(|now| Settings { hinted: true, ..now.clone() }).hinted {
            tray::hint(
                self.window,
                "Still playing",
                "Click the feather next to the clock to come back, or right-click it to quit. \
                 No feather? It is behind the small arrow (^) there.",
            );
        }
        self.save();
    }

    fn quit(&self) {
        self.save();
        self.engine.close();
        let _ = unsafe { DestroyWindow(self.window) };
    }

    fn save(&self) {
        let mut placement = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
        let known = match self.windowed.get() {
            Some(windowed) => {
                placement = windowed;
                true
            }
            None => unsafe { GetWindowPlacement(self.window, &mut placement) }.is_ok(),
        };
        if known {
            let area = placement.rcNormalPosition;
            let maximized = placement.showCmd == SW_SHOWMAXIMIZED.0 as u32
                || placement.showCmd == SW_SHOWMINIMIZED.0 as u32 && placement.flags.contains(WPF_RESTORETOMAXIMIZED);
            let mut settings = self.settings.borrow_mut();
            settings.window = Some([area.left, area.top, area.right - area.left, area.bottom - area.top]);
            settings.maximized = maximized;
        }
        if let Some(file) = settings_file() {
            let _ = std::fs::write(file, self.settings.borrow().text());
        }
    }

    /// The page wants to fill the screen (or stop doing so), for example for a video.
    fn set_fullscreen(&self, on: bool) {
        if on == self.windowed.get().is_some() {
            return;
        }
        let frame = WS_OVERLAPPEDWINDOW.0 as isize;
        unsafe {
            let style = GetWindowLongPtrW(self.window, GWL_STYLE);
            if on {
                let mut placement =
                    WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
                let Some(screen) = self.screen() else { return };
                if GetWindowPlacement(self.window, &mut placement).is_err() {
                    return;
                }
                self.windowed.set(Some(placement));
                // A window that still counts as maximised would not be put back afterwards.
                SetWindowLongPtrW(self.window, GWL_STYLE, style & !(frame | WS_MAXIMIZE.0 as isize));
                let RECT { left, top, right, bottom } = screen.rcMonitor;
                let flags = SWP_NOOWNERZORDER | SWP_FRAMECHANGED;
                let _ = SetWindowPos(self.window, Some(HWND_TOP), left, top, right - left, bottom - top, flags);
            } else if let Some(mut placement) = self.windowed.take() {
                SetWindowLongPtrW(self.window, GWL_STYLE, style | frame);
                if IsIconic(self.window).as_bool() {
                    // Nobody asked for the window, so it stays minimised. This is how it comes back when you open it.
                    let maximized = placement.showCmd == SW_SHOWMAXIMIZED.0 as u32;
                    placement.flags = if maximized { WPF_RESTORETOMAXIMIZED } else { Default::default() };
                    placement.showCmd = SW_SHOWMINNOACTIVE.0 as u32;
                }
                let _ = SetWindowPlacement(self.window, &placement);
            }
        }
    }

    /// Called from inside the engine, which is too early to start a new one, so ask for it instead.
    fn engine_stopped(&self) {
        let _ = unsafe { PostMessageW(Some(self.window), ENGINE_STOPPED, WPARAM(0), LPARAM(0)) };
    }
}

extern "system" fn on_message(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let otherwise = || unsafe { DefWindowProcW(window, message, w, l) };
    let Some(app) = app() else { return otherwise() };
    match message {
        WM_SIZE => {
            if w.0 as u32 != SIZE_MINIMIZED {
                app.engine.fill(window);
            }
            app.settle();
        }
        WM_MOVE => app.engine.moved(),
        WM_SETFOCUS => app.engine.focus(),
        WM_GETMINMAXINFO => {
            let least = |size: u32| (size * unsafe { GetDpiForWindow(window) }.max(96) / 96) as i32;
            let limits = unsafe { &mut *(l.0 as *mut MINMAXINFO) };
            limits.ptMinTrackSize = POINT { x: least(480), y: least(360) };
        }
        WM_DPICHANGED => {
            let RECT { left, top, right, bottom } = unsafe { *(l.0 as *const RECT) };
            let flags = SWP_NOZORDER | SWP_NOACTIVATE;
            let _ = unsafe { SetWindowPos(window, None, left, top, right - left, bottom - top, flags) };
        }
        WM_SETTINGCHANGE | WM_THEMECHANGED => {
            app.mini.rescale();
            return otherwise();
        }
        WM_CLOSE => app.close(),
        WM_ENDSESSION if w.0 != 0 => {
            app.save();
            app.engine.close();
        }
        WM_DESTROY => {
            tray::remove(window);
            unsafe { PostQuitMessage(0) };
        }
        tray::MESSAGE => match (l.0 & 0xffff) as u32 {
            NIN_SELECT | NIN_KEYSELECT | NIN_BALLOONUSERCLICK => app.open(),
            WM_CONTEXTMENU => app.menu(POINT { x: i32::from(w.0 as i16), y: i32::from((w.0 >> 16) as i16) }),
            _ => {}
        },
        ENGINE_STOPPED => {
            app.set_fullscreen(false);
            app.new_page();
            app.engine.restart(window);
        }
        other if other == open_message() => app.open(),
        other if other == taskbar_created() => {
            tray::add(window, "Fjær");
            app.rename();
        }
        _ => return otherwise(),
    }
    LRESULT(0)
}
