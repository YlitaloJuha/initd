//! Search a tab's retained screen and scrollback, never its shell history.
use super::*;
use crate::ui::find::Bar;

// Linear cell offsets relative to the live screen. Negative offsets are history.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Hit {
    pub start: i32,
    pub end: i32,
}

#[derive(Default)]
pub(super) struct Find {
    bar: Bar,
    hits: Vec<Hit>,
    current: usize,
    scanned: Option<(u64, (u16, u16))>,
    next_refresh: f64,
}

impl Find {
    pub fn bar(&mut self, ui: &mut Ui, id: Id, focus: bool) -> bool {
        let found = (Some(self.current), self.hits.len());
        let close = self.bar.show(ui, id, "Find in terminal", found, focus);
        if self.bar.edited {
            self.scanned = None;
        }
        close
    }

    pub fn update(&mut self, ui: &Ui, screen: &mut vt100::Screen, generation: u64) {
        let version = (generation, screen.size());
        let reset = self.scanned.is_none();
        let now = ui.input(|i| i.time);
        if self.scanned != Some(version) {
            // Coalesce bursts of output, but always answer edits and navigation immediately.
            if !reset
                && self.bar.step == 0
                && now < self.next_refresh
                && self.scanned.is_some_and(|v| v.1 == version.1)
            {
                ui.ctx()
                    .request_repaint_after(Duration::from_secs_f64(self.next_refresh - now));
                return;
            }
            let newest = self.current + 1 == self.hits.len();
            self.hits = search(screen, &self.bar.query);
            let last = self.hits.len().saturating_sub(1);
            self.current = if reset || newest {
                last
            } else {
                self.current.min(last)
            };
            self.scanned = Some(version);
            self.next_refresh = now + 0.15;
            ui.ctx().request_repaint();
        }
        let step = std::mem::take(&mut self.bar.step);
        if !self.hits.is_empty() && (reset || step != 0) {
            self.current = (self.current as i32 + step).rem_euclid(self.hits.len() as i32) as usize;
            let (rows, cols) = screen.size();
            let row = self.hits[self.current].start.div_euclid(i32::from(cols));
            let visible = row + screen.scrollback() as i32;
            if !(0..i32::from(rows)).contains(&visible) {
                screen.set_scrollback((i32::from(rows) / 2 - row).max(0) as usize);
            }
            ui.ctx().request_repaint();
        }
    }

    pub fn highlights(&self, screen: &vt100::Screen) -> impl FnMut(Cell) -> Option<bool> + '_ {
        let cols = i32::from(screen.size().1);
        let top = -(screen.scrollback() as i32) * cols;
        let mut i = self.hits.partition_point(|h| h.end < top);
        move |(r, c)| {
            let at = top + i32::from(r) * cols + i32::from(c);
            while self.hits.get(i).is_some_and(|h| h.end < at) {
                i += 1;
            }
            self.hits
                .get(i)
                .filter(|h| h.start <= at)
                .map(|_| i == self.current)
        }
    }
}

/// Text joined across soft wraps, with the cells that show each byte of it.
#[derive(Default)]
pub(super) struct Line {
    pub text: String,
    pub cells: Vec<Hit>,
    /// The last row has text up to its edge.
    pub full: bool,
}

impl Line {
    /// Add a visible row.
    pub fn add(&mut self, screen: &vt100::Screen, r: u16, lower: bool) {
        let cols = screen.size().1;
        let base = (i32::from(r) - screen.scrollback() as i32) * i32::from(cols);
        let mut gap = 0;
        for c in 0..cols {
            let Some(cell) = screen.cell(r, c) else {
                continue;
            };
            if cell.is_wide_continuation() {
                continue;
            }
            if !cell.has_contents() {
                gap += 1;
                continue;
            }
            let pos = base + i32::from(c);
            for space in pos - gap..pos {
                self.text.push(' ');
                self.cells.push(Hit {
                    start: space,
                    end: space,
                });
            }
            gap = 0;
            if lower {
                let text = cell.contents().chars().flat_map(char::to_lowercase);
                self.text.extend(text);
            } else {
                self.text.push_str(cell.contents());
            }
            // match_indices returns byte positions. Map every byte back to
            // its full glyph, including combining marks and wide cells.
            self.cells.resize(
                self.text.len(),
                Hit {
                    start: pos,
                    end: pos + i32::from(cell.is_wide()),
                },
            );
        }
        // A wide letter that does not fit leaves the last cell empty.
        self.full = gap == 0 || gap == 1 && screen.cell(r + 1, 0).is_some_and(vt100::Cell::is_wide);
    }
}

fn search(screen: &mut vt100::Screen, query: &str) -> Vec<Hit> {
    let mut hits = vec![];
    if query.trim().is_empty() {
        return hits;
    }
    let needle = query.to_lowercase();
    let rows = screen.size().0;
    let original = screen.scrollback();
    screen.set_scrollback(usize::MAX);
    let mut line = Line::default();
    // Visit each row once. Carry text across soft wraps, even between pages.
    loop {
        let back = screen.scrollback();
        let count = if back == 0 {
            rows
        } else {
            back.min(usize::from(rows)) as u16
        };
        for r in 0..count {
            line.add(screen, r, true);
            if !screen.row_wrapped(r) || (back == 0 && r + 1 == rows) {
                for (i, _) in line.text.match_indices(&needle) {
                    hits.push(Hit {
                        start: line.cells[i].start,
                        end: line.cells[i + needle.len() - 1].end,
                    });
                }
                line = Line::default();
            }
        }
        if back == 0 {
            break;
        }
        screen.set_scrollback(back - usize::from(count));
    }
    screen.set_scrollback(original);
    hits
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_maps_wide_and_wrapped_text_and_restores_viewport() {
        let mut p = vt100::Parser::new(3, 8, 12);
        p.process("Ä界12345WRAP\r\nHello\r\nWORLD\r\n3\r\n4\r\n5".as_bytes());
        let s = p.screen_mut();
        s.set_scrollback(1);
        let old = s.scrollback();
        s.set_scrollback(usize::MAX);
        let first = -(s.scrollback() as i32) * 8;
        s.set_scrollback(old);
        assert!(first < -24);
        assert_eq!(
            search(s, "ä界"),
            [Hit {
                start: first,
                end: first + 2
            }]
        );
        assert_eq!(
            search(s, "45wrap"),
            [Hit {
                start: first + 6,
                end: first + 11
            }]
        );
        assert!(search(s, "helloworld").is_empty());
        assert_eq!(s.scrollback(), old);
    }

    #[test]
    fn matches_span_tabs_and_wraps_and_mark_only_their_own_cells() {
        let mut p = vt100::Parser::new(4, 12, 4);
        p.process(b"older\r\nold\r\nid\tname\r\nlong-file-name.rs");
        let s = p.screen_mut();
        assert_eq!(
            search(s, "id      name"),
            [Hit { start: 12, end: 23 }],
            "a tab leaves cells without text"
        );
        assert!(search(s, "idname").is_empty());
        let find = Find {
            hits: search(s, "name"),
            current: 1,
            ..Default::default()
        };
        for down in [0, 1] {
            s.set_scrollback(usize::from(down));
            let mut mark = find.highlights(s);
            let marked: Vec<_> = (0..4)
                .flat_map(|r| (0..12).map(move |c| (r, c)))
                .filter_map(|at| mark(at).map(|current| (at, current)))
                .collect();
            let expected: Vec<_> = [
                (1, 8, false),
                (1, 9, false),
                (1, 10, false),
                (1, 11, false),
                (2, 10, true),
                (2, 11, true),
                (3, 0, true),
                (3, 1, true),
            ]
            .into_iter()
            .map(|(r, c, current)| ((r + down, c), current))
            .filter(|((r, _), _)| *r < 4)
            .collect();
            assert_eq!(marked, expected);
        }
    }

    #[test]
    fn find_keys_stay_out_of_shell_and_wrap_across_scrollback() {
        let ctx = Context::default();
        configure(&ctx);
        let (mut tab, typed) = fixture(false);
        let parser = tab.shell.as_ref().unwrap().screen.clone();
        let text = format!("First HIT\r\n{}last hit", "row\r\n".repeat(14));
        failure::feed(&mut parser.lock().unwrap(), text.as_bytes());
        let mut time = 0.;
        // Draws as many frames as the panel asks for, then reads the match count on screen.
        let mut after = |wait: f64, mut events: Vec<Event>| {
            time += wait;
            for _ in 0..10 {
                time += 0.01;
                let out = ctx.run(
                    egui::RawInput {
                        time: Some(time),
                        screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(460., 250.))),
                        events: std::mem::take(&mut events),
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| tab.show(ui, &[]));
                    },
                );
                assert!(
                    !out.platform_output
                        .commands
                        .iter()
                        .any(|c| matches!(c, egui::OutputCommand::CopyText(_)))
                );
                if out.viewport_output[&egui::ViewportId::ROOT].repaint_delay > Duration::ZERO {
                    return out.shapes.iter().find_map(|s| match &s.shape {
                        egui::Shape::Text(t)
                            if t.galley.text().contains(" / ")
                                || t.galley.text() == "No results" =>
                        {
                            Some(t.galley.text().to_owned())
                        }
                        _ => None,
                    });
                }
            }
            panic!("The terminal never stopped repainting");
        };
        let mut render = |events| after(0.2, events);
        let key = |key, modifiers| Event::Key {
            key,
            modifiers,
            physical_key: None,
            pressed: true,
            repeat: false,
        };
        let pos = egui::pos2(150., 150.);
        render(vec![]);
        for pressed in [true, false] {
            render(vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    pressed,
                    button: egui::PointerButton::Primary,
                    modifiers: Default::default(),
                },
            ]);
        }
        assert!(focused(&ctx));
        render(vec![key(Key::F, egui::Modifiers::COMMAND)]);
        let shown = |text: &str| Some(text.to_owned());
        assert_eq!(render(vec![Event::Text("hit".into())]), shown("2 / 2"));
        assert_eq!(
            render(vec![key(Key::Enter, egui::Modifiers::NONE)]),
            shown("1 / 2")
        );
        assert!(parser.lock().unwrap().screen().scrollback() > 0);
        assert_eq!(
            render(vec![key(Key::Enter, egui::Modifiers::SHIFT)]),
            shown("2 / 2")
        );
        assert_eq!(parser.lock().unwrap().screen().scrollback(), 0);
        failure::feed(&mut parser.lock().unwrap(), b" hit");
        assert_eq!(render(vec![]), shown("3 / 3"));
        failure::feed(&mut parser.lock().unwrap(), b" hit");
        assert_eq!(
            after(0., vec![]),
            shown("3 / 3"),
            "bursts are searched once"
        );
        let mut render = |events| after(0.2, events);
        assert_eq!(render(vec![]), shown("4 / 4"));
        assert_eq!(render(vec![Event::Text("xyz".into())]), shown("No results"));
        assert_eq!(render(vec![key(Key::Escape, egui::Modifiers::NONE)]), None);
        assert!(focused(&ctx));
        assert!(typed.try_recv().is_err());
        render(vec![Event::Text("ls".into())]);
        assert_eq!(typed.try_recv().unwrap(), b"ls");
    }
}
