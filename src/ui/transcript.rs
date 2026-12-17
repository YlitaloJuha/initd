use super::*;
use crate::{locations::Location, model::Session};

enum Action {
    #[cfg(any(windows, target_os = "macos"))]
    Browse(String),
    Open(PathBuf),
    Jump(Location),
    Share(Provider, String),
    Discard,
    Accept(Provider),
}

impl App {
    pub(super) fn transcript(&mut self, ui: &mut Ui, ctx: &Context, duet: bool, margin: f32) {
        let index = self.desk.active;
        let mut action = None;
        let prefs = self.desk.appearance;
        let content_width = ui.available_width();
        let wide = margin >= 98. && ui.available_height() >= 175.;
        let mut area = ui.available_rect_before_wrap();
        if wide {
            // The gutter is inside the same scroll area as the messages.
            area.max.x += margin - 2.;
        } else if self.stack_counts() != (0, 0) && area.height() > 100. {
            let width = area.width().min(470.);
            let region = egui::Rect::from_min_size(
                area.right_top() + egui::vec2(-width, 4.),
                egui::vec2(width, 44.),
            );
            self.stack_cards(ui, region, false);
            area.min.y += 52.;
        }
        let mut viewport = ui.new_child(egui::UiBuilder::new().max_rect(area));
        viewport.set_clip_rect(area.intersect(ui.clip_rect()));
        let jump = self.stacks.jump.take();
        if let Some(n) = jump {
            let count = self.desk.session().history.len().saturating_sub(n);
            let show = self.show_history.entry(index).or_insert(60);
            *show = (*show).max(count);
        }
        let output = ScrollArea::vertical()
            .id_salt(("chat", index, duet))
            // A jump to a file can also load many earlier turns. Override
            // bottom-follow for this frame so it cannot undo the destination.
            .stick_to_bottom(!duet && jump.is_none())
            .animated(jump.is_none() && !prefs.reduce_motion)
            .auto_shrink([false, false])
            .show(&mut viewport, |ui| {
                ui.set_width(content_width.min(ui.available_width()));
                let style = ui.style_mut();
                style.text_styles.insert(
                    egui::TextStyle::Body,
                    egui::FontId::proportional(prefs.chat_size as f32),
                );
                style.text_styles.insert(
                    egui::TextStyle::Monospace,
                    egui::FontId::monospace(prefs.code_size as f32),
                );
                if !duet && self.desk.session().history.is_empty() {
                    self.welcome(ui, ctx);
                }
                let session = self.desk.session();
                if !duet {
                    self.stacks.reading = history(
                        ui,
                        session,
                        self.show_history.entry(index).or_insert(60),
                        &mut self.paint,
                        &self.tx,
                        &mut action,
                        jump,
                    );
                }
                if let Some(job) = self.jobs.get_mut(&index) {
                    if duet {
                        ui.label(title("Duet"));
                        if let Some(prompt) = session.history.iter().rev().find(|e| e.input) {
                            ui.add(egui::Label::new(&prompt.body).wrap());
                            macros(ui, prompt);
                        }
                        ui.add_space(6.);
                        if let Some(r) = &job.review {
                            if let Some(msg) = &job.conflict {
                                ui.colored_label(colors().warn, msg);
                            }
                            ui.horizontal_wrapped(|ui| {
                                if ui.button("Discard both").clicked() {
                                    action = Some(Action::Discard);
                                }
                                ui.label(label(
                                    "Keep applies the chosen provider’s complete set of changes.",
                                ));
                            });
                            file_picker(ui, r, &mut job.compare_file);
                        }
                    }
                    let mut tapped = None;
                    if duet && ui.available_width() >= 600. {
                        ui.columns(2, |cols| {
                            for p in BOTH {
                                side(&mut cols[p as usize], p, job, &mut action, &mut tapped);
                            }
                        });
                    } else {
                        for &p in job.route.providers() {
                            side(ui, p, job, &mut action, &mut tapped);
                        }
                    }
                    if let Some((p, n)) = tapped {
                        let step = &mut job.sides[p as usize].steps[n];
                        step.shown = !step.shown;
                    }
                }
                if jump == Some(session.history.len()) {
                    ui.scroll_to_cursor(Some(egui::Align::BOTTOM));
                }
            });
        self.stacks.at_bottom = duet
            || output.state.offset.y + output.inner_rect.height() + 2. >= output.content_size.y;
        if self.stacks.at_bottom {
            self.stacks.new_file = false;
        }
        if wide && self.stack_counts() != (0, 0) {
            let mut gutter = area;
            gutter.min.x = (gutter.min.x + content_width + 8.).max(gutter.max.x - 122.);
            gutter.max.x -= 10.;
            gutter = gutter.shrink2(egui::vec2(0., 9.));
            self.stack_cards(&mut viewport, gutter, true);
        }
        match action {
            None => {}
            #[cfg(any(windows, target_os = "macos"))]
            Some(Action::Browse(address)) => self.dock.open_url(address),
            Some(Action::Jump(loc)) => self.open_at(ctx, loc.path.clone(), Some(loc)),
            Some(Action::Open(p)) => self.open_file(ctx, p),
            Some(Action::Share(p, text)) => {
                let s = self.desk.session_mut();
                s.order.route = Route::Single(p);
                s.draft.text = text;
                self.focus_prompt = true;
                self.changed(ctx);
            }
            Some(Action::Discard) => {
                let failed = self.jobs[&index]
                    .review
                    .as_ref()
                    .is_some_and(|r| r.errors.iter().any(Option::is_some));
                self.jobs.remove(&index);
                let s = self.desk.session_mut();
                s.note("Both results discarded.", false);
                s.finish(!failed);
                self.save_now();
                ctx.request_repaint();
            }
            Some(Action::Accept(p)) => {
                let review = self.jobs[&index].review.as_ref().unwrap();
                let blocked = self.explorer.iter().find_map(|(&i, ex)| {
                    ex.docs
                        .iter()
                        .filter(|d| d.dirty())
                        .map(|d| &d.path)
                        .chain(&ex.saving)
                        .find(|path| review.affects(p, path))
                        .map(|path| (self.desk.sessions[i].name(), file_name(path)))
                });
                if let Some((session, file)) = blocked {
                    self.notice =
                        format!("Save or close {file} in “{session}” before keeping this result.");
                } else if let Err(e) = self.jobs.get_mut(&index).unwrap().accept(p, ctx.clone()) {
                    self.notice = e.to_string();
                } else {
                    self.notice.clear();
                }
            }
        }
    }
}

// A small text button that stays out of the way of the conversation.
fn quiet(ui: &mut Ui, text: &str) -> egui::Response {
    ui.add(Button::new(label(text)).frame_when_inactive(false))
        .on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn history(
    ui: &mut Ui,
    s: &Session,
    show: &mut usize,
    images: &mut paint::Images,
    tx: &Sender<Message>,
    action: &mut Option<Action>,
    jump: Option<usize>,
) -> Option<usize> {
    let anchor = ui.clip_rect().top() + ui.clip_rect().height() * 0.4;
    let mut reading = None;
    if s.history.len() > *show && ui.button("Load earlier messages").clicked() {
        *show += 60;
    }
    for (n, entry) in s
        .history
        .iter()
        .enumerate()
        .skip(s.history.len().saturating_sub(*show))
    {
        let row = ui
            .push_id(n, |ui| {
                let plain = entry.files.is_empty()
                    && entry.locations.is_empty()
                    && entry.questions.is_empty();
                if entry.input {
                    ui.add_space(14.);
                    prompt(ui, entry, images, tx, action);
                } else if entry.author == "initd" && plain {
                    // initd's own remarks are a quiet line between the turns.
                    ui.add_space(4.);
                    Frame::new()
                        .inner_margin(egui::Margin::symmetric(6, 0))
                        .show(ui, |ui| {
                            let ink = if entry.failed {
                                colors().warn
                            } else {
                                colors().muted
                            };
                            let text = RichText::new(&entry.body).size(12.5).color(ink);
                            ui.add(egui::Label::new(text).wrap().selectable(true));
                        });
                } else {
                    ui.add_space(8.);
                    reply(ui, s, entry, action);
                }
            })
            .response
            .rect;
        if row.top() <= anchor || reading.is_none() {
            reading = Some(n);
        }
        if jump == Some(n) {
            ui.scroll_to_rect(
                egui::Rect::from_min_size(row.min, egui::Vec2::splat(1.)),
                Some(egui::Align::TOP),
            );
        }
    }
    reading
}

// Your own message: a filled block on the right that is only as wide as its text.
fn prompt(
    ui: &mut Ui,
    entry: &Entry,
    images: &mut paint::Images,
    tx: &Sender<Message>,
    action: &mut Option<Action>,
) {
    let (pictures, others): (Vec<_>, Vec<_>) = entry.files.iter().partition(|p| paint::is_image(p));
    ui.with_layout(egui::Layout::top_down(egui::Align::RIGHT), |ui| {
        if !pictures.is_empty() {
            let ctx = ui.ctx().clone();
            ui.horizontal_wrapped(|ui| {
                for path in pictures.into_iter().rev() {
                    if let paint::Tap::Open = images.tile(path, ui, &ctx, tx, false) {
                        *action = Some(Action::Open(path.clone()));
                    }
                }
            });
        }
        if !entry.body.is_empty() {
            let width = (ui.available_width() * 0.84).clamp(60., 680.) - 24.;
            let text = egui::WidgetText::from(chat_text(ui, &entry.body, false)).into_galley(
                ui,
                Some(egui::TextWrapMode::Wrap),
                width,
                egui::TextStyle::Body,
            );
            Frame::new()
                .fill(colors().bubble)
                .corner_radius(17)
                .inner_margin(egui::Margin::symmetric(12, 8))
                .show(ui, |ui| {
                    ui.allocate_ui_with_layout(
                        text.size(),
                        egui::Layout::top_down(egui::Align::LEFT),
                        |ui| ui.add(egui::Label::new(text).selectable(true)),
                    );
                });
        }
        for path in others {
            if ui
                .link(file_name(path))
                .on_hover_text(path.display().to_string())
                .clicked()
            {
                *action = Some(Action::Open(path.clone()));
            }
        }
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.;
            if !entry.body.is_empty() && quiet(ui, "Copy").clicked() {
                ui.ctx().copy_text(entry.body.clone());
            }
            // Whom it went to; the author already reads "You · Claude".
            let to = entry.author.rsplit('·').next().unwrap_or_default().trim();
            ui.label(label(to));
        });
    });
    if !entry.macros.is_empty() {
        macros(ui, entry);
    }
}

// A provider's reply: plain text on the canvas under a small name.
fn reply(ui: &mut Ui, s: &Session, entry: &Entry, action: &mut Option<Action>) {
    Frame::new()
        .inner_margin(egui::Margin::symmetric(6, 0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let ink = if entry.failed {
                colors().warn
            } else {
                colors().muted
            };
            ui.horizontal(|ui| {
                ui.label(label(&entry.author).family(bold()).color(ink));
                if let Some(work) = &entry.work {
                    ui.label(label(format!("Worked for {}", model::span(work.secs))));
                }
            });
            if let Some(work) = &entry.work {
                worked(ui, work);
            }
            if !entry.body.is_empty() {
                if entry.failed {
                    ui.add(egui::Label::new(&entry.body).wrap().selectable(true));
                } else {
                    answer(ui, &entry.body);
                    #[cfg(any(windows, target_os = "macos"))]
                    for url in dock::reply_links(&entry.body) {
                        let name = chrome::short(url.as_str(), 64);
                        if ui
                            .link(format!("Open in browser  ·  {name}"))
                            .on_hover_text(url.as_str())
                            .clicked()
                        {
                            *action = Some(Action::Browse(url.into()));
                        }
                    }
                }
            }
            for question in &entry.questions {
                if !entry.body.contains(&question.title) {
                    ui.add(egui::Label::new(RichText::new(&question.title).strong()).wrap());
                }
                ui.horizontal_wrapped(|ui| {
                    for option in &question.options {
                        if ui
                            .add_enabled(
                                !entry.failed
                                    && s.draft.text.is_empty()
                                    && s.draft.images.is_empty(),
                                Button::new(option),
                            )
                            .on_hover_text("Draft this answer for Codex")
                            .clicked()
                        {
                            *action = Some(Action::Share(
                                Provider::Codex,
                                format!("{}\n{}", question.title, option),
                            ));
                        }
                    }
                });
            }
            if !entry.locations.is_empty() {
                ui.horizontal_wrapped(|ui| {
                    for loc in &entry.locations {
                        if ui
                            .link(format!("{}:{}", file_name(&loc.path), loc.line))
                            .on_hover_text(loc.path.display().to_string())
                            .clicked()
                        {
                            *action = Some(Action::Jump(loc.clone()));
                        }
                    }
                });
            }
            if !entry.files.is_empty() {
                let group = format!("Files and media   {}", entry.files.len());
                egui::CollapsingHeader::new(group).show(ui, |ui| {
                    for path in &entry.files {
                        let name = file_name(path);
                        let name = if name.len() == 68 && name.ends_with(".png") {
                            format!("Image · {}", name.chars().take(8).collect::<String>())
                        } else {
                            name
                        };
                        if ui
                            .link(name)
                            .on_hover_text(path.display().to_string())
                            .clicked()
                        {
                            *action = Some(Action::Open(path.clone()));
                        }
                    }
                });
            }
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.;
                if !entry.body.is_empty() && quiet(ui, "Copy").clicked() {
                    ui.ctx().copy_text(entry.body.clone());
                }
                let other = match entry.author.as_str() {
                    "Claude" => Some(Provider::Codex),
                    "Codex" => Some(Provider::Claude),
                    _ => None,
                };
                if let Some(other) = other
                    && !entry.failed
                    && s.draft.text.is_empty()
                    && s.draft.images.is_empty()
                    && quiet(ui, &format!("Ask {}", other.name()))
                        .on_hover_text(
                            "Place this reply in an editable draft. Nothing is sent yet.",
                        )
                        .clicked()
                {
                    *action = Some(Action::Share(other, entry.body.clone()));
                }
            });
        });
}
fn macros(ui: &mut Ui, entry: &Entry) {
    for (p, prefix) in &entry.macros {
        egui::CollapsingHeader::new(format!("{} macro", p.name())).show(ui, |ui| {
            ui.add(egui::Label::new(prefix).wrap().selectable(true));
        });
    }
}
fn chat_text(ui: &Ui, text: &str, markup: bool) -> egui::text::LayoutJob {
    let body = egui::TextStyle::Body.resolve(ui.style());
    let code = egui::TextStyle::Monospace.resolve(ui.style());
    let mut job = egui::text::LayoutJob::default();
    let mut append = |s: &str, strong: bool, mono: bool| {
        if s.is_empty() {
            return;
        }
        job.append(
            s,
            0.,
            egui::TextFormat {
                font_id: if mono {
                    code.clone()
                } else if strong {
                    egui::FontId::new(body.size, bold())
                } else {
                    body.clone()
                },
                color: colors().fg,
                line_height: Some((body.size * 1.625).round().max(if mono {
                    code.size * 1.4
                } else {
                    0.
                })),
                background: if mono {
                    colors().surface
                } else {
                    Color32::TRANSPARENT
                },
                valign: egui::Align::Center,
                ..Default::default()
            },
        );
    };
    // Keep source whitespace, paths and lists intact. Only interpret actual
    // inline code and bold spans in a reply. User text and Copy stay literal.
    let mut offset = 0;
    let mut depth = 0usize;
    if markup && (text.contains('`') || text.contains("**") || text.contains("__")) {
        use pulldown_cmark::{Event, Parser, Tag, TagEnd};
        for (event, r) in Parser::new(text).into_offset_iter() {
            match event {
                Event::Code(code) if r.start >= offset => {
                    append(&text[offset..r.start], depth > 0, false);
                    append(&code, false, true);
                    offset = r.end;
                }
                Event::Start(Tag::Strong) if r.start >= offset => {
                    append(&text[offset..r.start], depth > 0, false);
                    offset = r.start + 2;
                    depth += 1;
                }
                Event::End(TagEnd::Strong) if depth > 0 && r.end >= offset + 2 => {
                    append(&text[offset..r.end - 2], true, false);
                    depth -= 1;
                    offset = r.end;
                }
                _ => {}
            }
        }
    }
    append(&text[offset..], depth > 0, false);
    job
}

fn answer(ui: &mut Ui, text: &str) {
    // Split fenced code only. No HTML, URL previews or remote image requests.
    for (i, part) in text.split("\x60\x60\x60").enumerate() {
        if part.trim().is_empty() {
            continue;
        }
        if i % 2 == 0 {
            // The blank lines around a code block are already its margin.
            let prose = part.trim_start_matches(['\r', '\n']).trim_end();
            ui.add(
                egui::Label::new(chat_text(ui, prose, true))
                    .wrap()
                    .selectable(true),
            );
        } else {
            let (lang, code) = part.split_once('\n').unwrap_or(("", part));
            card().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    ui.label(label(lang));
                    if ui.small_button("Copy code").clicked() {
                        ui.ctx().copy_text(code.into());
                    }
                });
                ui.add(
                    egui::Label::new(RichText::new(code.trim_end()).monospace())
                        .selectable(true)
                        .wrap(),
                );
            });
        }
    }
}

fn file_picker(ui: &mut Ui, review: &crate::duet::Review, selected: &mut usize) {
    let files = &review.files;
    if files.is_empty() {
        return;
    }
    let total = files.len();
    let status = |file: &crate::duet::Compared| {
        if review.errors.iter().any(Option::is_some) {
            "One result available"
        } else if file.same {
            "Same change"
        } else if file.sides[0].is_none() {
            "Codex only"
        } else if file.sides[1].is_none() {
            "Claude only"
        } else {
            "Different changes"
        }
    };
    ui.separator();
    ui.horizontal_wrapped(|ui| {
        if total > 1 {
            if ui.button("Previous").clicked() {
                *selected = (*selected + total - 1) % total;
            }
            ui.label(label(format!("{} / {total}", *selected + 1)));
            if ui.button("Next").clicked() {
                *selected = (*selected + 1) % total;
            }
        }
        let current = &files[*selected];
        let name = chrome::short(
            &current.name,
            if ui.max_rect().width() < 580. { 29 } else { 52 },
        );
        let button = chrome::control(
            ui,
            Some(Icon::File),
            &name,
            colors().fg,
            total > 1,
            egui::FontId::monospace(12.),
        )
        .on_hover_text(&current.name);
        if total > 1 {
            egui::Popup::menu(&button).show(|ui| {
                ui.set_width(430.);
                ScrollArea::vertical()
                    .max_height(280.)
                    .show_rows(ui, 24., total, |ui, range| {
                        for i in range {
                            let file = &files[i];
                            let name =
                                format!("{}   ·   {}", chrome::short(&file.name, 40), status(file));
                            if ui
                                .selectable_value(selected, i, name)
                                .on_hover_text(&file.name)
                                .clicked()
                            {
                                ui.close();
                            }
                        }
                    });
            });
        }
        ui.label(label(status(&files[*selected])));
    });
}

#[derive(Clone, Copy, PartialEq)]
enum Mark {
    Done,
    Failed,
    Running,
}

// One step on a line: its mark, its name and, on the right, how long it took.
// `open` is given for a step whose details can be shown.
fn step_row(ui: &mut Ui, mark: Mark, name: &str, time: &str, open: Option<bool>) -> egui::Response {
    let sense = if open.is_some() {
        egui::Sense::click()
    } else {
        egui::Sense::hover()
    };
    let (r, row) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 22.), sense);
    if ui.is_rect_visible(r) {
        let paint = ui.painter();
        if open.is_some() && (row.hovered() || row.has_focus()) {
            paint.rect_filled(r, 4., colors().surface);
        }
        let at = r.left_center() + egui::vec2(9., 0.);
        match mark {
            Mark::Done => Icon::Check.draw(paint, at, 13., colors().good),
            Mark::Failed => Icon::Close.draw(paint, at, 12., colors().red),
            Mark::Running => {
                paint.circle_stroke(at, 4.5, egui::Stroke::new(1.3_f32, colors().blue));
                paint.circle_filled(at, 1.8, colors().blue);
            }
        }
        let mut line = r;
        line.min.x += 23.;
        line.max.x -= 6.;
        if let Some(open) = open {
            let icon = if open { Icon::Down } else { Icon::Right };
            icon.draw(
                paint,
                line.right_center() - egui::vec2(5., 0.),
                11.,
                colors().faint,
            );
            line.max.x -= 16.;
        }
        if !time.is_empty() {
            let time =
                paint.layout_no_wrap(time.into(), egui::FontId::proportional(12.), colors().faint);
            line.max.x -= time.size().x;
            paint.galley(
                line.right_center() - egui::vec2(0., 0.5 * time.size().y),
                time,
                colors().faint,
            );
            line.max.x -= 8.;
        }
        let ink = if mark == Mark::Running {
            colors().fg
        } else {
            colors().muted
        };
        chrome::line(paint, line, name, egui::FontId::proportional(13.), ink);
    }
    if open.is_some() {
        art::named(row, name)
    } else {
        row.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, name));
        row
    }
}

// The steps a finished reply took. Only their names were kept.
fn worked(ui: &mut Ui, work: &model::Work) {
    if work.steps.is_empty() {
        return;
    }
    egui::CollapsingHeader::new(model::count(work.steps.len(), "step"))
        .id_salt("work")
        .show(ui, |ui| {
            ScrollArea::vertical()
                .id_salt("steps")
                .min_scrolled_height(232.)
                .max_height(232.)
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 1.;
                    for (failed, name) in &work.steps {
                        let mark = if *failed { Mark::Failed } else { Mark::Done };
                        step_row(ui, mark, name, "", None);
                    }
                });
        });
}

// How long the turn has run and when the provider was last heard, so a quiet
// turn can be told from a stalled one. The flag is set after a long silence
// with nothing running.
fn pulse(job: &Job, live: &crate::engine::Live) -> Option<(String, bool)> {
    if live.finished || job.background() || !live.requests.is_empty() {
        return None;
    }
    let mut text = format!("Working {}", model::span(job.elapsed().as_secs()));
    let silent = live.heard.map(|at| at.elapsed().as_secs());
    match silent {
        None => {}
        Some(0..2) => text.push_str("  ·  last activity just now"),
        Some(secs) => text.push_str(&format!("  ·  last activity {} ago", model::span(secs))),
    }
    let idle = !live.steps.iter().any(|step| step.open());
    Some((text, idle && silent.is_some_and(|secs| secs >= 120)))
}

// What the running turn has done, oldest first, and what it is doing now.
// Returns the step whose result was asked to open or close.
fn activity(ui: &mut Ui, live: &crate::engine::Live) -> Option<usize> {
    let status = if live.activity.is_empty() {
        "Preparing…"
    } else {
        &live.activity
    };
    let running = !live.finished;
    if live.steps.is_empty() {
        if running {
            step_row(ui, Mark::Running, status, "", None);
        }
        return None;
    }
    let mut tapped = None;
    let current = live.steps.iter().rfind(|step| step.open());
    // The same id the header below gives itself.
    let id = ui.make_persistent_id(egui::Id::new("activity"));
    let open = egui::collapsing_header::CollapsingState::load(ui.ctx(), id)
        .is_none_or(|state| state.is_open());
    let mut head = model::count(live.steps.len(), "step");
    if running && !open {
        let now = current.map_or(status, |step| step.title());
        head = format!("{head}  ·  {}", chrome::short(now, 60));
    }
    egui::CollapsingHeader::new(head)
        .id_salt("activity")
        .default_open(true)
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 1.;
            let all = ui.id().with("all");
            let hidden = if ui.data(|d| d.get_temp(all).unwrap_or(false)) {
                0
            } else {
                live.steps.len().saturating_sub(8)
            };
            if hidden > 0 {
                let more = format!("Show {}", model::count(hidden, "earlier step"));
                if quiet(ui, &more).clicked() {
                    ui.data_mut(|d| d.insert_temp(all, true));
                }
            }
            for (n, step) in live.steps.iter().enumerate().skip(hidden) {
                let mark = if step.open() {
                    Mark::Running
                } else if step.failed {
                    Mark::Failed
                } else {
                    Mark::Done
                };
                let detailed = !step.detail.is_empty() || !step.output.is_empty();
                let shown = detailed && step.shown;
                let secs = step.time().as_secs();
                let time = if secs == 0 {
                    String::new()
                } else {
                    model::span(secs)
                };
                if step_row(ui, mark, step.title(), &time, detailed.then_some(shown)).clicked() {
                    tapped = Some(n);
                }
                if shown {
                    result(ui, n, step);
                }
            }
            if running && current.is_none() {
                step_row(ui, Mark::Running, status, "", None);
            }
        });
    tapped
}

// What a step was given and what it returned.
fn result(ui: &mut Ui, n: usize, step: &crate::engine::Step) {
    let margin = egui::Margin {
        left: 23,
        right: 0,
        top: 1,
        bottom: 4,
    };
    Frame::new()
        .fill(colors().code_bg)
        .corner_radius(5)
        .inner_margin(8)
        .outer_margin(margin)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ScrollArea::vertical()
                .id_salt(("result", n))
                // Near the end of the conversation little room is left, and
                // the box would otherwise fall back to a few lines.
                .min_scrolled_height(220.)
                .max_height(220.)
                .show(ui, |ui| {
                    let mono = |text: &str, ink| RichText::new(text).monospace().color(ink);
                    if !step.detail.is_empty() {
                        ui.add(
                            egui::Label::new(mono(&step.detail, colors().fg))
                                .wrap()
                                .selectable(true),
                        );
                    }
                    let output = step.output.trim_end();
                    if !output.is_empty() {
                        let ink = if step.failed {
                            colors().warn
                        } else {
                            colors().muted
                        };
                        ui.add(egui::Label::new(mono(output, ink)).wrap().selectable(true));
                    } else if !step.open() {
                        ui.label(label("No output."));
                    }
                });
        });
}

fn side(
    ui: &mut Ui,
    p: Provider,
    job: &Job,
    action: &mut Option<Action>,
    tapped: &mut Option<(Provider, usize)>,
) {
    let i = p as usize;
    let live = &job.sides[i];
    if !live.requests.is_empty() && live.answer.is_empty() {
        return;
    }
    // Duet compares two cards. A single provider's turn reads like its replies.
    let duet = job.route == Route::Duet;
    let frame = if duet {
        card()
    } else {
        Frame::new().inner_margin(egui::Margin::symmetric(6, 0))
    };
    ui.push_id(p, |ui| {
        if !duet {
            ui.add_space(8.);
        }
        frame.show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                if duet {
                    ui.label(title(p.name()));
                } else {
                    ui.label(label(p.name()).family(bold()));
                }
                if let Some((text, stalled)) = pulse(job, live) {
                    let ink = if stalled {
                        colors().warn
                    } else {
                        colors().muted
                    };
                    ui.label(label(text).color(ink));
                    // The clock moves while the provider is silent.
                    let second = std::time::Duration::from_secs(1);
                    ui.ctx().request_repaint_after(second);
                }
                if let Some(r) = &job.review
                    && r.errors[i].is_none()
                {
                    let count = r.changes[i].len();
                    ui.label(label(if count == 1 {
                        "1 changed file".into()
                    } else {
                        format!("{count} changed files")
                    }));
                }
                if !live.answer.is_empty() && quiet(ui, "Copy").clicked() {
                    ui.ctx().copy_text(live.answer.clone());
                }
            });
            if live.requests.is_empty()
                && let Some(n) = activity(ui, live)
            {
                *tapped = Some((p, n));
            }
            if let Some(r) = &job.review {
                if let Some(err) = &r.errors[i] {
                    ui.colored_label(colors().warn, err);
                } else if let Some(file) = r.files.get(job.compare_file) {
                    if let Some(n) = file.sides[i] {
                        let item = &r.changes[i][n];
                        ui.add(egui::Label::new(label(&item.label)).truncate())
                            .on_hover_text(&item.label);
                        let mut layout = egui::text::LayoutJob::default();
                        for line in item.diff.split_inclusive('\n') {
                            let ink = if line.starts_with('+') {
                                colors().good
                            } else if line.starts_with('-') {
                                colors().red
                            } else {
                                colors().muted
                            };
                            layout.append(
                                line,
                                0.,
                                egui::TextFormat {
                                    font_id: egui::TextStyle::Monospace.resolve(ui.style()),
                                    color: ink,
                                    line_height: Some(
                                        egui::TextStyle::Monospace.resolve(ui.style()).size * 1.5,
                                    ),
                                    ..Default::default()
                                },
                            );
                        }
                        Frame::new()
                            .fill(colors().canvas)
                            .corner_radius(5)
                            .inner_margin(8)
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ScrollArea::vertical()
                                    .id_salt(("diff", n))
                                    .max_height(320.)
                                    .show(ui, |ui| {
                                        if layout.text.is_empty() {
                                            ui.label(label("Empty file"));
                                        } else {
                                            ui.add(
                                                egui::Label::new(layout).wrap().selectable(true),
                                            );
                                        }
                                    });
                            });
                    } else {
                        ui.label(label("No changes to this file."));
                    }
                }
            } else if duet && live.finished && live.requests.is_empty() {
                ui.label(label(&live.activity));
            }
            if !live.answer.is_empty() {
                answer(ui, &live.answer);
            }
            if let Some(r) = &job.review
                && r.errors[i].is_none()
            {
                ui.add_space(4.);
                ui.horizontal(|ui| {
                    if ui.add(primary(&format!("Keep {}", p.name()))).clicked() {
                        *action = Some(Action::Accept(p));
                    }
                });
            }
        });
    });
}
