use super::*;
use egui::text::{CCursor, CCursorRange};
use pulldown_cmark::Alignment;
use std::ops::Range;

pub(in crate::ui::editor) struct Table {
    span: Range<usize>,
    indent: String,
    rows: Vec<Vec<String>>,
    align: Vec<Alignment>,
    id: egui::Id,
    new: bool,
    editing: bool,
}

pub(super) fn alignment(align: Alignment) -> egui::Align {
    match align {
        Alignment::Center => egui::Align::Center,
        Alignment::Right => egui::Align::RIGHT,
        _ => egui::Align::LEFT,
    }
}

// Keep the Markdown inside cells (including links and emphasis). Any backslash
// before a pipe keeps it in the cell, even one that follows another backslash.
fn cells(line: &str) -> Vec<String> {
    let line = line.trim();
    let line = line.strip_prefix('|').unwrap_or(line);
    let mut row = Vec::new();
    let mut escaped = false;
    let mut start = 0;
    for (i, c) in line.char_indices() {
        if c == '|' && !escaped {
            row.push(line[start..i].trim().replace("\\|", "|"));
            start = i + 1;
        }
        escaped = c == '\\';
    }
    if start < line.len() {
        row.push(line[start..].trim().replace("\\|", "|"));
    }
    row
}

fn write_cell(out: &mut String, cell: &str) {
    out.push_str(&cell.replace('|', "\\|").replace(['\n', '\r'], " "));
}

impl Table {
    pub(super) fn existing(
        source: &str,
        mut span: Range<usize>,
        align: Vec<Alignment>,
    ) -> Result<Self> {
        // Leave the original final newline (or lack of one) outside the edit.
        span.end = span.start + source[span.clone()].trim_end_matches(['\n', '\r']).len();
        let mut lines = source[span.clone()].lines();
        let mut rows = vec![cells(lines.next().unwrap_or_default())];
        let divider = lines.next().unwrap_or_default();
        let indent = divider[..divider.len() - divider.trim_start_matches([' ', '\t', '>']).len()]
            .to_owned();
        ensure!(
            rows[0].len() == align.len() && !align.is_empty(),
            "Edit this table in Source to preserve its header."
        );
        for line in lines {
            let line = line.strip_prefix(&indent).unwrap_or(line);
            let mut row = cells(line);
            ensure!(
                row.len() <= align.len(),
                "This row has more cells than the header. Check the table in Source."
            );
            // Bound ragged tables before padding missing cells.
            ensure!(
                rows.len() * align.len() <= PAGE_BYTES * 2,
                "Use Source for this large table."
            );
            row.resize(align.len(), String::new());
            rows.push(row);
        }
        ensure!(
            rows.len().saturating_mul(indent.len() + align.len() * 3) <= PAGE_BYTES * 2,
            "This table is too large for the grid. Edit it in Source."
        );
        Ok(Self {
            span,
            rows,
            align,
            indent,
            new: false,
            editing: false,
            id: egui::Id::new(uuid::Uuid::new_v4()),
        })
    }

    pub(super) fn at(source: &str, caret: usize) -> Result<Self> {
        // Test the end of the line, where a new table would go. A caret before
        // the indent or quote marker of a table lies outside its span.
        let end = source[caret..]
            .find('\n')
            .map_or(source.len(), |i| caret + i);
        for (event, span) in Parser::new_ext(source, options()).into_offset_iter() {
            if !(span.contains(&end) || span.end == end && end == source.len()) {
                continue;
            }
            match event {
                // The span of a final table includes the empty line below it.
                Event::Start(Tag::Table(align))
                    if end < source.len() || !source.ends_with('\n') =>
                {
                    return Self::existing(source, span, align);
                }
                Event::Start(Tag::CodeBlock(_) | Tag::HtmlBlock) => {
                    bail!("Move the cursor outside the code or HTML block to insert a table.")
                }
                _ => {}
            }
        }
        Ok(Self {
            span: end..end,
            rows: vec![
                vec!["Column 1".into(), "Column 2".into()],
                vec![String::new(); 2],
            ],
            align: vec![Alignment::None; 2],
            indent: String::new(),
            new: true,
            editing: false,
            id: egui::Id::new(uuid::Uuid::new_v4()),
        })
    }

    fn replace(&mut self, body: &mut String) {
        let mut out = String::new();
        for (i, row) in self.rows.iter().enumerate() {
            if i != 0 {
                out.push('\n');
                out.push_str(&self.indent);
            }
            out.push('|');
            for value in row {
                out.push(' ');
                write_cell(&mut out, value);
                out.push_str(" |");
            }
            if i == 0 {
                out.push('\n');
                out.push_str(&self.indent);
                out.push('|');
                for align in &self.align {
                    out.push_str(match align {
                        Alignment::None => " --- |",
                        Alignment::Left => " :--- |",
                        Alignment::Center => " :---: |",
                        Alignment::Right => " ---: |",
                    });
                }
            }
        }
        if self.new {
            let before = &body[..self.span.start];
            let after = &body[self.span.end..];
            let gap = if before.is_empty() || before.ends_with("\n\n") {
                ""
            } else if before.ends_with('\n') {
                "\n"
            } else {
                "\n\n"
            };
            if !after.starts_with("\n\n") {
                out.push('\n');
            }
            body.insert_str(self.span.start, gap);
            self.span.start += gap.len();
            self.span.end = self.span.start;
            self.new = false;
        }
        body.replace_range(self.span.clone(), &out);
        self.span.end = self.span.start + out.trim_end_matches('\n').len();
    }

    pub(in crate::ui::editor) fn show(
        &mut self,
        ui: &mut Ui,
        edit_id: egui::Id,
        body: &mut Cow<'_, str>,
    ) -> bool {
        let mut done = false;
        let mut changed = self.new;
        let mut drop_row = None;
        let mut drop_col = None;
        let mut added_row = false;
        let mut added_column = false;
        ui.add_space(5.);
        ui.horizontal_wrapped(|ui| {
            ui.add_space(6.);
            done = ui
                .add(primary("Done"))
                .on_hover_text("Return to the document")
                .clicked();
            if ui.button("+ Row").clicked() {
                added_row = true;
                self.rows.push(vec![String::new(); self.align.len()]);
                changed = true;
            }
            if ui.button("+ Column").clicked() {
                added_column = true;
                self.align.push(Alignment::None);
                for row in &mut self.rows {
                    row.push(String::new());
                }
                changed = true;
            }
            if ui.available_width() >= 230. {
                ui.label(label("Changes stay in the unsaved document."));
            }
        });
        ui.add_space(6.);
        let can_remove = self.align.len() > 1;
        let width = ((ui.available_width() - 33.) / self.align.len() as f32 - 4.).clamp(96., 300.);
        ui.spacing_mut().item_spacing = vec2(4., 4.);
        ui.spacing_mut().button_padding = vec2(4., 2.);
        let count = self.rows.len();
        ScrollArea::both()
            .id_salt(self.id)
            .auto_shrink([false, false])
            .show_rows(ui, 27., count + 1, |ui, mut visible| {
                ui.set_min_width(26. + self.align.len() as f32 * (width + 4.));
                let top = ui.max_rect().top() - visible.start as f32 * 31.;
                if visible.start == 0 {
                    visible.start += 1;
                    ui.horizontal(|ui| {
                        ui.set_height(27.);
                        ui.add_space(26.);
                        for (col, align) in self.align.iter_mut().enumerate() {
                            ui.allocate_ui(vec2(width, 24.), |ui| {
                                ui.set_width(width);
                                let label = match align {
                                    Alignment::None => "Default",
                                    Alignment::Left => "Left",
                                    Alignment::Center => "Center",
                                    Alignment::Right => "Right",
                                };
                                egui::ComboBox::from_id_salt((self.id, col))
                                    .width(width - 24.)
                                    .truncate()
                                    .selected_text(label)
                                    .show_ui(ui, |ui| {
                                        ui.set_width(114.);
                                        ui.spacing_mut().item_spacing.y = 0.;
                                        for (alignment, name) in [
                                            (Alignment::None, "Default"),
                                            (Alignment::Left, "Left"),
                                            (Alignment::Center, "Center"),
                                            (Alignment::Right, "Right"),
                                        ] {
                                            if chrome::menu_choice(ui, name, *align == alignment)
                                                .clicked()
                                            {
                                                changed |= *align != alignment;
                                                *align = alignment;
                                                ui.close();
                                            }
                                        }
                                    });
                                if can_remove
                                    && Icon::Close
                                        .button(ui, 20., false, "Remove column")
                                        .clicked()
                                {
                                    drop_col = Some(col);
                                }
                            });
                        }
                    });
                }
                if added_row {
                    ui.scroll_to_rect(
                        egui::Rect::from_min_size(
                            egui::pos2(ui.clip_rect().left(), top + count as f32 * 31.),
                            vec2(1., 27.),
                        ),
                        None,
                    );
                }
                if added_column {
                    let right = ui.max_rect().left() + 26. + self.align.len() as f32 * (width + 4.);
                    ui.scroll_to_rect(
                        egui::Rect::from_min_size(
                            egui::pos2(right - width, ui.clip_rect().top()),
                            vec2(width, 1.),
                        ),
                        None,
                    );
                }
                for index in visible {
                    let i = index - 1;
                    let row = &mut self.rows[i];
                    ui.horizontal(|ui| {
                        ui.set_height(27.);
                        if i == 0 {
                            let (r, resp) =
                                ui.allocate_exact_size(vec2(22., 22.), egui::Sense::hover());
                            ui.painter().text(
                                r.center(),
                                Align2::CENTER_CENTER,
                                "H",
                                FontId::proportional(12.),
                                colors().muted,
                            );
                            resp.on_hover_text("Header row");
                        } else if Icon::Close.button(ui, 22., false, "Remove row").clicked() {
                            drop_row = Some(i);
                        }
                        for (j, cell) in row.iter_mut().enumerate() {
                            let font = if i == 0 {
                                FontId::new(13., bold())
                            } else {
                                FontId::proportional(13.)
                            };
                            let response = ui.add_sized(
                                vec2(width, 27.),
                                TextEdit::singleline(cell)
                                    .id(self.id.with((i, j)))
                                    .font(font)
                                    .min_size(vec2(width, 27.))
                                    .background_color(if i == 0 {
                                        colors().surface
                                    } else {
                                        colors().bar
                                    })
                                    .horizontal_align(alignment(self.align[j])),
                            );
                            art::field_name(&response, &format!("Row {}, column {}", i + 1, j + 1));
                            if !response.has_focus() {
                                ui.painter().rect_stroke(
                                    response.rect,
                                    4.,
                                    Stroke::new(1_f32, colors().border),
                                    egui::StrokeKind::Inside,
                                );
                            }
                            if response.gained_focus() {
                                response.scroll_to_me(None);
                            }
                            if response.changed() {
                                *cell = cell.replace(['\n', '\r'], " ");
                                changed = true;
                            }
                        }
                    });
                }
            });
        if let Some(i) = drop_row {
            self.rows.remove(i);
        }
        if let Some(j) = drop_col {
            self.align.remove(j);
            for row in &mut self.rows {
                row.remove(j);
            }
        }
        if drop_col.is_some() || drop_row.is_some() {
            // Cell undo histories must never migrate to a different cell.
            self.id = egui::Id::new(uuid::Uuid::new_v4());
            changed = true;
        }
        if changed {
            // A grid session is one source undo step. Each focused cell also
            // has TextEdit's own typing history while the grid is open.
            if !self.editing {
                let mut state = TextEdit::load_state(ui.ctx(), edit_id).unwrap_or_default();
                let caret =
                    CCursorRange::one(CCursor::new(body[..self.span.start].chars().count()));
                let mut undo = state.undoer();
                undo.add_undo(&(state.cursor.char_range().unwrap_or(caret), body.to_string()));
                state.set_undoer(undo);
                state.cursor.set_char_range(Some(caret));
                state.store(ui.ctx(), edit_id);
                self.editing = true;
            }
            self.replace(body.to_mut());
        }
        done
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_edit_preserves_alignment_markup_and_surrounding_source() -> Result<()> {
        let mut text =
            "🌲\n\nA | **B** | C\n:-- | :-: | --:\na\\|b | [x](y) | `code`\n1 | 2\n\nAfter"
                .to_owned();
        let mut table = Table::at(&text, text.find("**").unwrap())?;
        assert_eq!(table.rows[1], ["a|b", "[x](y)", "`code`"]);
        assert_eq!(table.rows[2], ["1", "2", ""]);
        table.rows[2][2] = "中|3".into();
        table.replace(&mut text);
        assert!(text.starts_with("🌲\n\n| A | **B** | C |\n| :--- | :---: | ---: |\n"));
        assert!(text.ends_with("| 1 | 2 | 中\\|3 |\n\nAfter"));
        let read = Table::at(&text, table.span.start)?;
        assert_eq!(read.rows, table.rows);
        assert_eq!(read.align, table.align);
        let extra = "| A | B |\n|---|---|\n| 1 | 2 | 3 |".to_owned();
        // Its short rows would grow far beyond a page once the grid fills them in.
        let ragged = format!(
            "{}\n{}\n{}",
            "|a".repeat(200),
            "|-".repeat(200),
            "|1\n".repeat(200)
        );
        for (source, reason) in [(extra, "more cells"), (ragged, "too large for the grid")] {
            let error = Table::at(&source, 0).err().context("opened")?;
            assert!(error.to_string().contains(reason), "{error}");
        }
        Ok(())
    }

    #[test]
    fn every_pipe_after_a_backslash_stays_in_its_cell_as_in_the_preview() -> Result<()> {
        let mut text = "| Regex | Note |\n| --- | --- |\n| `a\\\\|b` | x |".to_owned();
        let mut table = Table::at(&text, 0)?;
        assert_eq!(table.rows[1], [r"`a\|b`", "x"]);
        let source = text.clone();
        table.replace(&mut text);
        assert_eq!(text, source);
        Ok(())
    }

    #[test]
    fn an_indented_table_opens_from_its_first_line_and_keeps_its_indent() -> Result<()> {
        for text in [
            "> | A | B |\n> | --- | --- |\n> | 1 | 2 |",
            "- Options\n\n  | A | B |\n  | --- | --- |\n  | 1 | 2 |\n\nAfter",
        ] {
            let line = text[..text.find('|').unwrap()]
                .rfind('\n')
                .map_or(0, |i| i + 1);
            let mut table = Table::at(text, line)?;
            assert_eq!(table.rows, [["A", "B"], ["1", "2"]]);
            table.rows[1][1] = "3".into();
            let mut edited = text.to_owned();
            table.replace(&mut edited);
            assert_eq!(edited, text.replace('2', "3"));
        }
        let code = "- ```\n  a | b\n  ```\n";
        assert!(Table::at(code, 0).is_err());
        Ok(())
    }

    #[test]
    fn a_second_table_can_start_on_the_line_below_the_last_one() -> Result<()> {
        let first = "| A |\n| --- |\n| 1 |\n";
        let mut text = first.to_owned();
        Table::at(&text, text.len())?.replace(&mut text);
        assert_eq!(
            text,
            format!("{first}\n| Column 1 | Column 2 |\n| --- | --- |\n|  |  |\n")
        );
        Ok(())
    }

    #[test]
    fn repeated_grid_updates_replace_only_the_inserted_table() -> Result<()> {
        let mut text = "Before\nAfter".to_owned();
        let mut table = Table::at(&text, 1)?;
        table.replace(&mut text);
        table.rows[1][0] = "a".into();
        table.replace(&mut text);
        assert_eq!(
            text,
            "Before\n\n| Column 1 | Column 2 |\n| --- | --- |\n| a |  |\n\nAfter"
        );
        Ok(())
    }
}
