//! Native WebKit tab hosted inside the AppKit view supplied by winit.
//! All AppKit and WebKit objects stay on the main thread.
use anyhow::{Context as _, ensure};
use block2::{DynBlock, RcBlock};
use eframe::egui;
use objc2::{
    AnyThread, DefinedClass, MainThreadOnly, available, define_class, msg_send,
    rc::Retained,
    runtime::{AnyObject, ProtocolObject},
};
use objc2_app_kit::{
    NSBitmapImageFileType, NSBitmapImageRep, NSEvent, NSEventMask, NSEventModifierFlags, NSImage,
    NSView,
};
use objc2_foundation::{
    MainThreadMarker, NSDictionary, NSError, NSKeyValueObservingOptions, NSObject,
    NSObjectNSKeyValueObserverRegistration, NSObjectProtocol, NSPoint, NSRect, NSSize, NSString,
    NSURL, NSURLRequest, NSUUID, ns_string,
};
use objc2_web_kit::{
    WKNavigation, WKNavigationAction, WKNavigationActionPolicy, WKNavigationDelegate, WKWebView,
    WKWebViewConfiguration, WKWebsiteDataStore,
};
use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
    ffi::c_void,
    path::Path,
    ptr::{self, NonNull},
    rc::Rc,
};

use super::{Event, browser_shortcut, web_url};

struct State {
    ctx: egui::Context,
    events: RefCell<VecDeque<Event>>,
    committed: Cell<bool>,
}

impl State {
    fn send(&self, event: Event) {
        self.events.borrow_mut().push_back(event);
        self.ctx.request_repaint();
    }

    fn failure(&self, error: &NSError) {
        // NSURLErrorCancelled is normal when another request supersedes a load.
        if error.code() != -999 {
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
        fn committed(&self, _view: &WKWebView, _navigation: Option<&WKNavigation>) {
            self.ivars().committed.set(true);
            self.ivars().ctx.request_repaint();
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
);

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
    view.window()
        .filter(|window| window.isKeyWindow())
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
        if let Some(state) = weak.upgrade()
            && !view.isHidden()
            && focused(&view)
            && let Some(key) = shortcut(event)
        {
            if !event.isARepeat() {
                state.send(Event::Shortcut(key));
            }
            return ptr::null_mut();
        }
        ptr.as_ptr()
    });
    unsafe { NSEvent::addLocalMonitorForEventsMatchingMask_handler(NSEventMask::KeyDown, &handler) }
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
    monitor: Option<Retained<AnyObject>>,
}

impl WebView {
    pub(in crate::ui) fn new(
        parent: isize,
        profile: &Path,
        ctx: egui::Context,
        session_only: bool,
    ) -> anyhow::Result<Self> {
        let mtm = MainThreadMarker::new().context("WebKit requires the main thread")?;
        // winit supplies its live NSView through raw-window-handle. Keep a
        // reference for the lifetime of the tab, including while it is hidden.
        let parent = unsafe { Retained::retain(parent as *mut NSView) }
            .context("Missing browser parent view")?;
        let store = cookie_jar(profile, mtm, session_only)?;
        let state = Rc::new(State {
            ctx,
            events: RefCell::default(),
            committed: Cell::new(false),
        });
        let this = Delegate::alloc(mtm).set_ivars(state.clone());
        let delegate: Retained<Delegate> = unsafe { msg_send![super(this), init] };
        let view = unsafe {
            let config = WKWebViewConfiguration::new(mtm);
            config.setWebsiteDataStore(&store);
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
        if focused(&self.view)
            && let Some(window) = self.parent.window()
        {
            window.makeFirstResponder(Some(&self.parent));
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

    pub(in crate::ui) fn execute(&self, id: u64, script: &str) {
        let weak = Rc::downgrade(self.delegate.ivars());
        let completed = RcBlock::new(move |value: *mut AnyObject, error: *mut NSError| {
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
        });
        // WebView2 returns encoded JSON. WebKit normally returns a bridged
        // Objective-C object, so serialize the expression in the page first.
        let js = NSString::from_str(&format!("JSON.stringify((\n{script}\n))"));
        unsafe {
            self.view
                .evaluateJavaScript_completionHandler(&js, Some(&completed))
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
