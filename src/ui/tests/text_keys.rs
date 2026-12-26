//! Keys and input methods in a text box of several lines.
use super::*;
use egui::text::{CCursor, CCursorRange};
use egui::{Event, ImeEvent, Modifiers};

struct Field {
    ctx: Context,
    text: String,
    time: f64,
    rect: egui::Rect,
}

impl Field {
    const ID: &str = "field";

    fn new(text: &str, at: usize) -> Self {
        let ctx = Context::default();
        configure(&ctx);
        let mut field = Self {
            ctx,
            text: text.into(),
            time: 0.,
            rect: egui::Rect::NOTHING,
        };
        field.pass(vec![]);
        field.select(at, at);
        field
    }

    fn at_end(text: &str) -> Self {
        Self::new(text, text.chars().count())
    }

    fn select(&mut self, from: usize, to: usize) {
        let id = egui::Id::new(Self::ID);
        let mut state = TextEdit::load_state(&self.ctx, id).unwrap_or_default();
        let range = CCursorRange::two(CCursor::new(from), CCursor::new(to));
        state.cursor.set_char_range(Some(range));
        state.store(&self.ctx, id);
    }

    fn caret(&self) -> usize {
        let state = TextEdit::load_state(&self.ctx, egui::Id::new(Self::ID)).unwrap();
        state.cursor.char_range().unwrap().primary.index
    }

    fn pass(&mut self, events: Vec<Event>) {
        self.time += 0.1;
        let input = egui::RawInput {
            time: Some(self.time),
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(600., 300.),
            )),
            events,
            ..Default::default()
        };
        let _ = self.ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let id = egui::Id::new(Self::ID);
                ui.memory_mut(|m| m.request_focus(id));
                self.rect = ui.add(caret::multiline(ui, id, &mut self.text)).rect;
            });
        });
    }

    fn press(&mut self, key: Key, modifiers: Modifiers) {
        self.pass(vec![key_with(key, true, modifiers)]);
    }

    fn compose(&mut self, text: &str) {
        self.pass(vec![Event::Ime(ImeEvent::Preedit(text.into()))]);
        // The caret is looked at again while nothing happens.
        self.pass(vec![]);
    }
}

#[test]
fn an_input_method_never_takes_the_character_before_it() {
    for (text, steps, commit) in [
        ("é क्", &["ष", "षा", "षाम"][..], "षाम"),
        ("ক্", &["ষ", "ষা"], "ষা"),
        ("éｶ", &["\u{ff9e}", "\u{ff9e}ｷ"], "\u{ff9e}ｷ"),
        ("é o", &["\u{308}", "\u{308}x"], "\u{308}x"),
        ("👩\u{200d}", &["💻", "💻a"], "💻a"),
        ("🇫", &["🇮", "🇮a"], "🇮a"),
        ("👍🏽", &["k", "か", "かn", "漢"], "漢"),
        ("né", &["´"], "é"),
    ] {
        // Windows says when it starts. Both ways end with the finished text.
        for starts in [false, true] {
            let mut field = Field::at_end(text);
            if starts {
                field.pass(vec![Event::Ime(ImeEvent::Enabled)]);
            }
            for step in steps {
                field.compose(step);
                assert_eq!(field.text, format!("{text}{step}"));
            }
            field.pass(vec![
                Event::Ime(ImeEvent::Commit(commit.into())),
                Event::Ime(ImeEvent::Disabled),
            ]);
            field.pass(vec![]);
            assert_eq!(field.text, format!("{text}{commit}"));
        }
    }
    // One that is closed leaves its text selected. The next key takes only that.
    let mut field = Field::at_end("👩\u{200d}");
    field.compose("💻");
    field.pass(vec![Event::Ime(ImeEvent::Disabled)]);
    field.pass(vec![]);
    field.pass(typed("a"));
    assert_eq!(field.text, "👩\u{200d}a");
    // After it, keys go over a whole emoji again.
    field.pass(typed("👍🏽"));
    field.press(Key::Backspace, Modifiers::NONE);
    assert_eq!(field.text, "👩\u{200d}a");
    // egui gives no key to a box with an open method, so nothing may be selected for it.
    let mut field = Field::at_end("é 👍🏽");
    field.pass(vec![Event::Ime(ImeEvent::Enabled)]);
    field.press(Key::Backspace, Modifiers::NONE);
    field.pass(vec![Event::Ime(ImeEvent::Commit("x".into()))]);
    assert_eq!(field.text, "é 👍🏽x");
}

#[test]
fn backspace_takes_a_whole_emoji_but_one_sign_of_a_syllable() {
    for (text, left) in [
        ("a👍🏽", "a"),
        ("a👩🏽‍💻", "a"),
        ("a1️⃣", "a"),
        ("a🇫🇮", "a"),
        ("a🏴󠁧󠁢󠁥󠁮󠁧󠁿", "a"),
        // A letter goes with its accent, as on macOS.
        ("cafe\u{301}", "caf"),
        ("tiê\u{301}", "ti"),
        ("か\u{3099}", ""),
        ("Tiếng Việt", "Tiếng Việ"),
        ("työ", "ty"),
        ("한국", "한"),
        ("स्त्री", "स्त्र"),
        ("क्ष", "क्"),
        ("ক্ষা", "ক্ষ"),
        ("ที่", "ที"),
        ("ນ້ຳ", "ນ້"),
        ("دَّ", "دَ"),
        ("שָׁ", "שָ"),
        ("கோ", "க"),
        ("မြို့", "မြို"),
        ("ក្សី", "ក្ស"),
    ] {
        // The rest of a line keeps the text from being plain ASCII.
        let mut field = Field::at_end(&format!("é {text}"));
        field.press(Key::Backspace, Modifiers::NONE);
        field.pass(vec![]);
        assert_eq!(field.text, format!("é {left}"), "{text}");
        assert_eq!(field.caret(), field.text.chars().count());
    }
}

#[test]
fn a_syllable_can_be_written_in_front_of_another() {
    let mut field = Field::new("ष", 0);
    for sign in ["क", "\u{94d}", "त"] {
        field.pass(typed(sign));
        field.pass(vec![]);
    }
    assert_eq!(field.text, "क्तष");
}

#[test]
fn one_press_is_one_step_whatever_else_happens() {
    let coder = "keep every word here 👩🏽‍💻";
    // A click in the same pass moves the caret first.
    let mut field = Field::at_end(coder);
    let start = field.rect.left_top() + egui::vec2(5., 10.);
    field.pass(vec![Event::PointerMoved(start)]);
    field.pass(vec![primary(start, true), key(Key::Backspace)]);
    field.pass(vec![primary(start, false)]);
    assert!(field.text.ends_with(" word here 👩🏽‍💻"), "{}", field.text);
    assert!(field.text.chars().count() + 1 >= coder.chars().count());
    // What is typed first is what Backspace takes.
    let mut field = Field::at_end("é 👍🏽");
    let mut events = typed("x");
    events.push(key(Key::Backspace));
    field.pass(events);
    assert_eq!(field.text, "é 👍🏽");
    field.pass(vec![key(Key::Backspace), key(Key::Backspace)]);
    assert_eq!(field.text, "é");
    // So does a letter under very many accents.
    let mut field = Field::at_end(&format!("é a{}", "\u{301}".repeat(5000)));
    field.press(Key::Backspace, Modifiers::NONE);
    assert_eq!(field.text, "é ");
}

#[test]
fn shift_does_not_split_an_emoji() {
    let mut field = Field::at_end("é 👩🏽‍💻👍🏽");
    field.press(Key::Backspace, Modifiers::SHIFT);
    assert_eq!(field.text, "é 👩🏽‍💻");
    field.select(2, 2);
    field.press(Key::Delete, Modifiers::SHIFT);
    // On Windows this is the key to cut.
    assert_eq!(
        field.text,
        if cfg!(windows) {
            "é 👩🏽‍💻"
        } else {
            "é "
        }
    );
}

#[test]
fn keys_that_go_by_words_also_pass_an_emoji() {
    let word = Modifiers {
        alt: cfg!(target_os = "macos"),
        ctrl: !cfg!(target_os = "macos"),
        command: !cfg!(target_os = "macos"),
        ..Default::default()
    };
    let text = "one ⚠️ 👍🏽 👩🏽‍💻";
    let more = "1️⃣ 🏴󠁧󠁢󠁥󠁮󠁧󠁿 🇫🇮 ⚠️👍🏽";
    for shift in [false, true] {
        let word = Modifiers { shift, ..word };
        let mut field = Field::at_end(more);
        for _ in 0..12 {
            field.press(Key::ArrowLeft, word);
            field.pass(vec![]);
        }
        assert_eq!(field.caret(), 0);
        let mut field = Field::at_end(text);
        for _ in 0..8 {
            field.press(Key::ArrowLeft, word);
            field.pass(vec![]);
        }
        assert_eq!(field.caret(), 0);
        for _ in 0..8 {
            field.press(Key::ArrowRight, word);
            field.pass(vec![]);
        }
        assert_eq!(field.caret(), text.chars().count());
        field.press(Key::ArrowRight, word);
        field.press(Key::ArrowRight, Modifiers::NONE);
        field.press(Key::ArrowRight, word);
        field.press(Key::Backspace, Modifiers::NONE);
        assert_eq!(field.text, "one ⚠️ 👍🏽 ");
    }
    #[cfg(target_os = "macos")]
    {
        let mut field = Field::at_end(text);
        for wanted in [10, 9, 7, 6, 4] {
            field.press(Key::B, Modifiers::CTRL);
            field.pass(vec![]);
            assert_eq!(field.caret(), wanted);
        }
        for wanted in [6, 7, 9, 10, 14] {
            field.press(Key::F, Modifiers::CTRL);
            field.pass(vec![]);
            assert_eq!(field.caret(), wanted);
        }
    }
}
