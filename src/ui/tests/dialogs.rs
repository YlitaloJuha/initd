//! Dialogs, menus and popovers that come and go, and which click or key still
//! counts while they do.
use super::*;
use egui::accesskit::{self, Action};
use egui::{Event, FullOutput, Modifiers, PointerButton, Pos2, Rect, TextureHandle, pos2, vec2};
use motion::dialog::{seen, settle, watch};

const SIZE: [u32; 2] = [1060, 730];
/// Of a screen with 100 frames a second.
const FRAME: f64 = 0.01;
const TEXT: &str = "Your draft is unchanged. No message was sent.";

fn terminal() -> Dialog {
    Dialog::Terminal("/mcp".into())
}

fn next(app: &mut App, ctx: &Context, events: Vec<Event>) -> FullOutput {
    let time = ctx.input(|i| i.time) + FRAME;
    frame(app, ctx, SIZE, time, events)
}

/// Until everything stands still.
fn rest(app: &mut App, ctx: &Context) -> FullOutput {
    for _ in 0..80 {
        next(app, ctx, vec![]);
    }
    next(app, ctx, vec![])
}

/// How high a text is and how much of it is to be seen, unless it is not there.
fn look(out: &FullOutput, text: &str) -> Option<(f32, f32)> {
    let mut found = texts(out).filter(|t| t.galley.text() == text);
    let found = found.next_back()?;
    Some((found.pos.y, found.opacity_factor))
}

/// How dark the window behind a dialog is.
fn dim(out: &FullOutput, size: [u32; 2]) -> u8 {
    let window = Rect::from_min_size(Pos2::ZERO, vec2(size[0] as f32, size[1] as f32));
    let dims = out.shapes.iter().filter_map(|s| match &s.shape {
        egui::Shape::Rect(r) if r.rect.contains_rect(window) && r.fill.to_opaque() == BLACK => {
            Some(r.fill.a())
        }
        _ => None,
    });
    dims.max().unwrap_or(0)
}
const BLACK: Color32 = Color32::BLACK;

fn bounds(out: &FullOutput, name: &str) -> Option<accesskit::Rect> {
    let tree = out.platform_output.accesskit_update.as_ref().unwrap();
    let mut nodes = tree.nodes.iter().map(|(_, node)| node);
    nodes.find(|node| node.label() == Some(name))?.bounds()
}

fn wait(out: &FullOutput) -> Duration {
    out.viewport_output[&egui::ViewportId::ROOT].repaint_delay
}

#[test]
fn a_dialog_eases_in_and_leaves_even_faster() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    ctx.enable_accesskit();
    rest(&mut app, &ctx);
    app.dialog = terminal();
    let mut seen = vec![];
    let mut dims = vec![];
    let first = next(&mut app, &ctx, vec![]);
    // egui knows its full size, and with it the middle, only in the second frame.
    let place = |out: &FullOutput| bounds(out, "Close").expect("in every frame").y0;
    let near = place(&first);
    let mut out = first;
    let mut top = None;
    while wait(&out) == Duration::ZERO {
        // Only the picture moves.
        if !seen.is_empty() {
            assert_eq!(*top.get_or_insert(place(&out)), place(&out));
            assert!((place(&out) - near).abs() < 2.);
        }
        seen.push(look(&out, TEXT).expect("in every frame"));
        dims.push(dim(&out, SIZE));
        assert!(seen.len() < 99, "it never stands still");
        out = next(&mut app, &ctx, vec![]);
    }
    let (y, full) = look(&out, TEXT).unwrap();
    assert!(full == 1. && dim(&out, SIZE) == 100);
    // About 0.12 s, with a small rise and more of it in each frame.
    assert!((8..=12).contains(&seen.len()), "{seen:?}");
    assert!(seen[0].1 > 0. && seen[0].1 < 0.5 && dims[0] > 0 && dims[0] < 50);
    assert!(seen[0].0 > y + 2. && seen[0].0 <= y + 6.);
    let better = |w: &[(f32, f32)]| w[1].0 <= w[0].0 && w[1].1 > w[0].1;
    assert!(seen.windows(2).all(better), "{seen:?}");
    assert!(dims.is_sorted());

    app.dialog = Dialog::None;
    let mut left = vec![];
    let mut dims = vec![];
    loop {
        let out = next(&mut app, &ctx, vec![]);
        assert!(bounds(&out, "Close").is_none(), "only a picture is left");
        let Some(look) = look(&out, TEXT) else {
            assert_eq!(dim(&out, SIZE), 0);
            break;
        };
        left.push(look);
        dims.push(dim(&out, SIZE));
        assert_eq!(wait(&out), Duration::ZERO);
    }
    assert!((4..=7).contains(&left.len()), "{left:?}");
    assert!(
        left[0].1 < 1. && dims[0] < 100,
        "it leaves in the first frame"
    );
    let less = |w: &[(f32, f32)]| w[1].0 >= w[0].0 && w[1].1 < w[0].1;
    assert!(left.windows(2).all(less), "{left:?}");
    assert!(dims.iter().rev().is_sorted());
    Ok(())
}

#[test]
fn with_reduce_motion_a_dialog_is_there_and_gone_at_once() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    app.desk.appearance.reduce_motion = true;
    let before = rest(&mut app, &ctx);
    app.dialog = terminal();
    let out = next(&mut app, &ctx, vec![]);
    assert_eq!((look(&out, TEXT).unwrap().1, dim(&out, SIZE)), (1., 100));
    let there = look(&next(&mut app, &ctx, vec![]), TEXT);
    assert_eq!(look(&rest(&mut app, &ctx), TEXT), there);
    app.dialog = Dialog::None;
    let out = next(&mut app, &ctx, vec![]);
    assert_eq!((look(&out, TEXT), dim(&out, SIZE)), (None, 0));
    assert!(!seen(&ctx));
    let out = rest(&mut app, &ctx);
    assert_eq!(wait(&out), wait(&before));
    Ok(())
}

/// More fonts move all letters, so an older picture of a text would show others or none.
#[test]
fn a_dialog_that_leaves_is_gone_once_letters_of_another_script_come() -> Result<()> {
    for (reply, stays) in [("Done", true), ("完成", false)] {
        let (_dir, mut app, ctx) = app()?;
        ctx.enable_accesskit();
        app.dialog = terminal();
        assert!(look(&rest(&mut app, &ctx), TEXT).is_some());
        app.dialog = Dialog::None;
        next(&mut app, &ctx, vec![]);
        let history = &mut app.desk.session_mut().history;
        history.push(asked("You · Claude", reply));
        for _ in 0..2 {
            let out = next(&mut app, &ctx, vec![]);
            assert_eq!(look(&out, TEXT).is_some(), stays, "{reply}");
        }
    }
    Ok(())
}

#[test]
fn a_dialog_takes_no_frame_after_it_has_moved() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    // Only Flick moves, a few times in a second.
    assert!(wait(&rest(&mut app, &ctx)) > Duration::ZERO);
    let path = media::store(&app.store.media, image::RgbaImage::new(40, 30))?;
    app.desk.session_mut().draft.images.push(path.clone());
    for (n, (dialog, viewer)) in [
        (Dialog::Help, false),
        (terminal(), false),
        (Dialog::Stats, false),
        (Dialog::About, false),
        (Dialog::None, true),
        (Dialog::None, false),
    ]
    .into_iter()
    .enumerate()
    {
        app.dialog = dialog;
        if viewer {
            app.preview(&ctx, path.clone(), None);
            loaded(&mut app, &ctx, &path, true)?;
        } else {
            app.paint.editor = None;
        }
        assert_eq!(wait(&next(&mut app, &ctx, vec![])), Duration::ZERO);
        for _ in 0..14 {
            next(&mut app, &ctx, vec![]);
        }
        // What was read in the background asks for a frame too, but only once.
        let asked = (0..20)
            .take_while(|_| wait(&next(&mut app, &ctx, vec![])) == Duration::ZERO)
            .count();
        assert!(asked < 4, "{n}: {asked}");
    }
    Ok(())
}

#[test]
fn one_dialog_after_the_other_keeps_the_window_dark() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    app.dialog = Dialog::Help;
    rest(&mut app, &ctx);
    app.dialog = terminal();
    for _ in 0..20 {
        assert_eq!(dim(&next(&mut app, &ctx, vec![]), SIZE), 100);
    }
    // Another page of the settings is the same dialog.
    app.dialog = Dialog::Appearance;
    rest(&mut app, &ctx);
    app.dialog = Dialog::About;
    let out = next(&mut app, &ctx, vec![]);
    assert_eq!(look(&out, "Settings").unwrap().1, 1.);
    Ok(())
}

/// The one the user goes back to can be on its way out.
#[test]
fn a_dialog_that_comes_back_goes_on_from_where_it_was() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    app.dialog = terminal();
    rest(&mut app, &ctx);
    app.dialog = Dialog::None;
    next(&mut app, &ctx, vec![]);
    let out = next(&mut app, &ctx, vec![]);
    let (_, left) = look(&out, TEXT).unwrap();
    app.dialog = terminal();
    let out = next(&mut app, &ctx, vec![]);
    assert!(look(&out, TEXT).unwrap().1 > left);
    assert_eq!(count(&out, TEXT), 1);
    Ok(())
}

#[test]
fn a_dialog_fits_a_small_window_while_it_moves() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    ctx.enable_accesskit();
    let size = [790, 570];
    let window = Rect::from_min_size(Pos2::ZERO, vec2(790., 570.));
    let mut time = 1.;
    let mut step = |app: &mut App, size, events| {
        time += FRAME;
        frame(app, &ctx, size, time, events)
    };
    step(&mut app, size, vec![]);
    for dialog in [Dialog::Help, Dialog::Setup, Dialog::Schedule, terminal()] {
        app.dialog = dialog;
        for _ in 0..50 {
            let out = step(&mut app, size, vec![]);
            let close = bounds(&out, "Close").or_else(|| bounds(&out, "Close settings"));
            let close = close.expect("a way out in every frame");
            let place = Rect::from_min_max(
                pos2(close.x0 as f32, close.y0 as f32),
                pos2(close.x1 as f32, close.y1 as f32),
            );
            assert!(window.contains_rect(place), "{place:?}");
        }
        app.dialog = Dialog::None;
        step(&mut app, size, vec![]);
        assert!(seen(&ctx));
    }
    // The picture was made for another size.
    let out = step(&mut app, [600, 500], vec![]);
    assert!(!shows(&out, TEXT) && dim(&out, [600, 500]) == 0 && !seen(&ctx));
    Ok(())
}

/// The name of what has the keyboard.
fn focused(out: &FullOutput) -> Option<String> {
    let tree = out.platform_output.accesskit_update.as_ref().unwrap();
    let node = tree.nodes.iter().find(|(id, _)| *id == tree.focus);
    node.and_then(|(_, n)| n.label().map(str::to_owned))
}

fn escape() -> Vec<Event> {
    [true, false]
        .map(|down| key_with(Key::Escape, down, Modifiers::NONE))
        .into()
}

/// What a screen reader asks of a control.
fn request(out: &FullOutput, name: &str, action: Action) -> Event {
    let tree = out.platform_output.accesskit_update.as_ref().unwrap();
    let mut nodes = tree.nodes.iter();
    let node = nodes.find(|(_, node)| node.label() == Some(name));
    let target = node.unwrap_or_else(|| panic!("no {name}")).0;
    Event::AccessKitActionRequest(accesskit::ActionRequest {
        action,
        target,
        data: None,
    })
}

#[test]
fn the_keyboard_is_in_the_dialog_at_once_and_back_as_soon_as_it_leaves() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    ctx.enable_accesskit();
    app.focus_prompt = true;
    let out = rest(&mut app, &ctx);
    assert_eq!(focused(&out).as_deref(), Some("Message"));
    let usage = key_with(Key::U, true, command());
    let time = ctx.input(|i| i.time) + FRAME;
    let out = frame_at_scale(&mut app, &ctx, SIZE, time, vec![usage], 1., command());
    assert!(app.dialog == Dialog::Stats && bounds(&out, "Close").is_some());
    // What is typed goes no longer to the message box.
    next(&mut app, &ctx, typed("lost"));
    assert_eq!(app.desk.session().draft.text, "");
    next(&mut app, &ctx, escape());
    let out = next(&mut app, &ctx, typed("back"));
    assert!(seen(&ctx) && focused(&out).as_deref() == Some("Message"));
    assert_eq!(app.desk.session().draft.text, "back");

    // A picture leads back to what has opened it.
    let path = media::store(&app.store.media, image::RgbaImage::new(40, 30))?;
    app.desk.session_mut().draft.images.push(path);
    let out = rest(&mut app, &ctx);
    let name = "Preview and annotate";
    next(&mut app, &ctx, vec![request(&out, name, Action::Focus)]);
    next(&mut app, &ctx, vec![key(Key::Enter)]);
    next(
        &mut app,
        &ctx,
        vec![key_with(Key::Enter, false, Modifiers::NONE)],
    );
    assert!(app.paint.editor.is_some());
    rest(&mut app, &ctx);
    next(&mut app, &ctx, escape());
    let out = next(&mut app, &ctx, vec![]);
    assert!(seen(&ctx) && app.paint.editor.is_none());
    assert_eq!(focused(&out).as_deref(), Some(name));
    Ok(())
}

#[test]
fn whoever_does_not_quit_goes_on_writing() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    ctx.enable_accesskit();
    app.focus_prompt = true;
    running(&mut app, &ctx, Provider::Claude, working(), 3);
    let out = rest(&mut app, &ctx);
    assert_eq!(focused(&out).as_deref(), Some("Message"));
    let mut input = egui::RawInput {
        screen_rect: Some(ctx.content_rect()),
        time: Some(ctx.input(|i| i.time) + FRAME),
        ..Default::default()
    };
    let window = input.viewports.get_mut(&egui::ViewportId::ROOT).unwrap();
    window.events.push(egui::ViewportEvent::Close);
    let _ = ctx.run(input, |ctx| app.render(ctx));
    assert!(app.dialog == Dialog::Closing);
    rest(&mut app, &ctx);
    next(&mut app, &ctx, escape());
    assert!(app.dialog == Dialog::None);
    rest(&mut app, &ctx);
    next(&mut app, &ctx, typed("Go on."));
    assert_eq!(app.desk.session().draft.text, "Go on.");
    Ok(())
}

#[test]
fn a_viewer_keeps_its_picture_until_it_has_left() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    let path = media::store(&app.store.media, image::RgbaImage::new(40, 30))?;
    let pictures = |out: &FullOutput| {
        let ids = out.shapes.iter().map(|s| s.shape.texture_id());
        ids.collect::<std::collections::HashSet<_>>()
    };
    let before = pictures(&rest(&mut app, &ctx));
    app.preview(&ctx, path.clone(), None);
    loaded(&mut app, &ctx, &path, true)?;
    let shown = pictures(&rest(&mut app, &ctx));
    let [id] = shown.difference(&before).collect::<Vec<_>>()[..] else {
        bail!("{shown:?}");
    };
    let kept = || ctx.tex_manager().read().meta(*id).is_some();
    app.paint.editor = None;
    let mut frames = 0;
    loop {
        let out = next(&mut app, &ctx, vec![]);
        if !seen(&ctx) {
            break;
        }
        frames += 1;
        assert!(kept() && pictures(&out).contains(id));
    }
    assert!(frames > 3 && !kept());
    Ok(())
}

#[test]
fn a_menu_and_the_box_for_a_quote_leave_as_fast() -> Result<()> {
    let (dir, mut app, ctx) = app()?;
    ctx.enable_accesskit();
    let menu = egui::Id::new("composer models");
    rest(&mut app, &ctx);
    egui::Popup::open_id(&ctx, menu);
    let item = "Reasoning";
    let mut parts = vec![];
    for _ in 0..12 {
        let out = next(&mut app, &ctx, vec![]);
        parts.extend(look(&out, item).map(|look| look.0));
    }
    assert!(parts[0] > *parts.last().unwrap() + 1., "{parts:?}");
    let still = look(&rest(&mut app, &ctx), item).expect("a menu");
    // Nothing was drawn for some time when a key closes it.
    egui::Popup::close_id(&ctx, menu);
    let time = ctx.input(|i| i.time) + 5.;
    let out = render(&mut app, &ctx, SIZE, time);
    let part = look(&out, item).expect("its picture").1;
    assert!(part > 0. && part < still.1 && bounds(&out, item).is_none());
    assert!(!shows(&rest(&mut app, &ctx), item));

    let (_other, mut app, ctx) = super::app()?;
    chat_transcript::example(&mut app, dir.path());
    let out = rest(&mut app, &ctx);
    let (rect, _) = chat_transcript::text_rect(&out, "Every order pays");
    let (from, to) = (rect.left_top(), rect.right_bottom());
    let inset = vec2(0.5, 4.);
    let out = chat_transcript::select(&mut app, &ctx, SIZE, from + inset, to - inset);
    let quote = label_pos(&out, "Quote");
    tap(&mut app, &ctx, SIZE, quote, PointerButton::Primary);
    let hint = "Add an optional comment…";
    let part = |out: &FullOutput| look(out, hint).map(|look| look.1);
    let first = part(&next(&mut app, &ctx, vec![])).expect("the box");
    assert!(first > 0. && first < 1., "{first}");
    assert_eq!(part(&rest(&mut app, &ctx)), Some(1.));
    next(&mut app, &ctx, escape());
    let left = part(&next(&mut app, &ctx, vec![])).expect("its picture");
    assert!(left > 0. && left < 1., "{left}");
    // No page of the browser is behind it.
    assert!(!seen(&ctx));
    assert_eq!(part(&rest(&mut app, &ctx)), None);
    Ok(())
}

/// A native page is above everything that initd draws.
#[cfg(any(windows, target_os = "macos"))]
#[test]
fn a_page_stays_away_until_the_dialog_or_menu_has_left() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    ctx.enable_accesskit();
    app.dock.loaded_browser("https://example.org/");
    rest(&mut app, &ctx);
    assert!(app.dock.page_on_screen() && !app.dock.away_from_page());
    let models = egui::Id::new("composer models");
    for menu in [false, true] {
        if menu {
            egui::Popup::open_id(&ctx, models);
        } else {
            app.dialog = terminal();
        }
        next(&mut app, &ctx, vec![]);
        assert!(!app.dock.page_on_screen(), "gone in the first frame");
        rest(&mut app, &ctx);
        if menu {
            egui::Popup::close_id(&ctx, models);
        } else {
            app.dialog = Dialog::None;
        }
        let text = if menu { "Reasoning" } else { TEXT };
        let mut frames = 0;
        loop {
            let out = next(&mut app, &ctx, vec![]);
            assert_eq!(app.dock.page_on_screen(), !shows(&out, text));
            #[cfg(target_os = "macos")]
            assert_eq!(app.dock.away_from_page(), shows(&out, text));
            assert_eq!(app.hides_pages(&ctx), shows(&out, text));
            if !shows(&out, text) {
                break;
            }
            frames += 1;
        }
        assert!((3..10).contains(&frames), "{frames}");
    }
    Ok(())
}

/// Every question in the app has a name of its own, and keeps it.
#[test]
fn a_question_about_something_else_is_another_one() -> Result<()> {
    let (_dir, mut app, _ctx) = app()?;
    let mut ask = |dialog| {
        app.dialog = dialog;
        app.question()
    };
    let none = ask(Dialog::None);
    assert_eq!(none, None);
    let questions = [
        Dialog::Help,
        Dialog::Closing,
        Dialog::Setup,
        Dialog::Remove(0),
        Dialog::Remove(1),
        Dialog::Connect(Provider::Claude),
        Dialog::Connect(Provider::Codex),
        Dialog::Unsafe(Provider::Codex, "danger-full-access".into()),
        Dialog::Unsafe(Provider::Claude, "bypassPermissions".into()),
        #[cfg(any(windows, target_os = "macos"))]
        Dialog::DiscardNote(1),
        #[cfg(any(windows, target_os = "macos"))]
        Dialog::DiscardNote(2),
        #[cfg(any(windows, target_os = "macos"))]
        Dialog::SetUp(vec!["a".into(), "b".into()], false),
        #[cfg(any(windows, target_os = "macos"))]
        Dialog::SetUp(vec!["b".into()], false),
    ];
    let all: std::collections::HashSet<_> = questions.iter().cloned().map(&mut ask).collect();
    assert_eq!(all.len(), questions.len());
    assert_eq!(ask(Dialog::Appearance), ask(Dialog::About));
    #[cfg(any(windows, target_os = "macos"))]
    for always in [true, false] {
        assert!(all.contains(&ask(Dialog::SetUp(vec!["b".into()], always))));
    }
    Ok(())
}

/// A window with a button in all of it, and questions in front of that.
struct Small {
    ctx: Context,
    time: f64,
    question: Option<u8>,
    /// What to ask after an answer.
    then: Vec<u8>,
    unasked: bool,
    /// The question and the answer to it.
    said: Vec<(u8, bool)>,
    /// What the window behind has heard.
    behind: Vec<&'static str>,
    /// How often anything at all was clicked, which closes menus.
    clicks: usize,
    picture: Option<TextureHandle>,
}

const MIDDLE: Pos2 = pos2(200., 150.);

impl Small {
    fn new() -> Self {
        let ctx = Context::default();
        ctx.enable_accesskit();
        let mut small = Self {
            ctx,
            time: 1.,
            question: None,
            then: vec![],
            unasked: false,
            said: vec![],
            behind: vec![],
            clicks: 0,
            picture: None,
        };
        small.after(0., vec![]);
        small
    }

    /// Shows a question that nobody has clicked for, and waits until it takes answers.
    fn asked() -> Self {
        let mut small = Self::new();
        small.question = Some(1);
        small.after(0.01, vec![]);
        small.after(0.5, vec![]);
        small
    }

    fn after(&mut self, seconds: f64, events: Vec<Event>) -> FullOutput {
        self.time += seconds;
        let mut input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(400., 300.))),
            time: Some(self.time),
            events,
            ..Default::default()
        };
        let ctx = self.ctx.clone();
        watch(&ctx, &mut input, false);
        ctx.run(input, |ctx| self.draw(ctx))
    }

    fn draw(&mut self, ctx: &Context) {
        egui::CentralPanel::default().show(ctx, |ui| {
            let whole = ui.max_rect();
            if ui.put(whole, Button::new("Behind")).clicked() {
                self.behind.push("click");
            }
        });
        self.clicks += usize::from(ctx.input(|i| i.pointer.any_click()));
        let keys = |key| ctx.input(|i| i.key_pressed(key));
        let Some(question) = self.question else {
            for (key, name) in [(Key::Enter, "enter"), (Key::Escape, "escape")] {
                if keys(key) {
                    self.behind.push(name);
                }
            }
            return settle(ctx, None);
        };
        let id = egui::Id::new("question");
        let modal = motion::dialog::Dialog::new(id, id.with(question))
            .unasked(self.unasked)
            .show(ctx, |ui| {
                if let Some(picture) = &self.picture {
                    ui.image((picture.id(), vec2(20., 20.)));
                }
                let yes = Button::new("Yes").min_size(vec2(120., 32.));
                let yes = ui.add(yes);
                let menu = egui::Popup::from_response(&yes).id(egui::Id::new("menu"));
                menu.open_memory(None).show(|ui| ui.label("Item"));
                yes.clicked() || keys(Key::Enter)
            });
        if modal.inner || modal.should_close() {
            self.said.push((question, modal.inner));
            self.question = (!self.then.is_empty()).then(|| self.then.remove(0));
        }
        settle(ctx, self.question.map(|q| id.with(q)));
    }

    /// Presses and lets go, a frame each.
    fn click(&mut self, seconds: f64) {
        let [press, release] = [true, false].map(|pressed| vec![primary(MIDDLE, pressed)]);
        self.after(seconds, [hover(MIDDLE), press].concat());
        self.after(0.05, release);
    }

    fn tap(&mut self, seconds: f64, key: Key) {
        self.after(seconds, vec![key_with(key, true, Modifiers::NONE)]);
        self.after(0.03, vec![key_with(key, false, Modifiers::NONE)]);
    }

    /// As a screen reader does.
    fn choose(&mut self, seconds: f64) {
        let out = self.after(seconds, vec![]);
        self.after(0., vec![request(&out, "Yes", Action::Click)]);
    }
}

const YES: (u8, bool) = (1, true);

#[test]
fn a_double_click_answers_once_and_the_rest_is_for_what_is_behind() {
    let mut small = Small::asked();
    small.click(0.);
    assert_eq!(small.said, [YES], "at once");
    assert!(seen(&small.ctx), "still on its way out");
    // It must not swallow this one, and it cannot answer again.
    small.click(0.01);
    assert_eq!((small.said, small.behind), (vec![YES], vec!["click"]));

    // Two presses that arrive in one slow frame. Nobody has seen yet what is behind it.
    let mut small = Small::asked();
    let twice = [true, false, true, false].map(|pressed| primary(MIDDLE, pressed));
    small.after(0., [hover(MIDDLE), twice.into()].concat());
    small.after(0.35, vec![]);
    small.after(0.01, vec![]);
    assert_eq!((small.said, small.behind), (vec![YES], vec![]));
}

#[test]
fn enter_and_escape_go_past_a_question_that_leaves() {
    for first in [Key::Enter, Key::Escape] {
        let mut small = Small::asked();
        small.tap(0., first);
        assert_eq!(small.said, [(1, first == Key::Enter)]);
        assert!(seen(&small.ctx) && small.behind.is_empty());
        let (other, name) = match first {
            Key::Enter => (Key::Escape, "escape"),
            _ => (Key::Enter, "enter"),
        };
        small.tap(0., other);
        assert_eq!((small.said.len(), &*small.behind), (1, &[name][..]));
    }
}

/// Enter does it again when it is held or pressed twice. Escape closes one thing after the other.
#[test]
fn a_key_that_answered_does_nothing_else_until_it_is_pressed_anew() {
    let held = |key| vec![key_with(key, true, Modifiers::NONE)];
    let mut small = Small::asked();
    small.after(0., held(Key::Enter));
    for _ in 0..30 {
        small.after(0.05, held(Key::Enter));
    }
    small.after(0.01, vec![key_with(Key::Enter, false, Modifiers::NONE)]);
    assert_eq!((small.said.len(), small.behind.len()), (1, 0));
    small.tap(0.01, Key::Enter);
    assert_eq!(small.behind, ["enter"]);

    let mut small = Small::asked();
    small.tap(0., Key::Enter);
    small.tap(0.1, Key::Enter);
    assert!(small.behind.is_empty());
    small.tap(0.4, Key::Enter);
    assert_eq!(small.behind, ["enter"]);

    let mut small = Small::asked();
    small.tap(0., Key::Escape);
    small.tap(0.1, Key::Escape);
    assert_eq!(small.behind, ["escape"]);
}

#[test]
fn a_question_in_the_place_of_another_takes_no_answer_at_first() {
    let answers: [fn(&mut Small, f64); 4] = [
        Small::click,
        |small, seconds| small.tap(seconds, Key::Enter),
        |small, seconds| small.tap(seconds, Key::Escape),
        Small::choose,
    ];
    for (n, answer) in answers.into_iter().enumerate() {
        let mut small = Small::asked();
        small.then = vec![2, 3];
        answer(&mut small, 0.);
        assert_eq!((small.said.len(), small.question), (1, Some(2)), "{n}");
        answer(&mut small, 0.01);
        answer(&mut small, 0.2);
        assert_eq!((small.said.len(), small.question), (1, Some(2)), "{n}");
        answer(&mut small, 0.4);
        assert_eq!((small.said.len(), small.question), (2, Some(3)), "{n}");
        assert!(small.behind.is_empty(), "{n}");

        // One that comes by itself, just before the click meant for the old one.
        let mut small = Small::asked();
        small.question = Some(2);
        small.after(0.01, vec![]);
        answer(&mut small, 0.05);
        assert!(small.said.is_empty(), "{n}");
        answer(&mut small, 0.5);
        assert_eq!(small.said.len(), 1, "{n}");
    }
}

#[test]
fn a_press_that_began_on_another_question_does_not_answer() {
    let mut small = Small::asked();
    small.after(0., [hover(MIDDLE), vec![primary(MIDDLE, true)]].concat());
    small.question = Some(2);
    small.after(0.01, vec![]);
    // egui itself takes a longer press for no click.
    small.after(0.1, vec![primary(MIDDLE, false)]);
    assert!(small.said.is_empty(), "{:?}", small.said);
    small.click(0.4);
    assert_eq!(small.said, [(2, true)]);
}

/// Enter goes down in the pause, and stays down while the question goes away by itself.
#[test]
fn a_key_from_the_pause_is_not_for_what_is_behind() {
    let held = || vec![key_with(Key::Enter, true, Modifiers::NONE)];
    let mut small = Small::asked();
    small.question = Some(2);
    small.after(0.01, vec![]);
    small.after(0.1, held());
    small.question = None;
    for _ in 0..30 {
        small.after(0.05, held());
    }
    assert!(small.said.is_empty() && small.behind.is_empty());
    small.after(0.01, vec![key_with(Key::Enter, false, Modifiers::NONE)]);
    small.tap(0.5, Key::Enter);
    assert_eq!(small.behind, ["enter"]);
}

/// It takes what came while the question was drawn. Without it, the first click a while later
/// would count as that. With Reduce motion nothing else asks for a frame.
#[test]
fn a_new_question_asks_for_one_more_frame() {
    let mut small = Small::new();
    small.ctx.all_styles_mut(|style| style.animation_time = 0.);
    for question in [1, 2] {
        for _ in 0..3 {
            small.after(0.01, vec![]);
        }
        assert!(wait(&small.after(0.01, vec![])) > Duration::ZERO);
        small.question = Some(question);
        assert_eq!(wait(&small.after(0.01, vec![])), Duration::ZERO);
    }
}

/// Enter answers in the frame in which the button goes up.
#[test]
fn a_button_that_is_up_again_costs_no_click() {
    let beside = pos2(200., 280.);
    let mut small = Small::asked();
    small.then = vec![2];
    small.after(0.1, [hover(beside), vec![primary(beside, true)]].concat());
    let [enter, up] = [true, false].map(|down| key_with(Key::Enter, down, Modifiers::NONE));
    small.after(0.1, vec![enter, primary(beside, false), up]);
    small.after(0.01, vec![]);
    assert!(!small.ctx.input(|i| i.pointer.any_down()));
    small.click(0.5);
    assert_eq!(small.said, [YES, (2, true)]);
}

/// egui would take the next click for one on what was under the first.
#[test]
fn a_button_that_went_up_unheard_answers_nothing() {
    let mut small = Small::asked();
    small.after(0.1, [hover(MIDDLE), vec![primary(MIDDLE, true)]].concat());
    small.question = Some(2);
    small.after(0.01, vec![]);
    small.after(5., vec![]);
    let beside = pos2(200., 200.);
    let [press, release] = [true, false].map(|pressed| vec![primary(beside, pressed)]);
    small.after(0.1, [hover(beside), press].concat());
    small.after(0.05, release);
    assert!(small.said.is_empty(), "{:?}", small.said);
    small.click(0.5);
    assert_eq!(small.said, [(2, true)]);
}

/// The frame that shows what the first click has opened takes a second.
#[test]
fn a_double_click_answers_nothing_it_has_opened_also_when_that_is_slow() {
    for key in [false, true] {
        let mut small = Small::new();
        small.click(0.1);
        small.question = Some(1);
        small.after(0.01, vec![]);
        if key {
            // A key was pressed for what the user has opened.
            small.tap(1., Key::Enter);
        } else {
            let twice = [true, false].map(|pressed| primary(MIDDLE, pressed));
            small.after(1., [hover(MIDDLE), twice.into()].concat());
        }
        assert_eq!(small.said.len(), usize::from(key), "{:?}", small.said);
        small.question = Some(1);
        small.after(0.01, vec![]);
        small.after(0.01, vec![]);
        small.click(0.5);
        assert_eq!(small.said.len(), 1 + usize::from(key));
    }
}

#[test]
fn a_slow_frame_does_not_use_up_the_pause() {
    let mut small = Small::asked();
    small.question = Some(2);
    small.after(0.01, vec![]);
    // The frame that showed it took a second, and the click waited for its end.
    small.click(1.);
    assert!(small.said.is_empty(), "{:?}", small.said);
    small.click(0.4);
    assert_eq!(small.said, [(2, true)]);
}

/// Each answer is for the question that stands there when it is its turn.
#[test]
fn two_answers_in_one_slow_frame_are_not_for_two_questions() {
    let mut small = Small::asked();
    small.then = vec![2];
    let click = [true, false].map(|pressed| primary(MIDDLE, pressed));
    let enter = key_with(Key::Enter, true, Modifiers::NONE);
    let events = [vec![enter], hover(MIDDLE), click.into()].concat();
    small.after(0., events);
    small.after(0.01, vec![]);
    small.after(0.01, vec![]);
    assert_eq!((small.said, small.question), (vec![YES], Some(2)));
}

/// The second click of the one on what opens it. One elsewhere is meant.
#[test]
fn a_double_click_that_opens_a_question_does_not_answer_it() {
    for (away, answered) in [(vec2(0., 2.), false), (vec2(40., 0.), true)] {
        let mut small = Small::new();
        let at = MIDDLE + away;
        for pressed in [true, false] {
            small.after(0.03, [hover(at), vec![primary(at, pressed)]].concat());
        }
        assert_eq!(small.behind, ["click"]);
        small.question = Some(1);
        small.after(0.01, vec![]);
        small.after(0.01, vec![]);
        small.click(0.05);
        assert_eq!(!small.said.is_empty(), answered);
        small.click(0.4);
        assert_eq!(small.said, [YES]);
    }
}

#[test]
fn a_question_that_comes_unasked_takes_no_click_meant_for_something_else() {
    for unasked in [true, false] {
        let mut small = Small::new();
        small.unasked = unasked;
        small.question = Some(1);
        small.after(0.01, vec![]);
        small.click(0.1);
        assert_eq!(small.said.is_empty(), unasked);
        assert_eq!(
            (small.behind.len(), small.clicks),
            (0, usize::from(!unasked))
        );
    }
    // A key that comes with it was for what was there before.
    let mut small = Small::new();
    small.question = Some(1);
    small.tap(0.01, Key::Enter);
    assert!(small.said.is_empty());
    small.tap(0.5, Key::Enter);
    assert_eq!(small.said, [YES]);
}

#[test]
fn a_key_let_go_in_another_window_works_when_the_user_is_back() {
    let mut small = Small::asked();
    small.then = vec![2];
    small.after(0., vec![key(Key::Enter)]);
    small.after(0.1, vec![Event::WindowFocused(false)]);
    small.after(0.1, vec![Event::WindowFocused(true)]);
    small.tap(0.5, Key::Enter);
    assert_eq!(small.said, [YES, (2, true)]);
}

/// The picture of a menu is above the dialog that it belongs to, as the menu was.
#[test]
fn a_menu_in_a_dialog_leaves_in_front_of_it() {
    let mut small = Small::asked();
    let menu = egui::Id::new("menu");
    egui::Popup::open_id(&small.ctx, menu);
    small.after(0.1, vec![]);
    small.after(0.2, vec![]);
    egui::Popup::close_id(&small.ctx, menu);
    let out = small.after(0.01, vec![]);
    let order: Vec<_> = texts(&out).map(|t| t.galley.text()).collect();
    assert_eq!(order, ["Behind", "Yes", "Item"]);
}

type Draw<'a> = dyn FnMut(&mut App, &str, [u32; 2]) -> Result<()> + 'a;

/// A few moments with 60 frames a second. Rendered by `previews` with INITD_SHOTS=dialog-….
pub(super) fn previews(draw: &mut Draw) -> Result<()> {
    let (dir, mut app, _) = app()?;
    chat_transcript::example(&mut app, dir.path());
    for name in ["unsafe-in-1", "unsafe-in-3", "unsafe-in-9"] {
        draw(&mut app, &format!("dialog-{name}"), SIZE)?;
    }
    for name in ["unsafe-out-2", "unsafe-out-3", "unsafe-out-6"] {
        draw(&mut app, &format!("dialog-{name}"), SIZE)?;
    }
    for name in ["menu-in-3", "menu-in-9", "menu-out-2"] {
        draw(&mut app, &format!("dialog-{name}"), SIZE)?;
    }
    for name in ["schedule-in-3-small", "schedule-out-2-small"] {
        draw(&mut app, &format!("dialog-{name}"), [790, 570])?;
    }
    Ok(())
}

/// How long the frame before this one of a preview was on the screen.
pub(super) fn step(app: &mut App, ctx: &Context, name: &str, pass: usize) -> f64 {
    let Some((what, enters, _)) = moment(name) else {
        return 0.12;
    };
    let shows = match pass {
        0 => false,
        4 => true,
        LEAVES if !enters => false,
        _ => {
            return if pass < 4 || !enters && pass < LEAVES {
                0.12
            } else {
                1. / 60.
            };
        }
    };
    let menu = egui::Id::new("composer models");
    app.dialog = match what {
        _ if !shows => Dialog::None,
        "unsafe" => Dialog::Unsafe(Provider::Codex, "danger-full-access".into()),
        "schedule" => Dialog::Schedule,
        _ => Dialog::None,
    };
    if what == "menu" && shows {
        egui::Popup::open_id(ctx, menu);
    } else {
        egui::Popup::close_id(ctx, menu);
    }
    1. / 60.
}

/// The pass in which something leaves again.
const LEAVES: usize = 12;

/// `dialog-unsafe-in-2` is the second frame on the way in.
fn moment(name: &str) -> Option<(&str, bool, usize)> {
    let mut parts = name.strip_prefix("dialog-")?.split('-');
    let (what, way, n) = (parts.next()?, parts.next()?, parts.next()?);
    Some((what, way == "in", n.parse().ok()?))
}

/// The pass in which the picture is taken.
pub(super) fn last(name: &str) -> usize {
    moment(name).map_or(
        0,
        |(_, enters, n)| if enters { 3 + n } else { LEAVES - 1 + n },
    )
}

/// The frame that shows the question takes a second. What comes meanwhile is not for it, also if
/// it waits for one frame more.
#[test]
fn no_click_from_before_a_question_was_seen_answers_it() -> Result<()> {
    for (keys, clicks) in [("", 1), ("", 2), ("b", 1), ("b", 2)] {
        let (_dir, mut app, ctx) = find::opened(&[("a.txt", "old")])?;
        ctx.enable_accesskit();
        app.explorer.get_mut(&0).unwrap().docs[0].edit(|text| text.push('!'));
        rest(&mut app, &ctx);
        app.dialog = Dialog::Closing;
        let out = next(&mut app, &ctx, vec![]);
        let to = label_pos(&out, "Discard unsaved edits and close");
        let click = (0..clicks).flat_map(|_| [true, false].map(|down| primary(to, down)));
        let keys = if keys.is_empty() { vec![] } else { typed(keys) };
        let time = ctx.input(|i| i.time) + 1.;
        frame(
            &mut app,
            &ctx,
            SIZE,
            time,
            [keys, hover(to), click.collect()].concat(),
        );
        rest(&mut app, &ctx);
        assert!(app.dialog == Dialog::Closing && !app.ready_to_close);
        // The next one is a click like any other.
        next(
            &mut app,
            &ctx,
            [hover(to), vec![primary(to, true)]].concat(),
        );
        next(&mut app, &ctx, vec![primary(to, false)]);
        rest(&mut app, &ctx);
        assert!(app.ready_to_close);
    }
    Ok(())
}

#[test]
fn no_key_from_before_a_question_was_seen_answers_it() -> Result<()> {
    let (_dir, mut app, ctx) = find::opened(&[("a.txt", "old")])?;
    app.explorer.get_mut(&0).unwrap().docs[0].edit(|text| text.push('!'));
    rest(&mut app, &ctx);
    app.dialog = Dialog::Closing;
    next(&mut app, &ctx, vec![]);
    for left in [Dialog::Closing, Dialog::None] {
        let time = ctx.input(|i| i.time) + 1.;
        frame(&mut app, &ctx, SIZE, time, stroke(Key::Escape));
        rest(&mut app, &ctx);
        assert!(app.dialog == left);
    }
    Ok(())
}

/// The clicks from before still wait in the frame that hears the first one for the question.
#[test]
fn a_click_on_a_question_counts_in_slow_frames_too() -> Result<()> {
    let (_dir, mut app, ctx) = find::opened(&[("a.txt", "old")])?;
    app.explorer.get_mut(&0).unwrap().docs[0].edit(|text| text.push('!'));
    rest(&mut app, &ctx);
    app.dialog = Dialog::Closing;
    let out = next(&mut app, &ctx, vec![]);
    let to = label_pos(&out, "Discard unsaved edits and close");
    let click = || [true, false].map(|down| primary(to, down)).to_vec();
    let mut slow = |events| {
        let time = ctx.input(|i| i.time) + 0.4;
        frame(&mut app, &ctx, SIZE, time, events);
        app.ready_to_close
    };
    assert!(!slow([hover(to), click(), click()].concat()));
    assert!(!slow(click()), "it waits for the ones from before");
    assert!(slow(vec![]));
    Ok(())
}

/// The answer to a dialog has its own frame, and what was typed before it comes first.
#[test]
fn what_is_typed_right_before_a_click_in_a_dialog_counts() -> Result<()> {
    for clicks in 1..4 {
        let (dir, mut app, ctx) = find::opened(&[("a.txt", "old")])?;
        ctx.enable_accesskit();
        app.dialog = Dialog::NewFile {
            folder: model::normalise(dir.path())?,
            name: "main".into(),
            error: String::new(),
            focus: true,
        };
        let mut out = Default::default();
        for _ in 0..8 {
            out = find::send(&mut app, &ctx, vec![]);
        }
        let to = button_pos(&out, "Create file");
        let click = (0..clicks).flat_map(|_| [true, false].map(|down| primary(to, down)));
        find::send(
            &mut app,
            &ctx,
            [typed(".rs"), hover(to), click.collect()].concat(),
        );
        for _ in 0..4 {
            find::send(&mut app, &ctx, vec![]);
        }
        let made = |name: &str| dir.path().join(name).exists();
        assert!(made("main.rs") && !made("main"), "{clicks} clicks");
    }
    Ok(())
}
