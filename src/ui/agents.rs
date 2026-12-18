use super::*;

impl App {
    pub(super) fn agents(&mut self, ui: &mut Ui, index: usize) -> Option<usize> {
        let mut switch = None;
        let mut notice = None;
        let mut managed = false;
        for (&i, board) in &mut self.workflows {
            if let Some(c) = &board.controller {
                managed = true;
                let lead = &c.flow.tasks[0];
                if ui
                    .button(format!(
                        "{} · {} lead · {:?}",
                        self.desk.sessions[i].name(),
                        lead.owner.name(),
                        lead.state
                    ))
                    .clicked()
                {
                    switch = Some(i);
                    board.open = true;
                }
                for t in &c.flow.tasks {
                    ui.label(label(format!(
                        "{}Managed · {} · {:?} · {:?} · {} approvals",
                        "  ".repeat(t.depth),
                        t.owner.name(),
                        t.role,
                        t.state,
                        t.approvals
                    )));
                    for (name, status) in t.native.values() {
                        ui.label(label(format!("  Native · {name} · {status}")));
                    }
                }
                ui.separator();
            }
        }
        if !managed && self.jobs.is_empty() && self.background_jobs.is_empty() {
            ui.label(label("No active agents."));
        }
        let mut sessions = self
            .jobs
            .keys()
            .copied()
            .chain(self.background_jobs.keys().map(|(i, _)| *i))
            .collect::<Vec<_>>();
        sessions.sort_unstable_by_key(|i| (*i != index, *i));
        sessions.dedup();
        for i in sessions {
            ui.push_id(i, |ui| {
                if row(ui, self.desk.sessions[i].name(), i == index).clicked() {
                    switch = Some(i);
                }
                for job in self.session_jobs(i) {
                    for &p in job.route.providers() {
                        ui.push_id(p, |ui| {
                            if let Err(e) = provider_group(ui, job, p) {
                                notice = Some(e.to_string());
                            }
                        });
                    }
                }
                ui.add_space(3.);
                ui.separator();
            });
        }
        if let Some(message) = notice {
            self.notice = message;
        }
        let mut heading = false;
        for child in &self.desk.session().subsessions {
            if self.session_jobs(index).any(|j| {
                j.sides[child.provider as usize]
                    .agents
                    .contains_key(&child.id)
            }) {
                continue;
            }
            if !heading {
                ui.label(label("RECENT SUBSESSIONS"));
                heading = true;
            }
            let name = if child.description.is_empty() {
                &child.id
            } else {
                &child.description
            };
            ui.add(egui::Label::new(name).truncate())
                .on_hover_text(&child.id);
            ui.label(label(format!(
                "{} · Last seen {}",
                child.provider.name(),
                child.status
            )));
            ui.separator();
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
                let state = if job.stopping() {
                    "Stopping…"
                } else if waiting {
                    "Needs you"
                } else {
                    "Background"
                };
                let name = format!("{} · {state}", p.name());
                let button = Button::new(RichText::new(name).color(if waiting {
                    colors().warn
                } else {
                    colors().blue
                }))
                .small();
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

fn provider_group(ui: &mut Ui, job: &Job, p: Provider) -> Result<()> {
    let live = &job.sides[p as usize];
    let waiting = !live.requests.is_empty();
    ui.horizontal_wrapped(|ui| {
        ui.colored_label(
            if waiting {
                colors().warn
            } else {
                colors().blue
            },
            p.name(),
        );
        if job.background() && !job.stopping() {
            let stop = ui.small_button(format!("Stop {}", p.name()));
            if stop
                .on_hover_text(format!("Stop all {} work in this session", p.name()))
                .clicked()
            {
                job.stop();
            }
        }
    });
    let text = if job.stopping() {
        "Stopping…"
    } else if waiting {
        "Waiting for you"
    } else if job.background() {
        "In background"
    } else {
        &live.activity
    };
    ui.add(egui::Label::new(label(text)).truncate())
        .on_hover_text(text);
    let mut list = live.agents.iter().collect::<Vec<_>>();
    list.sort_by_key(|(_, (_, status))| !model::agent_active(status));
    for (id, (name, status)) in list {
        ui.indent(id, |ui| -> Result<()> {
            let title = if name.is_empty() { id } else { name };
            ui.add(egui::Label::new(title).truncate())
                .on_hover_text(format!("{title}\n{id}"));
            ui.horizontal_wrapped(|ui| -> Result<()> {
                ui.label(label(status));
                if job.route != Route::Duet
                    && !job.stopping()
                    && let Some(target) = live.targets.get(id)
                    && art::named(ui.small_button("Stop"), &format!("Stop {title}")).clicked()
                {
                    job.stop_agent(target)?;
                }
                Ok(())
            })
            .inner
        })
        .inner?;
    }
    Ok(())
}
