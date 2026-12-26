//! A page behind another tab, and the first thing that the user does in one
//! that an agent uses.
use super::*;
use crate::ui::webview::Said;
use std::path::Path;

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
    lab.view = front;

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
