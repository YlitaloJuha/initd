use super::*;
use egui::{Align2, FontId, Rect, Sense, vec2};

fn active_count(job: &Job) -> usize {
    let live = &job.sides[job.route.provider() as usize];
    let running = live
        .agents
        .values()
        .filter(|(_, status)| model::agent_active(status))
        .count();
    running.max(usize::from(!job.background()))
}

impl App {
    pub(super) fn agent_heading(&self, ui: &mut Ui) {
        let n: usize = self.all_jobs().map(active_count).sum();
        ui.label(RichText::new("Agents").family(bold()).size(14.));
        if n > 0 {
            Frame::new()
                .fill(colors().hover)
                .outer_margin(egui::Margin::symmetric(0, 4))
                .inner_margin(egui::Margin::symmetric(6, 2))
                .corner_radius(4)
                .show(ui, |ui| ui.label(label(n.to_string()).size(11.)));
        }
    }

    pub(super) fn agents(&mut self, ui: &mut Ui, index: usize) -> Option<usize> {
        let mut switch = None;
        let mut notice = None;
        let idle = self.jobs.is_empty() && self.background_jobs.is_empty();
        if idle {
            let recent = !self.desk.session().subsessions.is_empty();
            if idle_panel(ui, recent) {
                self.focus_prompt = true;
            }
            if !recent {
                return None;
            }
        }
        let mut sessions = self.running_sessions().collect::<Vec<_>>();
        sessions.sort_unstable_by_key(|i| (*i != index, *i));
        sessions.dedup();
        for i in sessions {
            let session = &self.desk.sessions[i];
            ui.push_id(&session.id, |ui| {
                let active = self.session_jobs(i).map(active_count).sum::<usize>();
                let (open, selected) = session_header(ui, session.name(), i == index, active);
                if selected {
                    switch = Some(i);
                }
                if !open {
                    return;
                }
                for job in self.session_jobs(i) {
                    let p = job.route.provider();
                    ui.push_id(p, |ui| {
                        if let Err(e) = provider_group(ui, job, p) {
                            notice = Some(e.to_string());
                        }
                    });
                }
                ui.add_space(6.);
            });
        }
        if let Some(message) = notice {
            self.notice = message;
        }
        let recent = |ui: &mut Ui| {
            let mut heading = idle;
            for child in &self.desk.session().subsessions {
                if self.session_jobs(index).any(|j| {
                    j.sides[child.provider as usize]
                        .agents
                        .contains_key(&child.id)
                }) {
                    continue;
                }
                if !heading {
                    ui.add_space(6.);
                    ui.horizontal(|ui| {
                        ui.add_space(6.);
                        let (_, slot) = ui.allocate_space(vec2(15., 15.));
                        Icon::Clock.draw(ui.painter(), slot.center(), 14., colors().muted);
                        ui.label(label("Recent in this session").family(bold()));
                    });
                    ui.add_space(2.);
                    heading = true;
                }
                let name = if child.description.is_empty() {
                    &child.id
                } else {
                    &child.description
                };
                ui.horizontal_top(|ui| {
                    ui.add_space(6.);
                    let (_, slot) = ui.allocate_space(vec2(16., 19.));
                    let (icon, ink) = Icon::route(Route::Single(child.provider));
                    icon.draw(ui.painter(), slot.center(), 15., ink);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 2.;
                        ui.add(egui::Label::new(name).truncate())
                            .on_hover_text(format!("{name}\n{}", child.id));
                        let status = if model::agent_active(&child.status) {
                            format!("{} · Last seen {}", child.provider.name(), child.status)
                        } else {
                            format!("{} · {}", child.provider.name(), child.status)
                        };
                        ui.add(egui::Label::new(label(&status).size(11.5)).truncate())
                            .on_hover_text(status);
                    });
                });
                ui.add_space(5.);
            }
        };
        if idle {
            egui::CollapsingHeader::new(label("Recent in this session").family(bold()))
                .id_salt(("recent agents", index))
                .default_open(true)
                .show_unindented(ui, recent);
        } else {
            recent(ui);
        }
        switch
    }

    pub(super) fn background_bar(&mut self, ui: &mut Ui, index: usize, ctx: &Context) {
        let mut open = false;
        ui.horizontal_wrapped(|ui| {
            for p in BOTH {
                let Some(job) = self.background_jobs.get(&(index, p)) else {
                    continue;
                };
                let live = &job.sides[p as usize];
                let waiting = !live.requests.is_empty();
                let peer = format!("Waiting for {}", model::other(p).name());
                let state = if job.stopping() {
                    "Stopping…"
                } else if waiting {
                    "Needs you"
                } else if job.waiting_on_peer() {
                    &peer
                } else if job.paired {
                    "Working"
                } else {
                    "Background"
                };
                let name = format!("{} · {state}", p.name());
                state_sign(ui, dots::SIZE, job, Sign::of(job));
                let button = Button::new(RichText::new(name).color(if waiting {
                    colors().warn
                } else {
                    colors().accent
                }));
                if ui
                    .add(button)
                    .on_hover_text("Show agents and stop controls")
                    .clicked()
                {
                    open = true;
                }
            }
        });
        if open {
            self.show_tab(ctx, Tab::Agents);
        }
    }
}

// Keep the full illustration out of the way when there is history to read.
fn idle_panel(ui: &mut Ui, recent: bool) -> bool {
    let c = colors();
    if !recent {
        ui.add_space(((ui.available_height() - 192.) * 0.34).clamp(8., 140.));
    }
    ui.vertical_centered(|ui| {
        let size = if recent {
            vec2(96., 66.)
        } else {
            vec2(138., 84.)
        };
        let (r, _) = ui.allocate_exact_size(size, Sense::hover());
        mascot::Pose::Sleep.paint(ui, r, 0.);
        ui.add_space(6.);
        ui.label(title("No agents running"));
        ui.label(label("Agents from all your sessions\nappear here while they work.").size(12.5));
        if recent {
            ui.add_space(8.);
            return false;
        }
        ui.add_space(11.);
        ui.add(
            Button::new(RichText::new("Go to chat").size(12.5).color(c.accent))
                .corner_radius(5)
                .min_size(vec2(105., 31.)),
        )
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(format!("Focus the message box · {}", shortcut("L")))
        .clicked()
    })
    .inner
}

fn session_header(ui: &mut Ui, name: &str, current: bool, active: usize) -> (bool, bool) {
    let c = colors();
    let id = ui.make_persistent_id("agent tree folded");
    let mut folded = ui.data(|d| d.get_temp::<bool>(id).unwrap_or_default());
    let (_, r) = ui.allocate_space(vec2(ui.available_width(), 36.));
    let mut arrow = r;
    arrow.min.x = r.right() - 26.;
    let toggle = art::named(
        ui.interact(arrow, id, Sense::click()),
        if folded {
            "Expand session"
        } else {
            "Collapse session"
        },
    );
    if toggle.clicked() {
        folded = !folded;
        ui.data_mut(|d| d.insert_temp(id, folded));
    }
    let mut title = r;
    title.max.x = arrow.left();
    let select = art::named(ui.interact(title, id.with("select"), Sense::click()), name)
        .on_hover_text(format!("Open {name}"))
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let p = ui.painter();
    let ink = if current { c.accent } else { c.fg };
    choice_background(ui, r, &select, current, c.bar);
    choice_background(ui, arrow.shrink(3.), &toggle, false, Color32::TRANSPARENT);
    (if folded { Icon::Right } else { Icon::Down }).draw(p, arrow.center(), 13., c.muted);
    Icon::Folder.draw(p, r.left_center() + vec2(17., 0.), 16., ink);
    title.min.x += 32.;
    let summary = if active > 0 {
        format!("{active} active")
    } else {
        "Finishing".to_owned()
    };
    let count = p.text(
        title.right_center(),
        Align2::RIGHT_CENTER,
        summary,
        FontId::proportional(11.),
        c.muted,
    );
    title.max.x = count.left() - 6.;
    chrome::line(p, title, name, FontId::new(12.5, bold()), ink);
    (!folded, select.clicked())
}

fn stop_button(ui: &Ui, rect: Rect, name: &str) -> bool {
    let response = art::named(
        ui.interact(rect, ui.id().with("stop"), Sense::click()),
        name,
    )
    .on_hover_text(name)
    .on_hover_cursor(egui::CursorIcon::PointingHand);
    let hot = response.hovered() || response.has_focus();
    let ink = if hot { colors().red } else { colors().muted };
    let p = ui.painter();
    if hot {
        p.rect_filled(rect, 4., mix(colors().canvas, ink, 0.12));
    }
    p.circle_stroke(rect.center(), 6.5, Stroke::new(1_f32, ink));
    p.rect_filled(Rect::from_center_size(rect.center(), vec2(5., 5.)), 1., ink);
    response.clicked()
}

/// The dots, or a dot that stands still in their place, so that the words after it do not move.
fn state_sign(ui: &mut Ui, size: f32, job: &Job, sign: Option<Sign>) {
    let (_, slot) = ui.allocate_space(vec2(size, size));
    if let Some(sign) = sign {
        dots::paint(ui.painter(), slot.center(), size, sign);
    } else {
        let ink = if job.waiting_on_user() {
            colors().warn
        } else {
            colors().faint
        };
        ui.painter().circle_filled(slot.center(), 3., ink);
    }
}

fn provider_group(ui: &mut Ui, job: &Job, p: Provider) -> Result<()> {
    let live = &job.sides[p as usize];
    let waiting = !live.requests.is_empty();
    let c = colors();
    let peer = format!("Waiting for {}", model::other(p).name());
    let text = if job.stopping() {
        "Stopping…"
    } else if waiting {
        "Waiting for you"
    } else if job.waiting_on_peer() {
        &peer
    } else if job.background() {
        "In background"
    } else {
        &live.activity
    };
    ui.horizontal(|ui| {
        ui.set_height(27.);
        ui.add_space(6.);
        let (r, _) = ui.allocate_exact_size(vec2(16., 16.), Sense::hover());
        Icon::route(Route::Single(p))
            .0
            .draw(ui.painter(), r.center(), 15., c.fg);
        ui.label(RichText::new(p.name()).family(bold()).size(12.5));
        // Its agents below have signs of their own.
        let agents = live.agents.values().any(|(_, s)| model::agent_active(s));
        state_sign(ui, dots::SMALL, job, Sign::of(job).filter(|_| !agents));
        ui.add(
            egui::Label::new(
                label(text)
                    .size(11.5)
                    .color(if waiting { c.warn } else { c.muted }),
            )
            .truncate(),
        )
        .on_hover_text(text);
    });
    let mut list = live.agents.iter().collect::<Vec<_>>();
    list.sort_by_key(|(_, (_, status))| !model::agent_active(status));
    let count = list.len();
    ui.spacing_mut().item_spacing.y = 0.;
    for (n, (id, (name, status))) in list.into_iter().enumerate() {
        ui.push_id(id, |ui| -> Result<()> {
            let title = if name.is_empty() { id } else { name };
            let active = model::agent_active(status);
            let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 47.), Sense::hover());
            resp.widget_info(|| {
                let text = format!("{title} · {status}");
                egui::WidgetInfo::labeled(egui::WidgetType::Label, true, text)
            });
            resp.on_hover_text(format!("{title}\n{id}\n{status}"));
            let center = r.left_top() + vec2(34., 14.);
            let painter = ui.painter();
            let x = r.left() + 15.;
            let branch = Stroke::new(1_f32, c.border);
            painter.vline(
                x,
                r.top() - if n == 0 { 4. } else { 0. }..=if n + 1 == count {
                    center.y
                } else {
                    r.bottom()
                },
                branch,
            );
            painter.hline(x..=center.x - 9., center.y, branch);
            if active && status != "stopping" && !job.stopping() {
                dots::paint(painter, center, dots::SMALL, Sign::Think);
            } else {
                let ink = match status.as_str() {
                    "failed" => c.red,
                    _ if active => c.accent,
                    _ => c.faint,
                };
                painter.circle_filled(center, 3.5, ink);
            }
            let mut line =
                Rect::from_min_max(r.min + vec2(47., 3.), r.right_top() + vec2(-4., 25.));
            if !job.stopping()
                && let Some(target) = live.targets.get(id)
            {
                let stop = Rect::from_center_size(r.right_top() + vec2(-15., 16.), vec2(25., 25.));
                line.max.x = stop.left() - 3.;
                if stop_button(ui, stop, &format!("Stop only this agent · {title}")) {
                    job.stop_agent(target)?;
                }
            }
            chrome::line(
                painter,
                line,
                title,
                FontId::proportional(12.5),
                if active { c.fg } else { c.muted },
            );
            let mut detail = if status == "running" {
                "Running".to_owned()
            } else {
                status.clone()
            };
            if active && let Some(start) = live.since.get(id) {
                let secs = start.elapsed().as_secs();
                if secs >= 60 {
                    detail.push_str(&format!(" · {}m {}s", secs / 60, secs % 60));
                } else {
                    detail.push_str(&format!(" · {secs}s"));
                }
                ui.ctx().request_repaint_after(Duration::from_secs(1));
            }
            chrome::line(
                painter,
                line.translate(vec2(0., 18.)),
                &detail,
                FontId::proportional(11.5),
                c.muted,
            );
            Ok(())
        })
        .inner?;
    }
    if job.background() && !job.stopping() {
        ui.add_space(4.);
        ui.separator();
        let name = format!("Stop all {} work in this session", p.name());
        let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 30.), Sense::click());
        let resp = art::named(resp, &name)
            .on_hover_text(format!("Stop the background {} turn and its agents in this session. Other sessions keep running.", p.name()))
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        choice_background(ui, r, &resp, false, c.bar);
        let ink = if resp.hovered() || resp.has_focus() {
            c.red
        } else {
            c.muted
        };
        let center = r.left_center() + vec2(15., 0.);
        ui.painter()
            .circle_stroke(center, 6.5, Stroke::new(1_f32, ink));
        ui.painter()
            .rect_filled(Rect::from_center_size(center, vec2(5., 5.)), 1., ink);
        chrome::line(
            ui.painter(),
            Rect::from_min_max(r.min + vec2(29., 0.), r.max - vec2(5., 0.)),
            &name,
            FontId::proportional(12.),
            ink,
        );
        if resp.clicked() {
            job.stop();
        }
    }
    Ok(())
}
