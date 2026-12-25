//! Native WebKit tab hosted inside the AppKit view supplied by winit.
//! All AppKit and WebKit objects stay on the main thread.
#[cfg(debug_assertions)]
#[path = "check.rs"]
pub(crate) mod check;

use anyhow::{Context as _, ensure};
use block2::{DynBlock, RcBlock};
use eframe::egui;
use objc2::{
    AnyThread, DefinedClass, MainThreadOnly, available, define_class, msg_send,
    rc::Retained,
    runtime::{AnyClass, AnyObject, ProtocolObject},
};
use objc2_app_kit::{
    NSBitmapImageFileType, NSBitmapImageRep, NSEvent, NSEventMask, NSEventModifierFlags,
    NSEventType, NSImage, NSView,
};
use objc2_foundation::{
    MainThreadMarker, NSDictionary, NSError, NSKeyValueObservingOptions, NSObject,
    NSObjectNSKeyValueObserverRegistration, NSObjectProtocol, NSPoint, NSRect, NSSize, NSString,
    NSURL, NSURLRequest, NSUUID, ns_string,
};
use objc2_web_kit::{
    WKContentWorld, WKFrameInfo, WKNavigation, WKNavigationAction, WKNavigationActionPolicy,
    WKNavigationDelegate, WKScriptMessage, WKScriptMessageHandler, WKUserContentController,
    WKUserScript, WKUserScriptInjectionTime, WKWebView, WKWebViewConfiguration, WKWebsiteDataStore,
};
use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
    ffi::c_void,
    path::Path,
    ptr::{self, NonNull},
    rc::Rc,
};

use super::{Event, Lead, Seen, browser_shortcut, password_entered, watch, web_url};

struct State {
    ctx: egui::Context,
    events: RefCell<VecDeque<Event>>,
    committed: Cell<bool>,
    session_only: bool,
    page: RefCell<String>,
    lead: Lead,
    stopped: Cell<bool>,
    /// The frames that hold the watch script, by the name each gave itself.
    frames: RefCell<Vec<Frame>>,
    /// Every address that a frame of this page was at.
    framed: RefCell<Vec<String>>,
    /// Pages that Back may show again, by the name of their watch script. A
    /// sandboxed frame says nothing when it returns.
    left: RefCell<VecDeque<Left>>,
}

type Frame = (String, Retained<WKFrameInfo>);
struct Left {
    id: String,
    frames: Vec<Frame>,
    framed: Vec<String>,
}

impl State {
    fn send(&self, event: Event) {
        self.events.borrow_mut().push_back(event);
        self.ctx.request_repaint();
    }

    fn framed(&self, address: String) {
        let mut framed = self.framed.borrow_mut();
        if !framed.contains(&address) {
            framed.push(address.clone());
            self.send(Event::Framed(address));
        }
    }

    fn leaves_or_returns(&self, word: &str, id: &str) {
        const PAGES: usize = 16;
        let mut left = self.left.borrow_mut();
        let known = left.iter().position(|page| page.id == id);
        let known = known.and_then(|n| left.remove(n));
        if word == "gone" {
            left.push_back(Left {
                id: id.to_owned(),
                frames: self.frames.borrow().clone(),
                framed: self.framed.borrow().clone(),
            });
            if left.len() > PAGES {
                left.pop_front();
            }
        } else if let Some(Left { frames, framed, .. }) = known {
            let mut now = self.frames.borrow_mut();
            for frame in frames {
                if !now.iter().any(|(id, _)| *id == frame.0) {
                    now.push(frame);
                }
            }
            for address in framed {
                self.framed(address);
            }
        }
    }

    fn failure(&self, error: &NSError) {
        // NSURLErrorCancelled is normal when another request supersedes a load,
        // and the other one when initd stopped it.
        const INTERRUPTED: isize = 102;
        let stopped = self.stopped.take() && error.code() == INTERRUPTED;
        if error.code() != -999 && !stopped {
            self.send(Event::Error(error.localizedDescription().to_string()));
        }
    }
}

define_class!(
    // NSObject has no special subclassing requirements. WKNavigationDelegate
    // callbacks and the KVO notifications registered below run on the main thread.
    #[unsafe(super = NSObject)]
    #[thread_kind = MainThreadOnly]
    #[ivars = Rc<State>]
    #[name = "InitdWebNavigationDelegate"]
    struct Delegate;

    unsafe impl NSObjectProtocol for Delegate {}

    impl Delegate {
        // The observed object is always the WKWebView owned by this tab.
        #[unsafe(method(observeValueForKeyPath:ofObject:change:context:))]
        fn changed(
            &self,
            key: Option<&NSString>,
            object: Option<&AnyObject>,
            _change: Option<&NSDictionary<NSString, AnyObject>>,
            _context: *mut c_void,
        ) {
            let Some(view) = object.and_then(|v| v.downcast_ref::<WKWebView>()) else {
                return;
            };
            let state = self.ivars();
            unsafe {
                match key {
                    Some(k) if k == ns_string!("URL") => {
                        if let Some(url) = view.URL().and_then(|u| u.absoluteString()) {
                            let url = url.to_string();
                            if web_url(&url) {
                                state.send(Event::Source(url));
                            }
                        }
                    }
                    Some(k) if k == ns_string!("title") => {
                        state.send(Event::Title(view.title().map(|t| t.to_string()).unwrap_or_default()));
                    }
                    Some(k) if k == ns_string!("loading") => state.send(Event::Loading(view.isLoading())),
                    _ => {}
                }
            }
        }
    }

    unsafe impl WKNavigationDelegate for Delegate {
        #[unsafe(method(webView:decidePolicyForNavigationAction:decisionHandler:))]
        fn policy(
            &self,
            view: &WKWebView,
            action: &WKNavigationAction,
            decide: &DynBlock<dyn Fn(WKNavigationActionPolicy)>,
        ) {
            let request = unsafe { action.request() };
            let frame = unsafe { action.targetFrame() };
            let address = request.URL().and_then(|u| u.absoluteString())
                .map(|s| s.to_string()).unwrap_or_default();
            let embedded = frame.as_ref().is_some_and(|f| unsafe { !f.isMainFrame() });
            // Let embedded frames use their empty document. A missing target
            // means window.open or target=_blank. Reuse this tab for web links.
            let allowed = web_url(&address) || (embedded && address == "about:blank");
            let state = self.ivars();
            if allowed && !embedded && state.lead.stops(&state.page.borrow(), &address) {
                decide.call((WKNavigationActionPolicy::Cancel,));
                state.stopped.set(true);
                state.send(Event::Stopped(address));
                return;
            }
            if allowed && embedded {
                state.framed(address.clone());
            }
            if allowed && frame.is_some() {
                decide.call((WKNavigationActionPolicy::Allow,));
            } else {
                decide.call((WKNavigationActionPolicy::Cancel,));
                if allowed {
                    unsafe { view.loadRequest(&request); }
                }
            }
        }

        #[unsafe(method(webView:didCommitNavigation:))]
        fn committed(&self, view: &WKWebView, _navigation: Option<&WKNavigation>) {
            let state = self.ivars();
            state.committed.set(true);
            state.frames.borrow_mut().clear();
            state.framed.borrow_mut().clear();
            // While another request waits, the view already gives that address.
            let page = unsafe { view.backForwardList().currentItem().map(|item| item.URL()).or_else(|| view.URL()) }
                .and_then(|u| u.absoluteString())
                .map(|s| s.to_string())
                .unwrap_or_default();
            state.page.replace(page.clone());
            state.send(Event::Opened(page));
        }

        #[unsafe(method(webView:didFailProvisionalNavigation:withError:))]
        fn failed_provisional(&self, _view: &WKWebView, _navigation: Option<&WKNavigation>, error: &NSError) {
            self.ivars().failure(error);
        }

        #[unsafe(method(webView:didFailNavigation:withError:))]
        fn failed(&self, _view: &WKWebView, _navigation: Option<&WKNavigation>, error: &NSError) {
            self.ivars().failure(error);
        }

        #[unsafe(method(webViewWebContentProcessDidTerminate:))]
        fn terminated(&self, _view: &WKWebView) {
            self.ivars().send(Event::Error("WebKit stopped. Reload this page to continue.".into()));
        }
    }

    // Only the watch script can send these. The page has no such handler.
    unsafe impl WKScriptMessageHandler for Delegate {
        #[unsafe(method(userContentController:didReceiveScriptMessage:))]
        fn said(&self, _controller: &WKUserContentController, message: &WKScriptMessage) {
            let state = self.ivars();
            let (body, frame) = unsafe { (message.body(), message.frameInfo()) };
            let Some(body) = body.downcast_ref::<NSString>().map(|s| s.to_string()) else {
                return;
            };
            let Some((word, id)) = body.split_once(' ') else {
                return;
            };
            let main = unsafe { frame.isMainFrame() };
            if main {
                state.leaves_or_returns(word, id);
            } else {
                let mut frames = state.frames.borrow_mut();
                frames.retain(|(known, _)| known != id);
                if word != "gone" {
                    frames.push((id.to_owned(), frame.clone()));
                    state.framed(origin(&frame));
                }
            }
            if word == "password" {
                password_entered(&state.page.borrow(), &origin(&frame), state.session_only);
                state.send(Event::Watch { password: true });
            } else if word == "clean" && main {
                state.send(Event::Watch { password: false });
            }
        }
    }
);

fn origin(frame: &WKFrameInfo) -> String {
    let (scheme, host, port) = unsafe {
        let origin = frame.securityOrigin();
        (
            origin.protocol().to_string(),
            origin.host().to_string(),
            origin.port(),
        )
    };
    let host = if host.contains(':') && !host.starts_with('[') {
        format!("[{host}]")
    } else {
        host
    };
    // Zero stands for the normal port of the scheme.
    if port == 0 {
        format!("{scheme}://{host}")
    } else {
        format!("{scheme}://{host}:{port}")
    }
}

/// A world of our own for the watch script. From macOS 27 it can also look
/// into closed shadow roots.
fn world(mtm: MainThreadMarker) -> Retained<WKContentWorld> {
    if available!(macos = 27.0)
        && let Some(class) = AnyClass::get(c"WKContentWorldConfiguration")
    {
        // The bindings do not have these two yet. Both are public and new in 27.
        unsafe {
            let config: Retained<AnyObject> = msg_send![class, new];
            let _: () = msg_send![&config, setAllowAccessingClosedShadowRoots: true];
            return msg_send![objc2::class!(WKContentWorld), worldWithConfiguration: &*config];
        }
    }
    plain_world(mtm)
}

fn plain_world(mtm: MainThreadMarker) -> Retained<WKContentWorld> {
    unsafe { WKContentWorld::worldWithName(ns_string!("initd"), mtm) }
}

// macOS manages website data in its own protected directory. Save the
// identifier in the app profile so all tabs reopen the same cookie jar.
fn data_store(
    profile: &Path,
    mtm: MainThreadMarker,
) -> anyhow::Result<Retained<WKWebsiteDataStore>> {
    if !available!(macos = 14.0) {
        return Ok(unsafe { WKWebsiteDataStore::defaultDataStore(mtm) });
    }
    std::fs::create_dir_all(profile)?;
    let path = profile.join("webkit-profile-id");
    let id = match std::fs::read_to_string(&path) {
        Ok(value) => uuid::Uuid::parse_str(value.trim())?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            let id = uuid::Uuid::new_v4();
            std::fs::write(&path, id.to_string())?;
            id
        }
        Err(e) => return Err(e.into()),
    };
    ensure!(!id.is_nil(), "Invalid WebKit profile identifier");
    let id = NSUUID::initWithUUIDString(NSUUID::alloc(), &NSString::from_str(&id.to_string()))
        .context("Invalid WebKit profile identifier")?;
    Ok(unsafe { WKWebsiteDataStore::dataStoreForIdentifier(&id, mtm) })
}

pub(crate) fn clear_website_data(profile: &Path, done: impl Fn() + 'static) -> anyhow::Result<()> {
    let mtm = MainThreadMarker::new().context("Clear website data on the main thread")?;
    let store = data_store(profile, mtm)?;
    let callback = RcBlock::new(done);
    // SAFETY: WebKit copies the completion block. All objects are created on
    // the UI thread, using the same store as the embedded browser.
    unsafe {
        let types = WKWebsiteDataStore::allWebsiteDataTypes(mtm);
        let since = objc2_foundation::NSDate::distantPast();
        store.removeDataOfTypes_modifiedSince_completionHandler(&types, &since, &callback);
    }
    Ok(())
}

fn focused(view: &WKWebView) -> bool {
    view.window().is_some_and(|window| window.isKeyWindow()) && holds_keys(view)
}

/// Also while another app is in front, for when the user comes back.
fn holds_keys(view: &WKWebView) -> bool {
    view.window()
        .and_then(|window| window.firstResponder())
        .and_then(|r| r.downcast::<NSView>().ok())
        .is_some_and(|r| r.isDescendantOf(view))
}

fn shortcut(event: &NSEvent) -> Option<char> {
    use NSEventModifierFlags as Mods;
    let flags = event.modifierFlags();
    if !flags.contains(Mods::Command) || flags.intersects(Mods::Control | Mods::Option) {
        return None;
    }
    let text = event.charactersIgnoringModifiers()?.to_string();
    let key = text.chars().next()?.to_ascii_lowercase();
    browser_shortcut(key, flags.contains(Mods::Shift)).then_some(key)
}

/// AppKit takes Ctrl+Tab to step through native views and winit never hears
/// of it. Hand it to the egui view while that has the focus. A page keeps it.
pub(crate) fn deliver_control_tab() {
    use NSEventModifierFlags as Mods;
    const TAB: u16 = 48;
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let handler = RcBlock::new(move |ptr: NonNull<NSEvent>| {
        // The local AppKit monitor receives a live NSEvent on the main thread.
        let event = unsafe { ptr.as_ref() };
        let flags = event.modifierFlags();
        if event.keyCode() == TAB
            && flags.contains(Mods::Control)
            && !flags.intersects(Mods::Command | Mods::Option)
            && let Some(window) = event.window(mtm)
            && let Some(view) = window.contentView()
            && window.firstResponder().is_some_and(|r| *r == **view)
        {
            view.keyDown(event);
            return ptr::null_mut();
        }
        ptr.as_ptr()
    });
    // Nothing removes it, so it lasts as long as the app.
    unsafe {
        NSEvent::addLocalMonitorForEventsMatchingMask_handler(NSEventMask::KeyDown, &handler)
    };
}

fn monitor(view: &Retained<WKWebView>, state: &Rc<State>) -> Option<Retained<AnyObject>> {
    let weak = Rc::downgrade(state);
    let view = view.clone();
    let handler = RcBlock::new(move |ptr: NonNull<NSEvent>| {
        // The local AppKit monitor receives a live NSEvent on the main thread.
        let event = unsafe { ptr.as_ref() };
        let taken = weak
            .upgrade()
            .is_some_and(|state| heard(&view, &state, event));
        if taken { ptr::null_mut() } else { ptr.as_ptr() }
    });
    let mask = NSEventMask::KeyDown
        | NSEventMask::LeftMouseDown
        | NSEventMask::RightMouseDown
        | NSEventMask::OtherMouseDown;
    unsafe { NSEvent::addLocalMonitorForEventsMatchingMask_handler(mask, &handler) }
}

/// What the user does with the mouse and the keyboard, before the page gets it.
/// Whether initd keeps the event.
fn heard(view: &WKWebView, state: &State, event: &NSEvent) -> bool {
    if view.isHidden() {
        return false;
    }
    if event.window(view.mtm()) != view.window() {
        return false;
    }
    if event.r#type() != NSEventType::KeyDown {
        let at = view.convertPoint_fromView(event.locationInWindow(), None);
        if view.mouse_inRect(at, view.bounds()) {
            state.lead.hand_over();
        }
        return false;
    }
    if !holds_keys(view) {
        return false;
    }
    if state.lead.borrowed.get() {
        // AppKit asks who has the keyboard only after this.
        give_back(view);
        return false;
    }
    state.lead.end();
    let Some(key) = shortcut(event) else {
        return false;
    };
    if !event.isARepeat() {
        state.send(Event::Shortcut(key));
    }
    true
}

fn give_back(view: &WKWebView) {
    if let Some(window) = view.window()
        && let Some(parent) = unsafe { view.superview() }
    {
        window.makeFirstResponder(Some(&parent));
    }
}

fn observed_keys() -> [&'static NSString; 3] {
    [
        ns_string!("URL"),
        ns_string!("title"),
        ns_string!("loading"),
    ]
}

// Retain the ephemeral jar only while at least one private view is alive.
type Jar = Rc<Retained<WKWebsiteDataStore>>;
fn cookie_jar(profile: &Path, mtm: MainThreadMarker, session_only: bool) -> anyhow::Result<Jar> {
    if !session_only {
        return data_store(profile, mtm).map(Rc::new);
    }
    thread_local! {
        static PRIVATE: RefCell<std::rc::Weak<Retained<WKWebsiteDataStore>>> = const {RefCell::new(std::rc::Weak::new())};
    }
    Ok(PRIVATE.with_borrow_mut(|weak| {
        if let Some(store) = weak.upgrade() {
            return store;
        }
        let store = Rc::new(unsafe { WKWebsiteDataStore::nonPersistentDataStore(mtm) });
        *weak = Rc::downgrade(&store);
        store
    }))
}

pub(in crate::ui) struct WebView {
    _jar: Jar,
    parent: Retained<NSView>,
    view: Retained<WKWebView>,
    delegate: Retained<Delegate>,
    world: Retained<WKContentWorld>,
    monitor: Option<Retained<AnyObject>>,
}

/// One question to the page and all its frames.
struct Check {
    id: u64,
    waiting: Cell<usize>,
    result: RefCell<Result<Seen, String>>,
}
impl Check {
    fn answer(&self, state: &State, answer: Result<Seen, String>) {
        let mut result = self.result.borrow_mut();
        match (&mut *result, answer) {
            (Ok(all), Ok(seen)) => {
                all.password |= seen.password;
                all.field |= seen.field;
                all.foreign |= seen.foreign;
                all.filled |= seen.filled;
            }
            (all, Err(e)) => *all = Err(e),
            _ => {}
        }
        self.waiting.set(self.waiting.get() - 1);
        if self.waiting.get() == 0 {
            state.send(Event::Checked(self.id, result.clone()));
        }
    }
}

impl WebView {
    pub(in crate::ui) fn new(
        parent: isize,
        profile: &Path,
        ctx: egui::Context,
        session_only: bool,
    ) -> anyhow::Result<Self> {
        let mtm = MainThreadMarker::new().context("WebKit requires the main thread")?;
        Self::build(parent, profile, ctx, session_only, world(mtm), mtm)
    }

    fn build(
        parent: isize,
        profile: &Path,
        ctx: egui::Context,
        session_only: bool,
        world: Retained<WKContentWorld>,
        mtm: MainThreadMarker,
    ) -> anyhow::Result<Self> {
        // winit supplies its live NSView through raw-window-handle. Keep a
        // reference for the lifetime of the tab, including while it is hidden.
        let parent = unsafe { Retained::retain(parent as *mut NSView) }
            .context("Missing browser parent view")?;
        let store = cookie_jar(profile, mtm, session_only)?;
        let state = Rc::new(State {
            ctx,
            events: RefCell::default(),
            committed: Cell::new(false),
            session_only,
            page: RefCell::default(),
            lead: Lead::default(),
            stopped: Cell::new(false),
            frames: RefCell::default(),
            framed: RefCell::default(),
            left: RefCell::default(),
        });
        let this = Delegate::alloc(mtm).set_ivars(state.clone());
        let delegate: Retained<Delegate> = unsafe { msg_send![super(this), init] };
        let view = unsafe {
            let config = WKWebViewConfiguration::new(mtm);
            config.setWebsiteDataStore(&store);
            let script = watch("word => webkit.messageHandlers.initd.postMessage(word)");
            let content = config.userContentController();
            content.addUserScript(
                &WKUserScript::initWithSource_injectionTime_forMainFrameOnly_inContentWorld(
                    WKUserScript::alloc(mtm),
                    &NSString::from_str(&script),
                    WKUserScriptInjectionTime::AtDocumentStart,
                    false,
                    &world,
                ),
            );
            content.addScriptMessageHandler_contentWorld_name(
                ProtocolObject::from_ref(&*delegate),
                &world,
                ns_string!("initd"),
            );
            let view = WKWebView::initWithFrame_configuration(
                WKWebView::alloc(mtm),
                NSRect::default(),
                &config,
            );
            view.setHidden(true);
            view.setAllowsBackForwardNavigationGestures(true);
            view.setAllowsMagnification(true);
            view.setNavigationDelegate(Some(ProtocolObject::from_ref(&*delegate)));
            for key in observed_keys() {
                view.addObserver_forKeyPath_options_context(
                    &delegate,
                    key,
                    NSKeyValueObservingOptions::empty(),
                    ptr::null_mut(),
                );
            }
            parent.addSubview(&view);
            view
        };
        let monitor = monitor(&view, &state);
        state.send(Event::Ready);
        Ok(Self {
            _jar: store,
            parent,
            view,
            delegate,
            world,
            monitor,
        })
    }

    pub(in crate::ui) fn poll(&mut self) -> Option<Event> {
        self.delegate.ivars().events.borrow_mut().pop_front()
    }

    pub(in crate::ui) fn bounds(&self, rect: Option<[i32; 4]>) {
        let Some([l, t, r, b]) = rect.filter(|[l, t, r, b]| l < r && t < b) else {
            if !self.view.isHidden() {
                self.focus_parent();
                self.view.setHidden(true);
            }
            return;
        };
        let Some(window) = self.parent.window() else {
            return;
        };
        let frame = appkit_frame(
            [l, t, r, b],
            self.parent.bounds(),
            self.parent.isFlipped(),
            window.backingScaleFactor(),
        );
        if self.view.frame() != frame {
            self.view.setFrame(frame);
        }
        if self.view.isHidden() && self.delegate.ivars().committed.get() {
            self.view.setHidden(false);
        }
    }

    pub(in crate::ui) fn focus_parent(&self) {
        if focused(&self.view) {
            give_back(&self.view);
        }
    }

    pub(in crate::ui) fn lead(&self) -> &Lead {
        &self.delegate.ivars().lead
    }

    /// Before an agent acts on the page. A script can move the keyboard there.
    pub(in crate::ui) fn borrow_keyboard(&self) {
        if !holds_keys(&self.view) {
            self.lead().borrowed.set(true);
        }
    }

    /// Afterwards the keyboard goes back to where the user left it.
    pub(in crate::ui) fn return_keyboard(&self) {
        if self.lead().borrowed.get() && holds_keys(&self.view) {
            give_back(&self.view);
        }
    }

    pub(in crate::ui) fn navigate(&self, url: &str) {
        if web_url(url)
            && let Some(address) = NSURL::URLWithString(&NSString::from_str(url))
        {
            let request = NSURLRequest::requestWithURL(&address);
            unsafe {
                self.view.loadRequest(&request);
            }
        } else {
            self.delegate.ivars().send(Event::Error(
                "Enter an HTTP or HTTPS address without embedded credentials.".into(),
            ));
        }
    }

    pub(in crate::ui) fn back(&self) {
        unsafe {
            if self.view.canGoBack() {
                self.view.goBack();
            }
        }
    }

    pub(in crate::ui) fn forward(&self) {
        unsafe {
            if self.view.canGoForward() {
                self.view.goForward();
            }
        }
    }

    pub(in crate::ui) fn reload(&self) {
        unsafe {
            self.view.reload();
        }
    }

    pub(in crate::ui) fn stop(&self) {
        unsafe {
            self.view.stopLoading();
        }
    }

    /// Whether there is a page to go back to, and one to go forward to.
    pub(in crate::ui) fn history(&self) -> (bool, bool) {
        unsafe { (self.view.canGoBack(), self.view.canGoForward()) }
    }

    /// Runs in the page's own world, as the page's code does.
    #[cfg(debug_assertions)]
    fn execute_as_page(&self, id: u64, script: &str) {
        let js = NSString::from_str(&format!("JSON.stringify((\n{script}\n))"));
        let completed = self.script(id);
        unsafe {
            self.view
                .evaluateJavaScript_completionHandler(&js, Some(&completed))
        }
    }

    /// Runs beside the page's own code, which cannot fake the answer.
    pub(in crate::ui) fn execute(&self, id: u64, script: &str) {
        // WebView2 returns encoded JSON. WebKit normally returns a bridged
        // Objective-C object, so serialize the expression in the page first.
        let js = NSString::from_str(&format!("JSON.stringify((\n{script}\n))"));
        let completed = self.script(id);
        unsafe {
            self.view
                .evaluateJavaScript_inFrame_inContentWorld_completionHandler(
                    &js,
                    None,
                    &self.world,
                    Some(&completed),
                )
        }
    }

    fn script(&self, id: u64) -> RcBlock<dyn Fn(*mut AnyObject, *mut NSError)> {
        let weak = Rc::downgrade(self.delegate.ivars());
        RcBlock::new(move |value: *mut AnyObject, error: *mut NSError| {
            let Some(state) = weak.upgrade() else { return };
            let result = if let Some(error) = unsafe { error.as_ref() } {
                Err(error.localizedDescription().to_string())
            } else if let Some(text) =
                unsafe { value.as_ref() }.and_then(|v| v.downcast_ref::<NSString>())
            {
                Ok(text.to_string())
            } else {
                Err("WebKit returned no page data.".into())
            };
            state.send(Event::Script(id, result));
        })
    }

    /// Asks the page and every frame whether a password was entered. One that
    /// does not answer keeps the caller waiting.
    pub(in crate::ui) fn check(&self, id: u64) {
        let frames = self.delegate.ivars().frames.borrow().clone();
        let check = Rc::new(Check {
            id,
            waiting: Cell::new(1 + frames.len()),
            result: RefCell::new(Ok(Seen::default())),
        });
        let main = std::iter::once(None).chain(frames.into_iter().map(Some));
        for frame in main {
            let weak = Rc::downgrade(self.delegate.ivars());
            let check = check.clone();
            let name = frame.as_ref().map(|(name, _)| name.clone());
            let completed = RcBlock::new(move |value: *mut AnyObject, error: *mut NSError| {
                const NO_SUCH_FRAME: isize = 12;
                let Some(state) = weak.upgrade() else { return };
                let answer = unsafe { value.as_ref() }
                    .and_then(|v| v.downcast_ref::<NSString>())
                    .and_then(|v| Seen::read(&v.to_string()));
                let answer = match (answer, &name) {
                    (Some(seen), _) => Ok(seen),
                    // The page has taken this frame away.
                    (None, Some(name))
                        if unsafe { error.as_ref() }.is_some_and(|e| e.code() == NO_SUCH_FRAME) =>
                    {
                        state.frames.borrow_mut().retain(|(known, _)| known != name);
                        Ok(Seen::default())
                    }
                    _ => Err("The page could not be checked for a password.".to_owned()),
                };
                check.answer(&state, answer);
            });
            unsafe {
                self.view
                    .evaluateJavaScript_inFrame_inContentWorld_completionHandler(
                        ns_string!("initdWatch()"),
                        frame.as_ref().map(|(_, info)| &**info),
                        &self.world,
                        Some(&completed),
                    )
            }
        }
    }

    pub(in crate::ui) fn screenshot(&self, id: u64) {
        let weak = Rc::downgrade(self.delegate.ivars());
        let completed = RcBlock::new(move |image: *mut NSImage, error: *mut NSError| {
            let Some(state) = weak.upgrade() else { return };
            let result = if let Some(error) = unsafe { error.as_ref() } {
                Err(error.localizedDescription().to_string())
            } else {
                unsafe { image.as_ref() }
                    .and_then(png)
                    .ok_or_else(|| "WebKit could not capture this page.".into())
            };
            state.send(Event::Screenshot(id, result));
        });
        unsafe {
            self.view
                .takeSnapshotWithConfiguration_completionHandler(None, &completed)
        }
    }
}

impl Drop for WebView {
    fn drop(&mut self) {
        self.focus_parent();
        unsafe {
            if let Some(monitor) = self.monitor.take() {
                NSEvent::removeMonitor(&monitor);
            }
            self.view.setNavigationDelegate(None);
            self.view
                .configuration()
                .userContentController()
                .removeAllScriptMessageHandlers();
            for key in observed_keys() {
                self.view.removeObserver_forKeyPath(&self.delegate, key);
            }
            self.view.stopLoading();
        }
        self.view.removeFromSuperview();
    }
}

fn png(image: &NSImage) -> Option<Vec<u8>> {
    let data = image.TIFFRepresentation()?;
    let pixels = NSBitmapImageRep::imageRepWithData(&data)?;
    let bytes = unsafe {
        pixels
            .representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::new())?
    };
    (bytes.length() <= 64 * 1024 * 1024).then(|| bytes.to_vec())
}

fn appkit_frame([l, t, r, b]: [i32; 4], bounds: NSRect, flipped: bool, scale: f64) -> NSRect {
    let x = bounds.origin.x + l as f64 / scale;
    let y = bounds.origin.y
        + if flipped {
            t as f64 / scale
        } else {
            bounds.size.height - b as f64 / scale
        };
    NSRect::new(
        NSPoint::new(x, y),
        NSSize::new((r - l) as f64 / scale, (b - t) as f64 / scale),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retina_bounds_follow_the_parent_coordinate_system() {
        let bounds = NSRect::new(NSPoint::new(4., 7.), NSSize::new(800., 600.));
        let rect = [400, 40, 1200, 340];
        let normal = appkit_frame(rect, bounds, false, 2.);
        let flipped = appkit_frame(rect, bounds, true, 2.);
        assert_eq!(normal.origin, NSPoint::new(204., 437.));
        assert_eq!(flipped.origin, NSPoint::new(204., 27.));
        assert_eq!(normal.size, NSSize::new(400., 150.));
    }
}
