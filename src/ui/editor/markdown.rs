//! Native, offline Markdown. HTML stays inert and only clicks follow links.
use super::*;
use pulldown_cmark::{CodeBlockKind, Event, Options, Parser, Tag, TagEnd};

mod images;
mod sync;
pub(in crate::ui) use images::Images;
pub(super) use images::Paste;
pub(super) use sync::{Pane, ScrollSync, anchors, split};
mod outline;
mod table;
mod write;
pub(super) use outline::{has_outline, outline};
pub(super) use table::Table;
pub(super) use write::{layout, toolbar};

pub(super) fn margin(width: f32) -> i8 {
    ((width - 780.) / 2.).clamp(14., 125.) as i8
}

pub(in crate::ui) fn options() -> Options {
    Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TABLES | Options::ENABLE_TASKLISTS
}

pub(super) fn follow(app: &mut App, ctx: &Context, source: &Path, target: &str) {
    #[cfg(any(windows, target_os = "macos"))]
    if let Some(url) = dock::reply_url(target) {
        app.dock.open_url(url.into());
        return;
    }
    let path = target.split(['#', '?']).next().unwrap_or_default();
    if !path.is_empty()
        && !path.contains([':', '\\'])
        && !path.starts_with('/')
        && let Some(base) = source.parent()
    {
        app.open_file(ctx, base.join(path.replace("%20", " ")));
    } else {
        app.notice = "Only workspace files and web addresses can be opened.".into();
    }
}

pub(super) struct Preview {
    pub edit_at: Option<usize>,
    pub link: Option<String>,
    pub table: Option<Result<Table>>,
    pub pane: Pane,
}

pub(super) fn show(
    ui: &mut Ui,
    id: impl std::hash::Hash,
    source: &str,
    jump: Option<usize>,
    images: &mut Images,
    split: bool,
) -> Preview {
    let mut page = Page::default();
    let mut anchors = Vec::new();
    let scroll = ScrollArea::vertical()
        .animated(!split)
        .id_salt(("markdown", id))
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let origin = ui.max_rect().top();
            // egui's integer margin saturates at 127. Keep long paragraphs
            // centred at a readable width even on a full-screen display.
            let mut page_rect = ui.available_rect_before_wrap();
            if !split {
                let excess = ((page_rect.width() - 1030.) * 0.5).max(0.);
                page_rect = page_rect.shrink2(egui::vec2(excess, 0.));
            }
            ui.scope_builder(egui::UiBuilder::new().max_rect(page_rect), |ui| {
                let side = margin(ui.available_width());
                Frame::new()
                    .inner_margin(egui::Margin::symmetric(side, if split { 3 } else { 16 }))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.spacing_mut().item_spacing.y = 0.;
                        if source.trim().is_empty() && ui.button("Start writing").clicked() {
                            page.edit_at = Some(0);
                        }
                        for (event, range) in Parser::new_ext(source, options()).into_offset_iter()
                        {
                            if split
                                && matches!(
                                    event,
                                    Event::Start(
                                        Tag::Heading { .. }
                                            | Tag::Item
                                            | Tag::CodeBlock(_)
                                            | Tag::Paragraph
                                            | Tag::Table(_)
                                    ) | Event::Rule
                                )
                            {
                                anchors.push((range.start, ui.cursor().top() - origin));
                            }
                            if let Event::Start(Tag::Image { dest_url, .. }) = &event
                                && let Some(texture) = images.texture(ui.ctx(), dest_url)
                            {
                                page.line.images.push(texture);
                                continue;
                            }
                            if matches!(event, Event::Start(Tag::Heading { .. }))
                                && Some(range.start) == jump
                            {
                                ui.scroll_to_cursor(Some(egui::Align::TOP));
                            }
                            // Keep source byte ranges alongside rendered spans. Formatting
                            // delimiters, link destinations and escapes are absent from the galley.
                            if !split
                                && page.table.is_empty()
                                && page.style.code.is_none()
                                && let Event::Text(text) | Event::Code(text) = &event
                            {
                                let raw = &source[range.clone()];
                                let start =
                                    range.start + raw.find(text.as_ref()).unwrap_or_default();
                                page.line.offsets.push((
                                    page.line.job.text.len(),
                                    start,
                                    range.end,
                                ));
                            }
                            if Style::ends_block(&event) {
                                page.flush(ui);
                            }
                            if let Event::Start(Tag::Table(align)) = &event {
                                if ui.button("Edit table").clicked() {
                                    page.edit = Some(Table::existing(source, range, align.clone()));
                                }
                                ui.add_space(5.);
                            }
                            page.event(ui, event);
                        }
                        page.flush(ui);
                        if let Some(target) = page.link.as_deref().and_then(|l| l.strip_prefix('#'))
                            && let Some((_, rect)) =
                                page.headings.iter().find(|(slug, _)| slug == target)
                        {
                            ui.scroll_to_rect(*rect, Some(egui::Align::TOP));
                            page.link = None;
                        }
                    });
            });
        });
    Preview {
        edit_at: page.edit_at,
        link: page.link,
        table: page.edit,
        pane: Pane { scroll, anchors },
    }
}

/// The link at `point`. Selectable labels remain one galley across links, so
/// hit-test actual glyphs. A click in a wrapped row's empty margin must not
/// open the link at the end of that row.
pub(in crate::ui) fn link_at<'a, T>(
    links: &'a [(std::ops::Range<usize>, T)],
    galley: &egui::Galley,
    point: egui::Pos2,
) -> Option<&'a T> {
    let mut offset = 0;
    for row in &galley.rows {
        if row.rect().contains(point) {
            let i = row
                .glyphs
                .partition_point(|g| g.max_x() < point.x - row.pos.x);
            if i == row.glyphs.len() {
                return None;
            }
            let (byte, _) = galley.text().char_indices().nth(offset + i)?;
            let (_, target) = links.iter().find(|(range, _)| range.contains(&byte))?;
            return Some(target);
        }
        offset += row.glyphs.len() + usize::from(row.ends_with_newline);
    }
    None
}

#[derive(Default)]
struct Line {
    images: Vec<egui::TextureHandle>,
    job: LayoutJob,
    offsets: Vec<(usize, usize, usize)>,
    links: Vec<(std::ops::Range<usize>, String)>,
}

impl Line {
    fn draw(
        mut self,
        ui: &mut Ui,
        width: f32,
        clicked: &mut Option<String>,
        edit_at: &mut Option<usize>,
    ) {
        for image in &self.images {
            // The remaining viewport height depends on scroll position.
            // Size against the column so the scroll range stays stable.
            let size = image.size_vec2();
            let scale = (width.max(1.) / size.x).min(500. / size.y).min(1.);
            ui.add(egui::Image::new(image).fit_to_exact_size(size * scale));
            ui.add_space(4.);
        }
        if self.job.text.is_empty() {
            return;
        }
        self.job.wrap.max_width = width.max(24.);
        let galley = ui.fonts_mut(|f| f.layout_job(self.job));
        let text = caret::selectable(ui, galley.clone());
        let response = ui.add(egui::Label::new(text).selectable(true));
        let Some(p) = response.hover_pos() else {
            return;
        };
        let p = (p - response.rect.min).to_pos2();
        if !self.offsets.is_empty() && galley.rows.iter().any(|row| row.rect().contains(p)) {
            response.clone().on_hover_cursor(egui::CursorIcon::Text);
            if response.clicked() {
                let i = galley.cursor_from_pos(p.to_vec2()).index;
                let byte = byte(galley.text(), i);
                if let Some(&(rendered, source, end)) =
                    self.offsets.iter().rev().find(|(at, _, _)| *at <= byte)
                {
                    *edit_at = Some((source + byte - rendered).min(end));
                }
            }
        }
        if let Some(target) = link_at(&self.links, &galley, p) {
            if response.clicked() {
                *edit_at = None;
                *clicked = Some(target.clone());
            }
            response
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(target);
        }
    }
}

/// What surrounds the current text, for the preview, Write and the chat.
#[derive(Default)]
pub(in crate::ui) struct Style {
    pub heading: usize,
    pub quote: usize,
    pub strong: usize,
    pub italic: usize,
    pub strike: usize,
    pub lists: Vec<Option<u64>>,
    pub marker: String,
    pub code: Option<String>,
}

impl Style {
    /// Whether the text before this event is complete. A list item can hold
    /// text without a paragraph, so a block that starts inside it ends it too.
    pub fn ends_block(event: &Event<'_>) -> bool {
        matches!(
            event,
            Event::Start(
                Tag::BlockQuote(_)
                    | Tag::Heading { .. }
                    | Tag::List(_)
                    | Tag::CodeBlock(_)
                    | Tag::HtmlBlock
                    | Tag::Table(_)
            ) | Event::End(
                TagEnd::BlockQuote(_)
                    | TagEnd::Paragraph
                    | TagEnd::Heading(_)
                    | TagEnd::Item
                    | TagEnd::CodeBlock
                    | TagEnd::HtmlBlock
            ) | Event::Rule
        )
    }

    pub fn event(&mut self, event: &Event<'_>) {
        match event {
            Event::Start(Tag::Heading { level, .. }) => self.heading = *level as usize,
            Event::End(TagEnd::Heading(_)) => self.heading = 0,
            Event::Start(Tag::BlockQuote(_)) => self.quote += 1,
            Event::End(TagEnd::BlockQuote(_)) => self.quote -= 1,
            Event::Start(Tag::List(start)) => self.lists.push(*start),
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
            Event::End(TagEnd::Item) => self.marker.clear(),
            Event::TaskListMarker(done) => self.marker = if *done { "☑" } else { "☐" }.into(),
            Event::Start(Tag::Strong) => self.strong += 1,
            Event::End(TagEnd::Strong) => self.strong -= 1,
            Event::Start(Tag::Emphasis) => self.italic += 1,
            Event::End(TagEnd::Emphasis) => self.italic -= 1,
            Event::Start(Tag::Strikethrough) => self.strike += 1,
            Event::End(TagEnd::Strikethrough) => self.strike -= 1,
            Event::Start(Tag::CodeBlock(kind)) => {
                self.code = Some(match kind {
                    CodeBlockKind::Fenced(info) => {
                        chrome::short(info.split_whitespace().next().unwrap_or("Code"), 24)
                    }
                    CodeBlockKind::Indented => "Code".into(),
                });
            }
            Event::End(TagEnd::CodeBlock) => self.code = None,
            _ => {}
        }
    }

    fn format(&self, mono: bool, linked: bool, table_head: bool) -> TextFormat {
        let heading = self.heading;
        let size = [14.5, 26., 22., 19., 17., 16., 15.][heading];
        let strong = heading != 0 || self.strong > 0 || table_head;
        let font_id = if mono {
            FontId::monospace(13.)
        } else if strong {
            FontId::new(size, bold())
        } else {
            FontId::proportional(size)
        };
        let color = if linked {
            colors().accent
        } else if mono {
            colors().warn
        } else if self.quote > 0 {
            colors().muted
        } else {
            colors().fg
        };
        TextFormat {
            font_id,
            color,
            line_height: Some((size * 1.48).round()),
            italics: self.italic > 0,
            background: if mono {
                colors().surface
            } else {
                Color32::TRANSPARENT
            },
            underline: if linked {
                Stroke::new(0.75_f32, colors().accent)
            } else {
                Stroke::NONE
            },
            strikethrough: if self.strike > 0 {
                Stroke::new(1_f32, colors().muted)
            } else {
                Stroke::NONE
            },
            valign: egui::Align::Center,
            ..Default::default()
        }
    }
}

#[derive(Default)]
struct Page {
    edit_at: Option<usize>,
    style: Style,
    line: Line,
    headings: Vec<(String, egui::Rect)>,
    target: Option<(usize, String)>,
    table: Vec<Vec<Line>>,
    alignment: Vec<pulldown_cmark::Alignment>,
    edit: Option<Result<Table>>,
    link: Option<String>,
}

impl Page {
    fn span(&mut self, text: &str, mono: bool) {
        let linked = self.target.is_some();
        let format = self.style.format(mono, linked, self.table.len() == 1);
        self.line.job.append(text, 0., format);
    }

    fn event(&mut self, ui: &mut Ui, event: Event<'_>) {
        self.style.event(&event);
        match event {
            Event::End(TagEnd::List(_)) if self.style.lists.is_empty() => ui.add_space(7.),
            Event::Start(Tag::Link { dest_url, .. }) => {
                self.target = Some((self.line.job.text.len(), dest_url.into_string()))
            }
            Event::End(TagEnd::Link) => {
                if let Some((start, url)) = self.target.take() {
                    self.line.links.push((start..self.line.job.text.len(), url));
                }
            }
            Event::Start(Tag::Image { .. }) => self.span("Image · ", false),
            Event::Start(Tag::Table(align)) => self.alignment = align,
            Event::Start(Tag::TableHead | Tag::TableRow) => self.table.push(Vec::new()),
            Event::End(TagEnd::TableCell) => {
                if let Some(row) = self.table.last_mut() {
                    row.push(std::mem::take(&mut self.line));
                }
            }
            Event::End(TagEnd::Table) => self.draw_table(ui),
            Event::Text(text) if self.style.code.is_some() => self.line.job.text.push_str(&text),
            Event::Text(text) => self.span(&text, false),
            Event::Code(text) | Event::Html(text) | Event::InlineHtml(text) => {
                self.span(&text, true)
            }
            Event::SoftBreak => self.span(" ", false),
            Event::HardBreak => self.span("\n", false),
            Event::Rule => {
                ui.separator();
                ui.add_space(8.);
            }
            _ => {}
        }
    }

    fn flush(&mut self, ui: &mut Ui) {
        let line = std::mem::take(&mut self.line);
        let heading = self.style.heading;
        if line.job.text.is_empty() && line.images.is_empty() && self.style.code.is_none() {
            return;
        }
        let marker = std::mem::take(&mut self.style.marker);
        let depth = (self.style.lists.len().min(5) * 21 + self.style.quote.min(2) * 14) as i8;
        if heading != 0 && !self.headings.is_empty() {
            ui.add_space(10.);
        }
        let slug = if heading != 0 {
            Some(
                line.job
                    .text
                    .to_lowercase()
                    .chars()
                    .filter(|c| c.is_alphanumeric() || " -_".contains(*c))
                    .collect::<String>()
                    .replace(' ', "-"),
            )
        } else {
            None
        };
        let r = Frame::new()
            .inner_margin(egui::Margin {
                left: depth,
                ..Default::default()
            })
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                if let Some(language) = &self.style.code {
                    Frame::new()
                        .fill(colors().code_bg)
                        .stroke(Stroke::new(1_f32, colors().edge))
                        .corner_radius(6)
                        .inner_margin(10)
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.allocate_ui_with_layout(
                                vec2(ui.available_width(), ui.spacing().interact_size.y),
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if ui.button("Copy").clicked() {
                                        let code = &line.job.text;
                                        // The last line break belongs to the fence.
                                        let code = code.strip_suffix('\n').unwrap_or(code);
                                        ui.ctx().copy_text(code.to_owned());
                                    }
                                    ui.with_layout(
                                        egui::Layout::left_to_right(egui::Align::Center),
                                        |ui| {
                                            ui.add(
                                                egui::Label::new(label(language).monospace())
                                                    .truncate(),
                                            )
                                            .on_hover_text(language);
                                        },
                                    );
                                },
                            );
                            ui.add_space(6.);
                            caret::wrapped(
                                ui,
                                RichText::new(line.job.text.trim_end_matches('\n'))
                                    .monospace()
                                    .color(colors().fg),
                            );
                        });
                } else {
                    let width = ui.available_width();
                    line.draw(ui, width, &mut self.link, &mut self.edit_at);
                }
            })
            .response
            .rect;
        if let Some(slug) = slug {
            self.headings.push((slug, r));
            if heading <= 2 {
                ui.separator();
            }
        }
        if self.style.quote > 0 {
            ui.painter().vline(
                r.left() + 2.,
                r.y_range(),
                Stroke::new(2.5f32, colors().accent),
            );
        }
        if !marker.is_empty() {
            ui.painter().text(
                r.min + vec2(depth as f32 - 7., 11.),
                Align2::RIGHT_CENTER,
                marker,
                FontId::proportional(14.),
                colors().accent,
            );
        }
        ui.add_space(if self.style.lists.is_empty() { 10. } else { 4. });
    }

    fn draw_table(&mut self, ui: &mut Ui) {
        let rows = std::mem::take(&mut self.table);
        let n = rows.first().map_or(1, |r| r.len().max(1));
        let width = (ui.available_width() / n as f32 - 18.).clamp(90., 320.);
        let id = ui.next_auto_id();
        Frame::new()
            .stroke(Stroke::new(1_f32, colors().border))
            .inner_margin(8)
            .corner_radius(6)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ScrollArea::horizontal().id_salt(id).show(ui, |ui| {
                    egui::Grid::new(("table", id))
                        .num_columns(n)
                        .min_col_width(width)
                        .striped(true)
                        .spacing(vec2(16., 10.))
                        .show(ui, |ui| {
                            for row in rows {
                                for (col, cell) in row.into_iter().enumerate() {
                                    let align = table::alignment(self.alignment[col]);
                                    ui.allocate_ui_with_layout(
                                        vec2(width, 0.),
                                        egui::Layout::top_down(align),
                                        |ui| {
                                            cell.draw(ui, width, &mut self.link, &mut self.edit_at);
                                        },
                                    );
                                }
                                ui.end_row();
                            }
                        });
                });
            });
        ui.add_space(12.);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn find(out: &egui::FullOutput, text: &str) -> egui::Pos2 {
        out.shapes
            .iter()
            .find_map(|s| {
                if let egui::Shape::Text(t) = &s.shape
                    && t.galley.text() == text
                {
                    let p = t.pos + t.galley.size() * 0.5;
                    assert!(s.clip_rect.contains(p), "{text} is clipped");
                    return Some(p);
                }
                None
            })
            .unwrap_or_else(|| panic!("Missing: {text}"))
    }

    fn setup(source: &str) -> Result<(tempfile::TempDir, PathBuf, App, Context)> {
        let dir = tempfile::tempdir()?;
        let root = model::normalise(dir.path())?;
        let path = root.join("Guide.md");
        std::fs::write(&path, source)?;
        let (store, desk) = Store::open(root.join("state"))?;
        let mut app = App::new(store, desk);
        app.desk.session_mut().folders = vec![root.clone()];
        let ex = app.explorer.entry(0).or_default();
        ex.docs.push(Document::open(path.clone(), &[root])?);
        ex.active = Some(0);
        let ctx = Context::default();
        configure(&ctx);
        Ok((dir, path, app, ctx))
    }

    fn press(key: Key, modifiers: egui::Modifiers) -> egui::Event {
        egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        }
    }

    fn frame(ctx: &Context, app: &mut App, events: Vec<egui::Event>) -> egui::FullOutput {
        render(ctx, app, events, 270.)
    }
    fn render(
        ctx: &Context,
        app: &mut App,
        events: Vec<egui::Event>,
        width: f32,
    ) -> egui::FullOutput {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                vec2(width, 600.),
            )),
            modifiers: events
                .iter()
                .find_map(|e| match e {
                    egui::Event::Key { modifiers, .. } => Some(*modifiers),
                    _ => None,
                })
                .unwrap_or_default(),
            events,
            ..Default::default()
        };
        ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| app.editor(ui, true, false));
        })
    }

    // Click and return the frame of the release, where text is copied.
    fn tap(ctx: &Context, app: &mut App, pos: egui::Pos2, width: f32) -> egui::FullOutput {
        let [press, release] = [true, false].map(|pressed| {
            vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Default::default(),
                },
            ]
        });
        render(ctx, app, press, width);
        render(ctx, app, release, width)
    }

    fn click(ctx: &Context, app: &mut App, pos: egui::Pos2) -> egui::FullOutput {
        tap(ctx, app, pos, 270.);
        frame(ctx, app, vec![])
    }

    // Controls with this accessible name, from top to bottom and left to right.
    fn named(out: &egui::FullOutput, name: &str) -> Vec<egui::Pos2> {
        let nodes = &out.platform_output.accesskit_update.as_ref().unwrap().nodes;
        let mut found = nodes
            .iter()
            .filter(|(_, node)| node.label() == Some(name))
            .filter_map(|(_, node)| node.bounds())
            .map(|b| egui::pos2((b.x0 + b.x1) as f32 * 0.5, (b.y0 + b.y1) as f32 * 0.5))
            .collect::<Vec<_>>();
        found.sort_by(|a, b| (a.y, a.x).partial_cmp(&(b.y, b.x)).unwrap());
        found
    }

    // Keep drawing while the background is busy.
    #[track_caller]
    fn wait_while(ctx: &Context, app: &mut App, busy: impl Fn(&App) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(120);
        while busy(app) {
            assert!(Instant::now() < deadline, "Timed out: {}", app.notice);
            app.messages(ctx);
            frame(ctx, app, vec![]);
            thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn clicking_formatted_text_edits_the_right_unicode_span() -> Result<()> {
        let (_dir, path, mut app, ctx) = setup("# Intro\n\n**Héllo**")?;
        frame(&ctx, &mut app, vec![]);
        let out = frame(&ctx, &mut app, vec![]);
        let word = out.shapes.iter().find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.text() == "Héllo" => Some(t),
            _ => None,
        });
        let word = word.context("no word")?;
        let caret = word.galley.pos_from_cursor(egui::text::CCursor::new(3));
        click(&ctx, &mut app, word.pos + caret.center().to_vec2());
        assert!(app.explorer[&0].pages[&path].view == View::Write);
        assert!(app.writing_markdown(&ctx));
        frame(&ctx, &mut app, vec![egui::Event::Text("!".into())]);
        let text = app.explorer[&0].docs[0].text();
        assert_eq!(text, "# Intro\n\n**Hél!lo**");
        Ok(())
    }

    #[test]
    fn a_selection_in_a_code_block_has_all_of_an_emoji() -> Result<()> {
        for emoji in ["👍🏽", "⚠️", "🏴󠁧󠁢󠁥󠁮󠁧󠁿"] {
            let line = format!("Ship {emoji} now");
            let (_dir, _, mut app, ctx) = setup(&format!("```\n{line}\n```"))?;
            frame(&ctx, &mut app, vec![]);
            let out = frame(&ctx, &mut app, vec![]);
            let text = out.shapes.iter().find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text() == line => Some(t),
                _ => None,
            });
            let text = text.context("no code")?;
            let edge = |chars| {
                let caret = egui::text::CCursor::new(chars);
                text.pos + text.galley.pos_from_cursor(caret).center().to_vec2()
            };
            let start = edge(0) + vec2(0.5, 0.);
            let end = edge(5).lerp(edge(5 + emoji.chars().count()), 0.9);
            let button = |pos, pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            };
            for events in [
                vec![egui::Event::PointerMoved(start)],
                vec![button(start, true)],
                vec![egui::Event::PointerMoved(start.lerp(end, 0.5))],
                vec![egui::Event::PointerMoved(end)],
                vec![button(end, false)],
            ] {
                frame(&ctx, &mut app, events);
            }
            let out = frame(&ctx, &mut app, vec![egui::Event::Copy]);
            let copied = out.platform_output.commands.iter().find_map(|c| match c {
                egui::OutputCommand::CopyText(text) => Some(text.as_str()),
                _ => None,
            });
            assert_eq!(copied, Some(&*format!("Ship {emoji}")));
        }
        Ok(())
    }

    #[test]
    fn preview_links_open_files_beside_the_document_instead_of_editing_it() -> Result<()> {
        let (_dir, path, mut app, ctx) = setup("")?;
        let docs = path.with_file_name("docs");
        std::fs::create_dir(&docs)?;
        std::fs::write(path.with_file_name("Next page.md"), "Wrong folder")?;
        std::fs::write(docs.join("Next page.md"), "")?;
        let guide = docs.join("Guide.md");
        std::fs::write(
            &guide,
            "[Next](Next%20page.md)\n\n[Mail](mailto:a@example.com)",
        )?;
        let roots = app.desk.session().folders.clone();
        app.explorer.get_mut(&0).unwrap().docs[0] = Document::open(guide.clone(), &roots)?;
        frame(&ctx, &mut app, vec![]);
        let out = frame(&ctx, &mut app, vec![]);
        let out = click(&ctx, &mut app, find(&out, "Mail"));
        assert!(
            app.notice.contains("Only workspace files"),
            "{}",
            app.notice
        );
        click(&ctx, &mut app, find(&out, "Next"));
        assert!(app.explorer[&0].pages[&guide].view == View::Preview);
        wait_while(&ctx, &mut app, |app| app.explorer[&0].docs.len() < 2);
        let ex = &app.explorer[&0];
        assert_eq!(
            (ex.active, &ex.docs[1].path),
            (Some(1), &docs.join("Next page.md"))
        );
        Ok(())
    }

    #[test]
    fn outline_and_anchor_links_scroll_the_preview_to_their_heading() -> Result<()> {
        let filler = "Some text.\n\n".repeat(60);
        let source =
            format!("# Menu\n\n[Go](#fresh-tea)\n\n{filler}## Fresh tea\n\nGreen\n\n{filler}");
        for name in ["Fresh tea", "Go"] {
            let (_dir, path, mut app, ctx) = setup(&source)?;
            let draw = |app: &mut App| render(&ctx, app, vec![], 1050.);
            draw(&mut app);
            let out = draw(&mut app);
            tap(&ctx, &mut app, find(&out, name), 1050.);
            for _ in 0..60 {
                draw(&mut app);
            }
            find(&draw(&mut app), "Green");
            assert!(app.explorer[&0].pages[&path].view == View::Preview);
        }
        Ok(())
    }

    #[test]
    fn list_items_keep_their_text_and_marker_beside_blocks() -> Result<()> {
        let source = "1. Sizes:\n   | Cup | Pot |\n   | --- | --- |\n   | 2 | 8 |";
        let (_dir, _, mut app, ctx) = setup(source)?;
        frame(&ctx, &mut app, vec![]);
        let out = frame(&ctx, &mut app, vec![]);
        let text = find(&out, "Sizes:");
        assert!((find(&out, "1.").y - text.y).abs() < 6.);
        assert!(find(&out, "Edit table").y > text.y);
        assert!(find(&out, "Cup").y > text.y);
        Ok(())
    }

    #[test]
    fn list_items_that_start_with_a_block_show_their_marker() -> Result<()> {
        let source = "1. ```sh\n   make\n   ```\n2. > Wait\n\n-\n\nAfter";
        let (_dir, _, mut app, ctx) = setup(source)?;
        frame(&ctx, &mut app, vec![]);
        let out = frame(&ctx, &mut app, vec![]);
        assert!(find(&out, "1.").y < find(&out, "make").y);
        assert!((find(&out, "2.").y - find(&out, "Wait").y).abs() < 6.);
        // The marker of an empty item must not move to the next paragraph.
        let bullet = |s: &egui::epaint::ClippedShape| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == "•");
        assert!(!out.shapes.iter().any(bullet));
        Ok(())
    }

    #[test]
    fn copied_code_leaves_out_the_line_break_before_its_fence() -> Result<()> {
        // With it, a terminal could run a pasted command at once.
        let (_dir, _, mut app, ctx) = setup("```sh\nmake clean\n```")?;
        frame(&ctx, &mut app, vec![]);
        let out = frame(&ctx, &mut app, vec![]);
        let out = tap(&ctx, &mut app, find(&out, "Copy"), 270.);
        let copied = out.platform_output.commands.iter().find_map(|c| match c {
            egui::OutputCommand::CopyText(text) => Some(text.as_str()),
            _ => None,
        });
        assert_eq!(copied, Some("make clean"));
        Ok(())
    }

    #[test]
    fn wide_markdown_keeps_headings_beside_preview_and_write() -> Result<()> {
        let (_dir, path, mut app, ctx) = setup("# Cart totals\n\n## Checkout\n\nBody text")?;
        let draw = |app: &mut App| render(&ctx, app, vec![], 1050.);
        draw(&mut app);
        let preview = draw(&mut app);
        assert!(find(&preview, "On this page").x < 210.);
        assert!(find(&preview, "Body text").x > 210.);
        let pages = app
            .explorer
            .get_mut(&0)
            .unwrap()
            .pages
            .get_mut(&path)
            .unwrap();
        pages.view = View::Write;
        let write = draw(&mut app);
        assert!(find(&write, "On this page").x < 210.);
        assert!(find(&write, "Link").x > 210.);
        let narrow = frame(&ctx, &mut app, vec![]);
        assert!(!narrow.shapes.iter().any(
            |s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == "On this page")
        ));
        Ok(())
    }

    #[test]
    fn split_updates_inline_and_scrolls_from_either_side() -> Result<()> {
        let source = (0..60)
            .map(|i| format!("## Chapter {i}\n\nSome **bold** text.\n\n"))
            .collect::<String>();
        let (_dir, path, mut app, ctx) = setup(&source)?;
        let draw = |app: &mut App, events| render(&ctx, app, events, 940.);
        draw(&mut app, vec![]);
        let pos = find(&draw(&mut app, vec![]), "Split");
        tap(&ctx, &mut app, pos, 940.);
        let out = draw(&mut app, vec![]);
        assert!(app.explorer[&0].pages[&path].view == View::Source);
        assert!(find(&out, "Chapter 0").x > 470.);
        let offset = |app: &App| app.explorer[&0].pages[&path].sync.last;
        let wheel = |x| {
            vec![
                egui::Event::PointerMoved(egui::pos2(x, 285.)),
                egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: vec2(0., -180.),
                    modifiers: Default::default(),
                },
            ]
        };
        for x in [220., 720.] {
            let prev = offset(&app);
            draw(&mut app, wheel(x));
            for _ in 0..35 {
                draw(&mut app, vec![]);
            }
            let now = offset(&app);
            assert!(
                now[0] > prev[0] + 30. && now[1] > prev[1] + 30.,
                "{x}: {prev:?} to {now:?}"
            );
        }
        draw(&mut app, vec![press(Key::A, egui::Modifiers::COMMAND)]);
        draw(&mut app, vec![egui::Event::Paste("# Edited".into())]);
        // Releasing V must not look for an image as well.
        let release = egui::Event::Key {
            key: Key::V,
            physical_key: None,
            pressed: false,
            repeat: false,
            modifiers: egui::Modifiers::COMMAND,
        };
        let out = draw(&mut app, vec![release]);
        assert_eq!(app.explorer[&0].docs[0].text(), "# Edited");
        assert!(app.explorer[&0].pages[&path].paste.is_none());
        assert!(find(&out, "Edited").x > 470.);
        Ok(())
    }

    #[test]
    fn typing_continues_after_a_paste_that_splits_the_document_into_pages() -> Result<()> {
        let (_dir, path, mut app, ctx) = setup("Before\nAfter")?;
        frame(&ctx, &mut app, vec![]);
        let out = frame(&ctx, &mut app, vec![]);
        click(&ctx, &mut app, find(&out, "Source"));
        frame(
            &ctx,
            &mut app,
            vec![press(Key::Home, egui::Modifiers::NONE)],
        );
        let log = "é a log line\n".repeat(12_000);
        frame(&ctx, &mut app, vec![egui::Event::Paste(log.clone())]);
        assert!(app.explorer[&0].pages[&path].multiple());
        frame(&ctx, &mut app, vec![]);
        frame(&ctx, &mut app, vec![egui::Event::Text("Next: ".into())]);
        let text = app.explorer[&0].docs[0].text().replacen(&log, "<log>", 1);
        assert_eq!(text, "Before\n<log>Next: After");
        Ok(())
    }

    #[test]
    fn png_paste_replaces_unicode_selection_and_is_undoable() -> Result<()> {
        let original = "✓ replace me";
        let (_dir, path, mut app, ctx) = setup(original)?;
        frame(&ctx, &mut app, vec![]);
        let out = frame(&ctx, &mut app, vec![]);
        click(&ctx, &mut app, find(&out, "Write"));
        let pages = app
            .explorer
            .get_mut(&0)
            .unwrap()
            .pages
            .get_mut(&path)
            .unwrap();
        let id = pages.edit_id(0, &path);
        let mut state = TextEdit::load_state(&ctx, id).unwrap();
        state
            .cursor
            .set_char_range(Some(egui::text::CCursorRange::two(
                egui::text::CCursor::new(2),
                egui::text::CCursor::new(original.chars().count()),
            )));
        state.store(&ctx, id);
        pages.paste = Some(Paste::start(
            &ctx,
            id,
            original,
            &path,
            &app.desk.session().folders,
            || Ok(image::RgbaImage::new(18, 12)),
        ));
        wait_while(&ctx, &mut app, |app| {
            app.explorer[&0].pages[&path].paste.is_some()
        });
        let text = app.explorer[&0].docs[0].text();
        let filename = text
            .strip_prefix("✓ ![Image](")
            .unwrap()
            .strip_suffix(')')
            .unwrap();
        let png = path.parent().unwrap().join(filename);
        assert_eq!(media::load(&png)?.dimensions(), (18, 12));
        assert_eq!(std::fs::read_to_string(path)?, original);
        frame(
            &ctx,
            &mut app,
            vec![press(Key::Z, egui::Modifiers::COMMAND)],
        );
        assert_eq!(app.explorer[&0].docs[0].text(), original);
        assert!(png.is_file());
        Ok(())
    }

    #[test]
    fn a_move_in_progress_cannot_start_a_new_image_write_in_the_old_folder() -> Result<()> {
        let (_dir, path, mut app, ctx) = setup("Picture")?;
        frame(&ctx, &mut app, vec![]);
        let out = frame(&ctx, &mut app, vec![]);
        click(&ctx, &mut app, find(&out, "Write"));
        app.keeping = path
            .parent()
            .map(|p| crate::ui::loose::Moving::new(p, &p.with_file_name("shop")));
        let out = frame(&ctx, &mut app, vec![]);
        click(&ctx, &mut app, find(&out, "Paste image"));
        assert!(app.notice.contains("moved"), "{}", app.notice);
        assert!(app.explorer[&0].pages[&path].paste.is_none());
        assert_eq!(app.explorer[&0].docs[0].text(), "Picture");
        Ok(())
    }

    #[test]
    fn a_paste_in_progress_belongs_to_the_open_file_even_before_its_text_changes() -> Result<()> {
        let (_dir, path, mut app, ctx) = setup("Picture")?;
        frame(&ctx, &mut app, vec![]);
        app.can_switch_checkout()?;
        let (send, wait) = mpsc::channel();
        let ex = app.explorer.get_mut(&0).unwrap();
        let pages = ex.pages.get_mut(&path).unwrap();
        pages.paste = Some(Paste::start(
            &ctx,
            pages.edit_id(0, &path),
            ex.docs[0].text(),
            &path,
            &app.desk.session().folders,
            move || Ok(wait.recv()?),
        ));
        assert!(!ex.docs[0].dirty());
        let root = path.parent().unwrap();
        app.remove_folder(&ctx, root);
        assert_eq!(app.desk.session().folders, [root]);
        assert!(app.dirty());
        assert!(app.can_switch_checkout().is_err());
        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| app.editor(ui, true, true));
        });
        assert_eq!(app.explorer[&0].close_dirty, Some(0));
        send.send(image::RgbaImage::new(2, 2))?;
        wait_while(&ctx, &mut app, |app| {
            app.explorer[&0].pages[&path].paste.is_some()
        });
        assert!(app.explorer[&0].docs[0].text().contains("![Image](image-"));
        assert_eq!(std::fs::read_to_string(path)?, "Picture");
        Ok(())
    }

    #[test]
    fn saving_waits_for_a_pasted_image_and_typing_wins_over_it() -> Result<()> {
        let (_dir, path, mut app, ctx) = setup("")?;
        frame(&ctx, &mut app, vec![]);
        let out = frame(&ctx, &mut app, vec![]);
        click(&ctx, &mut app, find(&out, "Start writing"));
        frame(&ctx, &mut app, vec![egui::Event::Text("Menu ".into())]);
        // The image arrives once the test sends for it.
        let paste = |app: &mut App| {
            let (send, wait) = mpsc::channel();
            let ex = app.explorer.get_mut(&0).unwrap();
            let pages = ex.pages.get_mut(&path).unwrap();
            pages.paste = Some(Paste::start(
                &ctx,
                pages.edit_id(0, &path),
                ex.docs[0].text(),
                &path,
                &app.desk.session().folders,
                move || Ok(wait.recv()?),
            ));
            send
        };
        let pasting = |app: &App| app.explorer[&0].pages[&path].paste.is_some();
        let image = image::RgbaImage::new(2, 2);
        let send = paste(&mut app);
        frame(
            &ctx,
            &mut app,
            vec![press(Key::S, egui::Modifiers::COMMAND)],
        );
        assert!(app.explorer[&0].saving.is_empty());
        send.send(image.clone())?;
        wait_while(&ctx, &mut app, |app| {
            pasting(app) || !app.explorer[&0].saving.is_empty()
        });
        let saved = std::fs::read_to_string(&path)?;
        assert!(saved.starts_with("Menu ![Image](image-"), "{saved}");

        let send = paste(&mut app);
        frame(&ctx, &mut app, vec![egui::Event::Text("!".into())]);
        send.send(image)?;
        wait_while(&ctx, &mut app, pasting);
        assert!(app.notice.contains("Document changed"), "{}", app.notice);
        assert_eq!(app.explorer[&0].docs[0].text(), format!("{saved}!"));
        Ok(())
    }

    #[test]
    fn closing_waits_for_a_pasted_image_and_undo_takes_it_back() -> Result<()> {
        for held in [egui::Modifiers::MAC_CMD, egui::Modifiers::CTRL] {
            let held = held | egui::Modifiers::COMMAND;
            let (_dir, path, mut app, ctx) = setup("Menu ")?;
            app.setup.next_poll = Instant::now() + Duration::from_secs(3600);
            // The whole window, where the shortcuts are.
            let window = |app: &mut App, events: Vec<egui::Event>| {
                let mut input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        vec2(1240., 800.),
                    )),
                    events,
                    ..Default::default()
                };
                eframe::App::raw_input_hook(app, &ctx, &mut input);
                ctx.run(input, |ctx| app.render(ctx))
            };
            // Down and up again, or egui takes the next press for a key that repeats.
            let close = || {
                let mut up = press(Key::W, held);
                if let egui::Event::Key { pressed, .. } = &mut up {
                    *pressed = false;
                }
                vec![press(Key::W, held), up]
            };
            window(&mut app, vec![]);
            let ex = app.explorer.get_mut(&0).unwrap();
            let pages = ex.pages.get_mut(&path).unwrap();
            pages.view = View::Write;
            pages.return_to_text = true;
            // The image arrives once the test sends for it.
            let (send, wait) = mpsc::channel();
            pages.paste = Some(Paste::start(
                &ctx,
                pages.edit_id(0, &path),
                ex.docs[0].text(),
                &path,
                &app.desk.session().folders,
                move || Ok(wait.recv()?),
            ));
            window(&mut app, close());
            find(&window(&mut app, vec![]), "Unsaved changes");
            send.send(image::RgbaImage::new(2, 2))?;
            // Each of these frames closes the file, also the one in which the link comes.
            let deadline = Instant::now() + Duration::from_secs(60);
            while app.explorer[&0].pages[&path].paste.is_some() {
                assert!(Instant::now() < deadline);
                std::thread::sleep(Duration::from_millis(5));
                window(&mut app, close());
            }
            let text = app.explorer[&0].docs[0].text();
            assert!(text.starts_with("Menu ![Image](image-"), "{text}");
            find(&window(&mut app, vec![]), "Unsaved changes");
            window(&mut app, [vec![press(Key::Z, held)], close()].concat());
            assert!(app.explorer[&0].docs.is_empty());
            assert_eq!(std::fs::read_to_string(path)?, "Menu ");
        }
        Ok(())
    }

    #[test]
    fn grid_menus_align_and_remove_only_the_chosen_row_or_column() -> Result<()> {
        let source = "| A | B |\n| --- | --- |\n| 1 | 2 |\n| 3 | 4 |\n| 5 | 6 |";
        let (_dir, _, mut app, ctx) = setup(source)?;
        ctx.enable_accesskit();
        let text = |app: &App| app.explorer[&0].docs[0].text().to_owned();
        let key = |key| press(key, egui::Modifiers::COMMAND);
        frame(&ctx, &mut app, vec![]);
        let out = frame(&ctx, &mut app, vec![]);
        let out = click(&ctx, &mut app, find(&out, "Edit table"));
        let menu = click(&ctx, &mut app, find(&out, "Default"));
        let out = click(&ctx, &mut app, find(&menu, "Center"));
        assert_eq!(
            text(&app),
            source.replacen("| --- |", "| :---: |", 1),
            "the first column"
        );
        click(&ctx, &mut app, find(&out, "3"));
        frame(&ctx, &mut app, vec![key(Key::A)]);
        frame(&ctx, &mut app, vec![egui::Event::Text("Tea".into())]);
        let out = click(&ctx, &mut app, named(&out, "Remove row")[1]);
        let rest = "| A | B |\n| :---: | --- |\n| 1 | 2 |\n| 5 | 6 |";
        assert_eq!(text(&app), rest);
        // Undo in the row that moved up must not bring back the removed cell.
        click(&ctx, &mut app, find(&out, "5"));
        frame(&ctx, &mut app, vec![key(Key::Z)]);
        let out = frame(&ctx, &mut app, vec![]);
        assert_eq!(text(&app), rest);
        click(&ctx, &mut app, named(&out, "Remove column")[0]);
        assert_eq!(text(&app), "| B |\n| --- |\n| 2 |\n| 6 |");
        Ok(())
    }

    #[test]
    fn a_new_row_or_column_scrolls_into_view_in_a_large_grid() -> Result<()> {
        let source = format!("| A | B |\n| --- | --- |\n{}", "| 1 | 2 |\n".repeat(40));
        let (_dir, _, mut app, ctx) = setup(&source)?;
        ctx.enable_accesskit();
        frame(&ctx, &mut app, vec![]);
        let out = frame(&ctx, &mut app, vec![]);
        let out = click(&ctx, &mut app, find(&out, "Edit table"));
        for (button, cell) in [
            ("+ Row", "Row 42, column 1"),
            ("+ Column", "Row 42, column 3"),
        ] {
            click(&ctx, &mut app, find(&out, button));
            for _ in 0..60 {
                frame(&ctx, &mut app, vec![]);
            }
            let out = frame(&ctx, &mut app, vec![]);
            let at = named(&out, cell);
            assert!(at.len() == 1 && at[0].x < 270. && at[0].y < 600., "{at:?}");
        }
        Ok(())
    }

    #[test]
    fn outline_grid_and_keyboard_actions_update_the_same_document() -> Result<()> {
        let source = "# First\n\n| Foo | Bar |\n| --- | --- |\n| 1 | 2 |\n\n## Next\n\n- parent";
        let (_dir, path, mut app, ctx) = setup(source)?;
        let key = |key| press(key, egui::Modifiers::COMMAND);
        frame(&ctx, &mut app, vec![]);
        let out = frame(&ctx, &mut app, vec![]);
        let out = click(&ctx, &mut app, find(&out, "Edit table"));
        assert!(!app.explorer[&0].docs[0].dirty());
        click(&ctx, &mut app, find(&out, "Foo"));
        frame(&ctx, &mut app, vec![key(Key::A)]);
        let out = frame(&ctx, &mut app, vec![egui::Event::Text("🌲|A".into())]);
        assert!(app.explorer[&0].docs[0].text().contains("🌲\\|A"));
        let out = click(&ctx, &mut app, find(&out, "+ Row"));
        assert!(app.explorer[&0].docs[0].text().contains("|  |  |"));
        let out = click(&ctx, &mut app, find(&out, "+ Column"));
        assert!(app.explorer[&0].docs[0].text().contains("|  |  |  |"));
        click(&ctx, &mut app, find(&out, "Done"));
        frame(&ctx, &mut app, vec![key(Key::Z)]);
        assert_eq!(app.explorer[&0].docs[0].text(), source);

        let out = frame(&ctx, &mut app, vec![]);
        let out = click(&ctx, &mut app, find(&out, "Outline"));
        click(&ctx, &mut app, find(&out, "Next"));
        let id = app.explorer[&0].pages[&path].edit_id(0, &path);
        let cursor = TextEdit::load_state(&ctx, id)
            .unwrap()
            .cursor
            .char_range()
            .unwrap();
        assert_eq!(cursor.primary.index, source.find("## Next").unwrap());
        assert!(app.writing_markdown(&ctx));
        frame(&ctx, &mut app, vec![key(Key::A)]);
        frame(&ctx, &mut app, vec![egui::Event::Text("- paren".into())]);
        frame(
            &ctx,
            &mut app,
            vec![
                egui::Event::Text("t".into()),
                press(Key::Enter, egui::Modifiers::NONE),
            ],
        );
        assert_eq!(app.explorer[&0].docs[0].text(), "- parent\n- ");
        frame(&ctx, &mut app, vec![press(Key::Tab, egui::Modifiers::NONE)]);
        assert_eq!(app.explorer[&0].docs[0].text(), "- parent\n  - ");
        frame(
            &ctx,
            &mut app,
            vec![press(Key::Tab, egui::Modifiers::SHIFT)],
        );
        assert_eq!(app.explorer[&0].docs[0].text(), "- parent\n- ");
        frame(
            &ctx,
            &mut app,
            vec![press(Key::Enter, egui::Modifiers::NONE)],
        );
        assert_eq!(app.explorer[&0].docs[0].text(), "- parent\n");
        assert_eq!(std::fs::read_to_string(path)?, source);
        Ok(())
    }

    #[test]
    fn list_keys_need_focus_and_keep_their_order_and_undo_steps() -> Result<()> {
        let (_dir, path, mut app, ctx) = setup("- Tea")?;
        let text = |app: &App| app.explorer[&0].docs[0].text().to_owned();
        frame(&ctx, &mut app, vec![]);
        let out = frame(&ctx, &mut app, vec![]);
        click(&ctx, &mut app, find(&out, "Write"));
        let id = app.explorer[&0].pages[&path].edit_id(0, &path);
        // Enter and Tab pressed in the chat belong to the chat.
        ctx.memory_mut(|m| m.surrender_focus(id));
        for key in [Key::Enter, Key::Tab] {
            frame(&ctx, &mut app, vec![press(key, egui::Modifiers::NONE)]);
        }
        assert_eq!(text(&app), "- Tea");
        ctx.memory_mut(|m| m.request_focus(id));
        frame(&ctx, &mut app, vec![]);
        let enter = press(Key::Enter, egui::Modifiers::NONE);
        let paste = egui::Event::Paste(" and milk".into());
        frame(&ctx, &mut app, vec![paste, enter]);
        assert_eq!(text(&app), "- Tea and milk\n");
        // Undo takes back the marks but not the words typed just before.
        frame(&ctx, &mut app, vec![egui::Event::Text("Hot".into())]);
        for (key, expected) in [
            (Key::B, "- Tea and milk\nHot**bold**"),
            (Key::Z, "- Tea and milk\nHot"),
        ] {
            frame(&ctx, &mut app, vec![press(key, egui::Modifiers::COMMAND)]);
            assert_eq!(text(&app), expected);
        }
        Ok(())
    }

    #[test]
    fn markdown_actions_stay_separate_after_editing_in_a_narrow_pane() -> Result<()> {
        let (_dir, _, mut app, ctx) = setup("# Draft")?;
        frame(&ctx, &mut app, vec![]);
        let out = frame(&ctx, &mut app, vec![]);
        let out = click(&ctx, &mut app, find(&out, "Source"));
        let outline = find(&out, "Outline");
        app.explorer.get_mut(&0).unwrap().docs[0].edit(|text| text.push('!'));
        let out = frame(&ctx, &mut app, vec![]);
        assert_eq!(find(&out, "Outline"), outline);
        for width in [245., 270., 320., 340., 400., 430., 470., 500., 920.] {
            let out = render(&ctx, &mut app, vec![], width);
            let mut controls = Vec::new();
            for s in &out.shapes {
                if let egui::Shape::Text(t) = &s.shape
                    && matches!(
                        t.galley.text(),
                        "Preview"
                            | "Source"
                            | "Write"
                            | "Wrap"
                            | "Save"
                            | "Outline"
                            | "Split"
                            | "Paste image"
                    )
                {
                    let rect = t.galley.rect.translate(t.pos.to_vec2());
                    assert!(
                        s.clip_rect.contains_rect(rect),
                        "Clipped {} at {width}",
                        t.galley.text()
                    );
                    for (name, other) in &controls {
                        assert!(
                            !rect.expand(6.).intersects(*other),
                            "{} overlaps {name} at {width}",
                            t.galley.text()
                        );
                    }
                    controls.push((t.galley.text(), rect));
                }
            }
            for name in ["Preview", "Write", "Source", "Outline", "Save"] {
                find(&out, name);
            }
        }
        Ok(())
    }

    #[test]
    fn narrow_mode_switch_keeps_edits_and_jumps_reveal_source() -> Result<()> {
        for name in ["README.MD", "Guide.markdown", "notes.mdx"] {
            assert_eq!(kind(Path::new(name)), "Markdown");
        }
        let source = "# Guide\n\n- **Bold** and *italic*\n\n> Review\n\n| Foo | Bar |\n| --- | --- |\n| 1 | 2 |\n\n```rs\nlet a = 1;\n```\n\n![example](https://example.invalid/test.png)\n\n";
        let (_dir, path, mut app, ctx) = setup(source)?;
        frame(&ctx, &mut app, vec![]);
        let out = frame(&ctx, &mut app, vec![]);
        for name in [
            "Guide",
            "Bold and italic",
            "Review",
            "Foo",
            "Bar",
            "let a = 1;",
            "Image · example",
        ] {
            find(&out, name);
        }
        assert!(out.platform_output.commands.is_empty());
        let out = click(&ctx, &mut app, find(&out, "Write"));
        assert!(app.writing_markdown(&ctx));
        assert!(!app.explorer[&0].docs[0].dirty());
        for name in [
            "B", "I", "S", "<>", "Link", "Table", "H1", "H2", "H3", "• List", "1. List", "Quote",
        ] {
            find(&out, name);
        }
        let key = |key| press(key, egui::Modifiers::COMMAND);
        click(&ctx, &mut app, find(&out, "B"));
        let out = frame(&ctx, &mut app, vec![egui::Event::Text("文🌲".into())]);
        assert_eq!(app.explorer[&0].docs[0].text(), format!("{source}**文🌲**"));
        let out = click(&ctx, &mut app, find(&out, "Source"));
        find(&out, "Save");
        frame(&ctx, &mut app, vec![key(Key::Z)]);
        assert_eq!(app.explorer[&0].docs[0].text(), format!("{source}**bold**"));
        frame(&ctx, &mut app, vec![key(Key::Z)]);
        assert!(!app.explorer[&0].docs[0].dirty());
        let out = frame(&ctx, &mut app, vec![]);
        click(&ctx, &mut app, find(&out, "Write"));
        frame(&ctx, &mut app, vec![key(Key::I)]);
        assert_eq!(app.explorer[&0].docs[0].text(), format!("{source}*italic*"));
        let out = frame(&ctx, &mut app, vec![key(Key::Z)]);
        assert!(!app.explorer[&0].docs[0].dirty());
        click(&ctx, &mut app, find(&out, "Source"));
        let out = frame(&ctx, &mut app, vec![egui::Event::Text("# Draft".into())]);
        let out = click(&ctx, &mut app, find(&out, "Preview"));
        find(&out, "Draft");
        find(&out, "Save");
        assert_eq!(std::fs::read_to_string(&path)?, source);
        let ex = app.explorer.get_mut(&0).unwrap();
        assert!(ex.docs[0].dirty() && ex.pages[&path].view == View::Preview);
        ex.jump = Some(crate::locations::Location {
            path: path.clone(),
            line: 1,
            column: 1,
        });
        frame(&ctx, &mut app, vec![]);
        assert!(app.explorer[&0].pages[&path].view == View::Source);
        let out = frame(&ctx, &mut app, vec![]);
        click(&ctx, &mut app, find(&out, "Write"));
        frame(&ctx, &mut app, vec![key(Key::B)]);
        let out = frame(&ctx, &mut app, vec![egui::Event::Text("🌲".into())]);
        click(&ctx, &mut app, find(&out, "Save"));
        wait_while(&ctx, &mut app, |app| !app.explorer[&0].saving.is_empty());
        assert!(!app.explorer[&0].docs[0].dirty());
        assert_eq!(
            std::fs::read_to_string(&path)?,
            format!("**🌲**{source}# Draft")
        );
        Ok(())
    }
}
