//! Exercise the real panels without launching a window or sending system
//! input. Only the opt-in signed-in tests submit prompts to providers.
use super::*;
mod accessibility;
mod agent_bar;
#[cfg(unix)]
mod alerts;
mod approvals;
#[cfg(unix)]
mod awake;
#[cfg(unix)]
mod background;
mod chat_stacks;
mod chat_transcript;
mod code;
mod commit_files;
mod commits;
mod compose;
mod context;
mod dialogs;
mod diff_comments;
mod emoji;
mod find;
mod find_text;
#[cfg(unix)]
mod info;
mod jump;
mod keys;
mod layout;
mod leaks;
mod live_chat;
#[cfg(unix)]
mod loose;
#[cfg(unix)]
mod notifications;
mod onboarding;
mod page_dialogs;
mod pages;
#[cfg(unix)]
mod plugins;
mod preferences;
#[cfg(target_os = "macos")]
mod project_commands;
mod prompt_preview;
#[cfg(unix)]
mod provider_messages;
mod pushes;
mod reorder;
#[cfg(unix)]
mod reply_changes;
#[cfg(unix)]
mod requests;
mod running_signs;
#[cfg(unix)]
mod saving;
mod search;
#[cfg(unix)]
mod send_comments;
mod session_projects;
#[cfg(any(windows, target_os = "macos"))]
mod side_panel;
mod skillopt;
mod slider;
mod text_keys;
mod together;
mod tooltips;
mod turns;
use crate::provider::{Signal, StepUpdate};
use egui::{
    ColorImage, TextureId,
    epaint::{ImageData, Primitive},
};
use std::collections::HashMap;

fn app() -> Result<(tempfile::TempDir, App, Context)> {
    let dir = tempfile::tempdir()?;
    let ctx = Context::default();
    configure(&ctx);
    let mut app = open(dir.path().join("store"))?;
    app.explorer.entry(0).or_default();
    Ok((dir, app, ctx))
}
// Start on a profile without polling the installed CLIs.
fn open(profile: PathBuf) -> Result<App> {
    let (store, desk) = Store::open(profile)?;
    let mut app = App::new(store, desk);
    app.setup.next_poll = Instant::now() + Duration::from_secs(3600);
    Ok(app)
}
fn restart(app: App) -> Result<App> {
    let profile = app.store.dir.clone();
    drop(app);
    open(profile)
}
// Quit and read back what the next start would find.
fn saved(app: App) -> Result<Desk> {
    let profile = app.store.dir.clone();
    drop(app);
    Ok(Store::open(profile)?.1)
}
fn render(app: &mut App, ctx: &Context, size: [u32; 2], time: f64) -> egui::FullOutput {
    frame(app, ctx, size, time, vec![])
}
// The second frame has the sizes measured in the first.
fn settled(app: &mut App, ctx: &Context, size: [u32; 2], time: f64) -> egui::FullOutput {
    render(app, ctx, size, time);
    render(app, ctx, size, time + 0.1)
}
fn frame(
    app: &mut App,
    ctx: &Context,
    size: [u32; 2],
    time: f64,
    events: Vec<egui::Event>,
) -> egui::FullOutput {
    frame_at_scale(app, ctx, size, time, events, 1., egui::Modifiers::NONE)
}
fn command() -> egui::Modifiers {
    egui::Modifiers {
        command: true,
        ctrl: !cfg!(target_os = "macos"),
        mac_cmd: cfg!(target_os = "macos"),
        ..Default::default()
    }
}
// What a key press sends to the window.
fn key(key: Key) -> egui::Event {
    key_with(key, true, egui::Modifiers::NONE)
}
fn key_with(key: Key, pressed: bool, modifiers: egui::Modifiers) -> egui::Event {
    egui::Event::Key {
        key,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers,
    }
}
// Down and up again.
fn stroke(key: Key) -> Vec<egui::Event> {
    [true, false]
        .map(|down| key_with(key, down, Default::default()))
        .into()
}
fn typed(text: &str) -> Vec<egui::Event> {
    vec![egui::Event::Text(text.into())]
}
fn hover(at: egui::Pos2) -> Vec<egui::Event> {
    vec![egui::Event::PointerMoved(at)]
}
fn scroll(at: egui::Pos2, delta: egui::Vec2) -> Vec<egui::Event> {
    vec![
        egui::Event::PointerMoved(at),
        egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta,
            modifiers: egui::Modifiers::NONE,
        },
    ]
}
fn pointer(pos: egui::Pos2, button: egui::PointerButton, pressed: bool) -> egui::Event {
    egui::Event::PointerButton {
        pos,
        button,
        pressed,
        modifiers: egui::Modifiers::NONE,
    }
}
fn primary(pos: egui::Pos2, pressed: bool) -> egui::Event {
    pointer(pos, egui::PointerButton::Primary, pressed)
}
fn texts(out: &egui::FullOutput) -> impl DoubleEndedIterator<Item = &egui::epaint::TextShape> {
    out.shapes.iter().filter_map(|s| match &s.shape {
        egui::Shape::Text(t) => Some(t),
        _ => None,
    })
}
fn count(out: &egui::FullOutput, caption: &str) -> usize {
    texts(out).filter(|t| t.galley.text() == caption).count()
}
fn shows(out: &egui::FullOutput, caption: &str) -> bool {
    count(out, caption) > 0
}
fn mentions(out: &egui::FullOutput, part: &str) -> bool {
    texts(out).any(|t| t.galley.text().contains(part))
}
fn copied(out: &egui::FullOutput) -> Option<&str> {
    out.platform_output.commands.iter().find_map(|c| match c {
        egui::OutputCommand::CopyText(text) => Some(text.as_str()),
        _ => None,
    })
}
fn frame_at_scale(
    app: &mut App,
    ctx: &Context,
    size: [u32; 2],
    time: f64,
    events: Vec<egui::Event>,
    scale: f32,
    modifiers: egui::Modifiers,
) -> egui::FullOutput {
    let bounds =
        egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(size[0] as f32, size[1] as f32));
    let mut input = egui::RawInput {
        screen_rect: Some(bounds),
        time: Some(time),
        events,
        modifiers,
        ..Default::default()
    };
    input
        .viewports
        .get_mut(&egui::ViewportId::ROOT)
        .unwrap()
        .native_pixels_per_point = Some(scale);
    eframe::App::raw_input_hook(app, ctx, &mut input);
    ctx.run(input, |ctx| app.render(ctx))
}
#[test]
fn shortcut_hints_follow_modifier_and_can_be_pinned() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    app.desk.appearance.scheme = crate::store::Scheme::Light;
    let size = [790, 570];
    let idle = settled(&mut app, &ctx, size, 0.);
    let hint = label_pos(
        &idle,
        if cfg!(target_os = "macos") {
            "⌘"
        } else {
            "Ctrl"
        },
    );
    assert!(!shows(&idle, "N"));
    let held = frame_at_scale(&mut app, &ctx, size, 0.2, vec![], 1., command());
    for caption in ["Hold", "for shortcuts"] {
        assert!(texts(&held).any(|t| t.galley.text() == caption
            && t.pos.x >= 16.
            && t.fallback_color == colors().fg));
    }
    for key in ["N", "K", "O", "1", "2", "3", "U", "L", "B"] {
        label_pos(&held, key);
    }
    assert_eq!(
        label_pos(&idle, "New session"),
        label_pos(&held, "New session")
    );
    let alt = frame_at_scale(
        &mut app,
        &ctx,
        size,
        0.3,
        vec![],
        1.,
        command() | egui::Modifiers::ALT,
    );
    assert!(!shows(&alt, "N"));
    assert!(!shows(&render(&mut app, &ctx, size, 0.4), "N"));
    assert!(shows(&click(&mut app, &ctx, size, hint), "N"));
    let out = frame(&mut app, &ctx, size, 0.9, vec![key(Key::Escape)]);
    assert!(!shows(&out, "N"));
    app.dialog = Dialog::Setup;
    let held = frame_at_scale(&mut app, &ctx, size, 1., vec![], 1., command());
    assert!(!shows(&held, "N"));
    Ok(())
}
// Exercise the real popup widgets and hit regions in an in-memory egui
// context. No window, OS input or provider process is involved.
fn settings_close_pos(out: &egui::FullOutput) -> egui::Pos2 {
    button_pos(out, "Close settings")
}
fn button_pos(out: &egui::FullOutput, name: &str) -> egui::Pos2 {
    named_pos(out, name, |role| role == egui::accesskit::Role::Button)
}
fn field_pos(out: &egui::FullOutput, name: &str) -> egui::Pos2 {
    use egui::accesskit::Role::{PasswordInput, TextInput};
    named_pos(out, name, |role| [PasswordInput, TextInput].contains(&role))
}
fn named_pos(
    out: &egui::FullOutput,
    name: &str,
    kind: impl Fn(egui::accesskit::Role) -> bool,
) -> egui::Pos2 {
    let bounds = out
        .platform_output
        .accesskit_update
        .as_ref()
        .unwrap()
        .nodes
        .iter()
        .find(|(_, node)| kind(node.role()) && node.label() == Some(name))
        .unwrap_or_else(|| panic!("missing accessible {name}"))
        .1
        .bounds()
        .unwrap();
    egui::pos2(
        (bounds.x0 + bounds.x1) as f32 * 0.5,
        (bounds.y0 + bounds.y1) as f32 * 0.5,
    )
}
/// Whether a control is there but cannot be used now.
fn off(out: &egui::FullOutput, name: &str) -> bool {
    let update = out.platform_output.accesskit_update.as_ref().unwrap();
    let mut nodes = update.nodes.iter();
    let (_, node) = nodes
        .find(|(_, node)| node.label() == Some(name))
        .unwrap_or_else(|| panic!("Missing {name}"));
    node.is_disabled()
}
fn label_pos(out: &egui::FullOutput, caption: &str) -> egui::Pos2 {
    label_below(out, caption, 0.)
}
fn label_below(out: &egui::FullOutput, caption: &str, top: f32) -> egui::Pos2 {
    out.shapes
        .iter()
        .rev()
        .find_map(|s| {
            if let egui::Shape::Text(t) = &s.shape
                && t.galley.text() == caption
                && t.pos.y >= top
            {
                // Right-aligned labels have a negative local x offset.
                let rect = t.galley.rect.translate(t.pos.to_vec2());
                assert!(s.clip_rect.contains(rect.center()), "{caption} is clipped");
                Some(rect.center())
            } else {
                None
            }
        })
        .unwrap_or_else(|| {
            let visible: Vec<_> = texts(out).map(|t| (t.galley.text(), t.pos)).collect();
            panic!("Missing label {caption} in {visible:?}")
        })
}
fn click(app: &mut App, ctx: &Context, size: [u32; 2], p: egui::Pos2) -> egui::FullOutput {
    click_with(app, ctx, size, p, egui::PointerButton::Primary)
}
fn click_with(
    app: &mut App,
    ctx: &Context,
    size: [u32; 2],
    p: egui::Pos2,
    button: egui::PointerButton,
) -> egui::FullOutput {
    let t = ctx.input(|i| i.time);
    tap(app, ctx, size, p, button);
    render(app, ctx, size, t + 0.27)
}
// Click and return the frame of the release, where text is copied and links open.
fn tap(
    app: &mut App,
    ctx: &Context,
    size: [u32; 2],
    p: egui::Pos2,
    button: egui::PointerButton,
) -> egui::FullOutput {
    let t = ctx.input(|i| i.time);
    let [press, release] = [true, false]
        .map(|pressed| vec![egui::Event::PointerMoved(p), pointer(p, button, pressed)]);
    frame(app, ctx, size, t + 0.07, press);
    frame(app, ctx, size, t + 0.14, release)
}
/// Does this while no result of background work is taken in, however slow the machine is.
#[cfg(unix)]
fn before_news<T>(app: &mut App, work: impl FnOnce(&mut App) -> T) -> T {
    let (_, nothing) = std::sync::mpsc::channel();
    let news = std::mem::replace(&mut app.rx, nothing);
    let result = work(app);
    app.rx = news;
    result
}
// Take in the results of background work for as long as it is busy.
#[track_caller]
fn wait_while(app: &mut App, ctx: &Context, busy: impl Fn(&App) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(120);
    loop {
        app.messages(ctx);
        if !busy(app) {
            return;
        }
        assert!(Instant::now() < deadline, "Timed out: {}", app.notice);
        thread::sleep(Duration::from_millis(5));
    }
}
#[test]
fn original_frame_routes_and_queue_controls_work_at_vm_size() -> Result<()> {
    let (dir, mut app, ctx) = app()?;
    let project = dir.path().join("demo");
    std::fs::create_dir(&project)?;
    app.desk.session_mut().folders = vec![project.clone()];
    ctx.enable_accesskit();
    let size = [790, 570];
    render(&mut app, &ctx, size, 0.);
    let out = render(&mut app, &ctx, size, 0.12);
    let menu = click(&mut app, &ctx, size, label_pos(&out, "Claude"));
    let out = click(&mut app, &ctx, size, button_pos(&menu, "Codex models"));
    assert_eq!(
        app.desk.session().order.route,
        Route::Single(Provider::Codex)
    );
    let out = click(&mut app, &ctx, size, label_pos(&out, "Done"));
    // Ctrl+Enter is the only way to queue, so the composer has no Queue button.
    assert!(!mentions(&out, "Queue"));
    let menu = click(&mut app, &ctx, size, label_below(&out, "Codex", 360.));
    let out = click(&mut app, &ctx, size, button_pos(&menu, "Claude models"));
    assert_eq!(
        app.desk.session().order.route,
        Route::Single(Provider::Claude)
    );
    click(&mut app, &ctx, size, label_pos(&out, "Done"));
    app.show_tab(&ctx, Tab::Sessions);
    let t = ctx.input(|i| i.time);
    let out = render(&mut app, &ctx, size, t + 0.1);
    let menu = click_with(
        &mut app,
        &ctx,
        size,
        label_below(&out, "New session", 36.),
        egui::PointerButton::Secondary,
    );
    let out = click(
        &mut app,
        &ctx,
        size,
        label_pos(&menu, "New session with same folders"),
    );
    assert_eq!(app.desk.active, 1);
    assert_eq!(app.desk.session().folders, [project]);
    assert!(app.desk.session().draft.text.is_empty());
    assert!(app.desk.session().history.is_empty());
    assert!(!shows(&out, "Search everywhere"));
    // The second icon on the left rail opens the same palette as Ctrl+K.
    click(&mut app, &ctx, size, egui::pos2(20., 90.));
    assert!(app.dialog == Dialog::Palette);
    let now = ctx.input(|i| i.time) + 0.1;
    let out = frame(&mut app, &ctx, size, now, typed("usage"));
    click(
        &mut app,
        &ctx,
        size,
        label_pos(&out, "Usage · Tokens, cost and limits"),
    );
    assert!(app.dialog == Dialog::Stats);
    assert!(app.jobs.is_empty());
    Ok(())
}
#[test]
fn the_model_picker_and_attachment_menu_preserve_the_draft() -> Result<()> {
    let (dir, mut app, ctx) = app()?;
    ctx.enable_accesskit();
    let size = [1060, 730];
    let request = "Ask Codex to check shipping tests.";
    let s = app.desk.session_mut();
    s.folders = vec![dir.path().to_owned()];
    s.order.route = Route::Single(Provider::Codex);
    s.draft.text = request.into();
    let out = settled(&mut app, &ctx, size, 0.);
    let menu = click(&mut app, &ctx, size, label_below(&out, "Codex", 360.));
    let menu = click(&mut app, &ctx, size, button_pos(&menu, "Claude models"));
    let out = click(&mut app, &ctx, size, label_pos(&menu, "Done"));
    assert_eq!(
        app.desk.session().order.route,
        Route::Single(Provider::Claude)
    );
    let row = label_below(&out, "Claude", 360.);
    // The paperclip is the first 30-point control below the draft.
    let draft = texts(&out)
        .find(|t| t.galley.text() == request)
        .expect("draft text");
    let paperclip = egui::pos2(draft.pos.x + 15., row.y);
    let menu = click(&mut app, &ctx, size, paperclip);
    label_pos(&menu, "Commands");
    assert_eq!(app.desk.session().draft.text, request);
    assert!(app.desk.session().queue.is_empty() && app.jobs.is_empty());
    Ok(())
}

#[test]
fn model_picker_keeps_filter_mode_and_action_targets_separate() -> Result<()> {
    for scheme in [crate::store::Scheme::Dark, crate::store::Scheme::Light] {
        for size in [[520, 460], [790, 570], [1060, 730]] {
            let (_dir, mut app, ctx) = app()?;
            ctx.enable_accesskit();
            app.sidebar = false;
            app.desk.appearance.scheme = scheme;
            app.setup.info[0].models = ["Opus", "Sonnet"]
                .map(|name| model::Model {
                    id: name.to_lowercase(),
                    name: name.into(),
                    efforts: vec!["high".into()],
                    fast: Some("fast".into()),
                    ..Default::default()
                })
                .into();
            let s = app.desk.session_mut();
            s.order.profiles[0].model = "opus".into();
            s.draft.text = "Stay in the draft".into();
            let id = egui::Id::new("composer models");
            egui::Popup::open_id(&ctx, id);
            let menu = settled(&mut app, &ctx, size, 0.);
            let area = || ctx.memory(|m| m.area_rect(id)).unwrap();
            let bounds = area();
            assert!(ctx.content_rect().expand(1.).contains_rect(bounds));
            let done = button_pos(&menu, "Done");
            let fast = button_pos(&menu, "Fast");
            let edit = button_pos(&menu, "Macro");
            let separate = button_pos(&menu, "FreeHand");
            for at in [done, fast, edit, separate] {
                assert!(bounds.contains(at), "{at:?} outside {bounds:?}");
            }
            assert!(edit.x < fast.x && fast.x < done.x);
            assert!((label_pos(&menu, "CLI default").y - label_pos(&menu, "Default").y).abs() < 1.);
            let mark = button_pos(&menu, "Favorite · Sonnet");
            let menu = click(&mut app, &ctx, size, mark);
            assert!(app.desk.favorite_models[0].contains("sonnet"));
            assert_eq!(app.desk.session().order.profiles[0].model, "opus");
            let menu = click(&mut app, &ctx, size, button_pos(&menu, "Favorite models"));
            let only_favorite = button_pos(&menu, "Sonnet");
            assert!(only_favorite.y < mark.y);
            let menu = click(&mut app, &ctx, size, button_pos(&menu, "Favorite models"));
            let search = label_pos(&menu, "Search models…");
            click(&mut app, &ctx, size, search);
            let now = ctx.input(|i| i.time);
            let menu = frame(&mut app, &ctx, size, now + 0.1, typed("SON"));
            assert!(only_favorite.distance(button_pos(&menu, "Sonnet")) < 1.);
            let menu = click(&mut app, &ctx, size, separate);
            assert!(app.desk.freehand_models[0].contains("opus"));
            assert!(button_pos(&menu, "Macro").distance(edit) < 1.);
            let menu = click(&mut app, &ctx, size, fast);
            assert!(app.desk.session().order.profiles[0].fast);
            assert!(button_pos(&menu, "Done").distance(done) < 1.);
            assert!(bounds.min.distance(area().min) < 1.);
            click(&mut app, &ctx, size, done);
            assert!(!egui::Popup::is_id_open(&ctx, id));
            assert_eq!(app.desk.session().draft.text, "Stay in the draft");
        }
    }
    Ok(())
}

#[test]
fn a_saved_chat_can_turn_off_fast_when_an_alias_loses_support() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    let size = [1060, 730];
    app.setup.info[0].models.push(model::Model {
        id: "opus".into(),
        name: "Opus 5.6".into(),
        efforts: ["low", "medium", "high", "xhigh", "max"]
            .map(String::from)
            .to_vec(),
        ..Default::default()
    });
    let profile = &mut app.desk.session_mut().order.profiles[0];
    profile.model = "opus".into();
    profile.effort = "high".into();
    profile.fast = true;
    let check = |app: &App| {
        app.desk.session().order.profiles[0].check(
            Provider::Claude,
            &app.setup.info[0].models,
            false,
        )
    };
    assert!(check(&app).is_err());
    let out = settled(&mut app, &ctx, size, 0.);
    let button = label_below(&out, "Opus 5.6 · High · Fast", 360.);
    let menu = click(&mut app, &ctx, size, button);
    assert!(menu.shapes.iter().any(|s| matches!(&s.shape,
        egui::Shape::Text(t) if t.galley.text() == "Max"
        && s.clip_rect.contains_rect(egui::Rect::from_min_size(t.pos, t.galley.size()))
    )));
    let menu = click(&mut app, &ctx, size, label_pos(&menu, "Turn off Fast"));
    label_pos(&menu, "Opus 5.6");
    let profile = &app.desk.session().order.profiles[0];
    assert!(!profile.fast);
    assert_eq!((&*profile.model, &*profile.effort), ("opus", "high"));
    assert_eq!(check(&app)?, None);
    Ok(())
}
#[test]
fn freehand_switches_only_the_selected_model_and_its_context() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    let size = [1100, 720];
    app.setup.info[0].models.push(model::Model {
        id: "sonnet".into(),
        name: "Sonnet".into(),
        ..Default::default()
    });
    let s = app.desk.session_mut();
    s.threads[0].usage = model::Usage {
        used: Some(200),
        limit: Some(1000),
    };
    s.freehand_threads[0].usage = model::Usage {
        used: Some(300),
        limit: Some(1000),
    };
    egui::Popup::open_id(&ctx, chat::context_id());
    let out = settled(&mut app, &ctx, size, 0.);
    label_pos(&out, "200 / 1K tokens");
    // Only one of the two is open at a time.
    let menu = click(&mut app, &ctx, size, label_below(&out, "Claude", 360.));
    let target = label_pos(&menu, "FreeHand");
    let explanation = label_pos(&menu, "Separate conversation");
    assert!((explanation.y - target.y).abs() < 2. && explanation.x > target.x);
    assert!(!shows(&menu, chat::FREEHAND_HINT));
    frame(&mut app, &ctx, size, 0.5, hover(target));
    render(&mut app, &ctx, size, 1.5);
    let out = render(&mut app, &ctx, size, 1.7);
    assert!(shows(&out, chat::FREEHAND_HINT));
    let menu = click(&mut app, &ctx, size, target);
    assert!(app.desk.chat_order(app.desk.session()).freehand());
    assert!(app.desk.freehand_models[0].contains(""));
    assert!(app.desk.freehand_models[1].is_empty());
    label_pos(&menu, "70% left");
    label_pos(&menu, "Separate conversation");
    let menu = click(&mut app, &ctx, size, label_pos(&menu, "Sonnet"));
    assert!(!app.desk.chat_order(app.desk.session()).freehand());
    app.desk.freehand_models[0].insert("sonnet".into());
    let menu = click(&mut app, &ctx, size, label_pos(&menu, "CLI default"));
    assert!(app.desk.chat_order(app.desk.session()).freehand());
    let menu = click(&mut app, &ctx, size, label_pos(&menu, "FreeHand on"));
    assert!(app.desk.freehand_models[0].iter().eq(["sonnet"]));
    let out = click(&mut app, &ctx, size, label_pos(&menu, "Done"));
    label_pos(&out, "80% left");
    assert!(!shows(&out, "200 / 1K tokens"));
    let now = ctx.input(|i| i.time);
    let out = render(&mut app, &ctx, size, now + 0.1);
    let left = label_pos(&out, "80% left");
    let model = label_below(&out, "Claude", 360.);
    assert!(left.x < model.x && (left.y - model.y).abs() < 3.);
    Ok(())
}

#[test]
fn send_stays_inside_the_composer_at_narrow_and_wide_sizes() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    assert_eq!(colors().canvas, Color32::from_gray(10));
    assert_eq!(
        language_tile("rs"),
        Some(("Rs", colors().icon_amber, "Rust"))
    );
    assert_eq!(
        language_tile("mts"),
        Some(("TS", colors().icon_primary, "TypeScript"))
    );
    for (n, size) in [[790, 570], [1100, 720], [1640, 910]]
        .into_iter()
        .enumerate()
    {
        app.desk.session_mut().draft.text = "/mcp".into();
        for i in 0..3 {
            render(&mut app, &ctx, size, n as f64 + i as f64 * 0.1);
        }
        let out = render(&mut app, &ctx, size, n as f64 + 0.35);
        let picker = label_below(&out, "Claude", 350.);
        let send = out
            .shapes
            .iter()
            .find_map(|s| {
                if let egui::Shape::Rect(r) = &s.shape
                    && r.fill == colors().accent
                    && r.rect.size() == egui::vec2(32., 32.)
                {
                    assert!(s.clip_rect.contains_rect(r.rect));
                    Some(r.rect.center())
                } else {
                    None
                }
            })
            .expect("enabled send arrow");
        assert!(send.x > picker.x && (send.y - picker.y).abs() < 3.);
        click(&mut app, &ctx, size, send);
        assert!(matches!(app.dialog, Dialog::Terminal(_)));
        assert_eq!(app.desk.session().draft.text, "/mcp");
        app.dialog = Dialog::None;
    }
    Ok(())
}
#[test]
fn preview_marker_highlight_undo_discard_and_apply_preserve_the_source() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    let size = [790, 570];
    let original = image::RgbaImage::from_pixel(240, 140, image::Rgba([255; 4]));
    let path = media::store(&app.store.media, original.clone())?;
    app.desk.session_mut().draft.images.push(path.clone());
    for finish in ["Discard", "Apply"] {
        app.preview(&ctx, path.clone(), Some(0));
        loaded(&mut app, &ctx, &path, true)?;
        let now = ctx.input(|i| i.time);
        render(&mut app, &ctx, size, now + 0.1);
        let out = render(&mut app, &ctx, size, now + 0.25);
        // Every tool shows as soon as the picture opens.
        for name in ["Marker", "Highlight", "Erase", "Undo"] {
            label_pos(&out, name);
        }
        assert!(!app.paint.editor.as_ref().unwrap().editing);
        let centre = egui::pos2(395., 300.);
        click(&mut app, &ctx, size, label_pos(&out, "Marker"));
        assert!(app.paint.editor.as_ref().unwrap().editing);
        let out = click(&mut app, &ctx, size, centre);
        // Erasing a mark can be undone like drawing one.
        click(&mut app, &ctx, size, label_pos(&out, "Erase"));
        let out = click(&mut app, &ctx, size, centre);
        assert!(app.paint.editor.as_ref().unwrap().lines.is_empty());
        let out = click(&mut app, &ctx, size, label_pos(&out, "Undo"));
        assert_eq!(app.paint.editor.as_ref().unwrap().lines.len(), 1);
        let out = click(&mut app, &ctx, size, label_pos(&out, "Undo"));
        click(&mut app, &ctx, size, label_pos(&out, "Highlight"));
        let mark = centre + egui::vec2(80., 20.);
        click(&mut app, &ctx, size, mark);
        // Neither a stray click beside the picture nor Escape throws the mark away.
        click(&mut app, &ctx, size, egui::pos2(4., 300.));
        let now = ctx.input(|i| i.time);
        frame(&mut app, &ctx, size, now + 0.1, vec![key(Key::Escape)]);
        let out = render(&mut app, &ctx, size, now + 0.2);
        let picture = out
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Rect(r) if r.rect.size() == egui::vec2(480., 280.) => Some(r.rect),
                _ => None,
            })
            .expect("the picture at twice its size");
        assert!(label_pos(&out, "Apply").y > mark.y);
        click(&mut app, &ctx, size, label_pos(&out, finish));
        wait_while(&mut app, &ctx, |app| app.paint.busy());
        assert!(app.paint.editor.is_none());
        assert_eq!(media::load(&path)?, original);
        let saved = &app.desk.session().draft.images[0];
        if finish == "Discard" {
            assert_eq!(saved, &path);
        } else {
            assert_ne!(saved, &path);
            let result = media::load(saved)?;
            // Marker was undone. Only a translucent highlight remains.
            assert!(result.pixels().all(|p| p[1] > 150));
            let marked = result.enumerate_pixels().filter(|(_, _, p)| p[1] < 255);
            let (sum, n) = marked.fold((egui::Vec2::ZERO, 0.), |(sum, n), (x, y, _)| {
                (sum + egui::vec2(x as f32, y as f32), n + 1.)
            });
            let at = (mark - picture.min) / 2.;
            assert!((sum / n - at).length() < 1., "{:?} is not {at:?}", sum / n);
        }
    }
    Ok(())
}
#[test]
fn a_picture_that_loads_late_does_not_replace_a_newer_preview() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    let mut paths = Vec::new();
    for width in [30, 50] {
        paths.push(media::store(
            &app.store.media,
            image::RgbaImage::new(width, 20),
        )?);
        app.preview(&ctx, paths[paths.len() - 1].clone(), None);
    }
    // Only the loads below arrive, the older picture last.
    (app.tx, app.rx) = std::sync::mpsc::channel();
    for path in paths.iter().rev() {
        loaded(&mut app, &ctx, path, true)?;
    }
    label_pos(&settled(&mut app, &ctx, [790, 570], 0.), "50 × 20");
    Ok(())
}
#[test]
fn draft_pictures_have_a_limit_leave_one_by_one_and_finish_saving_before_sending() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    ctx.enable_accesskit();
    let size = [1130, 890];
    let mut images = Vec::new();
    for shade in 0..8 {
        let image = image::RgbaImage::from_pixel(4, 4, image::Rgba([shade; 4]));
        images.push(media::store(&app.store.media, image)?);
    }
    app.desk.session_mut().draft.images = images.clone();
    app.attach(&ctx, Some(images[0].clone()));
    assert!(app.notice.starts_with("Maximum of eight") && !app.paint.busy());
    let out = settled(&mut app, &ctx, size, 0.);
    let nodes = &out.platform_output.accesskit_update.as_ref().unwrap().nodes;
    let mut crosses = nodes
        .iter()
        .filter(|(_, node)| node.label() == Some("Remove image"))
        .filter_map(|(_, node)| node.bounds())
        .map(|b| egui::pos2((b.x0 + b.x1) as f32 * 0.5, (b.y0 + b.y1) as f32 * 0.5))
        .collect::<Vec<_>>();
    crosses.sort_by(|a, b| (a.y, a.x).partial_cmp(&(b.y, b.x)).unwrap());
    assert_eq!(crosses.len(), 8);
    click(&mut app, &ctx, size, crosses[2]);
    images.remove(2);
    assert_eq!(app.desk.session().draft.images, images);
    assert!(app.paint.editor.is_none());
    app.paint.reserve(0, None);
    app.focus_prompt = true;
    settled(&mut app, &ctx, size, 1.);
    frame(&mut app, &ctx, size, 1.2, vec![key(Key::Enter)]);
    assert!(app.notice.contains("still saving"), "{}", app.notice);
    assert_eq!(app.desk.session().draft.images, images);
    Ok(())
}
#[test]
fn pictures_load_only_from_the_session_folders_and_media() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let base = model::normalise(dir.path())?;
    let [root, media, private] = ["project", "media", "private"].map(|name| base.join(name));
    for dir in [&root, &media, &private] {
        std::fs::create_dir(dir)?;
        std::fs::write(dir.join("a.png"), "")?;
    }
    let check = |path: &Path| paint::checked_image(path, std::slice::from_ref(&root), &media);
    for dir in [&root, &media] {
        assert_eq!(check(&dir.join("a.png"))?, dir.join("a.png"));
        assert!(check(&dir.join("../private/a.png")).is_err());
    }
    assert!(check(&private.join("a.png")).is_err());
    Ok(())
}
#[test]
fn failed_edit_pauses_waiting_turns_in_every_overlapping_session() -> Result<()> {
    let (dir, mut app, ctx) = app()?;
    let root = dir.path().join("demo");
    let file = root.join("lib.rs");
    app.desk.session_mut().folders = vec![root];
    app.desk.new_session(true);
    for session in &mut app.desk.sessions {
        session.push(Pending::plain(session.order.clone(), "Check lib.rs"))?;
    }
    app.explorer
        .get_mut(&0)
        .unwrap()
        .saving
        .insert(file.clone());
    app.dispatch(&ctx);
    assert!(app.jobs.is_empty());
    assert!(
        app.desk
            .sessions
            .iter()
            .all(|s| !s.paused && s.queue.len() == 1)
    );
    app.desk.new_session(true);
    let other = app.desk.session_mut();
    other.folders = vec![dir.path().join("other")];
    other.push(Pending::plain(other.order.clone(), "Check main.rs"))?;
    app.tx
        .send(Message::Saved(0, file, Err("Changed on disk".into())))
        .unwrap();
    app.messages(&ctx);
    // Look before dispatch, which pauses a queue as well if its CLI is missing.
    let paused = app.desk.sessions.iter().map(|s| s.paused);
    assert_eq!(paused.collect::<Vec<_>>(), [true, true, false]);
    app.desk.session_mut().queue.clear();
    app.dispatch(&ctx);
    assert!(app.jobs.is_empty());
    assert!(app.desk.sessions[..2].iter().all(|s| s.queue.len() == 1));
    assert!(app.explorer[&0].saving.is_empty());
    assert!(app.notice.contains("lib.rs"));
    Ok(())
}
#[test]
fn reuse_index_but_isolate_drafts_and_ignore_obsolete_scans() -> Result<()> {
    let (dir, mut app, ctx) = app()?;
    let root = model::normalise(dir.path())?.join("demo");
    std::fs::create_dir(&root)?;
    let file = root.join("example.rs");
    std::fs::write(&file, "pub fn name() {}")?;
    let s = app.desk.session_mut();
    s.folders = vec![root.clone()];
    s.draft.text = "Unsent".into();
    let explorer = app.explorer.get_mut(&0).unwrap();
    explorer.workspace = workspace::scan(s.folders.clone());
    let mut doc = Document::open(file.clone(), &s.folders)?;
    doc.edit(|s| s.push_str(" // draft"));
    explorer.docs.push(doc);
    explorer.active = Some(0);
    let original = explorer.workspace.files.as_ptr();
    app.new_chat(&ctx, true);
    assert!(app.explorer[&0].workspace.files.is_empty());
    assert_eq!(app.explorer[&1].workspace.files.as_ptr(), original);
    assert!(app.explorer[&1].docs.is_empty());
    assert!(app.desk.session().draft.text.is_empty());
    app.tx
        .send(Message::Listed(0, 0, root.clone(), Ok(vec![])))?;
    app.messages(&ctx);
    assert!(!app.explorer[&0].workspace.children.contains_key(&root));
    app.activate(&ctx, 0);
    assert_eq!(app.desk.session().draft.text, "Unsent");
    assert!(app.explorer[&0].docs[0].dirty());
    assert_eq!(app.explorer[&0].workspace.files, [file]);
    Ok(())
}
#[test]
fn editor_actions_save_mention_and_discard_only_the_file_on_screen() -> Result<()> {
    let (dir, mut app, ctx) = app()?;
    ctx.enable_accesskit();
    let size = [1130, 890];
    let root = model::normalise(dir.path())?;
    app.desk.session_mut().folders = vec![root.clone()];
    let paths = ["a.txt", "b.txt", "c.txt"].map(|name| root.join(name));
    let ex = app.explorer.get_mut(&0).unwrap();
    for path in &paths {
        std::fs::write(path, "old")?;
        let mut doc = Document::open(path.clone(), std::slice::from_ref(&root))?;
        doc.edit(|s| s.push_str(" new"));
        ex.docs.push(doc);
    }
    ex.active = Some(0);
    let out = settled(&mut app, &ctx, size, 0.);
    click(&mut app, &ctx, size, button_pos(&out, "Ask in Chat"));
    assert_eq!(app.desk.session().draft.inputs(), [paths[0].clone()]);
    let save = vec![key_with(Key::S, true, command())];
    frame_at_scale(&mut app, &ctx, size, 1., save, 1., command());
    wait_while(&mut app, &ctx, |app| !app.explorer[&0].saving.is_empty());
    let saved = || {
        paths
            .each_ref()
            .map(|p| std::fs::read_to_string(p).unwrap())
    };
    assert_eq!(saved(), ["old new", "old", "old"]);

    // A save on its way to the disk cannot be discarded any more.
    let ex = app.explorer.get_mut(&0).unwrap();
    ex.docs[0].edit(|s| s.clear());
    ex.saving.insert(paths[0].clone());
    let out = settled(&mut app, &ctx, size, 1.1);
    let out = click(&mut app, &ctx, size, button_pos(&out, "Close file"));
    assert!(!shows(&out, "Discard") && app.explorer[&0].docs.len() == 3);
    app.explorer.get_mut(&0).unwrap().saving.clear();
    let out = click(&mut app, &ctx, size, button_pos(&out, "Close file"));
    let out = click(&mut app, &ctx, size, label_pos(&out, "Keep editing"));
    assert!(!shows(&out, "Discard") && app.explorer[&0].docs.len() == 3);
    let out = click(&mut app, &ctx, size, button_pos(&out, "Close file"));
    click(&mut app, &ctx, size, label_pos(&out, "Discard"));
    let ex = &app.explorer[&0];
    assert_eq!((ex.docs.len(), ex.active), (2, Some(0)));
    assert_eq!(
        (&ex.docs[0].path, ex.docs[0].text()),
        (&paths[1], "old new")
    );
    assert_eq!(saved(), ["old new", "old", "old"]);
    Ok(())
}
#[test]
fn a_file_changed_on_disk_reloads_unless_it_has_unsaved_edits() -> Result<()> {
    let (dir, mut app, ctx) = app()?;
    let size = [1130, 890];
    let root = model::normalise(dir.path())?.join("demo");
    std::fs::create_dir(&root)?;
    app.desk.session_mut().folders = vec![root.clone()];
    let paths = ["a.txt", "b.txt"].map(|name| root.join(name));
    let ex = app.explorer.get_mut(&0).unwrap();
    for path in &paths {
        std::fs::write(path, "old")?;
        ex.docs
            .push(Document::open(path.clone(), std::slice::from_ref(&root))?);
        std::fs::write(path, "theirs")?;
    }
    ex.docs[1].edit(|s| s.push_str(" mine"));
    ex.active = Some(1);
    app.refresh(&ctx, 0);
    wait_while(&mut app, &ctx, |app| {
        app.explorer[&0].docs[0].text() != "theirs"
    });
    assert_eq!(app.explorer[&0].docs[1].text(), "old mine");
    let out = settled(&mut app, &ctx, size, 0.);
    assert!(mentions(&out, "File changed on disk"));
    let save = vec![key_with(Key::S, true, command())];
    frame_at_scale(&mut app, &ctx, size, 1., save, 1., command());
    wait_while(&mut app, &ctx, |app| !app.explorer[&0].saving.is_empty());
    assert!(
        app.notice.contains("Could not save b.txt"),
        "{}",
        app.notice
    );
    assert_eq!(app.explorer[&0].docs[1].text(), "old mine");
    assert_eq!(std::fs::read_to_string(&paths[1])?, "theirs");
    Ok(())
}
#[test]
fn usage_tabs_and_frame_stay_in_place() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    app.dialog = Dialog::Stats;
    for (i, size) in [[790, 570], [1230, 690], [1520, 980]]
        .into_iter()
        .enumerate()
    {
        let t = i as f64 * 10.;
        let mut out = settled(&mut app, &ctx, size, t);
        let anchors = |frame: &egui::FullOutput| {
            [
                "Usage",
                "All providers",
                "Cost",
                "Tokens",
                "Limits",
                "Local history",
            ]
            .map(|s| label_pos(frame, s))
        };
        let origin = anchors(&out);
        for (caption, section) in [
            ("Cost", stats::Section::Cost),
            ("Limits", stats::Section::Limits),
            ("Local history", stats::Section::History),
            ("Tokens", stats::Section::Tokens),
        ] {
            out = click(&mut app, &ctx, size, label_pos(&out, caption));
            assert!(app.stats.section == section, "{caption}");
            assert_eq!(anchors(&out), origin, "moved on {caption} at {size:?}");
            let width = (size[0] as f32 - 80.).min(1080.);
            let height = (size[1] as f32 - 110.).min(780.);
            let frame = ctx
                .memory(|m| m.area_rect(egui::Id::new(("dialog", "Usage"))))
                .expect("usage area");
            assert!((frame.width() - width - 34.).abs() <= 2., "{frame:?}");
            assert!((frame.height() - height - 34.).abs() <= 2., "{frame:?}");
        }
    }
    Ok(())
}
#[test]
fn a_local_scan_skips_conversations_that_a_session_has_since_cleared() -> Result<()> {
    const CHILD: &str = "INITD_TEST_LOCAL_HISTORY";
    if std::env::var_os(CHILD).is_none() {
        let claude = tempfile::tempdir()?;
        let chats = claude.path().join("projects/demo");
        std::fs::create_dir_all(&chats)?;
        for id in ["cleared", "current", "freehand", "terminal"] {
            let row = serde_json::json!({
                "type":"assistant","sessionId":id,"timestamp":jiff::Timestamp::now().to_string(),
                "message":{"id":id,"model":"example","usage":{"input_tokens":40,"output_tokens":2}}
            });
            std::fs::write(chats.join(format!("{id}.jsonl")), row.to_string())?;
        }
        let child = std::process::Command::new(std::env::current_exe()?)
            .args([
                "--exact",
                "ui::tests::a_local_scan_skips_conversations_that_a_session_has_since_cleared",
            ])
            .env(CHILD, "1")
            .env("CLAUDE_CONFIG_DIR", claude.path())
            .output()?;
        // A run that finds no test of this name also succeeds.
        let said = String::from_utf8_lossy(&child.stdout);
        assert!(said.contains("1 passed"), "{said}");
        return Ok(());
    }
    let (dir, mut app, ctx) = app()?;
    let (p, size) = (Provider::Claude, [1230, 690]);
    let s = app.desk.session_mut();
    s.folders = vec![dir.path().to_owned()];
    for id in ["cleared", "current"] {
        s.clear_context(&s.order.clone());
        let said = vec![(p, Signal::Thread(id.into()))];
        Job::replay(Route::Single(p), said, Duration::ZERO, s, &ctx).end(p, s, &ctx);
    }
    s.thread_mut(p, true).id = Some("freehand".into());
    app.store.save(&mut app.desk)?;
    let mut app = restart(app)?;
    app.dialog = Dialog::Stats;
    app.stats.section = stats::Section::History;
    let out = settled(&mut app, &ctx, size, 0.);
    click(
        &mut app,
        &ctx,
        size,
        label_pos(&out, "Allow one Claude scan"),
    );
    let deadline = Instant::now() + Duration::from_secs(120);
    let scanned = loop {
        let found = texts(&render(&mut app, &ctx, size, 1.))
            .map(|t| t.galley.text())
            .find(|t| t.contains("files scanned"))
            .map(str::to_owned);
        if found.is_some() || Instant::now() > deadline {
            break found.unwrap_or_default();
        }
        thread::sleep(Duration::from_millis(10));
    };
    // Only the terminal's conversation is new to Usage.
    assert_eq!(scanned, "1 files scanned · 1 usage records · 0 skipped");
    Ok(())
}
#[test]
fn usage_periods_answer_to_the_shifted_digit() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    app.dialog = Dialog::Stats;
    // At this width only the current period is written out.
    let size = [1040, 690];
    render(&mut app, &ctx, size, 0.);
    let modifiers = command() | egui::Modifiers::SHIFT;
    // What egui-winit reports on a US keyboard: "!" is a key of its own, while
    // "@", "#" and "$" fall back to the physical digit.
    for (i, (key, physical, name)) in [
        (Key::Num3, Key::Num3, "30 days"),
        (Key::Exclamationmark, Key::Num1, "Past 24h"),
    ]
    .into_iter()
    .enumerate()
    {
        let press = egui::Event::Key {
            key,
            physical_key: Some(physical),
            pressed: true,
            repeat: false,
            modifiers,
        };
        let time = 0.1 * (i + 1) as f64;
        let out = frame_at_scale(&mut app, &ctx, size, time, vec![press], 1., modifiers);
        label_pos(&out, name);
    }
    Ok(())
}
#[test]
fn usage_keys_work_after_leaving_an_open_rate_editor() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    ctx.enable_accesskit();
    app.desk.session_mut().ledger.records = serde_json::from_value(serde_json::json!([{
        "at": jiff::Timestamp::now().as_second() - 60, "provider": "Codex", "fast": false,
        "ms": 900, "failed": false,
        "charges": [{"model": "gpt-test", "tokens": {
            "input": 900, "read": 0, "write": 0, "output": 90, "reasoning": 0
        }, "usd": null}],
    }]))?;
    app.dialog = Dialog::Stats;
    app.stats.section = stats::Section::Cost;
    let size = [1520, 1200];
    let out = settled(&mut app, &ctx, size, 0.);
    let model = button_pos(&out, "gpt-test · set a custom rate");
    let out = click(&mut app, &ctx, size, model);
    label_pos(&out, "Save rate");
    frame(&mut app, &ctx, size, 1., vec![key(Key::T)]);
    assert!(
        app.stats.section == stats::Section::Cost,
        "T left the editor"
    );
    click(&mut app, &ctx, size, label_pos(&out, "Limits"));
    assert!(app.stats.section == stats::Section::Limits);
    frame(&mut app, &ctx, size, 2., vec![key(Key::T)]);
    assert!(app.stats.section == stats::Section::Tokens, "T was ignored");
    Ok(())
}
fn provider_versions(app: &mut App) {
    for (p, installed, latest, count) in [
        (Provider::Claude, "2.1.351 (Claude Code)", "2.1.351", 14),
        (Provider::Codex, "codex-cli 0.177.4", "0.178.0", 12),
    ] {
        let i = p as usize;
        app.setup.info[i] = Installation {
            version: installed.into(),
            signed_in: true,
            models: vec![model::Model::default(); count],
            ..Default::default()
        };
        app.desk.news.channels[i].latest = latest.into();
        app.setup.versions[i] = VersionCheck::Checked(Instant::now());
    }
}

#[test]
fn providers_offer_only_confirmed_updates() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    let size = [790, 570];
    provider_versions(&mut app);
    app.dialog = Dialog::Setup;
    let out = settled(&mut app, &ctx, size, 0.);
    label_pos(&out, "Up to date");
    let updates = |out: &egui::FullOutput| {
        texts(out)
            .filter(|t| t.galley.text().starts_with("Update to "))
            .count()
    };
    assert_eq!(updates(&out), 1);
    click(&mut app, &ctx, size, label_pos(&out, "Update to 0.178.0…"));
    assert!(app.dialog == Dialog::Setup && app.setup.confirm_update == Some(Provider::Codex));
    // It asks on the page of the CLI, which says more about it.
    let out = settled(&mut app, &ctx, size, 1.);
    label_pos(&out, "Run updater");
    label_pos(&out, "0.178.0 is out");
    assert_eq!(updates(&out), 0);
    app.setup.info[1].version = "codex-cli 0.178.0".into();
    let invalid = render(&mut app, &ctx, size, 1.6);
    label_pos(&invalid, "Cancel");
    assert!(!shows(&invalid, "Run updater"));
    app.leave_page(&ctx);
    render(&mut app, &ctx, size, 1.7);
    assert!(app.setup.confirm_update.is_none());
    app.setup.info[1].version = "codex-cli 0.177.4".into();
    app.setup.versions[1] = VersionCheck::Checking;
    let pending = render(&mut app, &ctx, size, 1.8);
    label_pos(&pending, "Checking for updates…");
    assert_eq!(updates(&pending), 0);
    app.tx
        .send(Message::Versions(Provider::Codex, Err("offline".into())))
        .unwrap();
    let failed = render(&mut app, &ctx, size, 1.9);
    label_pos(&failed, "Couldn’t check for updates. Try again.");
    assert_eq!(updates(&failed), 0);
    app.tx
        .send(Message::Versions(Provider::Codex, Ok(None)))
        .unwrap();
    app.setup.info[1].version = "codex-cli 0.179.0-alpha.1".into();
    app.setup.info[0].version = "unknown".into();
    let other = render(&mut app, &ctx, size, 2.);
    label_pos(&other, "Ahead of latest");
    label_pos(&other, "Can’t compare versions");
    assert_eq!(updates(&other), 0);
    app.setup.versions[1] = VersionCheck::Checked(Instant::now() - Duration::from_secs(3601));
    app.setup.info[1].version = "codex-cli 0.177.4".into();
    assert!(!app.update_available(Provider::Codex));
    Ok(())
}

#[test]
fn idle_agents_focus_the_existing_draft_and_make_room_for_recent_work() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    let size = [790, 570];
    app.tab = Tab::Agents;
    app.sidebar = true;
    app.desk.session_mut().draft.text = "Keep this draft".into();
    let out = settled(&mut app, &ctx, size, 0.);
    let status = label_pos(&out, "No agents running");
    let chat = label_pos(&out, "Go to chat");
    assert!(status.x < 300. && status.y < chat.y);
    click(&mut app, &ctx, size, chat);
    assert!(ctx.memory(|m| m.has_focus(egui::Id::new(("prompt", app.desk.active)))));
    assert_eq!(app.desk.session().draft.text, "Keep this draft");
    assert!(app.jobs.is_empty() && app.desk.session().queue.is_empty());
    app.desk
        .session_mut()
        .subsessions
        .push_back(model::Subsession {
            provider: Provider::Codex,
            id: "test-task".into(),
            description: "Review cart totals".into(),
            status: "completed".into(),
        });
    let out = render(&mut app, &ctx, size, 0.7);
    let recent = label_pos(&out, "Recent in this session");
    assert!(label_pos(&out, "No agents running").y < recent.y);
    assert!(recent.y < label_pos(&out, "Review cart totals").y);
    label_pos(&out, "Codex · completed");
    assert!(!shows(&out, "Go to chat"));
    Ok(())
}

#[test]
fn flick_sidebar_opens_agents_and_peek_respects_reduced_motion() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    let size = [790, 570];
    let out = settled(&mut app, &ctx, size, 0.);
    let tail = out
        .shapes
        .iter()
        .find_map(|s| match &s.shape {
            egui::Shape::Mesh(mesh)
                if mesh.calc_bounds().right() < 40.
                    && mesh.vertices.iter().any(|v| v.color == colors().detail) =>
            {
                Some(mesh.calc_bounds().center())
            }
            _ => None,
        })
        .expect("Tail is visible in the left rail");
    click(&mut app, &ctx, size, tail);
    assert!(app.sidebar && app.tab == Tab::Agents);

    let ctx = Context::default();
    let picture = |time| {
        let out = ctx.run(
            egui::RawInput {
                time: Some(time),
                ..Default::default()
            },
            |ctx| {
                Flick::Working.draw(&ctx.debug_painter(), egui::pos2(16., 16.), 16.);
            },
        );
        let mesh = |s: &egui::epaint::ClippedShape| match &s.shape {
            egui::Shape::Mesh(m) => Some(m.vertices.clone()),
            _ => None,
        };
        let wait = out.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
        (out.shapes.iter().find_map(mesh).unwrap(), wait)
    };
    // It keeps still beside the dots, also in the status bar.
    let first = picture(0.1).0;
    for time in [0.2, 0.7, 1.3] {
        let (mesh, wait) = picture(time);
        assert!(mesh == first && wait > Duration::from_secs(60), "{wait:?}");
    }
    Ok(())
}

#[test]
fn dialogs_show_their_controls_and_close_at_minimum_size() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    ctx.enable_accesskit();
    let size = [790, 570];
    for (n, (dialog, heading, content)) in [
        (Dialog::Help, "Commands", "/permissions"),
        (Dialog::Setup, "Settings", "Release notes"),
        (Dialog::Schedule, "Automations", "Schedule draft"),
        (
            Dialog::Terminal("/mcp".into()),
            "Open in your terminal",
            "Your draft is unchanged. No message was sent.",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        app.dialog = dialog;
        let output = settled(&mut app, &ctx, size, n as f64);
        label_pos(&output, heading);
        label_pos(&output, content);
        let close = if heading == "Settings" {
            settings_close_pos(&output)
        } else {
            label_pos(&output, "Close")
        };
        click(&mut app, &ctx, size, close);
        assert!(app.dialog == Dialog::None, "{heading} did not close");
        assert!(app.jobs.is_empty());
    }
    Ok(())
}
#[test]
fn commands_do_not_spend_a_turn() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    for route in BOTH.map(Route::Single) {
        app.dialog = Dialog::None;
        let session = app.desk.session_mut();
        session.draft.text = "/mcp".into();
        session.order.route = route;
        app.submit(&ctx, false)?;
        assert!(app.dialog == Dialog::Terminal("/mcp".into()), "{route:?}");
        assert!(app.jobs.is_empty() && app.desk.session().history.is_empty());
        assert!(app.desk.session().queue.is_empty());
        assert_eq!(app.desk.session().draft.text, "/mcp");
        app.desk.session_mut().draft.text = "/plugins".into();
        app.submit(&ctx, false)?;
        assert!(app.dialog == Dialog::Plugins);
        assert!(app.jobs.is_empty() && app.desk.session().draft.text.is_empty());
    }
    Ok(())
}

#[test]
fn clean_marks_the_break_and_only_dims_the_cleared_conversation() -> Result<()> {
    let (dir, mut app, ctx) = app()?;
    let s = app.desk.session_mut();
    s.folders = vec![dir.path().to_owned()];
    s.order.route = Route::Single(Provider::Codex);
    s.threads[Provider::Codex as usize].id = Some("old".into());
    s.history.push(Entry::output("Claude", "Still active"));
    s.history.push(Entry::output("Codex", "Earlier reply"));
    s.draft.text = "/clean".into();
    app.submit(&ctx, false)?;
    assert_eq!(app.desk.session().history.len(), 2);
    app.dispatch(&ctx);
    let s = app.desk.session_mut();
    assert_eq!(s.history.len(), 3);
    assert_eq!(
        s.history[2].cleared_providers(),
        Some(s.order.route.providers())
    );
    s.history.push(Entry::output("Codex", "Fresh reply"));
    app.store.save(&mut app.desk)?;
    let mut app = restart(app)?;
    app.explorer.entry(0).or_default();
    for (i, size) in [[790, 570], [1360, 830]].into_iter().enumerate() {
        let out = settled(&mut app, &ctx, size, i as f64);
        let cut = label_pos(&out, "~~  Codex context cleared  ~~");
        assert!(label_pos(&out, "Earlier reply").y < cut.y);
        assert!(cut.y < label_pos(&out, "Fresh reply").y);
        let opacity = |text| {
            let t = texts(&out).find(|t| t.galley.text() == text).unwrap();
            t.galley.rows[0].visuals.mesh.vertices[0].color.a()
        };
        assert!((180..255).contains(&opacity("Earlier reply")));
        assert_eq!(opacity("Still active"), 255);
        assert_eq!(opacity("Fresh reply"), 255);
    }
    Ok(())
}

#[test]
fn clear_and_typed_settings_need_no_terminal_or_provider() -> Result<()> {
    let (dir, mut app, ctx) = app()?;
    let submit = |app: &mut App, text: &str| {
        app.desk.session_mut().draft.text = text.into();
        app.submit(&ctx, false)
    };
    app.desk.session_mut().folders = vec![dir.path().to_owned()];
    submit(&mut app, "/clear")?;
    assert!(app.notice.starts_with("No conversation"));
    assert!(app.desk.session().queue.is_empty() && app.desk.session().draft.text.is_empty());
    for route in BOTH.map(Route::Single) {
        let s = app.desk.session_mut();
        s.order.route = route;
        for thread in &mut s.threads {
            thread.id = Some("thread".into());
        }
        submit(&mut app, "/clear")?;
        assert!(app.dialog == Dialog::None && app.notice.is_empty());
        assert!(app.desk.session().draft.text.is_empty());
        assert_eq!(app.desk.session().queue.len(), 1);
        app.desk.session_mut().paused = true;
        app.dispatch(&ctx);
        let s = app.desk.session();
        assert!(s.has_context(&s.order));
        app.desk.session_mut().paused = false;
        app.dispatch(&ctx);
        let s = app.desk.session();
        assert!(s.queue.is_empty() && !s.interrupted && app.jobs.is_empty());
        assert!(s.title.is_empty() && s.history.last().unwrap().body.contains("context cleared"));
        for p in BOTH {
            let kept = s.threads[p as usize].id.is_some();
            assert_eq!(kept, route.provider() != p);
        }
    }
    assert_eq!(app.desk.session().history.len(), 2);

    let fails = |app: &mut App, text: &str| {
        let failed = submit(app, text).is_err();
        failed && app.desk.session().draft.text == text && app.desk.session().queue.is_empty()
    };
    app.setup.info[1].models = vec![model::Model {
        id: "large".into(),
        name: "Large".into(),
        efforts: vec!["high".into()],
        fast: Some("fast".into()),
        ..Default::default()
    }];
    for (cmd, popup) in [
        ("/model", "composer models"),
        ("/permissions", "composer permissions"),
    ] {
        submit(&mut app, cmd)?;
        assert!(egui::Popup::is_id_open(&ctx, egui::Id::new(popup)));
        assert!(app.desk.session().draft.text.is_empty() && app.desk.session().queue.is_empty());
    }
    for text in ["/model missing", "/effort high", "/fast on"] {
        assert!(fails(&mut app, text), "{text}");
    }
    for text in ["/model LARGE", "/effort high", "/fast", "/context"] {
        submit(&mut app, text)?;
        assert!(app.desk.session().draft.text.is_empty(), "{text}");
    }
    let s = app.desk.session();
    let profile = &s.order.profiles[1];
    assert_eq!(
        (
            profile.model.as_str(),
            profile.effort.as_str(),
            profile.fast
        ),
        ("large", "high", true)
    );
    assert_eq!(s.order.profiles[0], model::Profile::new(Provider::Claude));
    assert!(
        egui::Popup::is_id_open(&ctx, chat::context_id())
            && s.queue.is_empty()
            && app.dialog == Dialog::None
    );

    let first = app.desk.active;
    app.new_chat(&ctx, false);
    let second = app.desk.active;
    submit(&mut app, "/exit")?;
    assert_eq!(
        (app.desk.active, &app.desk.open_tabs),
        (first, &vec![first])
    );
    assert!(app.desk.sessions[second].draft.text.is_empty());
    Ok(())
}

#[test]
fn completions_edit_the_draft_without_submitting_or_changing_permissions() -> Result<()> {
    let (dir, mut app, ctx) = app()?;
    let size = [1100, 720];
    let file = dir.path().join("notes.md");
    app.desk.session_mut().folders = vec![dir.path().to_owned()];
    app.explorer.get_mut(&0).unwrap().workspace.files = vec![file.clone()];
    app.desk.session_mut().draft.text = "Read 🦊 @no".into();
    app.focus_prompt = true;
    render(&mut app, &ctx, size, 0.);
    render(&mut app, &ctx, size, 0.12);
    frame(&mut app, &ctx, size, 0.2, vec![key(Key::Enter)]);
    assert_eq!(app.desk.session().draft.text, "Read 🦊 @notes.md ");
    assert_eq!(app.desk.session().draft.inputs(), [file]);
    assert!(app.notice.is_empty() && app.desk.session().queue.is_empty());
    app.desk.session_mut().draft.text = "/permissions".into();
    app.submit(&ctx, false)?;
    let mode = app.desk.session().order.profiles[0].mode.clone();
    let out = settled(&mut app, &ctx, size, 0.3);
    let heading = label_pos(&out, "Permissions");
    let mode_text = label_pos(&out, "Ask first");
    assert!(mode_text.y > heading.y);
    let pos = egui::pos2(heading.x + 213., heading.y + 36.);
    click(&mut app, &ctx, size, pos);
    assert!(matches!(app.dialog, Dialog::Unsafe(Provider::Claude, _)));
    assert_eq!(app.desk.session().order.profiles[0].mode, mode);
    assert!(app.jobs.is_empty());
    Ok(())
}
#[test]
fn enter_sends_a_fully_typed_file_mention_unchanged() -> Result<()> {
    let (dir, mut app, ctx) = app()?;
    let size = [1100, 720];
    app.desk.session_mut().folders = vec![dir.path().to_owned()];
    // The index lists files in directory order, so a nested namesake can come first.
    app.explorer.get_mut(&0).unwrap().workspace.files = ["docs/README.md", "README.md"]
        .map(|p| dir.path().join(p))
        .into();
    app.desk.session_mut().draft.text = "Read @README.md".into();
    app.focus_prompt = true;
    render(&mut app, &ctx, size, 0.);
    render(&mut app, &ctx, size, 0.12);
    frame(&mut app, &ctx, size, 0.2, vec![key(Key::Enter)]);
    assert_eq!(app.desk.session().draft.text, "Read @README.md");
    // No provider is installed here, so sending says so.
    assert!(app.notice.contains("CLI unavailable"));
    Ok(())
}
#[test]
fn escape_dismisses_completions_and_keeps_the_composer_focused() -> Result<()> {
    let (dir, mut app, ctx) = app()?;
    let size = [1100, 720];
    app.desk.session_mut().folders = vec![dir.path().to_owned()];
    app.explorer.get_mut(&0).unwrap().workspace.files = vec![dir.path().join("notes.md")];
    app.desk.session_mut().draft.text = "Read @no".into();
    app.focus_prompt = true;
    settled(&mut app, &ctx, size, 0.);
    label_pos(&render(&mut app, &ctx, size, 0.15), "@notes.md");
    frame(&mut app, &ctx, size, 0.2, vec![key(Key::Escape)]);
    let out = render(&mut app, &ctx, size, 0.3);
    assert!(ctx.memory(|m| m.has_focus(egui::Id::new(("prompt", 0usize)))));
    assert!(!shows(&out, "@notes.md"));
    // Enter now sends the text as typed. No provider is installed here.
    frame(&mut app, &ctx, size, 0.4, vec![key(Key::Enter)]);
    assert_eq!(app.desk.session().draft.text, "Read @no");
    assert!(app.notice.contains("CLI unavailable"));
    Ok(())
}
#[test]
fn shift_enter_adds_a_line_and_waiting_prompts_are_rows() -> Result<()> {
    let (dir, mut app, ctx) = app()?;
    let size = [790, 570];
    app.desk.session_mut().folders = vec![dir.path().to_owned()];
    app.desk.session_mut().draft.text = "one".into();
    app.focus_prompt = true;
    settled(&mut app, &ctx, size, 0.);
    let shift = egui::Modifiers::SHIFT;
    let enter = key_with(Key::Enter, true, shift);
    frame_at_scale(&mut app, &ctx, size, 0.2, vec![enter], 1., shift);
    assert_eq!(app.desk.session().draft.text, "one\n");
    assert!(app.notice.is_empty() && app.desk.session().queue.is_empty());
    // Enter alone still sends. No provider is installed here, so it says so.
    frame(&mut app, &ctx, size, 0.3, vec![key(Key::Enter)]);
    assert!(app.notice.contains("CLI unavailable"));
    assert_eq!(app.desk.session().draft.text, "one\n");

    let s = app.desk.session_mut();
    s.paused = true;
    for text in ["First waiting prompt", "Second\nwaiting prompt", "Third"] {
        s.queue.push_back(Pending::plain(s.order.clone(), text));
    }
    let out = settled(&mut app, &ctx, size, 0.4);
    let first = label_pos(&out, "First waiting prompt");
    let second = label_pos(&out, "Second waiting prompt");
    assert!(second.y - first.y >= 32.);
    // Each row reads at the chat's own text size, not a smaller caption.
    let text = texts(&out)
        .find(|t| t.galley.text() == "First waiting prompt")
        .expect("the first waiting prompt");
    let font = text.galley.job.sections[0].format.font_id.size;
    assert_eq!(font, app.desk.appearance.chat_size as f32);
    Ok(())
}

#[test]
fn a_running_queue_has_no_pause_and_a_held_one_resumes() -> Result<()> {
    let (dir, mut app, ctx) = app()?;
    let size = [1240, 800];
    let p = Provider::Claude;
    let s = app.desk.session_mut();
    s.folders = vec![dir.path().to_owned()];
    s.order.route = Route::Single(p);
    s.queue
        .push_back(Pending::plain(s.order.clone(), "Run the cart tests again"));
    running(&mut app, &ctx, p, working(), 5);
    let out = settled(&mut app, &ctx, size, 0.);
    assert!(shows(&out, "Run the cart tests again"));
    for caption in ["Pause", "Queue paused", "Send now", "Resume queue"] {
        assert!(!shows(&out, caption), "{caption}");
    }
    // Stop, a failure or a restart holds the queue until the user goes on.
    app.desk.session_mut().paused = true;
    let out = settled(&mut app, &ctx, size, 0.2);
    assert!(!shows(&out, "Pause"));
    label_pos(&out, "Queue paused");
    click(&mut app, &ctx, size, label_pos(&out, "Send now"));
    let s = app.desk.session();
    assert!(!s.paused && s.queue.len() == 1);

    // With nothing waiting there is nothing to resume, except automations.
    app.jobs.clear();
    let s = app.desk.session_mut();
    s.interrupted = false;
    s.paused = true;
    let task = s.queue.pop_front().unwrap();
    let session = s.id.clone();
    let out = settled(&mut app, &ctx, size, 0.6);
    for caption in ["Queue paused", "Automations paused", "Send now"] {
        assert!(!shows(&out, caption), "{caption}");
    }
    assert!(!app.prompt_must_wait());
    let schedule = Schedule {
        session,
        task,
        ..schedule_for(app.desk.session(), &Local::now())
    };
    app.desk.schedules.push(schedule);
    let out = settled(&mut app, &ctx, size, 0.8);
    label_pos(&out, "Automations paused");
    click(&mut app, &ctx, size, label_pos(&out, "Resume"));
    assert!(!app.desk.session().paused);
    Ok(())
}

// What a provider says during a turn: four steps, one of them failed, and
// then it waits for the model.
// Hand over a stored picture as if the background had read it.
fn loaded(app: &mut App, ctx: &Context, path: &Path, full: bool) -> Result<()> {
    let image = Ok(media::load(path)?);
    app.paint
        .loaded(ctx, path.to_owned(), full, image, &mut app.notice);
    Ok(())
}
fn asked(author: impl Into<String>, text: impl Into<String>) -> Entry {
    let mut entry = Entry::output(author, text);
    entry.input = true;
    entry
}
// Give the active session a turn that began `secs` ago and has said this much.
fn running(app: &mut App, ctx: &Context, p: Provider, said: Vec<Signal>, secs: u64) {
    let said = said.into_iter().map(|signal| (p, signal)).collect();
    let s = app.desk.session_mut();
    let job = Job::replay(Route::Single(p), said, Duration::from_secs(secs), s, ctx);
    app.jobs.insert(app.desk.active, job);
}
fn steerable(app: &App) -> bool {
    app.jobs
        .get(&0)
        .is_some_and(|j| j.steer_target(app.desk.session()).is_some())
}
fn working() -> Vec<Signal> {
    let step = |id: &str, doing: &str, done: &str, detail: &str, failed: bool, output: &str| {
        let update = StepUpdate {
            id: id.into(),
            doing: doing.into(),
            done: done.into(),
            detail: detail.into(),
            ..Default::default()
        };
        let result = StepUpdate {
            id: id.into(),
            result: Some((failed, output.into())),
            ..Default::default()
        };
        [Signal::Step(update), Signal::Step(result)]
    };
    let failure = "test cart::free_shipping_boundary ... FAILED\n\nassertion `left == right` failed\n  left: 499\n right: 0";
    let mut said = [
        step("1", "Reading cart.rs", "Read cart.rs", "", false, ""),
        step("2", "Editing cart.rs", "Edited cart.rs", "", false, ""),
        step(
            "3",
            "Running the cart tests",
            "Ran the cart tests",
            "cargo test cart",
            true,
            failure,
        ),
        step("4", "Editing tests.rs", "Edited tests.rs", "", false, ""),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>();
    said.push(Signal::Activity("Requesting the next response".into()));
    said
}

#[test]
fn a_running_turn_lists_its_steps_and_the_reply_keeps_their_names() -> Result<()> {
    for p in BOTH {
        let (dir, mut app, ctx) = app()?;
        let size = [790, 570];
        let s = app.desk.session_mut();
        s.folders = vec![dir.path().to_owned()];
        s.order.route = Route::Single(p);
        let author = format!("You · {}", p.name());
        s.history.push(asked(author, "Check cart totals"));
        running(&mut app, &ctx, p, working(), 72);
        let out = settled(&mut app, &ctx, size, 0.);
        let at = |out: &egui::FullOutput, text: &str| label_pos(out, text).y;
        // The step list starts open. Its command and output start closed.
        label_pos(&out, "Ran the cart tests");
        assert!(!shows(&out, "cargo test cart") && !mentions(&out, "free_shipping_boundary"));
        let out = click(&mut app, &ctx, size, label_pos(&out, "1 failed"));
        assert!(!shows(&out, "Ran the cart tests") && !mentions(&out, "last activity"));
        let out = click(&mut app, &ctx, size, label_pos(&out, "1 failed"));
        let ran = label_pos(&out, "Ran the cart tests");
        assert!(at(&out, "Read cart.rs") < at(&out, "Edited cart.rs"));
        assert!(at(&out, "Edited cart.rs") < ran.y);
        // The clock shares a single line with the current action and errors.
        assert!(at(&out, "Edited tests.rs") < at(&out, "Requesting the next response"));
        let clock = texts(&out)
            .find(|t| t.galley.text().starts_with("1m 1") && t.galley.text().ends_with('s'))
            .expect("No clock for the running turn");
        assert!((at(&out, "Requesting the next response") - at(&out, "1 failed")).abs() < 2.);
        assert_eq!(clock.galley.job.sections[0].format.font_id.size, 12.);

        // A step opens to what it ran and what came back.
        click(&mut app, &ctx, size, ran);
        let out = render(&mut app, &ctx, size, ctx.input(|i| i.time) + 0.12);
        let ran = at(&out, "cargo test cart");
        assert!(at(&out, "Ran the cart tests") < ran);
        // Full output can push later rows below the fold. Closing restores them.
        let folded = click(&mut app, &ctx, size, label_pos(&out, "Ran the cart tests"));
        assert!(at(&folded, "Ran the cart tests") < at(&folded, "Edited tests.rs"));
        assert!(mentions(&out, "free_shipping_boundary"));

        let mut job = app.jobs.remove(&0).unwrap();
        let s = app.desk.session_mut();
        assert!(job.end(p, s, &ctx));
        let work = s.history.last().unwrap().work.clone().unwrap();
        assert!(work.secs >= 72);
        assert_eq!(work.steps.len(), 4);
        assert_eq!(work.steps[2], (true, "Ran the cart tests".to_owned()));
        let out = settled(&mut app, &ctx, size, 1.3);
        label_pos(&out, "1 failed");
        let summary = format!("4 steps · {}", model::span(work.secs));
        let out = click(&mut app, &ctx, size, label_pos(&out, &summary));
        label_pos(&out, "Edited tests.rs");
    }
    Ok(())
}

#[test]
fn the_send_button_stops_a_running_turn() -> Result<()> {
    let (dir, mut app, ctx) = app()?;
    let size = [790, 570];
    let p = Provider::Claude;
    let s = app.desk.session_mut();
    s.folders = vec![dir.path().to_owned()];
    s.order.route = Route::Single(p);
    running(&mut app, &ctx, p, working(), 5);
    let out = settled(&mut app, &ctx, size, 0.);
    // The status line keeps no Stop of its own.
    assert!(!shows(&out, "Stop"));
    let square = out
        .shapes
        .iter()
        .find_map(|s| match &s.shape {
            egui::Shape::Rect(r)
                if r.fill == colors().on_accent && (r.rect.width() - 10.).abs() < 0.01 =>
            {
                Some(r.rect.center())
            }
            _ => None,
        })
        .expect("No stop square on the send button");
    assert!(!app.jobs[&0].stopping());
    click(&mut app, &ctx, size, square);
    assert!(app.jobs[&0].stopping());
    Ok(())
}

#[test]
fn a_notice_floats_above_the_composer_without_moving_it() -> Result<()> {
    let (dir, mut app, ctx) = app()?;
    let size = [1240, 800];
    app.desk.session_mut().folders = vec![dir.path().to_owned()];
    app.sidebar = false;
    let hint = "Ask anything. @ files, / skills and commands";
    let before = label_pos(&settled(&mut app, &ctx, size, 0.), hint);
    app.notice = "A turn is running. Press Ctrl+Enter to queue this prompt.".into();
    // The popover measures itself on its first frame.
    let out = settled(&mut app, &ctx, size, 0.2);
    assert_eq!(label_pos(&out, hint), before);
    assert!(label_pos(&out, &app.notice).y < before.y);
    Ok(())
}

fn questionnaire(app: &mut App, ctx: &Context, p: Provider) {
    use provider::interaction::{Question, Request};
    let options = (1..=12).map(|zone| serde_json::json!({
        "label": format!("Zone {zone}"),
        "description": "Include deliveries to this zone when calculating the new shipping rate."
    })).collect::<Vec<_>>();
    let questions = Question::parse(p, &serde_json::json!([{
        "id": "delivery",
        "question": "Which delivery zones should qualify for free shipping when the order reaches the new threshold, including any discounts applied at checkout?",
        "options": options
    }])).unwrap();
    app.desk.session_mut().order.route = Route::Single(p);
    let ask = Signal::Ask(Request::questionnaire(questions));
    running(app, ctx, p, vec![ask], 0);
}

#[test]
fn questionnaire_uses_the_chat_column_and_resizes_with_it() -> Result<()> {
    for p in BOTH {
        let (_dir, mut app, ctx) = app()?;
        app.sidebar = false;
        questionnaire(&mut app, &ctx, p);
        let title = format!("{} needs your answer", p.name());
        for (i, size) in [[790, 570], [1360, 1000]].into_iter().enumerate() {
            let time = i as f64;
            let out = settled(&mut app, &ctx, size, time);
            assert!(out.shapes.iter().any(|s| matches!(&s.shape,egui::Shape::Rect(r)
                if r.rect.size()==egui::vec2(32.,32.) && r.fill==colors().accent && s.clip_rect.contains_rect(r.rect))),
                "Stop must remain visible alongside the question at {size:?}");
            let top = label_pos(&out, &title).y;
            let bottom = label_pos(&out, "Send answers").y;
            let height = bottom - top;
            assert!(height < size[1] as f32 * 0.5, "{size:?}: {height}");
            if i == 0 {
                assert!(height > size[1] as f32 * 0.5 - 100.);
            } else {
                // All twelve choices fit without scrolling at desktop size.
                for zone in 1..=12 {
                    let choice = label_pos(&out, &format!("Zone {zone}"));
                    assert!(choice.y > top && choice.y < bottom);
                }
            }
            let text = texts(&out)
                .find(|t| t.galley.text().starts_with("Which delivery"))
                .unwrap();
            // Both tool strips are the same width, with chat centered between them.
            let column = size[0] as f32 - 2. * text.pos.x;
            assert!(text.galley.size().x > column * 0.9);
            if i == 1 {
                let out = click(&mut app, &ctx, size, label_pos(&out, "Zone 1"));
                let point = label_pos(&out, "Zone 2");
                let events = scroll(point, egui::vec2(0., -800.));
                frame(&mut app, &ctx, size, time + 0.5, events);
                let out = render(&mut app, &ctx, size, time + 0.8);
                label_pos(&out, "Zone 12");
                assert_eq!(label_pos(&out, "Send answers").y, bottom);
                click(&mut app, &ctx, size, label_pos(&out, "Send answers"));
                assert!(app.jobs[&0].sides[p as usize].requests.is_empty());
            }
        }
    }
    Ok(())
}

#[cfg(unix)]
#[test]
fn narrow_questions_are_actionable_and_leave_the_next_prompt_alone() -> Result<()> {
    use crate::engine::tests::{Fixture, wait_for};
    let f = Fixture::new()?;
    for p in BOTH {
        let (_dir, mut app, ctx) = app()?;
        let size = [790, 570];
        let route = Route::Single(p);
        let session = app.desk.session_mut();
        session.folders = vec![f.root.clone()];
        session.order.route = route;
        session.draft.text = "Follow up later".into();
        session
            .history
            .push(Entry::output("You", "Review the changes."));
        let mut job = f.launch(session, route, "question", &ctx)?;
        assert!(!wait_for(&mut job, session, &ctx, |j| !j.sides
            [p as usize]
            .requests
            .is_empty())?);
        app.jobs.insert(0, job);
        render(&mut app, &ctx, size, 0.);
        let mut out = render(&mut app, &ctx, size, 0.5);
        if p == Provider::Claude {
            out = click(&mut app, &ctx, size, label_pos(&out, "Src"));
        }
        out = click(&mut app, &ctx, size, label_pos(&out, "Tests"));
        // The next frame would take in the end of the reply.
        let send = label_pos(&out, "Send answers");
        tap(&mut app, &ctx, size, send, egui::PointerButton::Primary);
        let mut job = app.jobs.remove(&0).unwrap();
        let s = app.desk.session_mut();
        assert!(wait_for(&mut job, s, &ctx, |_| false)?);
        assert_eq!(s.history.last().unwrap().body, "question");
        assert_eq!(s.draft.text, "Follow up later");
        assert!(s.queue.is_empty());
    }
    Ok(())
}

#[cfg(unix)]
#[test]
fn allow_for_this_run_says_what_it_covers_and_only_that_click_grants_it() -> Result<()> {
    use crate::engine::tests::{Fixture, wait_for};
    let f = Fixture::new()?;
    let size = [790, 570];
    for (p, covers, last) in [
        (
            Provider::Claude,
            "Bash(cargo test:*)",
            "Approve plan and exit plan mode",
        ),
        (
            Provider::Codex,
            "the exact command cargo test --locked",
            "Allow once",
        ),
    ] {
        let (_dir, mut app, ctx) = app()?;
        let s = app.desk.session_mut();
        s.folders = vec![f.root.clone()];
        let mut job = f.launch(s, Route::Single(p), "run-grant", &ctx)?;
        // The stand-in checks what each click sends.
        for (button, offered) in [
            ("Allow once", true),
            ("Allow for this run", true),
            (last, false),
        ] {
            let s = app.desk.session_mut();
            let asked = |j: &Job| !j.sides[p as usize].requests.is_empty();
            assert!(!wait_for(&mut job, s, &ctx, asked)?, "{:?}", s.history);
            app.jobs.insert(0, job);
            let now = ctx.input(|i| i.time);
            render(&mut app, &ctx, size, now + 0.1);
            let out = settled(&mut app, &ctx, size, now + 0.5);
            let line = format!(
                "Allow for this run covers {covers} until {} and its background work finish.",
                p.name()
            );
            assert_eq!(shows(&out, &line), offered, "{button}");
            assert_eq!(shows(&out, "Allow for this run"), offered, "{button}");
            // Only Claude is told why.
            let told = mentions(&out, "what to change");
            assert_eq!(told, p == Provider::Claude);
            // The next frame would take in what the agent does then.
            let at = label_pos(&out, button);
            tap(&mut app, &ctx, size, at, egui::PointerButton::Primary);
            job = app.jobs.remove(&0).unwrap();
        }
        let s = app.desk.session_mut();
        assert!(wait_for(&mut job, s, &ctx, |_| false)?);
        // An approved plan stays above the reply.
        let kept = ["Run the tests.\n\nrun-grant", "run-grant"][p as usize];
        assert_eq!(s.history.last().unwrap().body, kept);
    }
    Ok(())
}

#[test]
fn a_repeated_click_allows_one_request_and_leaves_the_next_to_read() -> Result<()> {
    let size = [790, 570];
    let run = "Allow for this run";
    let plan = "Approve plan and exit plan mode";
    for (first, next, action) in [
        (run, run, "Allow once"),
        // The wider button reaches the place of the first.
        (run, plan, plan),
        ("Allow once", "Allow once", "Allow once"),
    ] {
        let (_dir, mut app, ctx) = app()?;
        let p = Provider::Claude;
        let numbers = std::cell::Cell::new(1);
        let asked = ["Allow once", action].map(|action| {
            let mut ask = provider::interaction::Request::questionnaire(vec![]);
            ask.id = numbers.replace(numbers.get() + 1);
            ask.action = action;
            ask.covers = (action != plan).then(|| "Bash(cargo test:*)".into());
            Signal::Ask(ask)
        });
        running(&mut app, &ctx, p, asked.into(), 0);
        settled(&mut app, &ctx, size, 0.2);
        let out = settled(&mut app, &ctx, size, 0.7);
        let button = label_pos(&out, first);
        for _ in 0..4 {
            tap(&mut app, &ctx, size, button, egui::PointerButton::Primary);
            // A click lands on what the frame before it drew.
            let now = ctx.input(|i| i.time);
            render(&mut app, &ctx, size, now + 0.05);
            let left = &app.jobs[&0].sides[p as usize].requests;
            assert_eq!(left.len(), 1, "{first}, then {next}");
        }
        let out = settled(&mut app, &ctx, size, 2.);
        click(&mut app, &ctx, size, label_pos(&out, next));
        assert!(app.jobs[&0].sides[p as usize].requests.is_empty());
    }
    Ok(())
}

/// The first is answered, taken back by its agent or in the way of the other agent's request.
#[test]
fn a_request_in_the_place_of_another_takes_no_click_at_first() -> Result<()> {
    let size = [790, 570];
    let numbers = std::cell::Cell::new(1);
    let ask = || {
        let mut ask = provider::interaction::Request::questionnaire(vec![]);
        ask.id = numbers.replace(numbers.get() + 1);
        ask.action = "Allow once";
        Signal::Ask(ask)
    };
    let [claude, codex] = BOTH;
    for (n, wait) in [(0, 0.05), (1, 0.), (2, 0.), (2, 0.2)] {
        let (_dir, mut app, ctx) = app()?;
        let other = if n == 2 { codex } else { claude };
        running(&mut app, &ctx, other, vec![ask()], 0);
        settled(&mut app, &ctx, size, 0.1);
        if n == 2 {
            let job = app.jobs.remove(&0).unwrap();
            app.background_jobs.insert((0, codex), job);
            running(&mut app, &ctx, claude, vec![ask()], 0);
        } else {
            running(&mut app, &ctx, claude, vec![ask(), ask()], 0);
        }
        let left = |app: &App| {
            let jobs = app.jobs.values().chain(app.background_jobs.values());
            let asked = jobs.flat_map(|job| job.sides.iter().map(|side| side.requests.len()));
            asked.sum::<usize>()
        };
        settled(&mut app, &ctx, size, 1.);
        let out = settled(&mut app, &ctx, size, 2.);
        assert_eq!(left(&app), 2);
        if n == 0 {
            click(&mut app, &ctx, size, label_pos(&out, "Allow once"));
        } else {
            let job = app.jobs.get_mut(&0).unwrap();
            job.sides[claude as usize].requests.pop_front();
        }
        let now = ctx.input(|i| i.time);
        let out = render(&mut app, &ctx, size, now + 0.01);
        let button = label_pos(&out, "Allow once");
        render(&mut app, &ctx, size, now + 0.02 + wait);
        click(&mut app, &ctx, size, button);
        assert_eq!(left(&app), 1, "{n}: nobody has read it");
        let now = ctx.input(|i| i.time);
        let out = settled(&mut app, &ctx, size, now + 0.3);
        click(&mut app, &ctx, size, label_pos(&out, "Allow once"));
        assert_eq!(left(&app), 0, "{n}");
    }
    Ok(())
}

#[cfg(unix)]
#[test]
fn async_choices_survive_the_turn_and_only_draft_the_reply() -> Result<()> {
    use crate::engine::tests::{Fixture, wait_for};
    let f = Fixture::new()?;
    let (_dir, mut app, ctx) = app()?;
    let session = app.desk.session_mut();
    session.folders = vec![f.root.clone()];
    let mut job = f.launch(session, Route::Single(Provider::Codex), "async", &ctx)?;
    assert!(wait_for(&mut job, session, &ctx, |_| false)?);
    let size = [790, 570];
    render(&mut app, &ctx, size, 0.);
    let out = render(&mut app, &ctx, size, 0.2);
    click(&mut app, &ctx, size, label_pos(&out, "Tests"));
    let s = app.desk.session();
    assert_eq!(s.draft.text, "Which folder?\nTests");
    assert_eq!(s.order.route, Route::Single(Provider::Codex));
    assert!(s.queue.is_empty() && app.jobs.is_empty());
    Ok(())
}

#[test]
fn macro_is_an_explicit_provider_model_snapshot_and_commands_skip_it() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    let s = app.desk.session_mut();
    s.folders = vec!["project".into()];
    s.order.route = Route::Single(Provider::Codex);
    for profile in &mut s.order.profiles {
        profile.model = "chosen".into();
    }
    app.open_macro(Provider::Codex);
    app.macro_form = MacroForm {
        text: "Check the examples.".into(),
        enabled: true,
    };
    app.save_macro(&ctx, Provider::Codex, "chosen");
    let s = app.desk.session_mut();
    for text in ["  a", "b\n"] {
        s.push(Pending::plain(s.order.clone(), text))?;
    }
    let mut batch = s.take_turn().unwrap();
    assert_eq!(batch.for_provider(Provider::Claude).text, "  a");
    assert_eq!(s.queue.front().unwrap().draft.text, "b\n");
    assert_eq!(
        batch.for_provider(Provider::Codex).text,
        "Check the examples.\n\n  a"
    );
    assert_eq!(
        batch.macros(),
        vec![(Provider::Codex, "Check the examples.".to_owned())]
    );
    // A guest's macro is listed with the question too.
    let mut asked = batch.clone();
    asked.order.route = Route::Single(Provider::Claude);
    asked.draft.peer = Some((Provider::Codex, String::new()));
    assert_eq!(asked.macros(), batch.macros());
    app.desk.new_session(true);
    app.open_macro(Provider::Claude);
    assert!(app.macro_form.text.is_empty());
    app.open_macro(Provider::Codex);
    assert!(!app.macro_form.enabled);
    assert_eq!(app.macro_form.text, "Check the examples.");
    app.macro_form.text = "Changed".into();
    app.save_macro(&ctx, Provider::Codex, "chosen");
    assert!(
        batch
            .for_provider(Provider::Codex)
            .text
            .starts_with("Check the examples.")
    );
    batch.draft.text = "/custom-skill".into();
    assert!(batch.macros().is_empty());
    assert_eq!(batch.for_provider(Provider::Codex).text, "/custom-skill");
    batch.order.compact = true;
    batch.draft.text.clear();
    assert!(batch.for_provider(Provider::Codex).text.is_empty());
    Ok(())
}
#[test]
#[cfg(unix)]
fn waiting_prompts_run_separately_after_a_running_turn_in_the_selected_session() -> Result<()> {
    let fixture = crate::engine::tests::Fixture::new()?;
    for p in BOTH {
        let (_dir, mut app, ctx) = app()?;
        app.setup.info = fixture.providers.clone();
        let s = app.desk.session_mut();
        s.folders = vec![fixture.root.clone()];
        s.order.route = Route::Single(p);
        s.draft.text = "initial".into();
        app.submit(&ctx, false)?;
        app.dispatch(&ctx);
        assert!(app.jobs.contains_key(&0));
        for text in ["  two", "three\n"] {
            app.desk.session_mut().draft.text = text.into();
            app.submit(&ctx, true)?;
        }
        assert_eq!(app.desk.session().queue.len(), 2);
        app.desk.new_session(true);
        let timeout = Instant::now() + Duration::from_secs(120);
        while !app.jobs.is_empty() || !app.desk.sessions[0].queue.is_empty() {
            app.dispatch(&ctx);
            assert!(Instant::now() < timeout, "Queue stalled");
            thread::sleep(Duration::from_millis(5));
        }
        let old = &app.desk.sessions[0];
        let answers = old
            .history
            .iter()
            .filter(|e| !e.input)
            .map(|e| e.body.as_str())
            .collect::<Vec<_>>();
        assert_eq!(answers, ["initial", "  two", "three\n"]);
        assert!(old.history.iter().all(|e| e.sent.is_some()), "{p:?}");
        assert_eq!(app.desk.active, 1);
        assert!(app.desk.session().history.is_empty());
        assert_eq!(app.desk.session().folders, old.folders);
    }
    Ok(())
}
fn schedule_for(s: &model::Session, now: &Local) -> Schedule {
    Schedule {
        worktrees: vec![],
        session: s.id.clone(),
        task: Pending::plain(s.order.clone(), "scheduled"),
        hour: now.hour() as u32,
        minute: now.minute() as u32,
        repeat: model::Repeat::WeekdaysOnly(false),
        enabled: true,
        last_day: None,
        status: String::new(),
    }
}

#[test]
fn timer_persists_one_occurrence_and_does_not_mix_with_pending_work() -> Result<()> {
    let (dir, mut app, ctx) = app()?;
    let now = Local::now();
    app.desk.session_mut().folders = vec![dir.path().to_owned()];
    let mut schedule = schedule_for(app.desk.session(), &now);
    let mut second = schedule.clone();
    second.task.draft.text = "must be skipped".into();
    app.desk.schedules = vec![schedule.clone(), second];
    app.timers(&ctx, &now);
    app.save_due(&ctx);
    app.store.finish(&mut app.desk)?;
    // App::drop saves again. Reopen the timer's checkpoint before shutdown.
    let checkpoint = dir.path().join("checkpoint");
    std::fs::create_dir(&checkpoint)?;
    std::fs::copy(
        app.store.dir.join("sessions.json"),
        checkpoint.join("sessions.json"),
    )?;
    let mut restored = open(checkpoint)?;
    let desk = &restored.desk;
    // So that it gets no tools that need someone to watch.
    schedule.task.order.scheduled = true;
    assert_eq!(desk.session().queue, [schedule.task]);
    assert!(desk.session().paused);
    assert!(desk.schedules[0].status.ends_with("Queued"));
    assert!(desk.schedules[1].status.contains("Skipped"));
    for saved in &desk.schedules {
        assert_eq!(saved.last_day, Some(crate::model::schedule_day(now.date())));
    }
    restored.desk.session_mut().queue.clear();
    restored.desk.session_mut().paused = false;
    restored.timers(&ctx, &now);
    assert!(restored.desk.session().queue.is_empty());
    Ok(())
}

#[test]
fn unrestricted_or_orphaned_automations_never_run() -> Result<()> {
    for p in BOTH {
        let (dir, mut app, ctx) = app()?;
        let now = Local::now();
        let session = app.desk.session_mut();
        session.folders = vec![dir.path().to_owned()];
        session.order.route = Route::Single(p);
        let mut unrestricted = schedule_for(session, &now);
        unrestricted.task.order.profiles[p as usize].mode = p.modes().last().unwrap().0.into();
        let mut orphan = schedule_for(session, &now);
        orphan.session = "gone".into();
        app.desk.schedules = vec![unrestricted, orphan];
        app.timers(&ctx, &now);
        assert!(app.desk.session().queue.is_empty());
        let after = &app.desk.schedules;
        assert!(after[0].status.ends_with("Skipped · unrestricted access"));
        assert!(after[0].enabled && !after[1].enabled);
    }
    Ok(())
}

#[test]
fn automation_moved_later_runs_at_its_new_time_today() -> Result<()> {
    let (dir, mut app, ctx) = app()?;
    app.desk.session_mut().folders = vec![model::normalise(dir.path())?];
    // Rendering also checks the real clock. Stay clear of the current hour.
    let real = Local::now();
    let hours = [2, 4, 6].map(|n| (real.hour() + n) % 24);
    let at = |hour| real.date().at(hour, 30, 0, 0).in_tz("UTC");
    let run = |app: &mut App, hour| -> Result<usize> {
        app.timers(&ctx, &at(hour)?);
        let queues = app.desk.sessions.iter_mut().map(|s| &mut s.queue);
        Ok(queues.map(|q| q.drain(..).count()).sum())
    };
    let mut schedule = schedule_for(app.desk.session(), &at(hours[0])?);
    schedule.minute = 30;
    app.desk.schedules = vec![schedule];
    assert_eq!(run(&mut app, hours[0])?, 1);

    app.dialog = Dialog::Schedule;
    app.schedule.saved = true;
    let size = [790, 570];
    let press = |app: &mut App, caption: &str| {
        let time = ctx.input(|i| i.time) + 1.;
        render(app, &ctx, size, time);
        let out = render(app, &ctx, size, time + 0.3);
        click(app, &ctx, size, label_pos(&out, caption));
    };
    press(&mut app, &format!("{:02}:30 · Daily", hours[0]));
    press(&mut app, &format!("{:02}", hours[0]));
    let time = ctx.input(|i| i.time) + 0.1;
    let typed = egui::Event::Text(hours[1].to_string());
    frame(&mut app, &ctx, size, time, vec![typed]);
    press(&mut app, "Done");
    assert_eq!(app.desk.schedules[0].hour, hours[1] as u32);
    assert_eq!(run(&mut app, hours[1])?, 1);

    // The same edit can also move the automation to a session of its own.
    let folders = app.desk.session().folders.clone();
    let target = model::Session::new(folders, Route::Single(Provider::Claude));
    let mut schedule = app.desk.schedules[0].clone();
    schedule.session = target.id.clone();
    schedule.hour = hours[2] as u32;
    let change = automation::Change {
        index: Some(0),
        schedule,
        target,
        isolated: vec![],
    };
    app.install_automation(&ctx, change);
    assert_eq!(run(&mut app, hours[2])?, 1);
    // One run per occurrence still holds.
    app.tick = 0;
    assert_eq!(run(&mut app, hours[2])?, 0);
    Ok(())
}

#[test]
#[ignore = "Measure local layout and storage with a long, synthetic transcript"]
fn long_session() -> Result<()> {
    let (dir, mut app, ctx) = app()?;
    let session = app.desk.session_mut();
    session.folders.push(dir.path().to_owned());
    session.title = "Synthetic session".into();
    let message = "A paragraph of ordinary text for measuring layout and storage. ".repeat(24);
    for n in 0..5_000 {
        session.history.push(asked("You", format!("Question {n}")));
        session
            .history
            .push(Entry::output("Claude", format!("Answer {n}\n{message}")));
    }
    assert!(app.save_now());
    let size = [1240, 800];
    for i in 0..6 {
        render(&mut app, &ctx, size, i as f64);
    }
    let mut measurements = vec![];
    for i in 0..80 {
        app.desk.session_mut().draft.text.push('a');
        let start = Instant::now();
        let out = render(&mut app, &ctx, size, 6.0 + i as f64 / 60.);
        let shapes = ctx.tessellate(out.shapes, out.pixels_per_point);
        measurements.push(start.elapsed());
        assert!(shapes.len() < 1500);
    }
    measurements.sort();
    let start = Instant::now();
    assert!(app.save_now());
    let saved = start.elapsed();
    println!(
        "5,000 turns · CPU layout + tessellation · median {:?} · p95 {:?} · draft save {:?} · {} bytes",
        measurements[40],
        measurements[75],
        saved,
        app.store.dir.join("sessions.json").metadata()?.len()
    );
    assert!(app.store.dir.join("sessions.json").metadata()?.len() < 4096);
    assert_eq!(app.show_history[&0], 60);
    // Keep a large editor and the same long conversation on screen together.
    let path = dir.path().join("sample.rs");
    let source = "pub fn cost(count: i32) -> i32 { count * 2 }\n".repeat(40_000);
    std::fs::write(&path, &source)?;
    let doc = Document::open(path, &[model::normalise(dir.path())?])?;
    let ex = app.explorer.get_mut(&0).unwrap();
    ex.docs.push(doc);
    ex.active = Some(0);
    measurements.clear();
    for i in 0..44 {
        app.desk.session_mut().draft.text.push('a');
        let start = Instant::now();
        let out = render(&mut app, &ctx, size, 10. + i as f64 / 60.);
        let shapes = ctx.tessellate(out.shapes, out.pixels_per_point);
        if i >= 4 {
            measurements.push(start.elapsed());
        }
        assert!(shapes.len() < 1500);
    }
    measurements.sort();
    println!(
        "With {} byte file · median {:?} · p95 {:?}",
        source.len(),
        measurements[20],
        measurements[37]
    );
    Ok(())
}
#[test]
#[ignore = "Write offscreen previews to the ignored build directory"]
fn previews() -> Result<()> {
    let (dir, mut app, ctx) = app()?;
    std::fs::create_dir_all("build")?;
    let mut textures = HashMap::new();
    let mut time = 0.;
    let mut written = std::collections::HashSet::new();
    let mut draw = |app: &mut App, name: &str, size: [u32; 2]| -> Result<()> {
        ensure!(
            written.insert(name.to_owned()),
            "Duplicate preview name {name}"
        );
        // These do not build on each other.
        if name.starts_with("slider-")
            && std::env::var("INITD_SHOTS").is_ok_and(|v| !v.split(',').any(|s| s == name))
        {
            return Ok(());
        }
        let scale = if name.starts_with("plugins")
            || name.starts_with("loose-")
            || name.starts_with("slider")
            || name.starts_with("tooltip")
            || name.starts_with("emoji")
            || name.starts_with("dialog-")
            || name.starts_with("agent-")
            || matches!(
                name,
                "demo" | "stacks-retina" | "collaboration" | "group-dark" | "group-light"
            ) {
            2.
        } else {
            1.
        };
        let expected = match name {
            "automation-picker" => Some("Done"),
            "commands" => Some("Commands"),
            "freehand-tooltip" => Some(chat::FREEHAND_HINT),
            "commit-tree" => Some("Merge cart totals"),
            "commit-details" => Some("diff --git a/src/cart.ts b/src/cart.ts"),
            "review-count" => Some("+2 −0"),
            "review" | "review-light" | "review-small" => Some("+++ b/src/cart.ts"),
            "review-long" => Some("+++ b/src/shipping/rates/international-express.ts"),
            "info-closed" => None,
            _ if name.starts_with("info-") => Some("+6"),
            _ if name.starts_with("text-files") => Some("cart.rsshop/src"),
            _ => None,
        };
        let deadline = Instant::now() + Duration::from_secs(120);
        let mut marker = None;
        let activity = name.starts_with("code-activity");
        let mut picture = None;
        for pass in 0.. {
            time += if name.starts_with("tooltip-") {
                tooltips::step(name, pass)
            } else {
                dialogs::step(app, &ctx, name, pass)
            };
            let modifiers = if ["shortcuts", "jump-links", "jump-keys"]
                .iter()
                .any(|n| name.starts_with(n))
            {
                command()
            } else {
                egui::Modifiers::NONE
            };
            let events = if name == "polish-hover" {
                hover(egui::pos2(300., 465.))
            } else if pass == 0 && name.starts_with("tabs-hover") {
                let x = if name.ends_with("dark") { 60. } else { 560. };
                hover(egui::pos2(x, 18.))
            } else if pass == 1 && name.starts_with("lines") {
                vec![key_with(Key::ArrowDown, true, egui::Modifiers::SHIFT); 3]
            } else if pass == 1 && name.starts_with("recall") {
                vec![key(Key::ArrowUp)]
            } else if name.starts_with("find") && matches!(pass, 1 | 2) {
                [typed("shipping"), vec![key(Key::Enter)]][pass - 1].clone()
            } else if name.starts_with("text-") && pass == 1 {
                typed("ship")
            } else if name == "text-chat-light" && pass == 2 {
                vec![key(Key::Enter)]
            } else if name.starts_with("search") && pass == 1 {
                typed(["ship", "@ship"][usize::from(name.contains("mention"))])
            } else if name.starts_with("reorder-") {
                reorder::held(&ctx, pass)
            } else if let Some(at) = marker {
                let mut events = hover(at);
                if name.starts_with("lines") && matches!(pass, 3 | 4) {
                    events.push(pointer(at, egui::PointerButton::Secondary, pass == 3));
                }
                if (activity || matches!(name, "automation-picker" | "find-write"))
                    && matches!(pass, 3 | 4)
                {
                    events.push(primary(at, pass == 3));
                }
                events
            } else {
                vec![]
            };
            let out = if name.starts_with("drop") {
                compose::files(app, &ctx, size, &["shot.png".into()], false)
            } else {
                let events = events.into_iter().chain(picture.take()).collect();
                frame_at_scale(app, &ctx, size, time, events, scale, modifiers)
            };
            if name.starts_with("lines") && pass == 2 {
                marker = Some(compose::line_at(&out, "export function"));
            }
            if activity && pass == 2 {
                marker = Some(label_pos(&out, "Index activity"));
            }
            #[cfg(any(windows, target_os = "macos"))]
            if name.starts_with("jump-links") && pass == 2 {
                marker = Some(jump::links::at(&out, "://"));
            }
            if name == "find-write" && pass == 2 {
                marker = Some(label_pos(&out, "Write"));
            }
            if name.starts_with("tooltip-") {
                marker = tooltips::next(name, pass, &out);
            }
            if name == "automation-picker" && pass == 2 {
                marker = Some(label_pos(&out, "09:00 · Weekdays"));
            }
            if name == "freehand-tooltip" {
                marker = (pass == 2).then(|| label_pos(&out, "FreeHand on"));
            }
            #[cfg(any(windows, target_os = "macos"))]
            if name.starts_with("tabs-setting") && pass == 2 {
                marker = Some(label_pos(&out, "Stay awake while agents work"));
            }
            if name.starts_with("chapters") && marker.is_none() {
                marker = chat_transcript::chapter_marks(&out).get(3).copied();
            }
            let missing = expected.filter(|text| !shows(&out, text));
            for (id, delta) in out.textures_delta.set {
                let ImageData::Color(img) = delta.image;
                if let Some([x, y]) = delta.pos {
                    let dst: &mut ColorImage = textures.get_mut(&id).unwrap();
                    for j in 0..img.height() {
                        for k in 0..img.width() {
                            dst[(x + k, y + j)] = img[(k, j)];
                        }
                    }
                } else {
                    textures.insert(id, (*img).clone());
                }
            }
            // The app asks its renderer for a picture of the window.
            let asked = out.viewport_output.values().flat_map(|v| &v.commands);
            let asked = asked.filter_map(|command| match command {
                egui::ViewportCommand::Screenshot(which) => Some(which.clone()),
                _ => None,
            });
            for user_data in asked {
                let shapes = ctx.tessellate(out.shapes.clone(), out.pixels_per_point);
                let window = paint(size, &textures, shapes, out.pixels_per_point);
                let wide = [window.width() as usize, window.height() as usize];
                picture = Some(egui::Event::Screenshot {
                    viewport_id: egui::ViewportId::ROOT,
                    user_data,
                    image: ColorImage::from_rgb(wide, &window).into(),
                });
            }
            if name.starts_with("stacks") && pass < 12 {
                thread::sleep(Duration::from_millis(12));
                continue;
            }
            if pass < 3.max(dialogs::last(name))
                || (name.starts_with("reorder-") && pass < 6)
                || (name.starts_with("tooltip-") && pass < tooltips::LAST)
                || ((activity
                    || name == "automation-picker"
                    || ["find", "lines", "jump-links", "recall"]
                        .iter()
                        .any(|n| name.starts_with(n)))
                    && pass < 8)
                || ((name == "freehand-tooltip"
                    || name.starts_with("tabs-hover")
                    || name.starts_with("plugins")
                    || name.starts_with("settings")
                    || name.starts_with("tabs-setting"))
                    && pass < 12)
            {
                continue;
            }
            if let Some(text) = missing {
                ensure!(
                    Instant::now() < deadline,
                    "Preview timed out waiting for {text}"
                );
                thread::sleep(Duration::from_millis(20));
                continue;
            }
            if name == "narrow"
                || std::env::var("INITD_SHOTS").map_or(true, |v| v.split(',').any(|s| s == name))
            {
                let shapes = ctx.tessellate(out.shapes, out.pixels_per_point);
                paint(size, &textures, shapes, out.pixels_per_point)
                    .save(format!("build/{name}.png"))?;
            }
            break;
        }
        Ok(())
    };
    if std::env::var("INITD_SHOTS").is_ok_and(|s| s.starts_with("code-stats")) {
        app.dialog = Dialog::Stats;
        app.stats.show_code_usage();
        draw(&mut app, "code-stats-empty", [790, 570])?;
        app.store.code_usage.preview();
        draw(&mut app, "code-stats", [1220, 870])?;
        app.desk.appearance.scheme = crate::store::Scheme::Light;
        draw(&mut app, "code-stats-light", [1220, 870])?;
        return draw(&mut app, "code-stats-small", [790, 570]);
    }
    if std::env::var("INITD_SHOTS")
        .as_deref()
        .is_ok_and(|v| v.starts_with("code-"))
    {
        let root = model::normalise(Path::new(env!("CARGO_MANIFEST_DIR")))?;
        app.desk.session_mut().folders = vec![root.clone()];
        let ex = app.explorer.get_mut(&0).unwrap();
        ex.docs.push(Document::open(
            root.join("src/store.rs"),
            std::slice::from_ref(&root),
        )?);
        ex.active = Some(0);
        app.explore_code(crate::intelligence::Mode::Callers, "start_autosave".into());
        draw(&mut app, "code-start", [790, 570])?;
        let service = crate::intelligence::Service::start(vec![root], ctx.clone())?;
        let deadline = Instant::now() + Duration::from_secs(45);
        while service.snapshot().0.is_none() {
            ensure!(Instant::now() < deadline, "index timeout");
            thread::sleep(Duration::from_millis(20));
        }
        app.explorer.get_mut(&0).unwrap().code.service = Some(service);
        draw(&mut app, "code-callers", [1120, 760])?;
        #[cfg(any(windows, target_os = "macos"))]
        {
            // Exercise the real read-only handler with local test requests.
            let service = app
                .explorer
                .get_mut(&0)
                .unwrap()
                .code
                .service
                .as_mut()
                .unwrap();
            service.share(true);
            for (provider, mode, symbol) in [
                (Provider::Claude, "definitions", "start_autosave"),
                (Provider::Codex, "callers", "open_palette"),
                (Provider::Claude, "impact", "save_due"),
                (Provider::Codex, "callers", "start_autosave"),
            ] {
                service.sharing.as_ref().unwrap().grant(provider)
                    .answer(serde_json::json!({"name":"explore_code", "arguments":{"mode":mode, "symbol":symbol}}))
                    .map_err(anyhow::Error::msg)?;
            }
            service.share(false);
            let size = [1120, 760];
            draw(&mut app, "code-activity", size)?;
        }
        app.explore_code(crate::intelligence::Mode::Definitions, "autosave".into());
        app.desk.appearance.scheme = crate::store::Scheme::Light;
        draw(&mut app, "code-symbols", [790, 570])?;
        let size = [790, 570];
        draw(&mut app, "code-activity-light", size)?;
        return Ok(());
    }
    if std::env::var("INITD_SHOTS").is_ok_and(|s| s.starts_with("turns")) {
        return turns::previews(&mut draw);
    }
    if std::env::var("INITD_SHOTS").is_ok_and(|s| s.starts_with("dialog-")) {
        return dialogs::previews(&mut draw);
    }
    if std::env::var("INITD_SHOTS").is_ok_and(|s| s.starts_with("agent-")) {
        return agent_bar::previews(&mut draw);
    }
    if std::env::var("INITD_SHOTS").is_ok_and(|s| s.starts_with("dots")) {
        return running_signs::previews(&mut draw);
    }
    if std::env::var("INITD_SHOTS").is_ok_and(|s| s.starts_with("page-")) {
        return pages::pictures();
    }
    if std::env::var("INITD_SHOTS").as_deref() == Ok("learning") {
        app.dialog = Dialog::Learning;
        return draw(&mut app, "learning", [790, 570]);
    }
    if matches!(
        std::env::var("INITD_SHOTS").as_deref(),
        Ok("automation" | "saved-automations" | "automation-picker")
    ) {
        chat_transcript::collaboration(&mut app, Path::new("Projects"));
        app.desk.session_mut().draft.text =
            "Review yesterday’s changes in web and api. Flag any shipping rules that disagree."
                .into();
        app.schedule.selection.days = model::Repeat::WEEKDAYS;
        app.dialog = Dialog::Schedule;
        if std::env::var("INITD_SHOTS").as_deref() == Ok("saved-automations") {
            let mut first = schedule_for(app.desk.session(), &Local::now());
            first.task.draft = app.desk.session().draft.clone();
            first.repeat = model::Repeat::WeekdaysOnly(true);
            first.hour = 9;
            first.minute = 0;
            let mut second = first.clone();
            second.repeat = model::Repeat::WeekdaysOnly(false);
            second.enabled = false;
            second.hour = 16;
            second.task.order.route = Route::Single(Provider::Codex);
            second.task.draft.text =
                "Summarize open questions before tomorrow’s release review.".into();
            app.desk.schedules = vec![first, second];
            app.schedule.saved = true;
            return draw(&mut app, "saved-automations", [970, 690]);
        }
        if std::env::var("INITD_SHOTS").as_deref() == Ok("automation-picker") {
            app.schedule
                .selection
                .worktrees
                .push(app.desk.session().folders[0].clone());
            app.schedule.source = Some((
                app.desk.session().id.clone(),
                app.desk.session().folders.clone(),
            ));
            app.schedule.selection.folders = app.desk.session().folders.clone();
            return draw(&mut app, "automation-picker", [970, 690]);
        }
        return draw(&mut app, "automation", [970, 690]);
    }
    if std::env::var("INITD_SHOTS").is_ok_and(|v| v.starts_with("group-")) {
        use crate::store::Scheme;
        let root = model::normalise(dir.path())?.join("Storefront");
        std::fs::create_dir(&root)?;
        let file = root.join("checkout.ts");
        std::fs::write(
            &file,
            r#"const FREE_FROM = 5_000;
const DELIVERY = 499;

type Cart = {
  subtotal: number;
  discount: number;
};

export function shipping(cart: Cart) {
  const net = cart.subtotal - cart.discount;
  return net >= FREE_FROM ? 0 : DELIVERY;
}

export function total(cart: Cart) {
  return cart.subtotal
    - cart.discount
    + shipping(cart);
}
"#,
        )?;
        app.sidebar = false;
        for info in &mut app.setup.info {
            info.signed_in = true;
            info.exe = root.join("preview-cli");
        }
        let s = app.desk.session_mut();
        ctx.data_mut(|d| {
            d.insert_persisted(
                egui::Id::new("chat"),
                egui::containers::panel::PanelState {
                    rect: egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(685., 800.)),
                },
            )
        });
        s.title = "Cart".into();
        s.folders = vec![root];
        s.order.route = Route::Single(Provider::Claude);
        for (p, question, answer) in [
            (
                Provider::Claude,
                "@Claude Fix free shipping when a coupon drops the total below €50.",
                "Checkout checked the original subtotal. I changed `shipping` to use the **discounted subtotal**.",
            ),
            (
                Provider::Codex,
                "@Codex Verify the coupon case and the cutoff.",
                "A €55 cart with a €10 coupon now pays **€4.99** for shipping. All three checks pass.\n\n| After discounts | Shipping |\n|---|---|\n| €45.00 | €4.99 |\n| €49.99 | €4.99 |\n| €50.00 | Free |",
            ),
        ] {
            let ask = asked(format!("You · {}", p.name()), question);
            s.history.extend([ask, Entry::output(p.name(), answer)]);
        }
        s.draft.text = "@Claude Add these cases to the test suite.".into();
        let ex = app.explorer.get_mut(&0).unwrap();
        ex.workspace = workspace::scan(s.folders.clone());
        ex.docs.push(Document::open(file, &s.folders)?);
        ex.active = Some(0);
        for (name, scheme) in [("group-dark", Scheme::Dark), ("group-light", Scheme::Light)] {
            app.desk.appearance.scheme = scheme;
            draw(&mut app, name, [1240, 800])?;
        }
        return Ok(());
    }
    #[cfg(unix)]
    if std::env::var("INITD_SHOTS").is_ok_and(|v| v.starts_with("plugins")) {
        return plugins::pictures(&ctx, &mut draw);
    }
    if std::env::var("INITD_SHOTS").is_ok_and(|v| v.starts_with("settings-")) {
        return preferences::pictures(&ctx, &mut draw);
    }
    if std::env::var("INITD_SHOTS").is_ok_and(|v| v.starts_with("tabs-")) {
        use crate::store::Scheme;
        let titles = [
            "Free shipping after a coupon drops the total below the threshold",
            "Cart totals",
            "Refunds",
            "Release notes",
            "Tea catalogue",
            "Discount rules",
        ];
        app.desk.sessions.clear();
        for title in titles {
            let folders = vec![PathBuf::from("/Projects/storefront")];
            let mut s = model::Session::new(folders, Route::Single(Provider::Claude));
            s.title = title.into();
            s.history = vec![
                asked("You · Claude", format!("Check {title}.")),
                Entry::output("Claude", "Shipping now uses the discounted subtotal."),
            ];
            app.desk.sessions.push(s);
        }
        app.desk.open_tabs = (0..titles.len()).collect();
        questionnaire(&mut app, &ctx, Provider::Claude);
        app.desk.active = 1;
        running(&mut app, &ctx, Provider::Codex, working(), 12);
        app.desk.sessions[2].unread = Some(false);
        app.desk.sessions[2].background[0] = true;
        app.desk.sessions[3].unread = Some(true);
        let root = model::normalise(dir.path())?;
        std::fs::write(root.join("rules.md"), "Free from 50")?;
        let mut doc = Document::open(root.join("rules.md"), &[root])?;
        doc.edit(|s| s.push('.'));
        app.explorer.entry(4).or_default().docs.push(doc);
        app.desk.active = 5;
        app.tab = Tab::Sessions;
        app.sidebar = true;
        let schemes = [("dark", Scheme::Dark), ("light", Scheme::Light)];
        for (name, scheme) in schemes {
            app.desk.appearance.scheme = scheme;
            app.dialog = Dialog::None;
            draw(&mut app, &format!("tabs-{name}"), [1430, 640])?;
            draw(&mut app, &format!("tabs-narrow-{name}"), [790, 570])?;
            app.dialog = Dialog::Chat;
            draw(&mut app, &format!("tabs-setting-{name}"), [790, 900])?;
        }
        app.dialog = Dialog::None;
        for (name, scheme) in schemes {
            app.desk.appearance.scheme = scheme;
            draw(&mut app, &format!("tabs-hover-{name}"), [1430, 640])?;
        }
        let ex = app.explorer.remove(&4).unwrap();
        app.explorer.insert(5, ex).unwrap();
        app.explorer.get_mut(&5).unwrap().active = Some(0);
        app.closed = vec![(4, None)];
        app.desk.open_tabs.remove(4);
        for (name, scheme) in schemes {
            app.desk.appearance.scheme = scheme;
            draw(&mut app, &format!("shortcuts-tabs-{name}"), [1430, 640])?;
            draw(
                &mut app,
                &format!("shortcuts-tabs-narrow-{name}"),
                [790, 570],
            )?;
        }
        return Ok(());
    }
    if std::env::var("INITD_SHOTS").is_ok_and(|v| v.starts_with("reorder-")) {
        return reorder::shots(&ctx, &mut draw);
    }
    if std::env::var("INITD_SHOTS").is_ok_and(|v| v.starts_with("keys-")) {
        use crate::store::Scheme;
        let p = Provider::Claude;
        app.desk.session_mut().draft.text = "Then update the shipping guide.".into();
        for approval in [true, false] {
            for (name, scheme) in [("dark", Scheme::Dark), ("light", Scheme::Light)] {
                app.desk.appearance.scheme = scheme;
                for (kind, size) in [("", [1130, 740]), ("small-", [790, 570])] {
                    let what = if approval { "approval" } else { "question" };
                    let name = format!("keys-{what}-{kind}{name}");
                    questionnaire(&mut app, &ctx, p);
                    draw(&mut app, &format!("unfocused-{name}"), size)?;
                    let requests = &mut app.jobs.get_mut(&0).unwrap().sides[0].requests;
                    if approval {
                        let command = "cargo test --locked --manifest-path services/checkout/Cargo.toml --test cart_totals -- free_shipping_boundary mixed_currency_orders";
                        let ask = &mut requests[0];
                        ask.questions.clear();
                        ask.detail = format!("Bash\n{{\n  \"command\": \"{command}\"\n}}");
                        ask.action = "Allow once";
                        ask.covers = Some(format!("Bash({command}:*)"));
                    }
                    app.focus_request = true;
                    draw(&mut app, &name, size)?;
                    draw(&mut app, &format!("shortcuts-{name}"), size)?;
                }
            }
        }
        return Ok(());
    }
    if std::env::var("INITD_SHOTS").is_ok_and(|v| v.starts_with("slider-")) {
        return slider::shots(&ctx, &mut draw);
    }
    #[cfg(unix)]
    if std::env::var("INITD_SHOTS").is_ok_and(|v| v.starts_with("loose-")) {
        return loose::shots(&ctx, &mut draw);
    }
    if std::env::var("INITD_SHOTS").is_ok_and(|v| v.starts_with("tooltip-")) {
        return tooltips::shots(&ctx, &mut draw);
    }
    if std::env::var("INITD_SHOTS").is_ok_and(|v| v.starts_with("emoji-")) {
        return emoji::shots(&mut draw);
    }
    if std::env::var("INITD_SHOTS").is_ok_and(|v| v.starts_with("jump-")) {
        return jump::shots(&mut draw);
    }
    #[cfg(unix)]
    if std::env::var("INITD_SHOTS").is_ok_and(|v| v.starts_with("commits-")) {
        return commit_files::shots(&mut draw);
    }
    if std::env::var("INITD_SHOTS").is_ok_and(|v| v.starts_with("leaks-")) {
        return leaks::shots(&mut draw);
    }
    #[cfg(unix)]
    if std::env::var("INITD_SHOTS").is_ok_and(|v| v.starts_with("push-")) {
        return pushes::shots(&mut draw);
    }
    #[cfg(unix)]
    if std::env::var("INITD_SHOTS").is_ok_and(|v| v.starts_with("request-")) {
        return requests::shots(&mut draw);
    }
    #[cfg(unix)]
    if std::env::var("INITD_SHOTS").is_ok_and(|v| v.starts_with("comments-")) {
        return diff_comments::shots(&mut draw);
    }
    #[cfg(unix)]
    if std::env::var("INITD_SHOTS").is_ok_and(|v| v.starts_with("info-")) {
        return info::shots(&mut draw);
    }
    #[cfg(unix)]
    if std::env::var("INITD_SHOTS").is_ok_and(|v| v.starts_with("reply-")) {
        return reply_changes::shots(&mut draw);
    }
    #[cfg(target_os = "macos")]
    if std::env::var("INITD_SHOTS").is_ok_and(|v| v.starts_with("commands-")) {
        return project_commands::shots(&mut draw);
    }
    if std::env::var("INITD_SHOTS").is_ok_and(|v| v.starts_with("find-")) {
        use crate::store::Scheme::{Dark, Light};
        let root = model::normalise(dir.path())?.join("Storefront");
        std::fs::create_dir(&root)?;
        let row = "// Shipping rates by region. Anything heavier than a parcel goes through the freight desk first, and the freight desk quotes shipping per pallet.\nexport function shipping(cart: Cart, region: Region) {\n  const net = cart.subtotal - cart.discount;\n  return net >= FREE_FROM ? 0 : shippingRates[region];\n}\n\n";
        let guide = "# Shipping\n\nOrders over **€50** ship free. See the [rates](https://example.invalid/shipping/rates) before you quote a price.\n\n- Standard shipping takes three days\n- *Express* shipping takes one\n";
        app.sidebar = false;
        app.desk.session_mut().folders = vec![root.clone()];
        let ex = app.explorer.get_mut(&0).unwrap();
        for (name, text) in [
            ("checkout.ts", row.repeat(30)),
            ("Shipping.md", guide.to_owned()),
        ] {
            std::fs::write(root.join(name), text)?;
            let doc = Document::open(root.join(name), std::slice::from_ref(&root))?;
            ex.docs.push(doc);
        }
        for (name, scheme, file, size) in [
            ("find-long-line", Dark, 0, [1240, 800]),
            ("find-light", Light, 0, [1240, 800]),
            ("find-dark", Dark, 0, [1240, 800]),
            ("find-small", Dark, 0, [790, 570]),
            ("find-write", Light, 1, [1240, 800]),
        ] {
            app.desk.appearance.scheme = scheme;
            app.explorer.get_mut(&0).unwrap().active = Some(file);
            app.find_in_file();
            draw(&mut app, name, size)?;
        }
        return Ok(());
    }
    #[cfg(any(windows, target_os = "macos"))]
    if std::env::var("INITD_SHOTS").is_ok_and(|v| v.starts_with("search-")) {
        use crate::store::Scheme::{Dark, Light};
        search::shipping(&mut app, &model::normalise(dir.path())?.join("Storefront"))?;
        for (name, scheme, size) in [
            ("dark", Dark, [1240, 800]),
            ("light", Light, [1240, 800]),
            ("small", Dark, [790, 570]),
        ] {
            app.desk.appearance.scheme = scheme;
            app.open_palette();
            draw(&mut app, &format!("search-{name}"), size)?;
            app.dialog = Dialog::None;
            app.desk.session_mut().draft = Draft::default();
            app.focus_prompt = true;
            draw(&mut app, &format!("search-mention-{name}"), size)?;
            app.dock.launch(dock::Launch::New);
            draw(&mut app, &format!("search-panel-{name}"), size)?;
            app.dock = Default::default();
        }
        return Ok(());
    }
    if std::env::var("INITD_SHOTS").is_ok_and(|v| v.starts_with("text-")) {
        return find_text::shots(&mut app, dir.path(), &mut draw);
    }
    if std::env::var("INITD_SHOTS").is_ok_and(|v| v.starts_with("lines-")) {
        use crate::store::Scheme::{Dark, Light};
        let file = compose::scene(&mut app, dir.path())?;
        for (theme, scheme) in [("dark", Dark), ("light", Light)] {
            app.desk.appearance.scheme = scheme;
            for (size, [w, h]) in [("", [1240, 800]), ("-small", [790, 570])] {
                egui::Popup::close_all(&ctx);
                app.desk.session_mut().draft.text.clear();
                app.focus_prompt = true;
                draw(&mut app, &format!("recall-{theme}{size}"), [w, h])?;
                draw(&mut app, &format!("drop-{theme}{size}"), [w, h])?;
                app.explorer.get_mut(&0).unwrap().jump = Some(crate::locations::Location {
                    path: file.clone(),
                    line: 3,
                    column: 1,
                });
                app.desk.session_mut().draft.text = compose::QUOTE.into();
                draw(&mut app, &format!("lines-{theme}{size}"), [w, h])?;
            }
        }
        return Ok(());
    }
    #[cfg(unix)]
    if std::env::var("INITD_SHOTS").is_ok_and(|s| s.starts_with("notices")) {
        return provider_messages::shots(&mut app, dir.path(), &mut draw);
    }
    if std::env::var("INITD_SHOTS").as_deref() == Ok("collaboration") {
        chat_transcript::collaboration(&mut app, dir.path());
        return draw(&mut app, "collaboration", [790, 710]);
    }
    #[cfg(any(windows, target_os = "macos"))]
    if let Some(file) = std::env::var_os("INITD_ATTACHMENTS_PREVIEW") {
        let folder = model::normalise(dir.path())?.join("Inventory");
        std::fs::create_dir(&folder)?;
        let path = folder.join("Forecast.xlsx");
        std::fs::copy(file, &path)?;
        app.explorer.get_mut(&0).unwrap().workspace = workspace::scan(vec![folder.clone()]);
        for setup in &mut app.setup.info {
            setup.exe = dir.path().join("preview-cli");
            setup.signed_in = true;
        }
        let reader =
            crate::markitdown::Reader::find(&app.store.dir).context("MarkItDown required")?;
        let s = app.desk.session_mut();
        s.folders = vec![folder];
        s.draft.text = "Check how many raincoats to order using".into();
        s.draft.attach_document(&path, &s.folders)?;
        s.draft.markdown = reader.convert(&[path], &std::sync::atomic::AtomicBool::new(false))?;
        draw(&mut app, "markitdown", [790, 570])?;
        app.dialog = Dialog::PromptPreview;
        draw(&mut app, "markitdown-preview", [790, 570])?;
        app.dialog = Dialog::None;
        let s = app.desk.session_mut();
        s.folders = vec![dir.path().join("storefront")];
        s.draft = Draft::default();
        s.draft.text = "Why is the cart total off by two?".into();
        app.dock.failed_terminal();
        draw(&mut app, "terminal-failure", [940, 570])?;
        return Ok(());
    }
    if std::env::var_os("INITD_SKILLOPT_PREVIEW").is_some() {
        skillopt::example(&mut app, PathBuf::from("/Projects/tea-shop"));
        app.open_macro(Provider::Codex);
        draw(&mut app, "macro", [1100, 720])?;
        skillopt::open_sleep(&mut app);
        draw(&mut app, "sleep", [1100, 720])?;
        draw(&mut app, "sleep-small", [790, 570])?;
        skillopt::open_review(&mut app);
        draw(&mut app, "skillopt", [1100, 720])?;
        draw(&mut app, "skillopt-small", [790, 570])?;
        let folders = app.desk.session().folders.clone();
        let project = app.desk.skills.project_mut(&folders);
        project.learned_mut(Provider::Codex, "sample").accept();
        project.shared.accept();
        app.desk.session_mut().order.profiles[1].project_rules = folders;
        app.dialog = Dialog::PromptPreview;
        draw(&mut app, "applied-rules", [860, 590])?;
        return Ok(());
    }
    if std::env::var_os("INITD_STACK_PREVIEW").is_some() {
        chat_stacks::example(&mut app, &ctx, dir.path())?;
        draw(&mut app, "stacks", [1440, 900])?;
        draw(&mut app, "stacks-small", [790, 570])?;
        app.desk.appearance.scheme = crate::store::Scheme::Light;
        draw(&mut app, "stacks-light", [1440, 900])?;
        draw(&mut app, "stacks-retina", [2038, 1200])?;
        app.dialog = Dialog::Appearance;
        draw(&mut app, "appearance", [1240, 880])?;
        app.dialog = Dialog::Setup;
        provider_versions(&mut app);
        draw(&mut app, "defaults", [1240, 880])?;
        app.show_stack(&ctx, stacks::Kind::Files);
        draw(&mut app, "stacks-preview", [1240, 880])?;
        app.show_stack(&ctx, stacks::Kind::Agents);
        draw(&mut app, "stacks-agent", [1240, 880])?;
        return Ok(());
    }
    draw(&mut app, "welcome", [1100, 720])?;
    app.dialog = Dialog::About;
    draw(&mut app, "initd-updates", [1100, 720])?;
    app.dialog = Dialog::Connect(Provider::Claude);
    draw(&mut app, "provider-setup", [790, 570])?;
    app.dialog = Dialog::None;
    if std::env::var_os("INITD_CHAT_PREVIEW").is_some() {
        chat_transcript::example(&mut app, dir.path());
        let s = app.desk.session_mut();
        let p = Provider::Claude;
        s.order.route = Route::Single(p);
        s.history
            .push(asked("You · Claude", "Run the full cart test suite too."));
        let step = Signal::Step(StepUpdate {
            id: "cart".into(),
            doing: "Running cart tests".into(),
            done: "Ran cart tests".into(),
            detail: "cargo test cart".into(),
            ..Default::default()
        });
        running(&mut app, &ctx, p, vec![step], 12);
        draw(&mut app, "polish", [1130, 890])?;
        draw(&mut app, "polish-small", [790, 570])?;
        app.desk.appearance.scheme = crate::store::Scheme::Light;
        draw(&mut app, "polish-light", [1130, 890])?;
        app.desk.appearance.scheme = crate::store::Scheme::Dark;
        draw(&mut app, "polish-hover", [1130, 890])?;
        questionnaire(&mut app, &ctx, Provider::Claude);
        draw(&mut app, "questionnaire", [1360, 1000])?;
        draw(&mut app, "questionnaire-small", [790, 570])?;
        app.jobs.clear();
        app.desk.session_mut().history.clear();
        for _ in 0..6 {
            chat_transcript::example(&mut app, dir.path());
        }
        let history = &mut app.desk.session_mut().history;
        history[6].body = "What happens when a coupon brings an order below the threshold?".into();
        history[7].body = "Shipping uses the discounted subtotal. A €5 coupon on a €52 order brings the total below €50, so the €4.99 shipping charge applies.".into();
        draw(&mut app, "chapters-small", [790, 570])?;
        app.desk.appearance.scheme = crate::store::Scheme::Light;
        draw(&mut app, "chapters-light", [1130, 890])?;
        return Ok(());
    }
    if std::env::var_os("INITD_COMPOSER_PREVIEW").is_some() {
        let size = [1240, 800];
        app.sidebar = false;
        app.setup.info[0].models = ["Fable 5.2", "Sonnet", "Opus"]
            .map(|name| model::Model {
                id: name.to_lowercase(),
                name: name.into(),
                efforts: vec!["low".into(), "medium".into(), "high".into(), "max".into()],
                fast: Some("fast".into()),
                auto: true,
                ..Default::default()
            })
            .into();
        let profile = &mut app.desk.session_mut().order.profiles[0];
        profile.model = "fable 5.2".into();
        profile.effort = "high".into();
        app.desk.session_mut().history.push(Entry::output("Claude","You can keep reading while files arrive. Select a thumbnail to open the original, then return to the same line."));
        draw(&mut app, "composer", size)?;
        egui::Popup::open_id(&ctx, egui::Id::new("composer models"));
        draw(&mut app, "model-picker", size)?;
        egui::Popup::open_id(&ctx, egui::Id::new("composer permissions"));
        draw(&mut app, "permissions", size)?;
        egui::Popup::close_all(&ctx);
        app.focus_prompt = true;
        app.desk.session_mut().draft.text = "/".into();
        draw(&mut app, "completion", size)?;
        egui::Popup::close_all(&ctx);
        app.desk.freehand_models[0].insert("fable 5.2".into());
        let s = app.desk.session_mut();
        s.history.clear();
        s.title = "Free shipping threshold".into();
        s.draft.text =
            "Add tests for orders just below and exactly at the free shipping threshold.".into();
        egui::Popup::open_id(&ctx, egui::Id::new("composer models"));
        draw(&mut app, "freehand-picker", [1060, 730])?;
        draw(&mut app, "freehand-picker-small", [790, 570])?;
        draw(&mut app, "freehand-tooltip", [790, 570])?;
        egui::Popup::close_all(&ctx);
        let s = app.desk.session_mut();
        s.order.profiles[0].steering = "Use the existing test helpers.".into();
        app.dialog = Dialog::PromptPreview;
        draw(&mut app, "freehand-prompt", [1060, 730])?;
        draw(&mut app, "freehand-prompt-small", [790, 570])?;
        app.dialog = Dialog::None;
        return Ok(());
    }
    #[cfg(any(windows, target_os = "macos"))]
    {
        app.dock.launch(dock::Launch::New);
        draw(&mut app, "side-panel", [1430, 790])?;
        draw(&mut app, "shortcuts", [1430, 790])?;
        draw(&mut app, "shortcuts-small", [790, 570])?;
        draw(&mut app, "side-panel-small", [790, 570])?;
        app.dock.launch(dock::Launch::Browser);
        draw(&mut app, "browser-tab", [1100, 720])?;
        app.dock = dock::Dock::default();
        app.dock
            .loaded_browser("https://www.example.org/cart?code=demo#total");
        // A pane of the default width for this window, not the last one.
        ctx.data_mut(|d| d.remove::<egui::panel::PanelState>(egui::Id::new("workbench")));
        draw(&mut app, "browser-page", [1500, 720])?;
        draw(&mut app, "browser-page-small", [790, 570])?;
        app.desk.appearance.scheme = crate::store::Scheme::Light;
        draw(&mut app, "browser-page-light", [1500, 720])?;
        app.desk.appearance.scheme = crate::store::Scheme::Dark;
        app.dock = dock::Dock::default();
    }
    provider_versions(&mut app);
    app.dialog = Dialog::Setup;
    draw(&mut app, "providers", [790, 570])?;
    app.setup.info = Default::default();
    app.setup.versions = Default::default();
    app.desk.news.channels = Default::default();
    for (name, dialog) in [
        ("commands", Dialog::Help),
        ("palette", Dialog::Palette),
        ("github", Dialog::GitHub),
    ] {
        app.dialog = dialog;
        if app.dialog == Dialog::Palette {
            app.open_palette();
        }
        draw(&mut app, name, [790, 570])?;
    }
    app.dialog = Dialog::None;
    let root = dir.path().join("workspace");
    std::fs::create_dir_all(root.join("api/src"))?;
    std::fs::create_dir_all(root.join("web"))?;
    for sub in [
        "config",
        "docs",
        "scripts",
        "src/routes",
        "src/store",
        "tests",
    ] {
        std::fs::create_dir_all(root.join("api").join(sub))?;
    }
    for f in [
        "src/auth.rs",
        "src/cart.rs",
        "src/lib.rs",
        "src/router.rs",
        ".gitignore",
        "README.md",
        "Cargo.lock",
        "docs/setup.md",
        "tests/cart.rs",
    ] {
        std::fs::write(root.join("api").join(f), "")?;
    }
    std::fs::write(
        root.join("api/src/main.rs"),
        "use cart::{Cart, Currency};\n\nfn main() {\n    let mut cart = Cart::new(Currency::Eur);\n    cart.add(\"Earl Grey\", 2, 490);\n    cart.add(\"Sencha\", 1, 850);\n\n    // Prices are in cents.\n    let total = cart.total();\n    println!(\"Total: {total}\");\n}\n",
    )?;
    std::fs::write(root.join("api/Cargo.toml"), "[package]")?;
    let dirs = model::folders(&[root.join("api"), root.join("web")])?;
    for d in &dirs {
        process::output(
            process::command(&process::locate("git").unwrap())
                .args(["init", "-q", "-b", "feat/cart-totals"])
                .arg(d),
            10,
            4096,
        )?;
    }
    app.tab = Tab::Files;
    for setup in &mut app.setup.info {
        setup.exe = dir.path().join("preview-cli");
        setup.signed_in = true;
    }
    let s = app.desk.session_mut();
    s.folders = dirs.clone();
    s.order.route = Route::Single(Provider::Codex);
    s.threads[1].usage = model::Usage {
        used: Some(42_000),
        limit: Some(200_000),
    };
    let mut work = workspace::scan(dirs.clone());
    work.children
        .insert(dirs[0].join("src"), workspace::list(&dirs[0].join("src"))?);
    let ex = app.explorer.get_mut(&0).unwrap();
    ex.workspace = work;
    ex.docs
        .push(Document::open(root.join("api/src/main.rs"), &dirs)?);
    ex.active = Some(0);
    s.title.clear();
    draw(&mut app, "workspace", [1360, 830])?;
    let usage = std::mem::replace(
        &mut app.desk.session_mut().threads[1].usage,
        model::Usage {
            used: Some(29_070),
            limit: Some(1_000_000),
        },
    );
    egui::Popup::open_id(&ctx, chat::context_id());
    draw(&mut app, "context-tokens", [1360, 830])?;
    egui::Popup::close_all(&ctx);
    app.desk.session_mut().threads[1].usage = usage;
    let s = app.desk.session_mut();
    s.title = "Review the cart changes".into();
    s.history.push(Entry {
        exchanges: vec![],
        author: "You  ·  Codex".into(),
        model: String::new(),
        freehand: false,
        body: "How is the total calculated?".into(),
        work: None,
        files: vec![],
        failed: false,
        input: true,
        locations: vec![],
        macros: vec![],
        questions: vec![],
        sent: None,
        changes: None,
    });
    s.history.push(Entry::output("Codex","The cart stores prices in cents. Two tins of Earl Grey at €4.90 and one tin of Sencha at €8.50 come to €18.30."));
    s.order.profiles[1].model = "gpt-6.3-astra".into();
    s.order.profiles[1].effort = "high".into();
    app.setup.info[1].models.push(model::Model {
        id: "gpt-6.3-astra".into(),
        name: "GPT-6.3".into(),
        efforts: vec!["high".into()],
        fast: Some("priority".into()),
        ..Default::default()
    });
    draw(&mut app, "editor", [1300, 800])?;
    app.tab = Tab::Changes;
    draw(&mut app, "git", [1160, 730])?;
    if std::env::var("INITD_SHOTS").map_or(true, |v| {
        ["commit-tree", "commit-details", "review"]
            .iter()
            .any(|name| v.contains(name))
    }) {
        let (_temp, mut demo, _) = self::app()?;
        let shop = root.join("storefront");
        commits::fixture(&shop)?;
        std::fs::write(
            shop.join("README.md"),
            "# Tea shop\n\nThe cart stores **whole cents** and applies discounts before shipping.\n\n## Checkout\n\n1. Sum the price of each item times its quantity.\n2. Subtract the discount, down to a minimum of zero.\n3. Add shipping for orders below €50.\n\n## Example order\n\n| Tea | Quantity | Unit price |\n| --- | ---: | ---: |\n| Earl Grey | 2 | €4.90 |\n| Sencha | 1 | €8.50 |\n\n> The subtotal is **€18.30** before discounts.\n\n## Run the tests\n\n```sh\nnpm test\n```\n",
        )?;
        let projects = model::folders(&[shop.clone(), root.join("api"), root.join("web")])?;
        demo.desk.session_mut().folders = vec![projects[2].clone()];
        demo.desk.session_mut().title = "Landing page".into();
        demo.desk.new_session(false);
        demo.desk.show_session(1);
        let s = demo.desk.session_mut();
        s.folders = projects.clone();
        s.title = "Cart totals".into();
        s.history = app.desk.session().history.clone();
        s.history[0].files.push(shop.join("src/cart.ts"));
        for (i, request) in ["Review cart rounding", "Check discount coverage"]
            .into_iter()
            .enumerate()
        {
            s.subsessions.push_back(model::Subsession {
                provider: Provider::Codex,
                id: format!("preview-{i}"),
                description: request.into(),
                status: "completed".into(),
            });
        }
        let ex = demo.explorer.entry(1).or_default();
        ex.workspace = workspace::scan(projects.clone());
        ex.docs
            .push(Document::open(shop.join("README.md"), &projects)?);
        ex.active = Some(0);
        demo.tab = Tab::Changes;
        draw(&mut demo, "commit-tree", [1440, 862])?;
        let head = workspace::history::log(&shop, false, 1)?.commits.remove(0);
        demo.commit = Some(history::Inspection::new(&ctx, shop, head));
        demo.dialog = Dialog::Commit;
        draw(&mut demo, "commit-details", [1250, 800])?;
        demo.dialog = Dialog::None;
        demo.tab = Tab::Sessions;
        draw(&mut demo, "session-tabs", [1360, 790])?;
        let shop = projects[0].clone();
        commits::edits(&shop)?;
        demo.tab = Tab::Changes;
        let ex = demo.explorer.get_mut(&1).unwrap();
        ex.workspace = workspace::scan(projects.clone());
        let cart = shop.join("src/cart.ts");
        ex.docs.push(Document::open(cart.clone(), &projects)?);
        ex.active = Some(1);
        draw(&mut demo, "review-count", [1440, 862])?;
        demo.review_file(&cart);
        draw(&mut demo, "review", [1250, 800])?;
        let ex = demo.explorer.get_mut(&1).unwrap();
        ex.docs[1].edit(|text| text.push_str("// Not saved yet\n"));
        draw(&mut demo, "review-small", [790, 570])?;
        demo.desk.appearance.scheme = crate::store::Scheme::Light;
        demo.review_file(&cart);
        draw(&mut demo, "review-light", [1250, 800])?;
        demo.review_file(&shop.join("src/shipping/rates/international-express.ts"));
        draw(&mut demo, "review-long", [790, 570])?;
    }
    app.tab = Tab::Files;
    draw(&mut app, "narrow", [800, 580])?;
    {
        // A whole exchange: a picture, prompts, replies, initd's remark and waiting prompts.
        let (_temp, mut chat, _) = self::app()?;
        chat.setup.info = app.setup.info.clone();
        let mut shot = image::RgbaImage::from_pixel(320, 200, image::Rgba([23, 23, 23, 255]));
        for (x, y, pixel) in shot.enumerate_pixels_mut() {
            if (x / 40 + y / 40) % 2 == 0 {
                *pixel = image::Rgba([52, 107, 241, 255]);
            }
        }
        let picture = media::store(&chat.store.media, shot)?;
        loaded(&mut chat, &ctx, &picture, false)?;
        let s = chat.desk.session_mut();
        s.folders = dirs.clone();
        s.title = "Cart totals".into();
        s.history = app.desk.session().history.clone();
        s.history[0].files.push(picture);
        s.note(
            "Codex context cleared. The next prompt starts a new conversation.",
            false,
        );
        s.history.push(asked(
            "You  ·  Claude",
            "Now add free shipping for orders of €50 or more.\nKeep the totals in cents and cover the boundary in the cart tests.",
        ));
        s.history.push(Entry::output(
            "Claude",
            "Orders of €50 or more now ship free.\n\n```rust\nconst FREE_SHIPPING_FROM: u32 = 5_000;\n```\n\nThe boundary test covers €49.99 and €50.00.",
        ));
        s.paused = true;
        for text in [
            "Run the cart tests again and show me anything that still fails.",
            "/clear",
            "Then update the README example\nwith the new shipping rule.",
        ] {
            s.queue.push_back(Pending::plain(s.order.clone(), text));
        }
        draw(&mut chat, "conversation", [1300, 960])?;
        draw(&mut chat, "conversation-small", [790, 570])?;

        // A turn in progress under a reply that kept its steps.
        let s = chat.desk.session_mut();
        s.queue.clear();
        s.paused = false;
        s.history.last_mut().unwrap().work = Some(model::Work {
            secs: 37,
            steps: vec![
                (false, "Read cart.rs".into()),
                (false, "Edited cart.rs".into()),
                (false, "Ran the cart tests".into()),
            ],
            ..Default::default()
        });
        s.history.push(asked(
            "You  ·  Claude",
            "Cover the boundary in the cart tests.",
        ));
        let p = Provider::Claude;
        running(&mut chat, &ctx, p, working(), 72);
        let job = chat.jobs.get_mut(&chat.desk.active).unwrap();
        job.sides[p as usize].steps[2].shown = true;
        draw(&mut chat, "activity", [1300, 960])?;
        draw(&mut chat, "activity-small", [790, 570])?;
        let s = chat.desk.session_mut();
        for (text, images, peer) in [
            (
                "Run the cart tests again and show me anything that still fails.",
                0,
                false,
            ),
            (
                "Match the summary to these screens and keep the spacing of the old one.",
                2,
                false,
            ),
            (
                "Agree on how refunds round, then write it down in the README.",
                0,
                true,
            ),
            ("/clear", 0, false),
        ] {
            let mut next = Pending::plain(s.order.clone(), text);
            next.draft.images = vec!["screen.png".into(); images];
            next.draft.peer = peer.then(|| (Provider::Codex, Default::default()));
            s.queue.push_back(next);
        }
        draw(&mut chat, "queue", [1300, 960])?;
        draw(&mut chat, "queue-small", [790, 570])?;
        chat.desk.appearance.scheme = crate::store::Scheme::Light;
        draw(&mut chat, "queue-light", [1300, 960])?;
        chat.desk.appearance.scheme = crate::store::Scheme::Dark;
        chat.desk.session_mut().queue.clear();
        let mut ask = provider::interaction::Request::questionnaire(vec![]);
        let bash = |command: &str| format!("Bash\n{{\n  \"command\": \"{command}\"\n}}");
        ask.detail = bash("cargo test --locked cart");
        ask.action = "Allow once";
        ask.covers = Some("Bash(cargo test:*)".into());
        let live = &mut chat.jobs.get_mut(&chat.desk.active).unwrap().sides[p as usize];
        live.requests.push_back(ask);
        draw(&mut chat, "run-grant", [1300, 960])?;
        chat.desk.appearance.scheme = crate::store::Scheme::Light;
        draw(&mut chat, "run-grant-light", [1300, 960])?;
        let long = "cargo test --locked --manifest-path services/checkout/Cargo.toml --features gift-cards,free-shipping --test cart_totals -- --nocapture free_shipping_boundary discount_rounding mixed_currency_orders refunds";
        let live = &mut chat.jobs.get_mut(&chat.desk.active).unwrap().sides[p as usize];
        live.requests[0].detail = bash(long);
        live.requests[0].covers = Some(format!("Bash({long}:*)"));
        draw(&mut chat, "run-grant-light-small", [790, 570])?;
        chat.desk.appearance.scheme = crate::store::Scheme::Dark;
        draw(&mut chat, "run-grant-small", [790, 570])?;
        chat.jobs.clear();
    }
    #[cfg(unix)]
    {
        use crate::engine::tests::{Fixture, wait_for};
        use crate::provider::interaction::Reply;
        let f = Fixture::new()?;
        for (p, prompt, name, size) in [
            (Provider::Claude, "question", "questions", [790, 570]),
            (Provider::Codex, "approvals", "approval", [1220, 760]),
        ] {
            let i = p as usize;
            let s = app.desk.session_mut();
            let previous = s.order.route;
            s.order.route = Route::Single(p);
            let mut j = f.launch(s, s.order.route, prompt, &ctx)?;
            let count = if p == Provider::Claude { 1 } else { 2 };
            assert!(!wait_for(&mut j, s, &ctx, |j| j.sides[i].requests.len() == count)?);
            if p == Provider::Claude {
                j.sides[i].requests[0].questions[0].select(0);
                j.sides[i].requests[0].questions[0].select(1);
            }
            app.jobs.insert(0, j);
            draw(&mut app, name, size)?;
            let mut j = app.jobs.remove(&0).unwrap();
            for q in j.sides[i].requests.drain(..) {
                let response = if q.detail.contains("second.txt") {
                    Reply::Decline
                } else {
                    q.answer().unwrap()
                };
                q.respond(response);
            }
            let s = app.desk.session_mut();
            assert!(wait_for(&mut j, s, &ctx, |_| false)?);
            assert!(!s.history.pop().unwrap().failed);
            s.threads[i] = Default::default();
            s.order.route = previous;
            s.ledger = Default::default();
            s.subsessions.clear();
        }
    }
    app.desk.session_mut().draft.text = "Simplify the folder picker.".into();
    app.dialog = Dialog::Schedule;
    draw(&mut app, "automations", [860, 630])?;
    app.dialog = Dialog::None;
    app.open_macro(Provider::Codex);
    app.macro_form = MacroForm {
        text: "Keep each change small and explain any trade-offs.".into(),
        enabled: true,
    };
    draw(&mut app, "macro", [1100, 720])?;
    let now = jiff::Timestamp::now().as_second();
    for day in 0..7 {
        for p in BOTH {
            for n in 0..(2 + (day * 23 + p as i64 * 5) % 9) {
                app.desk
                    .session_mut()
                    .ledger
                    .records
                    .push(crate::usage::Record {
                        provider: p,
                        at: now - day * 86400 - 3600,
                        ms: 6000 + n as u64 * 1800,
                        freehand: false,
                        background: n == 4,
                        failed: false,
                        fast: n == 3,
                        charges: vec![crate::usage::Charge {
                            model: match (p, n % 3) {
                                (Provider::Claude, 0) => "claude-opus-5-5",
                                (Provider::Claude, _) => "claude-sonnet-5-5",
                                (Provider::Codex, _) => "gpt-6.3-astra",
                            }
                            .into(),
                            tokens: Some(crate::usage::Tokens {
                                input: 12750,
                                read: 31000 * (1 + (day as u64 * 7 + n as u64) % 5),
                                write: if p == Provider::Claude { 1800 } else { 0 },
                                output: 3960,
                                reasoning: 300,
                            }),
                            usd: if p == Provider::Claude {
                                Some(0.067)
                            } else {
                                None
                            },
                        }],
                    });
            }
        }
    }
    app.dialog = Dialog::Stats;
    draw(&mut app, "usage", [1180, 800])?;
    draw(&mut app, "usage-small", [790, 570])?;
    app.stats.section = stats::Section::Cost;
    draw(&mut app, "cost", [920, 765])?;
    draw(&mut app, "cost-large", [1440, 1000])?;
    app.stats.section = stats::Section::Limits;
    for p in BOTH {
        let window = |label: &str, used: f64, minutes: i64, reset: i64| crate::usage::Window {
            label: label.into(),
            used: Some(used),
            reset: Some(now + reset),
            seen: now,
            state: "".into(),
            minutes: Some(minutes),
            spent: false,
        };
        app.desk.session_mut().ledger.limits[p as usize] = vec![
            window("5 h", 21. + p as usize as f64 * 30., 300, 6350),
            window("Weekly", 70. - p as usize as f64 * 55., 10080, 61_000),
        ];
    }
    draw(&mut app, "limits", [800, 580])?;
    draw(&mut app, "limits-large", [1440, 1000])?;
    app.dialog = Dialog::None;
    app.desk.session_mut().draft.text.clear();
    app.hide_editor = true;
    app.dialog = Dialog::Terminal("/mcp".into());
    draw(&mut app, "terminal", [920, 635])?;
    #[cfg(unix)]
    plugins::pictures(&ctx, &mut draw)?;
    pages::pictures()?;
    app.desk.news.items.push(news::Item {
        provider: Provider::Codex,
        title: "Example desktop release".into(),
        url: "https://developers.openai.com/codex/changelog/".into(),
        date: "16 Dec".into(),
        published: 0,
        summary: "".into(),
        desktop_mention: true,
        pinned: true,
        unread: false,
        note: "Check whether this is available from the CLI.".into(),
    });
    app.desk.news.channels[0] = news::Channels {
        latest: "2.1.0".into(),
        ..Default::default()
    };
    app.desk.news.channels[1] = news::Channels {
        latest: "0.170.0".into(),
        ..Default::default()
    };
    app.setup.jump_to_updates = true;
    app.dialog = Dialog::Setup;
    draw(&mut app, "updates", [1100, 720])?;
    app.dialog = Dialog::None;
    let path = media::store(
        &app.store.media,
        media::load(Path::new("build/narrow.png"))?,
    )?;
    app.desk.session_mut().draft.images.push(path.clone());
    app.preview(&ctx, path.clone(), Some(0));
    loaded(&mut app, &ctx, &path, true)?;
    draw(&mut app, "image-preview", [790, 570])?;
    app.paint.editor.as_mut().unwrap().editing = true;
    draw(&mut app, "annotate", [1100, 720])?;
    draw(&mut app, "annotate-small", [790, 570])?;
    app.paint.editor = None;
    loaded(&mut app, &ctx, &path, false)?;
    draw(&mut app, "attachment", [1100, 720])?;
    // Render the optional multi-repository fixture without modifying it.
    if let Some(path) = std::env::var_os("INITD_PREVIEW_FIXTURE") {
        let fixture = PathBuf::from(path);
        let dirs = model::folders(&[fixture.join("demo"), fixture.join("plc-line")])?;
        let (_temp, mut demo, _) = self::app()?;
        demo.tab = Tab::Files;
        demo.desk.session_mut().folders = dirs.clone();
        for info in &mut demo.setup.info {
            info.signed_in = true;
        }
        let ex = demo.explorer.get_mut(&0).unwrap();
        ex.workspace = workspace::scan(dirs.clone());
        let src = dirs[0].join("src");
        ex.workspace
            .children
            .insert(src.clone(), workspace::list(&src)?);
        let cart = src.join("cart.ts");
        let changes = workspace::line_changes(&dirs[0], &cart)?;
        assert_eq!((changes.added, changes.removed), (1, 0));
        assert_eq!(changes.at(4), Some(workspace::Mark::Added));
        ex.git_lines.insert(cart.clone(), changes);
        ex.docs.push(Document::open(cart, &dirs)?);
        ex.active = Some(0);
        draw(&mut demo, "demo", [1360, 830])?;
    }
    #[cfg(unix)]
    {
        use crate::engine::tests::{Fixture, wait_for};
        let fixture = Fixture::new()?;
        let (_dir, mut live, _) = self::app()?;
        live.setup.info = fixture.providers.clone();
        let p = Provider::Codex;
        let session = live.desk.session_mut();
        session.title = "Review the cart".into();
        session.folders = vec![fixture.root.clone()];
        session.order.route = Route::Single(p);
        let mut job = fixture.launch(session, session.order.route, "bg-shell-stop", &ctx)?;
        assert!(wait_for(&mut job, session, &ctx, |_| false)?);
        let prompt = asked(
            "You  ·  Codex",
            "Check the cart totals in the background. Let me know when the review is complete.",
        );
        session.history.insert(0, prompt);
        live.background_jobs.insert((0, p), job);
        live.tab = Tab::Agents;
        live.sidebar = true;
        draw(&mut live, "agents", [1100, 690])?;
        draw(&mut live, "agents-narrow", [790, 570])?;
        let job = &live.background_jobs[&(0, p)];
        job.stop_agent(&job.sides[p as usize].targets["sibling"])?;
        background::until(&mut live, &ctx, |app| {
            app.background_jobs[&(0, p)].sides[p as usize].agents["sibling"].1 == "stopping"
        });
        draw(&mut live, "agents-stopping", [790, 570])?;
        std::fs::write(fixture.root.join("gone"), "")?;
        background::until(&mut live, &ctx, |app| app.background_jobs.is_empty());
        draw(&mut live, "background-result", [790, 570])?;
    }
    Ok(())
}

fn paint(
    size: [u32; 2],
    tex: &HashMap<TextureId, ColorImage>,
    shapes: Vec<egui::ClippedPrimitive>,
    scale: f32,
) -> image::RgbImage {
    let size = size.map(|x| (x as f32 * scale).round() as u32);
    let mut out = image::RgbImage::new(size[0], size[1]);
    for shape in shapes {
        let Primitive::Mesh(mesh) = shape.primitive else {
            continue;
        };
        let atlas = &tex[&mesh.texture_id];
        for tri in mesh.indices.as_chunks::<3>().0 {
            let v = [0, 1, 2].map(|i| mesh.vertices[tri[i] as usize]);
            let [a, b, c] = v.map(|p| p.pos * scale);
            let clip =
                egui::Rect::from_min_max(shape.clip_rect.min * scale, shape.clip_rect.max * scale);
            let area = egui::Rect::from_points(&[a, b, c]).intersect(clip);
            let cross = |a: egui::Vec2, b: egui::Vec2| a.x * b.y - a.y * b.x;
            let total = cross(b - a, c - a);
            if total.abs() < 0.0001 {
                continue;
            }
            for y in area.min.y as u32..(area.max.y.ceil() as u32).min(size[1]) {
                for x in area.min.x as u32..(area.max.x.ceil() as u32).min(size[0]) {
                    // Beside the center, so that two triangles rarely share a pixel.
                    let p = egui::pos2(x as f32 + 0.501, y as f32 + 0.5);
                    let u = cross(b - p, c - p) / total;
                    let w = cross(c - p, a - p) / total;
                    let t = 1. - u - w;
                    if u < -0.00001 || w < -0.00001 || t < -0.00001 {
                        continue;
                    }
                    let interp = |values: [f32; 3]| u * values[0] + w * values[1] + t * values[2];
                    let tx = interp(v.map(|p| p.uv.x)) * atlas.width() as f32;
                    let ty = interp(v.map(|p| p.uv.y)) * atlas.height() as f32;
                    let pix = atlas[(
                        (tx as usize).min(atlas.width() - 1),
                        (ty as usize).min(atlas.height() - 1),
                    )];
                    let ch = |i: usize| interp(v.map(|p| p.color[i] as f32)) * pix[i] as f32 / 255.;
                    let dst = out.get_pixel_mut(x, y);
                    for i in 0..3 {
                        dst[i] = (ch(i) + dst[i] as f32 * (1. - ch(3) / 255.)) as u8;
                    }
                }
            }
        }
    }
    out
}

#[test]
fn due_autosave_and_close_publish_once() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    app.desk.session_mut().draft.text = "before".into();
    assert!(app.save_now());
    let previous = std::fs::read(app.store.dir.join("sessions.json"))?;
    app.desk.session_mut().draft.text = "after".into();
    app.save_at = Some(Instant::now());
    let mut input = egui::RawInput::default();
    input
        .viewports
        .get_mut(&egui::ViewportId::ROOT)
        .unwrap()
        .events
        .push(egui::ViewportEvent::Close);
    let _ = ctx.run(input, |ctx| app.render(ctx));
    assert!(app.save_at.is_none());
    assert_eq!(
        std::fs::read(app.store.dir.join("sessions.previous.json"))?,
        previous
    );
    assert!(std::fs::read_to_string(app.store.dir.join("sessions.json"))?.contains("after"));
    let profile = app.store.dir.clone();
    drop(app);
    assert_eq!(
        std::fs::read(profile.join("sessions.previous.json"))?,
        previous
    );
    assert_eq!(Store::open(profile)?.1.session().draft.text, "after");
    Ok(())
}

#[test]
fn closing_the_window_never_drops_unsaved_files_or_an_unsaved_session() -> Result<()> {
    let (dir, mut app, ctx) = app()?;
    let size = [990, 650];
    let root = model::normalise(dir.path())?.join("project");
    std::fs::create_dir(&root)?;
    app.desk.session_mut().folders = vec![root.clone()];
    let ex = app.explorer.get_mut(&0).unwrap();
    for name in ["cart.rs", "main.rs"] {
        std::fs::write(root.join(name), name)?;
        let doc = Document::open(root.join(name), std::slice::from_ref(&root))?;
        ex.docs.push(doc);
    }
    ex.docs[0].edit(|s| s.push('!'));
    ex.active = Some(1);
    app.new_chat(&ctx, false);
    assert!(app.save_now());
    // The frame in which the window is asked to close, then the dialog that keeps it open.
    let close = |app: &mut App| {
        let t = ctx.input(|i| i.time);
        let new = app.dialog != Dialog::Closing;
        let mut input = egui::RawInput {
            time: Some(t + 0.1),
            ..Default::default()
        };
        let root = input.viewports.get_mut(&egui::ViewportId::ROOT).unwrap();
        root.events.push(egui::ViewportEvent::Close);
        let out = ctx.run(input, |ctx| app.render(ctx));
        let commands = &out.viewport_output[&egui::ViewportId::ROOT].commands;
        assert!(commands.contains(&egui::ViewportCommand::CancelClose));
        assert!(app.dialog == Dialog::Closing && !app.ready_to_close);
        if new {
            // The system can ask too, so a click was maybe for what stood there before.
            let out = render(app, &ctx, size, t + 0.11);
            let review = label_pos(&out, "Review");
            tap(app, &ctx, size, review, egui::PointerButton::Primary);
            assert!(app.dialog == Dialog::Closing);
        }
        settled(app, &ctx, size, t + 0.6)
    };
    let out = close(&mut app);
    label_pos(&out, "cart.rs · New session");
    click(&mut app, &ctx, size, label_pos(&out, "Review"));
    assert!(app.dialog == Dialog::None && app.desk.active == 0);
    let ex = app.explorer.get_mut(&0).unwrap();
    assert!(ex.active == Some(0) && ex.docs[0].dirty());

    let path = ex.docs[0].path.clone();
    ex.saving.insert(path.clone());
    let discard = "Discard unsaved edits and close";
    let refused = |app: &mut App, reason: &str| {
        let out = close(app);
        label_pos(&out, reason);
        click(app, &ctx, size, label_pos(&out, discard));
        assert!(!app.ready_to_close, "{reason}");
    };
    refused(&mut app, "Waiting for files to finish saving.");
    app.explorer.get_mut(&0).unwrap().saving.clear();
    app.setup.updating[0] = true;
    refused(&mut app, "Wait for the CLI update to finish.");
    app.setup.updating[0] = false;
    running(&mut app, &ctx, Provider::Claude, vec![], 8);
    refused(&mut app, "Stop running sessions before closing.");
    app.jobs.clear();

    // The store cannot rotate its backup onto a folder.
    let blocked = app.store.dir.join("sessions.previous.json");
    assert!(app.save_now());
    let _ = std::fs::remove_file(&blocked);
    std::fs::create_dir(&blocked)?;
    let out = settled(&mut app, &ctx, size, ctx.input(|i| i.time) + 0.1);
    click(&mut app, &ctx, size, label_pos(&out, discard));
    assert!(!app.ready_to_close, "the session could not be saved");
    let ex = app.explorer.get_mut(&0).unwrap();
    ex.docs[0].edit(|s| assert_eq!(s.pop(), Some('!')));
    let out = close(&mut app);
    std::fs::remove_dir(&blocked)?;
    click(&mut app, &ctx, size, label_pos(&out, "Close initd"));
    assert!(app.ready_to_close);
    assert_eq!(std::fs::read_to_string(path)?, "cart.rs");
    Ok(())
}

#[test]
fn dispatch_leaves_queue_intact_until_autosave_finishes() -> Result<()> {
    let (dir, mut app, ctx) = app()?;
    assert!(app.save_now());
    let (entered, resume) = app.store.hold_publication();
    app.store.start(&mut app.desk, || {})?;
    entered.recv_timeout(Duration::from_secs(120))?;
    let s = app.desk.session_mut();
    s.folders = vec![dir.path().to_owned()];
    let mut order = s.order.clone();
    order.clear = true;
    s.push(Pending::plain(order, "/clear"))?;
    app.dispatch(&ctx);
    assert_eq!(app.desk.session().queue.len(), 1);
    assert!(app.store.saving());
    resume.send(())?;
    app.store.finish(&mut app.desk)?;
    app.dispatch(&ctx);
    assert!(app.desk.session().queue.is_empty());
    assert!(!app.desk.session().interrupted);
    Ok(())
}

#[test]
fn slow_autosave_keeps_rendering_and_coalesces_new_edits() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    assert!(app.save_now());
    let (entered, resume) = app.store.hold_publication();
    app.desk.session_mut().draft.text = "in flight".into();
    app.save_at = Some(Instant::now());
    render(&mut app, &ctx, [790, 570], 0.);
    entered.recv_timeout(Duration::from_secs(120))?;
    assert!(app.store.saving() && app.save_at.is_none());
    assert!(Store::open(app.store.dir.clone()).is_err());
    for i in 1..=5 {
        app.desk.session_mut().draft.text = format!("edit {i}");
        app.save_at = Some(Instant::now());
        render(&mut app, &ctx, [790, 570], i as f64);
        assert!(app.store.saving() && app.save_at.is_some());
    }
    resume.send(())?;
    app.store.finish(&mut app.desk)?;
    render(&mut app, &ctx, [790, 570], 6.);
    assert!(app.save_at.is_none());
    app.store.finish(&mut app.desk)?;
    let read = |file: &str| -> Result<String> {
        let json = std::fs::read(app.store.dir.join(file))?;
        Ok(serde_json::from_slice::<crate::store::Desk>(&json)?
            .session()
            .draft
            .text
            .clone())
    };
    assert_eq!(read("sessions.previous.json")?, "in flight");
    assert_eq!(read("sessions.json")?, "edit 5");
    Ok(())
}

#[test]
fn autosave_error_is_visible_and_retry_preserves_prior_checkpoint() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    assert!(app.save_now());
    let index = app.store.dir.join("sessions.json");
    let previous = app.store.dir.join("sessions.previous.json");
    let original = std::fs::read(&index)?;
    std::fs::create_dir(&previous)?;
    app.desk.session_mut().draft.text = "retry me".into();
    app.save_at = Some(Instant::now());
    render(&mut app, &ctx, [790, 570], 0.);
    let deadline = Instant::now() + Duration::from_secs(120);
    while app.store.saving() {
        assert!(Instant::now() < deadline);
        thread::sleep(Duration::from_millis(5));
        render(&mut app, &ctx, [790, 570], 1.);
    }
    assert!(app.notice.contains("Could not save session"));
    assert_eq!(std::fs::read(&index)?, original);
    std::fs::remove_dir(&previous)?;
    assert!(app.save_now());
    assert_eq!(std::fs::read(previous)?, original);
    assert!(std::fs::read_to_string(index)?.contains("retry me"));
    Ok(())
}

#[test]
fn automation_popover_manages_saved_prompts_separately() -> Result<()> {
    let (dir, mut app, ctx) = app()?;
    chat_transcript::collaboration(&mut app, dir.path());
    for folder in &app.desk.session().folders {
        std::fs::create_dir_all(folder)?;
    }
    let size = [790, 570];
    app.dialog = Dialog::Schedule;
    let full = Provider::Claude.modes().last().unwrap().0;
    let usual = app.desk.session().order.profiles[0].mode.clone();
    let mut time = 0.;
    for (draft, mode, reason) in [
        (
            "/clear",
            usual.as_str(),
            "Schedule a prompt instead of a command.",
        ),
        ("Review", full, "Choose a restricted permission mode."),
    ] {
        time += 1.;
        app.desk.session_mut().draft.text = draft.into();
        app.desk.session_mut().order.profiles[0].mode = mode.into();
        let out = settled(&mut app, &ctx, size, time);
        label_pos(&out, reason);
        click(&mut app, &ctx, size, label_pos(&out, "Schedule draft"));
        assert!(app.desk.schedules.is_empty(), "{reason}");
    }
    app.desk.session_mut().order.profiles[0].mode = usual;
    app.desk.session_mut().draft.text = "Review recent changes".into();
    let mut press = |app: &mut App, caption: &str| {
        time += 1.;
        render(app, &ctx, size, time);
        let out = render(app, &ctx, size, time + 0.2);
        let at = label_pos(&out, caption);
        if caption == "09:00 · Daily" {
            assert!(label_pos(&out, "Automations").x < 150.);
        }
        click(app, &ctx, size, at);
    };
    press(&mut app, "09:00 · Daily");
    press(&mut app, "Weekdays");
    press(&mut app, "Done");
    press(&mut app, "Schedule draft");
    assert_eq!(app.desk.schedules.len(), 1);
    assert!(app.schedule.saved);
    assert_eq!(app.desk.schedules[0].repeat.days(), model::Repeat::WEEKDAYS);
    press(&mut app, "Claude automation");
    assert!(!app.desk.schedules[0].enabled);
    press(&mut app, "New");
    press(&mut app, "Saved (1)");
    press(&mut app, "Remove");
    press(&mut app, "Remove automation");
    assert!(app.desk.schedules.is_empty());
    press(&mut app, "New");
    press(&mut app, "Start paused");
    press(&mut app, "Schedule draft");
    assert!(!app.desk.schedules[0].enabled);
    press(&mut app, "Claude automation");
    assert!(app.desk.schedules[0].enabled);
    assert_eq!(app.desk.session().draft.text, "Review recent changes");
    // The new one starts paused, below the one that is enabled.
    app.desk.session_mut().draft.text = "Check the docs".into();
    press(&mut app, "New");
    press(&mut app, "Schedule draft");
    assert_eq!(app.desk.schedules.len(), 2);
    let size = [790, 1000];
    let out = settled(&mut app, &ctx, size, time + 1.);
    let paused = label_below(&out, "Check the docs", 0.);
    click(&mut app, &ctx, size, label_below(&out, "Remove", paused.y));
    let out = settled(&mut app, &ctx, size, time + 2.);
    click(&mut app, &ctx, size, label_pos(&out, "Remove automation"));
    let left = &app.desk.schedules;
    assert!(left.len() == 1 && left[0].enabled);
    assert_eq!(left[0].task.draft.text, "Review recent changes");
    // Each session starts from its own folders.
    let other = model::normalise(dir.path())?;
    let out = settled(&mut app, &ctx, size, ctx.input(|i| i.time) + 0.1);
    click(&mut app, &ctx, size, label_pos(&out, "New"));
    assert_eq!(app.schedule.selection.folders, app.desk.session().folders);
    app.new_chat(&ctx, false);
    app.desk.session_mut().folders = vec![other.clone()];
    app.dialog = Dialog::Schedule;
    render(&mut app, &ctx, size, ctx.input(|i| i.time) + 0.1);
    assert_eq!(app.schedule.selection.folders, [other]);
    Ok(())
}

#[test]
fn automation_selection_keeps_source_and_restores_the_chosen_days_and_folders() -> Result<()> {
    let (dir, mut app, ctx) = app()?;
    let root = model::normalise(dir.path())?;
    chat_transcript::collaboration(&mut app, &root);
    let source = app.desk.session().folders.clone();
    for folder in &source {
        std::fs::create_dir_all(folder)?;
    }
    app.desk.session_mut().draft.text = "Check the storefront".into();
    app.dialog = Dialog::Schedule;
    let size = [790, 570];
    let mut time = 0.;
    let mut press = |app: &mut App, caption: &str| {
        time += 1.;
        render(app, &ctx, size, time);
        let out = render(app, &ctx, size, time + 0.3);
        click(app, &ctx, size, label_pos(&out, caption));
    };
    press(&mut app, "09:00 · Daily");
    press(&mut app, "09");
    frame(
        &mut app,
        &ctx,
        size,
        ctx.input(|i| i.time) + 0.1,
        typed("17"),
    );
    press(&mut app, "00");
    frame(
        &mut app,
        &ctx,
        size,
        ctx.input(|i| i.time) + 0.1,
        typed("35"),
    );
    press(&mut app, "Weekdays");
    press(&mut app, "Tue");
    press(&mut app, "Thu");
    press(&mut app, &source[1].display().to_string());
    press(&mut app, "Done");
    assert_eq!(app.schedule.selection.folders, source[..1]);
    press(&mut app, "Schedule draft");
    assert_eq!(app.desk.session().folders, source);
    assert_eq!(app.desk.sessions.len(), 2);
    press(&mut app, "17:35 · Mon, Wed, Fri");
    press(&mut app, "Daily");
    press(&mut app, "Cancel");
    press(&mut app, "17:35 · Mon, Wed, Fri");
    press(&mut app, "Sun");
    press(&mut app, "Done");
    assert!(app.save_now());
    let desk = saved(app)?;
    assert_eq!(desk.session().folders, source);
    let saved = &desk.schedules[0];
    assert_eq!(
        saved.repeat.days(),
        [true, false, true, false, true, false, true]
    );
    assert_eq!(saved.session, desk.sessions[1].id);
    assert_eq!(desk.sessions[1].folders, source[..1]);
    assert!(desk.sessions[1].history.is_empty());
    assert_eq!(desk.session().draft.text, saved.task.draft.text);
    Ok(())
}

#[test]
fn clear_from_enter_or_send_keeps_waiting_messages_on_hold_after_reopen() -> Result<()> {
    for (p, staged, cmd, mouse, freehand) in [
        (Provider::Claude, false, "/clear", false, false),
        (Provider::Codex, false, "/clear", true, false),
        (Provider::Claude, true, "/clean", true, true),
        (Provider::Codex, true, "/reset", false, true),
    ] {
        let (dir, mut app, ctx) = app()?;
        ctx.enable_accesskit();
        let size = [1000, 720];
        if freehand {
            app.desk.freehand_models[p as usize].insert(String::new());
        }
        let s = app.desk.session_mut();
        s.folders = vec![dir.path().to_owned()];
        s.order.route = Route::Single(p);
        for provider in BOTH {
            for mode in [false, true] {
                s.thread_mut(provider, mode).id = Some("previous".into());
            }
        }
        s.history.push(Entry::output(p.name(), "Earlier reply"));
        for text in ["Keep this message", "Then this one"] {
            s.push(Pending::plain(s.order.clone(), text))?;
        }
        s.paused = !staged;
        s.staged = staged;
        s.draft.text = cmd.into();
        app.focus_prompt = true;
        render(&mut app, &ctx, size, 0.);
        let out = render(&mut app, &ctx, size, 0.12);
        let pos = button_pos(&out, "Clear context and keep the queue on hold");
        if mouse {
            click(&mut app, &ctx, size, pos);
        } else {
            frame(&mut app, &ctx, size, 0.2, vec![key(Key::Enter)]);
        }
        app.dispatch(&ctx);
        assert!(
            app.jobs.is_empty() && app.notice.is_empty(),
            "{}",
            app.notice
        );
        let check = |s: &model::Session| {
            assert!(s.draft.text.is_empty() && !s.interrupted);
            assert_eq!(s.history.len(), 2);
            assert_eq!(s.history[0].body, "Earlier reply");
            assert!(s.history[1].body.contains("context cleared"));
            assert_eq!(
                s.queue
                    .iter()
                    .map(|q| q.draft.text.as_str())
                    .collect::<Vec<_>>(),
                ["Keep this message", "Then this one"]
            );
            for provider in BOTH {
                for mode in [false, true] {
                    assert_eq!(
                        s.thread(provider, mode).id.is_none(),
                        (provider, mode) == (p, freehand)
                    );
                }
            }
        };
        let s = app.desk.session();
        assert_eq!((s.paused, s.staged), (!staged, staged));
        check(s);
        let desk = saved(app)?;
        assert!(desk.session().paused);
        check(desk.session());
    }
    Ok(())
}

#[test]
fn paused_clear_respects_live_context_and_explicit_queue_order() -> Result<()> {
    let (dir, mut app, ctx) = app()?;
    let s = app.desk.session_mut();
    s.folders = vec![dir.path().to_owned()];
    s.paused = true;
    s.draft.text = "Keep waiting".into();
    s.push(Pending {
        order: s.order.clone(),
        draft: s.draft.clone(),
    })?;
    s.draft.text = "/clear".into();
    app.submit(&ctx, false)?;
    assert!(app.notice.starts_with("No conversation"));
    let s = app.desk.session_mut();
    assert!(s.paused && s.queue.len() == 1 && s.history.is_empty());
    let i = s.order.primary() as usize;
    s.threads[i].id = Some("live".into());
    s.background[i] = true;
    s.draft.text = "/clear".into();
    assert!(app.submit(&ctx, false).is_err());
    let s = app.desk.session_mut();
    assert!(s.has_context(&s.order) && s.draft.text == "/clear");
    s.background[i] = false;
    app.submit(&ctx, true)?;
    app.dispatch(&ctx);
    let s = app.desk.session();
    assert!(s.paused && s.has_context(&s.order) && s.queue.len() == 2);
    assert_eq!(s.queue[0].draft.text, "Keep waiting");
    assert!(s.queue[1].order.clear && s.draft.text.is_empty());
    Ok(())
}
