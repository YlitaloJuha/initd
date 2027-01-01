//! What a tab does with its web view, which the other tests do not have. The
//! check of the hidden web view runs this.
use super::*;
use crate::browser_tools::Asked;
use anyhow::ensure;

const HERE: &str = "https://check-tab.test/";

/// Whether the page gets no keyboard, or whether the next press is told.
type Held = fn(&WebView) -> &std::cell::Cell<bool>;

/// `address` is one that the view may really open.
pub(in crate::ui) fn run(
    view: WebView,
    address: &str,
    held: Held,
    watched: Held,
    turn: fn(),
    parent: isize,
    dir: &std::path::Path,
) -> anyhow::Result<()> {
    opens_from(address, held, parent, dir)?;
    knows(address, watched, turn, parent, dir)?;
    loads_again(address, turn, parent, dir)?;
    let mut tab = Browser::new(String::new());
    tab.ready = true;
    keyboard(&mut tab, view, held)?;
    leads(&mut tab, address)
}

/// An address where no server is. WebKit blocks some ports, such as 1, and does
/// not even try them.
pub(in crate::ui) fn nobody() -> std::io::Result<String> {
    let taken = std::net::TcpListener::bind("127.0.0.1:0")?;
    Ok(taken.local_addr()?.to_string())
}

/// A tab may be made for the address that the user opens.
fn opens_from(
    address: &str,
    held: Held,
    parent: isize,
    dir: &std::path::Path,
) -> anyhow::Result<()> {
    let ctx = Context::default();
    let mut desk = crate::store::Desk {
        // Others would leave cookies on this Mac.
        session_cookies: true,
        ..Default::default()
    };
    desk.blocking.on = false;
    let link = egui::Id::new("link");
    ctx.memory_mut(|m| m.request_focus(link));
    let mut tab = Browser::new(address.into());
    tab.make_view(parent, &ctx, &desk, dir);
    ensure!(tab.view.is_some(), "no view: {}", tab.error);
    ensure!(tab.from == Some(link), "the link leads away from its page");
    ensure!(tab.session_cookies, "the tab would save the names of sites");
    ensure!(
        !tab.view.as_ref().is_some_and(|view| held(view).get()),
        "the user opened it"
    );

    // An agent opened this one, and the user goes on with what has the focus.
    let mut tab = Browser::new(String::new());
    let agent = Agent {
        session: "opens".into(),
        provider: Provider::Claude,
        rights: Rights::of(Provider::Claude, "manual"),
        local: false,
    };
    let process = std::sync::Arc::new(());
    tab.first = Some((agent, std::sync::Arc::downgrade(&process), address.into()));
    tab.make_view(parent, &ctx, &desk, dir);
    ensure!(
        tab.view.as_ref().is_some_and(|view| held(view).get()),
        "an agent's page takes the keyboard"
    );
    ensure!(
        tab.from.is_none(),
        "the user's link belongs to an agent's page"
    );
    Ok(())
}

/// An agent uses the page that it opened, and no other one that came later.
fn knows(
    address: &str,
    watched: Held,
    turn: fn(),
    parent: isize,
    dir: &std::path::Path,
) -> anyhow::Result<()> {
    let ctx = Context::default();
    let mut desk = crate::store::Desk {
        session_cookies: true,
        ..Default::default()
    };
    desk.blocking.on = false;
    let mut tab = Browser::for_agent();
    let agent = Agent {
        session: "knows".into(),
        provider: Provider::Claude,
        rights: Rights::of(Provider::Claude, "bypassPermissions"),
        local: false,
    };
    let asks = Task::Click {
        selector: String::new(),
    };
    let refused = |tab: &mut Browser| -> bool {
        let (mut request, _asked) = Asked::new(asks.clone(), Provider::Claude, "manual");
        tab.stands(&mut request, &agent, true).is_some()
    };
    let there = |tab: &mut Browser, end: &str| -> anyhow::Result<()> {
        let late = Instant::now() + Duration::from_secs(20);
        while tab.loading || !tab.opened.ends_with(end) {
            ensure!(Instant::now() < late, "{end} did not open: {}", tab.opened);
            turn();
            let _ = tab.events(&ctx, false);
        }
        Ok(())
    };
    let go = |tab: &mut Browser, url: &str| {
        let action = Task::Navigate { url: url.into() };
        let (request, _asked) = Asked::new(action, Provider::Claude, "manual");
        tab.go(request, agent.clone());
    };
    let sent_on = address.replace("/second", "/redirect?/second?sent-on");
    for (url, end) in [(address, "/second"), (&sent_on, "/second?sent-on")] {
        for by_user in [false, true] {
            // It has another page before, which the user opened.
            if tab.view.is_some() {
                tab.navigate(Ok(format!("{address}?of-the-user")));
                there(&mut tab, "?of-the-user")?;
                ensure!(refused(&mut tab), "a page of the user");
            }
            go(&mut tab, url);
            tab.make_view(parent, &ctx, &desk, dir);
            // Also in the new tab, which had no view when the agent asked.
            let waits = tab.view.as_ref().is_some_and(|view| watched(view).get());
            ensure!(waits, "nothing would say that the user is there");
            if by_user {
                tab.event(&ctx, Event::Used, false);
                tab.let_go();
            }
            there(&mut tab, end)?;
            ensure!(refused(&mut tab) == by_user, "{url} {by_user}");
        }
    }
    // A swipe looks like this. No press comes with it.
    go(&mut tab, address);
    there(&mut tab, "/second")?;
    ensure!(!refused(&mut tab), "its own page");
    tab.let_go();
    if let Some(view) = &tab.view {
        view.back();
    }
    there(&mut tab, "?sent-on")?;
    ensure!(refused(&mut tab), "the user went back");

    // The tests of the panel take the order of these events for granted. A load
    // ends before its error, and one of a place in the page ends too.
    let ends = |tab: &mut Browser, what: &str, over: fn(&Browser) -> bool| -> anyhow::Result<()> {
        let late = Instant::now() + Duration::from_secs(20);
        let mut heard = vec![];
        while tab.loading || !over(tab) {
            ensure!(Instant::now() < late, "{what} did not end: {heard:?}");
            turn();
            while let Some(event) = tab.view.as_mut().and_then(WebView::poll) {
                heard.push(format!("{event:?}"));
                let _ = tab.event(&ctx, event, false);
            }
        }
        Ok(())
    };
    for typed in [nobody()?, "127.0.0.1:1".into()] {
        let before = tab.opened.clone();
        tab.address.clone_from(&typed);
        tab.navigate(Ok(format!("http://{typed}/")));
        ends(&mut tab, "an address", |tab| !tab.error.is_empty())?;
        ensure!(tab.address == typed, "it is gone: {}", tab.address);
        ensure!(tab.opened == before, "{typed} opened {}", tab.opened);
        if let Some(view) = &tab.view {
            view.reload();
        }
        ends(&mut tab, "a reload", |tab| tab.error.is_empty())?;
        ensure!(tab.address == tab.source, "it stays: {}", tab.address);
    }
    let place = format!("{}#place", tab.source);
    go(&mut tab, &place);
    ends(&mut tab, "a place", |tab| tab.knows[0] != Knows::Next)?;
    ensure!(tab.source == place && refused(&mut tab), "a place is known");

    // An agent may read while the user has the tab, and then they go on there.
    let waits = |tab: &Browser| tab.view.as_ref().is_some_and(|view| watched(view).take());
    waits(&tab);
    tab.learns(Provider::Claude);
    ensure!(!refused(&mut tab), "it has looked");
    ensure!(waits(&tab), "nothing would say that the user goes on");
    // An agent goes on in a page where the user has pressed something before.
    tab.takes(Provider::Claude, &asks, "");
    ensure!(waits(&tab), "nothing would say that the user takes over");
    Ok(())
}

/// The first address of a tab did not open, as with a server that starts later.
fn loads_again(
    address: &str,
    turn: fn(),
    parent: isize,
    dir: &std::path::Path,
) -> anyhow::Result<()> {
    let ctx = Context::default();
    let mut desk = crate::store::Desk {
        session_cookies: true,
        ..Default::default()
    };
    desk.blocking.on = false;
    let rests = |tab: &mut Browser, over: fn(&Browser) -> bool| -> anyhow::Result<()> {
        let late = Instant::now() + Duration::from_secs(20);
        while tab.loading || !over(tab) {
            ensure!(
                Instant::now() < late,
                "waiting for {}: loading={}, opened={:?}, error={:?}",
                tab.source,
                tab.loading,
                tab.opened,
                tab.error
            );
            turn();
            let _ = tab.events(&ctx, false);
        }
        Ok(())
    };
    let nobody = nobody()?;
    let mut tab = Browser::new(nobody.clone());
    tab.make_view(parent, &ctx, &desk, dir);
    rests(&mut tab, |tab| !tab.error.is_empty())?;
    tab.load_again();
    ensure!(tab.error.is_empty(), "Reload does nothing: {}", tab.error);
    rests(&mut tab, |tab| !tab.error.is_empty())?;
    ensure!(tab.address == nobody, "it is gone: {}", tab.address);
    // Catch Stop as soon as the button changes. WebKit can say it is loading
    // before its run loop has reported the start of the navigation.
    let stop = |tab: &mut Browser| -> anyhow::Result<()> {
        let late = Instant::now() + Duration::from_secs(20);
        let _ = tab.events(&ctx, false);
        while !tab.loading {
            ensure!(Instant::now() < late, "it does not load: {}", tab.error);
            turn();
            let _ = tab.events(&ctx, false);
        }
        tab.load_again();
        Ok(())
    };
    let slow = address.replace("/second", "/slow");
    tab.source.clone_from(&slow);
    tab.load_again();
    stop(&mut tab)?;
    rests(&mut tab, |_| true)?;
    ensure!(tab.opened.is_empty(), "Stop does nothing: {}", tab.opened);
    ensure!(tab.error.is_empty(), "Stop failed: {}", tab.error);
    // The server is there now.
    tab.source = address.into();
    tab.load_again();
    rests(&mut tab, |tab| !tab.opened.is_empty())?;
    ensure!(tab.opened == address, "it did not open: {}", tab.opened);
    ensure!(tab.address == address, "it names {}", tab.address);
    // From then on it loads the page anew, also at a place in it.
    tab.navigate(Ok(format!("{address}#place")));
    rests(&mut tab, |tab| tab.source.ends_with("#place"))?;
    tab.opened = "before".into();
    tab.load_again();
    rests(&mut tab, |tab| tab.opened != "before")?;
    ensure!(tab.opened == tab.source, "another page: {}", tab.opened);

    // With a page already open, Stop must leave it there. Stopping a second
    // request must not stop a replacement made in the same turn.
    let previous = tab.opened.clone();
    tab.navigate(Ok(slow.clone()));
    stop(&mut tab)?;
    rests(&mut tab, |_| true)?;
    ensure!(
        tab.opened == previous && tab.error.is_empty(),
        "{}",
        tab.error
    );
    tab.navigate(Ok(slow));
    stop(&mut tab)?;
    let next = format!("{address}?after-stop");
    tab.navigate(Ok(next.clone()));
    rests(&mut tab, |tab| tab.opened.ends_with("?after-stop"))?;
    ensure!(tab.opened == next && tab.address == next, "{}", tab.opened);
    Ok(())
}

/// The page that the user opened waits for the keyboard, until something else in
/// initd has the focus.
fn keyboard(tab: &mut Browser, view: WebView, held: Held) -> anyhow::Result<()> {
    let ctx = Context::default();
    ctx.memory_mut(|m| m.request_focus(egui::Id::new("link")));
    tab.view = Some(view);
    tab.opened_from(&ctx);
    let after = |tab: &mut Browser, focus: Option<&str>| {
        ctx.memory_mut(|m| match focus {
            Some(name) => m.request_focus(egui::Id::new(name)),
            None => m.stop_text_input(),
        });
        tab.finish(&ctx, true, true, false);
        tab.view.as_ref().is_some_and(|view| held(view).get())
    };
    ensure!(!after(tab, Some("link")), "a link opens a tab");
    ensure!(!after(tab, None), "nothing has the focus");
    // A link in a message, chosen with the keyboard, keeps the focus.
    tab.opens = true;
    ensure!(!after(tab, Some("link")), "a link opens an address");
    ensure!(!after(tab, Some("link")), "the page is still on its way");
    ensure!(after(tab, Some("chat")), "the user writes in the chat");
    ensure!(tab.from.is_none(), "the link counts only until then");
    // The user may go on typing in a field, also in one that a page asks in.
    let field = egui::Id::new("field");
    egui::text_edit::TextEditState::default().store(&ctx, field);
    tab.opens = true;
    ensure!(
        after(tab, Some("field")),
        "a page opens while the user types"
    );
    ensure!(tab.from.is_none(), "a field counts like a link");
    // Tab leads into the page itself.
    if let Some(view) = &tab.view {
        held(view).set(false);
    }
    let page = edit_id(tab.id).with("page");
    ctx.memory_mut(|m| m.request_focus(page));
    tab.finish(&ctx, true, true, false);
    ensure!(
        !tab.view.as_ref().is_some_and(|view| held(view).get()),
        "the page itself has the focus"
    );

    // The user has the page, and it goes out of sight or they press beside it.
    let area = Rect::from_min_size(egui::pos2(100., 100.), vec2(300., 300.));
    let mut turn = |visible: bool, press: Option<egui::Pos2>| {
        ctx.memory_mut(|m| m.stop_text_input());
        if let Some(view) = &tab.view {
            held(view).set(false);
        }
        let mut input = egui::RawInput::default();
        input
            .events
            .extend(press.map(|pos| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: Default::default(),
            }));
        ctx.begin_pass(input);
        tab.area = Some(area);
        tab.finish(&ctx, true, visible, false);
        let _ = ctx.end_pass();
        tab.view.as_ref().is_some_and(|view| held(view).get())
    };
    ensure!(!turn(true, None), "nothing has happened");
    ensure!(turn(false, None), "a page out of sight");
    ensure!(turn(true, Some(egui::pos2(20., 20.))), "a press beside it");
    Ok(())
}

fn scene<'a>(
    mode: &str,
    ask: &'a mut dyn FnMut(Provider, interaction::Request) -> bool,
) -> Scene<'a> {
    Scene {
        session: "leads",
        visible: true,
        panel: true,
        busy: [true; 2],
        modes: BOTH.map(|p| Rights::of(p, mode)),
        local: false,
        ask,
    }
}

/// An agent leads a page from its first action there until the user takes over.
fn leads(tab: &mut Browser, address: &str) -> anyhow::Result<()> {
    let ctx = Context::default();
    let stops = |tab: &Browser| {
        let lead = tab.view.as_ref().map(WebView::lead);
        lead.is_some_and(|lead| lead.stops(HERE, "https://elsewhere.test/"))
    };
    // The answer keeps the turn alive, and only a running one leads.
    let click = |tab: &mut Browser, mode| -> anyhow::Result<Asked> {
        tab.reset_page();
        (tab.source, tab.opened) = (HERE.into(), HERE.into());
        (tab.page, tab.loading) = (Page::Clean, false);
        tab.knows = [Knows::Page; 2];
        let selector = "#pay".to_owned();
        let (request, asked) = Asked::new(Task::Click { selector }, Provider::Claude, mode);
        tab.consider(
            request,
            &mut scene(mode, &mut |_, _| true),
            Some(Yes::default()),
        );
        let clean = Seen::read("0").ok_or_else(|| anyhow::anyhow!("no answer"))?;
        tab.event(&ctx, Event::Checked(tab.serial, Ok(clean)), false);
        ensure!(tab.running.is_some(), "the click did not run");
        Ok(asked)
    };
    ensure!(!stops(tab), "nobody leads yet");
    let _turn = click(tab, "manual")?;
    ensure!(stops(tab), "a click does not make the agent lead");
    tab.navigate(Ok(address.into()));
    ensure!(!stops(tab), "the user's own address does not end it");
    // So does an address of its own, which the site can send on.
    // Reload ends that as well, also after the hold and where nothing opened.
    for opened in ["", HERE] {
        let action = Task::Navigate {
            url: address.into(),
        };
        let (request, _turn) = Asked::new(action, Provider::Claude, "manual");
        let agent = scene("manual", &mut |_, _| true).agent(&request);
        tab.go(request, agent);
        ensure!(stops(tab), "an address does not make the agent lead");
        tab.let_go();
        ensure!(stops(tab), "the end of the hold already ends it");
        (tab.opened, tab.loading) = (opened.into(), false);
        tab.load_again();
        ensure!(!stops(tab), "Reload does not end it: {opened:?}");
    }

    let _turn = click(tab, "bypassPermissions")?;
    ensure!(!stops(tab), "a mode that opens everything");
    tab.tend(&ctx, &mut scene("manual", &mut |_, _| true));
    ensure!(stops(tab), "a stricter mode does not reach the page");
    Ok(())
}
