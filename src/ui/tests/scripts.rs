//! Letters beyond Latin, wherever text shows.
use super::chat_transcript::{select, set_caret};
use super::*;
use egui::{FontFamily, FontId};

const SIZE: [u32; 2] = [1240, 900];

const REPLY: &str = "\
## Scripts 简体中文 日本語 한국어

- Greek **Σημαντικό** Καλημέρα κόσμε, Cyrillic **Важно** Привет, мир
- Simplified **重要** 请先运行测试，然后提交（注意！）。直骨今角冷令海
- Traditional **重要** 請先執行測試，然後提交「繁體」。直骨今角冷令海
- Japanese **重要** テストを実行してからコミットしてください。ﾊﾝｶｸ
- Korean **중요** 테스트를 실행한 다음 커밋하세요.
- Arabic **مهم** شغّل الاختبارات أولاً ٣٤، Hebrew **חשוב** הרץ את הבדיקות
- Thai **สำคัญ** รันการทดสอบก่อน, Hindi **ज़रूरी** पहले परीक्षण चलाएँ
- With emoji 🚀 完成 ✅ テスト ⚠️ and `код 代码 코드 קוד` in a line

```
let name = \"中文\";    // 名称 |
let name = \"abcd\";    // 이름 |
let name = \"日本\";    // 名前 |
let name = \"שלום\";    // عربي |
```

| 名称 | 状态 |
|---|---|
| 测试 | ✅ 通过 |
";

fn number_of_fonts(ctx: &Context) -> usize {
    ctx.fonts(|f| f.definitions().font_data.len())
}

/// Every text with its place and size. Each letter in it has to have a picture.
fn placed(ctx: &Context, out: &egui::FullOutput) -> Vec<(String, egui::Pos2, egui::Vec2)> {
    let all = texts(out).map(|t| {
        for section in &t.galley.job.sections {
            let part = &t.galley.text()[section.byte_range.clone()];
            let font = &section.format.font_id;
            let letters = part.chars().filter(|c| c.is_alphanumeric());
            let boxes: String = ctx.fonts_mut(|f| {
                let lacks = |c: &char| !f.has_glyph(font, *c);
                letters.filter(lacks).collect()
            });
            assert_eq!(boxes, "", "{part:?} {font:?}");
        }
        (t.galley.text().to_owned(), t.pos, t.galley.size())
    });
    all.collect()
}

#[test]
fn latin_text_and_emoji_open_no_more_fonts() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    let _ = ctx.run(Default::default(), |_| {});
    let few = number_of_fonts(&ctx);
    let s = app.desk.session_mut();
    s.title = "Größe – naïve “quotes” ✓ → 🚀".into();
    s.history = vec![
        asked("You · Claude", "Tiếng Việt, Ελληνικά, Русский 👩🏽‍💻 ⚠️ 1️⃣ 🇫🇮"),
        Entry::output(
            "Claude",
            "**Важно** `x → y` ■ │ └ ⏺ ⏸ \u{e0b0}\n\n```\n├── a │ ✔\n```",
        ),
    ];
    for i in 1..4 {
        let out = render(&mut app, &ctx, SIZE, f64::from(i));
        assert!(mentions(&out, "Tiếng Việt") && mentions(&out, "├── a"));
    }
    assert_eq!(number_of_fonts(&ctx), few);
    Ok(())
}

#[test]
fn letters_are_there_in_the_first_frame_and_nothing_moves_after_it() -> Result<()> {
    // When initd starts with such a chat, and when a reply brings the first letter.
    for start in [true, false] {
        let (_dir, mut app, ctx) = app()?;
        app.desk.appearance.reduce_motion = true;
        let mut time = 0.;
        if !start {
            app.desk.session_mut().history = vec![asked("You · Claude", "Go")];
            for _ in 0..4 {
                render(&mut app, &ctx, SIZE, time);
                time += 0.1;
            }
        }
        let s = app.desk.session_mut();
        s.title = "修复购物车".into();
        s.history = vec![
            asked("You · Claude", "请检查"),
            Entry::output("Claude", REPLY),
        ];
        let first = render(&mut app, &ctx, SIZE, time);
        assert!(mentions(&first, "请先运行测试") && mentions(&first, "日本"));
        let first = placed(&ctx, &first);
        for i in 1..5 {
            let next = render(&mut app, &ctx, SIZE, time + f64::from(i) * 0.1);
            assert_eq!(placed(&ctx, &next), first, "{start} {i}");
        }
    }
    Ok(())
}

#[test]
fn the_caret_a_selection_and_the_place_in_a_chat_stay() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    app.desk.appearance.reduce_motion = true;
    let s = app.desk.session_mut();
    s.history = (0..40)
        .map(|n| Entry::output("Claude", format!("Answer {n}\n\nMore about it.")))
        .collect();
    s.draft.text = "ab".into();
    settled(&mut app, &ctx, SIZE, 0.);
    let middle = egui::pos2(620., 400.);
    for i in 0..6 {
        let up = scroll(middle, egui::vec2(0., 150.));
        frame(&mut app, &ctx, SIZE, 0.2 + f64::from(i) * 0.1, up);
    }
    // The list glides to its place.
    for i in 1..20 {
        render(&mut app, &ctx, SIZE, 1. + f64::from(i) * 0.1);
    }
    let out = settled(&mut app, &ctx, SIZE, 3.);
    let near = |t: &&egui::epaint::TextShape| (t.pos.y - middle.y).abs() < 40.;
    let mut answers = texts(&out).filter(|t| t.galley.text().starts_with("Answer"));
    let chosen = answers.find(near).unwrap().galley.text().to_owned();
    let place = |out: &egui::FullOutput| {
        let answer = texts(out).find(|t| t.galley.text() == chosen).unwrap();
        egui::Rect::from_min_size(answer.pos, answer.galley.size())
    };
    let rect = place(&out);
    let inset = egui::vec2(0.5, 4.);
    let (from, to) = (rect.left_top() + inset, rect.right_bottom() - inset);
    let out = select(&mut app, &ctx, SIZE, from, to);
    assert!(shows(&out, "Quote"));
    let few = number_of_fonts(&ctx);
    assert_eq!(place(&out), rect);
    // Someone types the first such letter, in the middle of a prompt.
    let mut t = ctx.input(|i| i.time);
    let mut press = |app: &mut App, events| {
        t += 0.1;
        frame(app, &ctx, SIZE, t, events)
    };
    app.focus_prompt = true;
    press(&mut app, vec![]);
    set_caret(&ctx, 1);
    let out = press(&mut app, typed("中"));
    assert_eq!(app.desk.session().draft.text, "a中b");
    assert!(mentions(&out, "a中b") && number_of_fonts(&ctx) > few);
    placed(&ctx, &out);
    let out = press(&mut app, typed("文"));
    assert_eq!(app.desk.session().draft.text, "a中文b");
    assert_eq!(place(&out), rect);
    let out = press(&mut app, vec![egui::Event::Copy]);
    assert_eq!(copied(&out), Some(&*chosen));
    Ok(())
}

#[test]
fn emoji_signs_and_columns_are_the_same_with_more_fonts() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    render(&mut app, &ctx, SIZE, 0.);
    let sizes = |ctx: &Context| -> Vec<_> {
        let signs = "🚀✅⚠️👍🏽🇫🇮1️⃣⏺⏸▶➡♾☯★☑✔✖■│└←→ℹ↩ßñἀЖ";
        let families = [FontFamily::Proportional, FontFamily::Monospace, bold()];
        let mut all = vec![];
        for font in families.map(|f| FontId::new(20., f)) {
            for c in signs.chars() {
                let text = format!("x{c}x");
                let line = ctx.fonts_mut(|f| f.layout_no_wrap(text, font.clone(), Color32::WHITE));
                let glyphs = line.rows[0].glyphs.iter();
                all.extend(glyphs.map(|g| (c, g.pos, g.uv_rect.offset, g.uv_rect.size)));
            }
        }
        all
    };
    let (few, before) = (number_of_fonts(&ctx), sizes(&ctx));
    app.desk.session_mut().history = vec![Entry::output("Claude", REPLY)];
    render(&mut app, &ctx, SIZE, 0.1);
    assert!(number_of_fonts(&ctx) > few);
    assert_eq!(sizes(&ctx), before);
    Ok(())
}

type Draw<'a> = dyn FnMut(&mut App, &str, [u32; 2]) -> Result<()> + 'a;

// Rendered by `previews` with INITD_SHOTS=scripts-….
pub(super) fn shots(draw: &mut Draw) -> Result<()> {
    use crate::store::Scheme;
    for (scheme, theme) in [(Scheme::Dark, "dark"), (Scheme::Light, "light")] {
        let (_dir, mut app, _) = app()?;
        app.sidebar = true;
        app.tab = Tab::Sessions;
        app.desk.appearance.scheme = scheme;
        let s = app.desk.session_mut();
        s.title = "修复购物车 カート 장바구니".into();
        s.folders = vec!["项目".into()];
        s.history = vec![
            asked("You · Claude", "请检查 cart.rs 并修复。"),
            Entry::output("Claude", REPLY),
        ];
        s.draft.text = "谢谢！ ありがとう 고마워요 תודה شكرا".into();
        draw(&mut app, &format!("scripts-{theme}"), SIZE)?;
        drop(app.dock.failed_terminal());
        app.dock.print("\x1b[2J\x1b[H一二三四 |\r\n12345678 |\r\nテスト   |\r\n한국어   |\r\nשלום     |\r\nعربي     |\r\nПривет   |");
        draw(&mut app, &format!("scripts-terminal-{theme}"), SIZE)?;
    }
    Ok(())
}
