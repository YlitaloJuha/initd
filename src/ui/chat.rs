mod activity;
mod chooser;
mod compact;
mod controls;
mod draft;
mod queue;
mod recipients;
mod requests;
use super::*;
use crate::model::{format_token_limit, token_count};
use activity::turn_status;
pub(super) use activity::{activity_expanded, reset_activity, turn_line};
use draft::{Intent, draft_field};
pub(super) use draft::{caret, focus_at, focus_end};
use egui::{FontId, Response, vec2};
pub(super) use queue::{editing_queue, queue_focused};

pub(super) fn mode_button(ui: &mut Ui, icon: Icon, name: &str, active: bool, hint: &str) -> bool {
    chooser::toggle(ui, icon, name, active)
        .on_hover_text(hint)
        .clicked()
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
impl App {
    /// Add a paragraph to the draft in front, ready to type after it.
    pub(super) fn add_to_draft(&mut self, ctx: &Context, text: &str) {
        let draft = &mut self.desk.session_mut().draft.text;
        while !draft.is_empty() && !draft.ends_with("\n\n") {
            draft.push('\n');
        }
        draft.push_str(text);
        self.hide_chat = false;
        focus_end(ctx, self.desk.active);
        self.changed(ctx);
    }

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
            if self.explorer[&index].has_unsaved() {
                ui.colored_label(colors().warn, "Unsaved edits stay local");
            }
            let size_id = egui::Id::new(("composer height", index));
            let desired = ctx.data(|d| d.get_temp::<f32>(size_id)).unwrap_or(108.);
            // Give the controls priority over transcript space when a question
            // or a long rule shares the minimum-height window.
            let tall = self.session_jobs(index).any(|job| {
                job.sides.iter().any(|side| {
                    side.requests.front().is_some_and(|r| {
                        !r.questions.is_empty() || r.covers.is_some() || r.plan.is_some()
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
        self.composer_requests(ui, ctx, max_question_height);
        #[cfg(any(windows, target_os = "macos"))]
        self.setup_status(ui);
        let session_id = egui::Id::new(("prompt", idx));
        let keys = !self.covered();
        let active_job = self.jobs.get(&idx).filter(|job| turn_line(job).is_some());
        let steer = self.steering_control(ui, active_job, keys);
        let dropping = self.takes_drop(ctx) && ctx.input(|i| !i.raw.hovered_files.is_empty());
        let mut compact = self.compact_first(ui);
        let route = self.desk.session().order.route;
        if let Some(job) = active_job {
            turn_status(ui, idx, job, route, self.desk.appearance);
        }
        let hold = queue::Hold {
            background: self.waiting_for_background(idx),
            commit: self.committing(&self.desk.session().folders),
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
        let running = active_job.map(|j| (j.route.provider(), j.stopping()));
        let before = self.desk.session().order.clone();
        let input = self.draft_keys(ui, ctx, session_id, keys, must_wait);
        changed |= input.changed;
        let mut action = input.action;
        let mut attachment = input.paste.then_some(controls::Attachment::Paste);
        let mut edit_macro = None;
        let mut preview = None;
        let mut explore = false;
        let s = &mut self.desk.sessions[idx];
        changed |= self.documents.poll(s);
        let focus = ctx.animate_bool_responsive(session_id.with("focus"), input.selected);
        let outline = mix(colors().border, colors().accent, 0.30 * focus);
        let composer = Frame::new()
            // Keep both antialiased edges inside the controls' scroll clip.
            .outer_margin(egui::Margin::symmetric(2, 0))
            .inner_margin(egui::Margin::symmetric(13, 10))
            .corner_radius(12)
            .fill(colors().bar)
            .stroke(Stroke::new(1_f32, outline))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing = egui::vec2(2., 3.);
                let width = ui.available_width();
                let both_signed_in = self.setup.info.iter().all(|info| info.signed_in);
                changed |= recipients::show(ui, s, idx, width, both_signed_in);
                let p = s.order.route.provider();
                let i = p as usize;
                let freehand = self.desk.freehand_models[i].contains(&s.order.profiles[i].model);
                if self.expand_settings {
                    let thread = s.thread(p, freehand);
                    let usage = thread.usage.clone();
                    let has_thread = thread.id.is_some();
                    compact |= context_settings(ui, &usage, has_thread, &mut s.order.profiles[i]);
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
                            .link(label("Preview prompt").color(colors().accent))
                            .clicked()
                        {
                            self.dialog = Dialog::PromptPreview;
                        }
                        if freehand {
                            ui.label(label("FreeHand").color(colors().fg));
                        }
                        let attached = |p: &PathBuf| {
                            paint::is_image(p) || crate::markitdown::extension(p).is_some()
                        };
                        if input
                            .recalled
                            .is_some_and(|n| s.history[n].files.iter().any(attached))
                        {
                            let hint = concat!(
                                "Only the text of an earlier prompt comes back. ",
                                "Attach its images and documents again."
                            );
                            ui.label(label("Attachments not included").color(colors().warn))
                                .on_hover_text(hint);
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
                let hint = input.hint(s, width, chat_size, must_wait);
                let edit = draft_field(ui, &mut s.draft.text, session_id, chat_size, &hint, 5);
                if edit.changed() {
                    s.suggestion = None;
                    recipients::sync(s);
                }
                let command = model::command(&s.draft.text, s.order.route);
                let clear_now = clear_held && command == Command::Clear;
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
                        if let Some(item) = controls::attachments(ui) {
                            attachment = Some(item);
                        }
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
                            && context_button(
                                ui,
                                &s.thread(p, freehand).usage,
                                self.expand_settings,
                            )
                            .clicked()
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
                                folders: if self.desk.skills.enabled {
                                    &s.folders
                                } else {
                                    &[]
                                },
                                info: &self.setup.info,
                                stars: &mut self.desk.favorite_models,
                                freehand_models: &mut self.desk.freehand_models,
                                dialog: &mut self.dialog,
                                edit_macro: &mut edit_macro,
                            };
                            let prior = picker.order.route;
                            changed |= picker.show(ui, ui.available_width());
                            if prior != s.order.route && model::addressed(&s.draft.text).is_some() {
                                s.draft.address(s.order.primary(), None);
                            }
                        });
                    },
                );
                let state = controls::SendState {
                    clear_now,
                    must_wait,
                    editing: queue.editing,
                    saving: self.paint.saving(idx),
                    converting: self.documents.pending(s),
                };
                let (enabled, hint) = state.availability(s, command);
                let clicked = controls::button(ui, send, session_id, running, enabled, &hint);
                // Don't turn a queue shortcut into an immediate send.
                if clicked == Some(Intent::Stop) || action.is_none() {
                    action = clicked;
                }
            });
        if dropping {
            controls::drop_target(ui, composer.response.rect);
        }
        changed |= self.documents.poll(s);
        changed |= s.order != before;
        if action == Some(Intent::Stop)
            && let Some(job) = self.jobs.get(&idx)
        {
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
        if let Some(item) = attachment {
            self.attachment(ctx, item);
        }
        if explore {
            self.explore_code(Default::default(), String::new());
        }
        if compact && let Err(e) = self.compact(ctx) {
            self.notice = e.to_string();
        }
        // Stop wins even if a queue shortcut arrived in the same frame.
        if action == Some(Intent::Stop) {
            return;
        }
        if keys && let Some(n) = queue.steer {
            if let Err(e) = self.steer_input(Some(n)) {
                self.notice = e.to_string();
            }
        } else if steer {
            if let Err(e) = self.steer_now() {
                self.notice = e.to_string();
            }
        } else if action == Some(Intent::Send) && queue.editing {
            self.notice = "Finish editing the queued prompt first.".into();
        } else if let Some(intent) = action {
            if self.paint.saving(idx) {
                self.notice = "Images are still saving. Try again when they finish.".into();
            } else if let Err(e) = self.submit(ctx, intent == Intent::Queue) {
                self.notice = e.to_string();
            }
        }
    }
}
