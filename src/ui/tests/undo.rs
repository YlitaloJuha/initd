//! Undo and Redo right before a file closes, by key and by its close button.
use super::*;
use egui::{Event, Modifiers, os::OperatingSystem};

const SIZE: [u32; 2] = [1240, 800];

/// The modifiers as each system reports them, and its keys for Redo.
fn systems() -> [(OperatingSystem, Modifiers, Event); 2] {
    let mac = Modifiers::MAC_CMD | Modifiers::COMMAND;
    let windows = Modifiers::CTRL | Modifiers::COMMAND;
    [
        (
            OperatingSystem::Mac,
            mac,
            key_with(Key::Z, true, mac | Modifiers::SHIFT),
        ),
        (
            OperatingSystem::Windows,
            windows,
            key_with(Key::Y, true, windows),
        ),
    ]
}

struct Window {
    dir: tempfile::TempDir,
    app: App,
    ctx: Context,
    held: Modifiers,
}

impl Window {
    /// A file with the caret at its start.
    fn new(os: OperatingSystem, held: Modifiers) -> Result<Self> {
        let (dir, app, ctx) = super::find::opened(&[("a.txt", "old")])?;
        ctx.enable_accesskit();
        ctx.set_os(os);
        let mut window = Self {
            dir,
            app,
            ctx,
            held,
        };
        window.send(vec![key_with(Key::F, true, held)]);
        window.send(vec![key(Key::Escape)]);
        window.send(vec![]);
        Ok(window)
    }

    fn send(&mut self, events: Vec<Event>) -> egui::FullOutput {
        let held = events.iter().any(|e| match e {
            Event::Key { modifiers, .. } => modifiers.command,
            _ => false,
        });
        let held = if held { self.held } else { Modifiers::NONE };
        let time = self.ctx.input(|i| i.time) + 0.05;
        frame_at_scale(&mut self.app, &self.ctx, SIZE, time, events, 1., held)
    }

    /// So many events in each frame. Then what the next frames show.
    fn all(&mut self, events: Vec<Event>, batch: usize) -> egui::FullOutput {
        for events in events.chunks(batch) {
            self.send(events.to_vec());
        }
        self.send(vec![]);
        self.send(vec![])
    }

    fn close(&mut self, click: bool) -> Vec<Event> {
        if click {
            // The dot of unsaved edits moves the button. This is on it with the dot and without.
            let aside = if self.text() == Some("old") { 5. } else { -5. };
            let x = button_pos(&self.send(vec![]), "Close file") + egui::vec2(aside, 0.);
            vec![Event::PointerMoved(x), primary(x, true), primary(x, false)]
        } else {
            [true, false]
                .map(|down| key_with(Key::W, down, self.held))
                .into()
        }
    }

    /// The text of the file, or nothing once it is closed.
    fn text(&self) -> Option<&str> {
        self.app.explorer[&0].docs.first().map(|d| d.text())
    }
}

/// Each system, by key and by click, with one event or more in a frame, or all of them. A slow
/// frame can end between the press and the release of a click.
fn ways() -> impl Iterator<Item = (OperatingSystem, Modifiers, Event, bool, usize)> {
    systems().into_iter().flat_map(|(os, held, redo)| {
        [false, true].into_iter().flat_map(move |click| {
            let redo = redo.clone();
            [1, 2, 3, 9].map(move |batch| (os, held, redo.clone(), click, batch))
        })
    })
}

#[test]
fn a_file_closes_at_once_after_its_last_edit_is_undone() -> Result<()> {
    for (os, held, _, click, batch) in ways() {
        // The question can already be there.
        for asked in [false, true] {
            let way = format!("{os:?}, click {click}, batch {batch}, asked {asked}");
            let mut window = Window::new(os, held)?;
            window.send(typed("new "));
            assert_eq!(window.text(), Some("new old"), "{way}");
            if asked {
                let close = window.close(false);
                assert!(shows(&window.all(close, 1), "Unsaved changes"), "{way}");
            }
            let mut events = vec![key_with(Key::Z, true, held)];
            events.extend(window.close(click));
            let out = window.all(events, batch);
            assert_eq!(window.text(), None, "{way}");
            assert!(!shows(&out, "Unsaved changes"), "{way}");
            let file = window.dir.path().join("a.txt");
            assert_eq!(std::fs::read_to_string(file)?, "old");
        }
    }
    Ok(())
}

#[test]
fn an_edit_right_before_the_close_is_asked_about() -> Result<()> {
    for (os, held, redo, click, batch) in ways() {
        let undo = key_with(Key::Z, true, held);
        let more = || Event::Paste("more ".into());
        for (typed_before, events, text) in [
            (false, typed("new "), "new old"),
            (false, vec![more()], "more old"),
            (true, typed("x"), "new xold"),
            (true, vec![undo.clone(), redo], "new old"),
            (true, vec![undo.clone(), more()], "more old"),
            (true, vec![undo, Event::Text("x".into())], "xold"),
        ] {
            let way = format!("{os:?}, click {click}, batch {batch}, {events:?}");
            let mut window = Window::new(os, held)?;
            if typed_before {
                window.send(typed("new "));
            }
            let mut events = events;
            events.extend(window.close(click));
            let out = window.all(events, batch);
            assert_eq!(window.text(), Some(text), "{way}");
            let keep = label_pos(&out, "Keep editing");
            let events = [true, false].map(|down| primary(keep, down));
            let out = window.all([hover(keep), events.into()].concat(), 1);
            assert!(!shows(&out, "Unsaved changes"), "{way}");
            assert_eq!(window.text(), Some(text), "{way}");
        }
    }
    Ok(())
}

#[test]
fn quitting_asks_about_an_edit_that_came_back_in_the_last_frame() -> Result<()> {
    for (os, held, redo) in systems() {
        let mut window = Window::new(os, held)?;
        window.send(typed("new "));
        window.send(vec![key_with(Key::Z, true, held)]);
        assert_eq!(window.text(), Some("old"));
        super::keys::close_with(&mut window.app, &window.ctx, vec![redo]);
        assert_eq!(window.text(), Some("new old"), "{os:?}");
        assert!(!window.app.ready_to_close && window.app.dialog == Dialog::Closing);
        // Nothing is left to ask about once it is undone in the same way.
        window.app.dialog = Dialog::None;
        window.send(vec![]);
        window.send(vec![]);
        let undo = key_with(Key::Z, true, held);
        super::keys::close_with(&mut window.app, &window.ctx, vec![undo]);
        assert_eq!(window.text(), Some("old"), "{os:?}");
        assert!(window.app.ready_to_close);
    }
    Ok(())
}
