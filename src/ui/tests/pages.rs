//! The pages that come in over the settings, at 100 frames a second.
use super::*;
use egui::{Id, Pos2, Rect, epaint::RectShape, pos2, vec2};
use settings::Page;

const SIZE: [u32; 2] = [1100, 720];
const SMALL: [u32; 2] = [790, 570];
const CLOSE: &str = "Back to settings";
const CODEX: Page = Page::Provider(Provider::Codex, false);

struct Film {
    _dir: tempfile::TempDir,
    app: App,
    ctx: Context,
    size: [u32; 2],
    scale: f32,
    out: egui::FullOutput,
    textures: HashMap<TextureId, ColorImage>,
}

impl Film {
    fn new(dialog: Dialog, size: [u32; 2]) -> Result<Self> {
        let (_dir, mut app, ctx) = app()?;
        ctx.enable_accesskit();
        provider_versions(&mut app);
        preferences::releases(&mut app);
        skillopt::storefront(&mut app);
        for (info, cli) in app.setup.info.iter_mut().zip(["claude", "codex"]) {
            info.exe = format!("/opt/homebrew/bin/{cli}").into();
        }
        app.edit_learning(Provider::Codex);
        app.dialog = dialog;
        let mut film = Self {
            _dir,
            app,
            ctx,
            size,
            scale: 1.,
            out: Default::default(),
            textures: HashMap::new(),
        };
        for _ in 0..4 {
            film.after(0.3, vec![]);
        }
        Ok(film)
    }

    fn after(&mut self, seconds: f64, events: Vec<egui::Event>) -> &egui::FullOutput {
        let time = self.ctx.input(|i| i.time) + seconds;
        let (app, ctx, none) = (&mut self.app, &self.ctx, egui::Modifiers::NONE);
        self.out = frame_at_scale(app, ctx, self.size, time, events, self.scale, none);
        for (id, delta) in std::mem::take(&mut self.out.textures_delta.set) {
            let ImageData::Color(image) = delta.image;
            let Some([x, y]) = delta.pos else {
                self.textures.insert(id, (*image).clone());
                continue;
            };
            let whole = self.textures.get_mut(&id).unwrap();
            for j in 0..image.height() {
                for k in 0..image.width() {
                    whole[(x + k, y + j)] = image[(k, j)];
                }
            }
        }
        &self.out
    }

    fn next(&mut self) -> &egui::FullOutput {
        self.after(0.01, vec![])
    }

    fn rest(&mut self) {
        for _ in 0..40 {
            self.next();
        }
    }

    /// Press and release before anything has moved on.
    fn click(&mut self, at: Pos2) {
        self.after(0.0001, hover(at));
        self.after(0.0001, vec![primary(at, true)]);
        self.after(0.0001, vec![primary(at, false)]);
    }

    fn node(&self, name: &str) -> Option<Rect> {
        let tree = self.out.platform_output.accesskit_update.as_ref().unwrap();
        let mut nodes = tree.nodes.iter().map(|(_, node)| node);
        let node = nodes.find(|node| node.label().is_some_and(|l| l.starts_with(name)))?;
        let r = node.bounds()?;
        let [x0, y0, x1, y1] = [r.x0, r.y0, r.x1, r.y1].map(|side| side as f32);
        Some(Rect::from_min_max(pos2(x0, y0), pos2(x1, y1)))
    }

    fn focused(&self) -> String {
        let tree = self.out.platform_output.accesskit_update.as_ref().unwrap();
        let node = tree.nodes.iter().find(|(id, _)| *id == tree.focus);
        node.and_then(|(_, node)| node.label().map(str::to_owned))
            .unwrap_or_default()
    }

    /// Open a page from its line, up to the frame that takes the click.
    fn open(&mut self, line: &str) {
        let at = self.node(line).unwrap_or_else(|| panic!("no {line}"));
        self.click(at.center());
        assert!(self.app.page_open(), "{line}");
    }

    fn window(&self) -> Rect {
        let area = Id::new(("dialog", "Settings"));
        egui::AreaState::load(&self.ctx, area).unwrap().rect()
    }

    /// Where the page is painted and how much of it can be seen.
    fn page(&self) -> Option<(Rect, u8)> {
        let size = self.window().shrink(23.).size();
        let shapes = self.out.shapes.iter().rev();
        shapes.into_iter().find_map(|s| match &s.shape {
            egui::Shape::Rect(RectShape {
                rect,
                corner_radius,
                fill,
                stroke,
                blur_width: 0.,
                ..
            }) if corner_radius.nw == 10
                && stroke.width == 1.
                && (rect.size() - size).length() < 1. =>
            {
                Some((*rect, fill.a()))
            }
            _ => None,
        })
    }

    /// Where a text of a page is painted and how much of it can be seen.
    fn text(&self, caption: &str) -> Option<(f32, f32)> {
        let text = texts(&self.out).rfind(|t| t.galley.text() == caption)?;
        Some((text.pos.x, text.opacity_factor))
    }

    /// Whether the page itself asked for another frame.
    fn moves(&self) -> bool {
        let causes = self.ctx.repaint_causes();
        let names = ["sheet.rs", "motion/page.rs", "motion\\page.rs"];
        let own = |file: &str| names.iter().any(|name| file.ends_with(name));
        causes.iter().any(|cause| own(cause.file))
    }

    /// The frames until the page is where it stays, with its places and how much is there.
    fn way(&mut self) -> Vec<(f32, u8)> {
        let mut way = vec![];
        for _ in 0..60 {
            self.next();
            way.extend(self.page().map(|(r, shown)| (r.left(), shown)));
            if !self.moves() {
                return way;
            }
        }
        panic!("It never comes to rest: {way:?}");
    }
}

/// More fonts move all letters, so an older picture of a page would show others or none.
#[test]
fn a_page_that_leaves_is_gone_once_letters_of_another_script_come() -> Result<()> {
    for (reply, stays) in [("Done", true), ("完成", false)] {
        let mut film = Film::new(CODEX.home(), SIZE)?;
        film.app.open_page(CODEX, None, &film.ctx);
        film.rest();
        film.after(0.01, stroke(Key::Escape));
        film.next();
        assert!(film.page().is_some());
        let history = &mut film.app.desk.session_mut().history;
        history.push(asked("You · Claude", reply));
        // Closing used up the second pass of the first frame, so the fonts come in the next.
        film.next();
        film.next();
        assert_eq!(film.page().is_some(), stays, "{reply}");
    }
    Ok(())
}

/// Every page that leads back to a section. The notes of one provider lead to its page.
const PAGES: [Page; 8] = [
    CODEX,
    Page::Provider(Provider::Claude, true),
    Page::Notes(None),
    Page::Rules,
    Page::Suggestions,
    Page::Learning,
    Page::Licenses,
    Page::Licenses,
];

#[test]
fn every_page_slides_in_and_back_out_and_then_rests() -> Result<()> {
    for (i, page) in PAGES.into_iter().enumerate() {
        // One of them in the smallest window.
        let size = [SIZE, SMALL][usize::from(i == 7)];
        let mut film = Film::new(page.home(), size)?;
        film.app.open_page(page, None, &film.ctx);
        film.next();
        assert!(film.page().is_none(), "the settings are painted once");
        let way = film.way();
        let rest = *way.last().unwrap();
        assert_eq!(rest.1, 255);
        assert!(way[0].1 == 0 && way[0].0 > rest.0 + 20., "{way:?}");
        // To the left and clearer in every frame, for at most 0.2 s.
        assert!((10..=20).contains(&way.len()), "{way:?}");
        assert!(
            way.windows(2).all(|p| p[0].0 >= p[1].0 && p[0].1 <= p[1].1),
            "{way:?}"
        );
        assert!(way[5].0 > rest.0 && way[2].1 < 255, "{way:?}");
        assert!(film.node(CLOSE).is_some());
        film.next();
        assert!(!film.moves(), "a page that rests asks for nothing");
        // The same way back, in less time.
        film.after(0.01, stroke(Key::Escape));
        assert!(!film.app.page_open() && film.app.dialog == page.home());
        let back = film.way();
        assert!(back.len() >= 2 && back.len() < way.len() - 4, "{back:?}");
        assert!(
            back.windows(2)
                .all(|p| p[0].0 <= p[1].0 && p[0].1 >= p[1].1),
            "{back:?}"
        );
        let last = *back.last().unwrap();
        assert!(
            back[0].0 > rest.0 && last.0 > back[0].0 && last.1 < back[0].1,
            "{back:?}"
        );
        assert!(film.page().is_none(), "nothing is left of it");
        film.next();
        assert!(film.page().is_none() && !film.moves());
    }
    Ok(())
}

#[cfg(unix)]
#[test]
fn the_page_of_a_plugin_takes_the_same_way_and_stays_until_it_is_gone() -> Result<()> {
    let mut film = Film::new(Dialog::Plugins, SIZE)?;
    crate::ui::plugins::demo::fill(&mut film.app.plugins);
    film.rest();
    crate::ui::plugins::demo::open(&mut film.app.plugins);
    film.app.sheet.open(&film.ctx, None);
    film.next();
    let way = film.way();
    assert!((10..=20).contains(&way.len()) && way[0].1 == 0);
    // What was on it is given back at once, and still shown.
    let shown: Vec<_> = texts(&film.out)
        .map(|t| t.galley.text().to_owned())
        .collect();
    film.app.close_plugin(&film.ctx);
    film.next();
    film.next();
    assert!(!film.app.plugins.opened() && film.node(CLOSE).is_none());
    let left: Vec<_> = texts(&film.out)
        .filter(|t| t.opacity_factor < 1.)
        .map(|t| t.galley.text())
        .collect();
    let on_page = |text: &&str| shown.iter().any(|old| old == text);
    assert!(left.len() > 10 && left.iter().all(on_page), "{left:?}");
    film.way();
    assert!(film.page().is_none());
    label_pos(&film.out, "Browse");
    assert!(texts(&film.out).all(|t| t.opacity_factor == 1.));
    Ok(())
}

#[test]
fn with_reduce_motion_a_page_is_there_and_gone_at_once() -> Result<()> {
    let mut film = Film::new(Dialog::Setup, SIZE)?;
    film.app.desk.appearance.reduce_motion = true;
    film.app.changed(&film.ctx);
    film.rest();
    film.open("Codex");
    film.next();
    film.next();
    let (at, shown) = film.page().unwrap();
    assert_eq!(shown, 255);
    film.next();
    assert_eq!(film.page(), Some((at, 255)));
    // Only the picture of what is behind it can still come.
    film.rest();
    assert_eq!(film.page(), Some((at, 255)));
    assert!(!film.moves());
    let notes = film.node("What’s new").unwrap();
    film.click(notes.center());
    film.next();
    let title = film.text("Codex release notes").unwrap();
    assert_eq!(title.1, 1.);
    assert!(film.text("Program").is_none(), "no rest of the page before");
    film.next();
    assert_eq!(film.text("Codex release notes"), Some(title));
    film.after(0.01, stroke(Key::Escape));
    film.next();
    assert!(film.text("Program").is_some_and(|(_, shown)| shown == 1.));
    film.after(0.01, stroke(Key::Escape));
    film.next();
    assert!(film.page().is_none() && !film.app.page_open());
    film.next();
    assert!(!film.moves());
    Ok(())
}

#[test]
fn a_click_on_the_way_hits_what_is_seen_there() -> Result<()> {
    let opened = || -> Result<(Film, Rect)> {
        let mut film = Film::new(Dialog::Setup, SIZE)?;
        film.open("Codex");
        film.rest();
        let rest = film.node(CLOSE).unwrap();
        film.after(0.01, stroke(Key::Escape));
        film.rest();
        film.open("Codex");
        for _ in 0..4 {
            film.next();
        }
        Ok((film, rest))
    };
    // The button is still beside its place, by some points.
    let (mut film, rest) = opened()?;
    let now = film.node(CLOSE).unwrap();
    assert!(now.left() > rest.left() + 5., "{now:?} {rest:?}");
    film.click(rest.left_center() + vec2(1., 0.));
    assert!(film.app.page == Some(CODEX), "nothing is there yet");
    let (mut film, _) = opened()?;
    let now = film.node(CLOSE).unwrap();
    film.click(now.right_center() - vec2(1., 0.));
    assert!(film.app.page.is_none() && film.app.dialog == Dialog::Setup);
    // Beside the page are the settings, which lead back to them.
    let (mut film, _) = opened()?;
    let (page, _) = film.page().unwrap();
    film.click(page.left_center() + vec2(2., 0.));
    assert!(film.app.page.is_some());
    film.click(page.left_center() - vec2(4., 0.));
    assert!(film.app.page.is_none() && film.app.dialog == Dialog::Setup);
    Ok(())
}

#[test]
fn keys_and_the_screen_reader_have_the_page_from_its_first_frame() -> Result<()> {
    let mut film = Film::new(Dialog::Setup, SIZE)?;
    for _ in 0..40 {
        film.after(0.01, vec![key(Key::Tab)]);
        film.next();
        if film.focused().starts_with("Release notes") {
            break;
        }
    }
    assert!(film.focused().starts_with("Release notes"));
    film.after(0.01, stroke(Key::Enter));
    assert!(film.app.page == Some(Page::Notes(None)));
    film.next();
    assert_eq!(film.page().unwrap().1, 0, "it is only about to come");
    assert!(film.node("Mark all read").is_some());
    assert!(film.node("Check for updates daily").is_none());
    film.next();
    assert_eq!(film.focused(), CLOSE);
    // Escape before the page has come, and the keyboard is back on the line.
    film.after(0.01, stroke(Key::Escape));
    assert!(film.app.page.is_none() && film.app.dialog == Dialog::Setup);
    film.next();
    film.next();
    assert!(film.moves(), "still on its way out");
    assert!(film.focused().starts_with("Release notes"));
    assert!(film.node("Mark all read").is_none());
    assert!(film.node("Check for updates daily").is_some());
    film.after(0.01, stroke(Key::Enter));
    assert!(film.app.page == Some(Page::Notes(None)));
    film.after(0.01, stroke(Key::Escape));
    film.after(0.01, stroke(Key::Escape));
    assert!(film.app.dialog == Dialog::None);
    film.next();
    assert!(film.node(CLOSE).is_none(), "it goes with the settings");
    film.after(0.1, vec![]);
    assert!(film.page().is_none(), "and so does its picture");
    Ok(())
}

/// Whatever comes or goes puts the keyboard on a button that leads back.
#[test]
fn a_held_key_opens_or_closes_a_page_once() -> Result<()> {
    let notes = Some(Page::Notes(Some(Provider::Codex)));
    let keys = [Key::Enter, Key::Space, Key::Escape];
    for [go, back, close] in [[keys[0], keys[1], keys[0]], [keys[1], keys[2], keys[2]]] {
        let mut film = Film::new(Dialog::Setup, SIZE)?;
        for (line, key, page) in [
            ("Codex", go, Some(CODEX)),
            ("What’s new", go, notes),
            (CLOSE, back, Some(CODEX)),
            (CLOSE, close, None),
        ] {
            while !film.focused().starts_with(line) {
                film.after(0.01, stroke(Key::Tab));
                film.next();
            }
            let down = || vec![key_with(key, true, Default::default())];
            film.after(0.1, down());
            film.after(0.4, vec![]);
            for _ in 0..60 {
                film.after(0.03, down());
                film.next();
                assert!(film.app.page == page, "{line} {key:?}");
            }
            assert!(film.app.dialog == Dialog::Setup);
            film.after(0.01, vec![key_with(key, false, Default::default())]);
            film.next();
        }
        // Pressed again, it counts at once.
        film.app.open_page(CODEX, None, &film.ctx);
        for down in [true, false, true] {
            film.after(0.05, vec![key_with(Key::Escape, down, Default::default())]);
        }
        assert!(film.app.dialog == Dialog::None);
    }
    Ok(())
}

#[test]
fn what_leaves_does_nothing_and_keeps_clicks_from_what_it_covers() -> Result<()> {
    let mut film = Film::new(Dialog::Setup, SIZE)?;
    let daily = film.node("Check for updates daily").unwrap().center();
    let watch = film.app.desk.news.watch;
    film.open("Codex");
    film.rest();
    let models = film.node("What’s new").unwrap().center();
    film.after(0.01, stroke(Key::Escape));
    film.next();
    assert!(film.page().is_some_and(|(r, _)| r.contains(daily)));
    for at in [models, daily] {
        film.click(at);
        assert!(film.app.page.is_none() && film.app.desk.news.watch == watch);
    }
    assert!(film.moves(), "still on its way out");
    film.rest();
    film.click(daily);
    assert!(film.app.desk.news.watch != watch);
    Ok(())
}

#[test]
fn a_page_from_a_page_comes_the_same_way_and_back_the_other() -> Result<()> {
    let mut film = Film::new(Dialog::Setup, SIZE)?;
    film.open("Codex");
    film.rest();
    let title = "Codex release notes";
    let (page, close) = (film.page().unwrap(), film.node(CLOSE).unwrap());
    let (program, _) = film.text("Program").unwrap();
    let notes = film.node("What’s new").unwrap();
    film.click(notes.center());
    let mut way = vec![];
    for _ in 0..30 {
        film.next();
        way.push((film.text(title).unwrap(), film.text("Program")));
        // Only what is on the page moves.
        assert_eq!(film.page(), Some(page));
        assert_eq!(film.node(CLOSE), Some(close));
    }
    assert!(!film.moves());
    let rest = way[29].0;
    assert_eq!((rest.1, way[29].1), (1., None));
    // The one before leaves to the left, and only then the new one comes from the right.
    let part = |shown: f32| (0.01..0.99).contains(&shown);
    let left = way.iter().filter_map(|(_, old)| *old);
    assert!(left.clone().any(|(x, shown)| x < program && part(shown)));
    let new = way.iter().map(|(new, _)| *new);
    assert!(new.clone().any(|(x, shown)| x > rest.0 && part(shown)));
    let both = |(new, old): (_, _)| f32::min(new, old) > 0.;
    assert!(!new.zip(left).map(|(new, old)| (new.1, old.1)).any(both));
    let last = way.iter().position(|(_, old)| old.is_none()).unwrap();
    assert!(last <= 20);
    // Back again: the notes leave to the right and the page before comes from the left.
    film.after(0.01, stroke(Key::Escape));
    assert!(film.app.page == Some(CODEX));
    let mut frames = 0;
    for i in 0..30 {
        film.next();
        assert_eq!(film.page(), Some(page));
        let (now, shown) = film.text("Program").unwrap();
        if i == 1 {
            let (old, left) = film.text(title).unwrap();
            assert!(old > rest.0 && part(left) && now < program && shown == 0.);
        }
        frames += usize::from(film.text(title).is_some());
    }
    assert_eq!(film.text("Program"), Some((program, 1.)));
    assert!(frames > 5 && frames < last, "{frames} {last}");
    Ok(())
}

#[test]
fn open_and_close_in_quick_turns_never_jumps() -> Result<()> {
    let mut film = Film::new(Dialog::Setup, SIZE)?;
    // Next to no time passes at each turn, so the page has to be where it was.
    let near = |a: (f32, f32), b: (f32, f32)| (a.0 - b.0).abs() <= 1. && (a.1 - b.1).abs() < 0.02;
    let place = |film: &Film| {
        film.page()
            .map(|(r, shown)| (r.left(), f32::from(shown) / 255.))
    };
    for (come, go) in [(4, 2), (2, 1), (1, 3), (12, 1), (3, 2)] {
        for keys in [false, true] {
            let before = place(&film);
            film.app.open_page(CODEX, None, &film.ctx);
            film.after(0.0001, vec![]);
            film.after(0.0001, vec![]);
            let after = place(&film).unwrap();
            assert!(
                before.is_none_or(|old| near(old, after)),
                "{before:?} {after:?}"
            );
            for _ in 0..come {
                film.next();
            }
            let before = place(&film).unwrap();
            if keys {
                film.after(0.0001, stroke(Key::Escape));
            } else {
                film.app.leave_page(&film.ctx);
            }
            film.after(0.0001, vec![]);
            let after = place(&film).unwrap();
            assert!(near(before, after), "{before:?} {after:?}");
            assert!(film.app.page.is_none() && film.app.dialog == Dialog::Setup);
            for _ in 0..go {
                film.next();
            }
        }
    }
    film.rest();
    assert!(film.page().is_none() && !film.moves());
    // Halfway to the notes and back, and halfway back to them again.
    film.app.open_page(CODEX, None, &film.ctx);
    film.rest();
    let title = "Codex release notes";
    let both = |film: &Film| ["Program", title].map(|text| film.text(text).unwrap());
    for frames in [2, 5] {
        film.click(film.node("What’s new").unwrap().center());
        for _ in 0..frames {
            film.next();
        }
        let before = both(&film);
        film.after(0.0001, stroke(Key::Escape));
        film.after(0.0001, vec![]);
        let after = both(&film);
        for (a, b) in before.into_iter().zip(after) {
            assert!(near(a, b), "{before:?} {after:?}");
        }
        film.rest();
    }
    Ok(())
}

#[test]
fn a_small_window_keeps_its_size_and_shows_nothing_beside_it() -> Result<()> {
    let mut film = Film::new(Dialog::Setup, SMALL)?;
    let window = film.window();
    film.open("Codex");
    let mut reached = false;
    for i in 0..40 {
        if i == 25 {
            film.after(0.01, stroke(Key::Escape));
        }
        film.next();
        assert_eq!(film.window(), window);
        let Some((page, _)) = film.page() else {
            continue;
        };
        reached |= page.right() > window.right();
        let shapes = film.out.shapes.iter();
        let own = shapes.filter(|s| matches!(&s.shape, egui::Shape::Rect(r) if r.rect == page));
        for shape in own {
            assert!(window.expand(0.5).contains_rect(shape.clip_rect));
        }
    }
    assert!(reached && film.page().is_none());
    Ok(())
}

#[test]
fn a_page_about_another_chat_goes_with_what_was_on_it() -> Result<()> {
    let mut film = Film::new(Dialog::Learning, SIZE)?;
    let other = model::Session::new(vec![], Route::Single(Provider::Codex));
    film.app.desk.sessions.push(other);
    film.open("Rules");
    film.rest();
    let shown = texts(&film.out).count();
    film.app.desk.active = 1;
    film.next();
    film.next();
    assert!(film.app.page.is_none());
    let left = texts(&film.out).filter(|t| t.opacity_factor < 1.).count();
    assert!(left > 5 && left <= shown, "{left} of {shown}");
    film.way();
    // Another section has nothing to slide back to.
    film.app.dialog = Dialog::Setup;
    film.rest();
    film.app.open_page(CODEX, None, &film.ctx);
    film.rest();
    assert!(film.page().is_some());
    film.app.dialog = Dialog::Chat;
    film.next();
    assert!(film.page().is_none() && !film.moves());
    Ok(())
}

#[test]
fn the_picture_behind_a_page_comes_in_softly_or_not_at_all() -> Result<()> {
    for late in [false, true] {
        let mut film = Film::new(Dialog::Setup, SIZE)?;
        film.open("Codex");
        let picture = egui::Event::Screenshot {
            viewport_id: egui::ViewportId::ROOT,
            user_data: wanted(&film.out).unwrap(),
            image: ColorImage::filled(SIZE.map(|side| side as usize), Color32::GRAY).into(),
        };
        film.next();
        for _ in 0..if late { 12 } else { 2 } {
            film.next();
        }
        film.after(0.01, vec![picture]);
        let alpha = |film: &Film| {
            film.out.shapes.iter().find_map(|s| match &s.shape {
                egui::Shape::Rect(r) if r.brush.is_some() && r.rect.width() > 1000. => {
                    Some(r.fill.a())
                }
                _ => None,
            })
        };
        let mut seen = vec![];
        for _ in 0..30 {
            film.next();
            seen.extend(alpha(&film));
            let list = shows(&film.out, "Check for updates daily");
            assert!(list || alpha(&film) == Some(255), "behind the picture");
        }
        assert_eq!(shows(&film.out, "Check for updates daily"), late);
        if late {
            assert!(seen.is_empty());
        } else {
            assert!(seen[0] < 100 && seen.is_sorted() && seen[17] == 255);
        }
        assert!(!film.moves());
    }
    Ok(())
}

/// Six moments of each way, beside each other. Each way has a window of its own, so that they are
/// painted at the same time.
pub(super) fn pictures(files: &shots::Files<'_>) -> Result<()> {
    use crate::store::Scheme;
    let ways = [
        ("opens", [1, 3, 5, 7, 9, 13]),
        ("next", [0, 1, 3, 5, 7, 11]),
        ("back", [0, 1, 2, 3, 4, 7]),
        ("closes", [0, 1, 2, 3, 4, 7]),
    ];
    let schemes = [(Scheme::Dark, ""), (Scheme::Light, "-light")];
    thread::scope(|scope| {
        let all = schemes
            .into_iter()
            .flat_map(|scheme| ways.map(|way| (scheme, way)));
        let work: Vec<_> = all
            .map(|((scheme, end), (way, times))| {
                scope.spawn(move || {
                    let name = format!("page-{way}{end}");
                    if files.selected(&name) {
                        files.save(&name, &shoot(scheme, way, times)?)?;
                    }
                    Ok(())
                })
            })
            .collect();
        work.into_iter().try_for_each(|work| work.join().unwrap())
    })
}

fn shoot(scheme: crate::store::Scheme, way: &str, times: [usize; 6]) -> Result<image::RgbImage> {
    let mut film = Film::new(Dialog::Setup, SMALL)?;
    film.app.desk.appearance.scheme = scheme;
    film.app.changed(&film.ctx);
    film.scale = 2.;
    let [wide, high] = SMALL.map(|side| side * 2);
    let mut sheet = image::RgbImage::new(wide * 3 + 40, high * 2 + 20);
    let picture = |film: &Film| {
        let shapes = film.ctx.tessellate(film.out.shapes.clone(), 2.);
        shots::paint(SMALL, &film.textures, shapes, 2.)
    };
    // A frame of a screen with 60 of them, and the picture of the window when the app asks for it.
    let mut given = vec![];
    let mut next = |film: &mut Film| {
        film.after(1. / 60., std::mem::take(&mut given));
        if let Some(user_data) = wanted(&film.out) {
            let size = [wide as usize, high as usize];
            given = vec![egui::Event::Screenshot {
                viewport_id: egui::ViewportId::ROOT,
                user_data,
                image: ColorImage::from_rgb(size, &picture(film)).into(),
            }];
        }
    };
    let page = Page::Notes(Some(Provider::Codex));
    film.rest();
    film.app.open_page(CODEX, None, &film.ctx);
    if way != "opens" {
        (0..30).for_each(|_| next(&mut film));
        match way {
            "closes" => film.app.leave_page(&film.ctx),
            _ => {
                film.app.page = Some(page);
                film.app.sheet.turn(&film.ctx, false);
            }
        }
    }
    if way == "back" {
        (0..30).for_each(|_| next(&mut film));
        film.app.leave_page(&film.ctx);
    }
    for frame in 0..=times[5] {
        next(&mut film);
        if let Some(at) = times.iter().position(|time| *time == frame) {
            let (x, y) = (at as u32 % 3 * (wide + 20), at as u32 / 3 * (high + 20));
            image::imageops::replace(&mut sheet, &picture(&film), x.into(), y.into());
        }
    }
    Ok(sheet)
}

/// How much there is of the picture behind the page.
fn behind(film: &Film) -> Option<u8> {
    film.out.shapes.iter().find_map(|s| match &s.shape {
        egui::Shape::Rect(r) if r.brush.is_some() && r.rect.width() > 1000. => Some(r.fill.a()),
        _ => None,
    })
}

#[test]
fn reduce_motion_or_one_slow_frame_does_not_cost_the_picture() -> Result<()> {
    for (reduce, slow) in [(true, 0.01), (false, 0.12), (true, 0.12)] {
        let mut film = Film::new(Dialog::Setup, SIZE)?;
        film.app.desk.appearance.reduce_motion = reduce;
        film.app.changed(&film.ctx);
        film.rest();
        film.open("Codex");
        let picture = egui::Event::Screenshot {
            viewport_id: egui::ViewportId::ROOT,
            user_data: wanted(&film.out).unwrap(),
            image: ColorImage::filled(SIZE.map(|side| side as usize), Color32::GRAY).into(),
        };
        film.next();
        film.after(slow, vec![]);
        // Nothing behind the page is there for a screen reader any more.
        assert!(film.node("Check for updates daily").is_none());
        film.after(0.01, vec![picture]);
        film.rest();
        assert_eq!(behind(&film), Some(255), "{reduce} {slow}");
        assert!(!shows(&film.out, "Check for updates daily"));
    }
    Ok(())
}

/// The window is copied when the frame after the one that asked for it is painted.
#[test]
fn the_picture_is_taken_before_anything_of_the_page_is_there() -> Result<()> {
    for reduce in [false, true] {
        let mut film = Film::new(Dialog::Setup, SIZE)?;
        film.app.desk.appearance.reduce_motion = reduce;
        film.app.changed(&film.ctx);
        film.rest();
        film.open("Codex");
        assert!(wanted(&film.out).is_some());
        film.next();
        assert_eq!(film.page().unwrap().1, 0, "{reduce}");
        let window = film.window().size();
        let dark = film.out.shapes.iter().any(|s| match &s.shape {
            egui::Shape::Rect(r) if (r.rect.size() - window).length() < 6. => {
                let ink = r.fill;
                ink.a() > 0 && ink == Color32::from_black_alpha(ink.a())
            }
            _ => false,
        });
        assert!(!dark, "{reduce}");
        film.next();
        assert_eq!(film.page().unwrap().1 == 255, reduce);
    }
    Ok(())
}

/// Only the frames that the page asks for, as in a window that nobody touches.
#[test]
fn without_a_picture_the_settings_get_darker_by_themselves() -> Result<()> {
    for reduce in [false, true] {
        let mut film = Film::new(Dialog::Setup, SIZE)?;
        film.app.desk.appearance.reduce_motion = reduce;
        film.app.changed(&film.ctx);
        film.rest();
        film.open("Codex");
        film.way();
        let window = film.window().size();
        let dark = film.out.shapes.iter().filter_map(|s| match &s.shape {
            egui::Shape::Rect(r) if (r.rect.size() - window).length() < 6. => Some(r.fill),
            _ => None,
        });
        assert!(
            dark.into_iter()
                .any(|ink| ink == Color32::from_black_alpha(205))
        );
    }
    Ok(())
}

#[test]
fn the_page_of_the_other_provider_starts_at_its_top() -> Result<()> {
    let mut film = Film::new(Dialog::Setup, SMALL)?;
    let mut tops = vec![];
    for p in BOTH {
        film.app.open_page(Page::Provider(p, true), None, &film.ctx);
        film.rest();
        tops.push(film.node("What’s new").unwrap().top());
        film.after(0.01, scroll(pos2(400., 400.), vec2(0., -200.)));
        film.rest();
        assert!(film.node("What’s new").is_none_or(|r| r.top() < tops[0]));
        film.after(0.01, stroke(Key::Escape));
        film.rest();
    }
    assert_eq!(tops[0], tops[1]);
    Ok(())
}

#[test]
fn a_picture_in_the_old_colors_does_not_stay_behind_a_page() -> Result<()> {
    let mut film = Film::new(Dialog::Setup, SIZE)?;
    film.open("Codex");
    let picture = egui::Event::Screenshot {
        viewport_id: egui::ViewportId::ROOT,
        user_data: wanted(&film.out).unwrap(),
        image: ColorImage::filled(SIZE.map(|side| side as usize), Color32::GRAY).into(),
    };
    film.next();
    film.app.desk.appearance.scheme = crate::store::Scheme::Light;
    film.app.changed(&film.ctx);
    film.next();
    film.after(0.01, vec![picture]);
    film.rest();
    assert_eq!(behind(&film), None);
    Ok(())
}

/// It was drawn for the size before.
#[test]
fn what_is_kept_of_the_settings_goes_when_the_window_gets_another_size() -> Result<()> {
    let left = |film: &Film| film.text("Check for updates daily").unwrap().0;
    let mut film = Film::new(Dialog::Setup, SIZE)?;
    let before = left(&film);
    film.open("Codex");
    film.next();
    film.next();
    assert_eq!(left(&film), before);
    film.size = SMALL;
    film.next();
    let small = left(&Film::new(Dialog::Setup, SMALL)?);
    assert!(small != before && left(&film) == small);
    Ok(())
}

/// The page comes in with links to the web where the second click lands.
#[test]
fn a_double_click_on_the_way_to_a_page_opens_no_web_site() -> Result<()> {
    let web = |c: &egui::OutputCommand| matches!(c, egui::OutputCommand::OpenUrl(_));
    let mut opened = 0;
    for size in [SIZE, [1440, 900]] {
        let mut film = Film::new(Dialog::Learning, size)?;
        let at = film.node("How it works").unwrap().center();
        let mut said = vec![];
        for twice in 0..2 {
            film.after(0.05, [hover(at), vec![primary(at, true)]].concat());
            film.after(0.05, vec![primary(at, false)]);
            film.out.platform_output.commands.retain(web);
            said.append(&mut film.out.platform_output.commands);
            assert!(film.app.page == Some(Page::Learning), "{twice}");
            for _ in 0..8 {
                film.next();
            }
        }
        assert!(said.is_empty(), "{size:?}");
        film.rest();
        // One click later on is meant for it.
        film.after(0.05, [hover(at), vec![primary(at, true)]].concat());
        film.after(0.05, vec![primary(at, false)]);
        opened += usize::from(film.out.platform_output.commands.iter().any(web));
    }
    assert!(opened > 0, "no link was in that place");
    Ok(())
}

fn wanted(out: &egui::FullOutput) -> Option<egui::UserData> {
    let commands = out.viewport_output.values().flat_map(|v| &v.commands);
    commands.into_iter().find_map(|command| match command {
        egui::ViewportCommand::Screenshot(which) => Some(which.clone()),
        _ => None,
    })
}
