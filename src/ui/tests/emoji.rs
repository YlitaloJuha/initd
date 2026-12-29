//! Emoji and what belongs to them, wherever text shows.
use super::chat_transcript::{select, set_caret, text_rect};
use super::*;
use egui::{FontFamily, FontId};

const SIZE: [u32; 2] = [1240, 900];

const REPLY: &str = "\
## 🚀 Release checklist

✅ Done · ❌ Failed · ⚠️ Warning · ℹ️ Info · ⏳ Running · 🔒 Locked · ✨ New · 🐛 Bug · 📝 Notes

- 🛒 Cart totals, 🧪 tests, 🧹 cleanup, 🪵 logs, 🧵 threads, 🦀 Rust, 🐍 Python, 🤖 agents
- 🙂 🤔 🤷 😀 😅 😂 🥳 🤯 🫡 🫠 🙃 😎 😬 🥲 🙄 🤩 🫣
- 👍 👎 👏 🙌 🙏 💪 🤝 👉 👆 ☝️ ✌️ 🤞 🫶 👋 ✋ 🖐️
- 🔧 🔨 🛠️ ⚙️ 🔍 🧰 📦 🗑️ 📁 🗂️ 💾 🖥️ 💻 📊 📈 🔗 🧩 🧭
- 🟢 🟡 🔴 🟠 🔵 🟣 ⚪ ⚫ 🟩 🟥 🟨 ❤️ 💡 🔥 🎉 🎯 💯 ⭐ 🌟 ⚡
- ➡️ ⬅️ ⬆️ ⬇️ ↗️ ↘️ ↩️ 🔄 ➕ ➖ ✔️ ✖️ → ← ⇒ ✓ ✗ ☑ ☐ ▶️ ⏸️ ⏱️ ⌨️ ☁️ ☀️

1️⃣ First, 2️⃣ second, 3️⃣ third and 🔟 last. Flags 🇫🇮 🇬🇧 🇺🇸 🇪🇺 🏴󠁧󠁢󠁥󠁮󠁧󠁿 🏳️‍🌈 🏁. Skin tones 👍🏽 👋🏿 🙏🏻.

Joined 👩‍💻 👨‍👩‍👧 🤷‍♂️ 🐻‍❄️ ❤️‍🔥 🧑🏽‍🚀 and text right after⚠️it.

| Check | State |
|---|---|
| ⚠️ Shipping | 🟡 waits |

```
✅ build   ⚠️ lint   🧪 12 tests   ➜ done 1️⃣ 🛒 👍🏽 |
```
";

const JOINED: &str = "Ship 👍🏽 ⚠️ 1️⃣ 👩🏽‍💻 🇫🇮 🏴󠁧󠁢󠁥󠁮󠁧󠁿 now";

fn families() -> [FontFamily; 3] {
    [FontFamily::Proportional, FontFamily::Monospace, bold()]
}

fn laid_out(ctx: &Context, text: &str, family: FontFamily) -> std::sync::Arc<egui::Galley> {
    let font = FontId::new(20., family);
    ctx.fonts_mut(|f| f.layout_no_wrap(text.into(), font, egui::Color32::WHITE))
}

// The left and right end of what is drawn for each character.
fn pictures(galley: &egui::Galley) -> Vec<(char, f32, f32)> {
    let glyphs = galley.rows[0].glyphs.iter();
    glyphs
        .filter(|g| !g.uv_rect.is_nothing())
        .map(|g| {
            let left = g.pos.x + g.uv_rect.offset.x;
            (g.chr, left, left + g.uv_rect.size.x)
        })
        .collect()
}

#[test]
fn every_common_emoji_has_a_picture() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    render(&mut app, &ctx, SIZE, 0.);
    // Three blocks of nothing but emoji, up to what Unicode 15.1 had.
    let blocks = [
        '\u{1f600}'..='\u{1f64f}',
        '\u{1f90c}'..='\u{1f93a}',
        '\u{1f947}'..='\u{1f9ff}',
    ];
    let more = "🌡🌮🍿🎙🏆🏔🏳🏴🐿📿🕹🖤🗂🗑🗣🛋🛍🛑🛒🛠🛡🛫🛰🛸🛼🟠🟢🟥🟩🟰🩹🩺🪄🪙🪛🪜🪝🪟🪣🪤🪦🪧🪨🪪🪫🪵🪷🫀🫂🫐🫖🫠🫡🫣🫥🫨🫰🫵🫶⏯⏲⚗⛈⛑⛰❣";
    let common = REPLY.chars().chain(more.chars()).filter(|c| *c != '\n');
    let all: std::collections::BTreeSet<_> = blocks.into_iter().flatten().chain(common).collect();
    for family in families() {
        let font = FontId::new(14., family);
        let missing: String =
            ctx.fonts_mut(|f| all.iter().filter(|c| !f.has_glyph(&font, **c)).collect());
        assert_eq!(missing, "", "{font:?}");
    }
    Ok(())
}

#[test]
fn a_sequence_falls_back_to_parts_without_boxes_or_stray_marks() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    render(&mut app, &ctx, SIZE, 0.);
    for family in families() {
        // Nothing but the pictures themselves is seen or takes space.
        for (text, parts) in [
            ("⚠️", "⚠"),
            ("⚠︎", "⚠"),
            ("👍🏽", "👍"),
            ("👩🏽‍💻", "👩💻"),
            ("🏳️‍🌈", "🏳🌈"),
            ("❤️‍🔥", "❤🔥"),
            ("🏴󠁧󠁢󠁥󠁮󠁧󠁿", "🏴"),
        ] {
            let whole = laid_out(&ctx, text, family.clone());
            let shown = pictures(&whole).iter().map(|p| p.0).collect::<String>();
            assert_eq!(shown, parts, "{family:?}");
            let alone = laid_out(&ctx, parts, family.clone());
            assert!((whole.size().x - alone.size().x).abs() < 1., "{text}");
            assert_eq!(whole.text(), text);
        }
        // A flag reads as its two letters, side by side.
        let flag = laid_out(&ctx, "🇫🇮", family.clone());
        assert_eq!(pictures(&flag).len(), 2);
        assert!(flag.size().x < 24., "{family:?} {:?}", flag.size());
        // A key is a frame around its digit.
        for key in ["1️⃣", "8️⃣", "#️⃣"] {
            let key = laid_out(&ctx, key, family.clone());
            let [digit, frame] = pictures(&key)[..] else {
                panic!("a digit and its frame");
            };
            assert!(
                frame.1 < digit.1 && digit.2 < frame.2,
                "{digit:?} {frame:?}"
            );
        }
    }
    Ok(())
}

/// The bundled text fonts hold little more than Latin. The system has the rest.
#[cfg(any(target_os = "macos", windows))]
#[test]
fn other_letters_and_signs_come_from_the_fonts_of_the_system() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    render(&mut app, &ctx, SIZE, 0.);
    let width = |text: &str, family| laid_out(&ctx, text, family).size().x;
    for text in ["Важно", "Σημαντικό"] {
        let (plain, strong) = (width(text, FontFamily::Proportional), width(text, bold()));
        assert!((plain - strong).abs() > 0.5, "{text} {plain} {strong}");
    }
    #[cfg(windows)]
    ctx.fonts(|fonts| {
        let names = &fonts.definitions().families[&FontFamily::Monospace];
        let at = |name: &str| names.iter().position(|n| n == name).unwrap();
        assert!(at("consola.ttf") < at("Hack"), "{names:?}");
    });
    // Signs that test runners print keep the columns of their output.
    let cell = width("x", FontFamily::Monospace);
    let signs = if cfg!(windows) {
        "■│"
    } else {
        "✔✖☑★"
    };
    for sign in signs.chars() {
        let wide = width(&sign.to_string(), FontFamily::Monospace);
        assert!((wide - cell).abs() < 0.5, "{sign} {wide} {cell}");
    }
    Ok(())
}

#[test]
fn selected_emoji_are_copied_and_quoted_as_they_were_written() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    app.desk.appearance.reduce_motion = true;
    let s = app.desk.session_mut();
    s.history = vec![asked("You · Claude", "Go"), Entry::output("Claude", JOINED)];
    let out = settled(&mut app, &ctx, SIZE, 0.);
    let (rect, text) = text_rect(&out, "Ship");
    assert_eq!(text, JOINED);
    let inset = egui::vec2(0.5, 4.);
    let (from, to) = (rect.left_top() + inset, rect.right_bottom() - inset);
    let out = select(&mut app, &ctx, SIZE, from, to);
    let pill = label_pos(&out, "Quote");
    let t = ctx.input(|i| i.time);
    let out = frame(&mut app, &ctx, SIZE, t + 0.1, vec![egui::Event::Copy]);
    assert_eq!(copied(&out), Some(JOINED));
    // From the middle of the space after the hand to the middle of the one after the key.
    let galley = texts(&out).rfind(|t| t.galley.text() == JOINED).unwrap();
    let after = |part: &str| {
        let at = JOINED[..JOINED.find(part).unwrap() + part.len()]
            .chars()
            .count();
        let caret = galley.galley.pos_from_cursor(egui::text::CCursor::new(at));
        galley.pos + caret.center().to_vec2() + egui::vec2(1., 0.)
    };
    let (from, to) = (after("👍🏽"), after("1️⃣"));
    click(&mut app, &ctx, SIZE, pill);
    let t = ctx.input(|i| i.time);
    let out = settled(&mut app, &ctx, SIZE, t + 0.1);
    click(&mut app, &ctx, SIZE, label_pos(&out, "Add"));
    assert_eq!(app.desk.session().draft.text, format!("> {JOINED}\n\n"));
    select(&mut app, &ctx, SIZE, from, to);
    let t = ctx.input(|i| i.time);
    let out = frame(&mut app, &ctx, SIZE, t + 0.1, vec![egui::Event::Copy]);
    assert_eq!(copied(&out), Some(" ⚠️ 1️⃣"));
    Ok(())
}

#[test]
fn a_selection_that_ends_on_an_emoji_has_all_of_it() -> Result<()> {
    // In a reply, in code, in a prompt and in the text of a failure.
    for (place, coder) in [(0, "👩🏽‍💻"), (1, "👩🏽‍💻"), (2, "🧑🏿‍🚀"), (3, "👩🏽‍💻")]
    {
        for emoji in ["👍🏽", "⚠️", "1️⃣", "🇫🇮", "🏴󠁧󠁢󠁥󠁮󠁧󠁿", coder]
        {
            let (_dir, mut app, ctx) = app()?;
            app.desk.appearance.reduce_motion = true;
            let line = format!("Ship {emoji} now");
            let mut entry = match place {
                0 => Entry::output("Claude", &line),
                1 => Entry::output("Claude", format!("```\n{line}\n```")),
                2 => asked("You · Claude", &line),
                _ => Entry::output("Claude", &line),
            };
            entry.failed = place == 3;
            let s = app.desk.session_mut();
            s.history = vec![entry];
            let out = settled(&mut app, &ctx, SIZE, 0.);
            let shown = texts(&out).rfind(|t| t.galley.text() == line).unwrap();
            let edge = |chars: usize| {
                let caret = egui::text::CCursor::new(chars);
                shown.pos + shown.galley.pos_from_cursor(caret).center().to_vec2()
            };
            let (left, right) = (edge(5), edge(5 + emoji.chars().count()));
            let inside = |share| left.lerp(right, share);
            // To the right half of it, and from there on.
            let start = edge(0) + egui::vec2(0.5, 0.);
            for (from, to, wanted) in [
                (start, inside(0.9), format!("Ship {emoji}")),
                (start, inside(0.55), format!("Ship {emoji}")),
                (start, inside(0.4), "Ship ".into()),
                (inside(0.9), edge(8 + emoji.chars().count()), " no".into()),
            ] {
                let out = select(&mut app, &ctx, SIZE, from, to);
                let pill = label_pos(&out, "Quote");
                let t = ctx.input(|i| i.time);
                let out = frame(&mut app, &ctx, SIZE, t + 0.1, vec![egui::Event::Copy]);
                assert_eq!(copied(&out), Some(&*wanted), "{place} {emoji}");
                frame(&mut app, &ctx, SIZE, t + 0.2, vec![]);
                click(&mut app, &ctx, SIZE, pill);
                let t = ctx.input(|i| i.time);
                let out = settled(&mut app, &ctx, SIZE, t + 0.1);
                click(&mut app, &ctx, SIZE, label_pos(&out, "Add"));
                let draft = std::mem::take(&mut app.desk.session_mut().draft.text);
                assert_eq!(draft, format!("> {wanted}\n\n"), "{place} {emoji}");
                // Far enough from the next press to be no double click.
                let t = ctx.input(|i| i.time);
                settled(&mut app, &ctx, SIZE, t + 5.);
            }
        }
    }
    Ok(())
}

#[test]
fn plain_signs_are_not_put_in_a_box() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    render(&mut app, &ctx, SIZE, 0.);
    for family in families() {
        // From the icon font. The pictures of Noto Emoji are 1.27 as wide as the text is high.
        for sign in "⏺⏸⏹⏭♾☯▶➡".chars() {
            let width = laid_out(&ctx, &sign.to_string(), family.clone()).size().x;
            assert!(width < 24., "{sign} {width}");
        }
        // From Noto Emoji, whose boxes are drawn 17 wide and high.
        for sign in "ℹ↔↕↖↗↘↙↩↪⏫⏬⏯◀⤴⤵".chars() {
            let galley = laid_out(&ctx, &sign.to_string(), family.clone());
            let drawn = galley.rows[0].glyphs[0].uv_rect.size;
            assert!(drawn.min_elem() < 16., "{sign} {drawn}");
        }
    }
    Ok(())
}

#[test]
fn keys_and_clicks_in_the_message_box_treat_a_sequence_as_one_character() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    let mut time = 0.;
    let mut press = |app: &mut App, events| {
        time += 0.1;
        frame(app, &ctx, SIZE, time, events);
    };
    let draft = |app: &App| app.desk.session().draft.text.clone();
    let shift = |key| vec![key_with(key, true, egui::Modifiers::SHIFT)];
    app.desk.session_mut().draft.text = JOINED.into();
    app.focus_prompt = true;
    press(&mut app, vec![]);
    set_caret(&ctx, JOINED.chars().count() - " now".len());
    // Over the English flag, a space, the Finnish flag, a space and the coder.
    for _ in 0..5 {
        press(&mut app, vec![key(Key::ArrowLeft)]);
    }
    press(&mut app, typed("|"));
    assert_eq!(draft(&app), "Ship 👍🏽 ⚠️ 1️⃣ |👩🏽‍💻 🇫🇮 🏴󠁧󠁢󠁥󠁮󠁧󠁿 now");
    press(&mut app, vec![key(Key::Backspace)]);
    press(&mut app, vec![key(Key::Delete)]);
    press(&mut app, vec![key(Key::Backspace)]);
    press(&mut app, vec![key(Key::Backspace)]);
    assert_eq!(draft(&app), "Ship 👍🏽 ⚠️  🇫🇮 🏴󠁧󠁢󠁥󠁮󠁧󠁿 now");
    // A selection grows by whole characters, and one key deletes all of it.
    press(&mut app, shift(Key::ArrowLeft));
    press(&mut app, shift(Key::ArrowLeft));
    press(&mut app, shift(Key::ArrowLeft));
    press(&mut app, vec![key(Key::Backspace)]);
    assert_eq!(draft(&app), "Ship 👍🏽 🇫🇮 🏴󠁧󠁢󠁥󠁮󠁧󠁿 now");
    // A click can put the caret between a hand and its skin tone.
    set_caret(&ctx, "Ship 👍".chars().count());
    press(&mut app, vec![]);
    press(&mut app, typed("!"));
    assert_eq!(draft(&app), "Ship 👍🏽! 🇫🇮 🏴󠁧󠁢󠁥󠁮󠁧󠁿 now");
    Ok(())
}

type Draw<'a> = dyn FnMut(&mut App, &str, [u32; 2]) -> Result<()> + 'a;

// Rendered by `previews` with INITD_SHOTS=emoji-….
pub(super) fn shots(draw: &mut Draw) -> Result<()> {
    use crate::store::Scheme;
    for (scheme, theme) in [(Scheme::Dark, "dark"), (Scheme::Light, "light")] {
        let (_dir, mut app, _) = app()?;
        app.sidebar = true;
        app.tab = Tab::Sessions;
        app.desk.appearance.scheme = scheme;
        let s = app.desk.session_mut();
        s.title = "🛒 Cart ⚠️ totals 👍🏽".into();
        s.folders = vec!["shop".into()];
        s.history = vec![
            asked("You · Claude", "Ship it? 🛒 👍🏽 ⚠️ 1️⃣"),
            Entry::output("Claude", REPLY),
        ];
        s.draft.text = "Thanks 🙏🏻 now fix ⚠️ and 🧪 in 🇫🇮, 👩‍💻".into();
        draw(&mut app, &format!("emoji-{theme}"), SIZE)?;
        #[cfg(any(windows, target_os = "macos"))]
        {
            drop(app.dock.failed_terminal());
            app.dock.print("\x1b[2J\x1b[H✅ build  |\r\n⚠️ lint   |\r\n⏺ ⏸ ⏵⏵ on |\r\n🛠️ 🗑️ ⏱️ ❤️ |\r\n1️⃣ 2️⃣ 🇫🇮 |\r\n👍🏽 👩‍💻 |\r\n一二三四 |\r\n12345678 |");
            draw(&mut app, &format!("emoji-terminal-{theme}"), SIZE)?;
        }
    }
    Ok(())
}
