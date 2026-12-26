mod chooser;
mod compact;
mod queue;
use super::*;
use crate::model::{format_token_limit, token_count};
use egui::{FontId, Response, vec2};
pub(super) use queue::{edited, editing_queue, queue_focused};

/// Where the keyboard is in a request. It only gets there when the user asks.
struct Keyboard {
    enter: bool,
    was_here: bool,
    here: bool,
    /// A click was meant for what stood there before.
    early: bool,
    /// Nobody has had the time to read what stands there.
    unread: bool,
}

impl Keyboard {
    /// Take the focus if it was asked for, outline it and keep it in view.
    fn visit(&mut self, ui: &Ui, r: &Response, area: egui::Rect) {
        if std::mem::take(&mut self.enter) {
            r.request_focus();
        }
        // Counts behind another window too, unlike has_focus.
        if ui.memory(|m| m.has_focus(r.id)) {
            self.here = true;
            let stroke = Stroke::new(2_f32, colors().accent);
            // Controls start at the edge of the column, which would cut it off.
            let mut p = ui.painter().clone();
            p.set_clip_rect(p.clip_rect().expand2(vec2(4., 0.)));
            p.rect_stroke(area.expand(2.), 6, stroke, egui::StrokeKind::Outside);
            if r.gained_focus() {
                ui.scroll_to_rect(area, None);
            }
        }
    }
}

// One line to type in. The first is the outlined area, the second the text box.
fn answer_field(ui: &mut Ui, text: &mut String, hint: &str, pad: i8) -> (egui::Rect, Response) {
    let field = Frame::new()
        .inner_margin(egui::Margin::symmetric(5, pad))
        .fill(colors().bar)
        .corner_radius(5)
        .stroke(Stroke::new(1_f32, colors().edge))
        .show(ui, |ui| {
            ui.add(
                TextEdit::singleline(text)
                    .frame(false)
                    .hint_text(hint)
                    // Enter would drop the focus.
                    .return_key(None)
                    .desired_width(f32::INFINITY),
            )
        });
    (field.response.rect, field.inner)
}

const TOLD_HINT: &str = "Only a denied request passes your text on. Clear it to allow this.";

fn provider_request(
    ui: &mut Ui,
    provider: Provider,
    request: &mut provider::interaction::Request,
    count: usize,
    max_question_height: f32,
    keyboard: &mut Keyboard,
    link: &mut Option<super::transcript::Action>,
) -> Option<provider::interaction::Reply> {
    use provider::interaction::Reply;
    let question = !request.questions.is_empty();
    let title = if question {
        "needs your answer"
    } else {
        "requests permission"
    };
    // The last number that chose an option in the frame before.
    let offered = ui.id().with("offered");
    let header = ui.horizontal_wrapped(|ui| {
        ui.colored_label(colors().warn, format!("{} {title}", provider.name()));
        if request.questions.len() > 1 {
            ui.label(label(model::count(request.questions.len(), "question")));
        }
        if count > 1 {
            ui.label(label(format!("1 of {count}")));
        }
        if let Some(last) = ui.data_mut(|d| d.remove_temp::<usize>(offered)) {
            ui.label(label(format!("1–{last} to choose")));
        }
    });
    let (min_height, max_height) = if question || request.plan.is_some() {
        // Keep the heading and actions inside the same budget as the questions.
        // The composer measures itself in a scroll area that may still be short
        // on the first frame. Let the body report its full height up to the cap.
        let spacing = ui.spacing();
        let buttons = spacing
            .interact_size
            .y
            .max(ui.text_style_height(&egui::TextStyle::Button) + 2. * spacing.button_padding.y);
        let height = (max_question_height
            - header.response.rect.height()
            - buttons
            - 2. * spacing.item_spacing.y)
            .floor()
            .max(0.);
        (height, height)
    } else {
        (64., 124.)
    };
    // Tab would stop at the scroll bar, where no outline shows.
    let bar = !ui.input(|i| i.key_pressed(Key::Tab));
    ScrollArea::vertical()
        .scroll_source(egui::scroll_area::ScrollSource {
            scroll_bar: bar,
            ..Default::default()
        })
        .auto_shrink([false, true])
        .min_scrolled_height(min_height)
        .max_height(max_height)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            if !request.detail.is_empty() {
                inset().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    caret::wrapped(ui, RichText::new(&request.detail).monospace());
                });
            }
            if let Some(plan) = &request.plan {
                super::transcript::plan(ui, plan, link);
            }
            for (i, q) in request.questions.iter_mut().enumerate() {
                ui.push_id(i, |ui| {
                    if i != 0 {
                        ui.separator();
                    }
                    ui.add(egui::Label::new(RichText::new(&q.text).strong()).wrap());
                    // Line descriptions up beside their choices when there is
                    // room. Keep long labels and narrow panes free to wrap.
                    let font = egui::TextStyle::Body.resolve(ui.style());
                    let mut column = egui::Vec2::ZERO;
                    for o in &q.options {
                        let text =
                            ui.painter()
                                .layout_no_wrap(o.label.clone(), font.clone(), colors().fg);
                        column = column.max(text.size());
                    }
                    column.x += 8.;
                    let inline = ui.available_width() >= 500.
                        && column.x <= ui.available_width() / 3.
                        && column.y <= ui.spacing().interact_size.y;
                    if inline {
                        ui.spacing_mut().item_spacing.y = 2.;
                    }
                    let mut selected = None;
                    let mut choices = vec![];
                    for (n, o) in q.options.iter().enumerate() {
                        use egui::AtomExt;
                        let describe = !o.description.is_empty() && o.description != o.label;
                        let choice = if inline && describe {
                            egui::Atoms::new((
                                o.label.as_str().atom_size(column),
                                label(&o.description).atom_shrink(true),
                            ))
                        } else {
                            egui::Atoms::new(&o.label)
                        };
                        let r = if q.multiple {
                            let mut checked = o.selected;
                            theme::checkbox(ui, &mut checked, choice)
                        } else {
                            ui.radio(o.selected, choice)
                        };
                        if r.clicked() && !keyboard.early {
                            selected = Some(n);
                        }
                        keyboard.visit(ui, &r, r.rect);
                        choices.push(r);
                        if describe && !inline {
                            ui.indent(n, |ui| {
                                ui.add(egui::Label::new(label(&o.description)).wrap());
                            });
                        }
                    }
                    // A digit from the frame of the shortcut was typed before it.
                    if keyboard.was_here && choices.iter().any(Response::has_focus) {
                        if choices.len() > 1 {
                            let last = choices.len().min(9);
                            ui.data_mut(|d| d.insert_temp(offered, last));
                        }
                        for (n, r) in choices.iter().enumerate().take(9) {
                            let key = Key::from_name(&(n + 1).to_string()).unwrap();
                            if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, key)) {
                                selected = Some(n);
                                r.request_focus();
                                r.scroll_to_me(None);
                            }
                        }
                    }
                    if let Some(n) = selected {
                        q.select(n);
                    }
                    if q.freeform {
                        let hint = if q.options.is_empty() {
                            "Your answer"
                        } else {
                            "Other answer"
                        };
                        let (area, field) = answer_field(ui, &mut q.other, hint, 5);
                        keyboard.visit(ui, &field, area);
                        if field.changed() && !q.multiple && !q.other.is_empty() {
                            for o in &mut q.options {
                                o.selected = false;
                            }
                        }
                    }
                });
            }
        });
    if let Some(covers) = &request.covers {
        // The colour marks where the provider's text starts and ends.
        let mut line = egui::text::LayoutJob::default();
        for part in [
            label("Allow for this run covers "),
            label(covers).color(colors().fg),
            label(format!(
                " until {} and its background work finish.",
                provider.name()
            )),
        ] {
            part.append_to(
                &mut line,
                ui.style(),
                Default::default(),
                egui::Align::Center,
            );
        }
        ui.add(egui::Label::new(line).wrap());
    }
    if let Some(note) = &request.note {
        ui.add(egui::Label::new(label(note)).wrap());
    }
    let response = request.answer();
    // Nobody would read the reason if the request were allowed.
    let told = request.reason.as_ref().map_or("", |s| s.trim()).to_owned();
    let buttons = ui.horizontal_wrapped(|ui| {
        let no = ui.button(if question { "Skip" } else { "Deny" });
        let mut yes = ui.add_enabled(
            response.is_some() && told.is_empty(),
            primary(request.action),
        );
        if !told.is_empty() {
            yes = yes.on_disabled_hover_text(TOLD_HINT);
        }
        let run = (request.covers.is_some())
            .then(|| ui.add_enabled(told.is_empty(), Button::new("Allow for this run")));
        let session = request.session.then(|| ui.button("Allow for this session"));
        for button in [Some(&no), Some(&yes), run.as_ref(), session.as_ref()]
            .into_iter()
            .flatten()
        {
            keyboard.visit(ui, button, button.rect);
        }
        (no, yes, run, session)
    });
    let (no, yes, run, session) = buttons.inner;
    let (mut typing, mut pointed) = (false, false);
    if let Some(reason) = &mut request.reason {
        let hint = format!("Tell {} what to change", provider.name());
        let (area, field) = answer_field(ui, reason, &hint, 1);
        art::field_name(&field, &hint);
        keyboard.visit(ui, &field, area);
        typing = ui.memory(|m| m.has_focus(field.id));
        pointed = field.clicked() || field.is_pointer_button_down_on();
    }
    // Shift+Tab from the message box reaches the buttons that allow first, and
    // a key still down when the window comes back would press one.
    let arrived = !keyboard.was_here && !pointed || !typing && !ui.input(|i| i.focused);
    if !question && keyboard.here && arrived && !no.has_focus() {
        no.request_focus();
        return None;
    }
    let reply = if no.clicked() || typing && ui.input(|i| i.key_pressed(Key::Enter)) {
        Some(if told.is_empty() {
            Reply::Decline
        } else {
            Reply::DeclineWith(told)
        })
    } else if yes.clicked() {
        response
    } else if run.is_some_and(|run| run.clicked()) {
        Some(Reply::ApproveRun)
    } else if session.is_some_and(|session| session.clicked()) {
        Some(Reply::ApproveSession)
    } else {
        None
    };
    // A refusal without the mouse counts at once.
    let refuses = |reply: &Reply| matches!(reply, Reply::Decline | Reply::DeclineWith(_));
    reply.filter(|reply| !keyboard.early && (!keyboard.unread || refuses(reply)))
}

/// The session, who asks there, and the number of the request.
type Asked = (usize, Provider, u64);

/// The requests in front of the user.
#[derive(Clone, Default)]
struct Front {
    /// Each with the time when it came there.
    requests: Vec<(Asked, f64)>,
    /// When any of them came or went, which moves the others too, and in which frame.
    since: f64,
    frame: u64,
    /// The last frame that drew them.
    seen: u64,
    /// The button went down too early, and is still down.
    begun: bool,
    /// When it last went down, and where.
    pressed: Option<(f64, egui::Pos2)>,
    /// Until then the clicks of a burst are for what was there when it began.
    kept: f64,
}

/// How long the clicks of a burst from before a request are kept from it.
const BURST: f64 = 1.;

/// Whether a click is for what stood there a moment ago, and which requests nobody can have read.
fn just_changed(ctx: &Context, requests: Vec<Asked>) -> (bool, Vec<Asked>) {
    let id = egui::Id::new("requests in front");
    let mut front: Front = ctx.data(|d| d.get_temp(id)).unwrap_or_default();
    let frame = ctx.cumulative_frame_nr();
    let (now, at, pressed, released, up) = ctx.input(|i| {
        let released = i.pointer.any_released();
        let up = !released && !i.pointer.any_down();
        let at = i.pointer.interact_pos().unwrap_or_default();
        (i.time, at, i.pointer.any_pressed(), released, up)
    });
    // Behind a file that fills the window they are out of sight.
    let hidden = frame > front.seen + 1;
    let old = front.requests.iter().map(|r| r.0);
    if hidden || !old.eq(requests.iter().copied()) {
        let came = |new: Asked| {
            let stays = front.requests.iter().find(|r| !hidden && r.0 == new);
            stays.copied().unwrap_or((new, now))
        };
        front = Front {
            requests: requests.into_iter().map(came).collect(),
            since: now,
            frame,
            // The other agent's request may have stayed, with the button down on it.
            begun: front.begun,
            kept: now + BURST,
            ..Default::default()
        };
        ctx.request_repaint();
    }
    front.seen = frame;
    // What the frame after it hears came while the first one was drawn, however long that took.
    let recent = |since: f64| now < since + motion::dialog::PAUSE;
    let moved = frame <= front.frame + 1 || recent(front.since);
    if pressed {
        // The second click of a double-click can come after the pause. Where the first one came
        // too early, nobody had read the request.
        let again = |(last, old): (f64, egui::Pos2)| {
            now < last + motion::dialog::PAUSE && at.distance(old) < motion::dialog::NEAR
        };
        if !moved && !front.pressed.is_some_and(again) {
            front.kept = 0.;
        }
        front.pressed = Some((now, at));
        front.begun = moved || now < front.kept;
    } else if up {
        front.begun = false;
    }
    // A key or a screen reader means one request, wherever that has moved.
    let early = released && (moved || front.begun);
    let unread = front.requests.iter().filter(|r| recent(r.1));
    let unread = unread.map(|r| r.0).collect();
    ctx.data_mut(|d| d.insert_temp(id, front));
    (early, unread)
}

/// The button went down on something else, as a menu or a dialog. When that closes, the second
/// click of a double-click lands on what was behind it.
fn pressed_elsewhere(ctx: &Context) {
    let id = egui::Id::new("requests in front");
    ctx.data_mut(|d| {
        let front = d.get_temp_mut_or_default::<Front>(id);
        front.kept = front.pressed.map_or(0., |(now, _)| now + BURST);
    });
}

pub(super) fn mode_button(ui: &mut Ui, icon: Icon, name: &str, active: bool, hint: &str) -> bool {
    chooser::toggle(ui, icon, name, active).tip(hint).clicked()
}

pub(super) const FREEHAND_HINT: &str = "FreeHand uses a short brief and a separate conversation for this model across chats. Files and permissions stay the same. Claude uses Bash only. Codex limits search, integrations and multi-agent tools. Turn off to resume the ordinary conversation.";

fn context_remaining(u: &model::Usage) -> Option<f32> {
    let used = u.used?;
    let limit = u.limit?;
    (limit > 0).then(|| limit.saturating_sub(used) as f32 / limit as f32)
}

fn context_button(ui: &mut Ui, u: &model::Usage, expanded: bool) -> Response {
    let fraction = context_remaining(u);
    // When expanded the readout is already beside the token counts.
    let show_label = fraction.is_some() && !expanded;
    let (r, resp) = ui.allocate_exact_size(
        vec2(if show_label { 78. } else { 22. }, 22.),
        egui::Sense::click(),
    );
    choice_background(ui, r, &resp, expanded, Color32::TRANSPARENT);
    let center = r.left_center() + vec2(11., 0.);
    ui.painter().circle_stroke(
        center,
        6.,
        Stroke::new(
            2_f32,
            if fraction.is_some() {
                colors().border
            } else {
                colors().faint
            },
        ),
    );
    if let Some(left) = fraction {
        let color = if left < 0.1 {
            colors().warn
        } else {
            colors().muted
        };
        if left > 0. {
            let arc = (0..=30)
                .map(|i| {
                    let a = std::f32::consts::TAU * (left * i as f32 / 30. - 0.25);
                    center + vec2(a.cos(), a.sin()) * 6.
                })
                .collect();
            ui.painter()
                .add(egui::Shape::line(arc, Stroke::new(2_f32, color)));
        }
        if show_label {
            ui.painter().text(
                center + vec2(11., 0.),
                egui::Align2::LEFT_CENTER,
                format!("{:.0}% left", left * 100.),
                FontId::proportional(11.5),
                color,
            );
        }
    }
    art::named(resp, "Context use and compaction")
}
fn context_counts(u: &model::Usage, display: fn(u64) -> String) -> String {
    format!(
        "{} / {} tokens",
        u.used.map_or_else(|| "—".into(), display),
        u.limit.map_or_else(|| "—".into(), display)
    )
}

fn parse_token_limit(text: &str) -> Option<f64> {
    let text = text.trim();
    let (value, scale) = if let Some(m) = text.strip_suffix(['M', 'm']) {
        (m, 1_000_000.)
    } else if let Some(k) = text.strip_suffix(['K', 'k']) {
        (k, 1_000.)
    } else {
        (text, 1.)
    };
    let n = value.trim().parse::<f64>().ok()? * scale;
    n.is_finite().then_some(n.round())
}

#[test]
fn context_counts_use_k_and_m_and_keep_exact_values() {
    let usage = model::Usage {
        used: Some(29_070),
        limit: Some(1_000_000),
    };
    assert_eq!(context_counts(&usage, token_count), "29.1K / 1M tokens");
    assert_eq!(
        context_counts(&usage, stats::number),
        "29,070 / 1,000,000 tokens"
    );
    assert_eq!(
        context_counts(&model::Usage::default(), token_count),
        "— / — tokens"
    );
    assert_eq!(token_count(999), "999");
    assert_eq!(token_count(1_000), "1K");
    assert_eq!(token_count(999_949), "999.9K");
    assert_eq!(token_count(999_950), "1M");
    assert_eq!(token_count(1_250_000), "1.25M");
    assert_eq!(format_token_limit(1_000_000.), "1M");
    assert_eq!(parse_token_limit("1.5m"), Some(1_500_000.));
    for n in [100_001., 999_999., 1_000_001., 10_000_000.] {
        assert_eq!(parse_token_limit(&format_token_limit(n)), Some(n));
    }
    assert_eq!(parse_token_limit("125.125K"), Some(125_125.));
    assert_eq!(parse_token_limit("200k"), Some(200_000.));
    assert_eq!(parse_token_limit("200000"), Some(200_000.));
    assert_eq!(parse_token_limit("K"), None);
}

fn context_settings(
    ui: &mut Ui,
    u: &model::Usage,
    has_thread: bool,
    profile: &mut model::Profile,
) -> bool {
    let mut compact = false;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 8.;
        if let Some(left) = context_remaining(u) {
            ui.label(
                label(format!("{:.0}% left", left * 100.)).color(if left < 0.1 {
                    colors().warn
                } else {
                    colors().accent
                }),
            );
        }
        ui.label(label(context_counts(u, token_count)))
            .on_hover_text(context_counts(u, stats::number));
        let mut custom = profile.compact.is_some();
        let limit_switch = ui
            .allocate_ui_with_layout(
                vec2(168., 24.),
                egui::Layout::top_down(egui::Align::Min),
                |ui| preferences::setting_switch(ui, &mut custom, "Auto-compact limit"),
            )
            .inner;
        if limit_switch.changed() {
            profile.compact = custom.then_some(100_000);
        }
        ui.allocate_ui_with_layout(
            vec2(86., 24.),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                if let Some(limit) = &mut profile.compact {
                    ui.add(
                        egui::DragValue::new(limit)
                            .range(100_000..=10_000_000)
                            .speed(1000)
                            .custom_formatter(|n, _| format_token_limit(n))
                            .custom_parser(parse_token_limit),
                    )
                    .on_hover_text(format!("{} tokens", stats::number(*limit)));
                } else {
                    ui.label(label("Default"));
                }
            },
        );
        compact = ui
            .add_enabled(has_thread, Button::new("Compact now"))
            .clicked();
    });
    ui.label(label(
        "Compaction summarizes earlier context in this conversation.",
    ));
    compact
}
/// A turn left waiting for background agents stays in the agent list.
pub(super) fn turn_line(job: &Job) -> Option<Provider> {
    let p = job.route.provider();
    (!job.sides[p as usize].finished && !job.background()).then_some(p)
}

fn activity_id(idx: usize) -> egui::Id {
    egui::Id::new(("turn activity", idx))
}

pub(super) fn activity_expanded(ctx: &Context, idx: usize) -> bool {
    ctx.data(|d| d.get_temp(activity_id(idx)).unwrap_or(true))
}

pub(super) fn reset_activity(ctx: &Context, idx: usize) {
    ctx.data_mut(|d| d.remove::<bool>(activity_id(idx)));
}

// One compact control immediately above Stop. Keep elapsed time and errors
// visible even when the current step is too long to fit the chat.
fn turn_status(ui: &mut Ui, idx: usize, job: &Job, route: Route, prefs: crate::store::Appearance) {
    let p = job.route.provider();
    let live = &job.sides[p as usize];
    let waiting = !live.requests.is_empty();
    let (pulse, stalled) = if waiting {
        Default::default()
    } else {
        super::transcript::pulse(job, live)
    };
    let peer = format!("Waiting for {}", model::other(p).name());
    let status = if job.stopping() {
        "Stopping…"
    } else if waiting {
        "Waiting for you"
    } else if job.waiting_on_peer() {
        &peer
    } else if stalled {
        "No recent activity"
    } else if let Some(step) = live.steps.iter().rfind(|s| s.open()) {
        step.title()
    } else if live.activity.is_empty() {
        "Preparing…"
    } else {
        live.activity.as_str()
    };
    let working = !waiting && !stalled && !job.stopping();
    // What holds the turn up, such as "Claude is retrying", comes before the list.
    let held = ["Waiting", "Compacting", p.name()];
    let held = !working || held.iter().any(|s| status.starts_with(s));
    let todo = super::transcript::todos::progress(&live.todos).filter(|_| !held);
    let doing = todo.as_deref().unwrap_or(status);
    // A queued turn can run on a different provider from the next draft.
    let text = if route != job.route && !doing.starts_with(p.name()) {
        format!("{} · {doing}", p.name())
    } else {
        doing.to_owned()
    };
    let size = f32::from(prefs.chat_size);
    let ink = if waiting || stalled {
        colors().warn
    } else {
        colors().fg
    };
    let font = FontId::proportional(size);
    let meta = FontId::proportional(12.);
    let failures = live.steps.iter().filter(|s| s.failed).count();
    let elapsed = if stalled && let Some(last) = live.heard {
        model::span(last.elapsed().as_secs())
    } else {
        model::span(job.elapsed().as_secs())
    };
    let time = ui
        .painter()
        .layout_no_wrap(elapsed, meta.clone(), colors().muted);
    let error = (failures != 0).then(|| {
        ui.painter()
            .layout_no_wrap(format!("{failures} failed"), meta, colors().red)
    });
    let toggle = !waiting && !(live.steps.is_empty() && live.todos.is_empty());
    let expanded = activity_expanded(ui.ctx(), idx);
    let icon = if expanded { Icon::Down } else { Icon::Right };
    let trailing = time.size().x
        + 9.
        + error.as_ref().map_or(0., |e| e.size().x + 8.)
        + if toggle { 20. } else { 6. };
    let width = ui
        .painter()
        .layout_no_wrap(text.clone(), font.clone(), ink)
        .size()
        .x;
    // Keep space for the live step list on short windows.
    let typing =
        ui.ctx().content_rect().height() >= 620. && ui.available_width() >= trailing + 160.;
    let sign = working.then(|| Sign::of(job)).flatten();
    let place = if typing { 56. } else { size + 13. };
    // The place of the sign stays, so that the words do not move when it goes.
    let inset = place + dots::SIZE + 7.;
    let height = if typing { 48. } else { (size + 12.).max(28.) };
    let width = (inset + width.ceil() + trailing).min(ui.available_width());
    let sense = if toggle {
        egui::Sense::click()
    } else {
        egui::Sense::hover()
    };
    let (row, response) = ui.allocate_exact_size(vec2(width, height), sense);
    let paint = ui.painter();
    if toggle {
        choice_background(ui, row, &response, false, Color32::TRANSPARENT);
    }
    if typing {
        let rect = egui::Rect::from_center_size(row.left_center() + vec2(26., 0.), vec2(48., 48.));
        let pose = if working {
            mascot::Pose::Code
        } else {
            mascot::Pose::Idle
        };
        pose.still(ui, rect);
    } else {
        let flick = if waiting || stalled {
            Flick::Waiting
        } else {
            Flick::Working
        };
        flick.draw(paint, row.left_center() + vec2(5. + size * 0.5, 0.), 16.);
    }
    // Flick sits still beside the dots. One sign that moves is enough.
    let at = row.left_center() + vec2(place + dots::SIZE * 0.5, 0.);
    if let Some(sign) = sign {
        dots::paint(paint, at, dots::SIZE, sign);
    } else {
        let ink = if waiting || stalled {
            colors().warn
        } else {
            colors().good
        };
        paint.circle_filled(at, size * 0.22, ink);
    }
    let mut line = row;
    line.min.x += inset;
    line.max.x -= trailing;
    chrome::line(paint, line, &text, font, ink);
    let mut at = line.right_center() + vec2(9., 0.);
    paint.galley(
        at - vec2(0., time.size().y * 0.5),
        time.clone(),
        colors().muted,
    );
    at.x += time.size().x + 8.;
    if let Some(error) = error {
        paint.galley(at - vec2(0., error.size().y * 0.5), error, colors().red);
    }
    let hint = format!("{} · {status}\n{pulse}", p.name());
    if toggle {
        icon.draw(
            paint,
            row.right_center() - vec2(9., 0.),
            12.,
            colors().muted,
        );
        let verb = if expanded { "Hide" } else { "Show" };
        let count = if live.steps.is_empty() {
            "task list".into()
        } else {
            model::count(live.steps.len(), "step")
        };
        if art::named(response, &format!("{verb} {count}\n{}", hint.trim_end())).clicked() {
            ui.data_mut(|d| d.insert_temp(activity_id(idx), !expanded));
            ui.ctx().request_repaint();
        }
    } else {
        response.on_hover_text(hint.trim_end());
    }
    ui.ctx().request_repaint_after(Duration::from_secs(1));
}

// An explicit insertion (Reply, Ask or a file reference) should leave the
// next keystroke after the inserted text. Ordinary tab switches preserve the
// user's cursor and selection instead.
pub(super) fn focus_end(ctx: &Context, idx: usize) {
    focus_at(ctx, idx, usize::MAX);
}

/// Like [`focus_end`], with the caret at a character index instead.
pub(super) fn focus_at(ctx: &Context, idx: usize, at: usize) {
    let id = egui::Id::new(("prompt", idx));
    ctx.data_mut(|d| d.insert_temp(id.with("focus at"), at));
    ctx.request_repaint();
}

/// Where the caret was last left in a session's draft, as a character index.
/// With a selection, its end, so nothing selected is replaced.
pub(super) fn caret(ctx: &Context, idx: usize) -> Option<usize> {
    let state = TextEdit::load_state(ctx, egui::Id::new(("prompt", idx)))?;
    let range = state.cursor.char_range()?;
    Some(range.primary.index.max(range.secondary.index))
}

/// Step from the earlier prompt in an otherwise empty message box to an older
/// or newer one. Of equal prompts only the last counts.
fn recall(ctx: &Context, s: &model::Session, at: Option<usize>) -> Option<usize> {
    if at.is_none() && !s.draft.text.is_empty() {
        return None;
    }
    let sent = |&n: &usize| {
        let e = &s.history[n];
        let again = |later: &Entry| later.input && later.body == e.body;
        e.input && !e.body.trim().is_empty() && !s.history[n + 1..].iter().any(again)
    };
    let pressed =
        |key| ctx.input_mut(|i| i.modifiers.is_none() && i.consume_key(egui::Modifiers::NONE, key));
    if pressed(Key::ArrowUp) {
        let end = at.unwrap_or(s.history.len());
        (0..end).rev().find(sent).or(at)
    } else if pressed(Key::ArrowDown) {
        (at? + 1..s.history.len()).find(sent)
    } else {
        at
    }
}

// Keep short drafts compact. Longer drafts wrap with the same line spacing
// as a message. The main and queue editors have independent scroll positions,
// cursors and undo histories.
fn draft_field(
    ui: &mut Ui,
    text: &mut String,
    id: egui::Id,
    size: f32,
    hint: &str,
    lines: usize,
) -> Response {
    let line_height = (size * 1.6).round();
    let at = ui.data_mut(|d| d.remove_temp::<usize>(id.with("focus at")));
    if let Some(at) = at {
        let mut state = TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
        let end = egui::text::CCursor::new(at.min(text.chars().count()));
        state
            .cursor
            .set_char_range(Some(egui::text::CCursorRange::one(end)));
        state.store(ui.ctx(), id);
        ui.memory_mut(|m| m.request_focus(id));
    }
    let mut layout = |ui: &Ui, buf: &dyn egui::TextBuffer, width: f32| {
        let mut job = egui::text::LayoutJob::simple(
            buf.as_str().to_owned(),
            FontId::proportional(size),
            colors().fg,
            width,
        );
        for section in &mut job.sections {
            section.format.line_height = Some(line_height);
            section.format.valign = egui::Align::Center;
        }
        ui.fonts_mut(|f| f.layout_job(job))
    };
    ScrollArea::vertical()
        .id_salt(id.with("draft scroll"))
        .min_scrolled_height(line_height * 2.)
        .max_height(line_height * lines as f32 + 4.)
        .show(ui, |ui| {
            let response = ui.add(
                caret::multiline(ui, id, text)
                    .desired_width(f32::INFINITY)
                    .desired_rows(2)
                    .font(FontId::proportional(size))
                    .layouter(&mut layout)
                    .frame(false)
                    .hint_text(RichText::new(hint).size(size).color(colors().faint)),
            );
            if at.is_some() {
                ui.scroll_to_cursor(Some(egui::Align::BOTTOM));
            }
            response
        })
        .inner
}

impl App {
    /// Add a paragraph to the draft in front, ready to type after it.
    pub(super) fn add_to_draft(&mut self, ctx: &Context, text: &str) {
        self.hide_chat = false;
        self.add_to_draft_of(ctx, self.desk.active, text);
    }

    pub(super) fn add_to_draft_of(&mut self, ctx: &Context, i: usize, text: &str) {
        let draft = &mut self.desk.sessions[i].draft.text;
        while !draft.is_empty() && !draft.ends_with("\n\n") {
            draft.push('\n');
        }
        draft.push_str(text);
        focus_end(ctx, i);
        self.changed(ctx);
    }

    pub(super) fn chat(&mut self, ui: &mut Ui, ctx: &Context) {
        self.sync_stacks();
        self.leave_info(ctx);
        let index = self.desk.active;
        let s = self.desk.session();
        let show_file = self.explorer[&index].active.is_some();
        chrome::strip(ui, |ui| {
            ui.set_height(32.);
            ui.add_space(16.);
            ui.add(egui::Label::new(label("Chat").family(bold()).size(12.5)).selectable(false))
                .on_hover_text(s.name());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_space(9.);
                let more = Icon::More.button(ui, 25., false, "Session actions");
                egui::Popup::menu(&more)
                    .frame(chrome::menu_frame(ui.ctx()))
                    .show(|ui| {
                        ui.set_width(168.);
                        ui.spacing_mut().item_spacing.y = 0.;
                        if chrome::menu_row(ui, Icon::Chart, "Usage", None, false).clicked() {
                            self.dialog = Dialog::Stats;
                            ui.close();
                        }
                        if chrome::menu_row(ui, Icon::TextQuote, "Commands", None, false).clicked()
                        {
                            self.dialog = Dialog::Help;
                            ui.close();
                        }
                        if chrome::menu_row(ui, Icon::Package, "Providers", None, false).clicked() {
                            self.dialog = Dialog::Setup;
                            ui.close();
                        }
                    });
                if show_file
                    && Icon::File
                        .button(
                            ui,
                            25.,
                            false,
                            if self.hide_editor {
                                "Show editor"
                            } else {
                                "Hide editor"
                            },
                        )
                        .clicked()
                {
                    self.hide_editor = !self.hide_editor;
                }
            });
        });
        let width = ui.available_width();
        let inset = if width < 365. {
            9.
        } else {
            (width * 0.058).min(24.)
        };
        let margin = inset.max((width - self.desk.appearance.width as f32) * 0.5);
        let mut content = ui.available_rect_before_wrap().shrink2(vec2(margin, 0.));
        content.min.y += 2.;
        content.max.y -= 9.;
        ui.scope_builder(egui::UiBuilder::new().max_rect(content), |ui| {
            ui.set_min_size(ui.available_size());
            self.chat_find_bar(ui);
            if BOTH
                .iter()
                .any(|p| self.background_jobs.contains_key(&(index, *p)))
            {
                self.background_bar(ui, index, ctx);
            }
            if self.explorer[&index].docs.iter().any(Document::dirty) {
                ui.colored_label(colors().warn, "Unsaved edits stay local");
            }
            let size_id = egui::Id::new(("composer height", index));
            let desired = ctx.data(|d| d.get_temp::<f32>(size_id)).unwrap_or(108.);
            // Give the controls priority over transcript space when a question
            // or a long rule shares the minimum-height window.
            let tall = self.session_jobs(index).any(|job| {
                job.sides.iter().any(|side| {
                    side.requests.front().is_some_and(|r| {
                        !r.questions.is_empty()
                            || r.covers.is_some()
                            || r.note.is_some()
                            || r.plan.is_some()
                    })
                })
            });
            let reserve = if tall && content.height() < 560. {
                16.
            } else {
                72.
            };
            let height = desired.min((ui.available_height() - reserve).max(170.));
            // A chat with a right margin lists its agents there instead.
            let agents_here = !super::transcript::beside(margin);
            let panel = egui::TopBottomPanel::bottom("compose")
                .exact_height(height)
                .resizable(false)
                .show_separator_line(false)
                .frame(
                    Frame::new()
                        .fill(colors().canvas)
                        .inner_margin(egui::Margin {
                            top: 7,
                            ..Default::default()
                        }),
                )
                .show_inside(ui, |ui| {
                    let controls = ScrollArea::vertical()
                        .id_salt(("controls", index))
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            if agents_here {
                                self.agent_list(ui);
                            }
                            self.composer(ui, ctx, content.height() * 0.5)
                        });
                    let measured = controls.content_size.y.ceil() + 10.;
                    if (desired - measured).abs() > 1. {
                        ctx.data_mut(|d| d.insert_temp(size_id, measured));
                        ctx.request_discard("composer resized");
                    }
                });
            self.composer_area = Some(panel.response.rect);
            self.transcript(ui, ctx, margin);
            self.session_info(ctx, content);
        });
    }

    pub(super) fn welcome(&mut self, ui: &mut Ui, ctx: &Context) {
        use egui::{Align2, FontId, Sense, vec2};
        let s = self.desk.session();
        let empty = s.folders.is_empty();
        let name = s
            .folders
            .first()
            .map_or_else(|| "initd".into(), |d| file_name(d));
        let height = ui.available_height();
        let ex = &self.explorer[&self.desk.active];
        let changed = ex
            .workspace
            .repos
            .iter()
            .map(|r| r.changes.count)
            .sum::<usize>();
        let first = empty && BOTH.iter().all(|&p| !self.setup.ready(p));
        let mut pick = false;
        let summary = if first {
            "Open a folder or connect a provider.".to_owned()
        } else if empty {
            "Start in the Files sidebar.".to_string()
        } else if ex.loading {
            "Reading folders…".into()
        } else if s.folders.len() > 1 {
            format!("{} folders  ·  {changed} changed", s.folders.len())
        } else if ex.workspace.repos.is_empty() {
            "Local folder".into()
        } else {
            format!(
                "{changed} changed  ·  {} {}",
                ex.workspace.repos.len(),
                if ex.workspace.repos.len() == 1 {
                    "repository"
                } else {
                    "repositories"
                }
            )
        };
        let was_daily = self.desk.news.app.daily;
        let mut daily = was_daily;
        let mut example = None;
        let suggest = !empty && s.draft.text.trim().is_empty() && s.draft.images.is_empty();
        let width = ui.available_width().min(360.);
        let controls = if first {
            290.
        } else if suggest {
            289.
        } else if empty {
            250.
        } else {
            184.
        };
        let side = if height >= controls + 114. { 96. } else { 48. };
        let greet = (empty || suggest)
            && height >= controls + side + 8.
            && self.session_jobs(self.desk.active).next().is_none();
        let content_height = controls + if greet { side + 8. } else { 0. };
        ui.add_space(((height - content_height) * 0.5).clamp(0., 260.));
        ui.vertical_centered(|ui| {
            if greet {
                mascot::welcome_sized(ui, &s.id, side);
                ui.add_space(5.);
            }
            ui.label(
                RichText::new(chrome::short(&name, 26))
                    .size(22.)
                    .family(bold()),
            );
            ui.label(label(summary).size(12.5));
            if first {
                pick = ui.add(primary("Open folder").min_size(vec2(width, 32.))).clicked();
            }
            ui.label(label("Chats and files you attach are saved locally without encryption.").size(12.))
                .on_hover_text("Providers receive your prompts and can keep separate records. See Local data in the README for removal steps.");
            ui.add_space(4.);
            for p in BOTH {
                let index = p as usize;
                let info = &self.setup.info[index];
                let ready = self.setup.ready(p);
                let (sign, state) = if self.setup.connections[index].running() {
                    (Some(Sign::Work), "Setting up…")
                } else if self.setup.updating[index] {
                    (Some(Sign::Work), "Updating")
                } else if self.setup.checking[index] {
                    (Some(Sign::Load), "Checking")
                } else if ready {
                    (None, "Ready")
                } else if self.setup.needs_models(p) {
                    (None, "Load models")
                } else if info.exe.as_os_str().is_empty() {
                    (None, "Set up")
                } else {
                    (None, "Sign in")
                };
                let (r, resp) = ui.allocate_exact_size(vec2(width, 31.), Sense::click());
                let painter = ui.painter();
                choice_background(ui, r, &resp, false, colors().bar);
                let mark = r.left_center() + vec2(16., 0.);
                if ready {
                    painter.circle_filled(mark, 6.3, colors().good);
                    Icon::Check.draw(painter, mark, 11., colors().canvas);
                } else {
                    let (icon, ink) = Icon::route(Route::Single(p));
                    icon.draw(painter, mark, 16., ink);
                }
                painter.text(
                    r.left_center() + vec2(30., 0.),
                    Align2::LEFT_CENTER,
                    if p == Provider::Claude {
                        "Claude Code"
                    } else {
                        "Codex"
                    },
                    FontId::proportional(13.),
                    colors().fg,
                );
                let said = painter.text(
                    r.right_center() - vec2(24., 0.),
                    Align2::RIGHT_CENTER,
                    state,
                    FontId::proportional(12.),
                    colors().muted,
                );
                if let Some(sign) = sign {
                    let at = said.left_center() - vec2(5. + dots::SMALL * 0.5, 0.);
                    dots::late(painter, resp.id, at, dots::SMALL, sign);
                }
                Icon::Right.draw(
                    painter,
                    r.right_center() - vec2(12., 0.),
                    13.,
                    colors().muted,
                );
                if art::named(resp, &format!("{} · {state}", p.name())).clicked() {
                    self.dialog = if self.setup.connect_action(p).is_some() {
                        Dialog::Connect(p)
                    } else {
                        Dialog::Setup
                    };
                }
            }
            if empty {
                ui.add_space(8.);
                ui.allocate_ui_with_layout(vec2(width, 24.), egui::Layout::top_down(egui::Align::Min), |ui| {
                    preferences::setting_switch(ui, &mut daily, "Check for initd updates")
                });
                ui.label(label("Check GitHub daily while open. Downloads are manual.").size(12.));
            }
            if suggest {
                ui.add_space(13.);
                for prompt in [
                    "Summarise what changed on this branch",
                    "Review the uncommitted changes",
                    "What should I look at next here?",
                ] {
                    let (r, resp) = ui.allocate_exact_size(vec2(width, 24.), Sense::click());
                    choice_background(ui, r, &resp, false, Color32::TRANSPARENT);
                    Icon::Right.draw(
                        ui.painter(),
                        r.left_center() + vec2(16., 0.),
                        12.,
                        colors().muted,
                    );
                    ui.painter().text(
                        r.left_center() + vec2(30., 0.),
                        Align2::LEFT_CENTER,
                        prompt,
                        FontId::proportional(13.5),
                        colors().fg,
                    );
                    if art::named(resp, &format!("Use this draft · {prompt}")).clicked() {
                        example = Some(prompt);
                    }
                }
            }
            ui.add_space(13.);
            ui.label(
                label(format!(
                    "{}  Message      {}  Search      {}  Files",
                    shortcut("L"),
                    shortcut("K"),
                    shortcut("1")
                ))
                .size(11.5)
                .color(colors().faint),
            );
        });
        if pick {
            self.pick(ctx);
        }
        if daily != was_daily {
            self.desk.news.app.daily = daily;
            self.changed(ctx);
        }
        if let Some(prompt) = example {
            self.desk.session_mut().draft.text = prompt.into();
            focus_end(ctx, self.desk.active);
            self.changed(ctx);
        }
    }
    fn composer(&mut self, ui: &mut Ui, ctx: &Context, max_question_height: f32) {
        if self.dialog == Dialog::None {
            self.learning.stop_button(ui);
        }
        let chat_size = self.desk.appearance.chat_size as f32;
        let idx = self.desk.active;
        let mut changed = false;
        let mut enter = std::mem::take(&mut self.focus_request);
        let asked = self.asking.take();
        let mut waiting = false;
        let mut badge = hints::workspace(ctx);
        if asked.is_some() && !self.covered() {
            // A key that is still down was not pressed for this request, and
            // ⌘Enter is for the message box. egui would press a button with both.
            ctx.input_mut(|i| {
                i.events.retain(|event| match event {
                    egui::Event::Key {
                        key: Key::Enter | Key::Space,
                        repeat,
                        modifiers,
                        ..
                    } => !repeat && modifiers.is_none(),
                    egui::Event::Key { key, repeat, .. } => {
                        !repeat || key.name().parse::<u8>().is_err()
                    }
                    _ => true,
                });
            });
        }
        let mut link = None;
        let front = BOTH.into_iter().filter_map(|p| {
            let job = self.jobs.get(&idx).filter(|j| j.route.provider() == p);
            let job = job.or_else(|| self.background_jobs.get(&(idx, p)))?;
            Some((idx, p, job.sides[p as usize].requests.front()?.id))
        });
        let (early, unread) = just_changed(ctx, front.collect());
        let mut elsewhere = ctx.input(|i| i.pointer.any_pressed());
        for p in BOTH {
            if let Some(job) = self
                .jobs
                .get_mut(&idx)
                .filter(|j| j.route.provider() == p)
                .or_else(|| self.background_jobs.get_mut(&(idx, p)))
            {
                let requests = &mut job.sides[p as usize].requests;
                let count = requests.len();
                if let Some(request) = requests.front_mut() {
                    let this = (idx, p, request.id);
                    let mut keyboard = Keyboard {
                        enter: std::mem::take(&mut enter),
                        was_here: asked == Some(this),
                        here: false,
                        early,
                        unread: unread.contains(&this),
                    };
                    // `push_id` would give its text box a new id, and take the focus from it,
                    // when the other provider asks something above.
                    let place = egui::UiBuilder::new().id(("request", this));
                    let shown = ui.scope_builder(place, |ui| {
                        let height = max_question_height;
                        provider_request(ui, p, request, count, height, &mut keyboard, &mut link)
                    });
                    elsewhere &= !ui.rect_contains_pointer(shown.response.rect);
                    if std::mem::take(&mut badge) {
                        let at = shown.response.rect.right_top() + vec2(-10., 9.);
                        hints::badge(ctx, at, "J");
                    }
                    if let Some(answer) = shown.inner {
                        requests.pop_front().unwrap().respond(answer);
                        // initd's own questions are read in the next frame.
                        ctx.request_repaint();
                    } else {
                        waiting |= keyboard.was_here;
                        self.asking = self.asking.or(keyboard.here.then_some(this));
                    }
                    ui.separator();
                }
            }
        }
        if elsewhere {
            pressed_elsewhere(ctx);
        }
        self.plan_link = link;
        // The next key must not answer a request that took this one's place.
        if asked.is_some() && self.asking.is_none() {
            let held = ctx.input(|i| i.key_down(Key::Enter) || i.key_down(Key::Space));
            match (waiting, self.covered()) {
                (false, true) => self.dialog_return_focus = Some(egui::Id::new(("prompt", idx))),
                (false, false) if !held => {
                    self.focus_prompt = true;
                    self.returned = Some(Instant::now());
                }
                (true, false) => {}
                _ => self.asking = asked,
            }
        }
        #[cfg(any(windows, target_os = "macos"))]
        self.setup_status(ui);
        let session_id = egui::Id::new(("prompt", idx));
        let keys = !self.covered();
        let active_job = self.jobs.get(&idx).filter(|job| turn_line(job).is_some());
        let editing = queue::edited(ctx, self.desk.session());
        let mut steer = false;
        if let Some((_, p, text)) = &self.desk.session().steering {
            inset().inner_margin(7).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(
                    label(format!("Waiting for {} to read correction…", p.name()))
                        .color(colors().accent),
                );
                ui.add(egui::Label::new(text).truncate())
                    .on_hover_text(text);
            });
        } else if keys
            && !editing
            && !self.documents.pending(self.desk.session())
            && !self.paint.saving(idx)
            && let Some(job) = active_job
            && !self.desk.session().draft.text.trim().is_empty()
        {
            let provider = job.route.provider().name();
            let target = job.steer_target(self.desk.session());
            let reason = job.steer_input(self.desk.session(), None).err();
            ui.push_id(("steer", idx, target), |ui| {
                ui.horizontal(|ui| {
                    steer = ui.add_enabled(target.is_some(), primary("Steer now"))
                        .on_disabled_hover_text(reason.unwrap_or_default())
                        .on_hover_text(format!("Send this text to the active {provider} turn with its current settings. No extra macro."))
                        .clicked();
                    let hint = reason.map_or_else(|| format!("Use the current {provider} turn’s settings"), String::from);
                    ui.add(egui::Label::new(label(&hint)).truncate()).on_hover_text(hint);
                });
            });
        }
        let dropping = self.takes_drop(ctx) && ctx.input(|i| !i.raw.hovered_files.is_empty());
        let mut compact = self.compact_first(ui);
        let unsent = self.unsent(ui);
        let route = self.desk.session().order.route;
        if let Some(job) = active_job {
            turn_status(ui, idx, job, route, self.desk.appearance);
        }
        let hold = queue::Hold {
            background: self.waiting_for_background(idx),
            git: self.git_work(&self.desk.session().folders),
            undo: self.undoing(&self.desk.session().folders),
            automations: self.automated(idx),
        };
        let queue = queue::show(
            ui,
            self.desk.session_mut(),
            session_id,
            chat_size,
            keys,
            active_job,
            hold,
        );
        changed |= queue.changed;
        let must_wait = self.prompt_must_wait() || queue.editing;
        let clear_held = self.can_clear_held_context() && !queue.editing;
        let s = &mut self.desk.sessions[idx];
        // While this chat's own turn runs, the send button is its Stop. Enter
        // still opens local commands and Ctrl+Enter still queues the draft.
        let running = active_job.map(|j| (j.route.provider(), j.stopping()));
        let mut stop = false;
        let mut edit_macro = None;
        let before = s.order.clone();
        let mut submit = false;
        let mut enqueue = false;
        let mut preview = None;
        let mut attach = false;
        let mut paste = false;
        let mut explore = false;
        let selected = ctx.memory(|m| m.has_focus(session_id));
        if !self.desk.appearance.reply_suggestions
            || must_wait
            || s.paused
            || s.staged
            || s.order.freehand()
            || !s.draft.text.is_empty()
            || !s.draft.images.is_empty()
            || s.suggestion
                .as_ref()
                .is_some_and(|(p, _)| *p != s.order.route.provider())
        {
            s.suggestion = None;
        }
        let ghost = s
            .suggestion
            .as_ref()
            .and_then(|(_, slot)| slot.get())
            .cloned();
        // Escape can surrender focus before the composer is drawn.
        if keys
            && ghost.is_some()
            && (selected || ctx.memory(|m| m.had_focus_last_frame(session_id)))
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape))
        {
            s.suggestion = None;
            ctx.memory_mut(|m| m.request_focus(session_id));
        }
        // Editing a recalled prompt makes it an ordinary draft. One for the
        // other provider switches the chat only while it is in the box.
        let key = session_id.with("recalled");
        let held = ctx
            .data(|d| d.get_temp::<Option<(usize, Route)>>(key))
            .flatten()
            .filter(|&(n, _)| s.history.get(n).is_some_and(|e| e.body == s.draft.text));
        let at = held.map(|(n, _)| n);
        let route = held
            .filter(|_| model::addressed(&s.draft.text).is_some())
            .map_or(s.order.route, |(_, route)| route);
        let recalled = if keys && selected {
            recall(ctx, s, at)
        } else {
            at
        };
        if recalled != at {
            s.draft.text = recalled.map_or_else(String::new, |n| s.history[n].body.clone());
            s.order.route = route;
            focus_end(ctx, idx);
            changed = true;
        }
        ctx.data_mut(|d| d.insert_temp(key, recalled.map(|n| (n, route))));
        let escaped = ctx.memory(|m| m.had_focus_last_frame(session_id))
            && ctx.input(|i| i.key_pressed(Key::Escape));
        if keys && (selected || escaped) {
            if let Some(text) = &ghost
                && s.suggestion.is_some()
                && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Tab))
            {
                s.draft.text.clone_from(text);
                s.suggestion = None;
                focus_end(ctx, idx);
                changed = true;
            }
            // The arrows cannot serve the menu and earlier prompts at once.
            if recalled.is_none() {
                changed |= self.suggestions.complete(
                    ui,
                    session_id,
                    s,
                    &self.explorer[&idx],
                    &self.setup.info,
                );
            }
            // Shift+Enter stays with the text box, which adds a line.
            enqueue = ctx.input_mut(|i| {
                !i.modifiers.shift
                    && (i.consume_key(egui::Modifiers::CTRL, Key::Enter)
                        || i.consume_key(egui::Modifiers::COMMAND, Key::Enter))
            });
            submit = !enqueue
                && ctx.input_mut(|i| {
                    !i.modifiers.shift && i.consume_key(egui::Modifiers::NONE, Key::Enter)
                })
                // Pressed for a request that had just gone.
                && self.returned.is_none_or(|t| t.elapsed() > Duration::from_millis(700));
            // egui-winit consumes the paste key press to read text. Its release
            // still arrives for image-only clipboards on both desktop platforms.
            if ctx.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Paste(_)))) {
                self.paint.text_paste = true;
            }
            if ctx.input(|i| i.key_released(Key::V)) {
                paste = ctx.input(|i| i.modifiers.command) && !self.paint.text_paste;
                self.paint.text_paste = false;
            }
        }
        changed |= self.documents.poll(s);
        let focus = motion::shown(ctx, session_id.with("focus"), selected, motion::TOUCH);
        let outline = mix(colors().border, colors().accent, 0.30 * focus);
        let composer = Frame::new()
            // Keep both antialiased edges inside the controls' scroll clip.
            .outer_margin(egui::Margin::symmetric(2, 0))
            .inner_margin(egui::Margin::symmetric(13, 10))
            .corner_radius(12)
            .fill(colors().bar)
            .stroke(Stroke::new(1_f32, outline))
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing = egui::vec2(2., 3.);
                let width = ui.available_width();
                let corner = ui.max_rect().right_top();
                let corner = egui::Rect::from_min_size(corner - vec2(24., 0.), vec2(24., 24.));
                self.focus_prompt |= info::button(ui, &mut self.info, corner);
                // What starts beside the button leaves room for it.
                let beside = |ui: &mut Ui| {
                    let free = ui.cursor().top() >= corner.bottom();
                    ui.set_max_width(if free { width } else { width - 28. });
                };
                beside(ui);
                let target=model::addressed(&s.draft.text).map(|(p,_)|p);
                if s.draft.group.as_ref().is_some_and(|(p,_)|Some(*p)!=target){s.draft.group=None;}
                let peer=crate::coordination::invited(&s.draft.text,target.unwrap_or(s.order.primary()));
                if target.is_some() || peer.is_some() || self.setup.info.iter().all(|info|info.signed_in) {
                    ui.horizontal_wrapped(|ui|{
                        ui.spacing_mut().item_spacing.x=6.;

                        for who in BOTH {
                            let name=format!("@{}",who.name());
                            let ink=if peer.is_some() || target==Some(who){colors().fg}else{colors().muted};
                            if chrome::tinted(ui,Some(Icon::route(Route::Single(who))),&name,ink,false,FontId::proportional(12.5))
                                .on_hover_text(format!("Ask {} directly. Mention the other in your question to invite both. Preview before sending.",who.name())).clicked(){
                                if target==Some(who){
                                    s.draft.text=model::addressed(&s.draft.text).unwrap().1.to_owned();
                                    s.draft.group=None;
                                }else{s.draft.address(who,None);}
                                s.suggestion=None;
                                focus_end(ctx,idx);
                                changed=true;
                            }
                        }
                        if let Some(q)=peer{
                            let caption=if width>410. { format!("{} + {} · Shares chat text",model::other(q).name(),q.name()) }else{"Both · Shares chat".into()};
                            ui.label(label(&caption)).on_hover_text("Both accounts receive this question and can retrieve earlier chat text. Attachments go to the first provider only.");
                        }else if let Some(to)=model::addressed(&s.draft.text).map(|(p,_)|p){
                            if s.draft.text.trim_start().len()>to.name().len()+1 {s.order.route=Route::Single(to);}
                            if width>410. {ui.label(label(if s.draft.group.is_some(){"Includes chat text"}else{"Recent chat text"}));}
                        }else if width>490. {ui.label(label("Mention one or both"));}
                    });
                }
                beside(ui);
                let p = s.order.route.provider();
                let i = p as usize;
                let freehand = self.desk.freehand_models[i].contains(&s.order.profiles[i].model);
                if self.expand_settings {
                    let thread = s.thread(p, freehand);
                    let usage = thread.usage.clone();
                    let has_thread = thread.id.is_some();
                    compact |= context_settings(ui, &usage, has_thread, &mut s.order.profiles[i]);
                }
                beside(ui);
                let profile = &s.order.profiles[i];
                let text = if profile.includes_project(&s.folders) {
                    self.desk
                        .skills
                        .compose(&s.folders, p, &profile.model, &profile.steering)
                } else {
                    profile.steering.clone()
                };
                if freehand
                    || !text.is_empty()
                    || !s.draft.text.is_empty()
                    || !s.draft.images.is_empty()
                {
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.x = 10.;
                        if ui
                            .link(label("Preview prompt").color(colors().accent))
                            .clicked()
                        {
                            self.dialog = Dialog::PromptPreview;
                        }
                        if freehand {
                            ui.label(label("FreeHand").color(colors().fg));
                        }
                        let attached = |p: &PathBuf| paint::is_image(p) || crate::markitdown::extension(p).is_some();
                        if recalled.is_some_and(|n| s.history[n].files.iter().any(attached)) {
                            ui.label(label("Attachments not included").color(colors().warn))
                                .on_hover_text("Only the text of an earlier prompt comes back. Attach its images and documents again.");
                        }
                        changed |= self.documents.control(ui, s, &self.store.dir);
                    });
                }
                beside(ui);
                if !text.is_empty() {
                    let preview = if s.draft.text.trim_start().starts_with('/') {
                        "Commands skip macros.".into()
                    } else {
                        format!("{} macro · {}", p.name(), text)
                    };
                    ui.add(egui::Label::new(label(preview)).truncate())
                        .on_hover_text(text);
                }
                beside(ui);
                if !s.draft.images.is_empty() {
                    let mut remove = None;
                    ui.horizontal_wrapped(|ui| {
                        for (n, path) in s.draft.images.iter().enumerate() {
                            match self.paint.tile(path, ui, ctx, &self.tx, true) {
                                paint::Tap::Open => preview = Some((n, path.clone())),
                                paint::Tap::Remove => remove = Some(n),
                                paint::Tap::None => {}
                            }
                        }
                    });
                    if let Some(n) = remove {
                        s.draft.images.remove(n);
                        changed = true;
                    }
                }
                let compact_hint = width < chat_size * 21.;
                let follow_up = format!("Follow up · {} to queue", shortcut("Enter"));
                let hint = match p {
                    _ if must_wait && width < 375. => follow_up.as_str(),
                    _ if compact_hint => "Ask anything…",
                    Provider::Claude => "Ask anything. @ files, / skills and commands",
                    Provider::Codex => "Ask anything. @ files, $ skills, / commands",
                };
                let suggestion_hint;
                let hint = if let Some(text) = &ghost && s.suggestion.is_some() {
                    suggestion_hint = format!("{text}   ⇥ Tab");
                    suggestion_hint.as_str()
                } else { hint };
                beside(ui);
                let edit = draft_field(ui, &mut s.draft.text, session_id, chat_size, hint, 5);
                if edit.changed() {
                    s.suggestion = None;
                    if let Some((to,_))=model::addressed(&s.draft.text) && s.draft.text.trim_start().len()>to.name().len()+1 {s.order.route=Route::Single(to);}
                }
                let command = model::command(&s.draft.text, s.order.route);
                let clear_now = clear_held && command == Command::Clear;
                art::field_name(&edit, "Message");
                if self.focus_prompt {
                    edit.request_focus();
                    self.focus_prompt = false;
                }
                changed |= edit.changed();
                ui.set_width(width);
                let area = ui.available_rect_before_wrap();
                let send =
                    egui::Rect::from_min_size(area.right_top() - vec2(32., 0.), vec2(32., 32.));
                ui.allocate_ui_with_layout(
                    vec2((area.width() - 40.).max(1.), 32.),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        ui.spacing_mut().item_spacing.x = 5.;
                        let paperclip = Icon::Paperclip.button(
                            ui,
                            30.,
                            false,
                            "Attach files and commands",
                        );
                        egui::Popup::menu(&paperclip).frame(chrome::menu_frame(ui.ctx())).show(|ui| {
                            ui.set_width(215.);
                            ui.spacing_mut().item_spacing.y = 0.;
                            for folder in [false, true] {
                                let (icon, caption) = if folder {
                                    (Icon::Folder, "Reference folder…")
                                } else {
                                    (Icon::File, "Insert file path…")
                                };
                                if chrome::menu_row(ui, icon, caption, None, false).clicked()
                                {
                                    ui.close();
                                    let picker = rfd::FileDialog::new()
                                        .set_title("Choose inside a working folder");
                                    if let Some(path) = if folder {
                                        picker.pick_folder()
                                    } else {
                                        picker.pick_file()
                                    } {
                                        match s.draft.mention(&path, &s.folders) {
                                            Ok(()) => {
                                                changed = true;
                                                focus_end(ctx, idx);
                                            }
                                            Err(e) => self.notice = e.to_string(),
                                        }
                                    }
                                }
                            }
                            if chrome::menu_row(ui, Icon::FileText, "Attach documents…", None, false)
                                .on_hover_text("Add visible file references. Use MarkItDown to include their contents.")
                                .clicked()
                            {
                                ui.close();
                                let picker = rfd::FileDialog::new()
                                    .set_title("Attach documents")
                                    .add_filter("Documents", crate::markitdown::EXTENSIONS);
                                if let Some(paths) = picker.pick_files() {
                                    for path in paths {
                                        match s.draft.attach_document(&path, &s.folders) {
                                            Ok(()) => changed = true,
                                            Err(e) => self.notice = e.to_string(),
                                        }
                                    }
                                    focus_end(ctx, idx);
                                }
                            }
                            if chrome::menu_row(ui, Icon::Media, "Attach image…", None, false).clicked() {
                                attach = true;
                                ui.close();
                            }
                            if chrome::menu_row(ui, Icon::Copy, "Paste image", None, false).clicked() {
                                paste = true;
                                ui.close();
                            }
                            chrome::menu_separator(ui);
                            if chrome::menu_row(ui, Icon::TextQuote, "Commands", None, false).clicked() {
                                self.dialog = Dialog::Help;
                                ui.close();
                            }
                        });
                        let code = &self.explorer[&idx].code;
                        explore = Icon::CodeIndex
                            .button(ui, 30., code.service.is_some(), code.index_hint())
                            .clicked();
                        // Ctrl+Enter is the only way to queue. Say so only
                        // when Enter cannot send right away.
                        if clear_now && width >= 375. {
                            ui.label(label("Enter to clear"));
                        } else if must_wait && width >= 375. {
                            ui.label(label(format!("{} to queue", shortcut("Enter"))));
                        }
                        if width >= 450.
                            && context_button(ui, &s.thread(p, freehand).usage, self.expand_settings).clicked()
                        {
                            self.expand_settings = !self.expand_settings;
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            chooser::permissions(
                                ui,
                                p,
                                &mut s.order.profiles[i],
                                &self.setup.info[i],
                                &mut self.dialog,
                                width >= 585.,
                            );
                            let mut picker = chooser::Picker {
                                order: &mut s.order,
                                folders: if self.desk.skills.enabled { &s.folders } else { &[] },
                                info: &self.setup.info,
                                stars: &mut self.desk.favorite_models,
                                freehand_models: &mut self.desk.freehand_models,
                                dialog: &mut self.dialog,
                                edit_macro: &mut edit_macro,
                            };
                            let prior=picker.order.route;
                            changed |= picker.show(ui, ui.available_width());
                            if prior!=s.order.route && model::addressed(&s.draft.text).is_some(){
                                s.draft.address(s.order.primary(),None);
                            }
                        });
                    },
                );
                {
                    let local = clear_now || !matches!(
                        command,
                        Command::Prompt | Command::Compact | Command::Clear
                    );
                    let wait = queue.editing || (must_wait && !local)
                        || (command == Command::Clear && (s.paused || s.staged) && !clear_now);
                    let enabled = (!s.folders.is_empty() || local)
                        && !wait
                        && !self.paint.saving(idx)
                        && !self.documents.pending(s)
                        && (!s.draft.text.trim().is_empty() || !s.draft.images.is_empty());
                    let queue_hint;
                    let hint: &str = if self.documents.pending(s) {
                        "Wait for MarkItDown or turn it off"
                    } else if self.paint.saving(idx) {
                        "Waiting for images to finish saving"
                    } else if queue.editing {
                        "Finish editing the queued prompt first"
                    } else if clear_now {
                        "Clear context and keep the queue on hold"
                    } else if local {
                        "Open command"
                    } else if wait {
                        queue_hint = format!("Busy · {} to queue", shortcut("Enter"));
                        queue_hint.as_str()
                    } else {
                        "Send"
                    };
                    let r = send;
                    // A turn may finish between pointer-down and pointer-up.
                    // A Stop click must never send the draft (or vice versa).
                    let action = if running.is_some() { "stop" } else { "send" };
                    let interactive = running.map_or(enabled, |(_, stopping)| !stopping);
                    let sense = if interactive { egui::Sense::click() } else { egui::Sense::hover() };
                    let resp = ui.interact(r, session_id.with(action), sense);
                    let place = session_id.with("action");
                    let late =
                        theme::repeated_on_another(ui, place, action, motion::dialog::PAUSE);
                    let hot = interactive && (resp.hovered() || resp.has_focus());
                    let fill = if interactive {
                        let tint = motion::shown(ctx, resp.id.with("hover"), hot, motion::TOUCH);
                        mix(colors().accent, colors().on_accent, tint * 0.12)
                    } else if colors().light {
                        colors().bubble
                    } else {
                        colors().select
                    };
                    let ink = if interactive {
                        colors().on_accent
                    } else {
                        colors().faint
                    };
                    ui.painter().rect_filled(r, 16., fill);
                    if let Some((p, stopping)) = running {
                        let square = egui::Rect::from_center_size(r.center(), vec2(10., 10.));
                        ui.painter().rect_filled(square, 2., ink);
                        let hint = if stopping {
                            "Stopping…".to_owned()
                        } else {
                            format!("Stop {} and its agents in this session", p.name())
                        };
                        stop = art::named_action(resp, &hint, interactive).clicked() && !stopping && !late;
                    } else {
                        Icon::Send.draw(ui.painter(), r.center(), 17., ink);
                        if art::named_action(resp, hint, interactive).clicked() && enabled && !late {
                            submit = true;
                        }
                    }
                }
            });
        if dropping {
            let area = composer.response.rect.shrink2(vec2(2., 0.));
            let (c, p) = (colors(), ui.painter());
            let edge = Stroke::new(1.5_f32, c.accent);
            p.rect(
                area,
                12,
                mix(c.bar, c.accent, 0.08),
                edge,
                egui::StrokeKind::Inside,
            );
            p.text(
                area.center(),
                egui::Align2::CENTER_CENTER,
                "Drop to add to this message",
                FontId::proportional(13.5),
                c.fg,
            );
        }
        changed |= self.documents.poll(s);
        changed |= s.order != before;
        if stop && let Some(job) = self.jobs.get(&idx) {
            job.stop();
            if job.paired
                && let Some(peer) = self
                    .background_jobs
                    .get(&(idx, model::other(job.route.provider())))
            {
                peer.stop();
            }
        }
        if let Some(p) = edit_macro {
            self.open_macro(p);
        }
        if changed {
            self.changed(ctx);
        }
        if let Some((n, path)) = preview {
            self.preview(ctx, path, Some(n));
        }
        if attach
            && let Some(path) = rfd::FileDialog::new()
                .add_filter("Images", &["png", "jpg", "jpeg", "webp"])
                .pick_file()
        {
            self.attach(ctx, Some(path));
        }
        if paste {
            self.attach(ctx, None);
        }
        if explore {
            self.explore_code(Default::default(), String::new());
        }
        if let Some(go) = unsent {
            self.comments(ctx, go);
        }
        if compact && let Err(e) = self.compact(ctx) {
            self.notice = e.to_string();
        }
        if !stop
            && keys
            && let Some(n) = queue.steer
        {
            if let Err(e) = self.steer_input(Some(n)) {
                self.notice = e.to_string();
            }
        } else if steer && !stop {
            if let Err(e) = self.steer_now() {
                self.notice = e.to_string();
            }
        } else if submit && queue.editing {
            self.notice = "Finish editing the queued prompt first.".into();
        } else if submit || enqueue {
            if self.paint.saving(idx) {
                self.notice = "Images are still saving. Try again when they finish.".into();
            } else if let Err(e) = self.submit(ctx, enqueue) {
                self.notice = e.to_string();
            }
        }
    }
}
