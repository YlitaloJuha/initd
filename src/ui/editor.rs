use super::*;
use egui::{
    Align2, FontId,
    text::{LayoutJob, TextFormat},
    text_selection::text_cursor_state::byte_index_from_char_index as byte,
    vec2,
};
use std::borrow::Cow;
mod find;
pub(super) mod markdown;
mod trail;
pub(super) use find::{Find, select};
pub(super) use markdown::Images;
pub(super) use trail::Trail;

#[derive(Default, Clone, Copy, PartialEq, Eq)]
enum View {
    #[default]
    Preview,
    Write,
    Source,
}

fn file_action(ui: &mut Ui, icon: Icon, name: &str, hint: &str, compact: bool, width: f32) -> bool {
    let (r, resp) = ui.allocate_exact_size(
        vec2(if compact { 28. } else { width }, 26.),
        egui::Sense::click(),
    );
    let c = colors();
    let hot = resp.hovered() || resp.has_focus();
    choice_background(ui, r, &resp, false, c.bubble);
    icon.draw(
        ui.painter(),
        r.left_center() + vec2(14., 0.),
        16.,
        if hot { c.fg } else { c.muted },
    );
    if !compact {
        chrome::line(
            ui.painter(),
            r.with_min_x(r.left() + 27.).with_max_x(r.right() - 5.),
            name,
            FontId::proportional(12.5),
            c.fg,
        );
    }
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, resp.enabled(), name));
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
        .tip(format!("{name} · {hint}"))
        .clicked()
}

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
        ext if ext.eq_ignore_ascii_case("htm") || ext.eq_ignore_ascii_case("html") => "HTML",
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
    let hash = matches!(lang, "Python" | "TOML" | "Shell" | "YAML");
    if input.starts_with(if hash { "#" } else { "//" })
        || (lang == "SQL" && input.starts_with("--"))
    {
        return (input.find('\n').unwrap_or(input.len()), COMMENT);
    }
    if !hash && let Some(body) = input.strip_prefix("/*") {
        return (body.find("*/").map_or(input.len(), |i| i + 4), COMMENT);
    }
    // In Rust a quote starts a lifetime unless it closes after one character.
    if c == '\''
        && lang == "Rust"
        && !input.starts_with(r"'\")
        && input.chars().nth(2) != Some('\'')
    {
        return (1, colors().fg);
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
        if text.is_empty() || text.len() > 256 * 1024 || lang == "Plain text" {
            job.append(text, 0., fmt(colors().fg));
            return job;
        }
        if lang == "Markdown" {
            // Keep the source byte-for-byte, including heading markers. The
            // parser distinguishes actual headings from fenced examples.
            let mut start = 0;
            for (event, range) in pulldown_cmark::Parser::new(text).into_offset_iter() {
                if matches!(
                    event,
                    pulldown_cmark::Event::Start(pulldown_cmark::Tag::Heading { .. })
                ) {
                    if start < range.start {
                        job.append(&text[start..range.start], 0., fmt(colors().fg));
                    }
                    job.append(&text[range.clone()], 0., fmt(FUNCTION));
                    start = range.end;
                }
            }
            if start < text.len() {
                job.append(&text[start..], 0., fmt(colors().fg));
            }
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

/// A pane that draws only inside `rect`.
fn pane(ui: &mut Ui, rect: egui::Rect) -> Ui {
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect));
    child.set_clip_rect(rect.intersect(ui.clip_rect()));
    child
}

/// TextEdit lays out its whole buffer, including off-screen glyphs. Bound
/// the size of that buffer for generated files and long minified lines.
#[derive(Default)]
pub(super) struct Pages {
    view: View,
    outline: Option<bool>,
    split: bool,
    sync: markdown::ScrollSync,
    text_paste: bool,
    paste: Option<markdown::Paste>,
    table: Option<markdown::Table>,
    return_to_text: bool,
    /// What to select in the next frame, in characters on the page.
    inline_caret: Option<std::ops::Range<usize>>,
    /// Lines in view.
    shown: std::ops::Range<usize>,
    revision: uuid::Uuid,
    edges: Vec<usize>,
    breaks: usize,
    index: usize,
    line: usize,
    column: usize,
}
const PAGE_BYTES: usize = 32 * 1024;
impl Pages {
    fn edit_id(&self, session: usize, path: &Path) -> egui::Id {
        egui::Id::new(("file editor", session, path, self.revision, self.index))
    }

    fn prepare(&mut self, text: &str) {
        if self.edges.last() == Some(&text.len()) {
            return;
        }
        // Old undo snapshots belong to the previous page boundaries.
        self.revision = uuid::Uuid::new_v4();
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
        self.sync = Default::default();
        let before = &text[..self.edges[index]];
        self.line = before.matches('\n').count() + 1;
        self.column = before.rsplit('\n').next().unwrap_or("").chars().count();
    }
    fn jump(&mut self, text: &str, cursor: usize) -> usize {
        self.view = View::Source;
        self.table = None;
        self.select_byte(text, byte(text, cursor))
    }
    fn select_byte(&mut self, text: &str, byte: usize) -> usize {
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
            self.table = None;
            let start = self.edges[self.index];
            self.edges.clear();
            self.prepare(text);
            self.select_byte(text, start);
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

const QUOTE_BYTES: usize = 16 * 1024;

/// What a prompt calls a file, so that a click on it always opens this one. The first folder needs
/// no more. Elsewhere, and for names such as [id].ts, only the full path does.
pub(super) fn linked_name(path: &Path, roots: &[PathBuf]) -> Result<String> {
    let mut name = model::name_in(path, roots)?;
    let base = roots.first().map(PathBuf::as_path);
    let link = crate::locations::find(&format!("`{name}#L1`"), base).pop();
    if link.is_none_or(|l| l.path != path) {
        name = path.display().to_string();
    }
    Ok(name)
}

/// A link to the selected lines and their text, for the draft. The range is in
/// characters on the page.
fn quote(
    doc: &Document,
    pages: &Pages,
    range: &std::ops::Range<usize>,
    roots: &[PathBuf],
) -> Result<String> {
    let name = linked_name(&doc.path, roots)?;
    let start = pages.range().start;
    let page = &doc.text()[pages.range()];
    let [from, to] = [range.start, range.end].map(|n| byte(page, n));
    // The line after a last line break only holds the caret.
    let text = page[from..to].strip_suffix('\n').unwrap_or(&page[from..to]);
    let first = doc.text()[..start + from].matches('\n').count() + 1;
    let last = first + text.matches('\n').count();
    let mut quote = format!("`{name}#L{first}");
    if last > first {
        quote.push_str(&format!("-L{last}"));
    }
    quote.push('`');
    if doc.dirty() {
        quote.push_str(" (unsaved edits, the saved file differs)");
    }
    if text.len() <= QUOTE_BYTES {
        let fence = "`".repeat(crate::markitdown::fence_length(text));
        let lang = doc.path.extension().unwrap_or_default().to_string_lossy();
        quote.push_str(&format!("\n{fence}{lang}\n{text}\n{fence}"));
    }
    quote.push('\n');
    Ok(quote)
}

impl App {
    pub(super) fn writing_markdown(&self, ctx: &Context) -> bool {
        let session = self.desk.active;
        let Some(ex) = self.explorer.get(&session) else {
            return false;
        };
        let Some(doc) = ex.active.and_then(|i| ex.docs.get(i)) else {
            return false;
        };
        !self.hide_editor
            && ex.pages.get(&doc.path).is_some_and(|pages| {
                pages.view == View::Write
                    && ctx.memory(|m| m.has_focus(pages.edit_id(session, &doc.path)))
            })
    }

    pub(super) fn find_in_file(&mut self) {
        let ex = self.explorer.get_mut(&self.desk.active).unwrap();
        ex.find.get_or_insert_default().focus = true;
    }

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
        if repo.status(&doc.path).is_none_or(|s| s == "??") {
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

    pub(super) fn editor(&mut self, ui: &mut Ui, keys: bool, mut close: bool) {
        self.request_lines(ui.ctx());
        let free = self.free(ui.ctx());
        #[cfg(any(windows, target_os = "macos"))]
        let side = self.dock.open;
        #[cfg(not(any(windows, target_os = "macos")))]
        let side = false;
        let ex = self.explorer.get_mut(&self.desk.active).unwrap();
        let mut ask = false;
        let html = cfg!(any(windows, target_os = "macos"))
            && ex
                .active
                .and_then(|i| ex.docs.get(i))
                .is_some_and(|doc| kind(&doc.path) == "HTML");
        #[cfg(any(windows, target_os = "macos"))]
        let mut preview = false;
        let mut explore = false;
        let mut lookup = None;
        let mut review = None;
        let supported = ex
            .active
            .and_then(|i| ex.docs.get(i))
            .is_some_and(|doc| crate::intelligence::supported(&doc.path));
        ui.spacing_mut().item_spacing.y = 0.;
        chrome::strip(ui, |ui| {
            let room = ui.available_width();
            let compact = room
                < if html {
                    600.
                } else if supported {
                    570.
                } else {
                    420.
                };
            let actions = if compact { 28. } else { 106. }
                + if html {
                    if compact { 32. } else { 162. }
                } else if !supported {
                    0.
                } else if compact {
                    32.
                } else {
                    88.
                };
            let available = (room - actions - 16.).max(60.);
            let active = ex.active.unwrap_or_default();
            let total = ex.docs.len();
            // Always fit the selected tab, including its close target. Keep a
            // contiguous range of neighbours and offer every file in the menu.
            let caption = |d: &Document| {
                let name = file_name(&d.path);
                if d.dirty() {
                    format!("• {name}")
                } else {
                    name
                }
            };
            let preferred = ex.docs.get(active).map_or(0., |doc| {
                let text = ui.painter().layout_no_wrap(
                    caption(doc),
                    FontId::proportional(13.),
                    colors().fg,
                );
                (text.size().x + 61.).min(250.)
            });
            let overflow =
                preferred + 106. * total.saturating_sub(1) as f32 > available && total > 1;
            let budget = available - if overflow { 30. } else { 0. };
            let count = total.min(1 + ((budget - preferred) / 106.).max(0.) as usize);
            let first = active.saturating_sub(count / 2).min(total - count);
            let selected_width = preferred.min(budget);
            let other_width = (budget - selected_width) / count.saturating_sub(1).max(1) as f32;
            let mut select = None;
            ui.add_space(4.);
            for (n, d) in ex.docs.iter().enumerate().skip(first).take(count) {
                let name = caption(d);
                let selected = active == n;
                let id = ui.id().with(("doc tab", &d.path));
                let (tab, x) = chrome::tab(
                    ui,
                    id,
                    Some(Icon::File),
                    &name,
                    selected,
                    if selected {
                        selected_width
                    } else {
                        other_width
                    },
                    selected.then_some("Close file"),
                );
                if tab.tip(d.path.display().to_string()).clicked() {
                    select = Some(n);
                }
                // An open side panel keeps the key for its own tab.
                close |= x.is_some_and(|x| if side { x } else { x.hint("W") }.clicked());
            }
            if overflow {
                let more = Icon::Down.button(ui, 28., false, "All open files");
                egui::Popup::menu(&more)
                    .frame(chrome::menu_frame(ui.ctx()))
                    .show(|ui| {
                        ui.set_width(280.);
                        ui.spacing_mut().item_spacing.y = 0.;
                        ScrollArea::vertical().max_height(340.).show(ui, |ui| {
                            for (n, d) in ex.docs.iter().enumerate() {
                                let name = caption(d);
                                if chrome::menu_row(ui, Icon::File, &name, None, n == active)
                                    .on_hover_text(d.path.display().to_string())
                                    .clicked()
                                {
                                    select = Some(n);
                                    ui.close();
                                }
                            }
                        });
                    });
            }
            if let Some(n) = select {
                ex.leave(ui.ctx(), self.desk.active, n, None);
                ex.active = Some(n);
                remember_file(&mut ex.recent_files, &ex.docs[n].path);
                ex.close_dirty = None;
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_space(6.);
                ask = file_action(
                    ui,
                    Icon::Chat,
                    "Ask in Chat",
                    "Insert the selected lines or this file in the draft",
                    compact,
                    106.,
                );
                #[cfg(any(windows, target_os = "macos"))]
                if html {
                    ui.add_space(4.);
                    preview = file_action(ui, Icon::Globe, "Show as web page",
                        "Preview current text in Browser with scripts and external resources disabled",
                        compact, 158.);
                }
                if supported {
                    ui.add_space(4.);
                    explore = file_action(
                        ui,
                        Icon::CodeIndex,
                        "Explore",
                        "Explore the symbol at the cursor",
                        compact,
                        84.,
                    );
                }
            });
        });
        let Some(i) = ex.active else {
            return;
        };
        let doc = &mut ex.docs[i];
        let saving = ex.saving.contains(&doc.path);
        #[cfg(any(windows, target_os = "macos"))]
        if preview {
            if let Err(e) = self.dock.preview_html(doc.text()) {
                self.notice = format!("Could not preview HTML · {e}");
            }
            ui.ctx().request_repaint();
        }
        if ex.stale.contains(&doc.path) {
            ui.colored_label(
                colors().warn,
                "File changed on disk. Copy unsaved edits before reloading.",
            );
        }
        let mut save = keys && ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::S));
        let path = rank::listed(&self.desk.session().folders, &doc.path);
        let parts = path.iter().map(|p| p.to_string_lossy()).collect::<Vec<_>>();
        let pages = ex.pages.entry(doc.path.clone()).or_default();
        pages.prepare(doc.text());
        let lang = kind(&doc.path);
        let markdown = lang == "Markdown";
        let mut jump = ex.jump.take().map(|loc| {
            let at = pages.jump(doc.text(), loc.offset(doc.text()));
            at..at
        });
        if jump.is_none() {
            jump = pages.inline_caret.take();
        } else {
            pages.inline_caret = None;
        }
        let mut focus_edit = false;
        let mut paste_image = false;
        let wide = ui.available_width() >= 410.;
        let room_for_outline = ui.available_width() >= 640.;
        // The default follows the view and available space. An explicit
        // toggle lasts for this document. Don't parse all pages of a large
        // file unless the user asks for an outline.
        let outline_open = |pages: &Pages, ui: &Ui| {
            pages.outline.unwrap_or_else(|| {
                room_for_outline
                    && pages.view != View::Source
                    && !pages.split
                    && pages.edges.len() == 2
                    && markdown::has_outline(ui, doc.text())
            })
        };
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
            .and_then(|r| r.status(&doc.path));
        // Save and Saving… must fit even when the editor is squeezed between
        // other panes. Keep the same mode selector width before the first edit.
        let stacked = markdown && ui.available_width() < 320.;
        let outline_toggle = |ui: &mut Ui, pages: &mut Pages| {
            let mut visible = outline_open(pages, ui);
            if theme::toggle(ui, &mut visible, RichText::new("Outline").size(12.))
                .tip("Show document headings beside the page")
                .changed()
            {
                pages.outline = Some(visible);
                pages.table = None;
            }
        };
        ui.horizontal_wrapped(|ui| {
            ui.set_min_height(32.);
            ui.spacing_mut().item_spacing.x = 5.;
            ui.add_space(4.);
            if markdown {
                ui.horizontal(|ui| {
                    let compact = ui.available_width() < 440.;
                    ui.spacing_mut().item_spacing.x = if compact { 2. } else { 5. };
                    ui.spacing_mut().button_padding = vec2(if compact { 4. } else { 10. }, 4.);
                    if stacked {
                        ui.set_max_width((ui.available_width() - 68.).max(1.));
                    }
                    if chrome::segments_with_hints(
                        ui,
                        &mut pages.view,
                        &[
                            (
                                View::Preview,
                                "Preview",
                                "Click text to edit it directly or follow a link".into(),
                            ),
                            (View::Write, "Write", "Edit formatted Markdown".into()),
                            (View::Source, "Source", "Edit Markdown source".into()),
                        ],
                    ) {
                        pages.table = None;
                        focus_edit = pages.view != View::Preview;
                        if pages.view == View::Preview {
                            pages.split = false;
                        }
                    }
                    if !compact {
                        ui.separator();
                    }
                    if !stacked {
                        outline_toggle(ui, pages);
                    }
                    if wide
                        && theme::toggle(ui, &mut pages.split, RichText::new("Split").size(12.))
                            .tip("Show a synchronized preview beside the editor")
                            .changed()
                    {
                        if pages.view == View::Preview {
                            pages.view = View::Source;
                        }
                        pages.table = None;
                        pages.sync = Default::default();
                        focus_edit = true;
                    }
                    if wide && pages.view != View::Preview && pages.table.is_none() {
                        paste_image = Icon::Media
                            .button(ui, 24., false, "Paste image beside this file")
                            .clicked();
                    }
                });
            } else {
                // Leave room for actions before laying out path components. A
                // single wide filename may itself be longer than the pane.
                let reserve = if saving || doc.dirty() { 200. } else { 146. };
                let limit = (ui.available_width() - reserve).max(46.);
                let mut width = 0.;
                let mut visible = 0;
                for part in parts.iter().rev() {
                    let text = ui.painter().layout_no_wrap(
                        part.to_string(),
                        FontId::proportional(12.),
                        colors().fg,
                    );
                    let next = width + text.size().x + if visible == 0 { 18. } else { 16. };
                    if next > limit && visible > 0 {
                        break;
                    }
                    width = next;
                    visible += 1;
                }
                let (mut slot, response) =
                    ui.allocate_exact_size(vec2(width.min(limit), 24.), egui::Sense::hover());
                response.on_hover_text(doc.path.display().to_string());
                for (j, part) in parts.iter().rev().take(visible).rev().enumerate() {
                    if j > 0 {
                        Icon::Right.draw(
                            ui.painter(),
                            slot.left_center() + vec2(8., 0.),
                            11.,
                            colors().faint,
                        );
                        slot.min.x += 16.;
                    }
                    let last = j + 1 == visible;
                    if last {
                        Icon::File.draw(
                            ui.painter(),
                            slot.left_center() + vec2(7., 0.),
                            14.,
                            colors().muted,
                        );
                        slot.min.x += 18.;
                    }
                    let ink = if last { colors().fg } else { colors().muted };
                    chrome::line(ui.painter(), slot, part, FontId::proportional(12.), ink);
                    if !last {
                        slot.min.x += ui
                            .painter()
                            .layout_no_wrap(part.to_string(), FontId::proportional(12.), ink)
                            .size()
                            .x;
                    }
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
                let reserved = if saving || doc.dirty() { 124. } else { 60. };
                let fits = |ui: &Ui, text: &str, padding: f32| {
                    let font = FontId::proportional(11.5);
                    let text = ui
                        .painter()
                        .layout_no_wrap(text.into(), font, colors().muted);
                    ui.available_width() > reserved + text.size().x + padding
                };
                let lines = format!("{count} lines");
                if fits(ui, &lines, 0.) {
                    ui.label(label(lines).size(11.5));
                }
                let changed = marks.map(|m| format!("+{} −{}", m.added, m.removed));
                if let Some(text) = changed.filter(|text| fits(ui, text, 26.)) {
                    let name = format!("Review changes · {text}");
                    let button = Button::new(label(text).size(11.5)).frame_when_inactive(false);
                    if art::named(ui.add(button), &name).clicked() {
                        review = Some(doc.path.clone());
                    }
                }
                if saving {
                    ui.label(label("Saving…"));
                    dots::show(ui, Sign::Work);
                } else if doc.dirty()
                    && ui
                        .add(primary("Save"))
                        .hint("S")
                        .tip(shortcut("S"))
                        .clicked()
                {
                    save = true;
                }
                if (!markdown
                    || (!stacked && pages.view == View::Source && ui.available_width() > 55.))
                    && theme::toggle(ui, &mut wrap, RichText::new("Wrap").size(11.5)).changed()
                {
                    ex.wrap = Some(wrap);
                }
            });
        });
        if markdown {
            ui.painter().hline(
                ui.available_rect_before_wrap().x_range(),
                ui.cursor().top(),
                Stroke::new(1_f32, colors().edge),
            );
        }
        let show_paste = pages.view != View::Preview && pages.table.is_none();
        if markdown && !wide && (stacked || show_paste) {
            ui.horizontal_wrapped(|ui| {
                ui.add_space(6.);
                if stacked {
                    ui.spacing_mut().button_padding.x = 5.;
                    outline_toggle(ui, pages);
                }
                if show_paste {
                    paste_image = ui.button("Paste image").clicked();
                }
                if stacked
                    && pages.view == View::Source
                    && theme::toggle(ui, &mut wrap, RichText::new("Wrap").size(11.5)).changed()
                {
                    ex.wrap = Some(wrap);
                }
                if pages.split && show_paste {
                    ui.label(label("Widen for split preview"));
                }
            });
        }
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
                if ui.add(danger("Discard")).clicked() {
                    close = true;
                }
                if ui.button("Keep editing").clicked() {
                    ex.close_dirty = None;
                }
            });
        }
        let mut reveal = false;
        if let Some(find) = &mut ex.find {
            let closed;
            (closed, reveal) = find.show(ui, self.desk.active, doc, pages, &mut ex.trail);
            if closed {
                ex.find = None;
                focus_edit = true;
            }
        }
        let mut preview_jump = None;
        let (mut document, selected) =
            if markdown && pages.table.is_none() && outline_open(pages, ui) {
                markdown::outline(ui, (self.desk.active, &doc.path), doc.text())
            } else {
                (None, None)
            };
        if let Some(byte) = selected {
            let offset = pages.select_byte(doc.text(), byte);
            if pages.view == View::Preview {
                preview_jump = Some(byte - pages.range().start);
            } else {
                jump = Some(offset..offset);
            }
        }
        let ui = document.as_mut().unwrap_or(ui);
        if pages.table.is_none() {
            pages.controls(ui, doc.text());
        }
        let edit_id = pages.edit_id(self.desk.active, &doc.path);
        // Only what is highlighted, and that takes the focus.
        let selected = Some(find::selected(ui.ctx(), edit_id))
            .filter(|r| !r.is_empty() && ui.memory(|m| m.has_focus(edit_id)));
        let mut add = ask && selected.is_some();
        if ask && !add {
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
        let roots = &self.desk.session().folders;
        let split = markdown && wide && pages.split && pages.view != View::Preview;
        if markdown && (split || pages.view == View::Preview) {
            self.markdown_images
                .scope(&doc.path, roots, edit_id, ui.ctx());
        }
        if markdown
            && keys
            && pages.table.is_none()
            && pages.view != View::Preview
            && ui.memory(|m| m.has_focus(edit_id))
        {
            // egui-winit consumes the paste press and only emits Paste for text.
            ui.input(|input| {
                pages.text_paste |= input
                    .events
                    .iter()
                    .any(|e| matches!(e, egui::Event::Paste(_)));
                if input.key_released(Key::V) {
                    paste_image |= input.modifiers.command && !pages.text_paste;
                    pages.text_paste = false;
                }
            });
        } else {
            pages.text_paste = false;
        }
        if paste_image && pages.paste.is_none() {
            pages.paste = Some(markdown::Paste::start(
                ui.ctx(),
                edit_id,
                &doc.text()[pages.range()],
                &doc.path,
                roots,
                media::paste,
            ));
        }
        if let Some(mut pending) = pages.paste.take() {
            save |= pending.save;
            if pages.table.is_some() {
                self.notice = "Image paste canceled while editing a table.".into();
            } else {
                match pending.poll(
                    ui.ctx(),
                    edit_id,
                    &doc.text()[pages.range()],
                    &doc.path,
                    roots,
                ) {
                    Ok(Some(updated)) => {
                        doc.edit(|s| pages.replace(s, &updated));
                        focus_edit = pages.view != View::Preview;
                    }
                    Ok(None) => {
                        pending.save = std::mem::take(&mut save);
                        pages.paste = Some(pending);
                    }
                    Err(e) => self.notice = format!("Paste image: {e:#}"),
                }
            }
        }
        let id = (self.desk.active, &doc.path, pages.index);
        let mut link = None;
        let mut open_table = None;
        let range = pages.range();
        if let Some(table) = &mut pages.table {
            let mut body = Cow::Borrowed(&doc.text()[range]);
            let done = table.show(ui, edit_id, &mut body);
            if let Cow::Owned(text) = body {
                doc.edit(|s| pages.replace(s, &text));
            }
            if done {
                pages.table = None;
                pages.return_to_text = true;
                ui.ctx().request_repaint();
            }
        } else if markdown && pages.view == View::Preview {
            let preview = markdown::show(
                ui,
                id,
                &doc.text()[pages.range()],
                preview_jump,
                &mut self.markdown_images,
                false,
            );
            link = preview.link.map(|target| (doc.path.clone(), target));
            open_table = preview.table;
            if let Some(byte) = preview.edit_at {
                let source = &doc.text()[pages.range()];
                let mut byte = byte.min(source.len());
                while !source.is_char_boundary(byte) {
                    byte -= 1;
                }
                let caret = source[..byte].chars().count();
                pages.inline_caret = Some(caret..caret);
                pages.view = View::Write;
                ui.ctx()
                    .request_discard("edit formatted text at clicked position");
            }
        } else {
            let mut body = Cow::Borrowed(&doc.text()[pages.range()]);
            let found = ex.find.as_ref().map_or_else(Default::default, |find| {
                find.marks(ui.ctx(), edit_id, doc, pages.range())
            });
            // Both editable views use source character offsets and the same undo history.
            focus_edit |= std::mem::take(&mut pages.return_to_text);
            let write = markdown && pages.view == View::Write;
            let (active, formatted) = if write {
                wrap = true;
                markdown::toolbar(ui, edit_id, &mut body, keys, &mut open_table)
            } else {
                (None, false)
            };
            if split {
                let (_, header) = ui.allocate_space(vec2(ui.available_width(), 25.));
                let font = FontId::new(12., bold());
                ui.painter().text(
                    header.left_center() + vec2(12., 0.),
                    Align2::LEFT_CENTER,
                    if write { "Write" } else { "Source" },
                    font.clone(),
                    colors().muted,
                );
                ui.painter().text(
                    header.center() + vec2(14., 0.),
                    Align2::LEFT_CENTER,
                    "Live preview",
                    font,
                    colors().fg,
                );
                ui.painter().text(
                    header.right_center() - vec2(10., 0.),
                    Align2::RIGHT_CENTER,
                    "Linked",
                    FontId::proportional(12.),
                    colors().accent,
                );
                ui.painter().hline(
                    header.x_range(),
                    header.bottom(),
                    Stroke::new(1_f32, colors().edge),
                );
                ui.add_space(4.);
            } else {
                ui.add_space(12.);
            }
            // Unfold the Markdown around a selection, or else around the match.
            let active = active.filter(|r| !r.is_empty()).or(found.current());
            let mut anchors = Vec::new();
            let mut preview_ui = None;
            let mut left;
            let ui = if split {
                let (_, r) = ui.allocate_space(ui.available_size());
                let x = r.center().x;
                ui.painter()
                    .vline(x, r.y_range(), Stroke::new(1_f32, colors().edge));
                let a = r.with_max_x(x - 4.);
                left = pane(ui, a);
                preview_ui = Some(pane(ui, r.with_min_x(x + 4.)));
                if !write {
                    wrap = ex.wrap.unwrap_or(a.width() < 440.);
                }
                &mut left
            } else {
                &mut *ui
            };
            let gutter = if write {
                markdown::margin(ui.available_width()) as f32
            } else {
                (if ui.available_width() < 440. {
                    41.
                } else {
                    51.
                }) + (count.ilog10() as f32) * 7.
            };
            let mut layout = |ui: &Ui, buf: &dyn egui::TextBuffer, width: f32| {
                let mut job = if write {
                    markdown::layout(ui, buf.as_str(), active)
                } else {
                    syntax(ui, buf.as_str(), lang, self.desk.appearance.code_size)
                };
                if wrap {
                    job.wrap.max_width = width;
                }
                ui.fonts_mut(|f| f.layout_job(job))
            };
            let scroll = ScrollArea::new([!wrap, true])
                .animated(!split)
                .id_salt((id, write))
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let edge = ui.max_rect().left();
                    let under = ui.painter().add(egui::Shape::Noop);
                    let output = Frame::new()
                        .inner_margin(egui::Margin {
                            left: gutter as i8,
                            right: if write { gutter as i8 } else { 8 },
                            ..Default::default()
                        })
                        .show(ui, |ui| {
                            let editor = caret::multiline(ui, edit_id, &mut body);
                            let editor = if write {
                                editor
                                    .font(FontId::proportional(14.5))
                                    .hint_text("Start writing…")
                            } else {
                                editor.code_editor()
                            };
                            editor
                                .layouter(&mut layout)
                                .desired_width(f32::INFINITY)
                                .desired_rows(30)
                                .frame(false)
                                .show(ui)
                        });
                    let output = output.inner;
                    if split {
                        let starts =
                            std::iter::once(0).chain(body.match_indices('\n').map(|(i, _)| i + 1));
                        let mut first = true;
                        let ys = output.galley.rows.iter().filter_map(|row| {
                            let line_start = first;
                            first = row.ends_with_newline;
                            line_start.then(|| {
                                output.galley_pos.y + row.rect().top() - ui.max_rect().top()
                            })
                        });
                        anchors.extend(starts.zip(ys));
                    }
                    found.paint(ui, under, &output, reveal);
                    if free
                        && ex.find.is_some()
                        && output.response.lost_focus()
                        && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape))
                    {
                        ex.find = None;
                        output.response.request_focus();
                    }
                    if focus_edit || formatted {
                        output.response.request_focus();
                        if let Some(range) = output.state.cursor.char_range() {
                            let caret = output
                                .galley
                                .pos_from_cursor(range.primary)
                                .translate(output.galley_pos.to_vec2());
                            ui.scroll_to_rect(caret, None);
                        }
                    }
                    // Clicking a control outside the text drops the live range.
                    let cursor = output
                        .state
                        .cursor
                        .range(&output.galley)
                        .map_or(0, |r| r.primary.index);
                    if supported && explore {
                        lookup = Some((
                            crate::intelligence::Mode::Definitions,
                            code::identifier(&body, cursor),
                        ));
                    }
                    // Every press moves the caret, but the right button only
                    // opens the menu for what is selected.
                    if let Some(range) = &selected
                        && ui.input(|i| i.pointer.secondary_down())
                        && find::selected(ui.ctx(), edit_id) != *range
                    {
                        find::select(ui.ctx(), edit_id, range.clone());
                        ui.ctx().request_discard("keep the selection");
                    }
                    match code::menu(&output, &body, selected.is_some(), supported) {
                        Some(code::Pick::Add) => add = true,
                        Some(code::Pick::Look(mode, name)) => lookup = Some((mode, name)),
                        None => {}
                    }
                    let cursor = if let Some(range) = &jump {
                        find::select(ui.ctx(), edit_id, range.clone());
                        pages.shown = 0..0;
                        let target = output
                            .galley
                            .pos_from_cursor(egui::text::CCursor::new(range.start))
                            .translate(output.galley_pos.to_vec2());
                        ui.scroll_to_rect(target, Some(egui::Align::Center));
                        output.response.request_focus();
                        range.start
                    } else {
                        cursor
                    };
                    let mut line = pages.line;
                    let mut first = true;
                    let mut offset = 0;
                    let mut start = 0;
                    let clip = ui.clip_rect();
                    let mut shown = 0..0;
                    for row in &output.galley.rows {
                        let end = offset + row.glyphs.len();
                        if (offset..=end).contains(&cursor) {
                            let col = if line == pages.line { pages.column } else { 0 };
                            ex.line = (line, cursor.saturating_sub(start) + 1 + col);
                        }
                        let y = output.galley_pos.y + row.rect().center().y;
                        let visible = y >= clip.top() - 10. && y <= clip.bottom() + 10.;
                        if visible {
                            shown = if shown.is_empty() { line } else { shown.start }..line + 1;
                        }
                        if !write && first && visible {
                            ui.painter().text(
                                egui::pos2(edge + gutter - 24., y),
                                Align2::RIGHT_CENTER,
                                line.to_string(),
                                FontId::monospace(11.5),
                                colors().faint,
                            );
                        }
                        if !write
                            && visible
                            && let Some(mark) = marks.and_then(|m| m.at(line))
                        {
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
                    // Nobody reads what goes by on the way to a new caret.
                    let still = output.state.cursor.char_range().is_none()
                        || shown.contains(&ex.line.0)
                        || !pages.shown.is_empty();
                    if jump.is_none() && still {
                        pages.shown = shown;
                    }
                });
            if let Some(mut right) = preview_ui {
                let preview =
                    markdown::show(&mut right, id, &body, None, &mut self.markdown_images, true);
                link = preview.link.map(|target| (doc.path.clone(), target));
                if preview.table.is_some() {
                    open_table = preview.table;
                }
                pages
                    .sync
                    .update(ui.ctx(), markdown::Pane { scroll, anchors }, preview.pane);
            }
            if let Cow::Owned(text) = body {
                let (revision, start) = (pages.revision, pages.range().start);
                doc.edit(|s| pages.replace(s, &text));
                if pages.revision != revision {
                    // New page boundaries come with a new text field. Move the
                    // caret there, or the next keystrokes go nowhere.
                    let caret = TextEdit::load_state(ui.ctx(), edit_id)
                        .and_then(|state| state.cursor.char_range())
                        .map_or(0, |r| r.primary.index);
                    let caret = pages.select_byte(doc.text(), start + byte(&text, caret));
                    let mut state = egui::text_edit::TextEditState::default();
                    state
                        .cursor
                        .set_char_range(Some(egui::text::CCursorRange::one(
                            egui::text::CCursor::new(caret),
                        )));
                    let id = pages.edit_id(self.desk.active, &doc.path);
                    state.store(ui.ctx(), id);
                    ui.memory_mut(|m| m.request_focus(id));
                    pages.return_to_text = true;
                }
            }
        }
        if let Some(result) = open_table {
            match result {
                Ok(table) => {
                    pages.view = View::Write;
                    pages.table = Some(table);
                    ui.ctx().request_repaint();
                }
                Err(error) => self.notice = error.to_string(),
            }
        }
        let quoted = selected
            .filter(|_| add)
            .map(|range| quote(doc, pages, &range, &self.desk.session().folders));
        let leaving = |dir: &PathBuf| doc.path.starts_with(dir);
        let leaving = self.keeping.as_ref().is_some_and(leaving);
        if save && leaving {
            self.notice = "Wait until the files of this chat have moved. Your text stays.".into();
        }
        let snapshot = if save && !leaving && doc.dirty() && ex.saving.insert(doc.path.clone()) {
            Some(doc.clone())
        } else {
            None
        };
        if close {
            ex.pages.remove(&doc.path);
            ex.git_lines.remove(&doc.path);
            let path = ex.docs.remove(i).path;
            ex.find = None;
            ex.close_dirty = None;
            ex.active = ex.docs.len().checked_sub(1).map(|last| last.min(i));
            self.remember_closed(self.desk.active, Some(path));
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
        match quoted {
            Some(Ok(text)) => self.add_to_draft(ui.ctx(), &text),
            Some(Err(e)) => self.notice = e.to_string(),
            None => {}
        }
        if let Some((mode, name)) = lookup {
            self.explore_code(mode, name);
        }
        if let Some(path) = review {
            self.review_file(&path);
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
    fn markdown_source_distinguishes_headings_without_changing_offsets() {
        let text = "# Résumé 🌲\n\n```\n# example\n```\n\n## Next\nbody";
        for light in [false, true] {
            let job = Syntax.compute((text, "Markdown", 13, light));
            assert_eq!(job.text, text);
            let ink = |word| {
                let byte = text.find(word).unwrap();
                job.sections
                    .iter()
                    .find(|s| s.byte_range.contains(&byte))
                    .unwrap()
                    .format
                    .color
            };
            assert_eq!(ink("# Résumé"), ink("## Next"));
            assert_ne!(ink("## Next"), ink("body"));
            assert_eq!(ink("# example"), ink("body"));
        }
    }

    #[test]
    fn globs_urls_and_floor_division_are_not_comments() {
        let comments = |text: &str, lang| {
            let job = Syntax.compute((text, lang, 13, false));
            job.sections
                .iter()
                .filter(|s| s.format.color == COMMENT)
                .map(|s| text[s.byte_range.clone()].to_owned())
                .collect::<String>()
        };
        for (lang, text) in [
            ("YAML", "paths:\n  - src/**\nbranches: [main]"),
            ("YAML", "url: https://example.com\nname: site"),
            ("Shell", "rm -rf build/*\necho done"),
            ("Python", "half = size // 2\nprint(half)"),
        ] {
            assert_eq!(comments(text, lang), "", "{lang}");
        }
        assert_eq!(comments("a # b\nc", "YAML"), "# b");
        assert_eq!(comments("a /* b\n*/ c // d", "Go"), "/* b\n*/// d");
    }

    #[test]
    fn rust_lifetimes_do_not_open_a_string() {
        let text = "fn first<'a>(s: &'a str, q: &'static [char; 2]) { ['x', '\\''] }";
        let job = Syntax.compute((text, "Rust", 13, false));
        let strings = job
            .sections
            .iter()
            .filter(|s| s.format.color == STRING)
            .map(|s| &text[s.byte_range.clone()])
            .collect::<Vec<_>>();
        assert_eq!(strings, ["'x'", r"'\''"]);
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
