use super::*;
use egui::{
    Align2, FontId,
    text::{LayoutJob, TextFormat},
    vec2,
};
use std::borrow::Cow;
mod markdown;

pub(super) fn kind(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or_default()
    {
        "rs" => "Rust",
        "ts" | "tsx" => "TypeScript",
        "js" | "jsx" | "mjs" => "JavaScript",
        "swift" => "Swift",
        "go" => "Go",
        "py" => "Python",
        "java" => "Java",
        "c" | "h" => "C",
        "cpp" | "hpp" | "cc" => "C++",
        "cs" => "C#",
        "html" => "HTML",
        "css" | "scss" => "CSS",
        ext if ["md", "mdx", "markdown"]
            .iter()
            .any(|e| ext.eq_ignore_ascii_case(e)) =>
        {
            "Markdown"
        }
        "toml" => "TOML",
        "json" => "JSON",
        "yml" | "yaml" => "YAML",
        "sh" | "zsh" => "Shell",
        "sql" => "SQL",
        ext => language_tile(ext).map_or("Plain text", |(_, _, name)| name),
    }
}

// Lightweight lexical colours. This never runs project tools or a compiler.
const KEYWORD: Color32 = Color32::from_rgb(0xcf, 0x8e, 0x6d);
const NUMBER: Color32 = Color32::from_rgb(0x2a, 0xac, 0xb8);
const STRING: Color32 = Color32::from_rgb(0x6a, 0xab, 0x73);
const COMMENT: Color32 = Color32::from_rgb(0x7a, 0x7e, 0x85);
const FUNCTION: Color32 = Color32::from_rgb(0x56, 0xa8, 0xf5);
const TYPE: Color32 = Color32::from_rgb(0x16, 0xba, 0xac);

fn token(input: &str, lang: &str) -> (usize, Color32) {
    let c = input.chars().next().unwrap();
    if input.starts_with("//")
        || (c == '#' && matches!(lang, "Python" | "TOML" | "Shell" | "YAML"))
        || (lang == "SQL" && input.starts_with("--"))
    {
        return (input.find('\n').unwrap_or(input.len()), COMMENT);
    }
    if let Some(body) = input.strip_prefix("/*") {
        return (body.find("*/").map_or(input.len(), |i| i + 4), COMMENT);
    }
    if matches!(c, '"' | '\'' | '\x60') {
        let mut escape = false;
        for (i, ch) in input.char_indices().skip(1) {
            if ch == '\n' {
                break;
            }
            if !escape && ch == c {
                return (i + 1, STRING);
            }
            escape = !escape && ch == '\\';
        }
        return (1, colors().fg);
    }
    if c.is_ascii_digit() {
        return (
            input
                .bytes()
                .take_while(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_'))
                .count(),
            NUMBER,
        );
    }
    if c.is_alphabetic() || c == '_' {
        let n = input
            .find(|ch: char| !(ch.is_alphanumeric() || ch == '_'))
            .unwrap_or(input.len());
        let word = &input[..n];
        let color = match word {
            "use" | "impl" | "pub" | "fn" | "const" | "let" | "var" | "mut" | "if" | "else"
            | "as" | "return" | "true" | "false" | "static" | "class" | "struct" | "enum"
            | "switch" | "case" | "type" | "function" | "func" | "def" | "export" | "import"
            | "while" | "loop" | "for" | "in" | "from" | "match" | "async" | "await"
            | "package" | "public" | "private" | "mod" | "trait" | "self" | "super" | "break"
            | "continue" | "null" | "nil" | "new" | "try" | "catch" | "throws" | "throw"
            | "yield" | "interface" | "where" | "ref" | "move" => KEYWORD,
            "bool" | "number" | "string" | "boolean" | "int" | "void" | "float" | "double"
            | "str" | "char" | "usize" | "i32" | "f32" | "f64" | "u8" | "u32" | "u64" | "i64" => {
                TYPE
            }
            _ if input[n..].starts_with(['(', '!']) => FUNCTION,
            _ if c.is_uppercase() && word.chars().any(|c| c.is_lowercase()) => TYPE,
            _ => colors().fg,
        };
        return (n, color);
    }
    (c.len_utf8(), colors().fg)
}

#[derive(Default)]
struct Syntax;

/// Share the editor's token colours and frame cache with fenced chat snippets.
pub(super) fn syntax(ui: &Ui, text: &str, lang: &str, size: u8) -> LayoutJob {
    ui.memory_mut(|m| {
        m.caches
            .cache::<egui::cache::FrameCache<LayoutJob, Syntax>>()
            .get((text, lang, size, colors().light))
    })
}

impl egui::cache::ComputerMut<(&str, &str, u8, bool), LayoutJob> for Syntax {
    fn compute(&mut self, (text, lang, size, light): (&str, &str, u8, bool)) -> LayoutJob {
        let mut job = LayoutJob::default();
        let fmt = |color| TextFormat {
            font_id: FontId::monospace(size as f32),
            line_height: Some((size as f32 * 1.5).round()),
            color: if light && color != colors().fg {
                mix(color, Color32::BLACK, 0.38)
            } else {
                color
            },
            ..Default::default()
        };
        if text.is_empty() || text.len() > 256 * 1024 || matches!(lang, "Plain text" | "Markdown") {
            job.append(text, 0., fmt(colors().fg));
            return job;
        }
        let mut start = 0;
        let mut i = 0;
        let mut last = colors().fg;
        while i < text.len() {
            let (n, ink) = token(&text[i..], lang);
            if ink != last {
                if start < i {
                    job.append(&text[start..i], 0., fmt(last));
                }
                last = ink;
                start = i;
            }
            i += n;
        }
        job.append(&text[start..], 0., fmt(last));
        job
    }
}

/// TextEdit lays out its whole buffer, including off-screen glyphs. Bound
/// the size of that buffer for generated files and long minified lines.
#[derive(Default)]
pub(super) struct Pages {
    editing: bool,
    edges: Vec<usize>,
    breaks: usize,
    index: usize,
    line: usize,
    column: usize,
}
const PAGE_BYTES: usize = 32 * 1024;
impl Pages {
    fn prepare(&mut self, text: &str) {
        if self.edges.last() == Some(&text.len()) {
            return;
        }
        self.edges.clear();
        self.edges.push(0);
        self.breaks = text.matches('\n').count();
        let mut start = 0;
        while text.len() - start > PAGE_BYTES * 2 {
            let mut end = start + PAGE_BYTES;
            while !text.is_char_boundary(end) {
                end -= 1;
            }
            if let Some(n) = text[start..end].rfind('\n')
                && n >= PAGE_BYTES / 2
            {
                end = start + n + 1;
            }
            self.edges.push(end);
            start = end;
        }
        self.edges.push(text.len());
        self.select(text, self.index.min(self.edges.len() - 2));
    }
    fn select(&mut self, text: &str, index: usize) {
        self.index = index;
        let before = &text[..self.edges[index]];
        self.line = before.matches('\n').count() + 1;
        self.column = before.rsplit('\n').next().unwrap_or("").chars().count();
    }
    fn jump(&mut self, text: &str, cursor: usize) -> usize {
        self.editing = true;
        let byte = text
            .char_indices()
            .nth(cursor)
            .map_or(text.len(), |(i, _)| i);
        let index = self
            .edges
            .partition_point(|&i| i <= byte)
            .saturating_sub(1)
            .min(self.edges.len() - 2);
        self.select(text, index);
        text[self.edges[index]..byte].chars().count()
    }
    fn range(&self) -> std::ops::Range<usize> {
        self.edges[self.index]..self.edges[self.index + 1]
    }
    fn lines(&self, text: &str) -> usize {
        (self.breaks + usize::from(!text.ends_with('\n'))).max(1)
    }
    fn replace(&mut self, text: &mut String, body: &str) {
        let range = self.range();
        let old = range.len();
        self.breaks -= text[range.clone()].matches('\n').count();
        self.breaks += body.matches('\n').count();
        text.replace_range(range, body);
        for offset in &mut self.edges[self.index + 1..] {
            *offset = *offset - old + body.len();
        }
        if body.len() > PAGE_BYTES * 2 {
            let start = self.edges[self.index];
            self.edges.clear();
            self.prepare(text);
            let index = self
                .edges
                .partition_point(|&i| i <= start)
                .saturating_sub(1)
                .min(self.edges.len() - 2);
            self.select(text, index);
        }
    }
    fn controls(&mut self, ui: &mut Ui, text: &str) {
        let count = self.edges.len() - 1;
        if count <= 1 {
            return;
        }
        ui.horizontal_wrapped(|ui| {
            ui.add_space(6.);
            let mut page = self.index + 1;
            if ui.add_enabled(page > 1, Button::new("Previous")).clicked() {
                page -= 1;
            }
            ui.label(label("Page"));
            ui.add(egui::DragValue::new(&mut page).range(1..=count));
            ui.label(label(format!("of {count}")));
            if ui.add_enabled(page < count, Button::new("Next")).clicked() {
                page += 1;
            }
            if page != self.index + 1 {
                self.select(text, page - 1);
            }
        });
    }
}

impl App {
    // Load only the active tracked file. Never invoke Git from a paint
    // callback or wait for a diff before opening an editor.
    fn request_lines(&mut self, ctx: &Context) {
        let i = self.desk.active;
        let ex = self.explorer.get_mut(&i).unwrap();
        let Some(doc) = ex.active.and_then(|n| ex.docs.get(n)) else {
            return;
        };
        if ex.loading || doc.dirty() || ex.git_lines.contains_key(&doc.path) {
            return;
        }
        let Some(repo) = ex.workspace.repo_for(&doc.path) else {
            return;
        };
        let status = doc
            .path
            .strip_prefix(&repo.root)
            .ok()
            .and_then(|path| repo.changes.status(path));
        if status.is_none_or(|s| s == "??") {
            return;
        }
        let root = repo.root.clone();
        let path = doc.path.clone();
        let version = ex.generation;
        ex.git_lines.insert(path.clone(), Default::default());
        self.background(ctx, move || {
            let lines = workspace::line_changes(&root, &path).unwrap_or_default();
            Message::GitLines(i, version, path, lines)
        });
    }

    pub(super) fn editor(&mut self, ui: &mut Ui, keys: bool) {
        self.request_lines(ui.ctx());
        let ex = self.explorer.get_mut(&self.desk.active).unwrap();
        let mut close = false;
        let mut ask = false;
        let mut explore = false;
        let mut lookup = None;
        let supported = ex
            .active
            .and_then(|i| ex.docs.get(i))
            .is_some_and(|doc| crate::intelligence::supported(&doc.path));
        ui.spacing_mut().item_spacing.y = 0.;
        chrome::strip(ui, |ui| {
            ui.spacing_mut().interact_size.y = 32.;
            let room = ui.available_width();
            ScrollArea::horizontal()
                .id_salt("doc tabs")
                .max_width((room - if supported { 182. } else { 120. }).max(72.))
                .auto_shrink([true, true])
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        for (n, d) in ex.docs.iter().enumerate() {
                            let name = format!(
                                "{}{}",
                                chrome::short(&file_name(&d.path), 22),
                                if d.dirty() { " •" } else { "" }
                            );
                            let active = ex.active == Some(n);
                            // Closing acts on the active file, so only its tab has the mark.
                            let id = ui.id().with(("doc tab", &d.path));
                            let (tab, x) = chrome::tab(
                                ui,
                                id,
                                Some(Icon::File),
                                &name,
                                active,
                                250.,
                                active.then_some("Close file"),
                            );
                            if tab.on_hover_text(d.path.display().to_string()).clicked() {
                                ex.active = Some(n);
                                ex.close_dirty = None;
                            }
                            if x.is_some_and(|x| x.clicked()) {
                                close = true;
                            }
                        }
                    });
                });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_space(6.);
                ask = chrome::control(
                    ui,
                    None,
                    "Ask in Chat",
                    colors().muted,
                    false,
                    FontId::proportional(12.),
                )
                .on_hover_text("Insert this file in the draft")
                .clicked();
                if supported {
                    explore = chrome::control(
                        ui,
                        None,
                        "Explore",
                        colors().blue,
                        false,
                        FontId::proportional(12.),
                    )
                    .on_hover_text("Explore the symbol at the cursor")
                    .clicked();
                }
            });
        });
        let Some(i) = ex.active else {
            return;
        };
        let doc = &mut ex.docs[i];
        let saving = ex.saving.contains(&doc.path);
        if ask {
            let session = self.desk.session_mut();
            if let Err(e) = session.draft.mention(&doc.path, &session.folders) {
                self.notice = e.to_string();
            } else {
                self.hide_chat = false;
                chat::focus_end(ui.ctx(), self.desk.active);
                self.save_at = Some(Instant::now());
                ui.ctx().request_repaint();
            }
        }
        if ex.stale.contains(&doc.path) {
            ui.colored_label(
                colors().warn,
                "File changed on disk. Copy unsaved edits before reloading.",
            );
        }
        let mut save = keys && ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::S));
        let path = self
            .desk
            .session()
            .folders
            .iter()
            .filter(|d| doc.path.starts_with(d))
            .find_map(|r| r.parent().and_then(|p| doc.path.strip_prefix(p).ok()))
            .unwrap_or(&doc.path);
        let parts = path.iter().map(|p| p.to_string_lossy()).collect::<Vec<_>>();
        let pages = ex.pages.entry(doc.path.clone()).or_default();
        pages.prepare(doc.text());
        let lang = kind(&doc.path);
        let markdown = lang == "Markdown";
        let jump = ex
            .jump
            .take()
            .map(|loc| pages.jump(doc.text(), loc.offset(doc.text())));
        let mut focus_edit = false;
        let count = pages.lines(doc.text());
        let marks = ex.git_lines.get(&doc.path).filter(|m| {
            (m.added > 0 || m.removed > 0) && !doc.dirty() && !ex.stale.contains(&doc.path)
        });
        // Keep code legible in a narrow split. The first manual choice
        // takes precedence across later resizes in this session.
        let mut wrap = ex.wrap.unwrap_or(ui.available_width() < 440.);
        let status = ex
            .workspace
            .repo_for(&doc.path)
            .and_then(|r| r.changes.status(doc.path.strip_prefix(&r.root).ok()?));
        ui.horizontal(|ui| {
            ui.set_height(25.);
            ui.add_space(8.);
            if markdown {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 2.;
                    ui.spacing_mut().button_padding = vec2(7., 2.);
                    ui.selectable_value(
                        &mut pages.editing,
                        false,
                        RichText::new("Formatted").size(12.),
                    )
                    .on_hover_text("Preview the current text, including unsaved edits");
                    focus_edit = ui
                        .selectable_value(&mut pages.editing, true, RichText::new("Edit").size(12.))
                        .on_hover_text("Edit Markdown source")
                        .changed();
                });
            } else {
                let mut room = ui.available_width() - if doc.dirty() { 155. } else { 117. };
                if marks.is_some() && room > 280. {
                    room -= 80.;
                }
                let mut visible = 0;
                for part in parts.iter().rev() {
                    room -= 18. + part.chars().count() as f32 * 6.;
                    if room < 0. && visible > 0 {
                        break;
                    }
                    visible += 1;
                }
                for (j, part) in parts.iter().rev().take(visible).rev().enumerate() {
                    if j > 0 {
                        let (r, _) = ui.allocate_exact_size(vec2(6., 12.), egui::Sense::hover());
                        Icon::Right.draw(ui.painter(), r.center(), 11., colors().faint);
                    }
                    let last = j + 1 == visible;
                    if last {
                        let (r, _) = ui.allocate_exact_size(vec2(13., 13.), egui::Sense::hover());
                        Icon::File.draw(ui.painter(), r.center(), 14., colors().muted);
                    }
                    ui.label(
                        label(chrome::short(
                            part,
                            if ui.max_rect().width() < 400. { 14 } else { 30 },
                        ))
                        .color(if last {
                            colors().fg
                        } else {
                            colors().muted
                        }),
                    )
                    .on_hover_text(doc.path.display().to_string());
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_space(7.);
                if let Some(status) = status
                    && (!markdown || ui.available_width() > 137.)
                {
                    ui.label(
                        label(if status == "??" { "U" } else { status })
                            .color(if status == "??" {
                                colors().good
                            } else {
                                colors().warn
                            })
                            .monospace(),
                    );
                }
                if ui.available_width() > if markdown { 185. } else { 111. } {
                    let summary = if let Some(m) = marks
                        && ui.available_width() > 200.
                    {
                        format!("+{} −{} · {count} lines", m.added, m.removed)
                    } else {
                        format!("{count} lines")
                    };
                    ui.label(label(summary).size(11.5));
                }
                if saving {
                    ui.label(label("Saving…"));
                } else if doc.dirty()
                    && ui
                        .small_button("Save")
                        .hint("S")
                        .on_hover_text(shortcut("S"))
                        .clicked()
                {
                    save = true;
                }
                if (!markdown || (pages.editing && ui.available_width() > 55.))
                    && ui
                        .toggle_value(&mut wrap, RichText::new("Wrap").size(11.5))
                        .changed()
                {
                    ex.wrap = Some(wrap);
                }
            });
        });
        if saving || save {
            ex.close_dirty = None;
            close = false;
        }
        if close && doc.dirty() {
            ex.close_dirty = Some(i);
            close = false;
        }
        if ex.close_dirty == Some(i) {
            ui.horizontal_wrapped(|ui| {
                ui.colored_label(colors().warn, "Unsaved changes");
                if ui.button("Discard").clicked() {
                    close = true;
                }
                if ui.button("Keep editing").clicked() {
                    ex.close_dirty = None;
                }
            });
        }
        pages.controls(ui, doc.text());
        let id = (self.desk.active, &doc.path, pages.index);
        let mut link = None;
        if markdown && !pages.editing {
            link = markdown::show(ui, id, &doc.text()[pages.range()])
                .map(|target| (doc.path.clone(), target));
        } else {
            let mut body = Cow::Borrowed(&doc.text()[pages.range()]);
            ui.add_space(12.);
            let gutter = (if ui.available_width() < 440. {
                41.
            } else {
                51.
            }) + (count.ilog10() as f32) * 7.;
            let mut layout = |ui: &Ui, buf: &dyn egui::TextBuffer, width: f32| {
                let mut job = syntax(ui, buf.as_str(), lang, self.desk.appearance.code_size);
                if wrap {
                    job.wrap.max_width = width;
                }
                ui.fonts_mut(|f| f.layout_job(job))
            };
            ScrollArea::new([!wrap, true])
                .id_salt(id)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let edge = ui.max_rect().left();
                    let output = Frame::new()
                        .inner_margin(egui::Margin {
                            left: gutter as i8,
                            right: 8,
                            ..Default::default()
                        })
                        .show(ui, |ui| {
                            TextEdit::multiline(&mut body)
                                .id_salt(id)
                                .code_editor()
                                .layouter(&mut layout)
                                .desired_width(f32::INFINITY)
                                .desired_rows(30)
                                .frame(false)
                                .show(ui)
                        });
                    let mut output = output.inner;
                    if focus_edit {
                        output.response.request_focus();
                    }
                    let cursor = output.cursor_range.map_or(0, |r| r.primary.index);
                    if crate::intelligence::supported(&doc.path) {
                        if explore {
                            lookup = Some((
                                crate::intelligence::Mode::Definitions,
                                code::identifier(&body, cursor),
                            ));
                        }
                        if let Some(request) = code::menu(&output, &body) {
                            lookup = Some(request);
                        }
                    }
                    if let Some(offset) = jump {
                        let cursor = egui::text::CCursor::new(offset);
                        output
                            .state
                            .cursor
                            .set_char_range(Some(egui::text::CCursorRange::one(cursor)));
                        output.state.store(ui.ctx(), output.response.id);
                        let target = output
                            .galley
                            .pos_from_cursor(cursor)
                            .translate(output.galley_pos.to_vec2());
                        ui.scroll_to_rect(target, Some(egui::Align::Center));
                        output.response.request_focus();
                    }
                    let mut line = pages.line;
                    let mut first = true;
                    let mut offset = 0;
                    let mut start = 0;
                    let clip = ui.clip_rect();
                    for row in &output.galley.rows {
                        let end = offset + row.glyphs.len();
                        if (offset..=end).contains(&cursor) {
                            let col = if line == pages.line { pages.column } else { 0 };
                            ex.line = (line, cursor.saturating_sub(start) + 1 + col);
                        }
                        let y = output.galley_pos.y + row.rect().center().y;
                        let visible = y >= clip.top() - 10. && y <= clip.bottom() + 10.;
                        if first && visible {
                            ui.painter().text(
                                egui::pos2(edge + gutter - 24., y),
                                Align2::RIGHT_CENTER,
                                line.to_string(),
                                FontId::monospace(11.5),
                                colors().faint,
                            );
                        }
                        if visible && let Some(mark) = marks.and_then(|m| m.at(line)) {
                            let ink = match mark {
                                workspace::Mark::Added => colors().good,
                                workspace::Mark::Modified => colors().warn,
                                workspace::Mark::Removed => colors().red,
                            };
                            let x = edge + gutter - 15.;
                            if mark == workspace::Mark::Removed {
                                if first {
                                    ui.painter().hline(
                                        x - 2.0..=x + 3.,
                                        y - 8.,
                                        Stroke::new(2_f32, ink),
                                    );
                                }
                            } else {
                                ui.painter().vline(
                                    x,
                                    y - 9.0..=y + 9.,
                                    Stroke::new(3_f32, ink.gamma_multiply(0.65)),
                                );
                            }
                        }
                        first = row.ends_with_newline;
                        offset = end + usize::from(first);
                        if first {
                            line += 1;
                            start = offset;
                        }
                        if offset > cursor && y > clip.bottom() + 10. {
                            break;
                        }
                    }
                });
            if let Cow::Owned(text) = body {
                doc.edit(|s| pages.replace(s, &text));
            }
        }
        let snapshot = if save && doc.dirty() && ex.saving.insert(doc.path.clone()) {
            Some(doc.clone())
        } else {
            None
        };
        if close {
            ex.pages.remove(&doc.path);
            ex.git_lines.remove(&doc.path);
            ex.docs.remove(i);
            ex.close_dirty = None;
            ex.active = ex.docs.len().checked_sub(1).map(|last| last.min(i));
        }
        if let Some(mut pending) = snapshot {
            let session = self.desk.active;
            self.background(ui.ctx(), move || {
                let path = pending.path.clone();
                let result = pending
                    .save()
                    .map(|()| pending)
                    .map_err(|e| format!("{e:#}"));
                Message::Saved(session, path, result)
            });
        }
        if let Some((mode, name)) = lookup {
            self.explore_code(mode, name);
        }
        if let Some((source, target)) = link {
            markdown::follow(self, ui.ctx(), &source, &target);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::cache::ComputerMut;
    #[test]
    fn paging_keeps_utf8_boundaries_line_links_and_edits() {
        let mut s = "🌲\n".repeat(90_000);
        let mut pages = Pages::default();
        pages.prepare(&s);
        assert!(pages.edges.len() > 10);
        assert_eq!(pages.lines(&s), 90_000);
        let offset = pages.jump(&s, 150_001);
        assert_eq!(pages.line + offset / 2, 75_001);
        let original = pages.range();
        let mut expected = s.clone();
        expected.replace_range(original.clone(), "⚙\n");
        pages.replace(&mut s, "⚙\n");
        assert_eq!(pages.lines(&s), expected.lines().count());
        assert_eq!(&s[pages.range()], "⚙\n");
        assert_eq!(s, expected);
        let mut long = "語".repeat(100_000);
        pages.prepare(&long);
        let cursor = pages.jump(&long, 72_000);
        assert_eq!(pages.line, 1);
        assert_eq!(pages.column + cursor, 72_000);
        for pair in pages.edges.windows(2) {
            assert!(long[pair[0]..pair[1]].len() <= PAGE_BYTES * 2);
        }
        pages.replace(&mut long, "");
        assert_eq!(pages.lines(&long), 1);
        assert_eq!(pages.edges.last(), Some(&long.len()));
    }
    #[test]
    fn lexical_colours_preserve_all_offsets() {
        for text in [
            "",
            "fn foo(b: bool) { /*…*/ println!(\"hello \\\\\"world\"); }\n",
            "export const 法 = '🌘';\n// 2.4\n\t",
            "/* unterminated",
            "let x: &'a str",
        ] {
            let job = Syntax.compute((text, "Rust", 12, false));
            assert_eq!(job.text, text);
            assert_eq!(
                job.sections
                    .iter()
                    .map(|s| &text[s.byte_range.clone()])
                    .collect::<String>(),
                text
            );
        }
    }
}
