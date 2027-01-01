//! Updates that go on after the settings were closed.
use super::*;
use crate::model::Provider::{Claude, Codex};

const SIZE: [u32; 2] = [1240, 800];

fn info(version: &str) -> Installation {
    Installation {
        version: version.into(),
        exe: "/absent/cli".into(),
        signed_in: true,
        ..Default::default()
    }
}

// The updater of a CLI is done. The check that follows does not look for a real CLI here.
fn done(app: &mut App, ctx: &Context, p: Provider, result: Reply<String>) {
    app.setup.checking[p as usize] = true;
    app.tx.send(Message::Updated(p, result)).unwrap();
    app.messages(ctx);
}

// The updater ends, and then the check of the new version.
fn ends(app: &mut App, ctx: &Context, p: Provider, version: &str) {
    done(app, ctx, p, Ok(String::new()));
    app.tx
        .send(Message::Provider(p, Some(Ok(info(version)))))
        .unwrap();
    app.messages(ctx);
}

#[test]
fn an_update_shows_in_the_bottom_bar_until_the_new_version_is_checked() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    app.desk.session_mut().history.push(asked("You", "Hello"));
    let out = settled(&mut app, &ctx, SIZE, 0.);
    assert!(!shows(&out, "Updating"));
    app.setup.info[0] = info("2.1.0 (Claude Code)");
    app.setup.updating[0] = true;
    let out = settled(&mut app, &ctx, SIZE, 1.);
    let at = label_pos(&out, "Updating Claude…");
    assert!(at.y > SIZE[1] as f32 - 24., "{at:?}");
    // It opens the page that says more.
    click(&mut app, &ctx, SIZE, at);
    assert!(app.dialog == Dialog::Setup);
    app.dialog = Dialog::None;
    done(&mut app, &ctx, Claude, Ok(String::new()));
    assert!(app.notice.is_empty(), "not before the version is known");
    let out = settled(&mut app, &ctx, SIZE, 3.);
    label_pos(&out, "Checking the new Claude…");
    app.tx.send(Message::Provider(
        Claude,
        Some(Ok(info("2.1.9 (Claude Code)"))),
    ))?;
    app.messages(&ctx);
    assert_eq!(app.notice, "Claude is updated to 2.1.9.");
    let out = settled(&mut app, &ctx, SIZE, 5.);
    assert!(!shows(&out, "Checking the new") && !shows(&out, "Updating"));
    label_pos(&out, "Claude is updated to 2.1.9.");
    // A check that nobody updated for says nothing.
    app.notice.clear();
    app.tx
        .send(Message::Provider(Claude, Some(Ok(info("2.2.0")))))?;
    app.messages(&ctx);
    assert!(app.notice.is_empty());
    Ok(())
}

#[test]
fn a_finished_update_says_what_came_of_it() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    app.setup.info = [info("2.1.0"), info("0.180.0")];
    ends(&mut app, &ctx, Claude, "2.1.9");
    assert!(app.cheerful());
    // The second one joins the first.
    ends(&mut app, &ctx, Codex, "0.180.0");
    let text = "Claude is updated to 2.1.9.\nThe Codex updater finished, but the version is still 0.180.0. See Settings → Providers.";
    assert_eq!(app.notice, text);
    assert!(!app.cheerful());
    app.tx
        .send(Message::Updated(Codex, Err("offline".into())))?;
    app.messages(&ctx);
    assert!(
        app.notice
            .ends_with("The Codex update failed. See Settings → Providers for details.")
    );
    assert!(!app.cheerful() && app.setup.replaced[1].is_none());
    // Another notice is not taken for its own.
    app.notice = "Could not save.".into();
    assert!(!app.cheerful());
    ends(&mut app, &ctx, Claude, "");
    assert!(
        app.notice
            .starts_with("The Claude updater finished, but its version")
    );
    assert!(!app.cheerful());
    // The page of the providers says it by itself.
    app.notice.clear();
    app.dialog = Dialog::Setup;
    ends(&mut app, &ctx, Claude, "2.2.0");
    assert!(app.notice.is_empty() && app.setup.replaced[0].is_none());
    // A long notice would cut off what comes after it.
    app.dialog = Dialog::None;
    app.tell("No room. ".repeat(60), true);
    ends(&mut app, &ctx, Claude, "2.3.0");
    assert_eq!(app.notice, "Claude is updated to 2.3.0.");
    assert!(app.cheerful());
    // What went wrong stays, whatever went well after it.
    let wrong = "It failed. ".repeat(60);
    app.tell(wrong.clone(), false);
    assert_eq!(app.notice, wrong);
    ends(&mut app, &ctx, Claude, "2.4.0");
    assert_eq!(app.notice, wrong);
    assert!(!app.cheerful());
    app.tell("The Codex update failed.".into(), false);
    assert_eq!(app.notice, "The Codex update failed.");
    Ok(())
}

#[test]
fn a_new_try_takes_back_what_the_last_one_said() -> Result<()> {
    let (_dir, mut app, _) = app()?;
    app.tell("The Claude update failed.".into(), false);
    app.untell();
    assert!(app.notice.is_empty());
    app.tell("Claude is updated to 2.1.9.".into(), true);
    assert_eq!(app.notice, "Claude is updated to 2.1.9.");
    assert!(app.cheerful());
    // Only its own words.
    app.notice = "Could not save.".into();
    app.untell();
    assert_eq!(app.notice, "Could not save.");
    Ok(())
}

#[test]
fn several_things_share_the_bar_and_a_small_window_keeps_it() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    ctx.enable_accesskit();
    app.desk.session_mut().history.push(asked("You", "Hello"));
    app.setup.updating = [true; 2];
    let out = settled(&mut app, &ctx, SIZE, 0.);
    label_pos(&out, "Updating Claude… +1");
    let small = [790, 570];
    let out = settled(&mut app, &ctx, small, 2.);
    let bar = button_pos(&out, "Updating Claude… +1");
    assert!(bar.y > 540. && bar.x < 400., "{bar:?}");
    click(&mut app, &ctx, small, bar);
    assert!(app.dialog == Dialog::Setup);
    Ok(())
}
