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
fn context_settings(
    ui: &mut Ui,
    u: &model::Usage,
    has_thread: bool,
    profile: &mut model::Profile,
) -> bool {
    let mut compact = false;
    ui.horizontal_wrapped(|ui| {
        ui.label(label(format!(
            "{} / {} tokens",
            u.used.map_or("—".into(), |x| x.to_string()),
            u.limit.map_or("—".into(), |x| x.to_string())
        )));
        let mut custom = profile.compact.is_some();
        if ui.checkbox(&mut custom, "Auto-compact limit").changed() {
            profile.compact = custom.then_some(100_000);
        }
        if let Some(limit) = &mut profile.compact {
            ui.add(
                egui::DragValue::new(limit)
                    .range(100_000..=10_000_000)
                    .speed(1000),
            );
        }
        compact = ui
            .add_enabled(has_thread, Button::new("Compact now"))
            .clicked();
    });
    compact
}
fn profile_buttons(
    ui: &mut Ui,
    p: Provider,
    profile: &mut model::Profile,
    info: &Installation,
    dialog: &mut Dialog,
    duet: bool,
    width: f32,
) {
    let name = info.models.iter().find(|m| m.id == profile.model).map_or(
        if profile.model.is_empty() {
            "Default model"
        } else {
            "Unavailable"
        },
        |m| m.name.as_str(),
    );
    let button = picker(
        ui,
        &chrome::short(
            name,
            if width < 340. {
                11
            } else if width < 420. {
                15
            } else {
                22
            },
        ),
        MUTED,
    )
    .on_hover_text(name);
    egui::Popup::menu(&button).show(|ui| {
        let mut updated = ui
            .selectable_value(&mut profile.model, String::new(), "CLI default")
            .changed();
        for m in &info.models {
            updated |= ui
                .selectable_value(&mut profile.model, m.id.clone(), &m.name)
                .on_hover_text(&m.id)
                .changed();
        }
        if updated {
            profile.effort.clear();
            profile.fast = false;
            profile.steering.clear();
            if profile.mode == "auto" {
                profile.mode = "manual".into();
            }
            ui.close();
        }
        if info.models.is_empty() && ui.button("Check providers…").clicked() {
            *dialog = Dialog::Setup;
            ui.close();
        }
    });
    let model = info.models.iter().find(|m| m.id == profile.model);
    if let Some(m) = model
        && !m.efforts.is_empty()
    {
        let effort = if profile.effort.is_empty() {
            "Effort"
        } else {
            &profile.effort
        };
        let button = picker(ui, effort, MUTED).on_hover_text("Reasoning effort");
        egui::Popup::menu(&button).show(|ui| {
            ui.selectable_value(&mut profile.effort, String::new(), "Default");
            for e in &m.efforts {
                ui.selectable_value(&mut profile.effort, e.clone(), e);
            }
        });
    }
    if !duet {
        let mode = p
            .modes()
            .iter()
            .find(|m| m.0 == profile.mode)
            .map_or("Unknown", |m| m.1);
        let ink = if profile.unrestricted() { WARN } else { MUTED };
        let button = picker(ui, mode, ink).on_hover_text("Permissions");
        egui::Popup::menu(&button).show(|ui| {
            for &(id, name) in p.modes() {
                if id == "auto" && model.is_none_or(|m| !m.auto) {
                    continue;
                }
                if ui.selectable_label(profile.mode == id, name).clicked() {
                    if matches!(id, "danger-full-access" | "bypassPermissions") {
                        *dialog = Dialog::Unsafe(p, id.into());
                    } else {
                        profile.mode = id.into();
                    }
                    ui.close();
                }
            }
        });
    }
}

impl App {
    pub(super) fn chat(&mut self, ui: &mut Ui, ctx: &Context) {
        let index = self.desk.active;
        let ex = &self.explorer[&index];
        let mut switch = None;
        let mut show_sessions = false;
        chrome::strip(ui, |ui| {
            let title = self.desk.session().name();
            let room = ui.available_width();
            let max_chars = if room > 510. {
                40
            } else {
                ((room - 155.).max(60.) / 7.8) as usize
            };
            let caption = chrome::short(title, max_chars);
            if chrome::tab(ui, Icon::Chat, &caption, true, room - 99.)
                .on_hover_text(title)
                .clicked()
            {
                self.focus_prompt = true;
            }
            if room > 600. {
                for (i, s) in self
                    .desk
                    .sessions
                    .iter()
                    .enumerate()
                    .rev()
                    .filter(|(i, _)| *i != index)
                    .take(4)
                {
                    if ui.available_width() < 270. {
                        break;
                    }
                    if chrome::tab(ui, Icon::Chat, &chrome::short(s.name(), 17), false, 165.)
                        .on_hover_text(s.name())
                        .clicked()
                    {
                        switch = Some(i);
                    }
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_space(4.);
                let more = Icon::More.button(ui, 25., false, "Session actions");
                egui::Popup::menu(&more).show(|ui| {
                    if ui.button("All sessions").clicked() {
                        show_sessions = true;
                        ui.close();
                    }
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
                if ex.active.is_some()
                    && !self
                        .jobs
                        .get(&index)
                        .is_some_and(|j| j.focus_review && j.review.is_some())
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
                if Icon::Add.button(ui, 25., false, "New session").clicked() {
                    switch = Some(self.desk.sessions.len());
                }
            });
        });
        if let Some(i) = switch {
            if i == self.desk.sessions.len() {
                self.new_chat(ctx, false);
            } else {
                self.activate(ctx, i);
            }
            ctx.request_repaint();
            return;
        }
        if show_sessions {
            self.show_tab(ctx, Tab::Sessions);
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
                        if j.applying {
                            ui.colored_label(BLUE, "Applying…");
                        } else if j.review.is_none() {
                            ui.label(label(
                                if j.sides.iter().any(|side| !side.requests.is_empty()) {
                                    "Waiting for you"
                                } else if j.route == Route::Duet {
                                    "Duet running"
                                } else {
                                    "Working"
                                },
                            ));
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
            "Choose a project to start a session.".to_string()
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
        let mut pick = false;
        let mut example = None;
        let width = ui.available_width().min(360.);
        ui.add_space(((height - 305.) * 0.55).clamp(0., 260.));
        ui.vertical_centered(|ui| {
            if empty {
                let (r, _) = ui.allocate_exact_size(vec2(48., 48.), Sense::hover());
                Glim::Logo.draw(ui, r.center(), 48.);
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
            ui.add_space(13.);
            if empty {
                if ui
                    .add_sized([width, 31.], primary("Choose folders…"))
                    .clicked()
                {
                    pick = true;
                }
                if chrome::control(
                    ui,
                    Some(Icon::Branch),
                    "Clone from GitHub…",
                    FG,
                    false,
                    FontId::proportional(13.),
                )
                .clicked()
                {
                    self.dialog = Dialog::GitHub;
                }
            } else if s.draft.text.trim().is_empty() && s.draft.images.is_empty() {
                for prompt in [
                    "Summarise what changed on this branch",
                    "Review the uncommitted changes",
                    "What should I look at next here?",
                ] {
                    let (r, resp) = ui.allocate_exact_size(vec2(width, 24.), Sense::click());
                    if resp.hovered() {
                        ui.painter().rect_filled(r, 5., HOVER);
                    }
                    Icon::Chat.draw(ui.painter(), r.left_center() + vec2(16., 0.), 15., MUTED);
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
        if pick {
            self.pick(ctx);
        }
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
        let s = self.desk.session_mut();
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
                if !s.queue.is_empty() {
                    ui.menu_button("View queue", |ui| {
                        let mut remove = None;
                        ui.set_width(310.);
                        ScrollArea::vertical().max_height(280.).show(ui, |ui| {
                            for (i, p) in s.queue.iter().enumerate() {
                                ui.label(label(p.order.describe()));
                                ui.horizontal_wrapped(|ui| {
                                    if ui.small_button("Remove").clicked() {
                                        remove = Some(i);
                                    }
                                    if p.order.compact {
                                        ui.label("/compact");
                                    } else {
                                        if !p.draft.images.is_empty() {
                                            ui.label(label(format!(
                                                "Images · {}",
                                                p.draft.images.len()
                                            )));
                                        }
                                        ui.label(p.draft.text.chars().take(75).collect::<String>());
                                    }
                                });
                                ui.separator();
                            }
                        });
                        if let Some(i) = remove {
                            s.queue.remove(i);
                            changed = true;
                        }
                    });
                }
            });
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
            submit = ctx.input_mut(|i| {
                i.consume_key(egui::Modifiers::NONE, Key::Enter)
                    || i.consume_key(egui::Modifiers::COMMAND, Key::Enter)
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
        let outline = if selected { ACCENT } else { BORDER };
        Frame::new()
            .inner_margin(egui::Margin::symmetric(6, 5))
            .corner_radius(9)
            .fill(CANVAS)
            .stroke(Stroke::new(1_f32, outline))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing = egui::vec2(2., 3.);
                let width = ui.available_width();
                ui.horizontal_wrapped(|ui| {
                    let button = picker(ui, s.order.route.name(), FG);
                    egui::Popup::menu(&button).show(|ui| {
                        for route in [
                            Route::Single(Provider::Claude),
                            Route::Single(Provider::Codex),
                            Route::Duet,
                        ] {
                            if ui
                                .selectable_value(&mut s.order.route, route, route.name())
                                .clicked()
                            {
                                ui.close();
                            }
                        }
                    });
                    if let Route::Single(p) = s.order.route {
                        let profile = &mut s.order.profiles[p as usize];
                        if macro_button(ui, profile, width > 315.) {
                            edit_macro = Some(p);
                        }
                        speed_button(ui, profile, &self.setup.info[p as usize], width > 410.);
                    } else {
                        ui.label(label("Isolated copies"));
                    }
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
                            let selected = ui.selectable_value(&mut s.together, together, title);
                            changed |= selected.changed();
                            if selected.clicked() {
                                ui.close();
                            }
                        }
                    });
                    if let Route::Single(p) = s.order.route {
                        let u = &s.threads[p as usize].usage;
                        if context_button(ui, u).clicked() {
                            self.expand_settings = !self.expand_settings;
                        }
                    }
                });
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
                            if self.paint.thumbnail(path, ui, ctx, &self.tx) {
                                preview = Some((n, path.clone()));
                            }
                            if ui.small_button("×").on_hover_text("Remove image").clicked() {
                                remove = Some(n);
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
                                .desired_rows(2)
                                .frame(false)
                                .hint_text(
                                    RichText::new(if duet {
                                        "Message both providers…".to_owned()
                                    } else {
                                        format!("Message {}…", s.order.route.name())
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
                if duet {
                    for p in BOTH {
                        let i = p as usize;
                        ui.push_id(p, |ui| {
                            ui.horizontal_wrapped(|ui| {
                                ui.add_sized(
                                    [48., 20.],
                                    egui::Label::new(label(p.name()).color(FG)),
                                );
                                let profile = &mut s.order.profiles[i];
                                profile_buttons(
                                    ui,
                                    p,
                                    profile,
                                    &self.setup.info[i],
                                    &mut self.dialog,
                                    true,
                                    width,
                                );
                                speed_button(ui, profile, &self.setup.info[i], width > 410.);
                                if macro_button(ui, profile, width > 370.) {
                                    edit_macro = Some(p);
                                }
                            });
                        });
                    }
                }
                // Reserve the send button before measuring the pickers. A
                // wrapped label must never push the arrow to the other edge.
                let area = ui.available_rect_before_wrap();
                let send =
                    egui::Rect::from_min_size(area.right_top() - vec2(23., 0.), vec2(23., 23.));
                ui.allocate_ui_with_layout(
                    vec2((area.width() - 28.).max(1.), 23.),
                    egui::Layout::left_to_right(egui::Align::Center).with_main_wrap(true),
                    |ui| {
                        let plus = Icon::Add.button(
                            ui,
                            23.,
                            false,
                            "Attach files, paste an image or see commands",
                        );
                        egui::Popup::menu(&plus).show(|ui| {
                            if ui.button("Insert file path…").clicked() {
                                ui.close();
                                if let Some(file) = rfd::FileDialog::new()
                                    .set_title("Reference a project file")
                                    .pick_file()
                                {
                                    match s.draft.mention(&file, &s.folders) {
                                        Ok(()) => {
                                            changed = true;
                                            self.focus_prompt = true;
                                        }
                                        Err(e) => self.notice = e.to_string(),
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
                        });
                        if let Route::Single(p) = s.order.route {
                            let i = p as usize;
                            profile_buttons(
                                ui,
                                p,
                                &mut s.order.profiles[i],
                                &self.setup.info[i],
                                &mut self.dialog,
                                false,
                                width,
                            );
                        } else {
                            ui.label(label("Compare before applying"));
                        }
                    },
                );
                {
                    let local = !matches!(
                        model::command(&s.draft.text, s.order.route),
                        Command::Prompt | Command::Compact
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
                        ui.painter().rect_filled(r, 6., ACCENT);
                    }
                    Icon::Send.draw(
                        ui.painter(),
                        r.center(),
                        15.,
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
