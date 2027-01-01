//! Native WebKit tab hosted inside the AppKit view supplied by winit.
//! All AppKit and WebKit objects stay on the main thread.
#[cfg(debug_assertions)]
#[path = "check.rs"]
pub(crate) mod check;
#[path = "cursor.rs"]
mod cursor;
#[path = "dialogs.rs"]
mod dialogs;
#[path = "menu.rs"]
mod menu;
#[path = "rules.rs"]
mod rules;
pub(crate) use menu::add_edit_menu;

use anyhow::{Context as _, ensure};
use block2::{DynBlock, RcBlock};
use eframe::egui;
use objc2::{
    AnyThread, DefinedClass, MainThreadOnly, Message, available, define_class, msg_send,
    rc::Retained,
    runtime::{AnyClass, AnyObject, Bool, ProtocolObject},
    sel,
};
use objc2_app_kit::{
    NSBitmapImageFileType, NSBitmapImageRep, NSEvent, NSEventMask, NSEventModifierFlags,
    NSEventType, NSImage, NSMenuDidBeginTrackingNotification, NSMenuDidEndTrackingNotification,
    NSSelectionDirection, NSView,
};
use objc2_foundation::{
    MainThreadMarker, NSArray, NSDictionary, NSError, NSKeyValueObservingOptions, NSNotification,
    NSNotificationCenter, NSObject, NSObjectNSKeyValueObserverRegistration, NSObjectProtocol,
    NSPoint, NSRect, NSRunLoop, NSSize, NSString, NSURL, NSURLAuthenticationChallenge,
    NSURLCredential, NSURLRequest, NSURLSessionAuthChallengeDisposition, NSUUID, ns_string,
};
use objc2_web_kit::{
    WKContentRuleList, WKContentWorld, WKFrameInfo, WKMediaCaptureType, WKNavigation,
    WKNavigationAction, WKNavigationActionPolicy, WKNavigationDelegate, WKNavigationType,
    WKOpenPanelParameters, WKPermissionDecision, WKScriptMessage, WKScriptMessageHandler,
    WKSecurityOrigin, WKUIDelegate, WKUserContentController, WKUserScript,
    WKUserScriptInjectionTime, WKWebView, WKWebViewConfiguration, WKWebsiteDataStore,
};
use std::{
    cell::{Cell, RefCell},
    collections::{BTreeSet, VecDeque},
    ffi::c_void,
    path::Path,
    ptr::{self, NonNull},
    rc::Rc,
    time::{Duration, Instant},
};

use super::{
    Ask, Event, LIST_WAIT, Lead, Seen, Shield, blocked_port, browser_shortcut, forget_focus,
    may_fill, password_entered, watch, web_url,
};
use crate::{blocklist::Cover, store::Blocking};
use dialogs::{Dialogs, Way};
use rules::Rules;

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
    /// Every origin that a frame of this page was at.
    framed: RefCell<BTreeSet<String>>,
    /// Pages that Back may show again, by the name of their watch script. A
    /// sandboxed frame says nothing when it returns.
    left: RefCell<VecDeque<Left>>,
    blocking: RefCell<Blocking>,
    /// The rules this view uses now.
    applied: RefCell<Option<Retained<WKContentRuleList>>>,
    shield: Cell<Shield>,
    /// An address that waits for the rules, and since when.
    waiting: RefCell<Option<(String, Instant)>>,
    /// A request made by this view, until WebKit starts that navigation.
    starting: RefCell<Option<Starting>>,
    /// The frame whose login field has the keyboard.
    login: RefCell<Option<String>>,
    /// A menu is open while the page has the keyboard.
    menu: Cell<bool>,
    /// From the key button, or any menu on a login field, until the user goes
    /// on in the page.
    choosing: Cell<bool>,
    agent: Cell<Agent>,
    /// The page gets no keyboard until the user goes there or opens another
    /// one. Without this, a page takes it back by selecting one of its fields.
    held: Cell<bool>,
    /// The next address comes from the user, and the page on its way that did.
    by_user: Cell<bool>,
    users: RefCell<Option<Retained<WKNavigation>>>,
    world: Retained<WKContentWorld>,
    dialogs: Dialogs,
    /// The user or an agent has done something on this page.
    used: Cell<bool>,
    /// The last click or key of the user in the page, unless an agent came since.
    pressed: Cell<Option<Instant>>,
    /// An agent uses the page, so the first thing that the user does here counts.
    watched: Cell<bool>,
}

struct Starting {
    navigation: Retained<WKNavigation>,
    stop: bool,
}

/// Whether the next page may be the doing of an agent.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Agent {
    Idle,
    /// Its action runs, or a page has started to load since.
    Acts,
    Acted(Instant),
}
impl Agent {
    fn recent(self) -> bool {
        const PAGE_WAIT: Duration = Duration::from_secs(10);
        match self {
            Self::Idle => false,
            Self::Acts => true,
            Self::Acted(at) => at.elapsed() < PAGE_WAIT,
        }
    }
}

type Frame = (String, Retained<WKFrameInfo>);
struct Left {
    id: String,
    frames: Vec<Frame>,
    framed: BTreeSet<String>,
}

impl State {
    /// Puts the rules on or takes them off for a page. WebKit has them for the
    /// whole view, so this comes before each page.
    fn protect(&self, view: &WKWebView, page: &str) {
        let cover = self.blocking.borrow().cover(page);
        let (list, shield) = match (cover, rules::get()) {
            (Cover::Blocked, Rules::Ready(list)) => (Some(list), Shield::Set(cover)),
            (Cover::Blocked, Rules::Failed) => (None, Shield::Failed),
            (Cover::Blocked, _) => (None, Shield::Late),
            _ => (None, Shield::Set(cover)),
        };
        self.shield.set(shield);
        let mut applied = self.applied.borrow_mut();
        if applied.is_some() != list.is_some() {
            let content = unsafe { view.configuration().userContentController() };
            match (&*applied, &list) {
                (Some(old), None) => unsafe { content.removeContentRuleList(old) },
                (None, Some(new)) => unsafe { content.addContentRuleList(new) },
                _ => {}
            }
            *applied = list;
        }
    }

    fn login(&self, frame: Option<&str>) {
        let before = self.login.replace(frame.map(str::to_owned));
        if before.is_some() != frame.is_some() {
            self.send(Event::Login(frame.is_some()));
        }
        // A right click selects the field that its menu is for.
        if frame.is_some() && self.menu.get() {
            self.choosing(true);
        }
    }

    /// The user turns to something else. A page that they opened and that is
    /// still on its way gets no keyboard either.
    fn elsewhere(&self) {
        self.held.set(true);
        self.by_user.set(false);
        self.users.take();
    }

    /// What the user types next must not land where an agent wants it.
    fn take_keyboard(&self, view: &WKWebView) {
        self.held.set(true);
        if holds_keyboard(view)
            && let Some(window) = view.window()
        {
            window.makeFirstResponder(unsafe { view.superview() }.as_deref().map(|v| &**v));
            forget_focus(&self.ctx);
        }
    }

    /// The action has ended. A page that it loads still counts, however slow.
    fn acted(&self, view: &WKWebView) {
        if self.agent.get() == Agent::Acts && !unsafe { view.isLoading() } {
            self.agent.set(Agent::Acted(Instant::now()));
        }
    }

    /// The user has clicked or typed in the page.
    fn by_hand(&self) {
        self.used.set(true);
        self.pressed.set(Some(Instant::now()));
        if self.watched.take() {
            self.send(Event::Used);
        }
    }

    fn choosing(&self, on: bool) {
        if self.choosing.replace(on) != on {
            self.send(Event::Choosing(on));
        }
    }

    fn requested(&self, navigation: Option<Retained<WKNavigation>>) {
        self.starting.replace(navigation.map(|navigation| Starting {
            navigation,
            stop: false,
        }));
    }

    fn send(&self, event: Event) {
        self.events.borrow_mut().push_back(event);
        self.ctx.request_repaint();
    }

    /// Ads load address after address for as long as a page is open. Nobody
    /// needs more of them than the origin.
    fn framed(&self, address: &str) {
        let origin = url::Url::parse(address).map(|url| url.origin().ascii_serialization());
        if let Ok(origin) = origin
            && self.framed.borrow_mut().insert(origin.clone())
        {
            self.send(Event::Framed(origin));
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
            for origin in framed {
                self.framed(&origin);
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
    // WebKit allows subclasses of WKWebView. This one only decides
    // whether the page may have the keyboard.
    #[unsafe(super = WKWebView)]
    #[thread_kind = MainThreadOnly]
    #[name = "InitdWebView"]
    #[ivars = Rc<State>]
    struct PageView;

    impl PageView {
        #[unsafe(method(becomeFirstResponder))]
        fn become_first_responder(&self) -> bool {
            let state = self.ivars();
            // The user goes from one view to the next with the keyboard.
            if self.window().is_some_and(|w| w.keyViewSelectionDirection() != NSSelectionDirection::DirectSelection) {
                state.held.set(false);
            }
            if !state.held.get() {
                let done: bool = unsafe { msg_send![super(self), becomeFirstResponder] };
                if done {
                    // Otherwise the rest goes to the chat field once this is hidden.
                    forget_focus(&state.ctx);
                }
                return done.into();
            }
            // Then the window has the keyboard itself. Give it back to the one
            // before, which may be a page in the other pane.
            let back = LEFT.take().or_else(|| unsafe { self.superview() });
            if let (Some(window), Some(back)) = (self.window(), back) {
                soon(move || {
                    if window.firstResponder().is_some_and(|r| r.downcast_ref::<NSView>().is_none()) {
                        window.makeFirstResponder(Some(&back));
                    }
                });
            }
            false
        }

        #[unsafe(method(resignFirstResponder))]
        fn resign_first_responder(&self) -> bool {
            let done: bool = unsafe { msg_send![super(self), resignFirstResponder] };
            if done {
                // The user leaves the page with Tab, which is no press beside it.
                if self.window().is_some_and(|w| w.keyViewSelectionDirection() != NSSelectionDirection::DirectSelection) {
                    self.ivars().elsewhere();
                }
                // AppKit asks the next one within the same turn.
                LEFT.set(Some(self.retain().into_super().into_super()));
                soon(|| drop(LEFT.take()));
            }
            done
        }

        /// Only VoiceOver and the like call this, never the page.
        #[unsafe(method(setAccessibilityFocused:))]
        fn set_accessibility_focused(&self, on: bool) {
            if on {
                enter(self, self.ivars());
            } else {
                unsafe { msg_send![super(self), setAccessibilityFocused: false] }
            }
        }
    }
);

/// Hands the page the keyboard, for the user only.
fn enter(view: &WKWebView, state: &State) {
    if !view.isHidden()
        && let Some(window) = view.window()
    {
        state.lead.end();
        state.held.set(false);
        window.makeFirstResponder(Some(view));
    }
}

thread_local! {
    /// The page that gives up the keyboard right now.
    static LEFT: RefCell<Option<Retained<NSView>>> = const { RefCell::new(None) };
}

/// Runs it in the next turn of the main loop.
fn soon(then: impl Fn() + 'static) {
    let block = RcBlock::new(then);
    // SAFETY: the main thread makes the block and runs it.
    unsafe { NSRunLoop::mainRunLoop().performBlock(&block) };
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
                    Some(k) if k == ns_string!("loading") => {
                        state.acted(view);
                        let loading = view.isLoading();
                        if !loading {
                            // A move within the page may never start a provisional load.
                            state.starting.take();
                        }
                        state.send(Event::Loading(loading));
                    }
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
            // Let embedded frames use their empty document, or the one that
            // the page around them wrote. A missing target
            // means window.open or target=_blank. Reuse this tab for web links.
            let allowed = web_url(&address) || (embedded && matches!(&*address, "about:blank" | "about:srcdoc"));
            let state = self.ivars();
            if allowed && !embedded && state.lead.stops(&state.page.borrow(), &address) {
                decide.call((WKNavigationActionPolicy::Cancel,));
                state.stopped.set(true);
                state.send(Event::Stopped(address));
                return;
            }
            if allowed && embedded {
                state.framed(&address);
            } else if unsafe { action.navigationType() } == WKNavigationType::BackForward {
                state.send(Event::History);
            }
            if allowed && frame.is_some() {
                if embedded {
                    decide.call((WKNavigationActionPolicy::Allow,));
                } else {
                    self.leave(view, address, decide);
                }
            } else {
                decide.call((WKNavigationActionPolicy::Cancel,));
                if allowed && blocked_port(&address) {
                    state.send(Event::Error(BLOCKED_PORT.into()));
                } else if allowed {
                    state.requested(unsafe { view.loadRequest(&request) });
                }
            }
        }

        #[unsafe(method(webView:didStartProvisionalNavigation:))]
        fn started(&self, view: &WKWebView, navigation: Option<&WKNavigation>) {
            let state = self.ivars();
            let request = state.starting.borrow_mut().take_if(|pending| {
                navigation.is_some_and(|n| ptr::eq(&*pending.navigation, n))
            });
            if request.is_some_and(|pending| pending.stop) {
                unsafe { view.stopLoading() };
                return;
            }
            let agent = &state.agent;
            if agent.get().recent() {
                agent.set(Agent::Acts);
            }
        }

        #[unsafe(method(webView:didCommitNavigation:))]
        fn committed(&self, view: &WKWebView, navigation: Option<&WKNavigation>) {
            let state = self.ivars();
            state.new_page();
            state.committed.set(true);
            state.frames.borrow_mut().clear();
            state.framed.borrow_mut().clear();
            // While another request waits, the view already gives that address.
            let page = unsafe { view.backForwardList().currentItem().map(|item| item.URL()).or_else(|| view.URL()) }
                .and_then(|u| u.absoluteString())
                .map(|s| s.to_string())
                .unwrap_or_default();
            state.page.replace(page.clone());
            // A page that crashed never says that it is gone.
            state.login(None);
            // What the user is choosing or typing was meant for the page before.
            let agent = state.agent.replace(Agent::Idle).recent();
            let users = navigation.is_some_and(|n| state.users.borrow().as_deref().is_some_and(|u| ptr::eq(u, n)));
            if users && !state.choosing.get() {
                state.held.set(false);
            } else if agent || state.choosing.get() {
                state.take_keyboard(view);
            }
            state.choosing(false);
            // Another address may have been asked for since this one was.
            state.protect(view, &page);
            state.send(Event::Opened(page));
        }

        #[unsafe(method(webView:didFailProvisionalNavigation:withError:))]
        fn failed_provisional(&self, view: &WKWebView, _navigation: Option<&WKNavigation>, error: &NSError) {
            // The page before it stays, unless yet another one is on its way.
            let state = self.ivars();
            if !unsafe { view.isLoading() } {
                state.stays();
                state.protect(view, &state.page.borrow());
            }
            state.failure(error);
        }

        #[unsafe(method(webView:didFailNavigation:withError:))]
        fn failed(&self, _view: &WKWebView, _navigation: Option<&WKNavigation>, error: &NSError) {
            self.ivars().failure(error);
        }

        #[unsafe(method(webViewWebContentProcessDidTerminate:))]
        fn terminated(&self, _view: &WKWebView) {
            self.ivars().settle();
            self.ivars().send(Event::Error("WebKit stopped. Reload this page to continue.".into()));
        }

        #[unsafe(method(webView:didReceiveAuthenticationChallenge:completionHandler:))]
        fn challenge(
            &self,
            _view: &WKWebView,
            challenge: &NSURLAuthenticationChallenge,
            done: &DynBlock<dyn Fn(NSURLSessionAuthChallengeDisposition, *mut NSURLCredential)>,
        ) {
            self.challenged(challenge, done);
        }
    }

    unsafe impl WKUIDelegate for Delegate {
        #[unsafe(method(webView:runJavaScriptAlertPanelWithMessage:initiatedByFrame:completionHandler:))]
        fn alert(&self, _view: &WKWebView, text: &NSString, frame: &WKFrameInfo, done: &DynBlock<dyn Fn()>) {
            self.ivars().ask(Ask::Alert, &text.to_string(), origin(frame), Way::Alert(done.copy()));
        }

        #[unsafe(method(webView:runJavaScriptConfirmPanelWithMessage:initiatedByFrame:completionHandler:))]
        fn confirm(&self, _view: &WKWebView, text: &NSString, frame: &WKFrameInfo, done: &DynBlock<dyn Fn(Bool)>) {
            self.ivars().ask(Ask::Confirm, &text.to_string(), origin(frame), Way::Confirm(done.copy()));
        }

        #[unsafe(method(webView:runJavaScriptTextInputPanelWithPrompt:defaultText:initiatedByFrame:completionHandler:))]
        fn prompt(
            &self,
            _view: &WKWebView,
            text: &NSString,
            default: Option<&NSString>,
            frame: &WKFrameInfo,
            done: &DynBlock<dyn Fn(*mut NSString)>,
        ) {
            let default = default.map(|s| s.to_string().chars().take(2000).collect()).unwrap_or_default();
            let way = Way::Prompt(done.copy());
            self.ivars().ask(Ask::Prompt { default }, &text.to_string(), origin(frame), way);
        }

        #[unsafe(method(webView:runOpenPanelWithParameters:initiatedByFrame:completionHandler:))]
        fn files(
            &self,
            _view: &WKWebView,
            parameters: &WKOpenPanelParameters,
            frame: &WKFrameInfo,
            done: &DynBlock<dyn Fn(*mut NSArray<NSURL>)>,
        ) {
            self.wants_files(parameters, frame, done);
        }

        #[unsafe(method(webView:requestMediaCapturePermissionForOrigin:initiatedByFrame:type:decisionHandler:))]
        fn capture(
            &self,
            _view: &WKWebView,
            from: &WKSecurityOrigin,
            _frame: &WKFrameInfo,
            kind: WKMediaCaptureType,
            done: &DynBlock<dyn Fn(WKPermissionDecision)>,
        ) {
            self.wants(dialogs::capture(kind), address_of(from), done);
        }
    }

    impl Delegate {
        // New in macOS 27, and the bindings do not have it yet.
        #[unsafe(method(webView:requestGeolocationPermissionForOrigin:initiatedByFrame:decisionHandler:))]
        fn location(
            &self,
            _view: &WKWebView,
            from: &WKSecurityOrigin,
            _frame: &WKFrameInfo,
            done: &DynBlock<dyn Fn(WKPermissionDecision)>,
        ) {
            self.wants("know your location", address_of(from), done);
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
                    state.framed(&origin(&frame));
                }
            }
            let here = state.login.borrow().as_deref() == Some(id);
            if word == "login" && may_fill(&state.page.borrow(), &origin(&frame)) {
                state.login(Some(id));
            } else if here && matches!(word, "other" | "gone") {
                state.login(None);
            }
            if word == "password" {
                state.choosing(false);
                password_entered(&state.page.borrow(), &origin(&frame), state.session_only);
                state.send(Event::Watch { password: true });
            } else if word == "clean" && main {
                state.send(Event::Watch { password: false });
            }
        }
    }
);

fn origin(frame: &WKFrameInfo) -> String {
    let origin = unsafe { frame.securityOrigin() };
    address_of(&origin)
}

fn address_of(origin: &WKSecurityOrigin) -> String {
    let (scheme, host, port) = unsafe {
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

/// A world of our own for the watch script, and whether it can look into closed
/// shadow roots. It can from macOS 15.4.
fn world(mtm: MainThreadMarker) -> (Retained<WKContentWorld>, bool) {
    if available!(macos = 27.0)
        && let Some(class) = AnyClass::get(c"WKContentWorldConfiguration")
    {
        // The bindings do not have these two yet. Both are public and new in 27.
        unsafe {
            let config: Retained<AnyObject> = msg_send![class, new];
            let _: () = msg_send![&config, setAllowAccessingClosedShadowRoots: true];
            let world = msg_send![objc2::class!(WKContentWorld), worldWithConfiguration: &*config];
            return (world, true);
        }
    }
    match private_world() {
        Some(world) => (world, true),
        None => (plain_world(mtm), false),
    }
}

/// The same before macOS 27, where WebKit has the setting from 15.4 but does not
/// make it public. An update may take it away, so this looks for each part.
/// WebKit knows such a world by its name, and throws if the same name comes
/// with other settings. So no other world may have this one.
fn private_world() -> Option<Retained<WKContentWorld>> {
    let class = AnyClass::get(c"_WKContentWorldConfiguration")?;
    let worlds = objc2::class!(WKContentWorld);
    class.instance_method(sel!(setName:))?;
    class.instance_method(sel!(setAllowAccessToClosedShadowRoots:))?;
    worlds.class_method(sel!(_worldWithConfiguration:))?;
    // SAFETY: all three are there, and take what WebKit's own header says.
    unsafe {
        let config: Retained<AnyObject> = msg_send![class, new];
        let _: () = msg_send![&config, setName: ns_string!("initd-closed-roots")];
        let _: () = msg_send![&config, setAllowAccessToClosedShadowRoots: true];
        msg_send![worlds, _worldWithConfiguration: &*config]
    }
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

const BLOCKED_PORT: &str =
    "WebKit does not open pages on this port. Use another port for the server.";

/// The size of a page that opens behind another tab. Without one it would
/// have no room for anything.
const BEHIND: NSRect = NSRect::new(NSPoint::new(0., 0.), NSSize::new(1024., 768.));

fn focused(view: &WKWebView) -> bool {
    view.window().is_some_and(|window| window.isKeyWindow()) && holds_keyboard(view)
}

fn holds_keyboard(view: &WKWebView) -> bool {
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

fn page_has_keyboard(window: &objc2_app_kit::NSWindow) -> bool {
    let responder = window.firstResponder();
    responder.is_some_and(|r| r.downcast_ref::<WKWebView>().is_some())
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
        menu::shortcuts(event.window(mtm).is_some_and(|w| page_has_keyboard(&w)));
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

/// Whether the main mouse button is down, wherever the pointer is.
#[cfg_attr(test, allow(dead_code))]
pub(crate) fn button_down() -> bool {
    NSEvent::pressedMouseButtons() & 1 != 0
}

/// Whether a drag in the title area may move the window. AppKit does that by itself
/// for whatever is drawn there, beside the events it sends.
pub(crate) fn window_moves(view: isize, moves: bool) {
    // SAFETY: the view belongs to the open window, which outlives this frame.
    let Some(view) = (unsafe { (view as *const NSView).as_ref() }) else {
        return;
    };
    if let Some(window) = view.window()
        && window.isMovable() != moves
    {
        window.setMovable(moves);
    }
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
    let window = view.window().map_or(0, |w| w.windowNumber());
    if event.windowNumber() != window {
        return false;
    }
    let key = event.r#type() == NSEventType::KeyDown;
    if !key {
        let at = view.convertPoint_fromView(event.locationInWindow(), None);
        // One that is not on show yet would take the keyboard as it opens.
        let inside = view.mouse_inRect(at, view.bounds());
        if view.isHidden() && inside {
            return false;
        }
        if inside {
            state.lead.end();
            state.by_hand();
            state.held.set(false);
        } else {
            state.elsewhere();
        }
    }
    if !holds_keyboard(view) {
        return false;
    }
    // The list of macOS has a window of its own. This is the page again.
    state.choosing(false);
    if !key {
        return false;
    }
    state.lead.end();
    state.by_hand();
    let Some(key) = shortcut(event) else {
        return false;
    };
    if !event.isARepeat() {
        state.send(Event::Shortcut(key));
    }
    true
}

/// The list of macOS opens from a right click and from the menu bar as well.
/// initd cannot tell what is chosen there, so any menu on a login field counts.
fn menus(
    view: &Retained<WKWebView>,
    state: &Rc<State>,
) -> [Retained<ProtocolObject<dyn NSObjectProtocol>>; 2] {
    let center = NSNotificationCenter::defaultCenter();
    let heard = |name, open: bool| {
        let (weak, view) = (Rc::downgrade(state), view.clone());
        let block = RcBlock::new(move |_: NonNull<NSNotification>| {
            let Some(state) = weak.upgrade() else { return };
            let here = open && !view.isHidden() && focused(&view);
            state.menu.set(here);
            if here && state.login.borrow().is_some() {
                state.choosing(true);
            }
        });
        // SAFETY: menus open and close on the main thread, where this is too.
        unsafe { center.addObserverForName_object_queue_usingBlock(Some(name), None, None, &block) }
    };
    unsafe {
        [
            heard(NSMenuDidBeginTrackingNotification, true),
            heard(NSMenuDidEndTrackingNotification, false),
        ]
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
    menus: [Retained<ProtocolObject<dyn NSObjectProtocol>>; 2],
    /// Above the page while an agent uses it.
    cursor: RefCell<Option<cursor::Cursor>>,
}

/// One question to the page and all its frames.
struct Check {
    id: u64,
    waiting: Cell<usize>,
    result: RefCell<Result<Seen, String>>,
}
const NO_SUCH_FRAME: isize = 12;
/// What the answer of one frame, or its error, says about it. Only one that the
/// page has taken away has nothing to hide.
fn answered(seen: Option<Seen>, error: Option<isize>, main: bool) -> Result<Seen, String> {
    match (seen, error) {
        (Some(seen), _) => Ok(seen),
        (None, Some(NO_SUCH_FRAME)) if !main => Ok(Seen::default()),
        _ => Err("The page could not be checked for a password.".into()),
    }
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
                all.shown |= seen.shown;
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
        let (world, sees) = world(mtm);
        Self::build(parent, profile, ctx, session_only, world, !sees, mtm)
    }

    /// With `open`, the page gets open shadow roots where it asks for closed ones.
    fn build(
        parent: isize,
        profile: &Path,
        ctx: egui::Context,
        session_only: bool,
        world: Retained<WKContentWorld>,
        open: bool,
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
            blocking: RefCell::new(Blocking::none()),
            applied: RefCell::default(),
            shield: Cell::new(Shield::Set(Cover::Off)),
            waiting: RefCell::default(),
            starting: RefCell::default(),
            login: RefCell::default(),
            menu: Cell::new(false),
            choosing: Cell::new(false),
            agent: Cell::new(Agent::Idle),
            held: Cell::new(false),
            by_user: Cell::new(false),
            users: RefCell::default(),
            world: world.clone(),
            dialogs: Dialogs::default(),
            used: Cell::new(false),
            pressed: Cell::new(None),
            watched: Cell::new(false),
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
            if open {
                content.addUserScript(
                    &WKUserScript::initWithSource_injectionTime_forMainFrameOnly_inContentWorld(
                        WKUserScript::alloc(mtm),
                        ns_string!(include_str!("roots.js")),
                        WKUserScriptInjectionTime::AtDocumentStart,
                        false,
                        &WKContentWorld::pageWorld(mtm),
                    ),
                );
            }
            content.addScriptMessageHandler_contentWorld_name(
                ProtocolObject::from_ref(&*delegate),
                &world,
                ns_string!("initd"),
            );
            let view = PageView::alloc(mtm).set_ivars(state.clone());
            let view: Retained<PageView> = msg_send![
                super(view), initWithFrame: BEHIND, configuration: &*config];
            let view = view.into_super();
            view.setHidden(true);
            view.setAllowsBackForwardNavigationGestures(true);
            view.setAllowsMagnification(true);
            view.setNavigationDelegate(Some(ProtocolObject::from_ref(&*delegate)));
            view.setUIDelegate(Some(ProtocolObject::from_ref(&*delegate)));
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
        let menus = menus(&view, &state);
        state.send(Event::Ready);
        Ok(Self {
            _jar: store,
            parent,
            view,
            delegate,
            world,
            monitor,
            menus,
            cursor: RefCell::default(),
        })
    }

    /// The settings for ads and trackers. A page that is there already keeps
    /// what it loaded.
    pub(in crate::ui) fn blocking(&self, blocking: &Blocking, profile: &Path) {
        let state = self.delegate.ivars();
        if *state.blocking.borrow() != *blocking {
            state.blocking.replace(blocking.clone());
        }
        if blocking.on
            && let Some(mtm) = MainThreadMarker::new()
        {
            rules::load(profile, &state.ctx, mtm);
        }
    }

    /// What happened to ads and trackers on the page on show.
    pub(in crate::ui) fn shield(&self) -> Shield {
        self.delegate.ivars().shield.get()
    }

    pub(in crate::ui) fn poll(&mut self) -> Option<Event> {
        let state = self.delegate.ivars();
        let ready = state.waiting.borrow().as_ref().is_some_and(|(_, since)| {
            !matches!(rules::get(), Rules::Loading) || since.elapsed() >= LIST_WAIT
        });
        if ready && let Some((url, _)) = state.waiting.take() {
            self.open(&url);
        }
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

    /// [`Event::Used`] follows once the user clicks or types in the page.
    pub(in crate::ui) fn tell_use(&self) {
        self.delegate.ivars().watched.set(true);
    }

    /// Whether the user is typing in the page.
    pub(in crate::ui) fn typing(&self) -> bool {
        const LATELY: Duration = Duration::from_secs(5);
        let at = self.delegate.ivars().pressed.get();
        holds_keyboard(&self.view) && at.is_some_and(|at| at.elapsed() < LATELY)
    }

    pub(in crate::ui) fn focus_parent(&self) {
        if focused(&self.view)
            && let Some(window) = self.parent.window()
        {
            window.makeFirstResponder(Some(&self.parent));
        }
        // Without the keyboard, the page gets nothing any more, and cannot take it back.
        let state = self.delegate.ivars();
        state.elsewhere();
        state.choosing(false);
    }

    /// Something else in initd has the focus. A page that still has the keyboard
    /// keeps it, because the user may be typing there.
    pub(in crate::ui) fn stay_away(&self) {
        let state = self.delegate.ivars();
        if !holds_keyboard(&self.view) && !state.choosing.get() {
            state.elsewhere();
        }
    }

    /// Known here before the event for it is read.
    pub(in crate::ui) fn is_choosing(&self) -> bool {
        self.delegate.ivars().choosing.get()
    }

    pub(in crate::ui) fn lead(&self) -> &Lead {
        &self.delegate.ivars().lead
    }

    /// Before an agent acts here: neither its action nor a page that comes of
    /// it gets what the user is typing.
    pub(in crate::ui) fn before_agent(&self) {
        let state = self.delegate.ivars();
        state.elsewhere();
        state.take_keyboard(&self.view);
        state.agent.set(Agent::Acts);
        state.pressed.set(None);
    }

    /// The user opens the next address. The page on show gets no keyboard for
    /// that, because an agent may have opened it.
    pub(in crate::ui) fn user_opens(&self) {
        self.delegate.ivars().by_user.set(true);
    }

    /// The user goes into the page without a click.
    pub(in crate::ui) fn enter(&self) {
        enter(&self.view, self.delegate.ivars());
    }

    /// Whether macOS has a list of logins to choose from.
    pub(in crate::ui) fn offers_logins(&self) -> bool {
        menu::offers_logins()
    }

    /// Opens the Edit menu below the key button, with the field in the page
    /// selected again. Only for the user's own click.
    pub(in crate::ui) fn choose_login(&self, button: [i32; 4]) {
        let state = self.delegate.ivars();
        let Some(window) = self.parent.window() else {
            return;
        };
        state.choosing(true);
        state.held.set(false);
        let flipped = self.parent.isFlipped();
        let area = appkit_frame(
            button,
            self.parent.bounds(),
            flipped,
            window.backingScaleFactor(),
        );
        let below = if flipped {
            area.origin.y + area.size.height + 4.
        } else {
            area.origin.y - 4.
        };
        let at = NSPoint::new(area.origin.x, below);
        let (view, weak) = (self.view.clone(), Rc::downgrade(state));
        let ready = move || {
            // The field may be gone since the button was drawn.
            weak.upgrade()
                .is_some_and(|state| state.choosing.get() && state.login.borrow().is_some())
                && view
                    .window()
                    .is_some_and(|window| window.makeFirstResponder(Some(&view)))
        };
        let weak = Rc::downgrade(state);
        menu::open(self.parent.clone(), at, ready, move |chosen| {
            if !chosen && let Some(state) = weak.upgrade() {
                state.choosing(false);
            }
        });
    }

    pub(in crate::ui) fn navigate(&self, url: &str) {
        let state = self.delegate.ivars();
        state.goes(url);
        state.waiting.take();
        if state.blocking.borrow().cover(url) == Cover::Blocked
            && matches!(rules::get(), Rules::Loading)
        {
            state
                .waiting
                .replace(Some((url.to_owned(), Instant::now())));
            state.send(Event::Loading(true));
            state.ctx.request_repaint_after(LIST_WAIT);
        } else {
            self.open(url);
        }
    }

    fn open(&self, url: &str) {
        if web_url(url) && blocked_port(url) {
            // The page before stays, as with any other address that fails.
            self.stop();
            let state = self.delegate.ivars();
            state.stays();
            state.by_user.set(false);
            state.send(Event::Loading(true));
            state.send(Event::Loading(false));
            state.send(Event::Error(BLOCKED_PORT.into()));
        } else if web_url(url)
            && let Some(address) = NSURL::URLWithString(&NSString::from_str(url))
        {
            let request = NSURLRequest::requestWithURL(&address);
            let page = unsafe { self.view.loadRequest(&request) };
            let state = self.delegate.ivars();
            state.requested(page.clone());
            state.users.replace(page.filter(|_| state.by_user.take()));
        } else {
            self.delegate.ivars().send(Event::Error(
                "Enter an HTTP or HTTPS address without embedded credentials.".into(),
            ));
        }
    }

    pub(in crate::ui) fn back(&self) {
        self.delegate.ivars().settle();
        unsafe {
            if self.view.canGoBack() {
                self.delegate.ivars().requested(self.view.goBack());
            }
        }
    }

    pub(in crate::ui) fn forward(&self) {
        self.delegate.ivars().settle();
        unsafe {
            if self.view.canGoForward() {
                self.delegate.ivars().requested(self.view.goForward());
            }
        }
    }

    pub(in crate::ui) fn reload(&self) {
        self.delegate.ivars().goes("");
        unsafe {
            self.delegate.ivars().requested(self.view.reload());
        }
    }

    pub(in crate::ui) fn stop(&self) {
        let state = self.delegate.ivars();
        state.settle();
        if state.waiting.take().is_some() {
            state.send(Event::Loading(false));
        }
        // isLoading can become true before didStartProvisionalNavigation. Calling
        // stopLoading in that gap can leave it true forever. Stop the matching
        // navigation at its start, never a later request that replaced it.
        if let Some(pending) = state.starting.borrow_mut().as_mut() {
            pending.stop = true;
            return;
        }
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
        let (view, weak) = (self.view.clone(), Rc::downgrade(self.delegate.ivars()));
        RcBlock::new(move |value: *mut AnyObject, error: *mut NSError| {
            let Some(state) = weak.upgrade() else { return };
            state.acted(&view);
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
                let Some(state) = weak.upgrade() else { return };
                let answer = unsafe { value.as_ref() }
                    .and_then(|v| v.downcast_ref::<NSString>())
                    .and_then(|v| Seen::read(&v.to_string()));
                let error = unsafe { error.as_ref() }.map(NSError::code);
                if answer.is_none() && error == Some(NO_SUCH_FRAME) {
                    let mut frames = state.frames.borrow_mut();
                    frames.retain(|(known, _)| Some(known) != name.as_ref());
                }
                check.answer(&state, answered(answer, error, name.is_none()));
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
        self.delegate.ivars().settle();
        unsafe {
            if let Some(monitor) = self.monitor.take() {
                NSEvent::removeMonitor(&monitor);
            }
            for menu in &self.menus {
                NSNotificationCenter::defaultCenter().removeObserver(menu.as_ref());
            }
            self.view.setNavigationDelegate(None);
            self.view.setUIDelegate(None);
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
    fn an_agent_counts_for_the_next_page_until_some_time_after_its_action() {
        let ago = |secs| Agent::Acted(Instant::now() - Duration::from_secs(secs));
        assert!(Agent::Acts.recent() && ago(1).recent());
        assert!(!Agent::Idle.recent() && !ago(11).recent());
    }

    #[test]
    fn a_frame_that_gives_no_answer_does_not_count_as_clean() {
        const OTHER_ERROR: isize = 4;
        for (error, main) in [
            (None, false),
            (Some(OTHER_ERROR), false),
            (None, true),
            (Some(NO_SUCH_FRAME), true),
        ] {
            assert!(answered(None, error, main).is_err(), "{error:?} {main}");
        }
        let gone = answered(None, Some(NO_SUCH_FRAME), false);
        assert!(gone.is_ok_and(|seen| !seen.password));
        let seen = Seen::read("1");
        assert!(answered(seen, None, false).is_ok_and(|seen| seen.password));
    }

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
