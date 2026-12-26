//! Things that are open at the same time, or one after the other in the same place.
use super::*;
use egui::{Event, Popup};

const SIZE: [u32; 2] = [1240, 800];

fn next(app: &mut App, ctx: &Context, events: Vec<Event>) -> egui::FullOutput {
    let time = ctx.input(|i| i.time) + 0.01;
    frame(app, ctx, SIZE, time, events)
}
// The frames until everything has reached its place.
fn rest(app: &mut App, ctx: &Context) -> egui::FullOutput {
    for _ in 0..50 {
        next(app, ctx, vec![]);
    }
    next(app, ctx, vec![])
}
fn press(app: &mut App, ctx: &Context, key: Key, held: egui::Modifiers) {
    for down in [true, false] {
        let time = ctx.input(|i| i.time) + 0.01;
        let events = vec![key_with(key, down, held)];
        frame_at_scale(app, ctx, SIZE, time, events, 1., held);
    }
}

// As fast as a hand does it, with some frames in between.
fn double(app: &mut App, ctx: &Context, at: egui::Pos2) {
    next(app, ctx, hover(at));
    for down in [true, false, true, false] {
        for _ in 0..5 {
            next(app, ctx, vec![]);
        }
        next(app, ctx, vec![primary(at, down)]);
    }
}

#[test]
fn a_menu_does_not_stay_open_behind_a_dialog() -> Result<()> {
    let menus: [(&str, egui::PointerButton, &str); 2] = [
        ("Claude", egui::PointerButton::Primary, "Search models…"),
        ("New session", egui::PointerButton::Secondary, "Close tab"),
    ];
    for (n, (at, button, inside)) in menus.into_iter().enumerate() {
        let (_dir, mut app, ctx) = app()?;
        app.sidebar = false;
        app.desk.session_mut().order.route = Route::Single(Provider::Claude);
        let out = rest(&mut app, &ctx);
        let at = label_below(&out, at, [600., 0.][n]);
        // With a key, and by itself.
        for asked in [true, false] {
            let out = click_with(&mut app, &ctx, SIZE, at, button);
            assert!(Popup::is_any_open(&ctx) && shows(&out, inside));
            if asked {
                press(&mut app, &ctx, Key::K, command());
                assert!(app.dialog == Dialog::Palette);
            } else {
                app.dialog = Dialog::Terminal("/mcp".into());
            }
            let out = rest(&mut app, &ctx);
            assert!(
                !Popup::is_any_open(&ctx) && !shows(&out, inside),
                "{inside}"
            );
            // The way back is one Escape long.
            press(&mut app, &ctx, Key::Escape, egui::Modifiers::NONE);
            assert!(app.dialog == Dialog::None);
            rest(&mut app, &ctx);
        }
    }
    Ok(())
}

#[test]
fn a_double_click_removes_one_waiting_prompt() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    ctx.enable_accesskit();
    app.sidebar = false;
    let s = app.desk.session_mut();
    s.paused = true;
    for text in ["one", "two", "three", "four"] {
        s.queue.push_back(Pending::plain(s.order.clone(), text));
    }
    let left = |app: &App| {
        let texts = app.desk.session().queue.iter();
        texts.map(|p| &*p.draft.text).collect::<Vec<_>>().join(" ")
    };
    let out = rest(&mut app, &ctx);
    let role = egui::accesskit::Role::Button;
    let at = chat_transcript::controls(&out, role, "Remove from queue")[2];
    double(&mut app, &ctx, at);
    assert_eq!(left(&app), "one two four");
    // One click after the other still takes one after the other.
    rest(&mut app, &ctx);
    tap(&mut app, &ctx, SIZE, at, egui::PointerButton::Primary);
    assert_eq!(left(&app), "one four");
    Ok(())
}

#[test]
fn a_double_click_refuses_one_request() -> Result<()> {
    use provider::interaction::{Question, Request};
    let asks = serde_json::json!([{
        "id": "zone",
        "question": "Which zone?",
        "options": [{ "label": "Zone 1", "description": "" }, { "label": "Zone 2", "description": "" }]
    }]);
    for button in ["Deny", "Skip"] {
        let (_dir, mut app, ctx) = app()?;
        app.sidebar = false;
        let p = Provider::Claude;
        let asked = (1..=3).map(|id| match button {
            "Deny" => keys::approval(id),
            _ => {
                let mut ask = Request::questionnaire(Question::parse(p, &asks).unwrap());
                ask.id = id;
                Signal::Ask(ask)
            }
        });
        running(&mut app, &ctx, p, asked.collect(), 0);
        let left = |app: &App| app.jobs[&0].sides[p as usize].requests.len();
        let at = label_pos(&rest(&mut app, &ctx), button);
        double(&mut app, &ctx, at);
        assert_eq!(left(&app), 2, "{button}");
        let at = label_pos(&rest(&mut app, &ctx), button);
        tap(&mut app, &ctx, SIZE, at, egui::PointerButton::Primary);
        assert_eq!(left(&app), 1, "{button}");
    }
    Ok(())
}

#[test]
fn a_double_click_removes_one_attached_image() -> Result<()> {
    let (dir, mut app, ctx) = app()?;
    ctx.enable_accesskit();
    let images = ["a.png", "b.png", "c.png"].map(|name| dir.path().join(name));
    app.desk.session_mut().draft.images = images.to_vec();
    let out = rest(&mut app, &ctx);
    let role = egui::accesskit::Role::Button;
    let at = chat_transcript::controls(&out, role, "Remove image")[0];
    double(&mut app, &ctx, at);
    assert_eq!(app.desk.session().draft.images, images[1..]);
    Ok(())
}
