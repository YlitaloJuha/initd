//! The Edit menu and the way from a login field to the list of macOS. No menu
//! ever opens here: both ways to show one are replaced before anything else,
//! and only note what would have been there. The list itself needs your hands.
use super::super::{Agent, deliver_control_tab, holds_keyboard, menu};
use super::*;
use objc2::{
    DefinedClass, MainThreadOnly,
    runtime::{AnyClass, Bool, Imp, Sel},
    sel,
};
use objc2_app_kit::{NSApplication, NSEvent, NSMenu, NSMenuItem};
use objc2_app_kit::{NSMenuDidBeginTrackingNotification, NSMenuDidEndTrackingNotification};
use objc2_foundation::{NSNotificationCenter, NSURL, NSURLRequest};
use objc2_web_kit::{WKWebView, WKWebViewConfiguration};
use std::{
    cell::{Cell, RefCell},
    path::Path,
};

const PAGE: &str = r#"<!doctype html><title>made up</title>
<input id=user autocomplete=username><input id=pass type=password><input id=mail name=email>
<input id=note><textarea id=text></textarea><input id=fixed autocomplete=username readonly>
<iframe id=same></iframe><script>same.contentDocument.write("<input type=password>")</script>
<iframe id=other src="data:text/html,<input id=pass type=password><script>addEventListener('focus',()=>pass.focus())</script>"></iframe>"#;

/// It wants the keyboard as soon as it is there.
pub(super) const GREEDY: &str = "<!doctype html><input id=z autofocus><script>z.focus()</script>";

thread_local! {
    /// What each menu held that would have opened, and what had the keyboard.
    static SHOWN: RefCell<Vec<(Vec<String>, bool)>> = const { RefCell::new(Vec::new()) };
    static CHOOSE: Cell<bool> = const { Cell::new(false) };
}

fn items(menu: &NSMenu) -> Vec<String> {
    let mut all = vec![];
    for item in &menu.itemArray() {
        all.push(item.title().to_string());
        if let Some(more) = item.submenu() {
            all.extend(items(&more));
        }
    }
    all
}

fn note(menu: &NSMenu, view: Option<&NSView>) {
    let page = view
        .and_then(NSView::window)
        .and_then(|w| w.firstResponder());
    let page = page.is_some_and(|r| r.downcast_ref::<WKWebView>().is_some());
    SHOWN.with_borrow_mut(|shown| shown.push((items(menu), page)));
}

extern "C-unwind" fn below(
    menu: &NSMenu,
    _: Sel,
    _: *const NSMenuItem,
    _: NSPoint,
    view: Option<&NSView>,
) -> Bool {
    note(menu, view);
    Bool::new(CHOOSE.get())
}

extern "C-unwind" fn beside(
    _: &AnyClass,
    _: Sel,
    menu: &NSMenu,
    _: *const NSEvent,
    view: Option<&NSView>,
) {
    note(menu, view);
}

extern "C-unwind" fn yes(_: &AnyObject, _: Sel) -> Bool {
    Bool::YES
}

/// The hidden window also has to count as the one with the keyboard.
/// SAFETY: the functions have the arguments of the methods they replace.
fn keep_menus_closed() -> Result<()> {
    let class = class!(NSMenu);
    unsafe {
        let one = class
            .instance_method(sel!(popUpMenuPositioningItem:atLocation:inView:))
            .context("No such method")?;
        one.set_implementation(std::mem::transmute::<*const (), Imp>(below as *const ()));
        let two = class
            .class_method(sel!(popUpContextMenu:withEvent:forView:))
            .context("No such method")?;
        let key = class!(NSWindow)
            .instance_method(sel!(isKeyWindow))
            .context("No such method")?;
        key.set_implementation(std::mem::transmute::<*const (), Imp>(yes as *const ()));
        two.set_implementation(std::mem::transmute::<*const (), Imp>(beside as *const ()));
    }
    Ok(())
}

fn load(view: &WKWebView, page: &str, html: &str) {
    let base = NSURL::URLWithString(&NSString::from_str(page));
    unsafe { view.loadHTMLString_baseURL(&NSString::from_str(html), base.as_deref()) };
}

fn command(key: &str, code: u16, window: isize) -> Result<Retained<NSEvent>> {
    const DOWN: usize = 10;
    const COMMAND: usize = 1 << 20;
    let key = NSString::from_str(key);
    // SAFETY: the types are those of the method, and it needs no context.
    let event: Option<Retained<NSEvent>> = unsafe {
        msg_send![class!(NSEvent), keyEventWithType: DOWN, location: NSPoint::ZERO,
            modifierFlags: COMMAND, timestamp: 0_f64, windowNumber: window,
            context: std::ptr::null::<AnyObject>(), characters: &*key,
            charactersIgnoringModifiers: &*key, isARepeat: false, keyCode: code]
    };
    event.context("No event")
}

pub(super) const LEFT_DOWN: usize = 1;
pub(super) const LEFT_UP: usize = 2;

/// A press on a point of the page.
pub(super) fn press(view: &WKWebView, kind: usize, x: f64, y: f64) -> Result<Retained<NSEvent>> {
    let window = view.window().context("No window")?;
    let height = view.bounds().size.height;
    let y = if view.isFlipped() { y } else { height - y };
    let at = view.convertPoint_toView(NSPoint::new(x, y), None);
    // SAFETY: the types are those of the method, and it needs no context.
    let event: Option<Retained<NSEvent>> = unsafe {
        msg_send![class!(NSEvent), mouseEventWithType: kind, location: at,
            modifierFlags: 0_usize, timestamp: 0_f64, windowNumber: window.windowNumber(),
            context: std::ptr::null::<AnyObject>(), eventNumber: 1_isize, clickCount: 1_isize,
            pressure: 1_f32]
    };
    event.context("No event")
}

/// What a right click on a point of the page would show.
fn right_click(lab: &mut Lab, view: &WKWebView, x: f64, y: f64) -> Result<Vec<String>> {
    const RIGHT_DOWN: usize = 3;
    SHOWN.take();
    let event = press(view, RIGHT_DOWN, x, y)?;
    view.rightMouseDown(&event);
    let end = Instant::now() + Duration::from_secs(20);
    while Instant::now() < end {
        if let Some((items, _)) = SHOWN.take().pop() {
            return Ok(items);
        }
        lab.rest(Duration::from_millis(20));
    }
    anyhow::bail!("No menu")
}

impl Lab {
    /// Waits for what the page reports, however busy the Mac is.
    fn until(&mut self, what: &str, done: impl Fn(&Self) -> bool) -> Result<()> {
        let end = Instant::now() + Duration::from_secs(20);
        while !done(self) {
            ensure!(Instant::now() < end, "{what}");
            self.rest(Duration::from_millis(20));
        }
        Ok(())
    }
    /// Selects a field and waits until a login is offered there, or no more.
    fn select(&mut self, field: &str, offered: bool) -> Result<()> {
        self.page(&format!("{field}.focus()"))?;
        self.until(field, |lab| lab.offered() == offered)
    }
    fn offered(&self) -> bool {
        self.view.delegate.ivars().login.borrow().is_some()
    }
    fn choosing(&self) -> bool {
        self.view.delegate.ivars().choosing.get()
    }
    /// Presses the key button. The keyboard was elsewhere in initd by then.
    fn choose(&mut self, chosen: bool) -> Vec<(Vec<String>, bool)> {
        CHOOSE.set(chosen);
        SHOWN.take();
        self.view.focus_parent();
        self.rest(Duration::from_millis(150));
        self.view.choose_login([10, 10, 40, 40]);
        // The chat may still have the focus of initd in the next frame.
        self.view.stay_away();
        // Not while the click is still being handled.
        assert!(SHOWN.with_borrow(Vec::is_empty));
        let _ = self.until("a menu", |lab| {
            !lab.choosing() || SHOWN.with_borrow(|shown| !shown.is_empty())
        });
        self.rest(Duration::from_millis(100));
        SHOWN.take()
    }
}

pub(super) fn run(lab: &mut Lab, dir: &Path, view: WebView) -> Result<()> {
    keep_menus_closed()?;
    let mtm = MainThreadMarker::new().context("Not the main thread")?;
    let app = NSApplication::sharedApplication(mtm);
    let bar = NSMenu::new(mtm);
    let first = NSMenuItem::new(mtm);
    first.setSubmenu(Some(&NSMenu::new(mtm)));
    bar.addItem(&first);
    app.setMainMenu(Some(&bar));
    app.finishLaunching();
    menu::add_edit_menu();
    let end = Instant::now() + Duration::from_secs(20);
    while !menu::offers_logins() && Instant::now() < end {
        lab.rest(Duration::from_millis(100));
    }
    ensure!(app.mainMenu().as_deref() == Some(&*bar), "another menu bar");
    let edit = bar
        .itemAtIndex(1)
        .and_then(|i| i.submenu())
        .context("Edit")?;
    let titles = items(&edit);
    ensure!(
        titles[..4] == ["Cut", "Copy", "Paste", "Select All"],
        "{titles:?}"
    );
    if !menu::offers_logins() {
        ensure!(!objc2::available!(macos = 26.0), "no AutoFill: {titles:?}");
        println!("this macOS has no AutoFill menu");
        return Ok(());
    }
    // The menu leaves the shortcuts to initd until a page has the keyboard.
    let keys = || -> Vec<_> {
        let items = edit.itemArray();
        items
            .iter()
            .take(4)
            .map(|i| i.keyEquivalent().to_string())
            .collect()
    };
    menu::shortcuts(true);
    ensure!(keys() == ["x", "c", "v", "a"], "{:?}", keys());
    menu::shortcuts(false);
    for (key, code) in [("x", 7_u16), ("c", 8), ("v", 9), ("a", 0)] {
        let event = command(key, code, 0)?;
        ensure!(!bar.performKeyEquivalent(&event), "the menu took {key}");
    }

    let _older = std::mem::replace(&mut lab.view, view);
    let page = "https://login.shop.example/sign-in";
    load(&lab.view.view, page, PAGE);
    lab.loaded()?;
    ensure!(!lab.offered(), "before a field is selected");
    for (field, offered) in [
        ("user", true),
        ("note", false),
        ("pass", true),
        ("text", false),
        ("mail", true),
        ("fixed", false),
        ("user", true),
        (
            "document.body.appendChild(document.createElement('input'))",
            false,
        ),
        ("same.contentDocument.querySelector('input')", true),
        ("other", false),
    ] {
        lab.select(field, offered)?;
    }

    // Closing the menu ends it.
    lab.select("pass", true)?;
    let shown = lab.choose(false);
    ensure!(
        shown.len() == 1 && shown[0].1,
        "the page has no keyboard: {shown:?}"
    );
    ensure!(shown[0].0 == items(&edit), "another menu: {shown:?}");
    ensure!(!lab.choosing(), "a closed menu");
    // The user turns to something else in initd.
    ensure!(lab.choose(true).len() == 1 && lab.choosing(), "chosen");
    lab.view.focus_parent();
    ensure!(!lab.choosing() && lab.offered(), "elsewhere in initd");
    // The login arrives the way the system enters text.
    ensure!(lab.choose(true).len() == 1 && lab.choosing(), "chosen");
    let shop = Site::of(page).unwrap();
    shared::let_in_again(&shop, true);
    lab.enter("", "made-up-word")?;
    lab.until("a filled password", |lab| !lab.choosing())?;
    ensure!(lab.said.last() == Some(&true), "a fill was not noticed");
    ensure!(
        shared::may_touch(Some(&shop), Page::Clean) == Err(Refusal::Locked),
        "a fill left the site open"
    );

    // A key in the page ends it too. The menu has the shortcuts for that key
    // only. Select All leaves the clipboard alone.
    deliver_control_tab();
    let window = lab.view.parent.window().context("No window")?;
    let select_all = command("a", 0, window.windowNumber())?;
    lab.view.view.setHidden(false);
    ensure!(lab.choose(true).len() == 1 && lab.choosing(), "chosen");
    app.sendEvent(&select_all);
    ensure!(!lab.choosing(), "a key in the page");
    ensure!(keys() == ["x", "c", "v", "a"], "in the page: {:?}", keys());
    lab.view.focus_parent();
    app.sendEvent(&select_all);
    ensure!(keys() == ["", "", "", ""], "elsewhere: {:?}", keys());

    // A right click or the menu bar: the menus say that they open and close.
    let menu = |name| {
        let center = NSNotificationCenter::defaultCenter();
        unsafe { center.postNotificationName_object(name, Some(&edit)) };
    };
    let (opens, closes) = unsafe {
        (
            NSMenuDidBeginTrackingNotification,
            NSMenuDidEndTrackingNotification,
        )
    };
    menu(opens);
    ensure!(!lab.choosing(), "a menu while the page has no keyboard");
    menu(closes);
    hand(&lab.view);
    menu(opens);
    menu(closes);
    ensure!(lab.choosing(), "a menu on a login field");
    lab.view.focus_parent();
    hand(&lab.view);
    lab.select("note", false)?;
    menu(opens);
    ensure!(!lab.choosing(), "a menu on another field");
    // The page tells only afterwards that the click selected a field.
    lab.select("pass", true)?;
    ensure!(lab.choosing(), "a field that the right click selected");
    menu(closes);
    lab.view.focus_parent();
    hand(&lab.view);
    lab.select("note", false)?;
    lab.select("pass", true)?;
    ensure!(!lab.choosing(), "after the menu");

    // The field goes away, also with its frame.
    lab.select("same.contentDocument.querySelector('input')", true)?;
    lab.page("same.remove()")?;
    lab.until("a frame that is gone", |lab| !lab.offered())?;
    lab.select("pass", true)?;
    lab.page("pass.remove()")?;
    lab.until("a field that is gone", |lab| !lab.offered())?;
    ensure!(
        lab.choose(true).is_empty() && !lab.choosing(),
        "without a field"
    );

    // Another page comes while the user chooses.
    lab.select("user", true)?;
    ensure!(lab.choose(true).len() == 1 && lab.choosing(), "chosen");
    load(&lab.view.view, page, PAGE);
    lab.loaded()?;
    ensure!(!lab.choosing() && !lab.offered(), "another page");
    ensure!(!focused_in(lab), "the new page has the keyboard");

    // One that crashed never said that its field is gone.
    let login = &lab.view.delegate.ivars().login;
    login.replace(Some("a page that crashed".into()));
    load(&lab.view.view, page, PAGE);
    lab.loaded()?;
    ensure!(!lab.offered(), "the field of a page that crashed");

    // An agent acts while the user types, and the page wants the keyboard.
    let chat = eframe::egui::Id::new("chat field");
    let ctx = lab.view.delegate.ivars().ctx.clone();
    // A window that is not on show passes no press on, so its part is played here.
    let click = |lab: &mut Lab| -> Result<()> {
        let event = press(&lab.view.view, LEFT_DOWN, 300., 300.)?;
        app.sendEvent(&event);
        hand(&lab.view);
        lab.rest(Duration::from_millis(50));
        ensure!(focused_in(lab), "a click gives the page no keyboard");
        Ok(())
    };
    for again in [false, true] {
        load(&lab.view.view, page, PAGE);
        lab.loaded()?;
        lab.view.view.setHidden(false);
        click(lab)?;
        lab.page("pass.focus()")?;
        ctx.memory_mut(|m| m.request_focus(chat));
        lab.view.before_agent();
        ensure!(!focused_in(lab), "the page keeps the keyboard");
        ensure!(
            ctx.memory(|m| m.focused()).is_none(),
            "the password goes on in the chat field"
        );
        lab.page("note.focus()")?;
        lab.rest(Duration::from_millis(250));
        ensure!(!focused_in(lab), "the page took the keyboard back");
        ensure!(
            window
                .firstResponder()
                .is_some_and(|r| *r == **lab.view.parent),
            "initd lost the keyboard"
        );
        if again {
            // The user returns to the page before the next one is there.
            click(lab)?;
        }
        load(&lab.view.view, page, GREEDY);
        lab.loaded()?;
        ensure!(
            !focused_in(lab),
            "the page that an agent opened has the keyboard"
        );
    }
    // The user types in the other pane, and the agent works in this one.
    let other = WebView::new(
        &raw const *lab.view.parent as isize,
        dir,
        Default::default(),
        true,
    )?;
    hand(&other);
    ensure!(holds_keyboard(&other.view), "the other pane");
    load(&lab.view.view, page, PAGE);
    lab.loaded()?;
    lab.view.before_agent();
    lab.page("note.focus()")?;
    lab.rest(Duration::from_millis(250));
    ensure!(
        holds_keyboard(&other.view),
        "the other pane lost the keyboard"
    );
    drop(other);
    // Only the first page after an agent acted counts as its own.
    load(&lab.view.view, page, PAGE);
    lab.loaded()?;
    click(lab)?;
    load(&lab.view.view, page, GREEDY);
    lab.loaded()?;
    ensure!(focused_in(lab), "the user's page lost the keyboard");

    // The ways back into the page without a mouse.
    type Go = fn(&WebView);
    let ways: [(&str, Go); 3] = [
        ("Tab in initd", |view| view.enter()),
        ("VoiceOver", |view| unsafe {
            msg_send![&view.view, setAccessibilityFocused: true]
        }),
        ("the next view", |view| {
            let window = view.view.window().unwrap();
            unsafe { view.parent.setNextKeyView(Some(&view.view)) };
            window.selectKeyViewFollowingView(&view.parent);
        }),
    ];
    for (way, go) in ways {
        lab.view.before_agent();
        lab.page("z.focus()")?;
        ensure!(!focused_in(lab), "{way}: too early");
        ctx.memory_mut(|m| m.request_focus(chat));
        go(&lab.view);
        ensure!(focused_in(lab), "{way}: the page has no keyboard");
        // The page may be hidden before the user has typed the last character.
        lab.view.bounds(None);
        ensure!(!focused_in(lab), "{way}: a hidden page has the keyboard");
        ensure!(
            ctx.memory(|m| m.focused()).is_none(),
            "{way}: the rest goes on in the chat field"
        );
        lab.view.view.setHidden(false);
    }

    lab.view.enter();
    // The same page without https, or on this machine.
    for address in ["http://login.shop.example/", "https://localhost:8443/"] {
        load(&lab.view.view, address, PAGE);
        lab.loaded()?;
        lab.page("pass.focus()")?;
        lab.rest(Duration::from_millis(500));
        ensure!(!lab.offered(), "{address}");
    }

    // A site that asks for the name first, with the password on the next page.
    let first = "<!doctype html><input id=one autocomplete=username><input id=two name=email>";
    load(&lab.view.view, page, first);
    lab.loaded()?;
    lab.select("one", true)?;
    lab.select("two", false)?;

    // An address from the user, and one from an agent.
    lab.view.before_agent();
    lab.view.user_opens();
    lab.page("one.focus()")?;
    ensure!(!focused_in(lab), "the old page has the keyboard");
    lab.open("greedy")?;
    ensure!(focused_in(lab), "the user's address has no keyboard");
    lab.view.before_agent();
    lab.open("greedy")?;
    ensure!(!focused_in(lab), "an agent's address has the keyboard");
    lab.view.user_opens();
    lab.view.before_agent();
    lab.open("greedy")?;
    ensure!(!focused_in(lab), "an agent went on from the user's address");
    lab.view.user_opens();
    let slow = format!("http://127.0.0.1:{}/slow", lab.port);
    lab.view.navigate(&slow);
    lab.page("location = '/greedy'")?;
    lab.loaded()?;
    // WebKit decides which of the two wins.
    let won = lab.opened.ends_with("/slow");
    ensure!(focused_in(lab) == won, "{} came first", lab.opened);

    // A login that the user is choosing was meant for the page before.
    lab.open("second")?;
    lab.view.user_opens();
    lab.view.navigate(&slow);
    click(lab)?;
    lab.view.delegate.ivars().choosing(true);
    lab.loaded()?;
    ensure!(!focused_in(lab), "a login could go to the next page");
    ensure!(!lab.choosing(), "a login for the page before");

    // Some time after an agent's action, a page is the user's again.
    let agent = |lab: &Lab| lab.view.delegate.ivars().agent.get();
    let old = Instant::now().checked_sub(Duration::from_secs(11));
    let old = Agent::Acted(old.context("The Mac has just started")?);
    lab.view.before_agent();
    lab.page("z.value = ''")?;
    ensure!(matches!(agent(lab), Agent::Acted(_)), "{:?}", agent(lab));
    for (then, keeps) in [(agent(lab), false), (old, true)] {
        lab.view.delegate.ivars().agent.set(then);
        click(lab)?;
        load(&lab.view.view, page, GREEDY);
        lab.loaded()?;
        ensure!(focused_in(lab) == keeps, "{then:?}");
    }
    // But not while the page that its action opens is still on its way.
    lab.open("greedy")?;
    lab.view.before_agent();
    lab.page("location = '/slow'")?;
    lab.wait("a start", Duration::from_secs(20), |e| {
        matches!(e, Event::Loading(true)).then_some(())
    })?;
    lab.page("1")?;
    ensure!(agent(lab) == Agent::Acts, "{:?}", agent(lab));
    click(lab)?;
    lab.loaded()?;
    ensure!(!focused_in(lab), "a slow page has the keyboard");
    ensure!(agent(lab) == Agent::Idle, "{:?}", agent(lab));

    // initd leaves the menu of a right click as WebKit made it. macOS puts
    // AutoFill in at the end, as it opens.
    let config = unsafe { WKWebViewConfiguration::new(mtm) };
    let frame = lab.view.view.frame();
    let plain =
        unsafe { WKWebView::initWithFrame_configuration(WKWebView::alloc(mtm), frame, &config) };
    lab.view.parent.addSubview(&plain);
    load(&plain, page, PAGE);
    load(&lab.view.view, page, PAGE);
    lab.loaded()?;
    lab.until("the other web view", |_| !unsafe { plain.isLoading() })?;
    lab.rest(Duration::from_millis(500));
    let ours = lab.view.view.clone();
    ours.setHidden(false);
    for x in [30., 200.] {
        let one = right_click(lab, &ours, x, 18.)?;
        let two = right_click(lab, &plain, x, 18.)?;
        ensure!(
            one == two && one.contains(&"Paste".to_owned()),
            "{one:?} {two:?}"
        );
    }
    // Tab leads out of the page as well, and the page does not take it back.
    lab.view.enter();
    lab.page("pass.focus()")?;
    ensure!(focused_in(lab), "the page has no keyboard");
    unsafe { ours.setNextKeyView(Some(&plain)) };
    window.selectKeyViewFollowingView(&ours);
    ensure!(holds_keyboard(&plain), "Tab stays in the page");
    lab.page("note.focus()")?;
    lab.rest(Duration::from_millis(250));
    ensure!(!focused_in(lab), "the page took the keyboard back");
    plain.removeFromSuperview();

    // After Back the field still has the keyboard, and the key button returns.
    // WebKit keeps the page, so it asks nobody for it. If it ever did, this
    // server has no answer, and nothing leaves this Mac.
    ads::through(&lab.view, lab.port)?;
    let visit = |lab: &mut Lab, address: &str| {
        let url = NSURL::URLWithString(&NSString::from_str(address)).context("address")?;
        let html = NSString::from_str(PAGE);
        let request = NSURLRequest::requestWithURL(&url);
        unsafe { ours.loadSimulatedRequest_responseHTMLString(&request, &html) };
        lab.loaded()
    };
    visit(lab, page)?;
    lab.select("pass", true)?;
    visit(lab, "https://login.shop.example/next")?;
    ensure!(!lab.offered(), "the field of the page before");
    lab.view.back();
    lab.loaded()?;
    ensure!(lab.opened == page, "Back opened {}", lab.opened);
    lab.until("the field after Back", Lab::offered)?;
    Ok(())
}

/// The user presses something else in the window.
pub(super) fn press_beside(view: &WebView) -> Result<()> {
    let right = view.view.bounds().size.width + 5.;
    let event = press(&view.view, LEFT_DOWN, right, 5.)?;
    heard(&view.view, view.delegate.ivars(), &event);
    Ok(())
}

/// The keyboard goes to the page, as after a click of the user in it.
pub(super) fn hand(view: &WebView) {
    view.delegate.ivars().held.set(false);
    let window = view.view.window().unwrap();
    window.makeFirstResponder(Some(&view.view));
}

fn focused_in(lab: &Lab) -> bool {
    holds_keyboard(&lab.view.view)
}
