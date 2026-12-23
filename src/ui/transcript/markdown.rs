//! Formatted replies. Parse once per version of a message, independently of
//! the available width. Only explicit clicks leave the transcript.
use super::*;
use egui::{
    Align, Align2, FontId, Layout,
    text::{LayoutJob, TextFormat},
    vec2,
};
use pulldown_cmark::{CodeBlockKind, Event, Options, Parser, Tag, TagEnd, TextMergeStream};
use std::{ops::Range, sync::Arc};

#[derive(Clone, Debug)]
enum Target {
    #[cfg(any(windows, target_os = "macos"))]
    Web(String),
    Line(Location),
    File(PathBuf),
}

// Avoid filesystem probes as replies stream. A path component disambiguates
// unusual extensions. Bare filenames need a recognizable name or extension.
fn looks_like_file(path: &str) -> bool {
    if path.contains(['<', '>', '|', '*', '?', '"', '='])
        || crate::locations::address_or_version(path)
    {
        return false;
    }
    let name = path.rsplit(['/', '\\']).next().unwrap_or_default();
    if crate::locations::known_extensionless_name(name) {
        return true;
    }
    let Some((stem, ext)) = name.rsplit_once('.') else {
        return false;
    };
    if stem.is_empty()
        || !ext.starts_with(|c: char| c.is_ascii_alphabetic())
        || !ext
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '+'))
    {
        return false;
    }
    if path != name {
        return true;
    }
    let ext = ext.to_ascii_lowercase();
    language_tile(&ext).is_some()
        || "txt json jsonl csv toml lock yaml yml xml html htm css scss tsx jsx swift java sql sh ps1 bat ini log pdf png jpg jpeg webp svg zip docx xlsx pptx"
            .split_ascii_whitespace().any(|e| e == ext)
}

// Keep paths with spaces together in inline code and quoted prose. Retain
// delimiters so link ranges are byte offsets in the original text.
fn tokens(mut text: &str, mono: bool) -> impl Iterator<Item = &str> {
    std::iter::from_fn(move || {
        if text.is_empty() {
            return None;
        }
        let start = text.trim_start_matches(['(', '[']);
        let len = if mono {
            text.len()
        } else if let Some(quote @ ('"' | '\'')) = start.chars().next()
            && let Some((_, tail)) = start[1..].split_once(quote)
        {
            text.len() - tail.len()
        } else {
            text.split_inclusive(char::is_whitespace).next()?.len()
        };
        let (token, rest) = text.split_at(len);
        text = rest;
        Some(token)
    })
}

impl Target {
    fn parse(value: &str, explicit: bool) -> Option<Self> {
        if value.is_empty() || value.len() > 4096 || value.chars().any(char::is_control) {
            return None;
        }
        // Providers sometimes offer a local HTML URL for the user to paste.
        // Resolve it as a session file. Never pass file: URLs to a webview.
        #[cfg(any(windows, target_os = "macos"))]
        if value.starts_with("file:///") {
            let url = url::Url::parse(value).ok()?;
            if url.host().is_some() {
                return None;
            }
            let path = url.to_file_path().ok()?;
            return (path.is_absolute() && editor::kind(&path) == "HTML")
                .then_some(Self::File(path));
        }
        if value.contains("://") {
            #[cfg(any(windows, target_os = "macos"))]
            return dock::reply_url(value).map(|url| Self::Web(url.into()));
            #[cfg(not(any(windows, target_os = "macos")))]
            return None;
        }
        if value.starts_with(['/', '\\']) && value[1..].starts_with(['/', '\\'])
            || value.contains('\x60')
        {
            return None;
        }
        let path = value.replace("%20", " ");
        // Quote the whole path for the same parser as Entry::output. It
        // recognises Windows drives, file:line:column and file#L123.
        if path.contains([':', '#'])
            && let Some(loc) = crate::locations::find(&format!("\x60{path}\x60"), None).pop()
        {
            return Some(Self::Line(loc));
        }
        if !explicit && !looks_like_file(&path) {
            return None;
        }
        let path = path.split(['#', '?']).next()?;
        if path.is_empty() || (path.contains(':') && !Path::new(path).is_absolute()) {
            return None;
        }
        Some(Self::File(PathBuf::from(path)))
    }

    fn file(&self) -> Option<&Path> {
        match self {
            Self::File(path) => Some(path),
            Self::Line(loc) => Some(&loc.path),
            #[cfg(any(windows, target_os = "macos"))]
            Self::Web(_) => None,
        }
    }

    fn hint(&self) -> String {
        match self {
            #[cfg(any(windows, target_os = "macos"))]
            Self::Web(url) => url.clone(),
            Self::Line(loc) => format!("{}:{}:{}", loc.path.display(), loc.line, loc.column),
            Self::File(path) => path.display().to_string(),
        }
    }

    fn action(&self) -> Action {
        match self {
            #[cfg(any(windows, target_os = "macos"))]
            Self::Web(url) => Action::Browse(url.clone()),
            Self::Line(loc) => Action::Jump(loc.clone()),
            Self::File(path) => Action::Open(path.clone()),
        }
    }
}

#[derive(Default)]
struct Line {
    job: LayoutJob,
    links: Vec<(Range<usize>, Target)>,
    // Galley rows index characters, whereas the link parser uses UTF-8 bytes.
    chips: Vec<Range<usize>>,
    chars: usize,
}

impl Line {
    // Paint behind the actual glyphs, splitting at wrapped rows. Padding
    // never becomes part of the selected or copied text.
    fn backgrounds(&self, ui: &Ui, galley: &egui::Galley) {
        let origin = ui.next_widget_position();
        if self.chips.is_empty()
            || !ui.is_rect_visible(egui::Rect::from_min_size(origin, galley.size()))
        {
            return;
        }
        let fill = mix(
            colors().surface,
            colors().fg,
            if colors().light { 0.035 } else { 0.06 },
        );
        let mut spans = self.chips.iter().peekable();
        let mut offset = 0;
        for row in &galley.rows {
            let end = offset + row.glyphs.len();
            while let Some(span) = spans.peek()
                && span.start < end
            {
                let first = span.start.saturating_sub(offset);
                let last = span.end.min(end).saturating_sub(offset);
                if first < last {
                    let left = row.glyphs[first].pos.x;
                    let right = row.glyphs[last - 1].max_x();
                    let height = (row.height() - 3.).min(row.glyphs[first].font_height + 3.);
                    let center =
                        origin + row.pos.to_vec2() + vec2((left + right) * 0.5, row.height() * 0.5);
                    ui.painter().rect_filled(
                        egui::Rect::from_center_size(center, vec2(right - left + 6., height)),
                        4.,
                        fill,
                    );
                }
                if span.end > end {
                    break;
                }
                spans.next();
            }
            offset = end + usize::from(row.ends_with_newline);
        }
    }

    fn show(&self, ui: &mut Ui, action: &mut Option<Action>) {
        if self.job.text.is_empty() {
            return;
        }
        let mut job = self.job.clone();
        job.wrap.max_width = ui.available_width().max(1.);
        let galley = ui.fonts_mut(|f| f.layout_job(job));
        self.backgrounds(ui, &galley);
        let response = ui.add(egui::Label::new(galley.clone()).selectable(true));
        if self.links.is_empty() {
            return;
        }
        let hovered = response
            .hover_pos()
            .and_then(|pos| self.target_at(&galley, (pos - response.rect.min).to_pos2()));
        if let Some(target) = hovered {
            if response.clicked() {
                *action = Some(target.action());
            }
            response
                .clone()
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(target.hint());
        }
        // A paragraph has one selectable label. Remember which link was
        // right-clicked while the pointer moves onto the popup.
        let id = response.id.with("file menu");
        if response.secondary_clicked() {
            ui.data_mut(|d| {
                d.remove::<Target>(id);
                if let Some(target) = hovered.filter(|t| t.file().is_some()) {
                    d.insert_temp(id, target.clone());
                }
            });
        }
        if (response.secondary_clicked() || response.context_menu_opened())
            && let Some(target) = ui.data(|d| d.get_temp::<Target>(id))
            && let Some(path) = target.file()
        {
            egui::Popup::context_menu(&response)
                .frame(chrome::menu_frame(ui.ctx()))
                .show(|ui| {
                    ui.set_width(180.);
                    ui.spacing_mut().item_spacing.y = 0.;
                    if chrome::menu_row(ui, Icon::File, "Open in initd", None, false).clicked() {
                        *action = Some(target.action());
                        ui.close();
                    }
                    #[cfg(windows)]
                    if chrome::menu_row(ui, Icon::Folder, "Open with…", None, false).clicked() {
                        *action = Some(Action::OpenWith(path.to_owned()));
                        ui.close();
                    }
                    if chrome::menu_row(ui, Icon::Copy, "Copy path", None, false).clicked() {
                        ui.ctx().copy_text(path.display().to_string());
                        ui.close();
                    }
                });
        }
    }

    fn target_at(&self, galley: &egui::Galley, point: egui::Pos2) -> Option<&Target> {
        // Selectable labels remain one galley across links. Hit-test glyphs
        // to keep a wrapped line's trailing whitespace non-interactive.
        let mut offset = 0;
        for row in &galley.rows {
            if row.rect().contains(point) {
                let i = row
                    .glyphs
                    .partition_point(|g| g.max_x() < point.x - row.pos.x);
                if i < row.glyphs.len()
                    && let Some((byte, _)) = galley.text().char_indices().nth(offset + i)
                    && let Some((_, target)) = self.links.iter().find(|(r, _)| r.contains(&byte))
                {
                    return Some(target);
                }
                break;
            }
            offset += row.glyphs.len() + usize::from(row.ends_with_newline);
        }
        None
    }
}

enum Content {
    Prose(Line),
    Code(String, String),
    Table(Vec<Vec<Line>>),
    Rule,
}

struct Block {
    content: Content,
    heading: bool,
    marker: String,
    list_depth: usize,
    quote: usize,
}

#[derive(Default)]
pub(super) struct Reply {
    blocks: Vec<Block>,
    pub(super) locations: Vec<Location>,
    #[cfg(any(windows, target_os = "macos"))]
    pub(super) pages: Vec<PathBuf>,
}

#[derive(Default)]
struct Builder {
    reply: Reply,
    body: f32,
    code: f32,
    line: Line,
    heading: usize,
    lists: Vec<Option<u64>>,
    marker: String,
    quote: usize,
    strong: usize,
    italic: usize,
    strike: usize,
    link: Option<(usize, Option<Target>)>,
    image: usize,
    fence: Option<String>,
    table: Vec<Vec<Line>>,
}

impl Builder {
    fn append(&mut self, text: &str, mono: bool, linked: bool) {
        if text.is_empty() {
            return;
        }
        let size = if !self.table.is_empty() {
            self.body - 1.
        } else {
            self.body + [0., 5., 3., 1., 0., 0., 0.][self.heading]
        };
        let font = if mono {
            FontId::monospace(self.code)
        } else if self.heading > 0 || self.strong > 0 || self.table.len() == 1 {
            FontId::new(size, bold())
        } else {
            FontId::proportional(size)
        };
        let ink = if linked {
            colors().accent
        } else if self.quote > 0 {
            colors().muted
        } else {
            colors().fg
        };
        let height = (size * if self.heading > 0 { 1.35 } else { 1.6 }).round();
        let start = self.line.chars;
        self.line.chars += text.chars().count();
        let next_to_chip = self.line.chips.last().is_some_and(|r| r.end == start);
        let padding = if start > 0 && (mono || next_to_chip) {
            3.
        } else {
            0.
        };
        if mono {
            self.line.chips.push(start..self.line.chars);
            self.line.job.first_row_min_height = height;
        }
        self.line.job.append(
            text,
            padding,
            TextFormat {
                // egui centers the line boxes of mixed fonts. A code span
                // needs its own, shorter box to sit on the prose baseline.
                line_height: Some(if mono {
                    (font.size * 1.4).round()
                } else {
                    height
                }),
                font_id: font,
                color: ink,
                // Links must remain identifiable without a colored accent.
                underline: if linked {
                    Stroke::new(0.75_f32, colors().muted)
                } else {
                    Stroke::NONE
                },
                italics: self.italic > 0,
                strikethrough: if self.strike > 0 {
                    Stroke::new(1_f32, ink)
                } else {
                    Stroke::NONE
                },
                valign: Align::Center,
                ..Default::default()
            },
        );
    }

    fn link(&mut self, start: usize, target: Target) {
        if let Target::Line(loc) = &target
            && self.reply.locations.len() < 24
            && !self.reply.locations.contains(loc)
        {
            self.reply.locations.push(loc.clone());
        }
        #[cfg(any(windows, target_os = "macos"))]
        if let Target::File(path) = &target
            && editor::kind(path) == "HTML"
            && !self.reply.pages.contains(path)
        {
            self.reply.pages.push(path.clone());
        }
        self.line
            .links
            .push((start..self.line.job.text.len(), target));
    }

    fn text(&mut self, text: &str, mono: bool) {
        if self.link.is_some() || self.image > 0 {
            self.append(
                text,
                mono,
                self.link.as_ref().is_some_and(|(_, url)| url.is_some()),
            );
            return;
        }
        let mut offset = 0;
        let mut scanned = 0;
        // Inline code may be a path containing spaces, but a code sample
        // containing a URL should not turn into a browser action.
        for token in tokens(text, mono) {
            let start = scanned;
            scanned += token.len();
            if mono && token.contains("://") && !token.starts_with("file:///") {
                continue;
            }
            let trimmed = token.trim_start_matches(['(', '[', '\'', '"']);
            let mut word = trimmed
                .trim_end()
                .trim_end_matches(['\'', '"', ',', ';', '.', ':']);
            // Punctuation around a URL belongs to the sentence. Balanced
            // parentheses in paths and IPv6 host brackets belong to the URL.
            for (open, close) in [('(', ')'), ('[', ']')] {
                if word.ends_with(close) {
                    let suffix = word
                        .matches(close)
                        .count()
                        .saturating_sub(word.matches(open).count());
                    let trailing = word.len() - word.trim_end_matches(close).len();
                    word = &word[..word.len() - suffix.min(trailing)];
                }
            }
            if (word.contains([':', '#', '.', '/', '\\']) || looks_like_file(word))
                && let Some(target) = Target::parse(word, false)
            {
                let begin = start + token.len() - trimmed.len();
                self.append(&text[offset..begin], mono, false);
                let index = self.line.job.text.len();
                self.append(word, mono || matches!(target, Target::Line(_)), true);
                self.link(index, target);
                offset = begin + word.len();
            }
        }
        self.append(&text[offset..], mono, false);
    }

    fn push(&mut self, content: Content) {
        self.reply.blocks.push(Block {
            content,
            heading: std::mem::take(&mut self.heading) != 0,
            marker: std::mem::take(&mut self.marker),
            list_depth: self.lists.len(),
            quote: self.quote,
        });
    }

    fn flush(&mut self) {
        let line = std::mem::take(&mut self.line);
        if let Some(language) = self.fence.take() {
            self.push(Content::Code(language, line.job.text));
        } else if !line.job.text.is_empty() {
            self.push(Content::Prose(line));
        }
        self.heading = 0;
    }

    fn event(&mut self, event: Event<'_>) {
        match event {
            Event::Start(Tag::Heading { level, .. }) => self.heading = level as usize,
            Event::Start(Tag::BlockQuote(_)) => {
                self.flush();
                self.quote += 1;
            }
            Event::End(TagEnd::BlockQuote(_)) => {
                self.flush();
                self.quote -= 1;
            }
            Event::Start(Tag::List(start)) => {
                self.flush();
                self.lists.push(start);
            }
            Event::End(TagEnd::List(_)) => {
                self.lists.pop();
            }
            Event::Start(Tag::Item) => {
                self.marker = if let Some(Some(n)) = self.lists.last_mut() {
                    let marker = format!("{n}.");
                    *n += 1;
                    marker
                } else {
                    "•".into()
                };
            }
            Event::TaskListMarker(done) => self.marker = if done { "☑" } else { "☐" }.into(),
            Event::Start(Tag::Strong) => self.strong += 1,
            Event::End(TagEnd::Strong) => self.strong -= 1,
            Event::Start(Tag::Emphasis) => self.italic += 1,
            Event::End(TagEnd::Emphasis) => self.italic -= 1,
            Event::Start(Tag::Strikethrough) => self.strike += 1,
            Event::End(TagEnd::Strikethrough) => self.strike -= 1,
            Event::Start(Tag::CodeBlock(kind)) => {
                self.flush();
                self.fence = Some(match kind {
                    CodeBlockKind::Fenced(info) => {
                        chrome::short(info.split_whitespace().next().unwrap_or("Code"), 24)
                    }
                    CodeBlockKind::Indented => "Code".to_owned(),
                });
            }
            Event::Start(Tag::Link { dest_url, .. }) if self.image == 0 => {
                self.link = Some((self.line.job.text.len(), Target::parse(&dest_url, true)));
            }
            Event::End(TagEnd::Link) if self.image == 0 => {
                if let Some((start, Some(target))) = self.link.take() {
                    self.link(start, target);
                }
            }
            Event::Start(Tag::Image { .. }) => {
                self.image += 1;
                self.append("Image · ", false, false);
            }
            Event::End(TagEnd::Image) => self.image -= 1,
            Event::Start(Tag::Table(_)) => self.flush(),
            Event::Start(Tag::TableHead | Tag::TableRow) => self.table.push(Vec::new()),
            Event::End(TagEnd::TableCell) => {
                if let Some(row) = self.table.last_mut() {
                    row.push(std::mem::take(&mut self.line));
                }
            }
            Event::End(TagEnd::Table) => {
                let rows = std::mem::take(&mut self.table);
                self.push(Content::Table(rows));
            }
            Event::Text(text) if self.fence.is_some() => self.line.job.text.push_str(&text),
            Event::Text(text) => self.text(&text, false),
            Event::Code(text) => self.text(&text, true),
            Event::Html(text) | Event::InlineHtml(text) => self.append(&text, true, false),
            Event::HardBreak | Event::SoftBreak => self.append("\n", false, false),
            Event::Rule => {
                self.flush();
                self.push(Content::Rule);
            }
            Event::End(
                TagEnd::Paragraph
                | TagEnd::Heading(_)
                | TagEnd::Item
                | TagEnd::CodeBlock
                | TagEnd::HtmlBlock,
            ) => self.flush(),
            _ => {}
        }
    }

    fn parse(text: &str, body: u8, code: u8) -> Reply {
        let mut b = Self {
            body: body.into(),
            code: code.into(),
            ..Self::default()
        };
        // A sparse table can turn a short source into hundreds of thousands
        // of empty cells. Keep the entire source selectable if a reply would
        // require an excessive number of spans, rows or widgets every frame.
        let literal = || {
            let mut plain = Self {
                body: body.into(),
                ..Self::default()
            };
            plain.append(text, false, false);
            plain.flush();
            plain.reply
        };
        if text.len() > 512 * 1024 {
            return literal();
        }
        let options =
            Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TABLES | Options::ENABLE_TASKLISTS;
        for (i, event) in TextMergeStream::new(Parser::new_ext(text, options)).enumerate() {
            if i >= 32_768 {
                return literal();
            }
            b.event(event);
        }
        b.flush();
        b.reply
    }
}

#[derive(Default)]
struct Markdown;

impl egui::cache::ComputerMut<(&str, u8, u8, bool, Color32), Arc<Reply>> for Markdown {
    fn compute(&mut self, (text, body, code, _, _): (&str, u8, u8, bool, Color32)) -> Arc<Reply> {
        Arc::new(Builder::parse(text, body, code))
    }
}

fn language(tag: &str) -> &str {
    match tag.to_ascii_lowercase().as_str() {
        "html" | "htm" => "HTML",
        "rust" | "rs" => "Rust",
        "python" | "py" => "Python",
        "bash" | "zsh" | "sh" | "shell" | "powershell" | "pwsh" => "Shell",
        "javascript" | "jsx" | "js" => "JavaScript",
        "typescript" | "tsx" | "ts" => "TypeScript",
        "sql" => "SQL",
        "yaml" | "yml" => "YAML",
        "toml" => "TOML",
        "json" => "JSON",
        "md" | "markdown" => "Markdown",
        "text" | "plain" | "plaintext" | "txt" => "Plain text",
        _ => tag,
    }
}

fn code_block(ui: &mut Ui, tag: &str, code: &str, size: u8, _action: &mut Option<Action>) {
    #[cfg(any(windows, target_os = "macos"))]
    if (tag.eq_ignore_ascii_case("html") || tag.eq_ignore_ascii_case("htm"))
        && html::snippet(ui, code, _action)
    {
        return;
    }
    let lang = language(tag);
    // The newline before a closing fence belongs to the Markdown block.
    // Don't paste it into a terminal along with the command.
    let text = code.strip_suffix('\n').unwrap_or(code);
    let id = ui.make_persistent_id("wrap snippet");
    let wrap = ui.data(|d| d.get_temp::<bool>(id)).unwrap_or(true);
    let edge = mix(colors().edge, colors().border, 0.45);
    Frame::new()
        .fill(mix(colors().code_bg, colors().fg, 0.02))
        .stroke(Stroke::new(1_f32, edge))
        .inner_margin(egui::Margin::symmetric(10, 5))
        .corner_radius(7)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            // Measure actual glyphs once. Offer line wrapping only when a
            // line overflows or has already wrapped at the current width.
            let mut job = editor::syntax(
                ui,
                text,
                if lang == "Code" { "Plain text" } else { lang },
                size,
            );
            let width = ui.available_width().max(1.);
            if wrap {
                job.wrap.max_width = width;
            }
            let galley = ui.fonts_mut(|f| f.layout_job(job));
            let overflow = galley.size().x > width
                || galley
                    .rows
                    .iter()
                    .rev()
                    .skip(1)
                    .any(|r| !r.ends_with_newline);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.;
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    super::copy_code(ui, text);
                    if overflow
                        && ui
                            .add(theme::choice_button(wrap, label("Wrap")))
                            .on_hover_text(if wrap {
                                "Disable line wrap"
                            } else {
                                "Wrap long lines"
                            })
                            .clicked()
                    {
                        scroll::keep_place(ui);
                        ui.data_mut(|d| d.insert_temp(id, !wrap));
                        ui.ctx().request_repaint();
                    }
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        ui.add(egui::Label::new(label(lang)).truncate().selectable(false));
                    });
                });
            });
            ui.add_space(5.);
            let rect = ui.available_rect_before_wrap();
            ui.painter().hline(
                rect.left() - 10. ..=rect.right() + 10.,
                rect.top(),
                Stroke::new(1_f32, edge),
            );
            ui.add_space(10.);
            if wrap {
                ui.add(egui::Label::new(galley).selectable(true));
            } else {
                ScrollArea::horizontal()
                    .id_salt("snippet")
                    .min_scrolled_width(1.)
                    .show(ui, |ui| {
                        ui.add(egui::Label::new(galley).selectable(true));
                    });
            }
            ui.add_space(6.);
        });
}

fn table(ui: &mut Ui, rows: &[Vec<Line>], action: &mut Option<Action>) {
    let columns = rows.first().map_or(1, |r| r.len().max(1));
    let gap = 16.;
    let width = ((ui.available_width() + gap) / columns as f32 - gap)
        .max(86.)
        .floor();
    ScrollArea::horizontal()
        .id_salt("table")
        .min_scrolled_width(1.)
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for (i, row) in rows.iter().enumerate() {
                ui.add_space(6.);
                let rect = ui
                    .horizontal_top(|ui| {
                        for cell in row {
                            ui.allocate_ui_with_layout(
                                vec2(width, 0.),
                                Layout::top_down(Align::LEFT),
                                |ui| {
                                    ui.set_width(width);
                                    cell.show(ui, action);
                                },
                            );
                        }
                    })
                    .response
                    .rect;
                ui.add_space(6.);
                if i + 1 < rows.len() {
                    let ink = if i == 0 {
                        colors().border
                    } else {
                        colors().edge
                    };
                    ui.painter()
                        .hline(rect.x_range(), rect.bottom() + 6., Stroke::new(1_f32, ink));
                }
            }
        });
}

impl Block {
    fn gap(&self, before: &Block) -> f32 {
        if self.heading {
            16.
        } else if before.heading {
            6.
        } else if self.list_depth > 0 && before.list_depth > 0 {
            3.
        } else {
            10.
        }
    }

    fn show(&self, ui: &mut Ui, body: u8, code: u8, action: &mut Option<Action>) {
        let depth = self.list_depth.min(4) * 21 + self.quote.min(2) * 14;
        let room = (ui.available_width() - 150.).max(0.);
        let indent = (depth as f32).min(room) as i8;
        let rect = Frame::new()
            .inner_margin(egui::Margin {
                left: indent,
                ..Default::default()
            })
            .show(ui, |ui| match &self.content {
                Content::Prose(line) => line.show(ui, action),
                Content::Code(tag, text) => code_block(ui, tag, text, code, action),
                Content::Table(rows) => table(ui, rows, action),
                Content::Rule => {
                    ui.separator();
                }
            })
            .response
            .rect;
        if self.quote > 0 {
            ui.painter().vline(
                rect.left() + 1.,
                rect.y_range(),
                Stroke::new(2.5_f32, colors().border),
            );
        }
        if !self.marker.is_empty() {
            ui.painter().text(
                rect.min + vec2(indent as f32 - 6., body as f32 * 0.8),
                Align2::RIGHT_CENTER,
                &self.marker,
                FontId::proportional(body as f32),
                colors().muted,
            );
        }
    }
}

// A stream changes its last paragraph many times. Fade a newly inserted
// block once, never an updated token, a loaded transcript or a replay.
#[derive(Clone, Copy, Default)]
struct Reveal {
    seen: usize,
    start: usize,
    time: f64,
}

impl Reveal {
    fn advance(&mut self, blocks: usize, now: f64) {
        if blocks > self.seen {
            self.start = self.seen;
            self.seen = blocks;
            self.time = now;
        }
    }

    fn opacity(self, index: usize, now: f64) -> f32 {
        if index < self.start || index >= self.seen {
            return 1.;
        }
        let remaining = (1. - (now - self.time) / 0.24).clamp(0., 1.) as f32;
        1. - remaining * remaining * 0.72
    }
}

pub(super) fn answer(
    ui: &mut Ui,
    text: &str,
    action: &mut Option<Action>,
    streaming: bool,
    reduce_motion: bool,
) -> Arc<Reply> {
    let body = egui::TextStyle::Body.resolve(ui.style()).size as u8;
    let code = egui::TextStyle::Monospace.resolve(ui.style()).size as u8;
    let reply = ui.memory_mut(|m| {
        m.caches
            .cache::<egui::cache::FrameCache<Arc<Reply>, Markdown>>()
            .get((text, body, code, colors().light, colors().accent))
    });
    let now = ui.input(|i| i.time);
    let reveal = if streaming && !reduce_motion {
        let id = ui.make_persistent_id("streaming paragraphs");
        ui.data_mut(|d| {
            let state = d.get_temp_mut_or_default::<Reveal>(id);
            state.advance(reply.blocks.len(), now);
            *state
        })
    } else {
        Reveal::default()
    };
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = 0.;
        for (i, block) in reply.blocks.iter().enumerate() {
            if i > 0 {
                ui.add_space(block.gap(&reply.blocks[i - 1]));
            }
            ui.push_id(("markdown", i), |ui| {
                let opacity = reveal.opacity(i, now);
                if opacity < 1. {
                    ui.multiply_opacity(opacity);
                    ui.ctx().request_repaint();
                }
                block.show(ui, body, code, action);
            });
        }
    });
    #[cfg(any(windows, target_os = "macos"))]
    for path in &reply.pages {
        html::file(ui, path, action);
    }
    reply
}

#[cfg(test)]
mod tests {
    use super::*;

    fn prose(block: &Block) -> &Line {
        let Content::Prose(line) = &block.content else {
            panic!("expected a paragraph");
        };
        line
    }

    #[test]
    fn headings_lists_quotes_tables_and_incomplete_fences() {
        let source = "## Boundaries\n\n1. **One**\n   - Two\n2. *Three*\n\n> Note\n\n| A | B |\n| --- | --- |\n| 1 | 2 |\n\n~~~rust\nlet a = 1;";
        let reply = Builder::parse(source, 15, 13);
        let b = &reply.blocks;
        assert_eq!(b.len(), 7);
        assert!(b[0].heading);
        assert_eq!(prose(&b[0]).job.text, "Boundaries");
        assert_eq!(prose(&b[1]).job.sections[0].format.font_id.family, bold());
        assert_eq!(b[1].marker, "1.");
        assert_eq!(b[2].list_depth, 2);
        assert_eq!(b[3].marker, "2.");
        assert!(prose(&b[3]).job.sections[0].format.italics);
        assert_eq!(b[4].quote, 1);
        let Content::Table(rows) = &b[5].content else {
            panic!("expected table");
        };
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[1][1].job.text, "2");
        assert!(
            matches!(&b[6].content, Content::Code(lang, text) if lang=="rust" && text=="let a = 1;")
        );
    }

    #[cfg(any(windows, target_os = "macos"))]
    #[test]
    fn links_in_replies_skip_credentials_and_fenced_code() {
        let source = "See [demo](http://localhost:8000/) and https://example.com. (https://example.com/a_(b)). https://a:b@example.org \x60https://sample.invalid\x60\n\n~~~\nhttps://ignored.test/\n~~~\n\n![remote](https://other.invalid) [bad](javascript:alert)\n";
        let reply = Builder::parse(source, 15, 13);
        let links = &prose(&reply.blocks[0]).links;
        assert_eq!(links.len(), 3);
        assert_eq!(links[0].1.hint(), "http://localhost:8000/");
        assert_eq!(links[1].1.hint(), "https://example.com/");
        assert_eq!(links[2].1.hint(), "https://example.com/a_(b)");
        assert!(matches!(reply.blocks[1].content, Content::Code(..)));
        assert!(prose(&reply.blocks[2]).links.is_empty());
    }

    #[test]
    fn file_paths_without_line_numbers_link_only_the_filename_and_path() {
        let source = "Read src/β.rs, (README.md) and `docs/Release notes.md`. \
                      See `src\\ui\\chat.rs` and [tests](tests/main.rs) or \"assets/old logo.png\" \
                      (\"assets/new logo.png\"). Skip v1.2.3, example.com, x.y, a/b and `\\\\server\\share\\secret.txt`.";
        let reply = Builder::parse(source, 15, 13);
        let line = prose(&reply.blocks[0]);
        let files = line
            .links
            .iter()
            .map(|(range, t)| {
                let label = &line.job.text[range.clone()];
                (label, t.file().unwrap().to_str().unwrap())
            })
            .collect::<Vec<_>>();
        assert_eq!(
            files,
            [
                ("src/β.rs", "src/β.rs"),
                ("README.md", "README.md"),
                ("docs/Release notes.md", "docs/Release notes.md"),
                (r"src\ui\chat.rs", r"src\ui\chat.rs"),
                ("tests", "tests/main.rs"),
                ("assets/old logo.png", "assets/old logo.png"),
                ("assets/new logo.png", "assets/new logo.png")
            ]
        );
        assert!(reply.locations.is_empty());
        #[cfg(windows)]
        assert_eq!(
            Target::parse(r"C:\My Project\src\ui.rs", false)
                .unwrap()
                .file(),
            Some(Path::new(r"C:\My Project\src\ui.rs"))
        );
    }

    #[test]
    fn line_references_jump_to_known_files_without_extensions() {
        let text = "See Dockerfile:12, `build/Makefile:7:2` and [ignore](config/.gitignore#L3C5-L6). \
                    Skip step:42.";
        let reply = Builder::parse(text, 15, 13);
        let jumps = prose(&reply.blocks[0])
            .links
            .iter()
            .map(|(_, target)| match target.action() {
                Action::Jump(loc) => loc,
                _ => panic!("expected a jump for {target:?}"),
            })
            .collect::<Vec<_>>();
        let expected = [
            ("Dockerfile", 12, 1),
            ("build/Makefile", 7, 2),
            ("config/.gitignore", 3, 5),
        ]
        .map(|(path, line, column)| Location {
            path: path.into(),
            line,
            column,
        });
        assert_eq!(jumps, expected);
        assert_eq!(reply.locations, expected);
        assert_eq!(Entry::output("Codex", text).locations, expected);
    }

    #[test]
    fn addresses_and_versions_are_plain_text_even_next_to_real_file_links() {
        let text = "`127.0.0.1:3000` example.com:8080 `v1.2.3:9` [source](src/a%20b.rs#L12-L14)";
        let reply = Builder::parse(text, 15, 13);
        let line = prose(&reply.blocks[0]);
        assert_eq!(line.links.len(), 1);
        assert_eq!(reply.locations[0].line, 12);
        assert_eq!(reply.locations, Entry::output("Codex", text).locations);
    }

    #[test]
    fn locations_preserve_punctuation_utf8_and_spaces() {
        let reply = Builder::parse(
            "€ See \x60cart.rs:42\x60, src/β.rs:4:2. [Link](a%20b.rs#L15)",
            15,
            13,
        );
        let line = prose(&reply.blocks[0]);
        assert_eq!(line.job.text, "€ See cart.rs:42, src/β.rs:4:2. Link");
        let labels: Vec<_> = line
            .links
            .iter()
            .map(|(r, _)| &line.job.text[r.clone()])
            .collect();
        assert_eq!(labels, ["cart.rs:42", "src/β.rs:4:2", "Link"]);
        assert_eq!(reply.locations[1].column, 2);
        assert_eq!(reply.locations[2].path, Path::new("a b.rs"));
        assert_eq!(reply.locations[2].line, 15);
    }

    #[test]
    fn narrow_table_keeps_nested_spans_aligned_and_separates_wrapped_rows() {
        let source = "| **Item** | Where | Detail |\n|---|---|---|\n| **An *extra* long item name** | \x60cart.rs:9\x60 | ~~old~~ |\n| Total | €50 | Free |";
        let ctx = Context::default();
        configure(&ctx);
        let frame = || {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        vec2(228., 550.),
                    )),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let width = ui.available_width();
                        let locations = &answer(ui, source, &mut None, true, true).locations;
                        assert_eq!(locations.len(), 1);
                        assert_eq!(locations[0].line, 9);
                        assert!(ui.min_rect().width() <= width + 1.);
                    });
                },
            )
        };
        frame();
        let out = frame();
        let cell = |text: &str| {
            out.shapes
                .iter()
                .find_map(|s| match &s.shape {
                    egui::Shape::Text(t) if t.galley.text() == text => {
                        Some((t.pos, t.galley.clone()))
                    }
                    _ => None,
                })
                .unwrap_or_else(|| panic!("Did not render {text}"))
        };
        let (p, name) = cell("An extra long item name");
        let (file, _) = cell("cart.rs:9");
        assert!(name.rows.len() > 1);
        assert!(
            name.job
                .sections
                .iter()
                .any(|s| s.format.italics && s.format.font_id.family == bold())
        );
        assert!(file.x > p.x && (file.y - p.y).abs() <= 1.);
        assert!(cell("Total").0.y >= p.y + name.size().y);
    }

    #[test]
    fn streaming_fades_only_new_blocks() {
        let mut reveal = Reveal::default();
        reveal.advance(1, 0.);
        let opacity = reveal.opacity(0, 0.1);
        assert!(opacity < 1.);
        reveal.advance(1, 0.12);
        assert!(reveal.opacity(0, 0.12) > opacity);
        reveal.advance(2, 0.3);
        assert_eq!(reveal.opacity(0, 0.3), 1.);
        assert!(reveal.opacity(1, 0.3) < 1.);
        assert_eq!(reveal.opacity(1, 0.6), 1.);
    }

    #[test]
    fn very_large_responses_remain_selectable_without_unbounded_widget_counts() {
        let huge = "€ **raw text**\n".repeat(34_000);
        let reply = Builder::parse(&huge, 15, 13);
        assert_eq!(reply.blocks.len(), 1);
        assert_eq!(prose(&reply.blocks[0]).job.text, huge);
    }

    #[test]
    fn inline_click_targets_the_file_and_code_wrap_stays_within_the_column() {
        let ctx = Context::default();
        configure(&ctx);
        let snippet = "const SHIPPING: u32 = 5_000; // cents at checkout";
        let source = format!(
            "cart.rs:42\n\nsrc/cart.rs\n\n~~~rust\n{snippet}\n~~~\n\n| Total | Shipping | Notes |\n|---|---|---|\n| €50 | Free | Test |"
        );
        let frame = |events| {
            let mut action = None;
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    vec2(240., 580.),
                )),
                events,
                ..Default::default()
            };
            let out = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let width = ui.available_width();
                    answer(ui, &source, &mut action, false, false);
                    assert!(ui.min_rect().width() <= width + 1.);
                });
            });
            (out, action)
        };
        let press = |p, button| {
            let events = |pressed| {
                vec![
                    egui::Event::PointerMoved(p),
                    egui::Event::PointerButton {
                        pos: p,
                        button,
                        pressed,
                        modifiers: Default::default(),
                    },
                ]
            };
            frame(events(true));
            frame(events(false))
        };
        let click = |p| press(p, egui::PointerButton::Primary);
        let find = |out: &egui::FullOutput, text: &str| {
            out.shapes
                .iter()
                .find_map(|s| match &s.shape {
                    egui::Shape::Text(t) if t.galley.text() == text => {
                        Some((t.pos + t.galley.size() * 0.5, t.galley.clone()))
                    }
                    _ => None,
                })
                .unwrap_or_else(|| panic!("Did not render {text}"))
        };
        frame(vec![]);
        let (out, action) = frame(vec![]);
        assert!(action.is_none());
        let (_, galley) = find(&out, snippet);
        assert!(galley.rows.len() > 1);
        assert!(galley.job.sections.len() > 1);
        let (_, action) = click(find(&out, "cart.rs:42").0);
        assert!(matches!(action, Some(Action::Jump(loc)) if loc.line == 42));
        let file = find(&out, "src/cart.rs").0;
        let (_, action) = click(file);
        assert!(matches!(action, Some(Action::Open(path)) if path == Path::new("src/cart.rs")));
        let (_, action) = press(file, egui::PointerButton::Secondary);
        assert!(action.is_none());
        let (menu, _) = frame(vec![]);
        #[cfg(windows)]
        find(&menu, "Open with…");
        let (copied_path, _) = click(find(&menu, "Copy path").0);
        assert!(
            copied_path
                .platform_output
                .commands
                .iter()
                .any(|c| matches!(c, egui::OutputCommand::CopyText(t) if t == "src/cart.rs"))
        );
        frame(vec![]);
        let (wrap, label) = find(&out, "Wrap");
        let (copied, _) = click(wrap + vec2(label.size().x * 0.5 + 22., 0.));
        assert!(
            copied
                .platform_output
                .commands
                .iter()
                .any(|c| matches!(c, egui::OutputCommand::CopyText(t) if t == snippet))
        );
        click(find(&out, "Wrap").0);
        let (out, _) = frame(vec![]);
        assert_eq!(find(&out, snippet).1.rows.len(), 1);
        click(find(&out, "Wrap").0);
        let (out, _) = frame(vec![]);
        assert!(find(&out, snippet).1.rows.len() > 1);
    }
}
