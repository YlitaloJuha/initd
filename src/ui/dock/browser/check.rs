//! What a tab does with its web view, which the other tests do not have. The
//! check of the hidden web view runs this.
use super::*;
use crate::browser_tools::Asked;
use anyhow::ensure;

const HERE: &str = "https://check-tab.test/";

/// `address` is one that the view may really open. `away` tells whether its page
/// gets no keyboard.
pub(in crate::ui) fn run(
    view: WebView,
    address: &str,
    away: fn(&WebView) -> bool,
) -> anyhow::Result<()> {
    let mut tab = Browser::new(String::new());
    tab.ready = true;
    keyboard(&mut tab, view, away)?;
    leads(&mut tab, address)
}

/// The page that the user opened waits for the keyboard, until something else in
/// initd has the focus.
fn keyboard(tab: &mut Browser, view: WebView, away: fn(&WebView) -> bool) -> anyhow::Result<()> {
    let ctx = Context::default();
    ctx.memory_mut(|m| m.request_focus(egui::Id::new("link")));
    tab.starts(&ctx, view);
    let after = |tab: &mut Browser, focus: Option<&str>| {
        ctx.memory_mut(|m| match focus {
            Some(name) => m.request_focus(egui::Id::new(name)),
            None => m.stop_text_input(),
        });
        tab.finish(&ctx, true, true, false);
        tab.view.as_ref().is_some_and(away)
    };
    ensure!(!after(tab, Some("link")), "a link opens a tab");
    ensure!(!after(tab, None), "nothing has the focus");
    // A link in a message, chosen with the keyboard, keeps the focus.
    tab.opens = true;
    ensure!(!after(tab, Some("link")), "a link opens an address");
    ensure!(!after(tab, Some("link")), "the page is still on its way");
    ensure!(after(tab, Some("chat")), "the user writes in the chat");
    ensure!(tab.from.is_none(), "the link counts only until then");
    Ok(())
}

fn scene<'a>(
    bridge: &'a Bridge,
    mode: &str,
    ask: &'a mut dyn FnMut(Provider, interaction::Request) -> bool,
) -> Scene<'a> {
    Scene {
        bridge,
        session: "leads",
        visible: true,
        wait: false,
        modes: BOTH.map(|p| Rights::of(p, mode)),
        local: false,
        ask,
    }
}

/// An agent leads a page from its first action there until the user takes over.
fn leads(tab: &mut Browser, address: &str) -> anyhow::Result<()> {
    let ctx = Context::default();
    let bridge = Bridge::new("leads", ctx.clone())?;
    let stops = |tab: &Browser| {
        let lead = tab.view.as_ref().map(WebView::lead);
        lead.is_some_and(|lead| lead.stops(HERE, "https://elsewhere.test/"))
    };
    // The answer keeps the turn alive, and only a running one leads.
    let click = |tab: &mut Browser, mode| -> anyhow::Result<Asked> {
        tab.reset_page();
        (tab.source, tab.opened) = (HERE.into(), HERE.into());
        (tab.page, tab.loading) = (Page::Clean, false);
        let selector = "#pay".to_owned();
        let (request, asked) = Asked::new(Task::Click { selector }, Provider::Claude, mode);
        tab.consider(
            request,
            &mut scene(&bridge, mode, &mut |_, _| true),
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

    let _turn = click(tab, "bypassPermissions")?;
    ensure!(!stops(tab), "a mode that opens everything");
    tab.tend(&ctx, &mut scene(&bridge, "manual", &mut |_, _| true));
    ensure!(stops(tab), "a stricter mode does not reach the page");
    Ok(())
}
