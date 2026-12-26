//! A page behind another tab, and the first thing that the user does in one
//! that an agent uses.
use super::*;
use crate::ui::webview::Said;
use objc2::rc::{Weak, autoreleasepool};
use std::{path::Path, rc::Rc};

pub(super) fn run(lab: &mut Lab, dir: &Path, ctx: &eframe::egui::Context) -> Result<()> {
    let parent = &*lab.view.parent as *const NSView as isize;
    let extra = WebView::new(parent, dir, ctx.clone(), true)?;
    let front = std::mem::replace(&mut lab.view, extra);
    let process = Arc::new(());
    let agent = Agent {
        session: "tabs".into(),
        provider: Provider::Claude,
        rights: Rights::of(Provider::Claude, "bypassPermissions"),
        local: false,
    };
    let address = format!("http://127.0.0.1:{}/show/link", lab.port);
    lab.view.bounds(None);
    lab.view.before_agent();
    lab.view.open_for(agent, Arc::downgrade(&process), &address);
    lab.loaded()?;
    ensure!(lab.view.view.isHidden(), "it came to the front");
    // The tab in front is in the same place. A press there is not for this one.
    lab.view.tell_use();
    let press = fill::press(&lab.view.view, fill::LEFT_DOWN, 50., 50.)?;
    heard(&lab.view.view, lab.view.delegate.ivars(), &press);
    ensure!(
        lab.view.delegate.ivars().held.get() && !lab.view.delegate.ivars().used.get(),
        "a press on the tab in front counts here"
    );
    ensure!(
        lab.page("return innerWidth + ' ' + innerHeight")? == "\"1024 768\"",
        "a page without any room"
    );
    let read = lab.action(&json!({"action":"inspect"}))?;
    ensure!(read["url"].as_str() == Some(&address), "{read}");
    ensure!(!lab.check(Duration::from_secs(5))?.password, "the check");
    lab.serial += 1;
    let id = lab.serial;
    lab.view.screenshot(id);
    let png = lab
        .wait(
            "a picture from behind",
            Duration::from_secs(20),
            |e| match e {
                Event::Screenshot(n, png) if *n == id => Some(png.clone()),
                _ => None,
            },
        )?
        .map_err(anyhow::Error::msg)?;
    ensure!(png.len() > 1000, "an empty picture");
    keyboard(lab)?;
    passwords(lab)?;
    lab.view = front;
    closed(lab, dir, ctx).context("a closed tab")?;

    lab.open("second")?;
    let used = |lab: &mut Lab| {
        let used = lab.wait("", Duration::from_millis(200), |e| {
            matches!(e, Event::Used).then_some(())
        });
        used.is_ok()
    };
    lab.press_mouse()?;
    ensure!(!used(lab), "nobody waits for this");
    lab.view.tell_use();
    lab.view.before_agent();
    ensure!(!used(lab), "the agent is not the user");
    lab.press_mouse()?;
    lab.press_mouse()?;
    ensure!(used(lab), "a click of the user");
    ensure!(!used(lab), "it is said once");
    Ok(())
}

/// Nothing of a tab stays, whatever it was doing when it closed.
fn closed(lab: &mut Lab, dir: &Path, ctx: &eframe::egui::Context) -> Result<()> {
    let parent = lab.view.parent.clone();
    let beside = parent.subviews().len();
    let slow = format!("http://127.0.0.1:{}/slow", lab.port);
    // Nobody has signed in under this name yet.
    let private = format!("http://localhost:{}/private?no", lab.port);
    let mut gone = vec![];
    for case in [
        "at rest",
        "a question",
        "a slow page",
        "a sign-in",
        "an action",
    ] {
        // AppKit keeps what it has handed out until the pool ends.
        let left = autoreleasepool(|_| -> Result<_> {
            let extra = WebView::new(&*parent as *const NSView as isize, dir, ctx.clone(), true)?;
            let front = std::mem::replace(&mut lab.view, extra);
            lab.open("ask/none")?;
            lab.view.bounds(Some([0, 0, 400, 300]));
            lab.view.cursor(Some(crate::ui::webview::Pointer {
                at: [0.5, 0.5],
                ink: [200, 80, 40],
                name: "Claude",
                ring: None,
            }));
            lab.view.tell_use();
            match case {
                "a question" => lab.view.execute_as_page(0, "confirm('open')"),
                "a slow page" => lab.view.navigate(&slow),
                "a sign-in" => lab.view.navigate(&private),
                "an action" => {
                    lab.view.check(8);
                    lab.view.screenshot(9);
                }
                _ => {}
            }
            if ["a question", "a sign-in"].contains(&case) {
                lab.wait(case, Duration::from_secs(20), |e| {
                    matches!(e, Event::Dialog(_)).then_some(())
                })?;
            }
            let view = Weak::from_retained(&lab.view.view);
            let state = Rc::downgrade(lab.view.delegate.ivars());
            lab.view = front;
            Ok((case, view, state))
        })?;
        gone.push(left);
    }
    ensure!(parent.subviews().len() == beside, "a view stays on show");
    let there = |gone: &[(&'static str, Weak<_>, std::rc::Weak<_>)]| {
        let mut stay = gone.iter().filter(|(_, view, state)| {
            autoreleasepool(|_| view.load().is_some()) || state.upgrade().is_some()
        });
        stay.next().map(|(case, ..)| *case)
    };
    let end = Instant::now() + Duration::from_secs(20);
    while there(&gone).is_some() && Instant::now() < end {
        autoreleasepool(|_| lab.rest(Duration::from_millis(100)));
    }
    ensure!(there(&gone).is_none(), "{:?} is still there", there(&gone));
    Ok(())
}

/// The user is in the chat. Neither a tab that an agent brings to the front
/// nor a page whose question is answered takes the keyboard from there.
fn keyboard(lab: &mut Lab) -> Result<()> {
    let parent = lab.view.parent.clone();
    // SAFETY: the window and its content view are alive on the main thread.
    let chat = |lab: &Lab| unsafe {
        let first: Option<Retained<AnyObject>> = msg_send![&lab.window, firstResponder];
        first.is_some_and(|first| ptr::addr_eq(&*first, &*parent))
    };
    // SAFETY: as above. The parent takes the keyboard like the chat does.
    let to_chat = |lab: &Lab| unsafe {
        let _: bool = msg_send![&lab.window, makeFirstResponder: &*parent];
    };
    to_chat(lab);
    // Its script selects a field again and again.
    let address = format!("http://127.0.0.1:{}/grabs", lab.port);
    lab.view.navigate(&address);
    lab.loaded()?;
    lab.view.view.setHidden(false);
    lab.rest(Duration::from_millis(300));
    ensure!(
        lab.page("return document.activeElement.id")? == "\"a\"",
        "the page did not ask for the keyboard"
    );
    ensure!(!lab.key()? && chat(lab), "a tab came with the keyboard");

    // The user was in the page, and answers in the bar above it.
    lab.press_mouse()?;
    fill::hand(&lab.view);
    ensure!(!chat(lab), "the user is not in the page");
    let ask = "(setTimeout(() => window.said = confirm('Go on?')), 0)";
    lab.view.execute_as_page(0, ask);
    let dialog = lab.wait("a question", Duration::from_secs(20), |e| match e {
        Event::Dialog(dialog) => Some(dialog.clone()),
        _ => None,
    })?;
    fill::press_beside(&lab.view)?;
    to_chat(lab);
    lab.view.answer(dialog.id, Said::Yes);
    lab.rest(Duration::from_millis(300));
    ensure!(lab.page("return said")? == "true", "no answer");
    ensure!(!lab.key()? && chat(lab), "an answer took the keyboard");
    Ok(())
}

/// What closes a site in the user's own tab does so in one that an agent opened.
fn passwords(lab: &mut Lab) -> Result<()> {
    let process = Arc::new(());
    let agent = Agent {
        session: "tabs".into(),
        provider: Provider::Claude,
        rights: Rights::of(Provider::Claude, "bypassPermissions"),
        local: false,
    };
    let long = Duration::from_secs(20);
    for name in ["passord", "words", "carousel", "drawer", "pushed", "rooted"] {
        lab.open("second")?;
        lab.view.view.setHidden(true);
        let address = format!("http://127.0.0.1:{}/show/{name}", lab.port);
        lab.view.before_agent();
        lab.view
            .open_for(agent.clone(), Arc::downgrade(&process), &address);
        lab.loaded()?;
        ensure!(!lab.check(long)?.password, "{name}: nothing is typed yet");
        // The user takes the tab over, opens the field and types.
        lab.view.view.setHidden(false);
        lab.page("document.getElementById('t')?.click()")?;
        lab.rest(Duration::from_millis(200));
        lab.enter(show::FIELD, "made-up-word")?;
        lab.closed(name)?;
        ensure!(lab.check(long)?.password, "{name}: the check says nothing");
    }
    lab.open("second")
}
