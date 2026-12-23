//! Search a tab's retained screen and scrollback, never its shell history.
use super::*;

// Linear cell offsets relative to the live screen. Negative offsets are history.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Hit {
    start: i32,
    end: i32,
}

#[derive(Default)]
pub(super) struct Find {
    query: String,
    hits: Vec<Hit>,
    current: usize,
    scanned: Option<(u64, (u16, u16))>,
    next_refresh: f64,
    step: i32,
}

impl Find {
    /// Returns true on dismissal. Consume navigation before the text edit or
    /// terminal can interpret Enter/Escape as input.
    pub fn bar(&mut self, ui: &mut Ui, id: Id, focus: bool) -> bool {
        let focused = ui.is_enabled() && ui.memory(|m| m.has_focus(id));
        if focused {
            self.step = ui.input_mut(|i| {
                if i.consume_key(egui::Modifiers::SHIFT, Key::Enter) {
                    -1
                } else if i.consume_key(egui::Modifiers::NONE, Key::Enter) {
                    1
                } else {
                    0
                }
            });
        }
        let c = colors();
        let width = (ui.available_width() - 210.).max(60.);
        let edit = Frame::new()
            .fill(c.canvas)
            .corner_radius(6)
            .stroke(Stroke::new(1_f32, if focused { c.accent } else { c.edge }))
            .outer_margin(egui::Margin::symmetric(0, 3))
            .inner_margin(egui::Margin::symmetric(8, 2))
            .show(ui, |ui| {
                let (_, r) = ui.allocate_space(vec2(15., 18.));
                Icon::Search.draw(ui.painter(), r.center(), 14., c.muted);
                ui.add(
                    TextEdit::singleline(&mut self.query)
                        .id(id)
                        .frame(false)
                        .hint_text("Find in terminal")
                        .desired_width(width),
                )
            })
            .inner;
        art::field_name(&edit, "Find in terminal");
        // egui can clear keyboard focus before dispatching Escape to the edit.
        if ui.is_enabled()
            && (focused || edit.lost_focus())
            && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape))
        {
            return true;
        }
        if edit.changed() {
            self.scanned = None;
        }
        let count = if self.query.is_empty() {
            String::new()
        } else if self.hits.is_empty() {
            "No results".to_owned()
        } else {
            format!("{} / {}", self.current + 1, self.hits.len())
        };
        ui.add_sized(vec2(68., 22.), egui::Label::new(label(&count)).truncate())
            .on_hover_text(count);
        ui.spacing_mut().button_padding.x = 4.;
        for (glyph, name, step) in [
            ("↑", "Previous match · Shift+Enter", -1),
            ("↓", "Next match · Enter", 1),
        ] {
            let button = ui.add_enabled(
                !self.hits.is_empty(),
                Button::new(glyph).min_size(vec2(24., 24.)),
            );
            if art::named(button, name).clicked() {
                self.step = step;
            }
        }
        if focus || self.step != 0 {
            edit.request_focus();
        }
        Icon::Close
            .button(ui, 22., false, "Close search · Esc")
            .clicked()
    }

    pub fn update(&mut self, ui: &Ui, screen: &mut vt100::Screen, generation: u64) {
        let version = (generation, screen.size());
        let reset = self.scanned.is_none();
        let now = ui.input(|i| i.time);
        if self.scanned != Some(version) {
            // Coalesce bursts of output, but always answer edits and navigation immediately.
            if !reset
                && self.step == 0
                && now < self.next_refresh
                && self.scanned.is_some_and(|v| v.1 == version.1)
            {
                ui.ctx()
                    .request_repaint_after(Duration::from_secs_f64(self.next_refresh - now));
                return;
            }
            let newest = self.current + 1 == self.hits.len();
            self.hits = search(screen, &self.query);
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
        let step = std::mem::take(&mut self.step);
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

fn search(screen: &mut vt100::Screen, query: &str) -> Vec<Hit> {
    let mut hits = vec![];
    if query.trim().is_empty() {
        return hits;
    }
    let needle = query.to_lowercase();
    let (rows, cols) = screen.size();
    let original = screen.scrollback();
    screen.set_scrollback(usize::MAX);
    let mut line = String::new();
    let mut cells = Vec::new();
    // Visit each row once. Carry text across soft wraps, even between pages.
    loop {
        let back = screen.scrollback();
        let count = if back == 0 {
            rows
        } else {
            back.min(usize::from(rows)) as u16
        };
        for r in 0..count {
            let base = (i32::from(r) - back as i32) * i32::from(cols);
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
                    line.push(' ');
                    cells.push(Hit {
                        start: space,
                        end: space,
                    });
                }
                gap = 0;
                line.extend(cell.contents().chars().flat_map(char::to_lowercase));
                // match_indices returns byte positions. Map every byte back to
                // its full glyph, including combining marks and wide cells.
                cells.resize(
                    line.len(),
                    Hit {
                        start: pos,
                        end: pos + i32::from(cell.is_wide()),
                    },
                );
            }
            if !screen.row_wrapped(r) || (back == 0 && r + 1 == rows) {
                for (i, _) in line.match_indices(&needle) {
                    hits.push(Hit {
                        start: cells[i].start,
                        end: cells[i + needle.len() - 1].end,
                    });
                }
                line.clear();
                cells.clear();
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
    fn find_keys_stay_out_of_shell_and_wrap_across_scrollback() {
        let ctx = Context::default();
        configure(&ctx);
        let (mut tab, typed) = fixture(false);
        let parser = tab.shell.as_ref().unwrap().screen.clone();
        let text = format!("First HIT\r\n{}last hit", "row\r\n".repeat(14));
        failure::feed(&mut parser.lock().unwrap(), text.as_bytes());
        let mut time = 0.;
        let mut render = |events| {
            time += 0.2;
            let out = ctx.run(
                egui::RawInput {
                    time: Some(time),
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(460., 250.))),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| tab.show(ui));
                },
            );
            assert!(
                !out.platform_output
                    .commands
                    .iter()
                    .any(|c| matches!(c, egui::OutputCommand::CopyText(_)))
            );
            tab.find.as_ref().map(|f| (f.current, f.hits.len()))
        };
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
        assert_eq!(render(vec![Event::Text("hit".into())]), Some((1, 2)));
        assert_eq!(
            render(vec![key(Key::Enter, egui::Modifiers::NONE)]),
            Some((0, 2))
        );
        assert!(parser.lock().unwrap().screen().scrollback() > 0);
        assert_eq!(
            render(vec![key(Key::Enter, egui::Modifiers::SHIFT)]),
            Some((1, 2))
        );
        assert_eq!(parser.lock().unwrap().screen().scrollback(), 0);
        failure::feed(&mut parser.lock().unwrap(), b" hit");
        assert_eq!(render(vec![]), Some((2, 3)));
        assert_eq!(render(vec![Event::Text("xyz".into())]), Some((0, 0)));
        assert_eq!(render(vec![key(Key::Escape, egui::Modifiers::NONE)]), None);
        assert!(focused(&ctx));
        assert!(typed.try_recv().is_err());
        render(vec![Event::Text("ls".into())]);
        assert_eq!(typed.try_recv().unwrap(), b"ls");
    }
}
