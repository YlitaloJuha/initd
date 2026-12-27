//! What a page asks the user, in the bar above it.
use super::*;
use crate::shared::{self, Page, Refusal, Site};
use webview::{Ask, Dialog, Event};

fn dialog(id: u64, ask: Ask, text: &str, from: &str) -> Event {
    Event::Dialog(Dialog {
        id,
        ask,
        text: text.into(),
        from: from.into(),
        again: id > 1,
    })
}

fn later(app: &mut App, ctx: &Context, size: [u32; 2]) -> egui::FullOutput {
    let t = ctx.input(|i| i.time);
    // A click just after it came up would not count.
    settled(app, ctx, size, t + 0.1);
    settled(app, ctx, size, t + 0.6)
}

#[test]
fn every_dialog_names_its_site_and_gives_the_answer_of_its_button() -> Result<()> {
    let site = "https://asks-you.test";
    let prompt = || Ask::Prompt {
        default: "Anna".into(),
    };
    let sign = |secure, again| Ask::SignIn { secure, again };
    for (ask, title, button, said) in [
        (Ask::Alert, "asks-you.test says", "OK", "yes"),
        (Ask::Confirm, "asks-you.test asks", "OK", "yes"),
        (Ask::Confirm, "asks-you.test asks", "Cancel", "no"),
        (prompt(), "asks-you.test asks", "OK", "Anna"),
        (prompt(), "asks-you.test asks", "Cancel", "no"),
        (
            Ask::Leave { closes: false },
            "Leave asks-you.test?",
            "Leave",
            "yes",
        ),
        (
            Ask::Leave { closes: false },
            "Leave asks-you.test?",
            "Stay",
            "no",
        ),
        (
            Ask::Leave { closes: true },
            "Close asks-you.test?",
            "Close",
            "yes",
        ),
        (
            sign(true, false),
            "asks-you.test wants you to sign in",
            "Cancel",
            "no",
        ),
        (
            Ask::Permission("use your camera"),
            "asks-you.test wants to use your camera",
            "Allow once",
            "yes",
        ),
        (
            Ask::Permission("use your camera"),
            "asks-you.test wants to use your camera",
            "Block",
            "no",
        ),
        (
            Ask::Confirm,
            "asks-you.test asks",
            "No more dialogs from this page",
            "no",
        ),
    ] {
        let (_dir, mut app, ctx) = app()?;
        ctx.enable_accesskit();
        let size = [790, 570];
        app.dock.loaded_browser(&format!("{site}/page"));
        settled(&mut app, &ctx, size, 0.);
        app.dock
            .browser_event(&ctx, dialog(2, ask.clone(), "", site));
        let out = later(&mut app, &ctx, size);
        label_pos(&out, title);
        // The page stays where the user can see it.
        assert!(app.dock.page_on_screen(), "{title}");
        assert!(ctx.memory(|m| m.focused()).is_none(), "{title}");
        click(&mut app, &ctx, size, label_pos(&out, button));
        assert_eq!(app.dock.dialogs_said(), [(2, said.to_owned())], "{title}");
        let out = later(&mut app, &ctx, size);
        assert!(!shows(&out, title));
    }
    Ok(())
}

#[test]
fn the_text_of_a_page_cannot_hide_anything_and_leaves_room_for_the_page() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    ctx.enable_accesskit();
    let size = [790, 570];
    app.dock.loaded_browser("https://long-text.test/");
    settled(&mut app, &ctx, size, 0.);
    let text = format!("Pay\u{202e}now\n{}", "many words ".repeat(180));
    let event = dialog(1, Ask::Confirm, &text, "https://frame.long-text.test:8443");
    app.dock.browser_event(&ctx, event);
    let out = later(&mut app, &ctx, size);
    label_pos(&out, "frame.long-text.test:8443 asks");
    assert!(mentions(&out, r"Pay\u{202e}now"));
    // The first one has no way to turn off the rest.
    assert!(!shows(&out, "No more dialogs from this page"));
    label_pos(&out, "Cancel");
    assert!(app.dock.page_on_screen());
    // A second one waits for its turn, and one that is over leaves.
    let event = dialog(2, Ask::Alert, "second", "https://long-text.test");
    app.dock.browser_event(&ctx, event);
    assert!(!shows(&later(&mut app, &ctx, size), "second"));
    app.dock.browser_event(&ctx, Event::Answered(1));
    label_pos(&later(&mut app, &ctx, size), "second");
    Ok(())
}

#[test]
fn a_frame_that_does_not_say_where_it_is_from_gets_no_name() -> Result<()> {
    for from in ["", "null"] {
        let (_dir, mut app, ctx) = app()?;
        ctx.enable_accesskit();
        let size = [790, 570];
        app.dock.loaded_browser("https://around-it.test/");
        settled(&mut app, &ctx, size, 0.);
        let event = dialog(1, Ask::Alert, "around-it.test says", from);
        app.dock.browser_event(&ctx, event);
        label_pos(&later(&mut app, &ctx, size), "An embedded frame says");
    }
    Ok(())
}

#[test]
fn a_click_for_one_dialog_never_answers_the_next() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    ctx.enable_accesskit();
    let size = [790, 570];
    let site = "https://two-in-a-row.test";
    app.dock.loaded_browser(site);
    settled(&mut app, &ctx, size, 0.);
    let camera = Ask::Permission("use your camera");
    app.dock
        .browser_event(&ctx, dialog(1, Ask::Confirm, "", site));
    app.dock.browser_event(&ctx, dialog(2, camera, "", site));
    let at = label_pos(&later(&mut app, &ctx, size), "OK");
    // A double click, and the button of the second one is in the same place.
    for _ in 0..2 {
        tap(&mut app, &ctx, size, at, egui::PointerButton::Primary);
    }
    assert_eq!(app.dock.dialogs_said(), [(1, "yes".to_owned())]);
    let out = later(&mut app, &ctx, size);
    click(&mut app, &ctx, size, label_pos(&out, "Allow once"));
    assert_eq!(app.dock.dialogs_said(), [(2, "yes".to_owned())]);
    Ok(())
}

/// The page may go on behind a sign-in, and would get the password otherwise.
#[cfg(target_os = "macos")]
#[test]
fn a_page_gets_no_keyboard_while_the_user_writes_in_its_question() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    ctx.enable_accesskit();
    let size = [790, 570];
    let site = "https://sign-in-here.test";
    app.dock.loaded_browser(site);
    settled(&mut app, &ctx, size, 0.);
    let ask = Ask::SignIn {
        secure: true,
        again: false,
    };
    app.dock.browser_event(&ctx, dialog(1, ask, "", site));
    later(&mut app, &ctx, size);
    // It does not take the keyboard from the page by itself.
    assert!(!app.dock.away_from_page());
    let field = egui::Id::new(("page dialog", 1_u64)).with("Password");
    let mut tabs = 0;
    while !ctx.memory(|m| m.has_focus(field)) {
        tabs += 1;
        assert!(tabs < 80, "Tab does not get there");
        let t = ctx.input(|i| i.time);
        frame(&mut app, &ctx, size, t + 0.1, vec![key(Key::Tab)]);
    }
    let t = ctx.input(|i| i.time);
    frame(&mut app, &ctx, size, t + 0.1, typed("made-up"));
    assert!(app.dock.away_from_page() && app.dock.page_on_screen());
    Ok(())
}

/// In a low pane the title, the text and the fields scroll above the answers.
#[test]
fn a_question_in_a_low_pane_shows_its_answers_and_the_field_that_has_the_keyboard() -> Result<()> {
    let site = "https://low-pane.test";
    let sign = Ask::SignIn {
        secure: false,
        again: true,
    };
    let prompt = Ask::Prompt {
        default: String::new(),
    };
    let long = "many words ".repeat(180);
    for size in [[790, 570], [1100, 720], [1500, 720]] {
        for (ask, fields, yes) in [
            (&sign, &["Name", "Password"][..], "Sign in"),
            (&prompt, &["Answer"], "OK"),
        ] {
            for (settings, text) in [(false, &*long), (true, &long), (false, "Short")] {
                let case = format!("{size:?} {yes} {settings} {}", text.len());
                let (_dir, mut app, ctx) = app()?;
                ctx.enable_accesskit();
                app.dock.loaded_browser(site);
                let out = settled(&mut app, &ctx, size, 0.);
                if settings {
                    click(&mut app, &ctx, size, button_pos(&out, "Browser settings"));
                }
                app.dock.beside("https://below.test");
                app.dock.select_pane(0);
                app.dock
                    .browser_event(&ctx, dialog(2, ask.clone(), text, site));
                let out = later(&mut app, &ctx, size);
                for name in ["Cancel", yes] {
                    // A second pane has no question, so these are its own.
                    let seen = out.shapes.iter().any(|s| match &s.shape {
                        egui::Shape::Text(t) if t.galley.text() == name => {
                            s.clip_rect.contains_rect(t.visual_bounding_rect())
                        }
                        _ => false,
                    });
                    assert!(seen, "{case}: {name}");
                }
                for name in fields {
                    let field = egui::Id::new(("page dialog", 2_u64)).with(name);
                    for tabs in 0.. {
                        assert!(tabs < 80, "{case}: Tab does not get to {name}");
                        let t = ctx.input(|i| i.time);
                        frame(&mut app, &ctx, size, t + 0.1, vec![key(Key::Tab)]);
                        if ctx.memory(|m| m.has_focus(field)) {
                            break;
                        }
                    }
                    for _ in 0..8 {
                        let t = ctx.input(|i| i.time);
                        render(&mut app, &ctx, size, t + 0.1);
                    }
                    let seen = ctx.read_response(field).context("no field")?.interact_rect;
                    assert!(seen.height() > 15., "{case}: {name} {seen}");
                }
            }
        }
    }
    Ok(())
}

#[test]
fn a_dialog_waits_in_its_tab_and_the_tab_says_so() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    ctx.enable_accesskit();
    let size = [790, 570];
    app.dock.loaded_browser("https://waits-behind.test/");
    settled(&mut app, &ctx, size, 0.);
    app.dock
        .browser_event(&ctx, Event::Title("Waits behind".into()));
    let event = dialog(1, Ask::Alert, "hello there", "https://waits-behind.test");
    app.dock.browser_event(&ctx, event);
    app.dock.launch(dock::Launch::Notes);
    let out = later(&mut app, &ctx, size);
    label_pos(&out, "Write a note…");
    assert!(!shows(&out, "hello there"));
    let tab = label_pos(&out, "Waits behind");
    frame(&mut app, &ctx, size, 2., hover(tab));
    let out = render(&mut app, &ctx, size, 4.);
    assert!(mentions(&out, "Waiting for your answer"));
    let out = click(&mut app, &ctx, size, tab);
    label_pos(&out, "hello there");
    Ok(())
}

#[test]
fn a_password_in_a_dialog_closes_the_site_before_the_site_gets_it() -> Result<()> {
    let locked = |site: &str| {
        let site = Site::of(site);
        shared::may_touch(site.as_ref(), Page::Clean) == Err(Refusal::Locked)
    };
    let prompt = || Ask::Prompt {
        default: String::new(),
    };
    let sign = Ask::SignIn {
        secure: false,
        again: false,
    };
    for (n, (ask, text, field, secret)) in [
        (prompt(), "Your name?", "Answer", false),
        (prompt(), "Your password?", "Answer", true),
        (sign, "", "Password", true),
    ]
    .into_iter()
    .enumerate()
    {
        let (_dir, mut app, ctx) = app()?;
        ctx.enable_accesskit();
        let size = [790, 570];
        let site = format!("https://dialog-password-{n}.test");
        app.dock.loaded_browser(&site);
        settled(&mut app, &ctx, size, 0.);
        app.dock.browser_event(&ctx, dialog(1, ask, text, &site));
        let out = later(&mut app, &ctx, size);
        if field == "Password" {
            assert!(mentions(&out, "Not encrypted"));
        }
        assert_eq!(
            mentions(&out, "Agents lose access"),
            secret && field == "Answer"
        );
        click(&mut app, &ctx, size, field_pos(&out, field));
        let t = ctx.input(|i| i.time);
        let out = frame(&mut app, &ctx, size, t + 0.1, typed("made-up-word"));
        assert_eq!(shows(&out, "made-up-word"), !secret, "{text}");
        assert!(!locked(&site));
        frame(&mut app, &ctx, size, t + 0.2, vec![key(Key::Enter)]);
        let said = app.dock.dialogs_said();
        assert!(said.len() == 1 && said[0].1.ends_with("made-up-word"));
        assert_eq!(locked(&site), secret, "{text}");
        if let Some(site) = Site::of(&site) {
            shared::let_in_again(&site, true);
        }
    }
    Ok(())
}
