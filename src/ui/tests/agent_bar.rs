//! Where an agent is, and the buttons to take the tab back.
use super::*;
use Provider::{Claude, Codex};

const IDLE: &str = "Shared with the main chat · Questions appear there";

/// A page that is shared, while a turn of this agent runs.
fn shared(size: [u32; 2], p: Provider) -> Result<(tempfile::TempDir, App, Context)> {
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
