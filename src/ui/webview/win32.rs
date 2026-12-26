//! One WebView2 child window per tab. Initialization and callbacks run on
//! winit's STA thread. Only data crosses the boundary into the egui frame.
#[path = "win_dialogs.rs"]
mod dialogs;
#[cfg(test)]
#[path = "tests.rs"]
mod tests;

use anyhow::{Context as _, ensure};
use eframe::egui;
use std::{
    cell::{Cell, OnceCell, RefCell},
    collections::VecDeque,
    path::Path,
    rc::{Rc, Weak},
    time::Duration,
};
use webview2_com::{
    AcceleratorKeyPressedEventHandler, AddScriptToExecuteOnDocumentCreatedCompletedHandler,
    CapturePreviewCompletedHandler, ContentLoadingEventHandler,
    CreateCoreWebView2ControllerCompletedHandler, CreateCoreWebView2EnvironmentCompletedHandler,
    DocumentTitleChangedEventHandler, ExecuteScriptCompletedHandler, FocusChangedEventHandler,
    FrameChildFrameCreatedEventHandler, FrameCreatedEventHandler,
    FrameWebMessageReceivedEventHandler, LaunchingExternalUriSchemeEventHandler,
    Microsoft::Web::WebView2::Win32::*, NavigationCompletedEventHandler,
    NavigationStartingEventHandler, NewWindowRequestedEventHandler, SourceChangedEventHandler,
    WebMessageReceivedEventHandler, WebResourceRequestedEventHandler, take_pwstr,
};
use windows::{
    Win32::{
        Foundation::{HWND, RECT},
        System::Com::{
            COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize, IStream, STREAM_SEEK_END,
            STREAM_SEEK_SET,
        },
        UI::{
            Input::KeyboardAndMouse::{
                GetFocus, GetKeyState, SetFocus, VK_CONTROL, VK_MENU, VK_SHIFT,
            },
            Shell::SHCreateMemStream,
            WindowsAndMessaging::{GetForegroundWindow, IsChild, IsWindow},
        },
    },
    core::{BOOL, HSTRING, Interface, PCWSTR, PWSTR},
};

use super::{
    Event, Lead, Seen, Shield, browser_shortcut, forget_focus, password_entered, watch, web_url,
};
use crate::{
    blocklist::{Cover, List},
    store::Blocking,
};

/// The one message that initd takes from a page. The watch script runs beside
/// the page's own code here, so a page can send it too. That only closes its
/// own site to agents.
const PASSWORD: &str = "initd:password";
const SAY: &str = r#"(() => {
    const host = window.chrome?.webview, post = host?.postMessage;
    return word => { if (post && word.startsWith("password ")) post.call(host, "initd:password"); };
})()"#;

// Match every successful CoInitializeEx, including S_FALSE when winit has
// already initialized OLE. This field drops after all WebView interfaces.
struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { CoUninitialize() }
    }
}

struct Controller(ICoreWebView2Controller);
impl Drop for Controller {
    fn drop(&mut self) {
        // Close detaches the child HWND and releases all event handlers.
        unsafe {
            let _ = self.0.Close();
        }
    }
}

pub(in crate::ui) struct WebView {
    state: Rc<State>,
    _apartment: Apartment,
}

struct State {
    parent: HWND,
    ctx: egui::Context,
    events: RefCell<VecDeque<Event>>,
    native: OnceCell<(Controller, ICoreWebView2)>,
    pending: RefCell<Option<String>>,
    navigation: Cell<Option<u64>>,
    rect: Cell<Option<[i32; 4]>>,
    has_content: Cell<bool>,
    /// The watch script is in place, so a page may load.
    watching: Cell<bool>,
    session_only: bool,
    page: RefCell<String>,
    lead: Lead,
    /// The page on its way. Its own request is never blocked.
    next: RefCell<String>,
    blocking: RefCell<Blocking>,
    shield: Cell<Shield>,
    /// Whether WebView2 asks about each request, and about those of all frames.
    asked: Cell<Option<bool>>,
    /// An agent has acted, and the next page may be its doing.
    agent: Cell<bool>,
    /// What an agent does in the page can move the keyboard there.
    borrowed: Cell<bool>,
    /// An agent uses the page, so the first thing that the user does here counts.
    watched: Cell<bool>,
    dialogs: dialogs::Dialogs,
}

impl Drop for WebView {
    fn drop(&mut self) {
        // The page waits for its answers, and the view closes after this.
        self.state.settle();
    }
}

/// A script that initd runs may count as a user's gesture for a few seconds.
const GESTURE: Duration = Duration::from_secs(6);

impl WebView {
    pub(in crate::ui) fn new(
        hwnd: isize,
        profile: &Path,
        ctx: egui::Context,
        session_only: bool,
    ) -> anyhow::Result<Self> {
        let parent = HWND(hwnd as _);
        ensure!(
            unsafe { IsWindow(Some(parent)).as_bool() },
            "Invalid browser parent window"
        );
        std::fs::create_dir_all(profile)?;
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()? };
        let apartment = Apartment;
        let state = Rc::new(State {
            parent,
            ctx,
            events: RefCell::default(),
            native: OnceCell::new(),
            pending: RefCell::default(),
            navigation: Cell::new(None),
            rect: Cell::new(None),
            has_content: Cell::new(false),
            watching: Cell::new(false),
            session_only,
            page: RefCell::default(),
            lead: Lead::default(),
            next: RefCell::default(),
            blocking: RefCell::new(Blocking::none()),
            shield: Cell::new(Shield::Set(Cover::Off)),
            asked: Cell::new(None),
            agent: Cell::new(false),
            borrowed: Cell::new(false),
            watched: Cell::new(false),
            dialogs: Default::default(),
        });
        // Closing a tab may race either stage. No COM callback owns the tab.
        let weak = Rc::downgrade(&state);
        let created =
            CreateCoreWebView2EnvironmentCompletedHandler::create(Box::new(move |status, env| {
                if let Some(state) = weak.upgrade() {
                    let result = (|| -> anyhow::Result<()> {
                        status?;
                        let env = env.context("Missing WebView2 environment")?;
                        state.create_controller(env, session_only)
                    })();
                    state.report(result);
                }
                Ok(())
            }));
        unsafe {
            CreateCoreWebView2EnvironmentWithOptions(
                PCWSTR::null(),
                &HSTRING::from(profile),
                None,
                &created,
            )
        }
        .context("Could not start Microsoft Edge WebView2")?;
        Ok(Self {
            state,
            _apartment: apartment,
        })
    }

    /// The settings for ads and trackers. A page that is there already keeps
    /// what it loaded. The list needs no folder here.
    pub(in crate::ui) fn blocking(&self, blocking: &Blocking, _profile: &Path) {
        if *self.state.blocking.borrow() != *blocking {
            self.state.blocking.replace(blocking.clone());
        }
        self.state.ask();
    }

    /// What happened to ads and trackers on the page on show.
    pub(in crate::ui) fn shield(&self) -> Shield {
        self.state.shield.get()
    }

    pub(in crate::ui) fn poll(&mut self) -> Option<Event> {
        self.state.events.borrow_mut().pop_front()
    }

    pub(in crate::ui) fn bounds(&self, rect: Option<[i32; 4]>) {
        let rect = rect.filter(|[l, t, r, b]| r > l && b > t);
        let old = self.state.rect.replace(rect);
        if old != rect
            && let Some((controller, _)) = self.state.native.get()
        {
            if rect.is_none() {
                self.focus_parent();
            }
            self.state
                .report(self.state.place(&controller.0).map_err(Into::into));
        }
    }

    /// [`Event::Used`] follows once the user clicks something that WebView2
    /// reports. It does not report every click.
    pub(in crate::ui) fn tell_use(&self) {
        self.state.watched.set(true);
    }

    /// There is none here yet. The page is a window of its own, and one above
    /// it that swallows a click would be worse. The bar says who is there.
    pub(in crate::ui) fn cursor(&self, _: Option<super::Pointer>) {}

    /// Whether the page has the keyboard.
    pub(in crate::ui) fn typing(&self) -> bool {
        // SAFETY: plain questions about windows of this thread.
        unsafe { IsChild(self.state.parent, GetFocus()).as_bool() }
    }

    pub(in crate::ui) fn focus_parent(&self) {
        self.state.focus_parent();
    }

    /// Something else in initd has the focus. Nothing here keeps a page from
    /// taking the keyboard back.
    pub(in crate::ui) fn stay_away(&self) {}

    /// Before an agent acts here: neither its action nor a page that comes of
    /// it gets what the user is typing.
    pub(in crate::ui) fn before_agent(&self) {
        self.state.take_keyboard();
        self.state.agent.set(true);
        self.state.borrowed.set(true);
    }

    pub(in crate::ui) fn lead(&self) -> &Lead {
        &self.state.lead
    }

    /// After an agent acted here, or its page has loaded.
    pub(in crate::ui) fn return_keyboard(&self) {
        if self.state.borrowed.take() {
            self.state.take_keyboard();
        }
    }

    /// The user opens the next address.
    pub(in crate::ui) fn user_opens(&self) {
        self.state.agent.set(false);
        self.state.borrowed.set(false);
    }

    pub(in crate::ui) fn navigate(&self, url: &str) {
        self.state.settle();
        self.state.navigate(url);
    }

    pub(in crate::ui) fn back(&self) {
        self.state.settle();
        self.state.command(|view| unsafe {
            let mut can = BOOL::default();
            view.CanGoBack(&mut can)?;
            if can.as_bool() {
                view.GoBack()?;
            }
            Ok(())
        });
    }

    pub(in crate::ui) fn forward(&self) {
        self.state.settle();
        self.state.command(|view| unsafe {
            let mut can = BOOL::default();
            view.CanGoForward(&mut can)?;
            if can.as_bool() {
                view.GoForward()?;
            }
            Ok(())
        });
    }

    pub(in crate::ui) fn reload(&self) {
        self.state.settle();
        self.state.command(|view| unsafe { view.Reload() });
    }

    pub(in crate::ui) fn stop(&self) {
        self.state.settle();
        self.state.command(|view| unsafe { view.Stop() });
    }

    /// Whether there is a page to go back to, and one to go forward to.
    pub(in crate::ui) fn history(&self) -> (bool, bool) {
        let (mut back, mut forward) = (BOOL::default(), BOOL::default());
        if let Some((_, view)) = self.state.native.get() {
            unsafe {
                let _ = view.CanGoBack(&mut back);
                let _ = view.CanGoForward(&mut forward);
            }
        }
        (back.as_bool(), forward.as_bool())
    }

    /// It shares the page's own world here, so a page can fake the answer.
    pub(in crate::ui) fn execute(&self, id: u64, script: &str) {
        let weak = Rc::downgrade(&self.state);
        let completed = ExecuteScriptCompletedHandler::create(Box::new(move |status, json| {
            if let Some(state) = weak.upgrade() {
                state.send(Event::Script(
                    id,
                    status.map(|_| json).map_err(|e| e.to_string()),
                ));
            }
            Ok(())
        }));
        let result = self.state.view().and_then(|view| {
            ensure!(!script.contains('\0'), "Invalid script");
            unsafe { view.ExecuteScript(&HSTRING::from(script), &completed)? };
            Ok(())
        });
        if let Err(e) = result {
            self.state.send(Event::Script(id, Err(e.to_string())));
        }
    }

    /// Asks the page whether a password was entered. No answer from the page
    /// is an error.
    pub(in crate::ui) fn check(&self, id: u64) {
        self.state
            .look(move |state, seen| state.send(Event::Checked(id, seen)));
    }

    pub(in crate::ui) fn screenshot(&self, id: u64) {
        let result = self.state.view().and_then(|view| {
            let stream =
                unsafe { SHCreateMemStream(None) }.context("Cannot allocate screenshot stream")?;
            let buffer = stream.clone();
            let weak = Rc::downgrade(&self.state);
            let completed = CapturePreviewCompletedHandler::create(Box::new(move |status| {
                if let Some(state) = weak.upgrade() {
                    let png = status
                        .map_err(anyhow::Error::from)
                        .and_then(|_| read_png(buffer));
                    state.send(Event::Screenshot(id, png.map_err(|e| e.to_string())));
                }
                Ok(())
            }));
            unsafe {
                view.CapturePreview(
                    COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG,
                    &stream,
                    &completed,
                )?
            };
            Ok(())
        });
        if let Err(e) = result {
            self.state.send(Event::Screenshot(id, Err(e.to_string())));
        }
    }
}

/// Hears a frame and every frame inside it. An older runtime has no events for
/// the inner ones.
fn listen(frame: &ICoreWebView2Frame, state: Weak<State>) -> windows::core::Result<()> {
    let weak = state.clone();
    if let Ok(frame) = frame.cast::<ICoreWebView2Frame2>() {
        unsafe {
            frame.add_WebMessageReceived(
                &FrameWebMessageReceivedEventHandler::create(Box::new(move |_, args| {
                    if let (Some(state), Some(args)) = (weak.upgrade(), args) {
                        let mut source = PWSTR::null();
                        args.Source(&mut source)?;
                        state.heard(message(&args), &take_pwstr(source));
                    }
                    Ok(())
                })),
                &mut 0,
            )?;
        }
    }
    if let Ok(frame) = frame.cast::<ICoreWebView2Frame7>() {
        unsafe {
            frame.add_FrameCreated(
                &FrameChildFrameCreatedEventHandler::create(Box::new(move |_, args| {
                    let Some(args) = args else { return Ok(()) };
                    listen(&args.Frame()?, state.clone())
                })),
                &mut 0,
            )?;
        }
    }
    Ok(())
}

fn without_fragment(address: &str) -> &str {
    address.split('#').next().unwrap_or_default()
}

fn message(args: &ICoreWebView2WebMessageReceivedEventArgs) -> windows::core::Result<String> {
    let mut text = PWSTR::null();
    unsafe { args.TryGetWebMessageAsString(&mut text)? };
    Ok(take_pwstr(text))
}

fn read_png(stream: IStream) -> anyhow::Result<Vec<u8>> {
    let mut size = 0;
    unsafe {
        stream.Seek(0, STREAM_SEEK_END, Some(&mut size))?;
        ensure!(
            (8..=64 * 1024 * 1024).contains(&size),
            "Invalid screenshot size"
        );
        stream.Seek(0, STREAM_SEEK_SET, None)?;
        let mut bytes = vec![0u8; size as usize];
        let mut read = 0;
        stream
            .Read(bytes.as_mut_ptr().cast(), size as u32, Some(&mut read))
            .ok()?;
        ensure!(
            read as u64 == size && bytes.starts_with(b"\x89PNG\r\n\x1a\n"),
            "Incomplete screenshot"
        );
        Ok(bytes)
    }
}

impl State {
    fn send(&self, event: Event) {
        self.events.borrow_mut().push_back(event);
        self.ctx.request_repaint();
    }

    fn report(&self, result: anyhow::Result<()>) {
        if let Err(error) = result {
            self.send(Event::Error(format!("Browser · {error:#}")));
        }
    }

    fn view(&self) -> anyhow::Result<&ICoreWebView2> {
        self.native
            .get()
            .map(|(_, view)| view)
            .context("Browser is still starting")
    }

    fn command(&self, f: impl FnOnce(&ICoreWebView2) -> windows::core::Result<()>) {
        self.report(self.view().and_then(|view| f(view).map_err(Into::into)));
    }

    fn navigate(&self, url: &str) {
        if !web_url(url) {
            self.send(Event::Error(
                "Enter an HTTP or HTTPS address without embedded credentials.".into(),
            ));
        } else if !self.watching.get() {
            self.pending.replace(Some(url.to_owned()));
        } else {
            self.command(|view| unsafe { view.Navigate(&HSTRING::from(url)) });
        }
    }

    /// There is no other sign here that the user clicked in the page.
    fn gesture(&self, user: BOOL) {
        if user.as_bool() && self.lead.since().is_some_and(|t| t > GESTURE) {
            self.lead.end();
            if self.watched.take() {
                self.send(Event::Used);
            }
        }
    }

    fn look(self: &Rc<Self>, done: impl FnOnce(&State, Result<Seen, String>) + 'static) {
        let weak = Rc::downgrade(self);
        let completed = ExecuteScriptCompletedHandler::create(Box::new(move |status, json| {
            if let Some(state) = weak.upgrade() {
                let seen = status
                    .ok()
                    .and_then(|_| Seen::read(&json))
                    .ok_or_else(|| "The page could not be checked for a password.".to_owned());
                if seen.as_ref().is_ok_and(|s| s.password) {
                    password_entered(&state.page.borrow(), "", state.session_only);
                }
                done(&state, seen);
            }
            Ok(())
        }));
        // Without an answer the page stays closed to agents.
        self.command(|view| unsafe {
            view.ExecuteScript(&HSTRING::from("window.initdWatch?.() ?? ''"), &completed)
        });
    }

    /// Has WebView2 ask about each request, but only while blocking is on,
    /// because every question takes a moment.
    fn ask(&self) {
        let Some((_, view)) = self.native.get() else {
            return;
        };
        let on = self.blocking.borrow().on;
        if on == self.asked.get().is_some() {
            return;
        }
        let all = &HSTRING::from("*");
        const EVERY: COREWEBVIEW2_WEB_RESOURCE_CONTEXT = COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL;
        const FRAMES: COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS =
            COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_ALL;
        // An older runtime does not ask for frames of other sites.
        let newer = view.cast::<ICoreWebView2_22>().ok();
        let done = unsafe {
            match (&newer, on) {
                (Some(view), true) => {
                    view.AddWebResourceRequestedFilterWithRequestSourceKinds(all, EVERY, FRAMES)
                }
                (Some(view), false) => {
                    view.RemoveWebResourceRequestedFilterWithRequestSourceKinds(all, EVERY, FRAMES)
                }
                (None, true) => view.AddWebResourceRequestedFilter(all, EVERY),
                (None, false) => view.RemoveWebResourceRequestedFilter(all, EVERY),
            }
        };
        if done.is_ok() {
            self.asked.set(on.then_some(newer.is_some()));
        }
    }

    /// Whether the page loses this request.
    fn blocks(&self, request: &str, document: bool) -> bool {
        let page = self.page.borrow();
        let own = document && without_fragment(&self.next.borrow()) == without_fragment(request);
        !own && self.blocking.borrow().cover(&page) == Cover::Blocked
            && List::shared().blocks(request, &page)
    }

    /// Whether the page had the keyboard.
    fn focus_parent(&self) -> bool {
        unsafe {
            GetForegroundWindow() == self.parent
                && IsChild(self.parent, GetFocus()).as_bool()
                && SetFocus(Some(self.parent)).is_ok()
        }
    }

    /// What the user types next must not land where an agent wants it. Nothing
    /// here keeps the page from taking the keyboard back, and none of this has
    /// run on Windows yet. Until it has, agents ask before each click and
    /// entry there, whatever the user allowed.
    fn take_keyboard(&self) {
        if self.focus_parent() {
            forget_focus(&self.ctx);
        }
    }

    fn opened(&self, page: String) {
        self.new_page();
        // What the user is typing was meant for the page before.
        if self.agent.take() {
            self.take_keyboard();
            self.borrowed.set(true);
        }
        let cover = self.blocking.borrow().cover(&page);
        self.shield.set(match (cover, self.asked.get()) {
            (Cover::Blocked, Some(false) | None) => Shield::Failed,
            _ => Shield::Set(cover),
        });
        self.page.replace(page.clone());
        self.send(Event::Opened(page));
    }

    fn heard(&self, message: windows::core::Result<String>, frame: &str) {
        if message.is_ok_and(|m| m == PASSWORD) {
            password_entered(&self.page.borrow(), frame, self.session_only);
            self.send(Event::Watch { password: true });
        }
    }

    fn create_controller(
        self: &Rc<Self>,
        env: ICoreWebView2Environment,
        session_only: bool,
    ) -> anyhow::Result<()> {
        let weak = Rc::downgrade(self);
        let created = CreateCoreWebView2ControllerCompletedHandler::create(Box::new(
            move |status, controller| {
                let controller = controller.map(Controller);
                if let Some(state) = weak.upgrade() {
                    let result = (|| -> anyhow::Result<()> {
                        status?;
                        state.install(controller.context("Missing WebView2 controller")?)
                    })();
                    state.report(result);
                }
                Ok(())
            },
        ));
        unsafe {
            if session_only {
                let env = env
                    .cast::<ICoreWebView2Environment10>()
                    .context("Session-only cookies require a newer WebView2 runtime")?;
                let options = env.CreateCoreWebView2ControllerOptions()?;
                options.SetIsInPrivateModeEnabled(true)?;
                env.CreateCoreWebView2ControllerWithOptions(self.parent, &options, &created)?;
            } else {
                env.CreateCoreWebView2Controller(self.parent, &created)?;
            }
        }
        Ok(())
    }

    // Keep the initial about:blank frame hidden. Bounds use WebView2's
    // default raw-pixel mode and are relative to the parent client area.
    fn place(&self, controller: &ICoreWebView2Controller) -> windows::core::Result<()> {
        unsafe {
            if let Some([left, top, right, bottom]) = self.rect.get() {
                controller.SetBounds(RECT {
                    left,
                    top,
                    right,
                    bottom,
                })?;
                controller.NotifyParentWindowPositionChanged()?;
                controller.SetIsVisible(self.has_content.get())
            } else {
                controller.SetIsVisible(false)
            }
        }
    }

    fn install(self: &Rc<Self>, controller: Controller) -> anyhow::Result<()> {
        unsafe {
            let view = controller.0.CoreWebView2()?;
            self.place(&controller.0)?;
            let settings = view.Settings()?;
            // Only for the watch script. See PASSWORD.
            settings.SetIsWebMessageEnabled(true)?;
            settings.SetAreHostObjectsAllowed(false)?;
            self.listen_for_dialogs(&view)?;
            let mut token = 0;
            let weak = Rc::downgrade(self);
            view.add_WebMessageReceived(
                &WebMessageReceivedEventHandler::create(Box::new(move |_, args| {
                    if let (Some(state), Some(args)) = (weak.upgrade(), args) {
                        state.heard(message(&args), "");
                    }
                    Ok(())
                })),
                &mut token,
            )?;
            // The frames of a page report for themselves. An older runtime has
            // no frame events, and then only frames of the same site are seen.
            if let Ok(view) = view.cast::<ICoreWebView2_4>() {
                let weak = Rc::downgrade(self);
                view.add_FrameCreated(
                    &FrameCreatedEventHandler::create(Box::new(move |_, args| {
                        let Some(args) = args else { return Ok(()) };
                        listen(&args.Frame()?, weak.clone())
                    })),
                    &mut token,
                )?;
            }
            // Do not hand non-web schemes to Windows, even from a subframe.
            view.cast::<ICoreWebView2_18>()
                .context("Update the Microsoft Edge WebView2 Runtime")?
                .add_LaunchingExternalUriScheme(
                    &LaunchingExternalUriSchemeEventHandler::create(Box::new(|_, args| {
                        if let Some(args) = args {
                            args.SetCancel(true)?;
                        }
                        Ok(())
                    })),
                    &mut token,
                )?;

            let weak = Rc::downgrade(self);
            view.add_NewWindowRequested(
                &NewWindowRequestedEventHandler::create(Box::new(move |_, args| {
                    if let Some(args) = args {
                        args.SetHandled(true)?;
                        let mut uri = PWSTR::null();
                        args.Uri(&mut uri)?;
                        let url = take_pwstr(uri);
                        if let Some(state) = weak.upgrade()
                            && web_url(&url)
                        {
                            let mut gesture = BOOL::default();
                            args.IsUserInitiated(&mut gesture)?;
                            state.gesture(gesture);
                            state.navigate(&url);
                        }
                    }
                    Ok(())
                })),
                &mut token,
            )?;

            let weak = Rc::downgrade(self);
            view.add_NavigationStarting(
                &NavigationStartingEventHandler::create(Box::new(move |_, args| {
                    if let Some(args) = args {
                        let mut uri = PWSTR::null();
                        let url = args
                            .Uri(&mut uri)
                            .map(|()| take_pwstr(uri))
                            .unwrap_or_default();
                        if !web_url(&url) {
                            args.SetCancel(true)?;
                        } else if let Some(state) = weak.upgrade() {
                            let mut gesture = BOOL::default();
                            args.IsUserInitiated(&mut gesture)?;
                            state.gesture(gesture);
                            if state.lead.stops(&state.page.borrow(), &url) {
                                args.SetCancel(true)?;
                                state.send(Event::Stopped(url));
                                return Ok(());
                            }
                            state.next.replace(url);
                            let mut id = 0;
                            args.NavigationId(&mut id)?;
                            if state.navigation.replace(Some(id)).is_none() {
                                state.send(Event::Loading(true));
                            }
                        }
                    }
                    Ok(())
                })),
                &mut token,
            )?;

            let weak = Rc::downgrade(self);
            view.add_FrameNavigationStarting(
                &NavigationStartingEventHandler::create(Box::new(move |_, args| {
                    if let (Some(state), Some(args)) = (weak.upgrade(), args) {
                        let mut uri = PWSTR::null();
                        args.Uri(&mut uri)?;
                        state.send(Event::Framed(take_pwstr(uri)));
                    }
                    Ok(())
                })),
                &mut token,
            )?;

            let weak = Rc::downgrade(self);
            view.add_ContentLoading(
                &ContentLoadingEventHandler::create(Box::new(move |view, _| {
                    let Some(state) = weak.upgrade() else {
                        return Ok(());
                    };
                    // A reload is a new page too, but its address does not change.
                    if let Some(view) = view {
                        let mut source = PWSTR::null();
                        view.Source(&mut source)?;
                        state.opened(take_pwstr(source));
                    }
                    if !state.has_content.replace(true)
                        && let Some((controller, _)) = state.native.get()
                    {
                        state.place(&controller.0)?;
                    }
                    Ok(())
                })),
                &mut token,
            )?;

            let weak = Rc::downgrade(self);
            view.add_SourceChanged(
                &SourceChangedEventHandler::create(Box::new(move |view, args| {
                    if let (Some(state), Some(view)) = (weak.upgrade(), view) {
                        let mut source = PWSTR::null();
                        view.Source(&mut source)?;
                        let url = take_pwstr(source);
                        let mut opened = BOOL::from(true);
                        if let Some(args) = args {
                            args.IsNewDocument(&mut opened)?;
                        }
                        if opened.as_bool() {
                            state.opened(url.clone());
                        }
                        if web_url(&url) {
                            state.send(Event::Source(url));
                        }
                    }
                    Ok(())
                })),
                &mut token,
            )?;

            let weak = Rc::downgrade(self);
            let env = view.cast::<ICoreWebView2_2>()?.Environment()?;
            view.add_WebResourceRequested(
                &WebResourceRequestedEventHandler::create(Box::new(move |_, args| {
                    let (Some(state), Some(args)) = (weak.upgrade(), args) else {
                        return Ok(());
                    };
                    let mut uri = PWSTR::null();
                    args.Request()?.Uri(&mut uri)?;
                    let mut kind = COREWEBVIEW2_WEB_RESOURCE_CONTEXT::default();
                    args.ResourceContext(&mut kind)?;
                    let document = kind == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT;
                    if state.blocks(&take_pwstr(uri), document) {
                        let empty = env.CreateWebResourceResponse(
                            None,
                            403,
                            &HSTRING::from("Blocked by initd"),
                            &HSTRING::new(),
                        )?;
                        args.SetResponse(&empty)?;
                    }
                    Ok(())
                })),
                &mut token,
            )?;

            let weak = Rc::downgrade(self);
            view.add_DocumentTitleChanged(
                &DocumentTitleChangedEventHandler::create(Box::new(move |view, _| {
                    if let (Some(state), Some(view)) = (weak.upgrade(), view) {
                        let mut title = PWSTR::null();
                        view.DocumentTitle(&mut title)?;
                        state.send(Event::Title(take_pwstr(title)));
                    }
                    Ok(())
                })),
                &mut token,
            )?;

            let weak = Rc::downgrade(self);
            view.add_NavigationCompleted(
                &NavigationCompletedEventHandler::create(Box::new(move |_, args| {
                    if let (Some(state), Some(args)) = (weak.upgrade(), args) {
                        let mut id = 0;
                        args.NavigationId(&mut id)?;
                        if state.navigation.get() == Some(id) {
                            state.navigation.set(None);
                            state.send(Event::Loading(false));
                            state.look(|state, seen| {
                                if let Ok(Seen { password, .. }) = seen {
                                    state.send(Event::Watch { password });
                                }
                            });
                            let mut success = BOOL::default();
                            args.IsSuccess(&mut success)?;
                            if !success.as_bool() {
                                let mut status = COREWEBVIEW2_WEB_ERROR_STATUS::default();
                                args.WebErrorStatus(&mut status)?;
                                if status != COREWEBVIEW2_WEB_ERROR_STATUS_OPERATION_CANCELED {
                                    state.send(Event::Error(format!(
                                        "Page load failed (WebView2 error {}).",
                                        status.0
                                    )));
                                }
                            }
                        }
                    }
                    Ok(())
                })),
                &mut token,
            )?;

            let weak = Rc::downgrade(self);
            controller.0.add_AcceleratorKeyPressed(
                &AcceleratorKeyPressedEventHandler::create(Box::new(move |_, args| {
                    if let (Some(state), Some(args)) = (weak.upgrade(), args) {
                        let mut kind = COREWEBVIEW2_KEY_EVENT_KIND::default();
                        args.KeyEventKind(&mut kind)?;
                        if kind == COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN
                            && GetKeyState(VK_CONTROL.0 as i32) < 0
                            && GetKeyState(VK_MENU.0 as i32) >= 0
                        {
                            let shift = GetKeyState(VK_SHIFT.0 as i32) < 0;
                            let mut key = 0;
                            args.VirtualKey(&mut key)?;
                            let key = char::from_u32(key).unwrap_or_default().to_ascii_lowercase();
                            if browser_shortcut(key, shift) {
                                args.SetHandled(true)?;
                                let mut flags = 0;
                                args.KeyEventLParam(&mut flags)?;
                                if flags & (1 << 30) == 0 {
                                    state.send(Event::Shortcut(key));
                                }
                            }
                        }
                    }
                    Ok(())
                })),
                &mut token,
            )?;
            // Otherwise the rest goes to the chat field once the page is hidden.
            let weak = Rc::downgrade(self);
            controller.0.add_GotFocus(
                &FocusChangedEventHandler::create(Box::new(move |_, _| {
                    if let Some(state) = weak.upgrade() {
                        forget_focus(&state.ctx);
                    }
                    Ok(())
                })),
                &mut token,
            )?;
            let _ = self.native.set((controller, view));
            self.ask();
            // A page that loads before this is done would not have the script.
            let weak = Rc::downgrade(self);
            let added = AddScriptToExecuteOnDocumentCreatedCompletedHandler::create(Box::new(
                move |status, _| {
                    if let Some(state) = weak.upgrade() {
                        // Without the script a password would close nothing, so no
                        // page loads then.
                        if status.is_err() {
                            state.report(status.map_err(Into::into));
                            return Ok(());
                        }
                        state.watching.set(true);
                        state.send(Event::Ready);
                        if let Some(url) = state.pending.take() {
                            state.navigate(&url);
                        }
                    }
                    Ok(())
                },
            ));
            self.view()?
                .AddScriptToExecuteOnDocumentCreated(&HSTRING::from(watch(SAY)), &added)?;
        }
        Ok(())
    }
}
