//! Markdown stays in egui. HTML is inert, images are represented by their
//! alt text, and only an explicit click may follow a link.
use super::*;
use pulldown_cmark::{CodeBlockKind, Event, Options, Parser, Tag, TagEnd};

pub(super) fn follow(app: &mut App, ctx: &Context, source: &Path, target: &str) {
    #[cfg(any(windows, target_os = "macos"))]
    if let Ok(url) = url::Url::parse(target)
        && matches!(url.scheme(), "http" | "https")
        && url.has_host()
        && url.username().is_empty()
        && url.password().is_none()
        && target.len() <= 4096
        && !target.chars().any(char::is_control)
    {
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

pub(super) fn show(ui: &mut Ui, id: impl std::hash::Hash, source: &str) -> Option<String> {
    let mut page = Page::default();
    ScrollArea::vertical()
        .id_salt(("markdown", id))
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let side = ((ui.available_width() - 780.) / 2.).clamp(14., 125.) as i8;
            Frame::new()
                .inner_margin(egui::Margin::symmetric(side, 16))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.spacing_mut().item_spacing.y = 0.;
                    if source.trim().is_empty() {
                        ui.label(label("Choose Edit to start writing."));
                    }
                    let options = Options::ENABLE_STRIKETHROUGH
                        | Options::ENABLE_TABLES
                        | Options::ENABLE_TASKLISTS;
                    for event in Parser::new_ext(source, options) {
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
    page.link
}

#[derive(Default)]
struct Line {
    job: LayoutJob,
    links: Vec<(std::ops::Range<usize>, String)>,
}

impl Line {
    fn draw(mut self, ui: &mut Ui, width: f32, clicked: &mut Option<String>) {
        self.job.wrap.max_width = width.max(24.);
        let galley = ui.fonts_mut(|f| f.layout_job(self.job));
        let response = ui.add(egui::Label::new(galley.clone()).selectable(true));
        if self.links.is_empty() {
            return;
        }
        let Some(p) = response.hover_pos() else {
            return;
        };
        // Hit-test actual glyphs. A click in a wrapped row's empty margin
        // must not open the URL at the end of that row.
        let p = (p - response.rect.min).to_pos2();
        let mut offset = 0;
        for row in &galley.rows {
            if row.rect().contains(p) {
                let i = row.glyphs.partition_point(|g| g.max_x() < p.x - row.pos.x);
                if i < row.glyphs.len()
                    && let Some((byte, _)) = galley.text().char_indices().nth(offset + i)
                    && let Some((_, target)) =
                        self.links.iter().find(|(range, _)| range.contains(&byte))
                {
                    if response.clicked() {
                        *clicked = Some(target.clone());
                    }
                    response
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text(target);
                }
                break;
            }
            offset += row.glyphs.len() + usize::from(row.ends_with_newline);
        }
    }
}

#[derive(Default)]
struct Page {
    line: Line,
    heading: usize,
    headings: Vec<(String, egui::Rect)>,
    quote: usize,
    lists: Vec<Option<u64>>,
    marker: String,
    code: Option<String>,
    strong: usize,
    italic: usize,
    strike: usize,
    target: Option<(usize, String)>,
    table: Vec<Vec<Line>>,
    link: Option<String>,
}

impl Page {
    fn span(&mut self, text: &str, mono: bool) {
        let linked = self.target.is_some();
        let size = [14.5, 26., 22., 19., 17., 16., 15.][self.heading];
        let strong = self.heading != 0 || self.strong > 0 || self.table.len() == 1;
        let font_id = if mono {
            FontId::monospace(13.)
        } else if strong {
            FontId::new(size, bold())
        } else {
            FontId::proportional(size)
        };
        let color = if linked {
            colors().blue
        } else if mono {
            colors().warn
        } else if self.quote > 0 {
            colors().muted
        } else {
            colors().fg
        };
        self.line.job.append(
            text,
            0.,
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
                    Stroke::new(0.75_f32, colors().blue)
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
            },
        );
    }

    fn event(&mut self, ui: &mut Ui, event: Event<'_>) {
        match event {
            Event::Start(Tag::Heading { level, .. }) => self.heading = level as usize,
            Event::Start(Tag::BlockQuote(_)) => {
                self.flush(ui);
                self.quote += 1;
            }
            Event::End(TagEnd::BlockQuote(_)) => {
                self.flush(ui);
                self.quote -= 1;
            }
            Event::Start(Tag::List(start)) => {
                self.flush(ui);
                self.lists.push(start);
            }
            Event::End(TagEnd::List(_)) => {
                self.lists.pop();
                if self.lists.is_empty() {
                    ui.add_space(7.);
                }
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
                self.flush(ui);
                self.code = Some(match kind {
                    CodeBlockKind::Fenced(language) => {
                        chrome::short(language.split_whitespace().next().unwrap_or("Code"), 24)
                    }
                    CodeBlockKind::Indented => "Code".into(),
                });
            }
            Event::Start(Tag::Link { dest_url, .. }) => {
                self.target = Some((self.line.job.text.len(), dest_url.into_string()))
            }
            Event::End(TagEnd::Link) => {
                if let Some((start, url)) = self.target.take() {
                    self.line.links.push((start..self.line.job.text.len(), url));
                }
            }
            Event::Start(Tag::Image { .. }) => self.span("Image · ", false),
            Event::Start(Tag::TableHead | Tag::TableRow) => self.table.push(Vec::new()),
            Event::End(TagEnd::TableCell) => {
                if let Some(row) = self.table.last_mut() {
                    row.push(std::mem::take(&mut self.line));
                }
            }
            Event::End(TagEnd::Table) => self.draw_table(ui),
            Event::Text(text) if self.code.is_some() => self.line.job.text.push_str(&text),
            Event::Text(text) => self.span(&text, false),
            Event::Code(text) | Event::Html(text) | Event::InlineHtml(text) => {
                self.span(&text, true)
            }
            Event::SoftBreak => self.span(" ", false),
            Event::HardBreak => self.span("\n", false),
            Event::Rule => {
                self.flush(ui);
                ui.separator();
                ui.add_space(8.);
            }
            Event::End(
                TagEnd::Paragraph
                | TagEnd::Heading(_)
                | TagEnd::Item
                | TagEnd::CodeBlock
                | TagEnd::HtmlBlock,
            ) => self.flush(ui),
            _ => {}
        }
    }

    fn flush(&mut self, ui: &mut Ui) {
        let line = std::mem::take(&mut self.line);
        let marker = std::mem::take(&mut self.marker);
        let heading = std::mem::take(&mut self.heading);
        if line.job.text.is_empty() && self.code.is_none() {
            return;
        }
        let depth = (self.lists.len().min(5) * 21 + self.quote.min(2) * 14) as i8;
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
                if let Some(language) = self.code.take() {
                    Frame::new()
                        .fill(colors().code_bg)
                        .stroke(Stroke::new(1_f32, colors().edge))
                        .corner_radius(7)
                        .inner_margin(10)
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                ui.label(label(language).monospace());
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if ui.small_button("Copy").clicked() {
                                            ui.ctx().copy_text(line.job.text.clone());
                                        }
                                    },
                                );
                            });
                            ui.add_space(6.);
                            ui.add(
                                egui::Label::new(
                                    RichText::new(line.job.text.trim_end_matches('\n'))
                                        .monospace()
                                        .color(colors().fg),
                                )
                                .wrap()
                                .selectable(true),
                            );
                        });
                } else {
                    let width = ui.available_width();
                    line.draw(ui, width, &mut self.link);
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
        if self.quote > 0 {
            ui.painter().vline(
                r.left() + 2.,
                r.y_range(),
                Stroke::new(2.5f32, colors().blue),
            );
        }
        if !marker.is_empty() {
            ui.painter().text(
                r.min + vec2(depth as f32 - 7., 11.),
                Align2::RIGHT_CENTER,
                marker,
                FontId::proportional(14.),
                colors().blue,
            );
        }
        ui.add_space(if self.lists.is_empty() { 10. } else { 4. });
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
                ScrollArea::horizontal().id_salt(id).show(ui, |ui| {
                    egui::Grid::new(("table", id))
                        .num_columns(n)
                        .min_col_width(width)
                        .striped(true)
                        .spacing(vec2(16., 10.))
                        .show(ui, |ui| {
                            for row in rows {
                                for cell in row {
                                    cell.draw(ui, width, &mut self.link);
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

    #[test]
    fn narrow_mode_switch_keeps_edits_and_jumps_reveal_source() -> Result<()> {
        for name in ["README.MD", "Guide.markdown", "notes.mdx"] {
            assert_eq!(kind(Path::new(name)), "Markdown");
        }
        let dir = tempfile::tempdir()?;
        let root = model::normalise(dir.path())?;
        let path = root.join("Guide.md");
        let source = "# Guide\n\n- **Bold** and *italic*\n\n> Review\n\n| Foo | Bar |\n| --- | --- |\n| 1 | 2 |\n\n```rs\nlet a = 1;\n```\n\n![example](https://example.invalid/test.png)\n\n";
        std::fs::write(&path, source)?;
        let (store, desk) = Store::open(root.join("state"))?;
        let mut app = App::new(store, desk);
        let ex = app.explorer.entry(0).or_default();
        ex.docs.push(Document::open(path.clone(), &[root])?);
        ex.active = Some(0);
        let ctx = Context::default();
        configure(&ctx);
        let frame = |app: &mut App, events| {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    vec2(270., 600.),
                )),
                events,
                ..Default::default()
            };
            ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| app.editor(ui, true));
            })
        };
        let click = |app: &mut App, pos| {
            for pressed in [true, false] {
                frame(
                    app,
                    vec![
                        egui::Event::PointerMoved(pos),
                        egui::Event::PointerButton {
                            pos,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: Default::default(),
                        },
                    ],
                );
            }
            frame(app, vec![])
        };
        frame(&mut app, vec![]);
        let out = frame(&mut app, vec![]);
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
        click(&mut app, find(&out, "Edit"));
        let out = frame(&mut app, vec![egui::Event::Text("# Draft".into())]);
        let out = click(&mut app, find(&out, "Formatted"));
        find(&out, "Draft");
        find(&out, "Save");
        assert_eq!(std::fs::read_to_string(&path)?, source);
        let ex = app.explorer.get_mut(&0).unwrap();
        assert!(ex.docs[0].dirty() && !ex.pages[&path].editing);
        ex.jump = Some(crate::locations::Location {
            path: path.clone(),
            line: 1,
            column: 1,
        });
        frame(&mut app, vec![]);
        assert!(app.explorer[&0].pages[&path].editing);
        Ok(())
    }
}
