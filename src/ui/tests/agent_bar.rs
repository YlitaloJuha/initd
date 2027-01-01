//! Where an agent is, and the buttons to take the tab back.
use super::*;
use crate::browser_tools::Action;
use Provider::{Claude, Codex};

const IDLE: &str = "Shared with the main chat · Questions appear there";

/// A page that is shared, while a turn of this agent runs.
pub(super) fn shared(size: [u32; 2], p: Provider) -> Result<(tempfile::TempDir, App, Context)> {
    let (dir, mut app, ctx) = app()?;
    ctx.enable_accesskit();
    app.dock.loaded_browser("https://www.agent-bar.test/orders");
    let out = settled(&mut app, &ctx, size, 0.);
    let out = click(&mut app, &ctx, size, button_pos(&out, "Browser settings"));
    click(&mut app, &ctx, size, label_pos(&out, "Agent"));
    running(&mut app, &ctx, p, vec![], 0);
    Ok((dir, app, ctx))
}
fn next(app: &mut App, ctx: &Context, size: [u32; 2]) -> egui::FullOutput {
    let t = ctx.input(|i| i.time);
    settled(app, ctx, size, t + 0.1)
}
/// The line around the page, in this ink.
fn line(out: &egui::FullOutput, around: egui::Rect, ink: Color32) -> bool {
    out.shapes.iter().any(|s| match &s.shape {
        egui::Shape::Rect(r) => r.stroke == Stroke::new(2_f32, ink) && r.rect.shrink(2.) == around,
        _ => false,
    })
}
fn dots(out: &egui::FullOutput, ink: Color32) -> usize {
    let dot = |s: &&egui::epaint::ClippedShape| matches!(&s.shape, egui::Shape::Circle(c) if c.fill == ink && c.radius == 3.5);
    out.shapes.iter().filter(dot).count()
}

#[test]
fn the_bar_names_the_site_and_what_the_agent_did_without_moving_the_page() -> Result<()> {
    for (p, name) in [(Claude, "Claude"), (Codex, "Codex")] {
        for size in [[1500, 720], [790, 570]] {
            let (_dir, mut app, ctx) = shared(size, p)?;
            let out = next(&mut app, &ctx, size);
            label_pos(&out, IDLE);
            let page = app.dock.page_area().context("no page")?;
            let ink = Icon::route(Route::Single(p)).1;
            assert!(!line(&out, page, ink) && dots(&out, ink) == 0);

            app.dock.agent_clicked(p, "Save\u{202e}\nchanges");
            let out = next(&mut app, &ctx, size);
            // In the address field, and first in the bar.
            assert_eq!(count(&out, "agent-bar.test"), 2);
            let says = format!("{name} is using this tab · Clicked “Save changes”");
            assert!(mentions(&out, &says), "{says}");
            assert_eq!(app.dock.page_area(), Some(page));
            assert!(line(&out, page, ink) && dots(&out, ink) == 1);
            // The mark stays on the tab while another one is in front.
            app.dock.launch(dock::Launch::Notes);
            assert_eq!(dots(&next(&mut app, &ctx, size), ink), 1);
        }
    }
    Ok(())
}

#[test]
fn take_over_give_back_and_stop_are_one_click_away() -> Result<()> {
    let size = [790, 570];
    let (_dir, mut app, ctx) = shared(size, Claude)?;
    app.dock.agent_clicked(Claude, "");
    let out = next(&mut app, &ctx, size);
    assert!(mentions(&out, "Claude is using this tab · Clicked"));
    let page = app.dock.page_area().context("no page")?;
    let ink = Icon::route(Route::Single(Claude)).1;

    let out = click(&mut app, &ctx, size, label_pos(&out, "Take over"));
    label_pos(&out, "You took over · Claude waits");
    assert!(!line(&out, page, ink) && app.dock.page_area() == Some(page));
    let out = click(&mut app, &ctx, size, label_pos(&out, "Give back"));
    assert!(mentions(&out, "Claude is using this tab"));
    // A click in the page does the same as the button.
    app.dock.browser_event(&ctx, webview::Event::Used);
    let out = next(&mut app, &ctx, size);
    label_pos(&out, "You took over · Claude waits");

    let session = app.desk.session().id.clone();
    let place = crate::shared::access::Place::of("https://agent-bar.test/").unwrap();
    for p in [Claude, Codex] {
        crate::shared::access::allow(&session, p, place.clone());
    }
    let out = click(&mut app, &ctx, size, label_pos(&out, "Stop"));
    label_pos(&out, "You stopped Claude here");
    let given = crate::shared::access::given(&session);
    assert!(given.len() == 1 && given[0].provider == Codex);
    let out = click(&mut app, &ctx, size, label_pos(&out, "Let Claude in again"));
    label_pos(&out, IDLE);
    assert_eq!(app.dock.page_area(), Some(page));
    crate::shared::access::end_session(&session);
    Ok(())
}

#[test]
fn a_long_site_keeps_the_end_that_says_whose_it_is() -> Result<()> {
    let start = "accounts.bank.example.com.sign-in.".repeat(4);
    for (site, end) in [
        (format!("{start}attacker.test"), "attacker.test"),
        (format!("{start}attacker.test:8443"), "er.test:8443"),
        ("b\u{e4}nk.test".into(), "-qla.test"),
        ("user.github.io".into(), "github.io"),
    ] {
        for size in [[1500, 720], [1100, 720], [790, 570]] {
            let (_dir, mut app, ctx) = shared(size, Claude)?;
            app.dock
                .loaded_browser(&format!("https://{site}/a?q=bank.example.com"));
            app.dock
                .agent_clicked(Claude, "Save all changes to this address");
            let out = next(&mut app, &ctx, size);
            let names: Vec<_> = texts(&out)
                .filter(|t| t.galley.text().ends_with(end))
                .collect();
            assert_eq!(names.len(), 2, "{site} {size:?}");
            for name in names {
                // Neither cut by the text itself nor by what is around it.
                assert!(!name.galley.elided, "{site} {size:?}");
                let clip = out.shapes.iter().find_map(|s| match &s.shape {
                    egui::Shape::Text(t) if std::ptr::eq(t, name) => Some(s.clip_rect),
                    _ => None,
                });
                let drawn = name.visual_bounding_rect();
                assert!(
                    clip.unwrap().expand(1.).contains_rect(drawn),
                    "{site} {size:?}"
                );
            }
        }
    }
    Ok(())
}

#[test]
fn a_page_with_a_lot_to_say_leaves_take_over_and_stop_in_sight() -> Result<()> {
    let size = [790, 570];
    let (_dir, mut app, ctx) = shared(size, Claude)?;
    app.dock.agent_clicked(Claude, "");
    next(&mut app, &ctx, size);
    let event = webview::Event::Dialog(webview::Dialog {
        id: 1,
        ask: webview::Ask::Prompt {
            default: String::new(),
        },
        text: "many words \n".repeat(160),
        from: "https://agent-bar.test".into(),
        again: true,
    });
    app.dock.browser_event(&ctx, event);
    let out = next(&mut app, &ctx, size);
    let page = app.dock.page_area().context("no page")?;
    for name in ["Take over", "Stop", "agent-bar.test asks"] {
        let seen = out.shapes.iter().any(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.text() == name => {
                let drawn = t.visual_bounding_rect();
                s.clip_rect.contains_rect(drawn) && drawn.bottom() <= page.top()
            }
            _ => false,
        });
        assert!(seen, "{name}");
    }
    assert!(app.dock.page_on_screen());
    Ok(())
}

#[test]
fn the_bar_and_stop_mean_the_agent_that_asks_and_not_the_one_that_works() -> Result<()> {
    let size = [1100, 720];
    let (_dir, mut app, ctx) = shared(size, Claude)?;
    let s = app.desk.session_mut();
    s.order.profiles[Claude as usize].mode = "manual".into();
    let work = Duration::ZERO;
    let job = Job::replay(Route::Single(Codex), vec![], work, s, &ctx);
    app.background_jobs.insert((0, Codex), job);
    app.dock.agent_clicked(Codex, "Town");
    let out = next(&mut app, &ctx, size);
    label_pos(&out, "Codex is using this tab · Clicked “Town”");
    let asked = app.dock.agent_asks(Claude, "manual", Action::Inspect);
    let out = next(&mut app, &ctx, size);
    label_pos(&out, "Claude · Waiting for your answer");
    click(&mut app, &ctx, size, label_pos(&out, "Stop"));
    let out = next(&mut app, &ctx, size);
    assert!(asked.answer().unwrap_err().contains("stopped you"));
    label_pos(&out, "Codex is using this tab · Clicked “Town”");
    Ok(())
}

/// A tab that goes takes the keyboard along, and with it the rest of the words.
#[test]
fn a_tab_of_an_agent_leaves_a_terminal_and_a_search_to_the_user() -> Result<()> {
    let size = [1100, 720];
    let open = || Action::OpenTab {
        url: "https://comes.test/".into(),
    };
    for place in ["terminal", "find", "new tab"] {
        let (_dir, mut app, ctx) = shared(size, Claude)?;
        let mode = "bypassPermissions";
        app.desk.session_mut().order.profiles[Claude as usize].mode = mode.into();
        let words = if place == "new tab" {
            app.dock.launch(dock::Launch::New);
            next(&mut app, &ctx, size);
            None
        } else {
            let typed = app.dock.failed_terminal();
            let out = next(&mut app, &ctx, size);
            let screen = label_pos(&out, "Exit 101") + egui::vec2(0., 200.);
            click(&mut app, &ctx, size, screen);
            Some(typed)
        };
        let t = ctx.input(|i| i.time);
        if place == "find" {
            let find = vec![key_with(Key::F, true, command())];
            frame_at_scale(&mut app, &ctx, size, t + 0.1, find, 1., command());
            next(&mut app, &ctx, size);
        }
        let t = ctx.input(|i| i.time);
        frame(&mut app, &ctx, size, t + 0.1, typed("before"));
        let asked = app.dock.agent_asks(Claude, mode, open());
        next(&mut app, &ctx, size);
        assert!(asked.answer().is_ok(), "{place}");
        let t = ctx.input(|i| i.time);
        frame(&mut app, &ctx, size, t + 0.1, typed("after"));
        let out = next(&mut app, &ctx, size);
        if place == "terminal" {
            let words: Vec<u8> = words.iter().flat_map(|w| w.try_iter()).flatten().collect();
            assert_eq!(String::from_utf8(words)?, "beforeafter");
        } else {
            assert!(shows(&out, "beforeafter"), "{place}");
        }
        // It may come once the user has turned to the chat.
        app.focus_prompt = true;
        next(&mut app, &ctx, size);
        let asked = app.dock.agent_asks(Claude, mode, open());
        let out = next(&mut app, &ctx, size);
        assert!(
            asked.answer().is_ok() && shows(&out, "https://comes.test/"),
            "{place}"
        );
    }
    Ok(())
}

/// Claude and Codex next to each other, in a window of an ordinary size.
#[test]
fn a_question_shows_its_answers_and_a_part_of_the_page_in_two_panes() -> Result<()> {
    use webview::Ask;
    let short = ("https://agent-bar.test".to_owned(), "Replace the address?");
    let words = "many words ".repeat(180);
    let long = (
        format!("https://{}attacker.test", "bank.test.".repeat(14)),
        &*words,
    );
    let wordy = (short.0.clone(), &*words);
    let sign = Ask::SignIn {
        secure: true,
        again: false,
    };
    let prompt = Ask::Prompt {
        default: String::new(),
    };
    let asks = [
        (Ask::Confirm, ["Cancel", "OK"]),
        (sign, ["Cancel", "Sign in"]),
        (prompt, ["Cancel", "OK"]),
    ];
    let sizes = [[790, 570], [1100, 720], [1500, 720]];
    for n in 0..20 {
        // At the end, an ordinary site with a long text and a field.
        let ((site, text), size, (ask, names)) = if n < 18 {
            let size = sizes[n / 6];
            ([&short, &long][n / 3 % 2], size, asks[n % 3].clone())
        } else {
            (&wordy, sizes[n - 17], asks[2].clone())
        };
        let (_dir, mut app, ctx) = shared(size, Claude)?;
        app.dock.beside("https://of-codex.test/");
        app.dock.agent_clicked(Codex, "");
        next(&mut app, &ctx, size);
        app.dock.select_pane(0);
        app.dock.agent_clicked(Claude, "");
        next(&mut app, &ctx, size);
        let event = webview::Event::Dialog(webview::Dialog {
            id: 1,
            ask,
            text: (*text).into(),
            from: site.clone(),
            again: true,
        });
        app.dock.browser_event(&ctx, event);
        next(&mut app, &ctx, size);
        let out = next(&mut app, &ctx, size);
        let page = app.dock.page_area().context("no page")?;
        for name in ["Take over", "Stop"].into_iter().chain(names) {
            let seen = out.shapes.iter().any(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text() == name => {
                    let drawn = t.visual_bounding_rect();
                    s.clip_rect.contains_rect(drawn) && drawn.bottom() <= page.top()
                }
                _ => false,
            });
            assert!(seen, "{name} {size:?} {site}");
        }
        assert!(app.dock.page_on_screen() && page.height() >= 23., "{page}");
        // The fields show as well, but for the lowest panes and an address of many lines.
        for field in ["Name", "Password", "Answer"] {
            let field = egui::Id::new(("page dialog", 1_u64)).with(field);
            if size != sizes[0]
                && *site != long.0
                && let Some(field) = ctx.read_response(field)
            {
                let seen = field.interact_rect.height();
                assert!(seen > 20., "{size:?} {seen} {n}");
            }
        }
    }
    Ok(())
}

type Draw<'a> = dyn FnMut(&mut App, &str, [u32; 2]) -> Result<()> + 'a;

/// Offscreen pictures. The page comes from the check of the hidden web view,
/// which writes it with `INITD_SHOTS=pointer:666x634 cargo test --test webview`.
pub(super) fn previews(draw: &mut Draw, files: &shots::Files<'_>) -> Result<()> {
    const ADDRESS: &str = "https://shop.example/checkout";
    let (dir, mut app, ctx) = app()?;
    ctx.enable_accesskit();
    chat_transcript::example(&mut app, dir.path());
    let size = [1360, 760];
    app.dock.loaded_browser(ADDRESS);
    let out = settled(&mut app, &ctx, size, 0.);
    let out = click(&mut app, &ctx, size, button_pos(&out, "Browser settings"));
    click(&mut app, &ctx, size, label_pos(&out, "Agent"));
    running(&mut app, &ctx, Claude, vec![], 0);
    let mut shot = |app: &mut App, name: &str, size: [u32; 2], pages: &[&str]| -> Result<()> {
        draw(app, name, size)?;
        if !files.selected(name) {
            return Ok(());
        }
        let path = format!("build/{name}.png");
        let mut window = image::open(&path)?.into_rgb8();
        let scale = window.width() as f32 / size[0] as f32;
        for (pane, page) in pages.iter().enumerate() {
            app.dock.select_pane(pane);
            let area = app.dock.page_area().context("no page")?;
            let Ok(page) = image::open(format!("build/{page}.png")) else {
                continue;
            };
            let (left, top) = ((area.left() * scale) as i64, (area.top() * scale) as i64);
            let (wide, high) = (
                (area.width() * scale) as u32,
                (area.height() * scale) as u32,
            );
            let page = page.crop_imm(0, 0, wide, high).into_rgb8();
            image::imageops::overlay(&mut window, &page, left, top);
        }
        window.save(&path)?;
        Ok(())
    };
    shot(&mut app, "agent-idle", size, &["pointer-plain"])?;
    app.dock.agent_clicked(Claude, "Save address");
    for name in ["before", "on-the-way", "during", "after"] {
        let page = format!("pointer-{name}");
        shot(&mut app, &format!("agent-{name}"), size, &[&page])?;
    }
    app.desk.appearance.scheme = crate::store::Scheme::Light;
    shot(&mut app, "agent-light", size, &["pointer-after"])?;
    app.desk.appearance.scheme = crate::store::Scheme::Dark;
    app.dock.browser_event(&ctx, webview::Event::Used);
    shot(&mut app, "agent-taken", size, &["pointer-plain"])?;

    app.dock.browser_event(
        &ctx,
        webview::Event::Dialog(webview::Dialog {
            id: 1,
            ask: webview::Ask::Confirm,
            text: "Replace the address that you saved before?".into(),
            from: "https://shop.example".into(),
            again: false,
        }),
    );
    shot(&mut app, "agent-dialog", size, &["pointer-plain"])?;
    app.dock.browser_event(&ctx, webview::Event::Answered(1));

    app.dock.beside(ADDRESS);
    let said = vec![];
    let s = app.desk.session_mut();
    let job = Job::replay(Route::Single(Codex), said, Duration::ZERO, s, &ctx);
    app.background_jobs.insert((app.desk.active, Codex), job);
    app.dock.agent_clicked(Codex, "Town");
    app.dock.select_pane(0);
    app.hide_chat = true;
    let out = next(&mut app, &ctx, size);
    click(&mut app, &ctx, size, label_pos(&out, "Give back"));
    app.dock.agent_clicked(Claude, "Save address");
    let pages = ["pointer-after", "pointer-codex-dark"];
    shot(&mut app, "agent-both", [1360, 1150], &pages)?;
    let size = [790, 570];
    let (_dir, mut app, _) = shared(size, Claude)?;
    app.dock.agent_clicked(Claude, "Save address");
    shot(&mut app, "agent-small", [790, 570], &["pointer-after"])
}
