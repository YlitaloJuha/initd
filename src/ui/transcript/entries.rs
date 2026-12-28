//! Layout and controls for saved prompts and replies. The active turn and
//! the scrolling viewport stay in the surrounding transcript.
use super::*;

pub(super) struct History<'a> {
    pub session: &'a Session,
    pub lost: [Option<usize>; 2],
    pub dir: &'a Path,
    pub images: &'a mut paint::Images,
    pub tx: &'a Sender<Message>,
    pub prefs: crate::store::Appearance,
}

impl History<'_> {
    pub(super) fn show(
        &mut self,
        ui: &mut Ui,
        show: &mut usize,
        action: &mut Option<Action>,
        jump: Option<usize>,
        mark: Option<(usize, f32)>,
        anchors: &mut scroll::Anchors,
    ) -> Option<usize> {
        let s = self.session;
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
        let mut rows = rows::Rows::begin(ui, self.prefs, background.answered());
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
                        prompt(ui, entry, self.images, self.tx, action);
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
                        let lost = BOTH.into_iter().find(|&p| self.lost[p as usize] == Some(n));
                        let offer = lost.map(|p| Action::StartOver(p, n));
                        self.reply(ui, entry, offer, action, &background);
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

    fn reply(
        &self,
        ui: &mut Ui,
        entry: &Entry,
        offer: Option<Action>,
        action: &mut Option<Action>,
        background: &exchanges::Background,
    ) {
        let s = self.session;
        let dir = self.dir;
        let reduce_motion = self.prefs.reduce_motion;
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
                if let Some(offer) = offer {
                    ui.add_space(4.);
                    let empty = s.draft.text.is_empty() && s.draft.images.is_empty();
                    let button = Button::new("Continue in a new conversation");
                    let help =
                        "Put your message and recent chat text in a draft. Nothing is sent yet.";
                    if ui
                        .add_enabled(empty, button)
                        .on_hover_text(help)
                        .on_disabled_hover_text("Finish your current draft first")
                        .clicked()
                    {
                        *action = Some(offer);
                    }
                }
                exchanges::saved(ui, entry, dir, action, background);
                questions(ui, s, entry, action);
                lookups(ui, entry);
                references(ui, s, entry, linked.as_deref(), action);
                files(ui, dir, entry, linked.as_deref(), action);
                if !entry.body.is_empty() {
                    reply_actions(ui, s, entry, background.body(entry), action, reduce_motion);
                }
            });
    }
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

fn questions(ui: &mut Ui, s: &Session, entry: &Entry, action: &mut Option<Action>) {
    for question in &entry.questions {
        if !entry.body.contains(&question.title) {
            ui.add(egui::Label::new(RichText::new(&question.title).strong()).wrap());
        }
        ui.horizontal_wrapped(|ui| {
            for option in &question.options {
                if ui
                    .add_enabled(
                        !entry.failed && s.draft.text.is_empty() && s.draft.images.is_empty(),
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
}

fn lookups(ui: &mut Ui, entry: &Entry) {
    let Some(work) = &entry.work else { return };
    let mut total = 0;
    let mut failures = 0;
    for (failed, name) in &work.steps {
        if name == "Used initd_code · explore_code" {
            total += 1;
            failures += usize::from(*failed);
        }
    }
    if total == 0 {
        return;
    }
    ui.horizontal_wrapped(|ui| {
        let (_, slot) = ui.allocate_space(egui::vec2(17., 20.));
        Icon::CodeIndex.draw(ui.painter(), slot.center(), 15., colors().accent);
        let text = format!("Code index   ·   {}", model::count(total, "lookup"));
        ui.label(label(text).color(colors().accent));
        if failures > 0 {
            ui.label(label(format!("{failures} failed")).color(colors().warn));
        }
    });
}

fn references(
    ui: &mut Ui,
    s: &Session,
    entry: &Entry,
    linked: Option<&markdown::Reply>,
    action: &mut Option<Action>,
) {
    let mut references = std::collections::BTreeMap::<_, Vec<_>>::new();
    for loc in &entry.locations {
        // Older replies may include a host:port pair among the links.
        if !linked.is_some_and(|r| r.locations.contains(loc))
            && !loc
                .path
                .to_str()
                .is_some_and(crate::locations::address_or_version)
        {
            references.entry(&loc.path).or_default().push(loc);
        }
    }
    if references.is_empty() {
        return;
    }
    let total = references.values().map(Vec::len).sum::<usize>();
    let heading = format!(
        "File links   ·   {} in {}",
        model::count(total, "location"),
        model::count(references.len(), "file")
    );
    let help = "Lines mentioned in the reply or tool output. Open a line to view the source.";
    inset()
        .inner_margin(egui::Margin::symmetric(8, 3))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            egui::CollapsingHeader::new(heading)
                .id_salt("code references")
                .show(ui, |ui| {
                    ui.label(label(help));
                    for (path, mut locations) in references {
                        locations.sort_by_key(|loc| (loc.line, loc.column));

                        let shown = s
                            .folders
                            .iter()
                            .find_map(|dir| path.strip_prefix(dir).ok())
                            .unwrap_or(path);
                        ui.horizontal_wrapped(|ui| {
                            let name = RichText::new(shown.display().to_string())
                                .monospace()
                                .size(12.);
                            ui.add(egui::Label::new(name).truncate())
                                .on_hover_text(path.display().to_string());
                            for loc in locations {
                                let target = if loc.column > 1 {
                                    format!("{}:{}", loc.line, loc.column)
                                } else {
                                    loc.line.to_string()
                                };
                                let tip = format!("Open {} at line {}", path.display(), loc.line);
                                if ui.link(target).on_hover_text(tip).clicked() {
                                    *action = Some(Action::Jump(loc.clone()));
                                }
                            }
                        });
                    }
                });
        });
}

fn files(
    ui: &mut Ui,
    dir: &Path,
    entry: &Entry,
    _linked: Option<&markdown::Reply>,
    action: &mut Option<Action>,
) {
    #[cfg(any(windows, target_os = "macos"))]
    for path in &entry.files {
        if !_linked.is_some_and(|r| r.pages.contains(path)) {
            html::file(ui, path, action);
        }
    }
    // The changes name every other file for as long as their copies are kept.
    let kept =
        |c: &&model::Changes| !entry.files.is_empty() && dir.join("changes").join(&c.id).exists();
    let changes = entry.changes.as_ref().filter(kept);
    let apart =
        |file: &&PathBuf| changes.is_none_or(|c| c.others.contains(file)) || paint::is_image(file);
    let files: Vec<_> = entry.files.iter().filter(apart).collect();
    if let Some(changes) = &entry.changes {
        changed(ui, changes, action);
    }
    if !files.is_empty() {
        let mut group = format!("Files and media   {}", files.len());
        let preview = files
            .iter()
            .filter_map(|path| {
                let name = file_name(path);
                (!(name.len() == 68 && name.ends_with(".png"))).then_some(name)
            })
            .take(2)
            .collect::<Vec<_>>()
            .join(", ");
        if !preview.is_empty() && ui.available_width() > 380. {
            group.push_str("   ·   ");
            group.push_str(&chrome::short(
                &preview,
                ((ui.available_width() - 208.) / 8.) as usize,
            ));
        }
        inset()
            .inner_margin(egui::Margin::symmetric(8, 3))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                egui::CollapsingHeader::new(group)
                    .id_salt("files and media")
                    .show(ui, |ui| {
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
