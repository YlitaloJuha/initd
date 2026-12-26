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
            assert!(!Popup::is_any_open(&ctx) && !shows(&out, inside), "{inside}");
            // The way back is one Escape long.
            press(&mut app, &ctx, Key::Escape, egui::Modifiers::NONE);
            assert!(app.dialog == Dialog::None);
            rest(&mut app, &ctx);
        }
    }
    Ok(())
}
