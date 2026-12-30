//! The browser engine that shows Spotify's web player: Microsoft's WebView2, which is part of Windows.
//! Nothing here blocks, hides or rewrites anything on the page.

use std::cell::{Cell, RefCell};
use std::time::{Duration, Instant};

use fjaer::bridge::{self, Wish};
use fjaer::links::{self, Go};
use webview2_com::Microsoft::Web::WebView2::Win32::{
    COREWEBVIEW2_COLOR, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL,
    COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC, COREWEBVIEW2_PERMISSION_KIND_AUTOPLAY,
    COREWEBVIEW2_PERMISSION_STATE_ALLOW, COREWEBVIEW2_PERMISSION_STATE_DENY, COREWEBVIEW2_PROCESS_FAILED_KIND,
    COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED, COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED,
    CreateCoreWebView2EnvironmentWithOptions, GetAvailableCoreWebView2BrowserVersionString, ICoreWebView2,
    ICoreWebView2_4, ICoreWebView2_10, ICoreWebView2_13, ICoreWebView2_18, ICoreWebView2_19, ICoreWebView2Controller,
    ICoreWebView2Controller2, ICoreWebView2ControllerOptions3, ICoreWebView2Environment, ICoreWebView2Environment10,
    ICoreWebView2EnvironmentOptions, ICoreWebView2NewWindowRequestedEventArgs3,
    ICoreWebView2PermissionRequestedEventArgs3, ICoreWebView2Profile4, ICoreWebView2Settings4,
};
use webview2_com::{
    AddScriptToExecuteOnDocumentCreatedCompletedHandler, BasicAuthenticationRequestedEventHandler,
    ContainsFullScreenElementChangedEventHandler, CoreWebView2EnvironmentOptions,
    CreateCoreWebView2ControllerCompletedHandler, CreateCoreWebView2EnvironmentCompletedHandler,
    DownloadStartingEventHandler, LaunchingExternalUriSchemeEventHandler, NavigationStartingEventHandler,
    NewWindowRequestedEventHandler, PermissionRequestedEventHandler, ProcessFailedEventHandler,
    SetPermissionStateCompletedHandler, SourceChangedEventHandler, WebMessageReceivedEventHandler, take_pwstr,
};
use windows::Win32::Foundation::{E_POINTER, HWND, RECT};
use windows::Win32::UI::WindowsAndMessaging::GetClientRect;
use windows::core::{BOOL, HSTRING, Interface, PCWSTR, PWSTR, Result};

use super::{app, system};

/// Shown for the blink before the page has loaded.
const BACKGROUND: COREWEBVIEW2_COLOR = COREWEBVIEW2_COLOR { A: 255, R: 0x1b, G: 0x1d, B: 0x22 };

#[derive(Default)]
pub struct Engine {
    controller: RefCell<Option<ICoreWebView2Controller>>,
    resting: Cell<Option<(bool, bool)>>,
    crashes: Cell<[Option<Instant>; 2]>,
}

/// The installed engine's version, or `None` when Windows does not have it.
pub fn version() -> Option<String> {
    let version = read(|out| unsafe { GetAvailableCoreWebView2BrowserVersionString(PCWSTR::null(), out) });
    (!version.is_empty()).then_some(version)
}

impl Engine {
    fn controller(&self) -> Option<ICoreWebView2Controller> {
        self.controller.borrow().clone()
    }

    fn page(&self) -> Option<ICoreWebView2> {
        unsafe { self.controller()?.CoreWebView2() }.ok()
    }

    /// Starts the engine inside `window`. It reports back through the app once it is ready.
    pub fn start(&self, window: HWND) -> Result<()> {
        let folder = system::data_folder().unwrap_or_default().join("WebView2");
        let ready = CreateCoreWebView2EnvironmentCompletedHandler::create(Box::new(move |result, environment| {
            let made = result.and_then(|()| create_view(window, &environment.ok_or(E_POINTER)?));
            if let Err(error) = made {
                failed(&error);
            }
            Ok(())
        }));
        unsafe {
            let options = CoreWebView2EnvironmentOptions::default();
            // If the engine ever crashes, its crash report stays on this PC.
            options.set_is_custom_crash_reporting_enabled(true);
            let options: ICoreWebView2EnvironmentOptions = options.into();
            CreateCoreWebView2EnvironmentWithOptions(
                PCWSTR::null(),
                &HSTRING::from(folder.as_os_str()),
                &options,
                &ready,
            )
        }
    }

    pub fn source(&self) -> String {
        self.page().map(|page| read(|out| unsafe { page.Source(out) })).unwrap_or_default()
    }

    /// Asks the player page for something. Any other page never hears from the app.
    pub fn send(&self, wish: Wish) {
        if let Some(page) = self.page()
            && links::is_player(&self.source())
        {
            let _ = unsafe { page.PostWebMessageAsString(&HSTRING::from(wish.text())) };
        }
    }

    pub fn go_home(&self) {
        if let Some(page) = self.page() {
            let _ = unsafe { page.Navigate(&HSTRING::from(links::HOME)) };
        }
    }

    pub fn fill(&self, window: HWND) {
        let mut area = RECT::default();
        if let Some(controller) = self.controller() {
            unsafe {
                let _ = GetClientRect(window, &mut area);
                let _ = controller.SetBounds(area);
            }
        }
    }

    pub fn moved(&self) {
        if let Some(controller) = self.controller() {
            let _ = unsafe { controller.NotifyParentWindowPositionChanged() };
        }
    }

    pub fn focus(&self) {
        if let Some(controller) = self.controller() {
            let _ = unsafe { controller.MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC) };
        }
    }

    /// `drawing`: whether the page needs to be painted at all. `idle`: hidden with nothing playing,
    /// so its memory can be handed back to Windows. Never idle during a song, to rule out stutter.
    pub fn rest(&self, drawing: bool, idle: bool) {
        let Some(controller) = self.controller() else { return };
        if self.resting.replace(Some((drawing, idle))) == Some((drawing, idle)) {
            return;
        }
        let level = if idle {
            COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW
        } else {
            COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL
        };
        unsafe {
            if let Ok(page) = controller.CoreWebView2().and_then(|page| page.cast::<ICoreWebView2_19>()) {
                let _ = page.SetMemoryUsageTargetLevel(level);
            }
            let _ = controller.SetIsVisible(drawing);
        }
    }

    pub fn close(&self) {
        if let Some(controller) = self.controller.take() {
            let _ = unsafe { controller.Close() };
        }
    }

    /// Notes a crash. The third within a minute means that starting over does not help.
    fn hopeless(&self) -> bool {
        let [older, newer] = self.crashes.get();
        self.crashes.set([newer, Some(Instant::now())]);
        older.is_some_and(|time| time.elapsed() < Duration::from_secs(60))
    }

    /// After the whole engine went down: starts it again.
    pub fn restart(&self, window: HWND) {
        self.controller.take();
        if self.hopeless() {
            system::warn(
                Some(window),
                "Microsoft's web engine keeps stopping. Restart the PC or update Windows, then open Fjær again.",
            );
            return;
        }
        if let Err(error) = self.start(window) {
            failed(&error);
        }
    }
}

fn failed(error: &windows::core::Error) {
    let window = app().map(|app| app.window);
    system::warn(
        window,
        &format!("Microsoft's web engine did not start.\n\n{}\n({:?})", error.message(), error.code()),
    );
}

fn create_view(window: HWND, environment: &ICoreWebView2Environment) -> Result<()> {
    let ready = CreateCoreWebView2ControllerCompletedHandler::create(Box::new(move |result, controller| {
        let made = result.and_then(|()| set_up(window, controller.ok_or(E_POINTER)?));
        if let Err(error) = made {
            failed(&error);
        }
        Ok(())
    }));
    unsafe {
        // Newer engines can be told the background colour up front, which avoids a white flash.
        if let Ok(environment) = environment.cast::<ICoreWebView2Environment10>()
            && let Ok(options) = environment.CreateCoreWebView2ControllerOptions()
            && let Ok(colored) = options.cast::<ICoreWebView2ControllerOptions3>()
            && colored.SetDefaultBackgroundColor(BACKGROUND).is_ok()
        {
            return environment.CreateCoreWebView2ControllerWithOptions(window, &options, &ready);
        }
        environment.CreateCoreWebView2Controller(window, &ready)
    }
}

fn set_up(window: HWND, controller: ICoreWebView2Controller) -> Result<()> {
    let Some(app) = app() else { return Ok(()) };
    unsafe {
        let page = controller.CoreWebView2()?;

        let settings = page.Settings()?;
        settings.SetIsStatusBarEnabled(false)?;
        settings.SetAreDevToolsEnabled(false)?;
        settings.SetAreHostObjectsAllowed(false)?;
        if let Ok(settings) = settings.cast::<ICoreWebView2Settings4>() {
            settings.SetIsGeneralAutofillEnabled(false)?;
        }
        if let Ok(controller) = controller.cast::<ICoreWebView2Controller2>() {
            controller.SetDefaultBackgroundColor(BACKGROUND)?;
        }
        listen(&page)?;

        app.engine.controller.replace(Some(controller));
        app.engine.resting.set(None);
        app.engine.fill(window);
        app.settle();
        app.engine.focus();

        // Both of these have to be in place before the first page loads.
        let script = HSTRING::from(bridge::SCRIPT);
        let start = AddScriptToExecuteOnDocumentCreatedCompletedHandler::create(Box::new(move |result, _| {
            result?;
            app.engine.go_home();
            Ok(())
        }));
        let add_script = page.clone();
        allow_sound(&page, move || add_script.AddScriptToExecuteOnDocumentCreated(&script, &start))
    }
}

/// Pages may start sound only after a click, and a press on the mini player is not a click on the
/// page. So this allows it for the player's address, and for that address only.
fn allow_sound(page: &ICoreWebView2, then: impl Fn() -> Result<()> + 'static) -> Result<()> {
    let then = std::rc::Rc::new(then);
    let after = then.clone();
    let asked = || unsafe {
        page.cast::<ICoreWebView2_13>()?.Profile()?.cast::<ICoreWebView2Profile4>()?.SetPermissionState(
            COREWEBVIEW2_PERMISSION_KIND_AUTOPLAY,
            &HSTRING::from(links::HOME),
            COREWEBVIEW2_PERMISSION_STATE_ALLOW,
            &SetPermissionStateCompletedHandler::create(Box::new(move |_| after())),
        )
    };
    // An engine too old for this still plays after a click on the page.
    asked().or_else(|_| then())
}

fn listen(page: &ICoreWebView2) -> Result<()> {
    let mut token = 0;
    unsafe {
        page.add_NavigationStarting(
            &NavigationStartingEventHandler::create(Box::new(|page, args| {
                let (page, args) = (page.ok_or(E_POINTER)?, args.ok_or(E_POINTER)?);
                let (from, to) = (read(|out| page.Source(out)), read(|out| args.Uri(out)));
                match links::navigate(&from, &to, flag(|out| args.IsUserInitiated(out))) {
                    Go::Here => {
                        if let Some(app) = app() {
                            app.new_page();
                        }
                        Ok(())
                    }
                    elsewhere => {
                        if elsewhere == Go::Browser {
                            system::open_in_browser(&to);
                        }
                        args.SetCancel(true)
                    }
                }
            })),
            &mut token,
        )?;

        page.add_NewWindowRequested(
            &NewWindowRequestedEventHandler::create(Box::new(|page, args| {
                let (page, args) = (page.ok_or(E_POINTER)?, args.ok_or(E_POINTER)?);
                let (from, to) = (read(|out| page.Source(out)), read(|out| args.Uri(out)));
                let mut go = links::new_window(&from, &to, flag(|out| args.IsUserInitiated(out)));
                // Only the player itself has that button. An ad or another frame in it does not get to minimise Fjær.
                let asks = args.cast::<ICoreWebView2NewWindowRequestedEventArgs3>();
                let frame = asks.and_then(|asks| asks.OriginalSourceFrameInfo());
                if go == Go::Mini && !frame.is_ok_and(|frame| links::is_player(&read(|out| frame.Source(out)))) {
                    go = Go::Nowhere;
                }
                // First of all, so that nothing below can fail and leave the engine to open a window of its own.
                args.SetHandled(go != Go::Popup)?;
                match go {
                    Go::Here => page.Navigate(&HSTRING::from(&to))?,
                    Go::Browser => system::open_in_browser(&to),
                    Go::Mini => {
                        if let Some(app) = app() {
                            app.mini_instead();
                        }
                    }
                    Go::Popup | Go::Nowhere => {}
                }
                Ok(())
            })),
            &mut token,
        )?;

        page.add_SourceChanged(
            &SourceChangedEventHandler::create(Box::new(|_, _| {
                if let Some(app) = app() {
                    app.rename();
                }
                Ok(())
            })),
            &mut token,
        )?;

        page.add_WebMessageReceived(
            &WebMessageReceivedEventHandler::create(Box::new(|_, args| {
                let args = args.ok_or(E_POINTER)?;
                if links::is_player(&read(|out| args.Source(out)))
                    && let Some(message) = bridge::parse(&read(|out| args.TryGetWebMessageAsString(out)))
                    && let Some(app) = app()
                {
                    app.hear(message);
                }
                Ok(())
            })),
            &mut token,
        )?;

        // Music needs no camera, microphone, location or notifications, so the answer is always no.
        page.add_PermissionRequested(
            &PermissionRequestedEventHandler::create(Box::new(|_, args| {
                let args = args.ok_or(E_POINTER)?;
                if let Ok(args) = args.cast::<ICoreWebView2PermissionRequestedEventArgs3>() {
                    args.SetSavesInProfile(false)?;
                }
                args.SetState(COREWEBVIEW2_PERMISSION_STATE_DENY)
            })),
            &mut token,
        )?;

        page.add_ContainsFullScreenElementChanged(
            &ContainsFullScreenElementChangedEventHandler::create(Box::new(|page, _| {
                let page = page.ok_or(E_POINTER)?;
                if let Some(app) = app() {
                    let player = links::is_player(&read(|out| page.Source(out)));
                    app.set_fullscreen(player && flag(|out| page.ContainsFullScreenElement(out)));
                }
                Ok(())
            })),
            &mut token,
        )?;

        page.add_ProcessFailed(
            &ProcessFailedEventHandler::create(Box::new(|page, args| {
                let mut kind = COREWEBVIEW2_PROCESS_FAILED_KIND::default();
                args.ok_or(E_POINTER)?.ProcessFailedKind(&mut kind)?;
                match kind {
                    COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED => {
                        if let Some(app) = app() {
                            app.engine_stopped();
                        }
                        Ok(())
                    }
                    COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED
                        if app().is_some_and(|app| !app.engine.hopeless()) =>
                    {
                        page.ok_or(E_POINTER)?.Reload()
                    }
                    // The engine replaces its other helper processes by itself.
                    _ => Ok(()),
                }
            })),
            &mut token,
        )?;

        // Any frame in the player, an ad too, could put a password box on top of it. Spotify has no such box, so
        // there it is a trick. Sign-in pages may still ask that way, and so may a network that wants a password.
        if let Ok(page) = page.cast::<ICoreWebView2_10>() {
            page.add_BasicAuthenticationRequested(
                &BasicAuthenticationRequestedEventHandler::create(Box::new(|page, args| {
                    let (page, args) = (page.ok_or(E_POINTER)?, args.ok_or(E_POINTER)?);
                    let (from, asks) = (read(|out| page.Source(out)), read(|out| args.Uri(out)));
                    args.SetCancel(links::is_player(&from) && links::https_host(&asks).is_some())
                })),
                &mut token,
            )?;
        }

        // No page in this window gets to start another program. (The engine's own small windows follow the engine's
        // rules, which is one more reason why `links` opens them only when you click on a sign-in page.)
        if let Ok(page) = page.cast::<ICoreWebView2_18>() {
            page.add_LaunchingExternalUriScheme(
                &LaunchingExternalUriSchemeEventHandler::create(Box::new(|_, args| {
                    args.ok_or(E_POINTER)?.SetCancel(true)
                })),
                &mut token,
            )?;
        }

        // Fjær is a player, not a downloader. The engine does not say whether you clicked or a page started the
        // download by itself, so it does not go to your browser either. Links from the player to other sites do.
        if let Ok(page) = page.cast::<ICoreWebView2_4>() {
            page.add_DownloadStarting(
                &DownloadStartingEventHandler::create(Box::new(|_, args| args.ok_or(E_POINTER)?.SetCancel(true))),
                &mut token,
            )?;
        }
    }
    Ok(())
}

/// Reads one of the engine's text properties; empty if it cannot be read.
fn read(get: impl FnOnce(*mut PWSTR) -> Result<()>) -> String {
    let mut text = PWSTR::null();
    if get(&mut text).is_ok() && !text.is_null() { take_pwstr(text) } else { String::new() }
}

/// Reads one of the engine's yes-or-no properties; no if it cannot be read.
fn flag(get: impl FnOnce(*mut BOOL) -> Result<()>) -> bool {
    let mut value = BOOL(0);
    get(&mut value).is_ok() && value.as_bool()
}
