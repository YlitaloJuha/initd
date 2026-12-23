use super::*;

enum Content {
    Picture(egui::TextureHandle),
    Text(String),
}

pub(super) struct Preview {
    path: PathBuf,
    rx: Receiver<Reply<Content>>,
    ready: Option<Reply<Content>>,
}

impl Preview {
    fn start(ctx: &Context, path: PathBuf, folders: Vec<PathBuf>, media: PathBuf) -> Self {
        let (tx, rx) = mpsc::channel();
        let file = path.clone();
        let ctx = ctx.clone();
        thread::spawn(move || {
            let load = || -> Result<Content> {
                if paint::is_image(&file) {
                    let safe = paint::checked_image(&file, &folders, &media)?;
                    let image = media::load(&safe)?;
                    let image = if image.width() > 2400 || image.height() > 1600 {
                        image::DynamicImage::ImageRgba8(image)
                            .thumbnail(2400, 1600)
                            .into_rgba8()
                    } else {
                        image
                    };
                    let image = egui::ColorImage::from_rgba_unmultiplied(
                        [image.width() as usize, image.height() as usize],
                        image.as_raw(),
                    );
                    Ok(Content::Picture(ctx.load_texture(
                        "Stack preview",
                        image,
                        egui::TextureOptions::LINEAR,
                    )))
                } else {
                    ensure!(
                        folders.iter().any(|r| file.starts_with(r)),
                        "Outside the session folders"
                    );
                    let doc = Document::open(file, &folders)?;
                    Ok(Content::Text(chrome::short(doc.text(), 24_000)))
                }
            };
            let _ = tx.send(load().map_err(|e| format!("{e:#}")));
            ctx.request_repaint();
        });
        Self {
            path,
            rx,
            ready: None,
        }
    }

    fn draw(&mut self, ui: &mut Ui, code_size: u8) {
        if self.ready.is_none() {
            self.ready = self.rx.try_recv().ok();
        }
        let area = ui.available_rect_before_wrap();
        match &self.ready {
            None => {
                ui.painter().text(
                    area.center(),
                    Align2::CENTER_CENTER,
                    "Loading…",
                    FontId::proportional(14.),
                    colors().muted,
                );
            }
            Some(Err(e)) => {
                ui.colored_label(colors().warn, "Preview unavailable");
                ui.add(egui::Label::new(label(e)).wrap());
            }
            Some(Ok(Content::Picture(tex))) => {
                let size = tex.size_vec2();
                let scale = (area.width() / size.x).min(area.height() / size.y).min(2.);
                egui::Image::new(tex)
                    .paint_at(ui, Rect::from_center_size(area.center(), size * scale));
            }
            Some(Ok(Content::Text(body))) => {
                ScrollArea::both().id_salt(&self.path).show(ui, |ui| {
                    ui.add(
                        egui::Label::new(RichText::new(body).monospace().size(code_size as f32))
                            .extend()
                            .selectable(true),
                    );
                });
            }
        }
    }
}

impl App {
    pub(in crate::ui) fn stack_dialog(&mut self, ctx: &Context) {
        let Some((kind, n)) = self.stacks.selection else {
            self.dialog = Dialog::None;
            return;
        };
        let count = self.stacks.len(kind);
        if count == 0 || self.stacks.session != self.desk.session().id {
            self.close_stack(ctx);
            return;
        }
        let n = n.min(count - 1);
        let mut next = n;
        let mut close = false;
        let mut open = false;
        let is_file = kind == Kind::Files;
        let modal = egui::Modal::new("chat stack viewer".into())
            .frame(chrome::compact_frame(ctx).inner_margin(16))
            .show(ctx, |ui| {
                let room = ctx.content_rect().size() - vec2(90., 105.);
                ui.set_width(room.x.min(if is_file { 980. } else { 480. }));
                ui.horizontal(|ui| {
                    ui.label(title(if is_file { "Images" } else { "Agents" }));
                    ui.add_space(12.);
                    let prev = ui.add_enabled(n > 0, Button::new("Previous"));
                    if prev.clicked()
                        || ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::ArrowLeft))
                    {
                        next = n.saturating_sub(1);
                    }
                    ui.label(label(format!("{} / {}", n + 1, count)));
                    if ui.add_enabled(n + 1 < count, Button::new("Next")).clicked()
                        || ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::ArrowRight))
                    {
                        next = (n + 1).min(count - 1);
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        close = ui.button("Close").clicked();
                    });
                });
                ui.separator();
                if is_file {
                    let item = &self.stacks.files[n];
                    ui.add(
                        egui::Label::new(
                            RichText::new(item.name(&self.store.media)).family(bold()),
                        )
                        .truncate(),
                    )
                    .on_hover_text(item.path.display().to_string());
                    ui.label(label(item.origin(self.desk.session())));
                    let path = &item.path;
                    let outdated = self.stacks.preview.as_ref().is_none_or(|v| v.path != *path);
                    // Finish any pending read before moving on, even while
                    // the user holds down a navigation key.
                    if outdated
                        && self.stacks.preview.as_ref().is_none_or(|v| {
                            v.ready.is_some()
                                || !matches!(v.rx.try_recv(), Err(mpsc::TryRecvError::Empty))
                        })
                    {
                        self.stacks.preview = Some(Preview::start(
                            ctx,
                            path.clone(),
                            self.desk.session().folders.clone(),
                            self.store.media.clone(),
                        ));
                    }
                    let strip = count > 1 && room.y >= 340.;
                    let height = (room.y - if strip { 202. } else { 144. }).clamp(125., 620.);
                    let (r, _) =
                        ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
                    ui.painter().rect_filled(r, 6., colors().canvas);
                    let mut view = ui.new_child(egui::UiBuilder::new().max_rect(r.shrink(9.)));
                    view.set_clip_rect(r.shrink(8.));
                    if let Some(preview) = &mut self.stacks.preview
                        && preview.path == *path
                    {
                        preview.draw(&mut view, self.desk.appearance.code_size);
                    }
                    if strip {
                        // Only request thumbnails for the visible window around the selection.
                        let visible = ((ui.available_width() / 66.) as usize)
                            .clamp(1, 9)
                            .min(count);
                        let from = n.saturating_sub(visible / 2).min(count - visible);
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.;
                            ui.add_space(
                                ((ui.available_width() - visible as f32 * 66.) * 0.5).max(0.),
                            );
                            for i in from..from + visible {
                                let file = &self.stacks.files[i];
                                let (r, button) =
                                    ui.allocate_exact_size(vec2(60., 46.), Sense::click());
                                let hot = i == n || button.hovered() || button.has_focus();
                                ui.painter().rect(
                                    r,
                                    7.,
                                    colors().canvas,
                                    Stroke::new(
                                        if hot { 2_f32 } else { 1_f32 },
                                        if hot { colors().accent } else { colors().edge },
                                    ),
                                    egui::StrokeKind::Inside,
                                );
                                if paint::is_image(&file.path)
                                    && let Ok(Some(tex)) =
                                        self.paint.thumbnail(&file.path, ctx, &self.tx)
                                {
                                    let size = tex.size_vec2();
                                    let bounds = r.shrink(4.).size() / size;
                                    egui::Image::new(tex).corner_radius(3.).paint_at(
                                        ui,
                                        Rect::from_center_size(
                                            r.center(),
                                            size * bounds.x.min(bounds.y),
                                        ),
                                    );
                                } else {
                                    Icon::File.draw(ui.painter(), r.center(), 18., colors().muted);
                                }
                                if art::named(button, &file.name(&self.store.media)).clicked() {
                                    next = i;
                                }
                            }
                        });
                    }
                    ui.horizontal(|ui| {
                        if let Source::Entry(entry) = item.source
                            && ui.button("Go to message").clicked()
                        {
                            self.stacks.jump = Some(entry);
                            close = true;
                        }
                        let draft = item.source == Source::Draft
                            && self.desk.session().draft.images.contains(path);
                        let text = if draft {
                            "Annotate"
                        } else if paint::is_image(path) {
                            "Open image"
                        } else {
                            "Open in editor"
                        };
                        open = ui.button(text).clicked();
                    });
                } else {
                    // Reserve the same space across runs so Previous, Next and Close
                    // stay under the pointer as the selected agent changes.
                    let height = (room.y - 54.).clamp(110., 385.);
                    let list = if count > 1 {
                        (height * 0.32).min(100.)
                    } else {
                        0.
                    };
                    if count > 1 {
                        ScrollArea::vertical()
                            .id_salt("agent list")
                            .max_height(list)
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                ui.spacing_mut().item_spacing.y = 0.;
                                let key = ui.id().with("last selection");
                                let changed = ui.data_mut(|d| {
                                    let previous = d.get_temp::<usize>(key);
                                    d.insert_temp(key, n);
                                    previous != Some(n)
                                });
                                for (i, agent) in self.stacks.agents.iter().enumerate() {
                                    let state = agent.age.map_or_else(
                                        || agent.status.clone(),
                                        |age| model::span(age.as_secs()),
                                    );
                                    let text = if agent.id.is_some() {
                                        format!(
                                            "{} · {} · {state}",
                                            agent.name,
                                            agent.provider.name()
                                        )
                                    } else {
                                        format!("{} · {state}", agent.name)
                                    };
                                    let row =
                                        chrome::menu_choice(ui, &text, n == i).on_hover_text(text);
                                    if row.clicked() {
                                        next = i;
                                    }
                                    if changed && n == i {
                                        row.scroll_to_me(None);
                                    }
                                }
                            });
                        ui.separator();
                    }
                    ScrollArea::vertical()
                        .id_salt(("agent details", n))
                        .max_height(height - list)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            self.agent_details(ui, n);
                            if let Some(entry) = self.stacks.agents[n].history
                                && ui.button("Go to message").clicked()
                            {
                                self.stacks.jump = Some(entry);
                                close = true;
                            }
                        });
                }
            });
        if open {
            let item = &self.stacks.files[n];
            let path = item.path.clone();
            let index = if item.source == Source::Draft {
                self.desk
                    .session()
                    .draft
                    .images
                    .iter()
                    .position(|p| p == &path)
            } else {
                None
            };
            self.close_stack(ctx);
            if index.is_some() {
                self.preview(ctx, path, index);
            } else {
                self.open_file(ctx, path);
            }
        } else if close || modal.should_close() {
            self.close_stack(ctx);
        } else if next != n {
            self.stacks.selection = Some((kind, next));
            ctx.request_repaint();
        }
    }

    fn close_stack(&mut self, ctx: &Context) {
        self.stacks.selection = None;
        self.stacks.preview = None;
        self.dialog = Dialog::None;
        if let Some(id) = self.stacks.restore_focus.take() {
            ctx.memory_mut(|m| m.request_focus(id));
        }
        ctx.request_repaint();
    }

    fn agent_details(&mut self, ui: &mut Ui, n: usize) {
        let agent = &self.stacks.agents[n];
        let provider = agent.provider;
        ui.horizontal_wrapped(|ui| {
            let (icon, ink) = Icon::route(Route::Single(provider));
            let (r, _) = ui.allocate_exact_size(vec2(20., 20.), Sense::hover());
            icon.draw(ui.painter(), r.center(), 18., ink);
            ui.label(title(&agent.name));
        });
        if let Some(entry) = agent.history
            && let Some(work) = &self.desk.session().history[entry].work
        {
            ui.label(label(format!(
                "{} · {} · {}",
                agent.status,
                model::span(work.secs),
                model::count(work.steps.len(), "step")
            )));
            ScrollArea::vertical()
                .id_salt(("past run", entry))
                .max_height(240.)
                .show(ui, |ui| {
                    for (failed, title) in &work.steps {
                        ui.colored_label(if *failed { colors().red } else { colors().fg }, title);
                    }
                });
            return;
        }
        if agent.id.is_some() {
            ui.label(label(if agent.recent {
                format!("{} · Last seen", provider.name())
            } else {
                provider.name().to_owned()
            }));
        }
        ui.horizontal_wrapped(|ui| {
            ui.colored_label(agent.ink(), &agent.status);
            if let Some(age) = agent.age {
                ui.label(label(format!("{} elapsed", model::span(age.as_secs()))));
                ui.ctx().request_repaint_after(Duration::from_secs(1));
            }
        });
        if let Some(id) = &agent.id {
            ui.add(egui::Label::new(label(id)).wrap().selectable(true));
        }
        if agent.recent {
            return;
        }
        let mut error = None;
        if let Some(job) = self
            .session_jobs(self.desk.active)
            .find(|j| j.route.provider() == provider)
        {
            let live = &job.sides[provider as usize];
            if let Some(id) = &agent.id {
                if !job.stopping()
                    && let Some(target) = live.targets.get(id)
                    && ui.button("Stop this agent").clicked()
                    && let Err(e) = job.stop_agent(target)
                {
                    error = Some(e.to_string());
                }
            } else {
                if agent.waiting {
                    ui.label(label("Close this view to answer in the composer."));
                }
                ScrollArea::vertical().max_height(172.).show(ui, |ui| {
                    for step in live.steps.iter().rev().take(6) {
                        ui.add(egui::Label::new(step.title()).truncate())
                            .on_hover_text(step.title());
                    }
                });
                if !job.stopping()
                    && ui
                        .button(format!("Stop {} and its agents", provider.name()))
                        .clicked()
                {
                    job.stop();
                }
            }
        }
        if let Some(error) = error {
            self.notice = error;
        }
    }
}
