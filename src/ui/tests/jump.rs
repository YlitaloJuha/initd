//! Links in the terminal, and the way back through code, driven with the
//! pointer and keys in the whole window.
use super::*;

const SIZE: [u32; 2] = [1240, 800];

#[cfg(any(windows, target_os = "macos"))]
pub(super) mod links {
    use super::*;
    use egui::{CursorIcon, Modifiers, Pos2};

    // A session with src/app.rs and a terminal beside it.
    fn shell() -> Result<(tempfile::TempDir, PathBuf, App, Context)> {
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

    pub(in crate::ui) fn shots(
        draw: &mut impl FnMut(&mut App, &str, [u32; 2]) -> Result<()>,
    ) -> Result<()> {
        use crate::store::Scheme::{Dark, Light};
        let (_dir, _root, mut app, _ctx) = shell()?;
        app.dock.print(
            "$ npm test\r\n\x1b[31mFAIL\x1b[0m src/app.rs:42:7\r\n  expected 4200, got 4198\r\n\r\nReport https://ci.shop.example/run/81\r\n$ ",
        );
        for (name, scheme, size) in [
            ("links-dark", Dark, [1240, 800]),
            ("links-light", Light, [1240, 800]),
            ("links-small", Dark, [790, 570]),
        ] {
            app.desk.appearance.scheme = scheme;
            draw(&mut app, name, size)?;
        }
        let address =
            "https://ci.shop.example/run/81?artifact=".to_owned() + &"cart-totals-".repeat(12);
        app.dock.print(&format!("\x1b[2J\x1b[H{address}"));
        draw(&mut app, "links-long", [1000, 570])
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
        let file = root.join("src/app.rs");
        let tip = format!("{}:42:7", file.display());
        assert_eq!(
            link(&mut app, &ctx, "app.rs:42"),
            Some(("src/app.rs:42:7".into(), tip))
        );
        tap(&mut app, &ctx, pos, true);
        wait_while(&mut app, &ctx, |app| open(app).len() < 2);
        settled(&mut app, &ctx, SIZE, ctx.input(|i| i.time) + 0.1);
        assert_eq!(app.explorer[&0].line, (42, 7));
        Ok(())
    }

    #[test]
    fn a_link_joins_its_rows_out_of_view_and_wide_letters() -> Result<()> {
        let (_dir, root, mut app, ctx) = shell()?;
        let name = format!("src/{}/漢字/{}.rs", "long".repeat(9), "tail".repeat(12));
        std::fs::create_dir_all(root.join(&name).parent().unwrap())?;
        std::fs::write(root.join(&name), "1\n2\n3")?;
        // The first wide letter does not fit in the last column.
        app.dock.print(&format!("see: {name}:2"));
        let full = format!("{name}:2");
        let tip = Some(format!("{}:2:1", root.join(&name).display()));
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
        let found = |name: &str| Some(format!("{}:3:1", root.join(name).display()));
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
