mod chooser;
use super::*;
use egui::{FontId, Response, vec2};

fn provider_request(
    ui: &mut Ui,
    provider: Provider,
    request: &mut provider::interaction::Request,
    count: usize,
) -> Option<provider::interaction::Reply> {
    use provider::interaction::Reply;
    let question = !request.questions.is_empty();
    let title = if question {
        "needs your answer"
    } else {
        "requests permission"
    };
    ui.horizontal_wrapped(|ui| {
        ui.colored_label(WARN, format!("{} {title}", provider.name()));
        if count > 1 {
            ui.label(label(format!("1 of {count}")));
        }
    });
    ScrollArea::vertical()
        .max_height(if question { 184. } else { 124. })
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
                            .fill(BAR)
                            .corner_radius(5)
                            .stroke(Stroke::new(1_f32, EDGE))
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

fn picker(ui: &mut Ui, name: &str, color: Color32) -> Response {
    chrome::control(ui, None, name, color, true, FontId::proportional(12.5))
}

fn macro_button(ui: &mut Ui, profile: &model::Profile, full: bool) -> bool {
    let active = !profile.steering.is_empty();
    let available = !profile.model.is_empty() && profile.model != "default";
    let hint = if available {
        "Edit this model’s optional macro"
    } else {
        "Choose a model to add a macro"
    };
    let name = if active { "Macro on" } else { "Macro" };
    let resp = if full {
        chrome::control(
            ui,
            Some(Icon::Rules),
            name,
            if active {
                BLUE
            } else if available {
                MUTED
            } else {
                FAINT
            },
            false,
            FontId::proportional(12.),
        )
        .on_hover_text(hint)
    } else {
        Icon::Rules.button(ui, 22., active, hint)
    };
    available && resp.clicked()
}
fn speed_button(ui: &mut Ui, profile: &mut model::Profile, info: &Installation, full: bool) {
    if info
        .models
        .iter()
        .any(|m| m.id == profile.model && m.fast.is_some())
    {
        let hint = "Fast mode · Additional usage or charges may apply";
        let color = if profile.fast { WARN } else { MUTED };
        let resp = if full {
            chrome::control(
                ui,
                Some(Icon::Speed),
                if profile.fast { "Fast on" } else { "Fast" },
                color,
                false,
                FontId::proportional(12.),
            )
            .on_hover_text(hint)
        } else {
            let r = Icon::Speed.button(ui, 22., profile.fast, hint);
            if profile.fast {
                Icon::Speed.draw(ui.painter(), r.rect.center(), 14., WARN);
            }
            r
        };
        if resp.clicked() {
            profile.fast = !profile.fast;
        }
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
        ui.painter().rect_filled(r, 4., HOVER);
    }
    let center = r.left_center() + vec2(11., 0.);
    ui.painter().circle_stroke(
        center,
        6.,
        Stroke::new(2_f32, if fraction.is_some() { BORDER } else { FAINT }),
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
                Stroke::new(2_f32, if f > 0.8 { WARN } else { MUTED }),
            ));
        }
        ui.painter().text(
            center + vec2(11., 0.),
            egui::Align2::LEFT_CENTER,
            format!("{:.0}%", f * 100.),
            FontId::proportional(11.5),
            MUTED,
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
// Every waiting prompt in order, one line each. Returns the row to remove.
fn queue_rows(ui: &mut Ui, queue: &std::collections::VecDeque<Pending>) -> Option<usize> {
    let mut remove = None;
    ScrollArea::vertical()
        .id_salt("queue")
        .max_height(86.)
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 4.;
            for (i, p) in queue.iter().enumerate() {
                let (r, row) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 26.), egui::Sense::hover());
                let x =
                    egui::Rect::from_center_size(r.right_center() - vec2(14., 0.), vec2(21., 21.));
                let dismiss = ui.interact(x, ui.id().with(("queued", i)), egui::Sense::click());
                let text = if p.order.compact {
                    "/compact".to_owned()
                } else {
                    p.draft
                        .text
                        .split_whitespace()
                        .collect::<Vec<_>>()
                        .join(" ")
                };
                if ui.is_rect_visible(r) {
                    let paint = ui.painter();
                    paint.rect_filled(r, 6., SURFACE);
                    let mut to = p.order.route.name().to_owned();
                    if !p.draft.images.is_empty() {
                        to.push_str(&format!(" · Images {}", p.draft.images.len()));
                    }
                    let to = paint.layout_no_wrap(to, FontId::proportional(12.), MUTED);
                    let mut line = r.shrink2(vec2(9., 0.));
                    line.max.x = x.left() - 4.;
                    line.min.x += to.size().x + 9.;
                    paint.galley(r.left_center() + vec2(9., -0.5 * to.size().y), to, MUTED);
                    chrome::line(paint, line, &text, FontId::proportional(13.), FG);
                    if dismiss.hovered() || dismiss.has_focus() {
                        paint.rect_filled(x, 4., BORDER);
                    }
                    Icon::Close.draw(paint, x.center(), 13., MUTED);
                }
                row.on_hover_text(format!(
                    "{}\n\n{}",
                    p.order.describe(),
                    chrome::short(&text, 600)
                ));
                if art::named(dismiss, "Remove from queue").clicked() {
                    remove = Some(i);
                }
            }
        });
    remove
}

const CHAT_TOOL_WIDTH: f32 = 48.;

fn chat_tool(ui: &mut Ui, icon: Icon, name: &str, count: usize, active: bool) -> Response {
    let (r, response) = ui.allocate_exact_size(vec2(CHAT_TOOL_WIDTH, 25.), egui::Sense::click());
    let hot = response.hovered() || response.has_focus();
    if active || hot {
        ui.painter()
            .rect_filled(r, 6., if active { SURFACE } else { HOVER });
    }
    let ink = if active || hot { FG } else { MUTED };
    icon.draw(ui.painter(), r.left_center() + vec2(12., 0.), 15., ink);
    ui.painter().text(
        r.center() + vec2(10., 0.),
        egui::Align2::CENTER_CENTER,
        if count > 99 {
            "99+".into()
        } else {
            count.to_string()
        },
        FontId::proportional(11.5),
        if active { BLUE } else { ink },
    );
    art::named(response, &format!("{name} · {count} in this session"))
}

impl App {
    fn chat_agent_count(&self) -> usize {
        let index = self.desk.active;
        // Match the provider groups and recent subsessions in the Agents panel.
        let mut count = 0;
        for job in self.session_jobs(index) {
            for &p in job.route.providers() {
                count += 1 + job.sides[p as usize].agents.len();
            }
        }
        for child in &self.desk.session().subsessions {
            if !self.session_jobs(index).any(|job| {
                job.sides[child.provider as usize]
                    .agents
                    .contains_key(&child.id)
            }) {
                count += 1;
            }
        }
        count
    }

    pub(super) fn chat(&mut self, ui: &mut Ui, ctx: &Context, sidebar: bool) {
        let index = self.desk.active;
        let s = self.desk.session();
        let media = s.draft.inputs().len() + s.history.iter().map(|e| e.files.len()).sum::<usize>();
        let tools = [
            (Tab::Media, Icon::Media, "Files and media", media),
            (Tab::Agents, Icon::Agents, "Agents", self.chat_agent_count()),
        ];
        let show_file = self.explorer[&index].active.is_some()
            && !self
                .jobs
                .get(&index)
                .is_some_and(|j| j.focus_review && j.review.is_some());
        let mut show = None;
        chrome::strip(ui, |ui| {
            ui.set_height(32.);
            ui.add_space(12.);
            ui.add(egui::Label::new(label("Chat").family(bold()).size(12.5)).selectable(false))
                .on_hover_text(s.name());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_space(4.);
                let more = Icon::More.button(ui, 25., false, "Session actions");
                egui::Popup::menu(&more).show(|ui| {
                    if ui.button("Usage").clicked() {
                        self.dialog = Dialog::Stats;
                        ui.close();
                    }
                    if ui.button("Automations").clicked() {
                        self.dialog = Dialog::Schedule;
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
                for (tab, icon, name, count) in tools {
                    if count == 0 {
                        continue;
                    }
                    let active = sidebar && self.tab == tab;
                    if chat_tool(ui, icon, name, count, active).clicked() {
                        if active {
                            self.sidebar = false;
                        } else {
                            show = Some(tab);
                        }
                    }
                }
            });
        });
        if let Some(tab) = show {
            self.show_tab(ctx, tab);
        }
        let review = self
            .jobs
            .get(&index)
            .is_some_and(|j| j.route == Route::Duet);
        let width = ui.available_width();
        let inset = if review {
            12.
        } else if width < 365. {
            9.
        } else {
            (width * 0.058).min(24.)
        };
        let margin = if review {
            inset
        } else {
            inset.max((width - 840.) * 0.5)
        };
        let margin = margin.clamp(0., 126.) as i8;
        Frame::new()
            .inner_margin(egui::Margin {
                left: margin,
                right: margin,
                bottom: 9,
                top: 2,
            })
            .show(ui, |ui| {
                ui.set_min_size(ui.available_size());
                if BOTH
                    .iter()
                    .any(|p| self.background_jobs.contains_key(&(index, *p)))
                {
                    self.background_bar(ui, index, ctx);
                }
                if let Some(j) = self.jobs.get_mut(&index) {
                    ui.horizontal_wrapped(|ui| {
                        if j.review.is_some() {
                            if ui
                                .button(if j.focus_review {
                                    "Show workspace"
                                } else {
                                    "Expand comparison"
                                })
                                .clicked()
                            {
                                j.focus_review = !j.focus_review;
                                self.hide_chat = false;
                            }
                            ui.colored_label(GOOD, "Ready for review");
                        }
                        if j.route == Route::Duet {
                            ui.toggle_value(&mut self.duet_composer, "Queue prompt");
                        }
                        let waiting = j.sides.iter().any(|side| !side.requests.is_empty());
                        if j.applying || (j.review.is_none() && !waiting) {
                            Flick::busy(ui);
                        }
                        if j.applying {
                            ui.colored_label(BLUE, "Applying…");
                        } else if j.review.is_none() {
                            ui.label(label(if waiting {
                                "Waiting for you"
                            } else if j.route == Route::Duet {
                                "Duet running"
                            } else {
                                "Working"
                            }));
                            let hint = if j.route == Route::Duet {
                                "Stop both providers and discard the copies".to_owned()
                            } else {
                                format!("Stop {} and its agents in this session", j.route.name())
                            };
                            if ui.button("Stop").on_hover_text(hint).clicked() {
                                j.stop();
                            }
                        }
                    });
                }
                if self.explorer[&index].docs.iter().any(Document::dirty) {
                    ui.colored_label(WARN, "Unsaved edits stay local");
                }
                if !review || self.duet_composer {
                    let size_id = egui::Id::new(("composer height", index));
                    let desired = ctx.data(|d| d.get_temp::<f32>(size_id)).unwrap_or(120.);
                    let height = desired.min((ui.available_height() - 72.).max(170.));
                    egui::TopBottomPanel::bottom("compose")
                        .exact_height(height)
                        .resizable(false)
                        .show_separator_line(false)
                        .frame(Frame::new().fill(CANVAS).inner_margin(egui::Margin {
                            top: 7,
                            ..Default::default()
                        }))
                        .show_inside(ui, |ui| {
                            let controls = ScrollArea::vertical()
                                .id_salt("controls")
                                .auto_shrink([false, true])
                                .show(ui, |ui| self.composer(ui, ctx));
                            let measured = controls.content_size.y.ceil() + 10.;
                            if (desired - measured).abs() > 1. {
                                ctx.data_mut(|d| d.insert_temp(size_id, measured));
                                ctx.request_discard("composer resized");
                            }
                        });
                }
                self.transcript(ui, ctx, review);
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
        let summary = if empty {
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
        let mut example = None;
        let suggest = !empty && s.draft.text.trim().is_empty() && s.draft.images.is_empty();
        let width = ui.available_width().min(360.);
        let content_height = if empty {
            260.
        } else if suggest {
            265.
        } else {
            160.
        };
        ui.add_space(((height - content_height) * 0.5).clamp(0., 260.));
        ui.vertical_centered(|ui| {
            if empty {
                self.paint.mascot(ui);
                ui.add_space(5.);
            }
            ui.label(
                RichText::new(chrome::short(&name, 26))
                    .size(22.)
                    .family(bold()),
            );
            ui.label(label(summary).size(12.5));
            ui.add_space(4.);
            for p in BOTH {
                let index = p as usize;
                let info = &self.setup.info[index];
                let ready = info.signed_in;
                let state = if self.setup.updating[index] {
                    "Updating"
                } else if self.setup.checking[index] {
                    "Checking"
                } else if ready {
                    "Ready"
                } else if info.exe.as_os_str().is_empty() {
                    "Set up"
                } else {
                    "Sign in"
                };
                let (r, resp) = ui.allocate_exact_size(vec2(width, 31.), Sense::click());
                let painter = ui.painter();
                painter.rect_filled(r, 6., if resp.hovered() { SURFACE } else { BAR });
                let mark = r.left_center() + vec2(16., 0.);
                painter.circle_filled(mark, 6.3, if ready { GOOD } else { FAINT });
                if ready {
                    Icon::Check.draw(painter, mark, 11., CANVAS);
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
                    FG,
                );
                painter.text(
                    r.right_center() - vec2(24., 0.),
                    Align2::RIGHT_CENTER,
                    state,
                    FontId::proportional(12.),
                    MUTED,
                );
                Icon::Right.draw(painter, r.right_center() - vec2(12., 0.), 13., MUTED);
                if art::named(resp, &format!("{} · {state}", p.name())).clicked() {
                    self.dialog = Dialog::Setup;
                }
            }
            if suggest {
                ui.add_space(13.);
                for prompt in [
                    "Summarise what changed on this branch",
                    "Review the uncommitted changes",
                    "What should I look at next here?",
                ] {
                    let (r, resp) = ui.allocate_exact_size(vec2(width, 24.), Sense::click());
                    if resp.hovered() {
                        ui.painter().rect_filled(r, 5., HOVER);
                    }
                    Icon::Right.draw(ui.painter(), r.left_center() + vec2(16., 0.), 12., MUTED);
                    ui.painter().text(
                        r.left_center() + vec2(30., 0.),
                        Align2::LEFT_CENTER,
                        prompt,
                        FontId::proportional(13.5),
                        FG,
                    );
                    if art::named(resp, "Use this draft").clicked() {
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
                .color(FAINT),
            );
        });
        if let Some(prompt) = example {
            self.desk.session_mut().draft.text = prompt.into();
            self.focus_prompt = true;
            self.changed(ctx);
        }
    }
    fn composer(&mut self, ui: &mut Ui, ctx: &Context) {
        let idx = self.desk.active;
        let mut changed = false;
        for p in BOTH {
            if let Some(job) = self
                .jobs
                .get_mut(&idx)
                .filter(|j| j.route.providers().contains(&p))
                .or_else(|| self.background_jobs.get_mut(&(idx, p)))
            {
                let requests = &mut job.sides[p as usize].requests;
                let count = requests.len();
                if let Some(request) = requests.front_mut() {
                    let reply = ui
                        .push_id(("request", idx, p, request.id), |ui| {
                            provider_request(ui, p, request, count)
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
        let s = &mut self.desk.sessions[idx];
        if s.paused || !s.queue.is_empty() {
            ui.horizontal_wrapped(|ui| {
                ui.label(label(format!("{} waiting", s.queue.len())));
                if ui
                    .button(if s.paused { "Resume queue" } else { "Pause" })
                    .clicked()
                {
                    s.paused = !s.paused;
                    changed = true;
                }
            });
            if let Some(i) = queue_rows(ui, &s.queue) {
                s.queue.remove(i);
                changed = true;
            }
        }
        let mut compact = false;
        let mut edit_macro = None;
        let before = s.order.clone();
        let pending = self.jobs.contains_key(&idx);
        let mut submit = false;
        let mut preview = None;
        let mut attach = false;
        let mut paste = false;
        let session_id = egui::Id::new(("prompt", idx));
        let keys = self.dialog == Dialog::None && self.paint.editor.is_none();
        let selected = ctx.memory(|m| m.has_focus(session_id));
        if keys && selected {
            changed |= self.suggestions.complete(
                ui,
                session_id,
                s,
                &self.explorer[&idx],
                &self.setup.info,
            );
            // Shift+Enter stays with the text box, which adds a line.
            submit = ctx.input_mut(|i| {
                !i.modifiers.shift
                    && (i.consume_key(egui::Modifiers::NONE, Key::Enter)
                        || i.consume_key(egui::Modifiers::COMMAND, Key::Enter))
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
        let outline = if selected {
            Color32::from_gray(69)
        } else {
            Color32::from_gray(39)
        };
        Frame::new()
            .inner_margin(egui::Margin::symmetric(13, 10))
            .corner_radius(17)
            .fill(Color32::from_gray(14))
            .stroke(Stroke::new(1_f32, outline))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing = egui::vec2(2., 3.);
                let width = ui.available_width();
                let duet = s.order.route == Route::Duet;
                if let Route::Single(p) = s.order.route
                    && self.expand_settings
                {
                    let i = p as usize;
                    compact = context_settings(
                        ui,
                        &s.threads[i].usage,
                        s.threads[i].id.is_some(),
                        &mut s.order.profiles[i],
                    );
                }
                if duet {
                    ui.label(label("Compare before applying"));
                }
                for &p in s.order.route.providers() {
                    let profile = &s.order.profiles[p as usize];
                    if !profile.steering.is_empty() {
                        let preview = if s.draft.text.trim_start().starts_with('/') {
                            "Commands skip macros.".into()
                        } else {
                            format!("{} macro · {}", p.name(), profile.steering)
                        };
                        ui.add(egui::Label::new(label(preview)).truncate())
                            .on_hover_text(&profile.steering);
                    }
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
                ScrollArea::vertical()
                    .id_salt("draft")
                    .min_scrolled_height(35.)
                    .max_height(125.)
                    .show(ui, |ui| {
                        let edit = ui.add(
                            TextEdit::multiline(&mut s.draft.text)
                                .id(session_id)
                                .desired_width(f32::INFINITY)
                                .desired_rows(3)
                                .font(FontId::proportional(15.))
                                .frame(false)
                                .hint_text(
                                    RichText::new(match s.order.route {
                                        Route::Duet => "Ask both providers. @ files, / commands",
                                        Route::Single(Provider::Claude) => {
                                            "Ask anything. @ files, / skills and commands"
                                        }
                                        Route::Single(Provider::Codex) => {
                                            "Ask anything. @ files, $ skills, / commands"
                                        }
                                    })
                                    .color(FAINT),
                                ),
                        );
                        if self.focus_prompt {
                            edit.request_focus();
                            self.focus_prompt = false;
                        }
                        changed |= edit.changed();
                    });
                let area = ui.available_rect_before_wrap();
                let send =
                    egui::Rect::from_min_size(area.right_top() - vec2(32., 0.), vec2(32., 32.));
                ui.allocate_ui_with_layout(
                    vec2((area.width() - 40.).max(1.), 32.),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        ui.spacing_mut().item_spacing.x = 5.;
                        let paperclip =
                            Icon::Paperclip.button(ui, 30., false, "Attach files or a folder");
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
                                                self.focus_prompt = true;
                                            }
                                            Err(e) => self.notice = e.to_string(),
                                        }
                                    }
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
                            if ui.button("Commands").clicked() {
                                self.dialog = Dialog::Help;
                                ui.close();
                            }
                            if width < 340. {
                                for (together, title) in
                                    [(false, "Sequential"), (true, "Queue all")]
                                {
                                    changed |= ui
                                        .selectable_value(&mut s.together, together, title)
                                        .changed();
                                }
                            }
                        });
                        if width >= 340. {
                            let queue = picker(
                                ui,
                                if s.together {
                                    "Queue all"
                                } else {
                                    "Sequential"
                                },
                                MUTED,
                            );
                            egui::Popup::menu(&queue).show(|ui| {
                                for (together, title) in [
                                    (false, "Sequential · one prompt per turn"),
                                    (true, "Queue all · combine waiting prompts"),
                                ] {
                                    changed |= ui
                                        .selectable_value(&mut s.together, together, title)
                                        .changed();
                                }
                            });
                        }
                        if let Route::Single(p) = s.order.route
                            && width >= 450.
                            && context_button(ui, &s.threads[p as usize].usage).clicked()
                        {
                            self.expand_settings = !self.expand_settings;
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if let Route::Single(p) = s.order.route {
                                let i = p as usize;
                                chooser::permissions(
                                    ui,
                                    p,
                                    &mut s.order.profiles[i],
                                    &self.setup.info[i],
                                    &mut self.dialog,
                                    width >= 585.,
                                );
                            }
                            let mut picker = chooser::Picker {
                                order: &mut s.order,
                                info: &self.setup.info,
                                stars: &mut self.desk.favorite_models,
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
                    let enabled = (!s.folders.is_empty() || local)
                        && self.paint.busy == 0
                        && (!s.draft.text.trim().is_empty() || !s.draft.images.is_empty());
                    let hint = if local {
                        "Open command"
                    } else if pending || s.paused || s.interrupted {
                        "Queue prompt"
                    } else if duet {
                        "Start Duet"
                    } else {
                        "Send"
                    };
                    let r = send;
                    let resp = ui.interact(r, session_id.with("send"), egui::Sense::click());
                    if enabled {
                        ui.painter().rect_filled(r, 16., ACCENT);
                    } else {
                        ui.painter().rect_filled(r, 16., SELECT);
                    }
                    Icon::Send.draw(
                        ui.painter(),
                        r.center(),
                        17.,
                        if enabled { Color32::WHITE } else { FAINT },
                    );
                    if art::named(resp, hint).clicked() && enabled {
                        submit = true;
                    }
                }
            });
        changed |= s.order != before;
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
        if compact && let Err(e) = self.compact(ctx) {
            self.notice = e.to_string();
        }
        if submit
            && self.paint.busy == 0
            && let Err(e) = self.queue(ctx)
        {
            self.notice = e.to_string();
        }
    }
}
