//! Links in the terminal, and the way back through code, driven with the
//! pointer and keys in the whole window.
use super::*;

const SIZE: [u32; 2] = [1240, 800];

pub(super) fn shots(draw: &mut impl FnMut(&mut App, &str, [u32; 2]) -> Result<()>) -> Result<()> {
    use crate::store::Scheme::{Dark, Light};
    let sizes = [
        ("dark", Dark, SIZE),
        ("light", Light, SIZE),
        ("small", Dark, [790, 570]),
    ];
    let source = trail::code(300);
    let (_dir, mut app, ctx) = find::opened(&[("cart.rs", &source), ("rates.rs", &source)])?;
    trail::link(&mut app, &ctx, "cart.rs", 40);
    trail::link(&mut app, &ctx, "rates.rs", 60);
    trail::step(&mut app, &ctx, true);
    app.closed.push((0, None));
    for (name, scheme, size) in sizes {
        app.desk.appearance.scheme = scheme;
        draw(&mut app, &format!("jump-keys-{name}"), size)?;
        app.open_palette();
        draw(&mut app, &format!("jump-palette-{name}"), size)?;
        app.dialog = Dialog::None;
    }
    #[cfg(any(windows, target_os = "macos"))]
    {
        let (_dir, _root, mut app, _ctx) = links::shell()?;
        app.explorer.get_mut(&0).unwrap().active = None;
        let long =
            "https://ci.shop.example/run/81?artifact=".to_owned() + &"cart-totals-".repeat(12);
        app.dock.print(&format!("\x1b[2J\x1b[H{long}"));
        draw(&mut app, "jump-links-long", [1240, 570])?;
        app.dock.print(
            "\x1b[2J\x1b[H$ npm test\r\n\x1b[31mFAIL\x1b[0m src/app.rs:42:7\r\n  expected 4200, got 4198\r\n\r\nReport https://ci.shop.example/run/81\r\n$ ",
        );
        for (name, scheme, size) in sizes {
            app.desk.appearance.scheme = scheme;
            draw(&mut app, &format!("jump-links-{name}"), size)?;
        }
    }
    Ok(())
}

#[cfg(any(windows, target_os = "macos"))]
pub(super) mod links {
    use super::*;
    use egui::{CursorIcon, Modifiers, Pos2};

    // A session with src/app.rs and a terminal beside it.
    pub(super) fn shell() -> Result<(tempfile::TempDir, PathBuf, App, Context)> {
        let source = "let x = 1;\n".repeat(60);
        let (dir, mut app, ctx) =
            find::opened(&[("readme.txt", "Hello"), ("src/app.rs", &source)])?;
        app.explorer.get_mut(&0).unwrap().docs.pop();
        drop(app.dock.failed_terminal());
        app.dock.print("\x1b[2J\x1b[H");
        let root = model::normalise(dir.path())?;
        Ok((dir, root, app, ctx))
    }

    fn step(
        app: &mut App,
        ctx: &Context,
        events: Vec<egui::Event>,
        held: bool,
    ) -> egui::FullOutput {
        let time = ctx.input(|i| i.time) + 0.1;
        let modifiers = if held { command() } else { Modifiers::NONE };
        frame_at_scale(app, ctx, SIZE, time, events, 1., modifiers)
    }

    // What the screen shows, with the centre of every cell.
    fn cells(out: &egui::FullOutput) -> (String, Vec<Pos2>) {
        let mut text = String::new();
        let mut at = vec![];
        for t in texts(out).filter(|t| t.galley.text().chars().count() == 1) {
            text.push_str(t.galley.text());
            at.resize(text.len(), t.pos + t.galley.size() * 0.5);
        }
        (text, at)
    }

    pub(in crate::ui) fn at(out: &egui::FullOutput, word: &str) -> Pos2 {
        let (text, at) = cells(out);
        let i = text
            .find(word)
            .unwrap_or_else(|| panic!("no {word} in {text}"));
        at[i]
    }

    fn underlined(out: &egui::FullOutput) -> String {
        let (text, at) = cells(out);
        let lines: Vec<_> = (out.shapes.iter())
            .filter_map(|s| match &s.shape {
                egui::Shape::LineSegment { points, stroke } if stroke.color == colors().fg => Some(
                    egui::Rect::from_two_pos(points[0] - egui::vec2(0., 18.), points[1]),
                ),
                _ => None,
            })
            .collect();
        text.char_indices()
            .filter(|(i, _)| lines.iter().any(|l| l.contains(at[*i])))
            .map(|(_, c)| c)
            .collect()
    }

    // Point at a word with the key held. Returns the underlined text and the
    // tooltip that names what a click would open.
    fn link(app: &mut App, ctx: &Context, word: &str) -> Option<(String, String)> {
        let out = step(app, ctx, vec![], false);
        let pos = at(&out, word);
        let out = step(app, ctx, hover(pos), true);
        let line = underlined(&out);
        if line.is_empty() {
            assert_ne!(out.platform_output.cursor_icon, CursorIcon::PointingHand);
            return None;
        }
        assert_eq!(out.platform_output.cursor_icon, CursorIcon::PointingHand);
        let out = step(app, ctx, vec![], true);
        let tip = texts(&out).last().unwrap().galley.text().to_owned();
        Some((line, tip))
    }

    fn tap(app: &mut App, ctx: &Context, pos: Pos2, held: bool) -> egui::FullOutput {
        for events in [hover(pos), vec![primary(pos, true)]] {
            step(app, ctx, events, held);
        }
        step(app, ctx, vec![primary(pos, false)], held)
    }

    fn open(app: &App) -> Vec<String> {
        (app.explorer[&0].docs.iter())
            .map(|d| d.path.file_name().unwrap().display().to_string())
            .collect()
    }

    // The terminal keeps the printed slashes. The tooltip names the local file.
    fn local(root: &Path, printed: &str) -> PathBuf {
        root.join(printed.replace('/', std::path::MAIN_SEPARATOR_STR))
    }

    #[test]
    fn a_file_and_line_open_only_with_the_key() -> Result<()> {
        let (_dir, root, mut app, ctx) = shell()?;
        app.dock
            .print("error in (src/app.rs:42:7), see src/app.rs, gone.rs:3");
        let out = step(&mut app, &ctx, vec![], false);
        let pos = at(&out, "app.rs:42");
        // Without the key it is text: no underline, and a drag copies it.
        let out = step(&mut app, &ctx, hover(pos), false);
        assert_eq!(underlined(&out), "");
        assert_eq!(out.platform_output.cursor_icon, CursorIcon::Text);
        tap(&mut app, &ctx, pos, false);
        for held in [false, true] {
            let end = at(&out, "), see");
            step(&mut app, &ctx, hover(pos), held);
            step(&mut app, &ctx, vec![primary(pos, true)], held);
            let out = step(&mut app, &ctx, hover(end), held);
            assert_eq!(out.platform_output.cursor_icon, CursorIcon::Text);
            let out = step(&mut app, &ctx, vec![primary(end, false)], held);
            assert_eq!(copied(&out), Some("app.rs:42:7)"));
        }
        assert_eq!(open(&app), ["readme.txt"]);

        for word in ["error", "src/app.rs, gone", "gone.rs", "), see"] {
            assert_eq!(link(&mut app, &ctx, word), None, "{word}");
        }
        let file = local(&root, "src/app.rs");
        let tip = format!("{}:42:7", file.display());
        assert_eq!(
            link(&mut app, &ctx, "app.rs:42"),
            Some(("src/app.rs:42:7".into(), tip))
        );
        tap(&mut app, &ctx, pos, true);
        wait_while(&mut app, &ctx, |app| open(app).len() < 2);
        settled(&mut app, &ctx, SIZE, ctx.input(|i| i.time) + 0.1);
        assert_eq!(app.explorer[&0].docs[1].path, file);
        assert_eq!(app.explorer[&0].line, (42, 7));
        trail::step(&mut app, &ctx, true);
        assert_eq!(trail::place(&app).0, "readme.txt");
        Ok(())
    }

    #[test]
    fn a_link_joins_its_rows_out_of_view_and_wide_letters() -> Result<()> {
        let (_dir, root, mut app, ctx) = shell()?;
        let name = format!("src/{}/漢字/{}.rs", "long".repeat(9), "tail".repeat(12));
        std::fs::create_dir_all(root.join(&name).parent().unwrap())?;
        std::fs::write(root.join(&name), "1\n2\n3")?;
        // The row is full after the first wide letter.
        app.dock.print(&format!("see: {name}:2"));
        let full = format!("{name}:2");
        let tip = Some(format!("{}:2:1", local(&root, &name).display()));
        let shown = link(&mut app, &ctx, "tailtail").unwrap();
        assert_eq!(
            (shown.0.as_str(), Some(shown.1)),
            (full.as_str(), tip.clone())
        );
        // The space beside a full row is not part of it.
        let out = step(&mut app, &ctx, vec![], false);
        let see = at(&out, "see");
        let beside = see + (at(&out, "ee") - see) * 48.;
        assert_eq!(underlined(&step(&mut app, &ctx, hover(beside), true)), "");
        // Its first row is out of view, some way back in the history.
        app.dock.print(&format!("{}$ ", "\r\n".repeat(12)));
        let out = step(&mut app, &ctx, vec![], false);
        let wheel = scroll(at(&out, "$"), egui::vec2(0., 140.));
        let view = cells(&step(&mut app, &ctx, wheel, false)).0;
        let shown = link(&mut app, &ctx, "rs:2").unwrap();
        assert!(full.ends_with(&shown.0) && shown.0.len() < full.len());
        assert_eq!(Some(shown.1), tip);
        assert_eq!(cells(&step(&mut app, &ctx, vec![], false)).0, view);
        Ok(())
    }

    #[test]
    fn another_width_leaves_no_link_to_a_cut_address() -> Result<()> {
        let (_dir, _root, mut app, ctx) = shell()?;
        // A narrower edge cuts the wide letter in half, and the page at its dot.
        let address = format!("https://shop.example/{}漢{0}end", "x".repeat(18));
        let page = format!("https://ci.example/{}.html", "y".repeat(20));
        app.dock
            .print(&format!("{address}\r\n{page}\r\nhttp://docs.example "));
        for (word, whole) in [("shop", &address), ("ci.", &page)] {
            assert_eq!(&link(&mut app, &ctx, word).unwrap().0, whole);
        }
        // Wider again, the rows still end where they were cut.
        for cols in [40, 48] {
            app.dock.resize(8, cols);
            assert_eq!(link(&mut app, &ctx, "shop"), None);
            assert_eq!(link(&mut app, &ctx, "ci."), None);
            assert!(link(&mut app, &ctx, "docs").is_some());
        }
        // A wrapped address no longer goes on in the next row, though it is out
        // of view when the panel gets wider.
        app.dock
            .print(&format!("\x1b[2J{}{address} ", "\r\n".repeat(20)));
        assert!(link(&mut app, &ctx, "shop").is_some());
        let pos = at(&step(&mut app, &ctx, vec![], false), "shop");
        step(&mut app, &ctx, scroll(pos, egui::vec2(0., 300.)), false);
        app.dock.resize(8, 60);
        let out = step(&mut app, &ctx, vec![], false);
        assert!(!cells(&out).0.contains("shop"));
        step(&mut app, &ctx, scroll(pos, egui::vec2(0., -300.)), false);
        assert_eq!(link(&mut app, &ctx, "shop"), None);

        // Rows in the history keep their width, with what is now out of sight.
        for (cut, then) in [(Some(40), 60), (None, 40)] {
            let (_dir, _root, mut app, ctx) = shell()?;
            app.dock.print(&format!("{page}\r\n{address}"));
            if let Some(cols) = cut {
                app.dock.resize(8, cols);
            }
            app.dock.print(&format!("{}$ ", "\r\n".repeat(9)));
            app.dock.resize(8, then);
            let out = step(&mut app, &ctx, vec![], false);
            let wheel = scroll(at(&out, "$"), egui::vec2(0., 140.));
            step(&mut app, &ctx, wheel, false);
            assert_eq!(link(&mut app, &ctx, "shop"), None);
            assert_eq!(link(&mut app, &ctx, "ci."), None);
        }
        Ok(())
    }

    #[test]
    fn a_wide_letter_on_the_new_edge_does_not_end_the_terminal() -> Result<()> {
        let (_dir, _root, mut app, ctx) = shell()?;
        let row = format!("{}漢end", "x".repeat(39));
        // Another program's screen covers one of them.
        app.dock
            .print(&format!("{row}\x1b[?1049h\x1b[H{row}\r\nstill\x1b["));
        app.dock.resize(8, 40);
        // The rest of what it was sending.
        app.dock.print("1m busy");
        let shown = |app: &mut App| cells(&step(app, &ctx, vec![], false)).0;
        assert!(shown(&mut app).contains("still busy"));
        app.dock
            .print("\x1b[1;40H!\x1b[H\x1b[K\x1b[?1049l\x1b[H\x1b[Kdone");
        assert!(shown(&mut app).contains("done"));
        Ok(())
    }

    #[test]
    fn only_a_plain_web_address_opens_and_its_real_host_shows_first() -> Result<()> {
        let (_dir, _root, mut app, ctx) = shell()?;
        for text in [
            "https://bank.example@evil.example/",
            "javascript:alert(1)",
            "file:///etc/passwd",
            "ftp://files.example/a.rs:3",
            "//host/share/a.rs:3",
        ] {
            app.dock.print(&format!("\x1b[2J\x1b[H> {text}"));
            assert_eq!(link(&mut app, &ctx, &text[5..]), None, "{text}");
        }
        // Another program's screen may end in the middle of an address.
        let address = "https://shop.example/cart";
        app.dock.print(&format!("\x1b[?1049h\x1b[1;24H{address}"));
        assert_eq!(link(&mut app, &ctx, "shop"), None);
        app.dock.print(&format!("\x1b[2;1H{address} "));
        assert!(link(&mut app, &ctx, "cart ").is_some());
        // A wide letter that does not fit goes to the next row.
        app.dock.print("\x1b[?1049l\x1b[2J\x1b[H");
        app.dock
            .print(&format!("{address}/{}漢字 ", "x".repeat(21)));
        assert_eq!(link(&mut app, &ctx, "shop"), None);
        app.dock
            .print("\x1b[?1049l\x1b[2J\x1b[H> https://\u{430}pple.example/a.");
        let (line, tip) = link(&mut app, &ctx, "example").unwrap();
        assert_eq!(line, "https://\u{430}pple.example/a");
        assert_eq!(tip, "https://xn--pple-43d.example/a");
        assert!(!app.dock.browser_selected());
        let pos = at(&step(&mut app, &ctx, vec![], true), "example");
        tap(&mut app, &ctx, pos, true);
        let out = step(&mut app, &ctx, vec![], false);
        assert!(app.dock.browser_selected());
        assert!(shows(&out, &tip));
        Ok(())
    }

    #[test]
    fn a_long_address_shows_in_full_after_a_short_one() -> Result<()> {
        let (_dir, _root, mut app, ctx) = shell()?;
        app.dock.resize(20, 60);
        let long = format!("https://shop.example/{}", "cart-totals/".repeat(70));
        app.dock.print(&format!("http://ci.example\r\n\r\n{long} "));
        for word in ["ci.example", "shop"] {
            link(&mut app, &ctx, word).unwrap();
        }
        let out = step(&mut app, &ctx, vec![], true);
        let tip = texts(&out).last().unwrap();
        assert_eq!(tip.galley.text(), long);
        let area = egui::Rect::from_min_size(tip.pos, tip.galley.size());
        assert!(area.min.y >= 0. && area.max.y <= SIZE[1] as f32, "{area:?}");
        Ok(())
    }

    #[test]
    fn output_during_a_click_never_changes_what_opens() -> Result<()> {
        let (_dir, root, mut app, ctx) = shell()?;
        for name in ["src/old.rs", "src/new.rs"] {
            std::fs::write(root.join(name), "")?;
        }
        app.dock.print("src/old.rs:42:7");
        let pos = at(&step(&mut app, &ctx, vec![], false), "old");
        // Another link takes its place just before the button goes down.
        step(&mut app, &ctx, hover(pos), true);
        app.dock.print("\rsrc/new.rs:42:7");
        step(&mut app, &ctx, vec![primary(pos, true)], true);
        step(&mut app, &ctx, vec![primary(pos, false)], true);
        // The key is let go before the button.
        step(&mut app, &ctx, vec![], true);
        step(&mut app, &ctx, vec![primary(pos, true)], true);
        step(&mut app, &ctx, vec![primary(pos, false)], false);
        // Another link takes its place while the button is down.
        app.dock.print("\rsrc/app.rs:42:7");
        step(&mut app, &ctx, vec![], true);
        step(&mut app, &ctx, vec![primary(pos, true)], true);
        app.dock.print("\rsrc/new.rs:42:7");
        let out = step(&mut app, &ctx, vec![], true);
        assert_eq!(underlined(&out), "");
        assert!(texts(&out).any(|t| t.galley.text().ends_with("app.rs:42:7")));
        step(&mut app, &ctx, vec![primary(pos, false)], true);
        wait_while(&mut app, &ctx, |app| open(app).len() < 2);
        settled(&mut app, &ctx, SIZE, ctx.input(|i| i.time) + 0.1);
        assert_eq!(open(&app), ["readme.txt", "app.rs"]);
        assert_eq!(app.explorer[&0].line, (42, 7));
        Ok(())
    }

    #[test]
    fn a_path_counts_only_where_the_shell_has_been() -> Result<()> {
        let (_dir, root, mut app, ctx) = shell()?;
        let elsewhere = tempfile::tempdir()?;
        for file in ["crate/src/app.rs", "crate/src/only.rs"] {
            std::fs::create_dir_all(root.join("crate/src"))?;
            std::fs::write(root.join(file), "")?;
        }
        std::fs::write(elsewhere.path().join("away.rs"), "")?;
        #[cfg(unix)]
        std::os::unix::fs::symlink(elsewhere.path(), root.join("crate/out"))?;
        let visit = |app: &App, dir: &Path| {
            let dir = dir.display();
            app.dock
                .print(&format!("\x1b]1337;initd;{{tag}};folder;{dir}\x07"));
        };
        app.dock
            .print("src/app.rs:3 src/only.rs:3\r\naway.rs:3 out/away.rs:3");
        assert_eq!(link(&mut app, &ctx, "src/only"), None);
        visit(&app, &root.join("crate"));
        let tip = |app: &mut App, word| link(app, &ctx, word).map(|(_, tip)| tip);
        let found = |name: &str| Some(format!("{}:3:1", local(&root, name).display()));
        assert_eq!(tip(&mut app, "src/only"), found("crate/src/only.rs"));
        assert_eq!(tip(&mut app, "src/app"), found("crate/src/app.rs"));
        // It may now mean either of two files.
        visit(&app, &root);
        assert_eq!(tip(&mut app, "src/app"), None);
        assert_eq!(tip(&mut app, "src/only"), found("crate/src/only.rs"));
        visit(&app, elsewhere.path());
        assert_eq!(tip(&mut app, "away"), None);
        assert_eq!(tip(&mut app, "out/away"), None);
        Ok(())
    }
}

mod trail {
    use super::*;
    use egui::Modifiers;
    use find::{opened, send};

    // One event in each frame, faster than the text scrolls.
    fn quick(app: &mut App, ctx: &Context, events: Vec<egui::Event>) {
        for event in events {
            let time = ctx.input(|i| i.time) + 0.02;
            let modifiers = match event {
                egui::Event::Key { modifiers, .. } => modifiers,
                _ => Modifiers::NONE,
            };
            frame_at_scale(app, ctx, SIZE, time, vec![event], 1., modifiers);
        }
    }

    fn press(app: &mut App, ctx: &Context, k: Key, mods: Modifiers) {
        let events = [true, false].map(|down| key_with(k, down, mods));
        quick(app, ctx, events.into());
    }

    pub(super) fn step(app: &mut App, ctx: &Context, back: bool) {
        let key = if back {
            Key::ArrowLeft
        } else {
            Key::ArrowRight
        };
        press(app, ctx, key, command() | Modifiers::ALT)
    }

    // Follow a link in a reply.
    pub(super) fn link(app: &mut App, ctx: &Context, name: &str, line: usize) {
        let path = app.desk.session().folders[0].join(name);
        let loc = crate::locations::Location {
            path: path.clone(),
            line,
            column: 1,
        };
        app.open_at(ctx, path, Some(loc));
        wait_while(app, ctx, |app| app.explorer[&0].jump.is_none());
        quick(app, ctx, vec![egui::Event::PointerGone; 2]);
    }

    pub(super) fn place(app: &App) -> (String, usize) {
        let ex = &app.explorer[&0];
        (file_name(&ex.docs[ex.active.unwrap()].path), ex.line.0)
    }

    fn at(name: &str, line: usize) -> (String, usize) {
        (name.into(), line)
    }

    fn selection(app: &mut App, ctx: &Context) -> String {
        let time = ctx.input(|i| i.time) + 0.1;
        let out = frame(app, ctx, SIZE, time, vec![egui::Event::Copy]);
        copied(&out).unwrap_or_default().to_owned()
    }

    pub(super) fn code(lines: usize) -> String {
        (1..=lines)
            .map(|n| format!("let row{n} = {n};\n"))
            .collect()
    }

    #[test]
    fn one_key_goes_back_through_the_jumps_and_another_forward() -> Result<()> {
        let source = code(2000);
        let (_dir, mut app, ctx) =
            opened(&[("a.rs", &source), ("b.rs", &source), ("c.rs", &source)])?;
        link(&mut app, &ctx, "a.rs", 100);
        link(&mut app, &ctx, "a.rs", 105);
        link(&mut app, &ctx, "b.rs", 50);
        link(&mut app, &ctx, "a.rs", 1500);
        let places = [
            at("a.rs", 1),
            at("a.rs", 105),
            at("b.rs", 50),
            at("a.rs", 1500),
        ];
        for _ in 0..2 {
            for n in [2, 1, 0, 0] {
                step(&mut app, &ctx, true);
                assert_eq!(place(&app), places[n]);
            }
            for n in [1, 2, 3, 3] {
                step(&mut app, &ctx, false);
                assert_eq!(place(&app), places[n]);
            }
        }
        // A new jump from the middle drops what was ahead.
        step(&mut app, &ctx, true);
        link(&mut app, &ctx, "c.rs", 9);
        step(&mut app, &ctx, false);
        assert_eq!(place(&app), at("c.rs", 9));
        step(&mut app, &ctx, true);
        assert_eq!(place(&app), places[2]);
        // The oldest places go first.
        for n in 1..60 {
            link(&mut app, &ctx, "c.rs", n * 20);
        }
        let mut last = place(&app);
        for _ in 0..50 {
            step(&mut app, &ctx, true);
            assert_ne!(place(&app), last);
            last = place(&app);
        }
        step(&mut app, &ctx, true);
        assert_eq!(place(&app), last);
        Ok(())
    }

    #[test]
    fn edits_and_selections_survive_and_lost_files_are_skipped() -> Result<()> {
        let source = code(300);
        let files = [
            ("a.rs", &*source),
            ("b.rs", &*source),
            ("gone.rs", &*source),
        ];
        let (dir, mut app, ctx) = opened(&files)?;
        link(&mut app, &ctx, "a.rs", 30);
        let down = key_with(Key::ArrowDown, true, Modifiers::SHIFT);
        let mut events = typed("new ");
        events.push(key(Key::Home));
        frame(&mut app, &ctx, SIZE, 90., events);
        send(&mut app, &ctx, vec![down.clone(), down]);
        let picked = "new let row30 = 30;\nlet row31 = 31;\n";
        assert_eq!(selection(&mut app, &ctx), picked);
        // To another file and back, and within the same file and back.
        for (name, line) in [("b.rs", 200), ("a.rs", 280)] {
            link(&mut app, &ctx, name, line);
            assert_eq!(selection(&mut app, &ctx), "");
            step(&mut app, &ctx, true);
            assert_eq!(selection(&mut app, &ctx), picked, "{name}");
            assert!(app.explorer[&0].docs[0].dirty());
        }
        for (name, line) in [("b.rs", 200), ("gone.rs", 40), ("b.rs", 200)] {
            link(&mut app, &ctx, name, line);
        }
        for name in ["b.rs", "gone.rs"] {
            assert_eq!(place(&app).0, name);
            press(&mut app, &ctx, Key::W, command());
        }
        std::fs::remove_file(dir.path().join("gone.rs"))?;
        std::fs::write(dir.path().join("b.rs"), code(7).trim_end())?;
        step(&mut app, &ctx, true);
        assert_eq!(place(&app), at("b.rs", 7));
        step(&mut app, &ctx, true);
        assert_eq!(selection(&mut app, &ctx), picked);
        assert_eq!(app.explorer[&0].docs.len(), 2);
        // Closing a file leads to the place it was opened from. Back goes on
        // to the one before.
        link(&mut app, &ctx, "b.rs", 2);
        press(&mut app, &ctx, Key::W, command());
        assert_eq!(place(&app).0, "a.rs");
        step(&mut app, &ctx, true);
        assert_eq!(place(&app), at("a.rs", 1));
        Ok(())
    }

    #[test]
    fn only_places_that_were_on_screen_count() -> Result<()> {
        let source = code(300);
        let files = [("a.rs", &*source), ("b.rs", &*source), ("c.rs", &*source)];
        let (_dir, mut app, ctx) = opened(&files)?;
        link(&mut app, &ctx, "a.rs", 40);
        // Two links open at the same time, and only the second is seen.
        for (n, line) in [(1, 60), (0, 200)] {
            let doc = app.explorer[&0].docs[n].clone();
            let loc = crate::locations::Location {
                path: doc.path.clone(),
                line,
                column: 1,
            };
            app.tx.send(Message::Loaded(
                0,
                app.explorer[&0].opens.latest,
                Ok(doc),
                Some(loc),
            ))?;
        }
        quick(&mut app, &ctx, vec![egui::Event::PointerGone; 2]);
        assert_eq!(place(&app), at("a.rs", 200));
        step(&mut app, &ctx, true);
        assert_eq!(place(&app), at("a.rs", 40));
        // From an empty window to a new place.
        for _ in 0..3 {
            press(&mut app, &ctx, Key::W, command());
        }
        assert!(app.explorer[&0].active.is_none());
        link(&mut app, &ctx, "c.rs", 9);
        step(&mut app, &ctx, false);
        assert_eq!(place(&app), at("c.rs", 9));
        step(&mut app, &ctx, true);
        assert_eq!(place(&app), at("a.rs", 1));
        Ok(())
    }

    #[test]
    fn typing_after_going_back_only_adds_to_the_text() -> Result<()> {
        let source = code(300);
        let (dir, mut app, ctx) = opened(&[("a.rs", &source), ("b.rs", &source)])?;
        // Nobody has clicked in this file yet.
        link(&mut app, &ctx, "b.rs", 60);
        step(&mut app, &ctx, true);
        assert_eq!(place(&app), at("a.rs", 1));
        send(&mut app, &ctx, typed("// "));
        assert!(app.explorer[&0].docs[0].text().starts_with("// let row1 "));
        press(&mut app, &ctx, Key::Z, command());

        link(&mut app, &ctx, "a.rs", 100);
        let down = key_with(Key::ArrowDown, true, Modifiers::SHIFT);
        send(&mut app, &ctx, vec![down]);
        assert_eq!(selection(&mut app, &ctx), "let row100 = 100;\n");
        link(&mut app, &ctx, "b.rs", 200);
        // An agent changes what was selected.
        let changed = source.replace("let row100 ", "let mut row100 ");
        std::fs::write(dir.path().join("a.rs"), &changed)?;
        app.refresh(&ctx, 0);
        wait_while(&mut app, &ctx, |app| {
            app.explorer[&0].docs[0].text() != changed
        });
        step(&mut app, &ctx, true);
        assert_eq!(place(&app), at("a.rs", 100));
        assert_eq!(selection(&mut app, &ctx), "");
        Ok(())
    }

    #[test]
    fn the_place_is_what_the_person_reads_not_a_caret_left_behind() -> Result<()> {
        let guide = "# Guide\n\nSome text.\n\n".repeat(80);
        let table = "| Tea |\n| --- |\n| 1 |\n";
        let (_dir, mut app, ctx) = opened(&[
            ("a.rs", &code(900)),
            ("guide.md", &guide),
            ("teas.md", table),
        ])?;
        link(&mut app, &ctx, "a.rs", 1);
        let down = key_with(Key::ArrowDown, true, Modifiers::SHIFT);
        send(&mut app, &ctx, vec![down]);
        let wheel = scroll(egui::pos2(300., 400.), egui::vec2(0., -6000.));
        let out = send(&mut app, &ctx, wheel);
        let read = texts(&out).filter_map(|t| t.galley.text().parse().ok());
        let read: Vec<usize> = read.filter(|n| *n > 20).collect();
        let middle = read[read.len() / 2];
        // Another file leaves both the view and the selection above it alone.
        let tab = label_pos(&out, "guide.md");
        click(&mut app, &ctx, SIZE, tab);
        assert_eq!(place(&app).0, "guide.md");
        step(&mut app, &ctx, true);
        assert!(shows(&send(&mut app, &ctx, vec![]), &middle.to_string()));
        assert_eq!(selection(&mut app, &ctx), "let row1 = 1;\n");
        // A change by an agent drops the caret, but not what is on screen.
        let path = app.explorer[&0].docs[0].path.clone();
        std::fs::write(&path, code(901))?;
        app.refresh(&ctx, 0);
        wait_while(&mut app, &ctx, |app| {
            app.explorer[&0].docs[0].text() != code(901)
        });
        send(&mut app, &ctx, vec![]);
        link(&mut app, &ctx, "a.rs", 3);
        step(&mut app, &ctx, true);
        assert!(shows(&send(&mut app, &ctx, vec![]), &middle.to_string()));
        assert!(place(&app).1.abs_diff(middle) < 3);
        // A preview comes back as a preview.
        click(&mut app, &ctx, SIZE, tab);
        assert!(!mentions(&send(&mut app, &ctx, vec![]), "# Guide"));
        link(&mut app, &ctx, "guide.md", 3);
        assert!(mentions(&send(&mut app, &ctx, vec![]), "# Guide"));
        step(&mut app, &ctx, true);
        let out = send(&mut app, &ctx, vec![]);
        assert!(!mentions(&out, "# Guide"));
        assert_eq!(place(&app).0, "guide.md");
        // And the grid of a table as the grid.
        click(&mut app, &ctx, SIZE, label_pos(&out, "teas.md"));
        let out = send(&mut app, &ctx, vec![]);
        click(&mut app, &ctx, SIZE, label_pos(&out, "Edit table"));
        assert!(shows(&send(&mut app, &ctx, vec![]), "+ Row"));
        link(&mut app, &ctx, "a.rs", 700);
        step(&mut app, &ctx, true);
        assert!(shows(&send(&mut app, &ctx, vec![]), "+ Row"));
        Ok(())
    }

    #[test]
    fn a_search_is_one_jump_and_each_far_match_another() -> Result<()> {
        let mut source = code(40) + "n\n" + &"x\n".repeat(299);
        for word in ["ne", "nee", "need", "need", "need"] {
            source.push_str(&format!("{word}\n{}", "x\n".repeat(299)));
        }
        source.push_str(&"need\n\n\n\n\n".repeat(60));
        let (_dir, mut app, ctx) = opened(&[("a.rs", &source)])?;
        link(&mut app, &ctx, "a.rs", 30);
        link(&mut app, &ctx, "a.rs", 33);
        press(&mut app, &ctx, Key::F, command());
        // The first letter is close by.
        for letter in ["n", "e", "e", "d"] {
            quick(&mut app, &ctx, typed(letter));
        }
        send(&mut app, &ctx, vec![]);
        assert_eq!(place(&app).1, 941);
        step(&mut app, &ctx, true);
        send(&mut app, &ctx, vec![]);
        assert_eq!(place(&app).1, 33);
        step(&mut app, &ctx, false);
        send(&mut app, &ctx, vec![]);
        // Another search starts from what this one found.
        press(&mut app, &ctx, Key::F, command());
        quick(&mut app, &ctx, typed("row5"));
        send(&mut app, &ctx, vec![]);
        assert_eq!(place(&app).1, 5);
        step(&mut app, &ctx, true);
        send(&mut app, &ctx, vec![]);
        assert_eq!(place(&app).1, 941);
        // And from where the caret went by hand.
        quick(&mut app, &ctx, vec![key(Key::ArrowDown); 12]);
        press(&mut app, &ctx, Key::F, command());
        quick(&mut app, &ctx, typed("need"));
        // Two far steps, then many that only go a few lines each.
        for _ in 0..61 {
            press(&mut app, &ctx, Key::Enter, Modifiers::NONE);
        }
        send(&mut app, &ctx, vec![]);
        assert_eq!(place(&app).1, 2136);
        let mut seen = vec![];
        for _ in 0..6 {
            step(&mut app, &ctx, true);
            seen.push(place(&app).1);
        }
        assert_eq!(seen, [1841, 1541, 1241, 953, 33, 1]);
        Ok(())
    }

    #[test]
    fn mouse_buttons_and_commands_travel_without_touching_the_text() -> Result<()> {
        let source = code(300);
        let (_dir, mut app, ctx) = opened(&[("a.rs", &source), ("b.rs", &source)])?;
        app.open_palette();
        assert!(!shows(&send(&mut app, &ctx, vec![]), "Go back"));
        app.dialog = Dialog::None;
        let side = |app: &mut App, pos, button| {
            for down in [true, false] {
                let mut events = hover(pos);
                events.push(pointer(pos, button, down));
                send(app, &ctx, events);
            }
        };
        let text = egui::pos2(300., 300.);
        side(&mut app, text, egui::PointerButton::Extra1);
        assert_eq!(place(&app), at("a.rs", 1));
        link(&mut app, &ctx, "a.rs", 40);
        link(&mut app, &ctx, "a.rs", 200);
        side(&mut app, text, egui::PointerButton::Extra1);
        assert_eq!(place(&app), at("a.rs", 40));
        side(&mut app, text, egui::PointerButton::Extra2);
        assert_eq!(place(&app), at("a.rs", 200));
        link(&mut app, &ctx, "b.rs", 60);
        #[cfg(any(windows, target_os = "macos"))]
        {
            // The page under the pointer has its own history.
            app.dock.launch(dock::Launch::Browser);
            ctx.enable_accesskit();
            let out = send(&mut app, &ctx, vec![]);
            let browser = button_pos(&out, "Browser settings");
            side(&mut app, browser, egui::PointerButton::Extra1);
            assert_eq!(place(&app), at("b.rs", 60));
            app.dock.toggle();
        }
        // In the message box the keys leave the caret at the end of the draft.
        app.desk.session_mut().draft.text = "two words".into();
        chat::focus_end(&ctx, 0);
        send(&mut app, &ctx, vec![]);
        step(&mut app, &ctx, true);
        assert_eq!(place(&app), at("a.rs", 200));
        let draft = TextEdit::load_state(&ctx, egui::Id::new(("prompt", 0usize)));
        let caret = draft.unwrap().cursor.char_range().unwrap().primary;
        assert_eq!(caret.index, 9);
        app.open_palette();
        let out = send(&mut app, &ctx, vec![]);
        assert!(shows(&out, "Go back"));
        let forward = label_pos(&out, "Go forward");
        click(&mut app, &ctx, SIZE, forward);
        send(&mut app, &ctx, vec![]);
        assert_eq!(place(&app), at("b.rs", 60));
        // With the keys, typing goes to the code again.
        step(&mut app, &ctx, true);
        step(&mut app, &ctx, false);
        send(&mut app, &ctx, typed("here"));
        assert!(app.explorer[&0].docs[1].text().contains("\nherelet row60"));
        // Quitting asks about that file and leads to it.
        link(&mut app, &ctx, "a.rs", 250);
        app.dialog = Dialog::Closing;
        let review = label_pos(&send(&mut app, &ctx, vec![]), "Review");
        click(&mut app, &ctx, SIZE, review);
        assert_eq!(place(&app).0, "b.rs");
        step(&mut app, &ctx, true);
        assert_eq!(place(&app), at("a.rs", 250));
        Ok(())
    }
}
