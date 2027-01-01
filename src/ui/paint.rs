use super::*;
use egui::{ColorImage, TextureHandle, TextureOptions};
use media::{Annotation, Ink, Stroke as Mark};
use std::collections::VecDeque;

pub(super) fn is_image(p: &Path) -> bool {
    p.extension().and_then(|e| e.to_str()).is_some_and(|s| {
        matches!(
            s.to_ascii_lowercase().as_str(),
            "png" | "jpeg" | "jpg" | "webp"
        )
    })
}
pub(super) struct Editor {
    session: usize,
    texture: Option<TextureHandle>,
    pub(super) path: PathBuf,
    index: Option<usize>,
    annotate_copy: bool,
    /// A tool is chosen, so the pointer marks the picture instead of only viewing it.
    pub(super) editing: bool,
    ink: Ink,
    erase: bool,
    colour: [u8; 3],
    pub(super) lines: Vec<Mark>,
    /// The marks before each change, so Undo also brings back erased marks.
    undo: Vec<Vec<Mark>>,
    width: f32,
}
// A slow image must not change the order of the user's attachments. An edit
// replaces an existing slot, so only imports reserve space in the draft.
struct Write {
    ticket: usize,
    edit: Option<(usize, PathBuf)>,
    result: Option<Reply<PathBuf>>,
}

#[derive(Default)]
pub(super) struct Images {
    writes: HashMap<usize, VecDeque<Write>>,
    pub editor: Option<Editor>,
    pub text_paste: bool,
    textures: HashMap<PathBuf, (TextureHandle, u64)>,
    roots: Vec<PathBuf>,
    media: PathBuf,
    clock: u64,
    loading: HashSet<PathBuf>,
    failed: HashSet<PathBuf>,
}
impl Images {
    pub fn busy(&self) -> bool {
        !self.writes.is_empty()
    }

    pub fn saving(&self, session: usize) -> bool {
        self.writes.contains_key(&session)
    }

    pub fn can_attach(&self, session: usize, draft: &Draft) -> bool {
        let pending = self
            .writes
            .get(&session)
            .map_or(0, |q| q.iter().filter(|w| w.edit.is_none()).count());
        draft.images.len() + pending < 8
    }

    pub(super) fn reserve(&mut self, session: usize, edit: Option<(usize, PathBuf)>) -> usize {
        let q = self.writes.entry(session).or_default();
        let ticket = q.back().map_or(0, |w| w.ticket + 1);
        q.push_back(Write {
            ticket,
            edit,
            result: None,
        });
        ticket
    }

    pub(super) fn finish_write(
        &mut self,
        session: usize,
        ticket: usize,
        result: Reply<PathBuf>,
        draft: &mut Draft,
    ) -> Option<String> {
        let q = self.writes.get_mut(&session)?;
        q.iter_mut().find(|w| w.ticket == ticket)?.result = Some(result);
        let mut error = None;
        let images = &mut draft.images;
        while q.front().is_some_and(|w| w.result.is_some()) {
            let write = q.pop_front().unwrap();
            match write.result.unwrap() {
                Err(e) => error = Some(e),
                Ok(path) => {
                    if let Some((index, original)) = write.edit {
                        // Removing another tile may have shifted this one. If the
                        // edited tile itself was removed, do not resurrect it.
                        let target = if images.get(index) == Some(&original) {
                            Some(index)
                        } else {
                            images.iter().position(|p| p == &original)
                        };
                        if let Some(n) = target {
                            images[n] = path;
                        }
                    } else if !images.contains(&path) {
                        // media::store names normalized PNGs by content hash.
                        images.push(path);
                    }
                }
            }
        }
        if q.is_empty() {
            self.writes.remove(&session);
        }
        error
    }

    pub fn scope(&mut self, roots: &[PathBuf], media: &Path) {
        if self.roots != roots || self.media != media {
            self.roots = roots.to_vec();
            self.media = media.into();
            self.failed.clear();
        }
    }

    pub fn thumbnail(
        &mut self,
        path: &Path,
        ctx: &Context,
        tx: &Sender<Message>,
    ) -> Result<Option<&TextureHandle>, ()> {
        if !path.starts_with(&self.media) && !self.roots.iter().any(|r| path.starts_with(r)) {
            return Err(());
        }
        self.fetch(path, ctx, tx);
        if self.failed.contains(path) {
            return Err(());
        }
        self.clock += 1;
        Ok(self.textures.get_mut(path).map(|(tex, age)| {
            *age = self.clock;
            &*tex
        }))
    }

    fn fetch(&mut self, path: &Path, ctx: &Context, tx: &Sender<Message>) {
        if self.textures.contains_key(path)
            || self.failed.contains(path)
            || self.loading.len() >= 2
            || !self.loading.insert(path.into())
        {
            return;
        }
        let p = path.to_owned();
        let roots = self.roots.clone();
        let media = self.media.clone();
        let ctx = ctx.clone();
        let tx = tx.clone();
        thread::spawn(move || {
            let result = checked_image(&p, &roots, &media)
                .and_then(|safe| media::load(&safe))
                .map(|img| {
                    image::DynamicImage::ImageRgba8(img)
                        .thumbnail(160, 108)
                        .into_rgba8()
                })
                .map_err(|e| e.to_string());
            let _ = tx.send(Message::Texture(p, false, result));
            ctx.request_repaint();
        });
    }
    pub fn loaded(
        &mut self,
        ctx: &Context,
        path: PathBuf,
        full: bool,
        res: Reply<image::RgbaImage>,
        notice: &mut String,
    ) {
        if !full {
            self.loading.remove(&path);
        }
        if full && self.editor.as_ref().is_none_or(|e| e.path != path) {
            return;
        }
        match res {
            Ok(img) => {
                let image = ColorImage::from_rgba_unmultiplied(
                    [img.width() as usize, img.height() as usize],
                    img.as_raw(),
                );
                let texture = ctx.load_texture("attachment", image, TextureOptions::LINEAR);
                if full {
                    if let Some(editor) = &mut self.editor {
                        editor.texture = Some(texture);
                    }
                } else {
                    if self.textures.len() >= 64
                        && let Some(old) = self
                            .textures
                            .iter()
                            .min_by_key(|(_, (_, age))| age)
                            .map(|(k, _)| k.clone())
                    {
                        self.textures.remove(&old);
                    }
                    self.clock += 1;
                    self.textures.insert(path, (texture, self.clock));
                }
            }
            Err(e) => {
                self.failed.insert(path);
                // A missing thumbnail says so in its own place.
                if full {
                    *notice = e;
                    self.editor = None;
                }
            }
        }
    }
    // An image in the composer or the conversation. The slot has one size, so
    // nothing moves when the picture arrives, and only pictures in view load.
    // A draft's picture carries its own remove button in the corner.
    pub fn tile(
        &mut self,
        path: &Path,
        ui: &mut Ui,
        ctx: &Context,
        tx: &Sender<Message>,
        draft: bool,
    ) -> Tap {
        let size = if draft {
            egui::vec2(78., 56.)
        } else {
            egui::vec2(104., 72.)
        };
        let (slot, resp) = ui.allocate_exact_size(size, egui::Sense::click());
        if !ui.is_rect_visible(slot) {
            return Tap::None;
        }
        let corner = egui::Rect::from_center_size(
            slot.right_top() + egui::vec2(-12., 12.),
            egui::Vec2::splat(18.),
        );
        let remove =
            draft.then(|| ui.interact(corner, resp.id.with("remove"), egui::Sense::click()));
        ui.painter().rect_filled(slot, 8., colors().surface);
        let thumb = self.thumbnail(path, ctx, tx);
        if let Ok(Some(texture)) = thumb {
            let size = texture.size_vec2();
            let room = slot.shrink(3.).size();
            let fit = size * (room.x / size.x).min(room.y / size.y).min(1.);
            egui::Image::new(texture)
                .corner_radius(5.)
                .paint_at(ui, egui::Rect::from_center_size(slot.center(), fit));
        } else {
            let text = if thumb.is_err() {
                "Unavailable"
            } else {
                let at = slot.center() - egui::vec2(0., 14.);
                dots::late(ui.painter(), resp.id, at, dots::SMALL, Sign::Load);
                "Loading…"
            };
            ui.painter().text(
                slot.center(),
                egui::Align2::CENTER_CENTER,
                text,
                egui::FontId::proportional(11.5),
                colors().faint,
            );
        }
        if resp.hovered() || resp.has_focus() {
            let edge = Stroke::new(1_f32, colors().border);
            ui.painter()
                .rect_stroke(slot, 8., edge, egui::StrokeKind::Inside);
        }
        if let Some(remove) = remove {
            let hot = remove.hovered() || remove.has_focus();
            let fill = if hot {
                colors().border
            } else {
                colors().canvas
            };
            ui.painter().circle_filled(corner.center(), 9., fill);
            Icon::Close.draw(ui.painter(), corner.center(), 11., colors().fg);
            // The next one is in this place for the second click of a double-click.
            if art::named(remove, "Remove image").clicked() && !repeated(ui) {
                return Tap::Remove;
            }
        }
        let hint = if draft {
            "Preview and annotate"
        } else {
            "Preview image"
        };
        if art::named(resp, hint).clicked() {
            Tap::Open
        } else {
            Tap::None
        }
    }
}

pub(super) fn checked_image(path: &Path, roots: &[PathBuf], media: &Path) -> Result<PathBuf> {
    ensure!(
        path.starts_with(media) || roots.iter().any(|r| path.starts_with(r)),
        "Outside the session folders"
    );
    let safe = model::normalise(path)?;
    ensure!(
        safe.starts_with(media) || roots.iter().any(|r| safe.starts_with(r)),
        "Outside the session folders"
    );
    Ok(safe)
}

pub(super) enum Tap {
    None,
    Open,
    Remove,
}

// Marks have to show on screenshots of any theme.
const INKS: [(&str, [u8; 3]); 5] = [
    ("Red", [255, 94, 83]),
    ("Amber", [255, 196, 60]),
    ("Green", [70, 200, 120]),
    ("Blue", [52, 140, 255]),
    ("White", [255, 255, 255]),
];
/// The eraser's radius in screen points.
const ERASER: f32 = 9.;

/// Keep the current tool marked while the image itself has focus.
fn tool(ui: &mut Ui, icon: Icon, name: &str, on: bool, enabled: bool) -> egui::Response {
    let text = ui.painter().layout_no_wrap(
        name.to_owned(),
        egui::FontId::proportional(13.),
        if enabled { colors().fg } else { colors().faint },
    );
    let sense = if enabled {
        egui::Sense::click()
    } else {
        egui::Sense::hover()
    };
    let (r, resp) = ui.allocate_exact_size(egui::vec2(text.size().x + 40., 30.), sense);
    let hot = enabled && (resp.hovered() || resp.has_focus());
    if enabled {
        choice_background(ui, r, &resp, on, Color32::TRANSPARENT);
    }
    let ink = if !enabled {
        colors().faint
    } else if on || hot {
        colors().fg
    } else {
        colors().muted
    };
    icon.draw(
        ui.painter(),
        r.left_center() + egui::vec2(17., 0.),
        15.,
        ink,
    );
    let at = r.left_center() + egui::vec2(30., -0.5 * text.size().y);
    ui.painter().galley(at, text, colors().fg);
    resp.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, enabled, on, name)
    });
    if enabled {
        resp.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        resp
    }
}

fn divider(ui: &mut Ui) {
    let (r, _) = ui.allocate_exact_size(egui::vec2(9., 22.), egui::Sense::hover());
    ui.painter().vline(
        r.center().x,
        r.y_range(),
        Stroke::new(1_f32, colors().border),
    );
}

/// Centre the drawing tools above the image. Keep the action row below it.
fn tools(ui: &mut Ui, editor: &mut Editor) {
    let id = ui.id().with("image tools");
    // An unmeasured bar starts at the left edge. Guessing zero puts the
    // first tool at the midpoint and forces the modal wider than the screen.
    let last = ui
        .data(|d| d.get_temp::<f32>(id))
        .unwrap_or(ui.available_width());
    ui.horizontal(|ui| {
        ui.add_space(((ui.available_width() - last) / 2.).max(0.));
        let bar = Frame::new()
            .fill(colors().bar)
            .stroke(Stroke::new(1_f32, colors().edge))
            .corner_radius(8)
            .inner_margin(egui::Margin::same(4));
        let shown = bar.show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.;
                for (name, icon, ink) in [
                    ("Marker", Icon::Pencil, Some(Ink::Marker)),
                    ("Highlight", Icon::Highlighter, Some(Ink::Highlight)),
                    ("Erase", Icon::Eraser, None),
                ] {
                    let on = editor.editing
                        && match ink {
                            Some(ink) => !editor.erase && editor.ink == ink,
                            None => editor.erase,
                        };
                    if tool(ui, icon, name, on, true).clicked() {
                        // Choosing the active tool again goes back to viewing.
                        editor.editing = !on;
                        editor.erase = ink.is_none();
                        if let Some(ink) = ink {
                            editor.ink = ink;
                        }
                    }
                }
                divider(ui);
                // Keep Undo and the tool targets stationary when switching to Erase.
                ui.add_enabled_ui(!(editor.editing && editor.erase), |ui| {
                    for (name, ink) in INKS {
                        let (dot, pick) =
                            ui.allocate_exact_size(egui::Vec2::splat(18.), egui::Sense::click());
                        let [r, g, b] = ink;
                        ui.painter()
                            .circle_filled(dot.center(), 6., Color32::from_rgb(r, g, b));
                        if ink == [255; 3] && colors().light {
                            ui.painter().circle_stroke(
                                dot.center(),
                                6.,
                                Stroke::new(1_f32, colors().faint),
                            );
                        }
                        if editor.colour == ink || pick.hovered() || pick.has_focus() {
                            let ring = if editor.colour == ink {
                                colors().fg
                            } else {
                                colors().faint
                            };
                            ui.painter().circle_stroke(
                                dot.center(),
                                8.5,
                                Stroke::new(1.5_f32, ring),
                            );
                        }
                        if art::named(pick, name).clicked() {
                            editor.colour = ink;
                        }
                    }
                    ui.add_space(4.);
                    motion::slider::Slider::new("Width", 2.0..=32., 0.)
                        .width(72.)
                        .live(ui, &mut editor.width)
                        .tip("Width");
                    divider(ui);
                });
                let undo = !editor.undo.is_empty();
                if (tool(ui, Icon::Undo, "Undo", false, undo).clicked()
                    || ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::Z)))
                    && let Some(before) = editor.undo.pop()
                {
                    editor.lines = before;
                }
            });
        });
        let width = shown.response.rect.width();
        if (width - last).abs() > 0.5 {
            ui.data_mut(|d| d.insert_temp(id, width));
            ui.ctx()
                .request_discard("Center the measured annotation tools");
        }
    });
}

impl App {
    pub(super) fn attach(&mut self, ctx: &Context, path: Option<PathBuf>) {
        if !self
            .paint
            .can_attach(self.desk.active, &self.desk.session().draft)
        {
            self.notice = "Maximum of eight images per prompt.".into();
            return;
        }
        let index = self.desk.active;
        let dir = self.store.media.clone();
        let ticket = self.paint.reserve(index, None);
        self.background(ctx, move || {
            let image = match path {
                Some(p) => media::load(&p),
                None => media::paste(),
            };
            Message::ImageSaved(
                index,
                ticket,
                image
                    .and_then(|img| media::store(&dir, img))
                    .map_err(|e| format!("{e:#}")),
            )
        });
    }
    /// Whether dropped files go to the draft in front. Like a pasted image,
    /// they stay out of a dialog, the image viewer and a queued prompt.
    pub(super) fn takes_drop(&self, ctx: &Context) -> bool {
        self.dialog == Dialog::None
            && self.paint.editor.is_none()
            && !chat::queue_focused(ctx, self.desk.session())
    }

    /// Add what was dropped on the window as the paperclip menu would.
    pub(super) fn take_drop(&mut self, ctx: &Context) {
        let files = ctx.input(|i| i.raw.dropped_files.clone());
        if files.is_empty() || !self.takes_drop(ctx) {
            return;
        }
        for path in files.into_iter().filter_map(|file| file.path) {
            let folder = path.is_dir();
            if !folder && is_image(&path) {
                self.attach(ctx, Some(path));
                continue;
            }
            let s = self.desk.session_mut();
            let added = if !folder && crate::markitdown::extension(&path).is_some() {
                s.draft.attach_document(&path, &s.folders)
            } else {
                s.draft.mention(&path, &s.folders)
            };
            match added {
                Ok(()) => chat::focus_end(ctx, self.desk.active),
                Err(e) => self.notice = e.to_string(),
            }
        }
        self.focus_prompt = true;
        self.changed(ctx);
    }
    pub(super) fn preview(&mut self, ctx: &Context, path: PathBuf, index: Option<usize>) {
        if !self.paint.failed.contains(&path) {
            self.paint.editor = Some(Editor {
                session: self.desk.active,
                texture: None,
                path: path.clone(),
                index,
                annotate_copy: false,
                editing: false,
                ink: Ink::Marker,
                erase: false,
                colour: [255, 94, 83],
                lines: vec![],
                undo: vec![],
                width: 5.,
            });
            self.background(ctx, move || {
                let image = media::load(&path).map_err(|e| e.to_string());
                Message::Texture(path, true, image)
            });
        }
    }
    pub(super) fn annotation(&mut self, ctx: &Context) {
        let id = egui::Id::new("image");
        let question = self.question().unwrap_or(id);
        let can_attach = self.paint.editor.as_ref().is_some_and(|editor| {
            self.desk.active == editor.session
                && self
                    .paint
                    .can_attach(editor.session, &self.desk.session().draft)
        });
        let Some(editor) = &mut self.paint.editor else {
            return;
        };
        // A handle of its own leaves the editor free for the tool bar to change.
        let Some(texture) = editor.texture.clone() else {
            let modal = motion::dialog::Dialog::new(id, question).show(ctx, |ui| {
                dots::line(ui, Sign::Load, "Opening image…");
            });
            if modal.should_close() {
                self.paint.editor = None;
            }
            return;
        };
        let mut close = false;
        let mut apply = false;
        // Reserve the action row even before drawing to keep image coordinates stable.
        let viewer = motion::dialog::Dialog::new(id, question)
            .dim(224)
            .frame(Frame::new());
        let modal = viewer.show(ctx, |ui| {
            let editable = editor.index.is_some() || editor.annotate_copy;
            let area =
                ctx.content_rect().size() - egui::vec2(72., if editable { 200. } else { 120. });
            let size = texture.size_vec2();
            let scale = (area.x / size.x).min(area.y / size.y).min(2.);
            // Wide enough for the whole tool bar, even under a small picture.
            let least = if editable { 720. } else { 470. };
            ui.set_width((size.x * scale).max(least).min(area.x.max(320.)));
            ui.spacing_mut().item_spacing = egui::vec2(6., 8.);
            let from_right = egui::Layout::right_to_left(egui::Align::Center);
            // Opaque, so the dimmed window never shows through the tools.
            let strip = Frame::new()
                .fill(colors().bar)
                .stroke(Stroke::new(1_f32, colors().edge))
                .corner_radius(8)
                .inner_margin(egui::Margin::symmetric(6, 3));
            strip.show(ui, |ui| {
                let bar = egui::vec2(ui.available_width(), 28.);
                ui.allocate_ui_with_layout(bar, from_right, |ui| {
                    let hint = if editor.lines.is_empty() {
                        "Close"
                    } else {
                        "Discard marks and close"
                    };
                    if Icon::Close.button(ui, 28., false, hint).clicked() {
                        close = true;
                    }
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        ui.add_space(4.);
                        let title = if editable { "Annotate" } else { "Image" };
                        ui.label(RichText::new(title).size(13.).color(colors().fg));
                        ui.label(label(format!("{} × {}", size.x, size.y)));
                    });
                });
            });
            if editable {
                tools(ui, editor);
            }
            ui.vertical_centered(|ui| {
                let response = ui.add(
                    egui::Image::new(&texture)
                        .fit_to_exact_size(size * scale)
                        .sense(egui::Sense::click_and_drag()),
                );
                // Dark screenshots would otherwise melt into the backdrop.
                let edge = Stroke::new(1_f32, colors().border);
                ui.painter()
                    .rect_stroke(response.rect, 0., edge, egui::StrokeKind::Outside);
                let rect = response.rect;
                let local = |p: egui::Pos2| {
                    let v = (rect.clamp(p) - rect.min) / scale;
                    [v.x, v.y]
                };
                let pen = ui.painter().with_clip_rect(rect);
                if editor.editing && editor.erase {
                    // The eraser reaches the same few screen points at any zoom.
                    let reach = ERASER / scale;
                    if (response.clicked() || response.dragged())
                        && let Some(p) = response.interact_pointer_pos()
                    {
                        let p = egui::Pos2::from(local(p));
                        // A quick stroke has wide gaps between its points.
                        // Measure to the segments drawn through them.
                        let hit = |line: &Mark| {
                            let points = line.points.iter().copied().map(egui::Pos2::from);
                            let next = points.clone().skip(1).chain(points.clone().next_back());
                            points.zip(next).any(|(a, b)| {
                                let ab = b - a;
                                let t = (p - a).dot(ab) / ab.length_sq().max(f32::EPSILON);
                                p.distance(a + ab * t.clamp(0., 1.)) <= line.radius + reach
                            })
                        };
                        if editor.lines.iter().any(hit) {
                            editor.undo.push(editor.lines.clone());
                            editor.lines.retain(|line| !hit(line));
                        }
                    }
                } else if editor.editing {
                    if (response.drag_started() || response.clicked())
                        && let Some(p) = ui
                            .input(|i| i.pointer.press_origin())
                            .or_else(|| response.interact_pointer_pos())
                    {
                        editor.undo.push(editor.lines.clone());
                        editor.lines.push(Mark {
                            ink: editor.ink,
                            colour: editor.colour,
                            radius: editor.width
                                * if editor.ink == Ink::Highlight {
                                    2.0
                                } else {
                                    0.5
                                },
                            points: vec![local(p)],
                        });
                    }
                    if (response.dragged() || response.drag_stopped())
                        && let Some(p) = response.interact_pointer_pos()
                        && let Some(line) = editor.lines.last_mut()
                    {
                        let pos = local(p);
                        if line.points.last() != Some(&pos) {
                            line.points.push(pos);
                        }
                    }
                }
                if editor.editing && response.hovered() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
                }
                for line in &editor.lines {
                    let [r, g, b] = line.colour;
                    let colour = Color32::from_rgba_unmultiplied(
                        r,
                        g,
                        b,
                        if line.ink == Ink::Highlight { 88 } else { 255 },
                    );
                    let points = line
                        .points
                        .iter()
                        .map(|[x, y]| rect.min + egui::vec2(*x, *y) * scale)
                        .collect::<Vec<_>>();
                    if points.len() > 1 {
                        pen.add(egui::Shape::line(
                            points,
                            Stroke::new(line.radius * 2. * scale, colour),
                        ));
                    } else if let Some(p) = points.first() {
                        pen.circle_filled(*p, line.radius * scale, colour);
                    }
                }
                // The ring shows what the eraser will reach, above the marks.
                if editor.editing
                    && editor.erase
                    && let Some(p) = response.hover_pos()
                {
                    pen.circle_stroke(p, ERASER, Stroke::new(1_f32, colors().fg));
                }
            });
            strip.show(ui, |ui| {
                let bar = egui::vec2(ui.available_width(), 30.);
                ui.allocate_ui_with_layout(bar, from_right, |ui| {
                    let text = if editable {
                        let ready =
                            !editor.lines.is_empty() && (!editor.annotate_copy || can_attach);
                        apply = ui.add_enabled(ready, primary("Apply")).clicked();
                        close |= ui.button("Discard").clicked();
                        if editor.annotate_copy {
                            "Adds a marked copy to the draft".into()
                        } else {
                            "Changes only this draft attachment".into()
                        }
                    } else {
                        if ui
                            .add_enabled(can_attach, primary("Annotate"))
                            .on_disabled_hover_text("Maximum of eight images per prompt.")
                            .tip("Annotate a copy for your draft")
                            .clicked()
                        {
                            editor.annotate_copy = true;
                            editor.editing = true;
                            ctx.request_discard("Switching from viewing to annotation");
                        }
                        file_name(&editor.path)
                    };
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        ui.add(egui::Label::new(label(text)).truncate());
                    });
                });
            });
        });
        // A stray click beside the picture must not throw away marks.
        let marked = !editor.lines.is_empty();
        if apply {
            let session = editor.session;
            let path = editor.path.clone();
            let edit = editor.index.map(|index| (index, path.clone()));
            let strokes = std::mem::take(&mut editor.lines);
            let dir = self.store.media.clone();
            let ticket = self.paint.reserve(session, edit);
            self.background(ctx, move || {
                let result = media::load(&path).and_then(|original| {
                    media::store(&dir, Annotation { original, strokes }.render())
                });
                Message::ImageSaved(session, ticket, result.map_err(|e| e.to_string()))
            });
            close = true;
        }
        if close || (modal.should_close() && !marked) {
            self.paint.editor = None;
        }
    }
}
