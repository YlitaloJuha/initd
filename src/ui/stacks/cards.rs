use super::*;

// Overlap a bounded window of cards. Front cards are painted last, while the
// exposed strip of every earlier card remains its own stable click target.
struct Slot {
    kind: Kind,
    index: usize,
    rect: Rect,
    hit: Rect,
}

fn slots(area: Rect, kind: Kind, count: usize, focus: usize, wide: bool) -> Vec<Slot> {
    let photos = kind == Kind::Files;
    let size = match (wide, photos) {
        (true, true) => vec2(area.width().min(98.), 69.),
        (true, false) => vec2(area.width().min(98.), 47.),
        (false, true) => vec2(57., 39.),
        (false, false) => vec2(44., 36.),
    }
    .min(area.size());
    let extent = if wide { area.height() } else { area.width() };
    let card = if wide { size.y } else { size.x };
    let step = if wide && photos { 34. } else { 26. };
    let capacity = 1 + ((extent - card) / step).floor() as usize;
    let len = count.min(capacity);
    if len == 0 {
        return vec![];
    }
    let start = focus.saturating_sub(len / 2).min(count - len);
    let spare = (extent - card - step * (len - 1) as f32).max(0.);
    let lift = if photos && focus + 1 < start + len {
        spare.min(card - step)
    } else {
        0.
    };
    let stride = ((extent - card - lift) / len.saturating_sub(1).max(1) as f32)
        .min(card * if photos { 0.80 } else { 0.92 })
        .min(card - lift);
    let used = (len - 1) as f32 * stride + card + lift;
    (0..len)
        .map(|i| {
            let index = start + i;
            let offset = stride * i as f32 + if index > focus { lift } else { 0. };
            let stagger = if len == 1 || index == focus {
                0.
            } else if i % 2 == 0 {
                -2.
            } else {
                2.
            };
            let pos = if wide {
                area.center_top() + vec2(-size.x / 2. + stagger, offset)
            } else {
                area.right_center() + vec2(-used + offset, -size.y / 2. + stagger)
            };
            let rect = Rect::from_min_size(pos, size);
            let mut hit = rect;
            if i + 1 < len {
                let exposed = stride + if index == focus { lift } else { 0. };
                if wide {
                    hit.max.y = hit.min.y + exposed;
                } else {
                    hit.max.x = hit.min.x + exposed;
                }
            }
            Slot {
                kind,
                index,
                rect,
                hit,
            }
        })
        .collect()
}

impl App {
    pub(in crate::ui) fn stack_counts(&self) -> (usize, usize) {
        let prefs = self.desk.appearance;
        (
            if prefs.agents {
                self.stacks.agents.len()
            } else {
                0
            },
            if prefs.thumbnails {
                self.stacks.files.len()
            } else {
                0
            },
        )
    }

    pub(in crate::ui) fn stack_cards(&mut self, ui: &mut Ui, region: Rect, wide: bool) {
        let (agents, files) = self.stack_counts();
        if (agents, files) == (0, 0) || region.height() < 24. || region.width() < 44. {
            return;
        }
        let focus = self.stacks.focus();
        let mut a = region;
        let mut f = region;
        if agents > 0 && files > 0 {
            if wide {
                let height =
                    (47. + agents.saturating_sub(1) as f32 * 43.).min(region.height() * 0.32);
                a.max.y = a.min.y + height;
                f.min.y = a.max.y + 18.;
            } else {
                let width =
                    (44. + agents.saturating_sub(1) as f32 * 32.).min(region.width() * 0.38);
                f.min.x = a.min.x + width + 16.;
                a.max.x = a.min.x + width;
            }
        }
        let mut cards = slots(a, Kind::Agents, agents, 0, wide);
        let more = self.stacks.new_file && files > 0 && wide && f.height() >= 120.;
        if more {
            f.max.y -= 31.;
        }
        cards.extend(slots(f, Kind::Files, files, focus, wide));
        let mut hot = None;
        let mut top = None;
        for (i, c) in cards.iter().enumerate() {
            let id = ui
                .id()
                .with(("chat stack", self.desk.active, c.kind, c.index));
            let resp = ui.interact(c.hit, id, Sense::click());
            let hint = match c.kind {
                Kind::Files => {
                    let item = &self.stacks.files[c.index];
                    format!(
                        "{} · {} of {}\n{}\n{}",
                        item.name(&self.store.media),
                        c.index + 1,
                        files,
                        item.origin(self.desk.session()),
                        item.path.display()
                    )
                }
                Kind::Agents => {
                    let agent = &self.stacks.agents[c.index];
                    format!(
                        "{} · {} of {}\n{} · {}",
                        agent.name,
                        c.index + 1,
                        agents,
                        agent.provider.name(),
                        agent.status
                    )
                }
            };
            if resp.hovered() || resp.has_focus() {
                hot = Some(i);
            }
            if art::named(resp, &hint).clicked() {
                self.open_stack(c.kind, c.index, Some(id));
            }
            if c.kind == Kind::Files && c.index == focus {
                top = Some(i);
            }
        }
        let count = |kind| cards.iter().filter(|c| c.kind == kind).count();
        let hidden = [agents - count(Kind::Agents), files - count(Kind::Files)];
        let last = |kind| cards.iter().rposition(|c| c.kind == kind);
        for i in (0..cards.len()).filter(|i| Some(*i) != hot).chain(hot) {
            let slot = &cards[i];
            let agent = slot.kind == Kind::Agents;
            let raised = Some(i) == hot;
            let lift = if self.desk.appearance.reduce_motion {
                0.
            } else {
                ui.ctx()
                    .animate_bool(ui.id().with(("lift", slot.kind, slot.index)), raised)
            };
            let r = slot.rect.translate(if wide {
                vec2(-5. * lift, 0.)
            } else {
                vec2(0., -3. * lift)
            });
            let active = Some(i) == top;
            let p = ui.painter();
            p.rect_filled(
                r.expand(1.5).translate(vec2(0., 1.5)),
                9.,
                Color32::from_black_alpha(42),
            );
            p.rect_filled(
                r,
                8.,
                if agent {
                    colors().bar
                } else {
                    colors().surface
                },
            );
            if agent {
                agent_card(
                    p,
                    r,
                    &self.stacks.agents[slot.index],
                    wide,
                    raised || slot.hit.height() >= 42.,
                );
            } else {
                self.file_card(ui, r, slot.index, wide, raised || slot.hit.height() >= 50.);
            }
            p.rect_stroke(
                r,
                8.,
                Stroke::new(
                    if raised || active { 1.5_f32 } else { 1. },
                    if raised {
                        colors().blue
                    } else if active {
                        colors().accent
                    } else {
                        colors().border
                    },
                ),
                egui::StrokeKind::Inside,
            );
            let extra = hidden[usize::from(!agent)];
            if extra > 0 && Some(i) == last(slot.kind) {
                let badge = Rect::from_min_size(r.right_bottom() - vec2(35., 19.), vec2(33., 17.));
                p.rect_filled(badge, 6., colors().select);
                p.text(
                    badge.center(),
                    Align2::CENTER_CENTER,
                    if extra > 99 {
                        "99+".into()
                    } else {
                        format!("+{extra}")
                    },
                    FontId::proportional(11.),
                    colors().fg,
                );
            }
        }
        if more {
            let r = Rect::from_min_size(f.left_bottom() + vec2(0., 4.), vec2(f.width(), 24.));
            if ui.put(r, Button::new("New file")).clicked() {
                self.stacks.new_file = false;
                self.stacks.jump = Some(self.desk.session().history.len());
                ui.ctx().request_repaint();
            }
        }
    }

    fn file_card(&mut self, ui: &Ui, r: Rect, index: usize, wide: bool, show_source: bool) {
        let item = &self.stacks.files[index];
        let path = &item.path;
        let p = ui.painter();
        if paint::is_image(path) {
            match self.paint.thumbnail(path, ui.ctx(), &self.tx) {
                Ok(Some(tex)) => {
                    let mut image = egui::Image::new(tex).corner_radius(6.);
                    let size = tex.size_vec2();
                    let crop = (size.x / size.y) / (r.width() / r.height());
                    let extent = vec2((1. / crop).min(1.), crop.min(1.));
                    image = image.uv(Rect::from_center_size(egui::pos2(0.5, 0.5), extent));
                    image.paint_at(ui, r.shrink(2.));
                }
                Ok(None) => Icon::Media.draw(p, r.center(), 16., colors().faint),
                Err(()) => {
                    if wide {
                        p.text(
                            r.center(),
                            Align2::CENTER_CENTER,
                            "Unavailable",
                            FontId::proportional(11.),
                            colors().warn,
                        );
                    } else {
                        Icon::Info.draw(p, r.center(), 16., colors().warn);
                    }
                }
            }
        } else {
            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or_default()
                .to_ascii_lowercase();
            let (mark, ink, _) =
                language_tile(&ext).unwrap_or(("•", colors().icon_neutral, "File"));
            let tag = Rect::from_min_size(r.min + vec2(6., 7.), vec2(20., 19.));
            p.rect_filled(tag, 4., ink.gamma_multiply(0.15));
            if mark == "•" {
                Icon::File.draw(p, tag.center(), 14., ink);
            } else {
                p.text(
                    tag.center(),
                    Align2::CENTER_CENTER,
                    mark,
                    FontId::monospace(11.),
                    ink,
                );
            }
            if wide {
                chrome::line(
                    p,
                    Rect::from_min_max(
                        tag.right_top() + vec2(4., 0.),
                        egui::pos2(r.right() - 4., tag.bottom()),
                    ),
                    &file_name(path),
                    FontId::proportional(11.5),
                    colors().fg,
                );
                if !show_source {
                    return;
                }
                let subtitle = match item.source {
                    Source::Draft => "Draft".to_string(),
                    Source::Entry(n) if self.desk.session().history[n].input => "You".to_string(),
                    Source::Entry(n) => self.desk.session().history[n].author.clone(),
                    Source::Live(p) => p.name().to_owned(),
                };
                chrome::line(
                    p,
                    Rect::from_min_size(r.min + vec2(8., 30.), vec2(r.width() - 14., 17.)),
                    &subtitle,
                    FontId::proportional(11.),
                    colors().muted,
                );
            }
        }
    }
}

fn agent_card(p: &egui::Painter, r: Rect, agent: &Agent, wide: bool, show_status: bool) {
    let (icon, ink) = Icon::route(Route::Single(agent.provider));
    let center = r.min + vec2(16., if wide { 15. } else { r.height() / 2. });
    icon.draw(p, center, 16., ink);
    p.circle_filled(center + vec2(7., 6.), 4.5, colors().bar);
    p.circle_filled(center + vec2(7., 6.), 3., agent.ink());
    if wide {
        chrome::line(
            p,
            Rect::from_min_size(r.min + vec2(30., 5.), vec2(r.width() - 36., 19.)),
            &agent.name,
            FontId::proportional(12.),
            colors().fg,
        );
        if show_status && r.height() > 41. {
            chrome::line(
                p,
                Rect::from_min_size(r.min + vec2(8., 24.), vec2(r.width() - 14., 18.)),
                &agent.status,
                FontId::proportional(11.),
                colors().muted,
            );
        }
    }
}
