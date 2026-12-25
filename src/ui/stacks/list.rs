//! Agents read as a short text list: one row per agent with its running time
//! and a Stop control. A wide chat shows it in the right margin above the
//! thumbnails, a narrow one above the composer. Finished work folds into a
//! single row so running agents stay in view. The list uses the chat's type
//! size, so it reads as part of the conversation rather than as a footnote.
use super::*;

/// The height of one row for text of `size` points.
fn row_height(size: f32) -> f32 {
    (size * 2.).max(28.)
}

/// Whole units such as "40s", "5m" or "1h 5m", so the row only changes
/// when the number a reader sees does.
fn compact(age: Duration) -> String {
    let secs = age.as_secs();
    match secs {
        0..60 => format!("{secs}s"),
        60..3600 => format!("{}m", secs / 60),
        _ => format!("{}h {}m", secs / 3600, secs % 3600 / 60),
    }
}

enum Pick {
    Open(usize, egui::Id),
    Stop(usize),
    Fold,
}

fn wheel_id() -> egui::Id {
    egui::Id::new("agent list wheel")
}

/// Whether the pointer is over an agent list that can scroll. The list sits
/// in the conversation's margin and is drawn after the conversation, which
/// would otherwise take every wheel movement over it. A short list leaves
/// the wheel to the conversation.
pub(in crate::ui) fn agent_list_takes_wheel(ctx: &Context) -> bool {
    let list = ctx.data_mut(|d| {
        let list = d.get_temp::<Rect>(wheel_id());
        d.remove::<Rect>(wheel_id());
        list
    });
    let pointer = ctx.input(|i| i.pointer.hover_pos());
    list.zip(pointer)
        .is_some_and(|(list, at)| list.contains(at))
}

impl App {
    /// Draws the list and says whether there was anything to show.
    pub(in crate::ui) fn agent_list(&mut self, ui: &mut Ui) -> bool {
        let (count, _) = self.stack_counts();
        if count == 0 {
            return false;
        }
        let agents = &self.stacks.agents;
        // The running turn has its own line above the composer, so its
        // provider's row would only repeat it.
        let own = self
            .jobs
            .get(&self.desk.active)
            .and_then(crate::ui::chat::turn_line);
        let repeats = |a: &Agent| a.id.is_none() && own == Some(a.provider);
        let (finished, running): (Vec<usize>, Vec<usize>) = (0..count)
            .filter(|&n| !repeats(&agents[n]))
            .partition(|&n| agents[n].finished());
        if finished.is_empty() && running.is_empty() {
            return false;
        }
        let mut pick = None;
        let size = f32::from(self.desk.appearance.chat_size);
        let row = row_height(size);
        let inline = running.is_empty() && ui.available_width() >= size * 13.;
        if !inline {
            ui.horizontal(|ui| {
                ui.set_height(size + 8.);
                ui.add_space(4.);
                ui.label(RichText::new("Agents").size(size).color(colors().muted));
            });
        }
        let shown = if self.stacks.show_finished {
            finished.len()
        } else {
            0
        };
        let rows = running.len() + usize::from(!finished.is_empty()) + shown;
        let list = ScrollArea::vertical()
            .id_salt(("agent list", self.desk.active))
            .max_height(row * rows.min(5) as f32 + row * 0.5 * f32::from(rows > 5))
            .auto_shrink([false, true])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.;
                for &n in &running {
                    agent_row(ui, &agents[n], n, size, &mut pick);
                }
                if !finished.is_empty() {
                    let open = self.stacks.show_finished;
                    let (r, resp) =
                        ui.allocate_exact_size(vec2(ui.available_width(), row), Sense::click());
                    let p = ui.painter();
                    choice_background(ui, r, &resp, false, Color32::TRANSPARENT);
                    (if open { Icon::Down } else { Icon::Right }).draw(
                        p,
                        r.left_center() + vec2(14., 0.),
                        12.,
                        colors().muted,
                    );
                    let compact = r.width() < 38. + size * 5.;
                    let text = if compact {
                        format!("{} done", finished.len())
                    } else {
                        format!("{} finished", finished.len())
                    };
                    let mut start = r.left() + if compact { 23. } else { 30. };
                    if inline {
                        let name = p.text(
                            egui::pos2(start, r.center().y),
                            Align2::LEFT_CENTER,
                            "Agents",
                            FontId::proportional(size),
                            colors().muted,
                        );
                        start = name.right() + 10.;
                    }
                    chrome::line(
                        p,
                        Rect::from_min_max(
                            egui::pos2(start, r.top()),
                            r.right_bottom() - vec2(3., 0.),
                        ),
                        &text,
                        FontId::proportional(if compact { 12. } else { size }),
                        colors().muted,
                    );
                    let hint = if open {
                        "Hide finished agents"
                    } else {
                        "Show finished agents"
                    };
                    if art::named(resp, hint).clicked() {
                        pick = Some(Pick::Fold);
                    }
                    if open {
                        for &n in &finished {
                            agent_row(ui, &agents[n], n, size, &mut pick);
                        }
                    }
                }
            });
        if list.content_size.y > list.inner_rect.height() + 0.5 {
            ui.data_mut(|d| d.insert_temp(wheel_id(), list.inner_rect));
        }
        ui.add_space(6.);
        if running.iter().any(|&n| agents[n].age.is_some()) {
            ui.ctx().request_repaint_after(Duration::from_secs(1));
        }
        match pick {
            None => {}
            Some(Pick::Open(n, id)) => self.open_stack(Kind::Agents, n, Some(id)),
            Some(Pick::Stop(n)) => self.stop_listed_agent(n),
            Some(Pick::Fold) => self.stacks.show_finished = !self.stacks.show_finished,
        }
        true
    }

    fn stop_listed_agent(&mut self, n: usize) {
        let agent = &self.stacks.agents[n];
        // A session never has two running jobs for one provider.
        let Some(job) = self
            .session_jobs(self.desk.active)
            .find(|j| j.route.provider() == agent.provider)
        else {
            return;
        };
        let result = match &agent.id {
            None => {
                job.stop();
                Ok(())
            }
            Some(id) => job.sides[agent.provider as usize]
                .targets
                .get(id)
                .map_or(Ok(()), |target| job.stop_agent(target)),
        };
        if let Err(e) = result {
            self.notice = e.to_string();
        }
    }
}

fn agent_row(ui: &mut Ui, agent: &Agent, n: usize, size: f32, pick: &mut Option<Pick>) {
    let row = row_height(size);
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), row), Sense::click());
    let button = Rect::from_center_size(r.right_center() - vec2(15., 0.), vec2(22., 22.));
    let stop = agent.stoppable.then(|| {
        art::named(
            ui.interact(button, resp.id.with("stop"), Sense::click()),
            &format!("Stop {}", agent.name),
        )
    });
    let p = ui.painter();
    choice_background(ui, r, &resp, false, Color32::TRANSPARENT);
    let finished = agent.finished();
    let (icon, ink) = Icon::route(Route::Single(agent.provider));
    icon.draw(
        p,
        r.left_center() + vec2(14., 0.),
        15.,
        if finished { colors().muted } else { ink },
    );
    let mut text = Rect::from_min_max(r.left_top() + vec2(30., 0.), r.right_bottom());
    // Removing Stop during cancellation must not shift the status column.
    text.max.x = if finished {
        r.right() - 8.
    } else {
        button.left() - 4.
    };
    if let Some(stop) = &stop {
        let hot = stop.hovered() || stop.has_focus();
        choice_background(ui, stop.rect, stop, hot, Color32::TRANSPARENT);
        p.rect_filled(
            Rect::from_center_size(stop.rect.center(), vec2(9., 9.)),
            2.,
            if hot { colors().fg } else { colors().muted },
        );
    }
    // Running agents show their time, the rest what became of them.
    let (aside, aside_ink) = if agent.waiting {
        ("Needs you".to_owned(), colors().warn)
    } else if agent.id.is_some() && agent.status.eq_ignore_ascii_case("stopping") {
        ("Stopping…".to_owned(), colors().muted)
    } else if let Some(age) = agent.age.filter(|_| !finished) {
        (compact(age), colors().muted)
    } else if finished && text.width() >= size * 7. {
        (agent.status.clone(), agent.ink())
    } else {
        (String::new(), colors().muted)
    };
    let font = FontId::proportional(size);
    if !aside.is_empty() {
        let at = p.text(
            text.right_center(),
            Align2::RIGHT_CENTER,
            &aside,
            font.clone(),
            aside_ink,
        );
        text.max.x = at.left() - 10.;
    }
    if let Some(sign) = agent.sign.filter(|_| text.width() >= size * 4.) {
        text.max.x -= dots::SMALL;
        let at = text.right_center() + vec2(dots::SMALL * 0.5 + 4., 0.);
        dots::paint(p, at, dots::SMALL, sign);
        text.max.x -= 4.;
    }
    let name_ink = if finished {
        colors().muted
    } else {
        colors().fg
    };
    chrome::line(p, text, &agent.name, font.clone(), name_ink);
    // A provider's own row also says what it is doing right now.
    if agent.id.is_none() && !finished && !agent.waiting {
        let width = p
            .layout_no_wrap(agent.name.clone(), font.clone(), name_ink)
            .size()
            .x;
        let mut detail = text;
        detail.min.x += width + 8.;
        chrome::line(p, detail, &agent.status, font, colors().muted);
    }
    let hint = format!(
        "{} · {} · {}",
        agent.name,
        agent.provider.name(),
        agent.status
    );
    let id = resp.id;
    let open = art::named(resp, &hint).clicked();
    if stop.is_some_and(|s| s.clicked()) {
        *pick = Some(Pick::Stop(n));
    } else if open {
        *pick = Some(Pick::Open(n, id));
    }
}
