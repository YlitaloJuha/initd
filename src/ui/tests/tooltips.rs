//! The tooltip that goes from button to button, where the app has buttons.
use super::*;
use egui::{Pos2, Rect, accesskit::Role, pos2, vec2};

const SIZE: [u32; 2] = [1240, 800];
const SMALL: [u32; 2] = [790, 570];

struct Hand<'a> {
    app: &'a mut App,
    ctx: Context,
    size: [u32; 2],
    at: Pos2,
}

impl Hand<'_> {
    fn next(&mut self, events: Vec<egui::Event>) -> egui::FullOutput {
        let time = self.ctx.input(|i| i.time) + 0.02;
        frame(self.app, &self.ctx, self.size, time, events)
    }

    fn to(&mut self, at: Pos2) -> egui::FullOutput {
        self.at = at;
        self.next(hover(at))
    }

    /// The box, its text and what it may not cover, in the frame just drawn.
    /// Whatever is on show has to be beside the pointer and in the window.
    fn sees(&self) -> Option<(Rect, String)> {
        let (shown, clear) = tooltip::shown(&self.ctx);
        let (rect, text) = shown?;
        let plain = egui::Tooltip::seconds_since_last_tooltip(&self.ctx);
        assert!(plain > 0., "{text:?} is beside a plain one");
        assert!(!rect.contains(self.at), "{text:?} covers the pointer");
        let window = self.ctx.content_rect();
        assert!(window.contains_rect(rect), "{text:?} leaves the window");
        let free = clear.iter().all(|c| !c.intersects(rect));
        assert!(free, "{text:?} {rect:?} lies over {clear:?}");
        Some((rect, text))
    }

    /// Waits for the tooltip of what is at a place, away from the one before.
    fn waits(&mut self, at: Pos2) -> Option<(Rect, String)> {
        let away = pos2(self.size[0] as f32 * 0.5, 1.);
        self.to(away);
        for _ in 0..12 {
            self.next(vec![]);
        }
        self.to(at);
        for _ in 0..40 {
            self.next(vec![]);
            self.sees();
        }
        self.sees()
    }
}

/// The buttons of the window with their places, as a screen reader has them.
fn buttons(out: &egui::FullOutput) -> Vec<(Rect, String)> {
    let tree = out.platform_output.accesskit_update.as_ref().unwrap();
    let nodes = tree.nodes.iter().map(|(_, node)| node);
    let named = nodes.filter(|n| n.role() == Role::Button && !n.is_disabled());
    let mut found: Vec<_> = named
        .filter_map(|n| {
            let (r, name) = (n.bounds()?, n.label()?);
            let min = pos2(r.x0 as f32, r.y0 as f32);
            let rect = Rect::from_min_max(min, pos2(r.x1 as f32, r.y1 as f32));
            Some((rect, name.to_owned()))
        })
        .collect();
    found.sort_by(|a, b| {
        a.0.min
            .y
            .total_cmp(&b.0.min.y)
            .then(a.0.min.x.total_cmp(&b.0.min.x))
    });
    found
}

fn place(all: &[(Rect, String)], name: &str) -> Rect {
    let found = all.iter().find(|(_, n)| n.starts_with(name));
    found.unwrap_or_else(|| panic!("no {name} in {all:?}")).0
}

#[test]
fn along_the_side_rails_it_glides_beside_the_buttons() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    ctx.enable_accesskit();
    let out = settled(&mut app, &ctx, SIZE, 0.);
    let all = buttons(&out);
    let mut hand = Hand {
        app: &mut app,
        ctx,
        size: SIZE,
        at: Pos2::ZERO,
    };
    let [files, search, git] =
        ["Files", "Search everywhere", "Git changes"].map(|n| place(&all, n));
    let (first, text) = hand.waits(files.center()).unwrap();
    assert_eq!(text, "Files");
    assert!(first.left() > files.right() && first.y_range().contains(files.center().y));
    // The next one down is there at once and on its way.
    let out = hand.to(search.center());
    let search_text = format!("Search everywhere · {}", shortcut("K"));
    assert_eq!(hand.sees().unwrap(), (first, search_text.clone()));
    assert!(shows(&out, &search_text));
    hand.next(vec![]);
    let way = hand.sees().unwrap().0;
    assert!(way.top() > first.top() && way.width() > first.width());
    for _ in 0..7 {
        hand.next(vec![]);
    }
    let there = hand.sees().unwrap().0;
    assert!(there.y_range().contains(search.center().y) && there.left() == first.left());
    hand.to(git.center());
    assert_eq!(hand.sees().unwrap().1, "Git changes");
    // A click ends it, and what the click opened is not covered again.
    let at = git.center();
    hand.next(vec![primary(at, true)]);
    assert!(hand.sees().is_none());
    hand.next(vec![primary(at, false)]);
    for _ in 0..40 {
        hand.next(vec![]);
        assert!(hand.sees().is_none());
    }
    assert!(hand.app.tab == Tab::Changes);
    // The rail at the right has it at its left.
    let settings = place(&all, "Settings");
    let (shown, _) = hand.waits(settings.center()).unwrap();
    assert!(shown.right() < settings.left());
    Ok(())
}

/// The rails take no place from a button that is not in them.
#[test]
fn the_buttons_of_the_status_line_have_it_too() -> Result<()> {
    for size in [SIZE, SMALL] {
        let (_dir, mut app, ctx) = app()?;
        ctx.enable_accesskit();
        running(&mut app, &ctx, Provider::Claude, working(), 60);
        let out = settled(&mut app, &ctx, size, 0.);
        let name = "Working agents and subsessions";
        let at = place(&buttons(&out), name).center();
        let mut hand = Hand {
            app: &mut app,
            ctx,
            size,
            at: Pos2::ZERO,
        };
        assert_eq!(hand.waits(at).unwrap().1, name, "{size:?}");
    }
    Ok(())
}

/// A line with a plain tooltip that has a button in it.
#[test]
fn there_is_only_one_tooltip_on_the_way_from_a_line_to_its_button() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    ctx.enable_accesskit();
    provider_versions(&mut app);
    app.setup.info[1].exe = "/opt/homebrew/bin/codex".into();
    app.dialog = Dialog::Setup;
    settled(&mut app, &ctx, SIZE, 0.);
    let page = settings::Page::Provider(Provider::Codex, false);
    app.open_page(page, None, &ctx);
    for n in 0..60 {
        render(&mut app, &ctx, SIZE, 1. + 0.05 * f64::from(n));
    }
    let out = settled(&mut app, &ctx, SIZE, 5.);
    let copy = place(&buttons(&out), "Copy path").center();
    let mut hand = Hand {
        app: &mut app,
        ctx: ctx.clone(),
        size: SIZE,
        at: Pos2::ZERO,
    };
    let mut plain = 0;
    let line = copy - vec2(60., 0.);
    hand.waits(line);
    for n in 0..90 {
        hand.to(line + vec2(f32::from(n.min(60_u8)), 0.));
        hand.sees();
        plain += usize::from(egui::Tooltip::seconds_since_last_tooltip(&ctx) == 0.);
    }
    assert!(plain > 0, "the line has shown none");
    Ok(())
}

#[cfg(any(windows, target_os = "macos"))]
#[test]
fn a_tooltip_of_the_browser_bar_stays_out_of_the_page() -> Result<()> {
    for size in [SIZE, SMALL] {
        let (_dir, mut app, ctx) = app()?;
        ctx.enable_accesskit();
        let page = "https://example.org/a/long/path?with=a&query=that#goes-on";
        app.dock.loaded_browser(page);
        let out = settled(&mut app, &ctx, size, 0.);
        let all = buttons(&out);
        let site = label_pos(&out, "example.org");
        let mut hand = Hand {
            app: &mut app,
            ctx: ctx.clone(),
            size,
            at: Pos2::ZERO,
        };
        // The page itself is one of the places that it keeps out of.
        let (_, clear) = tooltip::shown(&ctx);
        let bar = place(&all, "Annotate");
        assert!(
            clear
                .iter()
                .any(|c| c.top() >= bar.bottom() && c.width() > 200.)
        );
        for (name, more) in [
            ("Annotate", "\nSelect part of this page and add a comment"),
            (
                "Copy link",
                "\nThe current page address, including query and fragment",
            ),
            ("Browser settings", "\nSearch, cookies and agent access"),
        ] {
            let (rect, text) = hand.waits(place(&all, name).center()).unwrap();
            assert_eq!(text, format!("{name}{more}"));
            assert!(rect.bottom() < bar.top(), "{name}");
        }
        let (rect, text) = hand.waits(site).unwrap();
        assert!(text == page && rect.bottom() < bar.top());
        // The page ends beside Settings, and the line below it has room.
        let settings = place(&all, "Settings");
        let (rect, text) = hand.waits(settings.center()).unwrap();
        assert!(text == "Settings" && rect.right() < settings.left());
        let page = hand.app.dock.page_area().context("no page")?;
        assert!(page.bottom() > settings.top() && rect.top() > page.bottom());
    }
    Ok(())
}

/// The bar of an agent and the question of a page stand right above the page.
#[cfg(any(windows, target_os = "macos"))]
#[test]
fn a_tooltip_above_a_shared_page_or_its_question_stays_out_of_the_page() -> Result<()> {
    use webview::{Ask, Dialog, Event};
    for size in [SIZE, SMALL] {
        let (_dir, mut app, ctx) = agent_bar::shared(size, Provider::Claude)?;
        app.dock.agent_clicked(Provider::Claude, "Save");
        let mut tall = f32::INFINITY;
        for asks in [false, true] {
            if asks {
                app.dock.browser_event(
                    &ctx,
                    Event::Dialog(Dialog {
                        id: 1,
                        ask: Ask::Confirm,
                        text: "Go on?".into(),
                        from: "https://www.agent-bar.test".into(),
                        again: false,
                    }),
                );
            }
            let t = ctx.input(|i| i.time);
            let out = settled(&mut app, &ctx, size, t + 0.1);
            assert_eq!(shows(&out, "Go on?"), asks);
            let page = app.dock.page_area().context("no page")?;
            assert!(page.height() < tall, "the question takes its place");
            tall = page.height();
            let all = buttons(&out);
            let mut hand = Hand {
                app: &mut app,
                ctx: ctx.clone(),
                size,
                at: Pos2::ZERO,
            };
            for name in ["Take over", "Stop", "Copy link", "Browser settings"] {
                let (rect, _) = hand.waits(place(&all, name).center()).unwrap();
                assert!(!rect.intersects(page), "{name}: {rect:?} is on {page:?}");
                let (_, clear) = tooltip::shown(&ctx);
                assert!(clear.contains(&page), "{name}: {clear:?} without {page:?}");
            }
        }
    }
    Ok(())
}

/// The page of a preview in the chat covers what is painted there too.
#[cfg(any(windows, target_os = "macos"))]
#[test]
fn a_tooltip_in_the_chat_stays_out_of_the_page_below_it() -> Result<()> {
    let (dir, mut app, ctx) = app()?;
    let s = app.desk.session_mut();
    s.folders = vec![model::normalise(dir.path())?];
    let text = "```html\n<h1>Test</h1>\n```";
    s.history.push(Entry::output("Claude", text));
    let out = settled(&mut app, &ctx, SIZE, 0.);
    click(&mut app, &ctx, SIZE, label_pos(&out, "Preview here"));
    assert!(app.html.is_some(), "{}", app.notice);
    let time = ctx.input(|i| i.time) + 1.;
    let out = settled(&mut app, &ctx, SIZE, time);
    let at = label_pos(&out, "Show as web page");
    let mut hand = Hand {
        app: &mut app,
        ctx,
        size: SIZE,
        at: Pos2::ZERO,
    };
    let (rect, text) = hand.waits(at).unwrap();
    assert_eq!(text, "Open in the built-in Browser");
    assert!(rect.bottom() < at.y, "{rect:?} is on the page below {at:?}");
    assert_eq!(tooltip::shown(&hand.ctx).1.len(), 1);
    // The page goes away behind a dialog, which it would cover too.
    hand.app.dialog = Dialog::Closing;
    hand.next(vec![]);
    assert!(tooltip::shown(&hand.ctx).1.is_empty());
    Ok(())
}

/// Buttons elsewhere may still have theirs over the rail, when there is no other place.
#[test]
fn the_buttons_beside_the_model_list_have_it_beside_them() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    ctx.enable_accesskit();
    let out = settled(&mut app, &ctx, SIZE, 0.);
    let at = label_below(&out, "Claude", 600.);
    let mut hand = Hand {
        app: &mut app,
        ctx: ctx.clone(),
        size: SIZE,
        at,
    };
    hand.next(vec![primary(at, true)]);
    hand.next(vec![primary(at, false)]);
    let out = hand.next(vec![]);
    let tree = out.platform_output.accesskit_update.as_ref().unwrap();
    for name in ["Favorite models", "Claude models", "Codex models"] {
        let mut nodes = tree.nodes.iter().map(|(_, node)| node);
        let r = nodes.find(|n| n.label() == Some(name)).unwrap().bounds();
        let r = r.unwrap();
        let [left, right] = [r.x0, r.x1].map(|x| x as f32);
        let at = pos2((left + right) / 2., (r.y0 + r.y1) as f32 / 2.);
        let (rect, _) = hand.waits(at).unwrap();
        assert!(
            rect.left() > right || rect.right() < left,
            "{name} {rect:?}"
        );
    }
    assert!(tooltip::shown(&ctx).1.is_empty());
    Ok(())
}

/// Off the button but still close to it, egui shows a plain one that covers the
/// pointer only in every second frame, and never rests.
#[cfg(any(windows, target_os = "macos"))]
#[test]
fn the_plain_one_for_a_long_paste_has_room_beside_its_button() -> Result<()> {
    for lines in [200, 2] {
        let more = "ls\n".repeat(lines.min(8)) + "…";
        let (_dir, mut app, ctx) = app()?;
        ctx.enable_accesskit();
        let _typed = app.dock.failed_terminal();
        let out = settled(&mut app, &ctx, SMALL, 0.);
        let shell = label_pos(&out, "$") + vec2(60., 60.);
        click(&mut app, &ctx, SMALL, shell);
        let time = ctx.input(|i| i.time) + 0.1;
        let text = egui::Event::Paste("ls\n".repeat(lines));
        frame(&mut app, &ctx, SMALL, time, vec![text]);
        let out = settled(&mut app, &ctx, SMALL, time + 0.1);
        let paste = place(&buttons(&out), "Paste");
        let mut hand = Hand {
            app: &mut app,
            ctx: ctx.clone(),
            size: SMALL,
            at: Pos2::ZERO,
        };
        for at in [paste.center(), paste.left_bottom() + vec2(10., 3.)] {
            hand.waits(at);
            assert_eq!(shows(&hand.next(vec![]), &more), lines > 8);
            let layers = ctx.memory(|m| m.areas().visible_layer_ids());
            let mut layers = layers.iter().filter(|l| l.order == egui::Order::Tooltip);
            let rect = layers.find_map(|l| egui::AreaState::load(&ctx, l.id));
            let rect = rect.expect("a tooltip").rect();
            assert!(ctx.content_rect().contains_rect(rect), "{rect:?}");
            for n in 0..6 {
                hand.next(vec![]);
                let there = egui::Tooltip::seconds_since_last_tooltip(&ctx) == 0.;
                assert!(there, "{at:?} {n}");
            }
        }
    }
    Ok(())
}

#[test]
fn every_icon_button_has_it_and_it_never_covers_anything_it_should_not() -> Result<()> {
    let (dir, mut app, ctx) = app()?;
    ctx.enable_accesskit();
    let folder = model::normalise(dir.path())?.join("shop");
    std::fs::create_dir(&folder)?;
    std::fs::write(folder.join("cart.rs"), "fn cart() {}\n")?;
    let doc = Document::open(folder.join("cart.rs"), std::slice::from_ref(&folder))?;
    let ex = app.explorer.get_mut(&0).unwrap();
    ex.docs.push(doc);
    ex.active = Some(0);
    let s = app.desk.session_mut();
    s.folders = vec![folder];
    s.draft.text = "Hello".into();
    s.paused = true;
    for text in ["one", "two"] {
        s.queue.push_back(Pending::plain(s.order.clone(), text));
    }
    app.sidebar = true;
    app.desk.appearance.reduce_motion = true;
    let mut seen = std::collections::BTreeSet::new();
    for (tab, size, page) in [
        (Tab::Files, SIZE, false),
        (Tab::Sessions, SIZE, false),
        (Tab::Files, SMALL, false),
        #[cfg(any(windows, target_os = "macos"))]
        (Tab::Files, SIZE, true),
    ] {
        if page {
            #[cfg(any(windows, target_os = "macos"))]
            app.dock.loaded_browser("https://example.org/");
        }
        app.tab = tab;
        let time = ctx.input(|i| i.time) + 1.;
        let out = settled(&mut app, &ctx, size, time);
        for (rect, name) in buttons(&out) {
            // Text buttons say what they do without one.
            if rect.width() > 36. || rect.height() < 14. || name == "Web page" {
                continue;
            }
            let mut hand = Hand {
                app: &mut app,
                ctx: ctx.clone(),
                size,
                at: Pos2::ZERO,
            };
            let shown = hand.waits(rect.center());
            let (at, text) = shown.unwrap_or_else(|| panic!("{name} at {rect:?} has none"));
            assert!(!at.intersects(rect), "{text:?} covers its button");
            assert!(!text.is_empty());
            seen.insert(name);
        }
    }
    assert!(seen.len() > 20, "{seen:?}");
    Ok(())
}

/// Where the pictures of a way start and end, by the names of the buttons.
const WAYS: &[(&str, &str, &str)] = &[
    ("rail", "Files", "Search everywhere"),
    ("message", "Attach files", "Code index"),
    #[cfg(any(windows, target_os = "macos"))]
    ("browser", "Reload", "Annotate"),
    #[cfg(any(windows, target_os = "macos"))]
    ("panel", "Close tab", "New tab"),
    ("editor", "Close file", "Save"),
];
/// The pass that is painted.
pub(super) const LAST: usize = 10;

/// `tooltip-rail-30` is 30 ms after the pointer has reached the second button,
/// and `tooltip-rail-open` is at rest on the first.
fn still(name: &str) -> (&'static str, Option<(&'static str, f64)>) {
    let (way, when) = name["tooltip-".len()..].split_once('-').unwrap();
    let &(_, from, to) = WAYS.iter().find(|w| w.0 == way).unwrap();
    (from, when.parse::<f64>().ok().map(|ms| (to, ms / 1000.)))
}

pub(super) fn step(name: &str, pass: usize) -> f64 {
    match (pass, still(name).1) {
        (9, Some(_)) => 0.01,
        (LAST, Some((_, seconds))) => seconds,
        _ => 0.12,
    }
}

/// The button for the pointer from the next pass on.
pub(super) fn next(name: &str, pass: usize, out: &egui::FullOutput) -> Option<Pos2> {
    let (from, to) = still(name);
    let button = match pass {
        2 => from,
        8 => to?.0,
        _ => return None,
    };
    Some(place(&buttons(out), button).center())
}

pub(super) fn shots(
    ctx: &Context,
    draw: &mut impl FnMut(&mut App, &str, [u32; 2]) -> Result<()>,
) -> Result<()> {
    ctx.enable_accesskit();
    let (dir, mut app, _) = app()?;
    app.sidebar = false;
    app.desk.appearance.scheme = crate::store::Scheme::Dark;
    let folder = model::normalise(dir.path())?.join("shop");
    std::fs::create_dir(&folder)?;
    let path = folder.join("cart.rs");
    std::fs::write(
        &path,
        "pub fn total(cart: &Cart) -> u32 {\n    cart.items.iter().sum()\n}\n",
    )?;
    app.desk.session_mut().folders = vec![folder.clone()];
    for (way, ..) in WAYS {
        if *way == "editor" {
            let mut doc = Document::open(path.clone(), std::slice::from_ref(&folder))?;
            doc.edit(|text| text.push('\n'));
            let ex = app.explorer.get_mut(&0).unwrap();
            ex.docs.push(doc);
            ex.active = Some(0);
        }
        #[cfg(any(windows, target_os = "macos"))]
        {
            app.dock = dock::Dock::default();
            if matches!(*way, "browser" | "panel") {
                app.dock.loaded_browser("https://www.example.org/cart");
            }
        }
        for when in ["open", "0", "30", "60", "200"] {
            draw(&mut app, &format!("tooltip-{way}-{when}"), [1000, 620])?;
        }
    }
    Ok(())
}
