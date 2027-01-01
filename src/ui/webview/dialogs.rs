//! What a page or WebKit asks the user, and the way back for the answer.
//!
//! WebKit ends the whole app when an answer gets lost. So each one sits in a
//! value that says no by itself when it is dropped.
use super::*;
use crate::ui::webview::{Ask, Dialog, Said};
use objc2::{
    runtime::{Bool, Sel},
    sel,
};
use objc2_app_kit::{NSModalResponseOK, NSOpenPanel};
use objc2_foundation::{
    NSArray, NSTimer, NSURLAuthenticationChallenge, NSURLAuthenticationMethodHTTPBasic,
    NSURLAuthenticationMethodHTTPDigest, NSURLAuthenticationMethodServerTrust, NSURLCredential,
    NSURLCredentialPersistence, NSURLSessionAuthChallengeDisposition as Disposition,
};
use objc2_web_kit::{WKMediaCaptureType, WKOpenPanelParameters, WKPermissionDecision};
use std::sync::atomic::{AtomicU64, Ordering};

pub(super) enum Way {
    Alert(RcBlock<dyn Fn()>),
    Confirm(RcBlock<dyn Fn(Bool)>),
    Prompt(RcBlock<dyn Fn(*mut NSString)>),
    Files(RcBlock<dyn Fn(*mut NSArray<NSURL>)>),
    Permission(RcBlock<dyn Fn(WKPermissionDecision)>),
    SignIn(RcBlock<dyn Fn(Disposition, *mut NSURLCredential)>),
    Leave(Box<dyn FnOnce(bool)>),
}

/// An answer that is still to come.
pub(super) struct Open {
    pub id: u64,
    way: Option<Way>,
}
impl Open {
    fn answer(mut self, said: Said) {
        if let Some(way) = self.way.take() {
            way.say(said);
        }
    }
}
impl Drop for Open {
    fn drop(&mut self) {
        if let Some(way) = self.way.take() {
            way.say(Said::No);
        }
    }
}

impl Way {
    fn say(self, said: Said) {
        let yes = !matches!(said, Said::No);
        match self {
            Self::Alert(done) => done.call(()),
            Self::Confirm(done) => done.call((Bool::new(yes),)),
            Self::Prompt(done) => {
                let text = match said {
                    Said::No => None,
                    Said::Text(text) => Some(NSString::from_str(&text)),
                    _ => Some(NSString::new()),
                };
                done.call((pointer(text.as_deref()),));
            }
            Self::Files(done) => {
                let files = match said {
                    Said::Files(paths) if !paths.is_empty() => {
                        let urls = paths.iter().map(|path| {
                            NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()))
                        });
                        Some(NSArray::from_retained_slice(&urls.collect::<Vec<_>>()))
                    }
                    _ => None,
                };
                done.call((pointer(files.as_deref()),));
            }
            Self::Permission(done) => done.call((if yes {
                WKPermissionDecision::Grant
            } else {
                WKPermissionDecision::Deny
            },)),
            Self::SignIn(done) => match said {
                // Every picture of the page asks again without this. It is
                // gone when initd quits.
                Said::SignIn { name, password } => {
                    let credential = NSURLCredential::credentialWithUser_password_persistence(
                        &NSString::from_str(&name),
                        &NSString::from_str(&password),
                        NSURLCredentialPersistence::ForSession,
                    );
                    done.call((Disposition::UseCredential, pointer(Some(&*credential))));
                }
                // The site then shows its own page about it.
                _ => done.call((Disposition::RejectProtectionSpace, ptr::null_mut())),
            },
            Self::Leave(then) => then(yes),
        }
    }
}

fn pointer<T>(value: Option<&T>) -> *mut T {
    value.map_or(ptr::null_mut(), |v| ptr::from_ref(v).cast_mut())
}

/// The dialogs of a tab. A page has one message at a time, but a frame can ask
/// for something as well.
#[derive(Default)]
pub(super) struct Dialogs {
    open: RefCell<VecDeque<Open>>,
    /// Which beforeunload replies still belong to this page and action.
    revision: Cell<u64>,
    /// Messages since the page opened, and whether the user wants no more.
    count: Cell<usize>,
    quiet: Cell<bool>,
    /// When the user or an agent told the page to go elsewhere. One that says
    /// something again and again would never get there.
    pub(super) going: Cell<Option<Instant>>,
    /// The page may be left without another question.
    leaving: Cell<bool>,
    /// Where the page on its way comes from.
    pub(super) coming: RefCell<String>,
    panel: RefCell<Option<(u64, Retained<NSOpenPanel>)>>,
}

/// How long a page on its way out says nothing.
pub(super) const GOING: Duration = Duration::from_secs(5);

impl State {
    pub(super) fn ask(&self, ask: Ask, text: &str, from: String, way: Way) {
        static LAST: AtomicU64 = AtomicU64::new(0);
        const MOST: usize = 8;
        let id = LAST.fetch_add(1, Ordering::Relaxed) + 1;
        let open = Open { id, way: Some(way) };
        let dialogs = &self.dialogs;
        let message = ask.is_message();
        let going = dialogs.going.get().is_some_and(|at| at.elapsed() < GOING);
        if message && (dialogs.quiet.get() || going) || dialogs.open.borrow().len() >= MOST {
            return;
        }
        if message {
            dialogs.count.set(dialogs.count.get() + 1);
        }
        dialogs.open.borrow_mut().push_back(open);
        self.send(Event::Dialog(Dialog {
            id,
            ask,
            // The rest would never be read, and a page can send a lot.
            text: text.chars().take(2000).collect(),
            from,
            again: message && dialogs.count.get() > 1,
        }));
    }

    fn answer(&self, id: u64, said: Said) {
        let mut dialogs = self.dialogs.open.borrow_mut();
        let Some(n) = dialogs.iter().position(|open| open.id == id) else {
            return;
        };
        let open = dialogs.remove(n);
        drop(dialogs);
        if let Some(open) = open {
            open.answer(said);
        }
        self.close_panel(id);
        self.send(Event::Answered(id));
    }

    /// Says no to everything that is open. Without an answer the page stays.
    pub(super) fn settle(&self) {
        // A close can still be waiting for JavaScript, or the UI may not
        // have received its answer yet. A new action supersedes both.
        let revision = &self.dialogs.revision;
        revision.set(revision.get().wrapping_add(1));
        self.events
            .borrow_mut()
            .retain(|e| !matches!(e, Event::Close));
        loop {
            let id = self.dialogs.open.borrow().front().map(|open| open.id);
            let Some(id) = id else { return };
            self.answer(id, Said::No);
        }
    }

    /// The page goes to this address, if it does not object.
    pub(super) fn goes(&self, to: &str) {
        let leaves = leaves(&self.page.borrow(), to);
        self.dialogs.going.set(leaves.then(Instant::now));
        self.settle();
    }

    fn close_panel(&self, id: u64) {
        let panel = self.dialogs.panel.borrow_mut().take_if(|(n, _)| *n == id);
        if let Some((_, panel)) = panel {
            // SAFETY: this is the main thread, and there is no sender.
            unsafe { panel.cancel(None) };
        }
    }

    /// Another page is there. What the one before asked is void.
    pub(super) fn new_page(&self) {
        self.settle();
        let dialogs = &self.dialogs;
        dialogs.count.set(0);
        dialogs.quiet.set(false);
        self.stays();
        self.used.set(false);
    }

    /// The page did not leave after all.
    pub(super) fn stays(&self) {
        self.dialogs.leaving.set(false);
        self.dialogs.going.take();
        self.dialogs.coming.take();
    }

    /// Whether this challenge is about the page itself. A picture from another
    /// host could otherwise ask for the password of a site in its name.
    fn own(&self, origin: &str) -> bool {
        let same = |address: &str| {
            let place = |s: &str| url::Url::parse(s).ok().map(|url| url.origin());
            place(address).is_some_and(|a| a.is_tuple() && Some(a) == place(origin))
        };
        same(&self.dialogs.coming.borrow()) || same(&self.page.borrow())
    }
}

/// Whether going there takes the page away. A place inside it does not.
fn leaves(page: &str, to: &str) -> bool {
    let whole = |address: &str| address.split('#').next().unwrap_or_default().to_owned();
    !to.contains('#') || whole(page) != whole(to)
}

/// Asks the page whether it has something unsaved, in the way that browsers do.
/// A page that does not answer in time has nothing to say.
fn objects(view: &WKWebView, state: &Rc<State>, then: impl FnOnce(&Rc<State>, bool) + 'static) {
    const PATIENCE: f64 = 1.;
    let script = ns_string!(
        "(() => { const e = document.createEvent('BeforeUnloadEvent'); \
         e.initEvent('beforeunload', false, true); window.dispatchEvent(e); \
         return e.defaultPrevented || !!e.returnValue ? 'stay' : 'go' })()"
    );
    let revision = state.dialogs.revision.get();
    let weak = Rc::downgrade(state);
    let current = move |stay| {
        if let Some(state) = weak.upgrade()
            && state.dialogs.revision.get() == revision
        {
            then(&state, stay);
        }
    };
    let then = Rc::new(RefCell::new(Some(current)));
    let once = then.clone();
    let answered = RcBlock::new(move |value: *mut AnyObject, _: *mut NSError| {
        // SAFETY: WebKit passes a live object or nothing.
        let stay = unsafe { value.as_ref() }
            .and_then(|v| v.downcast_ref::<NSString>())
            .is_some_and(|v| v.to_string() == "stay");
        if let Some(then) = once.take() {
            then(stay);
        }
    });
    let late = RcBlock::new(move |_: NonNull<NSTimer>| {
        if let Some(then) = then.take() {
            then(false);
        }
    });
    // SAFETY: both blocks are made and run on the main thread.
    unsafe {
        view.evaluateJavaScript_inFrame_inContentWorld_completionHandler(
            script,
            None,
            &state.world,
            Some(&answered),
        );
        NSTimer::scheduledTimerWithTimeInterval_repeats_block(PATIENCE, false, &late);
    }
}

/// Lets a page go on to another address, or not. Not if this is dropped.
struct Decide(Option<RcBlock<dyn Fn(WKNavigationActionPolicy)>>);
impl Decide {
    fn say(&mut self, policy: WKNavigationActionPolicy) {
        if let Some(decide) = self.0.take() {
            decide.call((policy,));
        }
    }
}
impl Drop for Decide {
    fn drop(&mut self) {
        self.say(WKNavigationActionPolicy::Cancel);
    }
}

impl Delegate {
    /// The page goes to another address, unless it has something unsaved and
    /// the user stays.
    pub(super) fn leave(
        &self,
        view: &WKWebView,
        address: String,
        decide: &DynBlock<dyn Fn(WKNavigationActionPolicy)>,
    ) {
        let state = self.ivars();
        let mut decide = Decide(Some(decide.copy()));
        let (weak, view) = (Rc::downgrade(state), view.retain());
        let to = address.clone();
        let mut go = {
            let view = view.clone();
            move |yes: bool| {
                let Some(state) = weak.upgrade() else { return };
                // The agent's rights may have changed while the user was asked.
                let stops = state.lead.stops(&state.page.borrow(), &to);
                if yes && !stops {
                    state.dialogs.leaving.set(true);
                    state.dialogs.coming.replace(to.clone());
                    state.protect(&view, &to);
                    decide.say(WKNavigationActionPolicy::Allow);
                    return;
                }
                state.stopped.set(true);
                state.dialogs.going.take();
                decide.say(WKNavigationActionPolicy::Cancel);
                if yes {
                    state.send(Event::Stopped(to.clone()));
                }
            }
        };
        // Stop may arrive before WebKit asks whether to leave. Cancel here so
        // the page and its edits stay put without a late confirmation dialog.
        if state.starting.borrow().as_ref().is_some_and(|p| p.stop) {
            go(false);
            return;
        }
        let page = state.page.borrow().clone();
        if !state.used.get() || state.dialogs.leaving.get() || !leaves(&page, &address) {
            // The answer also counts where the site sends the page on. Without
            // one, the next page may still have to ask.
            let asked = state.dialogs.leaving.get();
            go(true);
            state.dialogs.leaving.set(asked);
            return;
        }
        objects(&view, state, move |state, stay| {
            if stay {
                state.ask(
                    Ask::Leave { closes: false },
                    "",
                    page,
                    Way::Leave(Box::new(go)),
                );
            } else {
                go(true);
            }
        });
    }

    pub(super) fn challenged(
        &self,
        challenge: &NSURLAuthenticationChallenge,
        done: &DynBlock<dyn Fn(Disposition, *mut NSURLCredential)>,
    ) {
        let challenge = behind(challenge, sel!(protectionSpace));
        let space = behind(&*challenge.protectionSpace(), sel!(authenticationMethod));
        let method = space.authenticationMethod();
        // SAFETY: constants of the system.
        let (basic, digest, trust) = unsafe {
            (
                NSURLAuthenticationMethodHTTPBasic,
                NSURLAuthenticationMethodHTTPDigest,
                NSURLAuthenticationMethodServerTrust,
            )
        };
        if *method == *trust {
            // The certificate of a site. macOS decides, as it did before.
            done.call((Disposition::PerformDefaultHandling, ptr::null_mut()));
            return;
        }
        let scheme = space.protocol().map(|s| s.to_string()).unwrap_or_default();
        let host = space.host().to_string();
        let host = if host.contains(':') && !host.starts_with('[') {
            format!("[{host}]")
        } else {
            host
        };
        let address = format!("{scheme}://{host}:{}/", space.port());
        let state = self.ivars();
        let way = Way::SignIn(done.copy());
        let asks = (*method == *basic || *method == *digest)
            && !space.isProxy()
            && web_url(&address)
            && state.own(&address);
        if !asks {
            drop(Open {
                id: 0,
                way: Some(way),
            });
            return;
        }
        let from = url::Url::parse(&address)
            .map(|url| url.origin().ascii_serialization())
            .unwrap_or_default();
        let ask = Ask::SignIn {
            secure: scheme == "https" || crate::blocklist::local(&address),
            again: challenge.previousFailureCount() > 0,
        };
        state.ask(ask, "", from, way);
    }

    pub(super) fn wants_files(
        &self,
        parameters: &WKOpenPanelParameters,
        frame: &WKFrameInfo,
        done: &DynBlock<dyn Fn(*mut NSArray<NSURL>)>,
    ) {
        /// A click of the user counts for as long as WebKit lets it count.
        const CLICK: Duration = Duration::from_secs(5);
        let state = self.ivars();
        let by_user = state.pressed.get().is_some_and(|at| at.elapsed() < CLICK);
        // SAFETY: plain properties, read on the main thread.
        let ask = unsafe {
            Ask::Files {
                many: parameters.allowsMultipleSelection(),
                folders: parameters.allowsDirectories(),
                by_user,
            }
        };
        state.ask(ask, "", origin(frame), Way::Files(done.copy()));
    }

    pub(super) fn wants(
        &self,
        what: &'static str,
        origin: String,
        done: &DynBlock<dyn Fn(WKPermissionDecision)>,
    ) {
        let way = Way::Permission(done.copy());
        self.ivars().ask(Ask::Permission(what), "", origin, way);
    }
}

/// WebKit hands over a stand-in for some objects of the system. It passes every
/// call on, but does not have the methods itself, which the bindings check.
fn behind<T: Message>(object: &T, method: Sel) -> Retained<T> {
    // SAFETY: every Objective-C object can be seen as one, and what it passes
    // its calls on to is of the class that it stands for.
    unsafe {
        let any = &*ptr::from_ref(object).cast::<AnyObject>();
        let passes = sel!(forwardingTargetForSelector:);
        let class = any.class();
        if class.instance_method(method).is_none() && class.instance_method(passes).is_some() {
            let target: Option<Retained<T>> = msg_send![any, forwardingTargetForSelector: method];
            if let Some(target) = target {
                return target;
            }
        }
        object.retain()
    }
}

pub(super) fn capture(kind: WKMediaCaptureType) -> &'static str {
    match kind {
        WKMediaCaptureType::Camera => "use your camera",
        WKMediaCaptureType::Microphone => "use your microphone",
        _ => "use your camera and microphone",
    }
}

impl WebView {
    pub(in crate::ui) fn answer(&self, id: u64, said: Said) {
        self.delegate.ivars().answer(id, said);
    }

    /// The user wants no more messages from this page.
    pub(in crate::ui) fn no_more_dialogs(&self) {
        self.delegate.ivars().dialogs.quiet.set(true);
    }

    /// Opens the system window for the files that a page asks for. Only for
    /// the user's own click.
    pub(in crate::ui) fn choose_files(&self, id: u64, many: bool, folders: bool) {
        let state = self.delegate.ivars();
        let (Some(window), Some(mtm)) = (self.parent.window(), MainThreadMarker::new()) else {
            return;
        };
        if state.dialogs.panel.borrow().is_some() {
            return;
        }
        let panel = NSOpenPanel::openPanel(mtm);
        panel.setAllowsMultipleSelection(many);
        panel.setCanChooseDirectories(folders);
        panel.setCanChooseFiles(true);
        let weak = Rc::downgrade(state);
        let chosen = panel.clone();
        let done = RcBlock::new(move |response| {
            let Some(state) = weak.upgrade() else { return };
            state.dialogs.panel.take();
            let urls = chosen.URLs();
            let paths = urls.iter().filter_map(|url| url.path());
            let said = if response == NSModalResponseOK {
                Said::Files(paths.map(|path| path.to_string().into()).collect())
            } else {
                Said::No
            };
            state.answer(id, said);
        });
        state.dialogs.panel.replace(Some((id, panel.clone())));
        panel.beginSheetModalForWindow_completionHandler(&window, &done);
    }

    /// Whether the tab may close at once. Otherwise the page is asked first,
    /// and [`Event::Close`] follows if it may.
    pub(in crate::ui) fn may_close(&self) -> bool {
        let state = self.delegate.ivars();
        state.settle();
        if !state.used.get() {
            return true;
        }
        objects(&self.view, state, move |state, stay| {
            let page = state.page.borrow().clone();
            let weak = Rc::downgrade(state);
            let close = move |yes: bool| {
                if yes && let Some(state) = weak.upgrade() {
                    state.send(Event::Close);
                }
            };
            if stay {
                state.ask(
                    Ask::Leave { closes: true },
                    "",
                    page,
                    Way::Leave(Box::new(close)),
                );
            } else {
                close(true);
            }
        });
        false
    }

    /// An agent has used the page, so it may have something unsaved now.
    pub(in crate::ui) fn used(&self) {
        self.delegate.ivars().used.set(true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dialog_that_is_dropped_says_no_once() {
        let said = Rc::new(RefCell::new(vec![]));
        let open = |id| {
            let said = said.clone();
            let way = Way::Leave(Box::new(move |yes| said.borrow_mut().push((id, yes))));
            Open { id, way: Some(way) }
        };
        drop(open(1));
        open(2).answer(Said::Yes);
        open(3).answer(Said::No);
        assert_eq!(*said.borrow(), [(1, false), (2, true), (3, false)]);
    }

    #[test]
    fn a_place_inside_the_page_does_not_leave_it() {
        let page = "https://example.org/a?q#top";
        assert!(!leaves(page, "https://example.org/a?q#end"));
        for to in [
            "https://example.org/a?q",
            "https://example.org/a#end",
            "https://example.org/b",
        ] {
            assert!(leaves(page, to), "{to}");
        }
    }
}
