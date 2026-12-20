use super::*;
use crate::{locations::Location, model::Session};
mod chapters;
mod details;
mod markdown;
mod quote;
mod scroll;

enum Action {
    #[cfg(any(windows, target_os = "macos"))]
    Browse(String),
    Open(PathBuf),
    #[cfg(windows)]
    OpenWith(PathBuf),
    Jump(Location),
    Share(Provider, String),
    Quote(String),
    QuoteSelection(String),
}

impl App {
    pub(super) fn transcript(&mut self, ui: &mut Ui, ctx: &Context, margin: f32) {
        let index = self.desk.active;
        let mut action = None;
        let prefs = self.desk.appearance;
        let content_width = ui.available_width();
        // A right margin holds the agent list, with the thumbnails below it.
        let has_margin = beside(margin);
        let wide = has_margin && ui.available_height() >= 175.;
        let mut area = ui.available_rect_before_wrap();
        if !wide && self.stack_counts().1 > 0 && area.height() > 100. {
            let width = area.width().min(470.);
            let region = egui::Rect::from_min_size(
                area.right_top() + egui::vec2(-width, 4.),
                egui::vec2(width, 44.),
            );
            self.stack_cards(ui, region, false);
            area.min.y += 52.;
        }
        // The left margin scrolls the conversation as well; without this it
        // was a strip where the wheel did nothing. The messages are indented
        // by the same amount, so nothing moves on screen.
        let left = area.min.x;
        area.min.x -= margin;
        if has_margin {
            // The margin is inside the same scroll area as the messages.
            area.max.x += margin - 2.;
        }
        // Keep one scroll position per conversation as the chat moves between
        // the centre pane and the side of the editor.
        let mut viewport = ui.new_child(
            egui::UiBuilder::new()
                .id(("transcript", &self.desk.session().id))
                .max_rect(area),
        );
        viewport.set_clip_rect(area.intersect(ui.clip_rect()));
        let jump = self.stacks.jump.take();
        let mut anchors = scroll::Anchors::new(&viewport);
        let entries = self.desk.session().history.len();
        anchors.retain(self.show_history.entry(index).or_insert(60), entries, jump);
        let probed = quote::begin(ctx);
        let rail = chapters::Rail::new(&viewport, left, self.stacks.chapters.len());
        let wheel = !super::stacks::agent_list_takes_wheel(ctx)
            && !rail.as_ref().is_some_and(|r| r.takes_wheel(&viewport));
        let output = ScrollArea::vertical()
            .id_salt("messages")
            // Only programmatic offsets are immediate. Native wheel and
            // trackpad scrolling still use egui's usual smoothing.
            .animated(false)
            .scroll_source(egui::scroll_area::ScrollSource {
                mouse_wheel: wheel,
                ..Default::default()
            })
            .auto_shrink([false, false])
            .show_viewport(&mut viewport, |inner, view| {
                let mut column = inner.max_rect();
                column.min.x += margin;
                let ui =
                    &mut inner.new_child(egui::UiBuilder::new().id_salt("column").max_rect(column));
                anchors.begin(ui, view);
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
                if self.desk.session().history.is_empty() {
                    self.welcome(ui, ctx);
                }
                let session = self.desk.session();
                self.stacks.reading = history(
                    ui,
                    session,
                    &self.store.dir,
                    self.show_history.entry(index).or_insert(60),
                    &mut self.paint,
                    &self.tx,
                    &mut action,
                    jump,
                    prefs.reduce_motion,
                    &mut anchors,
                );
                if let Some(job) = self.jobs.get_mut(&index) {
                    // The last prompt stays put as background messages arrive.
                    let prompt = session.history.iter().rposition(|entry| entry.input);
                    let live = ui.push_id(("active turn", prompt), |ui| {
                        active_turn(ui, job, &mut action, prefs.reduce_motion, index);
                    });
                    anchors.row(entries, live.response.rect);
                }
                if jump == Some(session.history.len()) {
                    ui.scroll_to_cursor(Some(egui::Align::BOTTOM));
                }
                anchors.adjust(ui, jump.is_some());
                inner.advance_cursor_after_rect(ui.min_rect());
            });
        quote::end(ctx, probed);
        let clip = viewport.clip_rect();
        let column = egui::Rect::from_x_y_ranges(left..=left + content_width, clip.y_range())
            .intersect(clip);
        if let Some(text) = quote::control(&viewport, output.state.offset.y, column) {
            action = Some(Action::QuoteSelection(text));
        }
        self.stacks.at_bottom =
            output.state.offset.y + output.inner_rect.height() + 0.5 >= output.content_size.y;
        if self.stacks.at_bottom {
            self.stacks.new_file = false;
            self.resting_flick(
                &viewport,
                column,
                output.inner_rect.height() - output.content_size.y,
            );
        }
        if let Some(rail) = rail
            && let Some(row) = rail.show(
                &mut viewport,
                &self.stacks.chapters,
                &self.desk.session().history,
                self.jobs.get(&index),
                anchors.first_row().filter(|_| !self.stacks.at_bottom),
            )
        {
            self.stacks.jump = Some(row);
            ctx.request_repaint();
        }
        let streamed = self.jobs.get(&index).map_or(0, |job| {
            job.sides[job.route.provider() as usize].answer.len()
        });
        let new_reply = anchors.save(
            &viewport,
            self.stacks.at_bottom,
            &self.desk.session().history,
            streamed,
        );
        if self.notice.is_empty()
            && let Some(new_reply) = new_reply
            && scroll::jump_button(&viewport, column, new_reply)
        {
            scroll::follow(&viewport);
            ctx.request_repaint();
        }
        if has_margin {
            // Drawn over the margin, so agents coming and going never move
            // the conversation.
            let mut column = area;
            column.min.x = left + content_width + 8.;
            column.max.x -= 10.;
            let column = column.shrink2(egui::vec2(0., 9.));
            let mut agents = column;
            agents.min.x = agents.min.x.max(agents.max.x - 260.);
            let mut list = viewport.new_child(
                egui::UiBuilder::new()
                    .max_rect(agents)
                    .layout(egui::Layout::top_down(egui::Align::Min)),
            );
            let below = if self.agent_list(&mut list) {
                list.min_rect().bottom() + 4.
            } else {
                column.top()
            };
            if wide && self.stack_counts().1 > 0 {
                let mut gutter = column;
                gutter.min.x = gutter.min.x.max(gutter.max.x - 112.);
                gutter.min.y = below;
                self.stack_cards(&mut viewport, gutter, true);
            }
        }
        match action {
            None => {}
            #[cfg(any(windows, target_os = "macos"))]
            Some(Action::Browse(address)) => self.dock.open_url(address),
            Some(Action::Jump(loc)) => self.open_at(ctx, loc.path.clone(), Some(loc)),
            Some(Action::Open(p)) => self.open_file(ctx, p),
            #[cfg(windows)]
            Some(Action::OpenWith(path)) => {
                if let Err(e) = self.open_with(path) {
                    self.notice = e.to_string();
                }
            }
            Some(Action::Quote(quote)) => {
                let draft = &mut self.desk.session_mut().draft.text;
                if !draft.trim().is_empty() {
                    draft.push_str("\n\n");
                }
                draft.push_str(&quote);
                chat::focus_end(ctx, index);
                self.changed(ctx);
            }
            Some(Action::QuoteSelection(text)) => {
                let caret = chat::caret(ctx, index);
                let draft = &mut self.desk.session_mut().draft.text;
                if let Some(at) = quote::insert(draft, caret, &text) {
                    chat::focus_at(ctx, index, at);
                    self.changed(ctx);
                }
            }
            Some(Action::Share(p, text)) => {
                let s = self.desk.session_mut();
                s.order.route = Route::Single(p);
                s.draft.text = text;
                chat::focus_end(ctx, index);
                self.changed(ctx);
            }
        }
    }
}

/// Whether a chat with `margin` on each side has room for the agent list and
/// thumbnails beside it. A narrower chat keeps its agents above the composer.
pub(super) fn beside(margin: f32) -> bool {
    margin >= 98.
}

// A small text button that stays out of the way of the conversation.
fn quiet(ui: &mut Ui, text: &str) -> egui::Response {
    ui.add(Button::new(label(text)).frame_when_inactive(false))
        .on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn context_divider(ui: &mut Ui, providers: &[Provider], entry: &Entry) {
    let name = providers
        .iter()
        .map(|p| p.name())
        .collect::<Vec<_>>()
        .join(" and ");
    let mode = if entry.freehand { " FreeHand" } else { "" };
    ui.add_space(10.);
    let bounds = ui.available_rect_before_wrap().shrink2(egui::vec2(6., 0.));
    let caption = label(format!("~~  {name}{mode} context cleared  ~~"));
    let text = ui
        .vertical_centered(|ui| {
            ui.add(egui::Label::new(caption).wrap().halign(egui::Align::Center))
                .on_hover_text(&entry.body)
        })
        .inner
        .rect;
    if text.left() > bounds.left() + 10. {
        let line = Stroke::new(1_f32, colors().border);
        let y = text.center().y;
        ui.painter()
            .hline(bounds.left()..=text.left() - 10., y, line);
        ui.painter()
            .hline(text.right() + 10.0..=bounds.right(), y, line);
    }
    ui.add_space(4.);
}

// A chat can switch providers between turns. Keep the other thread at full contrast.
fn before_clear(entry: &Entry, n: usize, cleared: [usize; 2]) -> bool {
    if entry.failed || cleared.iter().all(|&cut| n >= cut) {
        return false;
    }
    let mut parts = entry.author.split('·').map(str::trim);
    let name = if entry.input {
        parts.next_back()
    } else {
        parts.next()
    };
    match name {
        Some(name) => BOTH
            .iter()
            .any(|&p| p.name() == name && n < cleared[p as usize]),
        None => false,
    }
}

#[allow(clippy::too_many_arguments)]
fn history(
    ui: &mut Ui,
    s: &Session,
    dir: &std::path::Path,
    show: &mut usize,
    images: &mut paint::Images,
    tx: &Sender<Message>,
    action: &mut Option<Action>,
    jump: Option<usize>,
    reduce_motion: bool,
    anchors: &mut scroll::Anchors,
) -> Option<usize> {
    let anchor = ui.clip_rect().top() + ui.clip_rect().height() * 0.4;
    let mut reading = None;
    if s.history.len() > *show && ui.button("Load earlier messages").clicked() {
        scroll::keep_place(ui);
        *show += 60;
    }
    let start = s.history.len().saturating_sub(*show);
    let visible = s.history.iter().enumerate().skip(start);
    let mut cleared = [[0; 2]; 2];
    for (n, entry) in visible.clone() {
        if let Some(providers) = entry.cleared_providers() {
            for &p in providers {
                cleared[entry.freehand as usize][p as usize] = n;
            }
        }
    }
    for (n, entry) in visible {
        let row = ui
            .push_id(n, |ui| {
                if let Some(providers) = entry.cleared_providers() {
                    context_divider(ui, providers, entry);
                    return;
                }
                if before_clear(entry, n, cleared[entry.freehand as usize]) {
                    ui.multiply_opacity(0.84);
                }
                let plain = entry.files.is_empty()
                    && entry.locations.is_empty()
                    && entry.questions.is_empty();
                if entry.input {
                    ui.add_space(14.);
                    prompt(ui, entry, images, tx, action);
                } else if entry.author == "initd" && plain {
                    // initd's own remarks are a quiet line between the turns,
                    // muted but at the size of the rest of the conversation.
                    ui.add_space(4.);
                    Frame::new()
                        .inner_margin(egui::Margin::symmetric(6, 0))
                        .show(ui, |ui| {
                            let ink = if entry.failed {
                                colors().warn
                            } else {
                                colors().muted
                            };
                            let text = RichText::new(&entry.body)
                                .text_style(egui::TextStyle::Body)
                                .color(ink);
                            ui.add(egui::Label::new(text).wrap().selectable(true));
                        });
                } else {
                    ui.add_space(8.);
                    reply(ui, s, dir, entry, action, reduce_motion);
                }
            })
            .response
            .rect;
        anchors.row(n, row);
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
    let mut timed = false;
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
            let id = ui.id().with("full prompt");
            let expanded = ui.data(|d| d.get_temp::<bool>(id).unwrap_or_default());
            let font = egui::TextStyle::Body.resolve(ui.style());
            let height = (font.size * 1.6).round();
            // The fold follows visual lines, even for one long paragraph.
            let mut job =
                egui::text::LayoutJob::simple(entry.body.clone(), font, colors().fg, width);
            job.sections[0].format.line_height = Some(height);
            if !expanded {
                job.wrap.max_rows = 7;
            }
            let text = ui.painter().layout_job(job);
            let folded = text.elided;
            let toggle = folded || text.rows.len() > 7;
            let bubble = Frame::new()
                .fill(colors().bubble)
                .corner_radius(17)
                .inner_margin(egui::Margin::symmetric(12, 8))
                .show(ui, |ui| {
                    let rect = ui
                        .allocate_ui_with_layout(
                            text.size(),
                            egui::Layout::top_down(egui::Align::LEFT),
                            |ui| {
                                ui.add(
                                    egui::Label::new(text)
                                        .selectable(true)
                                        .show_tooltip_when_elided(false),
                                )
                            },
                        )
                        .response
                        .rect;
                    if folded && ui.is_rect_visible(rect) {
                        // Fade just the last line, leaving the disclosure clear.
                        let mut mesh = egui::Mesh::default();
                        for (y, alpha) in [(rect.bottom() - height, 0.), (rect.bottom(), 0.86)] {
                            for x in [rect.left(), rect.right()] {
                                mesh.colored_vertex(
                                    egui::pos2(x, y),
                                    colors().bubble.gamma_multiply(alpha),
                                );
                            }
                        }
                        mesh.add_triangle(0, 1, 2);
                        mesh.add_triangle(2, 1, 3);
                        ui.painter().add(mesh);
                    }
                    if toggle
                        && quiet(
                            ui,
                            if folded {
                                "Show full message"
                            } else {
                                "Show less"
                            },
                        )
                        .clicked()
                    {
                        scroll::keep_place(ui);
                        ui.data_mut(|d| d.insert_temp(id, !expanded));
                        ui.ctx().request_repaint();
                    }
                })
                .response
                .rect;
            let r = egui::Rect::from_center_size(
                bubble.left_bottom() - egui::vec2(16., 18.),
                egui::Vec2::splat(24.),
            );
            let resp = ui.interact(r, id.with("copy"), egui::Sense::click());
            let show =
                ui.rect_contains_pointer(bubble.union(r)) || ui.input(|i| i.has_touch_screen());
            let caption = format!("Copy prompt · {}", entry.author);
            copy_control(ui, r, resp, &entry.body, &caption, show);
            timed = time_beside(ui, entry, r);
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
        if !timed {
            sent(ui, entry);
        }
    });
    if !entry.macros.is_empty() {
        macros(ui, entry);
    }
}

// A provider's reply: plain text on the canvas under a small name.
fn reply(
    ui: &mut Ui,
    s: &Session,
    dir: &std::path::Path,
    entry: &Entry,
    action: &mut Option<Action>,
    reduce_motion: bool,
) {
    Frame::new()
        .inner_margin(egui::Margin::symmetric(6, 0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            worked(ui, entry, dir);
            if let Some(work) = &entry.work {
                details::summary(ui, &work.summary, action);
            }
            let mut linked = Vec::new();
            if !entry.body.is_empty() {
                if entry.failed {
                    ui.add(egui::Label::new(&entry.body).wrap().selectable(true));
                } else {
                    linked = markdown::answer(ui, &entry.body, action, false, reduce_motion);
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
            let mut locations = entry
                .locations
                .iter()
                .filter(|loc| {
                    // Previously saved replies may contain host:port pairs.
                    !linked.contains(loc)
                        && !loc
                            .path
                            .to_str()
                            .is_some_and(crate::locations::address_or_version)
                })
                .peekable();
            if locations.peek().is_some() {
                ui.horizontal_wrapped(|ui| {
                    for loc in locations {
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
            if !entry.body.is_empty() {
                reply_actions(ui, s, entry, action, reduce_motion);
            }
        });
}
fn macros(ui: &mut Ui, entry: &Entry) {
    for (p, prefix) in &entry.macros {
        egui::CollapsingHeader::new(format!("{} macro", p.name())).show(ui, |ui| {
            ui.add(egui::Label::new(prefix).wrap().selectable(true));
        });
    }
}
// Reserve the same space for Copy and Copied so the header stays still.
fn copy_code(ui: &mut Ui, source: &str) {
    let width = if ui.available_width() >= 230. {
        66.
    } else {
        24.
    };
    let (r, resp) = ui.allocate_exact_size(egui::vec2(width, 24.), egui::Sense::click());
    copy_control(ui, r, resp, source, "Copy code", true);
}

fn copy_control(
    ui: &Ui,
    r: egui::Rect,
    resp: egui::Response,
    source: &str,
    name: &str,
    visible: bool,
) {
    let id = resp.id.with("copy feedback");
    let now = ui.input(|i| i.time);
    if resp.clicked() {
        ui.ctx().copy_text(source.to_owned());
        ui.data_mut(|d| d.insert_temp(id, now + 1.4));
    }
    let until = ui.data(|d| d.get_temp::<f64>(id)).unwrap_or_default();
    let copied = until > now;
    if copied {
        ui.ctx()
            .request_repaint_after(Duration::from_secs_f64(until - now));
    }
    let hot = resp.has_focus() || resp.hovered();
    if hot {
        ui.painter().rect_filled(r, 5., colors().hover);
    }
    if visible || hot || copied {
        let (icon, ink) = if copied {
            (Icon::Check, colors().good)
        } else {
            (Icon::Copy, if hot { colors().fg } else { colors().muted })
        };
        icon.draw(
            ui.painter(),
            r.left_center() + egui::vec2(12., 0.),
            14.,
            ink,
        );
        if r.width() > 24. {
            ui.painter().text(
                r.left_center() + egui::vec2(24., 0.),
                egui::Align2::LEFT_CENTER,
                if copied { "Copied" } else { "Copy" },
                egui::FontId::proportional(12.),
                ink,
            );
        }
    }
    art::named(resp, if copied { "Copied" } else { name });
}

fn quote(text: &str) -> String {
    let mut result = String::new();
    for line in text.lines() {
        result.push_str("> ");
        result.push_str(line);
        result.push('\n');
    }
    result.push('\n');
    result
}

// Keep the same height when the pointer leaves, focus moves, or a draft starts.
// The row remains keyboard reachable. Touch devices show it all the time.
fn reply_actions(
    ui: &mut Ui,
    s: &Session,
    entry: &Entry,
    action: &mut Option<Action>,
    reduce_motion: bool,
) {
    let other = match entry.author.as_str() {
        "Claude" => Some(Provider::Codex),
        "Codex" => Some(Provider::Claude),
        _ => None,
    };
    let mut bounds = ui.min_rect();
    bounds.max.y = ui.next_widget_position().y + 24.;
    let id = ui.id().with("actions");
    let show = ui.rect_contains_pointer(bounds)
        || ui.input(|i| i.has_touch_screen())
        || ui.data(|d| d.get_temp::<bool>(id).unwrap_or_default());
    let opacity = if reduce_motion {
        if show { 1. } else { 0. }
    } else {
        ui.ctx().animate_bool_with_time(id, show, 0.12)
    };
    let mut focused = false;
    ui.horizontal(|ui| {
        ui.multiply_opacity(opacity);
        ui.spacing_mut().item_spacing.x = 3.;
        let compact = ui.available_width() < 200.;
        let (r, resp) = ui.allocate_exact_size(egui::Vec2::splat(24.), egui::Sense::click());
        focused |= resp.has_focus();
        copy_control(ui, r, resp, &entry.body, "Copy reply", true);
        let response = if compact {
            Icon::Reply.button(ui, 24., false, "Quote reply")
        } else {
            chrome::control(
                ui,
                Some(Icon::Reply),
                "Reply",
                colors().muted,
                false,
                egui::FontId::proportional(12.),
            )
            .on_hover_text("Quote this reply in the current draft")
        };
        focused |= response.has_focus();
        if response.clicked() {
            *action = Some(Action::Quote(quote(&entry.body)));
        }
        if let Some(other) = other
            && !entry.failed
        {
            let empty = s.draft.text.is_empty() && s.draft.images.is_empty();
            let caption = format!("Ask {}", other.name());
            let response = ui
                .add_enabled_ui(empty, |ui| {
                    ui.add(Button::new(label(&caption)).frame_when_inactive(false))
                })
                .inner
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text("Place this reply in an editable draft. Nothing is sent yet.")
                .on_disabled_hover_text("Finish your current draft before switching providers");
            focused |= response.has_focus();
            if response.clicked() {
                *action = Some(Action::Share(other, entry.body.clone()));
            }
        }
    });
    let was = ui.data(|d| d.get_temp::<bool>(id).unwrap_or_default());
    if was != focused {
        ui.data_mut(|d| d.insert_temp(id, focused));
        ui.ctx().request_repaint();
    }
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

// When a message was sent, muted, with the full date on hover. Transcripts
// saved before times were kept show nothing.
fn sent_text(entry: &Entry) -> Option<(String, String)> {
    let at = entry.sent_at()?;
    let full = at.strftime("%-d %B %Y, %H:%M").to_string();
    let time = model::sent_time(at, jiff::ZonedDateTime::now().datetime());
    let caption = if entry.input && entry.freehand {
        format!("FreeHand · {time}")
    } else {
        time
    };
    Some((caption, full))
}

fn sent(ui: &mut Ui, entry: &Entry) {
    if let Some((time, full)) = sent_text(entry) {
        ui.add(egui::Label::new(label(time)).extend())
            .on_hover_text(full);
    }
}

// Left of your bubble's copy button, so the time costs no height. It goes
// under the bubble instead when the column has no room beside it.
fn time_beside(ui: &mut Ui, entry: &Entry, copy: egui::Rect) -> bool {
    let Some((time, full)) = sent_text(entry) else {
        return true;
    };
    let font = egui::FontId::proportional(12.);
    let width = ui
        .painter()
        .layout_no_wrap(time.clone(), font, colors().muted)
        .size()
        .x;
    let right = copy.left() - 4.;
    if right - width < ui.max_rect().left() {
        return false;
    }
    let rect = egui::Rect::from_x_y_ranges(right - width..=right, copy.y_range());
    let mut beside = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(rect)
            .layout(egui::Layout::right_to_left(egui::Align::Center)),
    );
    beside
        .add(egui::Label::new(label(time)).extend())
        .on_hover_text(full);
    true
}

fn reply_author(ui: &mut Ui, author: &str, ink: Color32, freehand: bool) {
    let name = author.split('·').next().unwrap_or_default().trim();
    if let Some(p) = BOTH.into_iter().find(|p| p.name() == name) {
        let (icon, tint) = Icon::route(Route::Single(p));
        let (rect, _) = ui.allocate_exact_size(egui::vec2(20., 20.), egui::Sense::hover());
        icon.draw(ui.painter(), rect.center(), 20., tint);
    }
    ui.label(label(author).family(bold()).size(13.).color(ink));
    if freehand {
        Frame::new()
            .fill(colors().blue.gamma_multiply(0.12))
            .corner_radius(5)
            .inner_margin(egui::Margin::symmetric(6, 2))
            .show(ui, |ui| {
                ui.label(
                    label("FreeHand mode")
                        .size(11.5)
                        .family(bold())
                        .color(colors().blue),
                );
            });
    }
}

// The duration and step count share the author line. A failed step stays
// visible even when the answer succeeds on a later retry.
fn worked(ui: &mut Ui, entry: &Entry, dir: &std::path::Path) {
    let id = ui.id().with("worked");
    let open = ui.data(|d| d.get_temp::<bool>(id).unwrap_or_default());
    ui.horizontal_wrapped(|ui| {
        let ink = if entry.failed {
            colors().warn
        } else {
            colors().fg
        };
        reply_author(ui, &entry.author, ink, entry.freehand);
        match &entry.work {
            Some(work) if work.steps.is_empty() => {
                ui.label(label(model::span(work.secs)));
            }
            Some(work) => {
                let duration = model::span(work.secs);
                let caption = format!("{} · {duration}", model::count(work.steps.len(), "step"));
                let icon = if open { Icon::Down } else { Icon::Right };
                if chrome::control(
                    ui,
                    Some(icon),
                    &caption,
                    colors().muted,
                    false,
                    egui::FontId::proportional(12.),
                )
                .clicked()
                {
                    scroll::keep_place(ui);
                    ui.data_mut(|d| d.insert_temp(id, !open));
                    ui.ctx().request_repaint();
                }
                let failures = work.steps.iter().filter(|(failed, _)| *failed).count();
                if failures > 0 {
                    ui.label(label(format!("{failures} failed")).color(colors().red));
                }
            }
            None => {}
        }
        sent(ui, entry);
    });
    if open && let Some(work) = &entry.work {
        ScrollArea::vertical()
            .id_salt("steps")
            .min_scrolled_height(232.)
            .max_height(232.)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 1.;
                for (n, (failed, name)) in work.steps.iter().enumerate() {
                    let mark = if *failed { Mark::Failed } else { Mark::Done };
                    if let Some(detail) = work.details.get(n) {
                        ui.push_id(n, |ui| details::saved(ui, mark, name, detail, dir));
                    } else {
                        step_row(ui, mark, name, "", None);
                    }
                }
            });
    }
}

// How long the turn has run and when the provider was last heard, so a quiet
// turn can be told from a stalled one. The flag is set after a long silence
// with nothing running.
pub(super) fn pulse(job: &Job, live: &crate::engine::Live) -> Option<(String, bool)> {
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

fn activity(ui: &mut Ui, live: &crate::engine::Live) -> Option<usize> {
    let mut tapped = None;
    ui.scope(|ui| {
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
                scroll::keep_place(ui);
                ui.data_mut(|d| d.insert_temp(all, true));
                ui.ctx().request_repaint();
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
                ui.push_id(n, |ui| {
                    details::result(ui, &step.detail, &step.output, step.failed, step.open())
                });
            }
        }
    });
    tapped
}

fn active_turn(
    ui: &mut Ui,
    job: &mut Job,
    action: &mut Option<Action>,
    reduce_motion: bool,
    session_index: usize,
) {
    let p = job.route.provider();
    let live = &mut job.sides[p as usize];
    if !live.requests.is_empty() && live.answer.is_empty() {
        return;
    }
    let details = chat::activity_expanded(ui.ctx(), session_index);
    if !details && live.answer.is_empty() && live.summary.trim().is_empty() {
        return;
    }
    ui.push_id(p, |ui| {
        ui.add_space(8.);
        Frame::new()
            .inner_margin(egui::Margin::symmetric(6, 0))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| reply_author(ui, p.name(), colors().fg, live.freehand()));
                details::summary(ui, &live.summary, action);
                if !live.answer.is_empty() {
                    ui.push_id("streaming reply", |ui| {
                        markdown::answer(ui, &live.answer, action, !live.finished, reduce_motion);
                    });
                }
                // Keep the steps near the composer disclosure even for long answers.
                if details
                    && live.requests.is_empty()
                    && let Some(n) = activity(ui, live)
                {
                    scroll::keep_place(ui);
                    live.steps[n].shown = !live.steps[n].shown;
                }
            });
    });
}
