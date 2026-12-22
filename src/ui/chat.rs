mod chooser;
mod queue;
use super::*;
use egui::{FontId, Response, vec2};
pub(super) use queue::editing_queue;

pub(super) fn provider_request(
    ui: &mut Ui,
    provider: Provider,
    request: &mut provider::interaction::Request,
    count: usize,
    max_question_height: f32,
) -> Option<provider::interaction::Reply> {
    use provider::interaction::Reply;
    let question = !request.questions.is_empty();
    let title = if question {
        "needs your answer"
    } else {
        "requests permission"
    };
    let header = ui.horizontal_wrapped(|ui| {
        ui.colored_label(colors().warn, format!("{} {title}", provider.name()));
        if count > 1 {
            ui.label(label(format!("1 of {count}")));
        }
    });
    let (min_height, max_height) = if question {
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
    ScrollArea::vertical()
        .auto_shrink([false, true])
        .min_scrolled_height(min_height)
        .max_height(max_height)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            if !request.detail.is_empty() {
                ui.add(egui::Label::new(RichText::new(&request.detail).monospace()).wrap());
            }
            for (i, q) in request.questions.iter_mut().enumerate() {
                ui.push_id(i, |ui| {
                    if i != 0 {
                        ui.separator();
                    }
                    ui.add(egui::Label::new(RichText::new(&q.text).strong()).wrap());
                    let mut selected = None;
                    for (n, o) in q.options.iter().enumerate() {
                        let r = if q.multiple {
                            let mut checked = o.selected;
                            ui.checkbox(&mut checked, &o.label)
                        } else {
                            ui.radio(o.selected, &o.label)
                        };
                        if r.clicked() {
                            selected = Some(n);
                        }
                        if !o.description.is_empty() && o.description != o.label {
                            ui.indent(n, |ui| {
                                ui.add(egui::Label::new(label(&o.description)).wrap());
                            });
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
                        if Frame::new()
                            .inner_margin(5)
                            .fill(colors().bar)
                            .corner_radius(5)
                            .stroke(Stroke::new(1_f32, colors().edge))
                            .show(ui, |ui| {
                                ui.add(
                                    TextEdit::singleline(&mut q.other)
                                        .frame(false)
                                        .hint_text(hint)
                                        .desired_width(f32::INFINITY),
                                )
                            })
                            .inner
                            .changed()
                            && !q.multiple
                            && !q.other.is_empty()
                        {
                            for o in &mut q.options {
                                o.selected = false;
                            }
                        }
                    }
                });
            }
        });
    ui.horizontal_wrapped(|ui| {
        if ui.button(if question { "Skip" } else { "Deny" }).clicked() {
            return Some(Reply::Decline);
        }
        let response = request.answer();
        let button = if question {
            primary(request.action)
        } else {
            Button::new(request.action)
        };
        if ui.add_enabled(response.is_some(), button).clicked() {
            return response;
        }
        None
    })
    .inner
}

fn macro_button(ui: &mut Ui, profile: &model::Profile, folders: &[PathBuf]) -> bool {
    let active = !profile.steering.is_empty() || profile.includes_project(folders);
    let available = !profile.model.is_empty() && profile.model != "default";
    let hint = if available {
        "Edit this model’s macro"
    } else {
        "Choose a model to add a macro"
    };
    let name = if active { "Macro on" } else { "Macro" };
    let resp = chrome::control(
        ui,
        Some(Icon::Rules),
        name,
        if active {
            colors().blue
        } else if available {
            colors().muted
        } else {
            colors().faint
        },
        false,
        FontId::proportional(12.),
    )
    .on_hover_text(hint);
    available && resp.clicked()
}

pub(super) fn mode_button(ui: &mut Ui, icon: Icon, name: &str, active: bool, hint: &str) -> bool {
    let caption = if active {
        format!("{name} on")
    } else {
        name.into()
    };
    chrome::control(
        ui,
        Some(icon),
        &caption,
        if active {
            colors().warn
        } else {
            colors().muted
        },
        false,
        FontId::proportional(12.),
    )
    .on_hover_text(hint)
    .clicked()
}

pub(super) const FREEHAND_HINT: &str = "FreeHand uses a short brief and a separate conversation for this model across chats. Files and permissions stay the same. Claude uses Bash only. Codex limits search, integrations and multi-agent tools. Turn off to resume the ordinary conversation.";

pub(super) fn model_modes(
    ui: &mut Ui,
    profile: &mut model::Profile,
    models: &[model::Model],
    freehand_models: &mut std::collections::BTreeSet<String>,
) -> bool {
    let supports_fast = models
        .iter()
        .any(|m| m.id == profile.model && m.fast.is_some());
    // A saved alias can lose Fast when the provider changes its version.
    let fast_clicked = if supports_fast {
        mode_button(
            ui,
            Icon::Speed,
            "Fast",
            profile.fast,
            "Fast mode · Additional usage or charges may apply",
        )
    } else {
        profile.fast && ui.button("Turn off Fast").on_hover_text(
            "Fast is unavailable for this model. Turn it off to continue with the same model."
        ).clicked()
    };
    if fast_clicked {
        profile.fast = !profile.fast;
    }
    let enabled = freehand_models.contains(&profile.model);
    if !mode_button(ui, Icon::Paintbrush, "FreeHand", enabled, FREEHAND_HINT) {
        return fast_clicked;
    }
    if enabled {
        freehand_models.remove(&profile.model)
    } else {
        freehand_models.insert(profile.model.clone())
    }
}

fn context_button(ui: &mut Ui, u: &model::Usage) -> Response {
    let fraction = match (u.used, u.limit) {
        (Some(used), Some(limit)) if limit > 0 => Some(used as f32 / limit as f32),
        _ => None,
    };
    let (r, resp) = ui.allocate_exact_size(
        vec2(if fraction.is_some() { 53. } else { 22. }, 22.),
        egui::Sense::click(),
    );
    if resp.hovered() {
        ui.painter().rect_filled(r, 4., colors().hover);
    }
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
    if let Some(f) = fraction {
        let arc = (0..=30)
            .map(|i| {
                let a = std::f32::consts::TAU * (f.min(1.) * i as f32 / 30. - 0.25);
                center + vec2(a.cos(), a.sin()) * 6.
            })
            .collect();
        if f > 0. {
            ui.painter().add(egui::Shape::line(
                arc,
                Stroke::new(
                    2_f32,
                    if f > 0.8 {
                        colors().warn
                    } else {
                        colors().muted
                    },
                ),
            ));
        }
        ui.painter().text(
            center + vec2(11., 0.),
            egui::Align2::LEFT_CENTER,
            format!("{:.0}%", f * 100.),
            FontId::proportional(11.5),
            colors().muted,
        );
    }
    art::named(resp, "Context use and compaction")
}
fn token_count(n: u64) -> String {
    if n < 1_000 {
        return n.to_string();
    }
    // Round the readout before choosing the unit so 999,950 displays as 1M.
    let step = if n >= 1_000_000 { 10_000. } else { 100. };
    format_token_limit((n as f64 / step).round() * step)
}

fn format_token_limit(n: f64) -> String {
    if n >= 1_000_000. {
        format!("{}M", n / 1_000_000.)
    } else {
        format!("{}K", n / 1_000.)
    }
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
        ui.label(label(context_counts(u, token_count)))
            .on_hover_text(context_counts(u, stats::number));
        let mut custom = profile.compact.is_some();
        if ui.checkbox(&mut custom, "Auto-compact limit").changed() {
            profile.compact = custom.then_some(100_000);
        }
        if let Some(limit) = &mut profile.compact {
            ui.add(
                egui::DragValue::new(limit)
                    .range(100_000..=10_000_000)
                    .speed(1000)
                    .custom_formatter(|n, _| format_token_limit(n))
                    .custom_parser(parse_token_limit),
            )
            .on_hover_text(format!("{} tokens", stats::number(*limit)));
        }
        compact = ui
            .add_enabled(has_thread, Button::new("Compact now"))
            .clicked();
    });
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
    ctx.data(|d| d.get_temp(activity_id(idx)).unwrap_or(false))
}

pub(super) fn reset_activity(ctx: &Context, idx: usize) {
    ctx.data_mut(|d| d.remove::<bool>(activity_id(idx)));
}

// One compact control immediately above Stop. Keep elapsed time and errors
// visible even when the current step is too long to fit the chat.
fn turn_status(
    ui: &mut Ui,
    idx: usize,
    job: Option<&Job>,
    route: Route,
    prefs: crate::store::Appearance,
) {
    let Some((job, p)) = job.and_then(|j| turn_line(j).map(|p| (j, p))) else {
        return;
    };
    let live = &job.sides[p as usize];
    let waiting = !live.requests.is_empty();
    let (pulse, stalled) = super::transcript::pulse(job, live).unwrap_or_default();
    let status = if job.stopping() {
        "Stopping…"
    } else if waiting {
        "Waiting for you"
    } else if stalled {
        "No recent activity"
    } else if let Some(step) = live.steps.iter().rfind(|s| s.open()) {
        step.title()
    } else if live.activity.is_empty() {
        "Preparing…"
    } else {
        live.activity.as_str()
    };
    // A queued turn can run on a different provider from the next draft.
    let text = if route != job.route && !status.starts_with(p.name()) {
        format!("{} · {status}", p.name())
    } else {
        status.to_owned()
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
    let toggle = !waiting && !live.steps.is_empty();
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
    // Keep the compact activity line on short windows so expanded steps stay readable.
    let working = !waiting && !stalled && !job.stopping();
    let typing = working
        && ui.ctx().content_rect().height() >= 620.
        && ui.available_width() >= trailing + 140.;
    let inset = if typing { 56. } else { size + 13. };
    let height = if typing { 48. } else { (size + 12.).max(28.) };
    let width = (inset + width.ceil() + trailing).min(ui.available_width());
    let sense = if toggle {
        egui::Sense::click()
    } else {
        egui::Sense::hover()
    };
    let (row, response) = ui.allocate_exact_size(vec2(width, height), sense);
    let paint = ui.painter();
    if toggle && (response.hovered() || response.has_focus()) {
        paint.rect_filled(row, 7., colors().hover);
    }
    if typing {
        let rect = egui::Rect::from_center_size(row.left_center() + vec2(26., 0.), vec2(48., 48.));
        mascot::Pose::Code.paint(ui, rect, job.elapsed().as_secs_f64());
    } else if working {
        Flick::Working.draw(paint, row.left_center() + vec2(5. + size * 0.5, 0.), 16.);
    } else {
        let center = row.left_center() + vec2(5. + size * 0.5, 0.);
        let dot = if waiting || stalled {
            colors().warn
        } else {
            colors().good
        };
        paint.circle_filled(center, size * 0.22, dot);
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
        let count = model::count(live.steps.len(), "step");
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
    let id = egui::Id::new(("prompt", idx));
    ctx.data_mut(|d| d.insert_temp(id.with("focus end"), true));
    ctx.request_repaint();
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
    let appended = ui
        .data_mut(|d| d.remove_temp::<bool>(id.with("focus end")))
        .is_some()
        || at.is_some();
    if appended {
        let mut state = TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
        let count = text.chars().count();
        let end = egui::text::CCursor::new(at.map_or(count, |at| at.min(count)));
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
                TextEdit::multiline(text)
                    .id(id)
                    .desired_width(f32::INFINITY)
                    .desired_rows(2)
                    .font(FontId::proportional(size))
                    .layouter(&mut layout)
                    .frame(false)
                    .hint_text(RichText::new(hint).size(size).color(colors().faint)),
            );
            if appended {
                ui.scroll_to_cursor(Some(egui::Align::BOTTOM));
            }
            response
        })
        .inner
}

impl App {
    pub(super) fn chat(&mut self, ui: &mut Ui, ctx: &Context) {
        self.sync_stacks();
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
                egui::Popup::menu(&more).show(|ui| {
                    if ui.button("Usage").clicked() {
                        self.dialog = Dialog::Stats;
                        ui.close();
                    }
                    if ui.button("Commands").clicked() {
                        self.dialog = Dialog::Help;
                        ui.close();
                    }
                    if ui.button("Providers").clicked() {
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
            // and its own scroll area share the minimum-height window.
            let question = self.session_jobs(index).any(|job| {
                job.sides.iter().any(|side| {
                    side.requests
                        .front()
                        .is_some_and(|r| !r.questions.is_empty())
                })
            });
            let reserve = if question && content.height() < 560. {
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
        let summary = if empty && BOTH.iter().all(|&p| !self.setup.ready(p)) {
            "Choose a provider to get started.".to_owned()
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
        let controls = if suggest {
            289.
        } else if empty {
            250.
        } else {
            184.
        };
        let greet = (empty || (suggest && height >= controls + 104.))
            && self.session_jobs(self.desk.active).next().is_none();
        let content_height = controls + if greet { 104. } else { 0. };
        ui.add_space(((height - content_height) * 0.5).clamp(0., 260.));
        ui.vertical_centered(|ui| {
            if greet {
                mascot::welcome(ui, &s.id);
                ui.add_space(5.);
            }
            ui.label(
                RichText::new(chrome::short(&name, 26))
                    .size(22.)
                    .family(bold()),
            );
            ui.label(label(summary).size(12.5));
            ui.label(label("Chats and files you attach are saved locally without encryption.").size(12.))
                .on_hover_text("Providers receive your prompts and can keep separate records. See Local data in the README for removal steps.");
            ui.add_space(4.);
            for p in BOTH {
                let index = p as usize;
                let info = &self.setup.info[index];
                let ready = self.setup.ready(p);
                let state = if self.setup.connections[index].running() {
                    "Setting up…"
                } else if self.setup.updating[index] {
                    "Updating"
                } else if self.setup.checking[index] {
                    "Checking"
                } else if ready {
                    "Ready"
                } else if self.setup.needs_models(p) {
                    "Load models"
                } else if info.exe.as_os_str().is_empty() {
                    "Set up"
                } else {
                    "Sign in"
                };
                let (r, resp) = ui.allocate_exact_size(vec2(width, 31.), Sense::click());
                let painter = ui.painter();
                painter.rect_filled(
                    r,
                    6.,
                    if resp.hovered() {
                        colors().surface
                    } else {
                        colors().bar
                    },
                );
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
                painter.text(
                    r.right_center() - vec2(24., 0.),
                    Align2::RIGHT_CENTER,
                    state,
                    FontId::proportional(12.),
                    colors().muted,
                );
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
                    if resp.hovered() || resp.has_focus() {
                        ui.painter().rect_filled(r, 5., colors().hover);
                    }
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
        self.workflow_bar(ui);
        if self.dialog == Dialog::None {
            self.learning.stop_button(ui);
        }
        let chat_size = self.desk.appearance.chat_size as f32;
        let idx = self.desk.active;
        let mut changed = false;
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
                    let reply = ui
                        .push_id(("request", idx, p, request.id), |ui| {
                            provider_request(ui, p, request, count, max_question_height)
                        })
                        .inner;
                    if let Some(answer) = reply {
                        requests.pop_front().unwrap().respond(answer);
                    }
                    ui.separator();
                }
            }
        }
        if !self.desk.session().paused && self.waiting_for_background(idx) {
            ui.label(label("Queue waiting for background work"));
        }
        let session_id = egui::Id::new(("prompt", idx));
        let keys = self.dialog == Dialog::None && self.paint.editor.is_none();
        let queue = queue::show(ui, self.desk.session_mut(), session_id, chat_size, keys);
        changed |= queue.changed;
        let must_wait = self.prompt_must_wait() || queue.editing;
        let mut steer = false;
        if let Some((_, p, text)) = &self.desk.session().steering {
            ui.label(label(format!(
                "Waiting for {} to read correction…",
                p.name()
            )))
            .on_hover_text(text);
        } else if keys
            && !queue.editing
            && !self.documents.pending(self.desk.session())
            && !self.paint.saving(idx)
            && let Some(job) = self.jobs.get(&idx)
            && let Some(target) = job.steer_target(self.desk.session())
        {
            let provider = job.route.provider().name();
            ui.push_id(("steer", idx, target), |ui| {
                steer = ui.small_button("Steer now")
                    .on_hover_text(format!("Send this text to the active {provider} turn with its current settings. No extra macro."))
                    .clicked();
            });
        }
        let s = &mut self.desk.sessions[idx];
        turn_status(
            ui,
            idx,
            self.jobs.get(&idx),
            s.order.route,
            self.desk.appearance,
        );
        // While this chat's own turn runs, the send button is its Stop. Enter
        // still opens local commands and Ctrl+Enter still queues the draft.
        let running = self
            .jobs
            .get(&idx)
            .and_then(|j| turn_line(j).map(|p| (p, j.stopping())));
        let mut stop = false;
        let mut compact = false;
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
        if keys && selected {
            if let Some(text) = &ghost
                && s.suggestion.is_some()
                && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Tab))
            {
                s.draft.text.clone_from(text);
                s.suggestion = None;
                focus_end(ctx, idx);
                changed = true;
            }
            changed |= self.suggestions.complete(
                ui,
                session_id,
                s,
                &self.explorer[&idx],
                &self.setup.info,
            );
            // Shift+Enter stays with the text box, which adds a line.
            enqueue = ctx.input_mut(|i| {
                !i.modifiers.shift
                    && (i.consume_key(egui::Modifiers::CTRL, Key::Enter)
                        || i.consume_key(egui::Modifiers::COMMAND, Key::Enter))
            });
            submit = !enqueue
                && ctx.input_mut(|i| {
                    !i.modifiers.shift && i.consume_key(egui::Modifiers::NONE, Key::Enter)
                });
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
        let focus = ctx.animate_bool_responsive(session_id.with("focus"), selected);
        let outline = mix(colors().border, colors().blue, 0.44 * focus);
        Frame::new()
            .inner_margin(egui::Margin::symmetric(13, 10))
            .corner_radius(20)
            .fill(colors().bar)
            .stroke(Stroke::new(1_f32, outline))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing = egui::vec2(2., 3.);
                let width = ui.available_width();
                let p = s.order.route.provider();
                let i = p as usize;
                let freehand = self.desk.freehand_models[i].contains(&s.order.profiles[i].model);
                if self.expand_settings {
                    let thread = s.thread(p, freehand);
                    let usage = thread.usage.clone();
                    let has_thread = thread.id.is_some();
                    compact = context_settings(ui, &usage, has_thread, &mut s.order.profiles[i]);
                }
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
                            .link(label("Preview prompt").color(colors().blue))
                            .clicked()
                        {
                            self.dialog = Dialog::PromptPreview;
                        }
                        if freehand {
                            ui.label(label("FreeHand").color(colors().fg));
                        }
                        changed |= self.documents.control(ui, s, &self.store.dir);
                    });
                }
                if !text.is_empty() {
                    let preview = if s.draft.text.trim_start().starts_with('/') {
                        "Commands skip macros.".into()
                    } else {
                        format!("{} macro · {}", p.name(), text)
                    };
                    ui.add(egui::Label::new(label(preview)).truncate())
                        .on_hover_text(text);
                }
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
                    _ if must_wait && width < 340. => follow_up.as_str(),
                    _ if compact_hint => "Ask anything…",
                    Provider::Claude => "Ask anything. @ files, / skills and commands",
                    Provider::Codex => "Ask anything. @ files, $ skills, / commands",
                };
                let suggestion_hint;
                let hint = if let Some(text) = &ghost && s.suggestion.is_some() {
                    suggestion_hint = format!("{text}   ⇥ Tab");
                    suggestion_hint.as_str()
                } else { hint };
                let edit = draft_field(ui, &mut s.draft.text, session_id, chat_size, hint, 5);
                if edit.changed() { s.suggestion = None; }
                art::field_name(&edit, "Message");
                if self.focus_prompt {
                    edit.request_focus();
                    self.focus_prompt = false;
                }
                changed |= edit.changed();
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
                            "Attach files or open a local workflow",
                        );
                        egui::Popup::menu(&paperclip).show(|ui| {
                            for folder in [false, true] {
                                if ui
                                    .button(if folder {
                                        "Reference folder…"
                                    } else {
                                        "Insert file path…"
                                    })
                                    .clicked()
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
                            if ui
                                .button("Attach documents…")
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
                            if ui.button("Attach image…").clicked() {
                                attach = true;
                                ui.close();
                            }
                            if ui.button("Paste image").clicked() {
                                paste = true;
                                ui.close();
                            }
                            ui.separator();
                            let code = &self.explorer[&idx].code;
                            if ui.button(code.menu_label())
                                .on_hover_text("Find definitions, references and callers, or manage agent access")
                                .clicked()
                            {
                                explore = true;
                                ui.close();
                            }
                            if ui
                                .button("Local workflow…")
                                .on_hover_text(
                                    "Delegate a task or request a review across Claude and Codex",
                                )
                                .clicked()
                            {
                                let board = self.workflows.entry(idx).or_default();
                                board.set_lead(p);
                                board.open = true;
                                ui.close();
                            }
                            if ui.button("Commands").clicked() {
                                self.dialog = Dialog::Help;
                                ui.close();
                            }
                        });
                        // Ctrl+Enter is the only way to queue. Say so only
                        // when Enter cannot send right away.
                        if must_wait && width >= 340. {
                            ui.label(label(format!("{} to queue", shortcut("Enter"))));
                        }
                        if width >= 450.
                            && context_button(ui, &s.thread(p, freehand).usage).clicked()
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
                            changed |= picker.show(ui, ui.available_width());
                        });
                    },
                );
                {
                    let local = !matches!(
                        model::command(&s.draft.text, s.order.route),
                        Command::Prompt | Command::Compact | Command::Clear
                    );
                    let wait = queue.editing || (must_wait && !local);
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
                    let hot = interactive && (resp.hovered() || resp.has_focus());
                    let fill = if interactive {
                        let tint = ctx.animate_bool_responsive(resp.id.with("hover"), hot);
                        mix(colors().accent, Color32::WHITE, tint * 0.12)
                    } else {
                        colors().select
                    };
                    let ink = if interactive {
                        Color32::WHITE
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
                        stop = art::named_action(resp, &hint, interactive).clicked() && !stopping;
                    } else {
                        Icon::Send.draw(ui.painter(), r.center(), 17., ink);
                        if art::named_action(resp, hint, interactive).clicked() && enabled {
                            submit = true;
                        }
                    }
                }
            });
        changed |= self.documents.poll(s);
        changed |= s.order != before;
        if stop && let Some(job) = self.jobs.get(&idx) {
            job.stop();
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
        if compact && let Err(e) = self.compact(ctx) {
            self.notice = e.to_string();
        }
        if steer && !stop {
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
