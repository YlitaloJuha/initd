//! One WebView2 child window per tab. Initialization and callbacks run on
//! winit's STA thread. Only data crosses the boundary into the egui frame.
#[cfg(test)]
#[path = "tests.rs"]
mod tests;

use anyhow::{Context as _, ensure};
use eframe::egui;
use std::{
    cell::{Cell, OnceCell, RefCell},
    collections::VecDeque,
    path::Path,
    rc::Rc,
};
use webview2_com::{
    AcceleratorKeyPressedEventHandler, CapturePreviewCompletedHandler, ContentLoadingEventHandler,
    CreateCoreWebView2ControllerCompletedHandler, CreateCoreWebView2EnvironmentCompletedHandler,
    DocumentTitleChangedEventHandler, ExecuteScriptCompletedHandler,
    LaunchingExternalUriSchemeEventHandler, Microsoft::Web::WebView2::Win32::*,
    NavigationCompletedEventHandler, NavigationStartingEventHandler,
    NewWindowRequestedEventHandler, SourceChangedEventHandler, take_pwstr,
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

use super::{Event, browser_shortcut, web_url};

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
}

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

    pub(in crate::ui) fn focus_parent(&self) {
        let parent = self.state.parent;
        unsafe {
            if GetForegroundWindow() == parent && IsChild(parent, GetFocus()).as_bool() {
                let _ = SetFocus(Some(parent));
            }
        }
    }

    pub(in crate::ui) fn navigate(&self, url: &str) {
        self.state.navigate(url);
    }

    pub(in crate::ui) fn back(&self) {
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
        self.state.command(|view| unsafe { view.Reload() });
    }

    pub(in crate::ui) fn stop(&self) {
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
        } else if self.native.get().is_none() {
            self.pending.replace(Some(url.to_owned()));
        } else {
            self.command(|view| unsafe { view.Navigate(&HSTRING::from(url)) });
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
            settings.SetIsWebMessageEnabled(false)?;
            settings.SetAreHostObjectsAllowed(false)?;
            let mut token = 0;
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
                        if args.Uri(&mut uri).is_err() || !web_url(&take_pwstr(uri)) {
                            args.SetCancel(true)?;
                        } else if let Some(state) = weak.upgrade() {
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
            view.add_ContentLoading(
                &ContentLoadingEventHandler::create(Box::new(move |_, _| {
                    if let Some(state) = weak.upgrade()
                        && !state.has_content.replace(true)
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
                &SourceChangedEventHandler::create(Box::new(move |view, _| {
                    if let (Some(state), Some(view)) = (weak.upgrade(), view) {
                        let mut source = PWSTR::null();
                        view.Source(&mut source)?;
                        let url = take_pwstr(source);
                        if web_url(&url) {
                            state.send(Event::Source(url));
                        }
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
            let _ = self.native.set((controller, view));
        }
        self.send(Event::Ready);
        if let Some(url) = self.pending.take() {
            self.navigate(&url);
        }
        Ok(())
    }
}
