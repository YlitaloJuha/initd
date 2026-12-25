use super::*;
use crate::{locations::Location, model::Session};
mod chapters;
mod details;
mod exchanges;
mod find;
#[cfg(any(windows, target_os = "macos"))]
pub(super) mod html;
mod markdown;
#[cfg(any(windows, target_os = "macos"))]
pub(super) use markdown::{Target, links};
mod quote;
mod rows;
mod scroll;
pub(super) mod todos;
pub(super) use find::Find;

pub(super) enum Action {
    #[cfg(any(windows, target_os = "macos"))]
    Browse(String),
    #[cfg(any(windows, target_os = "macos"))]
    Html(html::Request),
    Open(PathBuf),
    #[cfg(windows)]
    OpenWith(PathBuf),
    Jump(Location),
    /// What the reply with these changes did, by their ID.
    Changes(String),
    Share(Provider, String),
    Direct(Provider, String),
    StartOver(Provider, usize),
    Quote(String),
    /// Quoted text and the comment on it.
    QuoteSelection(String, String),
}

impl App {
    pub(super) fn transcript(&mut self, ui: &mut Ui, ctx: &Context, margin: f32) {
        let index = self.desk.active;
        let mut action = self.plan_link.take();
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
        let mark = self.mark(ctx);
        let mut anchors = scroll::Anchors::new(&viewport);
        let entries = self.desk.session().history.len();
        // An empty chat starts at the greeting, even when setup needs to scroll.
        // Following the bottom and jumping to latest only make sense for messages.
        let welcome_only = entries == 0 && !self.jobs.contains_key(&index);
        anchors.retain(self.show_history.entry(index).or_insert(60), entries, jump);
        let probed = quote::begin(&viewport);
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
                let lost = BOTH.map(|p| {
                    let i = p as usize;
                    let model = &session.order.profiles[i].model;
                    session.lost_reply(p, self.desk.freehand_models[i].contains(model))
                });
                self.stacks.reading = history(
                    ui,
                    session,
                    lost,
                    &self.store.dir,
                    self.show_history.entry(index).or_insert(60),
                    &mut self.paint,
                    &self.tx,
                    &mut action,
                    jump,
                    prefs,
                    mark,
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
                if !welcome_only {
                    anchors.adjust(ui, jump.is_some());
                }
                inner.advance_cursor_after_rect(ui.min_rect());
            });
        quote::end(&viewport, probed, output.state.offset.y);
        let clip = viewport.clip_rect();
        let column = egui::Rect::from_x_y_ranges(left..=left + content_width, clip.y_range())
            .intersect(clip);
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
            if prefs.reduce_motion {
                self.stacks.jump = Some(row);
            } else {
                anchors.chapter(&viewport, row);
            }
            ctx.request_repaint();
        }
        let streamed = self.jobs.get(&index).map_or(0, |job| {
            job.sides[job.route.provider() as usize].answer.len()
        });
        let new_reply = anchors.save(
            &viewport,
            self.stacks.at_bottom || welcome_only,
            &self.desk.session().history,
            streamed,
        );
        let mut room = column;
        if self.notice.is_empty()
            && let Some(new_reply) = new_reply
        {
            if scroll::jump_button(&viewport, column, new_reply) {
                scroll::to_latest(&viewport, prefs.reduce_motion);
                ctx.request_repaint();
            }
            // Quote stays clear of the button where the column has the height.
            if column.height() > 160. {
                room.max.y -= 40.;
            }
        }
        if let Some(quoted) = quote::control(&mut viewport, output.state.offset.y, room) {
            action = Some(Action::QuoteSelection(quoted.text, quoted.note));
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
            #[cfg(any(windows, target_os = "macos"))]
            Some(Action::Html(request)) => {
                if let Err(e) = self.show_html(ctx, request) {
                    self.notice = format!("HTML preview · {e}");
                }
            }
            Some(Action::Jump(loc)) => self.open_at(ctx, loc.path.clone(), Some(loc)),
            Some(Action::Open(p)) => self.open_file(ctx, p),
            Some(Action::Changes(id)) => self.show_reply(ctx, &id),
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
            Some(Action::QuoteSelection(text, note)) => {
                let caret = chat::caret(ctx, index);
                let draft = &mut self.desk.session_mut().draft.text;
                if let Some(at) = quote::insert(draft, caret, &text, &note) {
                    chat::focus_at(ctx, index, at);
                    self.changed(ctx);
                }
            }
            Some(Action::Direct(p, context)) => {
                let s = self.desk.session_mut();
                s.order.route = Route::Single(p);
                s.draft.address(p, Some(context));
                s.suggestion = None;
                chat::focus_end(ctx, index);
                self.changed(ctx);
            }
            Some(Action::StartOver(p, reply)) => {
                let s = self.desk.session_mut();
                s.start_over(p, reply, &self.store.media);
                chat::focus_end(ctx, index);
                self.changed(ctx);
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

    /// The message to mark and how strongly: one just opened from search, or the current match.
    fn mark(&mut self, ctx: &Context) -> Option<(usize, f32)> {
        if let Some((n, since)) = self.stacks.mark {
            let left = (since + 2.5 - ctx.input(|i| i.time)) as f32;
            if left > 0. {
                let still = left - 1.;
                if still > 0. || self.desk.appearance.reduce_motion {
                    let wait = if still > 0. { still } else { left };
                    ctx.request_repaint_after(Duration::from_secs_f32(wait));
                    return Some((n, 1.));
                }
                ctx.request_repaint();
                return Some((n, left));
            }
            self.stacks.mark = None;
        }
        Some((self.chat_find.as_ref()?.current?, 1.))
    }
}

/// Whether a chat with `margin` on each side has room for the agent list and
/// thumbnails beside it. A narrower chat keeps its agents above the composer.
pub(super) fn beside(margin: f32) -> bool {
    margin >= 98.
}

/// A plan to approve, with the text it was made from one click away.
pub(super) fn plan(ui: &mut Ui, text: &str, action: &mut Option<Action>) {
    let id = ui.id().with("plan source");
    let open = ui.data(|d| d.get_temp::<bool>(id).unwrap_or_default());
    ui.add_space(4.);
    markdown::answer(ui, text, action, false, true);
    details::toggle(ui, id, open, "Plain text");
    if open {
        details::result(ui, text, "", false, true);
    }
}

/// The text of a message, without tool output and what the providers told each other.
pub(super) fn said(entry: &Entry) -> Option<&str> {
    let shown = entry.cleared_providers().is_none();
    shown.then(|| exchanges::Background::default().body(entry))
}

// Secondary transcript actions use a muted label.
fn quiet(ui: &mut Ui, text: &str) -> egui::Response {
    ui.add(Button::new(label(text)))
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
    let name = name.unwrap_or_default();
    // "Steered Claude" or "Claude + Codex" for a group chat.
    name.trim_start_matches("Steered ")
        .split(" + ")
        .all(|name| {
            BOTH.iter()
                .any(|&p| p.name() == name && n < cleared[p as usize])
        })
}

// The provider behind an entry such as "Claude" or "Claude · Background".
pub(super) fn author(name: &str) -> Option<Provider> {
    let name = name.split('·').next()?.trim();
    BOTH.into_iter().find(|p| p.name() == name)
}

#[allow(clippy::too_many_arguments)]
fn history(
    ui: &mut Ui,
    s: &Session,
    lost: [Option<usize>; 2],
    dir: &std::path::Path,
    show: &mut usize,
    images: &mut paint::Images,
    tx: &Sender<Message>,
    action: &mut Option<Action>,
    jump: Option<usize>,
    prefs: crate::store::Appearance,
    mark: Option<(usize, f32)>,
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
    let background = exchanges::Background::collect(&s.history[start..]);
    let mut rows = rows::Rows::begin(ui, prefs, background.answered());
    for (n, entry) in visible {
        let mark = mark.filter(|(marked, _)| *marked == n);
        let mark = mark.map(|(_, ink)| (ui.painter().add(egui::Shape::Noop), ink));
        let row = rows
            // Lay out only what is near the view.
            .show(ui, n, entry, |ui| {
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
                    let lost = BOTH.into_iter().find(|&p| lost[p as usize] == Some(n));
                    let offer = lost.map(|p| Action::StartOver(p, n));
                    reply(
                        ui,
                        s,
                        dir,
                        entry,
                        offer,
                        action,
                        prefs.reduce_motion,
                        &background,
                    );
                }
            });
        anchors.row(n, row);
        if let Some((under, ink)) = mark {
            let mut area = row.with_min_x(row.left() - 6.);
            let fill = mix(colors().canvas, colors().accent, 0.05).gamma_multiply(ink);
            let fill = egui::Shape::rect_filled(area, 0., fill);
            area.set_width(3.);
            let edge = colors().accent.gamma_multiply(ink);
            let edge = egui::Shape::rect_filled(area, 0., edge);
            ui.painter().set(under, vec![fill, edge]);
        }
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
    rows.end(ui);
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
                .corner_radius(12)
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
                        scroll::flip(ui, id, expanded);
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
#[allow(clippy::too_many_arguments)]
fn reply(
    ui: &mut Ui,
    s: &Session,
    dir: &std::path::Path,
    entry: &Entry,
    offer: Option<Action>,
    action: &mut Option<Action>,
    reduce_motion: bool,
    background: &exchanges::Background,
) {
    Frame::new()
        .inner_margin(egui::Margin::symmetric(6, 0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            worked(ui, entry, dir);
            if let Some(work) = &entry.work {
                details::summary(ui, &work.summary, action);
            }
            let mut linked = None;
            if !entry.body.is_empty() {
                if entry.failed {
                    ui.add(egui::Label::new(&entry.body).wrap().selectable(true));
                } else {
                    let text = background.body(entry);
                    linked = Some(markdown::answer(ui, text, action, false, reduce_motion));
                }
            }
            if offer.is_some() {
                ui.add_space(4.);
                let empty = s.draft.text.is_empty() && s.draft.images.is_empty();
                if ui.add_enabled(empty, Button::new("Continue in a new conversation"))
                    .on_hover_text("Put your message and recent chat text in a draft. Nothing is sent yet.")
                    .on_disabled_hover_text("Finish your current draft first")
                    .clicked()
                {
                    *action = offer;
                }
            }
            exchanges::saved(ui, entry, dir, action,background);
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
            let mut references = std::collections::BTreeMap::<_, Vec<_>>::new();
            for loc in &entry.locations {
                // Older replies may include a host:port pair among the links.
                if !linked.as_ref().is_some_and(|r| r.locations.contains(loc))
                    && !loc.path.to_str().is_some_and(crate::locations::address_or_version)
                {
                    references.entry(&loc.path).or_default().push(loc);
                }
            }
            if let Some(work) = &entry.work {
                let lookups = work.steps.iter().filter(|(_,name)| name=="Used initd_code · explore_code").collect::<Vec<_>>();
                if !lookups.is_empty() {
                    let failed = lookups.iter().filter(|(failed,_)|*failed).count();
                    ui.horizontal_wrapped(|ui|{
                        let (_,slot)=ui.allocate_space(egui::vec2(17.,20.));
                        Icon::CodeIndex.draw(ui.painter(),slot.center(),15.,colors().accent);
                        ui.label(label(format!("Code index   ·   {}",model::count(lookups.len(),"lookup"))).color(colors().accent));
                        if failed>0 {ui.label(label(format!("{failed} failed")).color(colors().warn));}
                    });
                }
            }
            if !references.is_empty() {
                let total = references.values().map(Vec::len).sum::<usize>();
                let heading = format!("File links   ·   {} in {}", model::count(total, "location"), model::count(references.len(), "file"));
                inset().inner_margin(egui::Margin::symmetric(8, 3)).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    egui::CollapsingHeader::new(heading).id_salt("code references").show(ui, |ui| {
                        ui.label(label("Lines mentioned in the reply or tool output. Open a line to view the source."));
                        for (path, mut locations) in references {
                            locations.sort_by_key(|loc| (loc.line, loc.column));
                            ui.horizontal_wrapped(|ui| {
                                let shown = s.folders.iter().find_map(|dir| path.strip_prefix(dir).ok()).unwrap_or(path);
                                ui.add(egui::Label::new(RichText::new(shown.display().to_string()).monospace().size(12.)).truncate())
                                    .on_hover_text(path.display().to_string());
                                for loc in locations {
                                    let target = if loc.column > 1 { format!("{}:{}", loc.line, loc.column) } else { loc.line.to_string() };
                                    if ui.link(target).on_hover_text(format!("Open {} at line {}", path.display(), loc.line)).clicked() {
                                        *action = Some(Action::Jump(loc.clone()));
                                    }
                                }
                            });
                        }
                    });
                });
            }
            #[cfg(any(windows, target_os = "macos"))]
            for path in &entry.files {
                if !linked.as_ref().is_some_and(|r| r.pages.contains(path)) {
                    html::file(ui, path, action);
                }
            }
            // The changes name every other file for as long as their copies are kept.
            let kept = |c: &&model::Changes| dir.join("changes").join(&c.id).exists();
            let changes = entry.changes.as_ref().filter(kept);
            let apart = |file: &&PathBuf| {
                changes.is_none_or(|c| c.others.contains(file)) || paint::is_image(file)
            };
            let files: Vec<_> = entry.files.iter().filter(apart).collect();
            if let Some(changes) = &entry.changes {
                changed(ui, changes, action);
            }
            if !files.is_empty() {
                let mut group = format!("Files and media   {}", files.len());
                let preview = files.iter().filter_map(|path| {
                    let name = file_name(path);
                    (!(name.len() == 68 && name.ends_with(".png"))).then_some(name)
                }).take(2).collect::<Vec<_>>().join(", ");
                if !preview.is_empty() && ui.available_width() > 380. {
                    group.push_str("   ·   ");
                    group.push_str(&chrome::short(&preview, ((ui.available_width() - 208.) / 8.) as usize));
                }
                inset()
                    .inner_margin(egui::Margin::symmetric(8, 3))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        egui::CollapsingHeader::new(group).id_salt("files and media").show(ui, |ui| {
                            for path in files {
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
                    });
            }
            if !entry.body.is_empty() {
                reply_actions(ui, s, entry, background.body(entry), action, reduce_motion);
            }
        });
}
/// Opens what changed on disk during the turn.
fn changed(ui: &mut Ui, changes: &model::Changes, action: &mut Option<Action>) {
    let files = format!("{} changed", model::count(changes.files, "file"));
    let mut parts = vec![(files, colors().fg)];
    for (sign, lines, ink) in [
        ("+", changes.added, colors().good),
        ("−", changes.removed, colors().red),
    ] {
        if lines > 0 {
            parts.push((format!("{sign}{lines}"), ink));
        }
    }
    let name = parts.iter().map(|(text, _)| text.as_str());
    let name = name.collect::<Vec<_>>().join(" ");
    let (r, resp) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 28.), egui::Sense::click());
    let base = mix(colors().canvas, colors().accent, 0.045);
    choice_background(ui, r, &resp, false, base);
    let p = ui.painter_at(r);
    let font = egui::TextStyle::Button.resolve(ui.style());
    let mut at = r.left_center() + egui::vec2(16., 0.);
    Icon::Pencil.draw(&p, at, 14., colors().muted);
    at.x += 11.;
    for (text, ink) in parts {
        let text = p.text(at, egui::Align2::LEFT_CENTER, text, font.clone(), ink);
        at.x = text.right() + 9.;
    }
    let resp = art::named(resp, &name).on_hover_text("See what changed during this reply");
    if resp.clicked() {
        *action = Some(Action::Changes(changes.id.clone()));
    }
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

pub(super) fn copy_control(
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
    let base = if r.width() > 24. {
        colors().bar
    } else {
        Color32::TRANSPARENT
    };
    choice_background(ui, r, &resp, false, base);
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
    body: &str,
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
        copy_control(ui, r, resp, body, "Copy reply", true);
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
            *action = Some(Action::Quote(quote(body)));
        }
        if let Some(other) = other
            && !entry.failed
        {
            let empty = s.draft.text.is_empty() && s.draft.images.is_empty();
            let caption = format!("Ask {}", other.name());
            let response = ui
                .add_enabled_ui(empty, |ui| ui.add(Button::new(label(&caption))))
                .inner
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text("Place this reply in an editable draft. Nothing is sent yet.")
                .on_disabled_hover_text("Finish your current draft before switching providers");
            focused |= response.has_focus();
            if response.clicked() {
                *action = Some(Action::Share(other, body.to_owned()));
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
    Left,
}

const LIVE_ROW: f32 = 26.;

// One step on a line: its mark, its name and, on the right, how long it took.
// `open` is given for a step whose details can be shown, `entry` for one of a
// running turn, from 0 to 1 as it slides in.
fn step_row(
    ui: &mut Ui,
    mark: Mark,
    name: &str,
    time: &str,
    open: Option<bool>,
    entry: Option<f32>,
) -> egui::Response {
    let sense = if open.is_some() {
        egui::Sense::click()
    } else {
        egui::Sense::hover()
    };
    let height = if entry.is_some() { LIVE_ROW } else { 22. };
    let (r, row) = ui.allocate_exact_size(egui::vec2(ui.available_width(), height), sense);
    if ui.is_rect_visible(r) {
        // The hit target and all following rows stay at their final positions.
        let mut painter = ui.painter().clone();
        let progress = entry.unwrap_or(1.);
        painter.multiply_opacity(progress);
        let paint = &painter;
        let r = r.translate(egui::vec2(0., (1. - progress) * 6.));
        let hot = open.is_some() && (row.hovered() || row.has_focus());
        if mark == Mark::Running {
            paint.rect_filled(
                r,
                4.,
                if hot {
                    colors().select
                } else {
                    colors().bubble
                },
            );
        } else if hot {
            paint.rect_filled(r, 4., colors().hover);
        }
        let at = r.left_center() + egui::vec2(13., 0.);
        match mark {
            Mark::Done => Icon::Check.draw(paint, at, 13., colors().good),
            Mark::Failed => Icon::Close.draw(paint, at, 12., colors().red),
            Mark::Running => {
                paint.circle_stroke(at, 4.5, egui::Stroke::new(1.3_f32, colors().accent));
                paint.circle_filled(at, 1.8, colors().accent);
            }
            Mark::Left => {
                paint.circle_stroke(at, 4.5, egui::Stroke::new(1.3_f32, colors().faint));
            }
        }
        let mut line = r;
        line.min.x += 27.;
        line.max.x -= 10.;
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
        let name = match name {
            "Using initd_code · explore_code" => "Searching the code index",
            "Used initd_code · explore_code" => "Code index lookup",
            name => name,
        };
        chrome::line(paint, line, name, egui::FontId::proportional(13.5), ink);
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

fn reply_author(ui: &mut Ui, name: &str, ink: Color32, freehand: bool) {
    if let Some(p) = author(name) {
        let (icon, tint) = Icon::route(Route::Single(p));
        let (rect, _) = ui.allocate_exact_size(egui::vec2(20., 20.), egui::Sense::hover());
        icon.draw(ui.painter(), rect.center(), 20., tint);
    }
    ui.label(label(name).family(bold()).size(13.).color(ink));
    if freehand {
        Frame::new()
            .fill(colors().bubble)
            .corner_radius(5)
            .inner_margin(egui::Margin::symmetric(6, 2))
            .show(ui, |ui| {
                ui.label(
                    label("FreeHand mode")
                        .size(11.5)
                        .family(bold())
                        .color(colors().accent),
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
            Some(work) if work.steps.is_empty() && work.todos.is_empty() => {
                ui.label(label(model::span(work.secs)));
            }
            Some(work) => {
                let duration = model::span(work.secs);
                let caption = match work.steps.len() {
                    0 => duration,
                    n => format!("{} · {duration}", model::count(n, "step")),
                };
                details::toggle(ui, id, open, &caption);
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
        ui.push_id("steps", |ui| {
            todos::show(ui, &work.todos);
            ui.spacing_mut().item_spacing.y = 1.;
            for (n, (failed, name)) in work.steps.iter().enumerate() {
                let mark = if *failed { Mark::Failed } else { Mark::Done };
                if let Some(detail) = work.details.get(n) {
                    ui.push_id(n, |ui| details::saved(ui, mark, name, detail, dir));
                } else {
                    step_row(ui, mark, name, "", None, None);
                }
            }
        });
    }
}

// How long the turn has run and when the provider was last heard, so a quiet
// turn can be told from a stalled one. The flag is set after a long silence
// with nothing running.
pub(super) fn pulse(job: &Job, live: &crate::engine::Live) -> (String, bool) {
    let mut text = format!("Working {}", model::span(job.elapsed().as_secs()));
    let silent = live.heard.map(|at| at.elapsed().as_secs());
    match silent {
        None => {}
        Some(0..2) => text.push_str("  ·  last activity just now"),
        Some(secs) => text.push_str(&format!("  ·  last activity {} ago", model::span(secs))),
    }
    let idle = !live.steps.iter().any(|step| step.open());
    (text, idle && silent.is_some_and(|secs| secs >= 120))
}

fn activity(ui: &mut Ui, live: &crate::engine::Live, reduce_motion: bool) -> Option<usize> {
    let count = live.steps.len();
    let mut tapped = None;
    // The slot exists before the first tool arrives. It never grows with
    // step count or a switch from running to complete while folded.
    let rows = if ui.ctx().content_rect().height() < 680. {
        4
    } else {
        6
    };
    let height = (LIVE_ROW + 1.) * rows as f32 - 1.;
    let key = ui.id().with("step entry");
    let now = ui.input(|i| i.time);
    let (previous, mut first, mut start) = ui
        .data(|d| d.get_temp::<(usize, usize, f64)>(key))
        .unwrap_or_default();
    if count != previous {
        first = previous.min(count);
        start = now;
        ui.data_mut(|d| d.insert_temp(key, (count, first, start)));
    }
    let progress = if reduce_motion {
        1.
    } else {
        1. - (1. - ((now - start) / 0.16).clamp(0., 1.) as f32).powi(3)
    };
    if count > first && progress < 1. {
        ui.ctx().request_repaint();
    }
    let expanded = live.steps.iter().any(|s| s.shown);
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = 1.;
        let mut area = ScrollArea::vertical()
            .id_salt("live steps")
            .auto_shrink([false, false])
            .min_scrolled_height(height)
            .max_height(height)
            .stick_to_bottom(!expanded);
        let follow = key.with("follow");
        let at_end = ui.data(|d| d.get_temp::<bool>(follow)).unwrap_or(true);
        if count > previous && at_end && !expanded {
            area = area.vertical_scroll_offset(count.saturating_sub(rows) as f32 * (LIVE_ROW + 1.));
        }
        let mut draw = |ui: &mut Ui, n: usize| {
            let step = &live.steps[n];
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
            let entry = if n >= first { progress } else { 1. };
            if step_row(
                ui,
                mark,
                step.title(),
                &time,
                detailed.then_some(shown),
                Some(entry),
            )
            .clicked()
            {
                tapped = Some(n);
            }
            if shown {
                ui.push_id(n, |ui| {
                    details::result(ui, &step.detail, &step.output, step.failed, step.open())
                });
            }
        };
        // An explicit disclosure uses the transcript's own scroll surface.
        let reveal_offset = key.with("step offset");
        if expanded {
            // Moving from the folded list into the outer transcript exposes
            // all earlier rows. Keep the chosen step at the same screen Y.
            if let Some(offset) = ui.data_mut(|d| d.remove_temp::<f32>(reveal_offset)) {
                ui.scroll_with_delta(egui::vec2(0., -offset));
                ui.ctx().request_discard("keep expanded step visible");
            }
            ui.set_min_height(height);
            for n in 0..count {
                draw(ui, n);
            }
            return;
        }
        let output = area.show_rows(ui, LIVE_ROW, count, |ui, range| {
            for n in range {
                draw(ui, n);
            }
        });
        if tapped.is_some() && output.state.offset.y > 0. {
            ui.data_mut(|d| d.insert_temp(reveal_offset, output.state.offset.y));
        }
        let at_end =
            output.state.offset.y + output.inner_rect.height() + 0.5 >= output.content_size.y;
        ui.data_mut(|d| d.insert_temp(follow, at_end));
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
    // The plan that waits for approval is shown there until then.
    let plan = live.requests.front().and_then(|r| r.plan.as_deref());
    let answer = plan.and_then(|plan| live.answer.strip_suffix(plan));
    let answer = answer.unwrap_or(&live.answer);
    if !live.requests.is_empty() && answer.is_empty() {
        return;
    }
    let details = chat::activity_expanded(ui.ctx(), session_index);
    if !details
        && answer.is_empty()
        && live.summary.trim().is_empty()
        && !exchanges::has_cli(p, live)
    {
        return;
    }
    let toggled = ui.push_id(p, |ui| {
        ui.add_space(8.);
        Frame::new()
            .inner_margin(egui::Margin::symmetric(6, 0))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| reply_author(ui, p.name(), colors().fg, live.freehand()));
                details::summary(ui, &live.summary, action);
                if !answer.is_empty() {
                    ui.push_id("streaming reply", |ui| {
                        markdown::answer(ui, answer, action, !live.finished, reduce_motion);
                    });
                }
                exchanges::live(ui, p, live, action);
                // The live step list follows streamed text. Tool output stays opt-in.
                (details && live.requests.is_empty())
                    .then(|| {
                        todos::show(ui, &live.todos);
                        activity(ui, live, reduce_motion)
                    })
                    .flatten()
            })
            .inner
    });
    if let Some(n) = toggled.inner {
        scroll::keep_place(ui);
        live.steps[n].shown = !live.steps[n].shown;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prompts_fade_once_every_provider_they_name_is_cleared() {
        for (author, by_claude, by_both) in [
            ("You  ·  Claude", true, true),
            ("You  ·  Codex", false, true),
            ("You · Steered Claude", true, true),
            ("You  ·  Claude + Codex", false, true),
        ] {
            let mut entry = Entry::output(author, "Check the totals");
            entry.input = true;
            assert_eq!(before_clear(&entry, 0, [1, 0]), by_claude, "{author}");
            assert_eq!(before_clear(&entry, 0, [1, 1]), by_both, "{author}");
        }
    }
}
