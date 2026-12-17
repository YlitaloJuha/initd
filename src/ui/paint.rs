use super::*;
use egui::{ColorImage, TextureHandle, TextureOptions};
use media::{Annotation, Ink, Stroke as Mark};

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
    path: PathBuf,
    index: Option<usize>,
    pub(super) editing: bool,
    ink: Ink,
    colour: [u8; 3],
    lines: Vec<Mark>,
    width: f32,
}
#[derive(Default)]
pub(super) struct Images {
    mascot: Option<TextureHandle>,
    pub busy: usize,
    pub editor: Option<Editor>,
    pub text_paste: bool,
    textures: HashMap<PathBuf, TextureHandle>,
    loading: HashSet<PathBuf>,
    failed: HashSet<PathBuf>,
}
impl Images {
    pub fn mascot(&mut self, ui: &mut Ui) {
        let texture = self.mascot.get_or_insert_with(|| {
            let png = image::load_from_memory(include_bytes!("../../assets/flick.png"))
                .expect("embedded Flick artwork")
                .into_rgba8();
            let pixels = ColorImage::from_rgba_unmultiplied(
                [png.width() as usize, png.height() as usize],
                png.as_raw(),
            );
            ui.ctx()
                .load_texture("Flick", pixels, TextureOptions::LINEAR)
        });
        ui.add(
            egui::Image::new(&*texture)
                .fit_to_exact_size(egui::Vec2::splat(88.))
                .alt_text("Flick, the initd fox"),
        );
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
        let ctx = ctx.clone();
        let tx = tx.clone();
        thread::spawn(move || {
            let result = media::load(&p)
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
                    if self.textures.len() >= 64 {
                        self.textures.clear();
                    }
                    self.textures.insert(path, texture);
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
        self.fetch(path, ctx, tx);
        ui.painter().rect_filled(slot, 8., SURFACE);
        if let Some(texture) = self.textures.get(path) {
            let size = texture.size_vec2();
            let room = slot.shrink(3.).size();
            let fit = size * (room.x / size.x).min(room.y / size.y).min(1.);
            egui::Image::new(texture)
                .corner_radius(5.)
                .paint_at(ui, egui::Rect::from_center_size(slot.center(), fit));
        } else {
            ui.painter().text(
                slot.center(),
                egui::Align2::CENTER_CENTER,
                if self.failed.contains(path) {
                    "Unavailable"
                } else {
                    "Loading…"
                },
                egui::FontId::proportional(11.5),
                FAINT,
            );
        }
        if resp.hovered() || resp.has_focus() {
            let edge = Stroke::new(1_f32, BORDER);
            ui.painter()
                .rect_stroke(slot, 8., edge, egui::StrokeKind::Inside);
        }
        if let Some(remove) = remove {
            let hot = remove.hovered() || remove.has_focus();
            let fill = if hot { BORDER } else { CANVAS };
            ui.painter().circle_filled(corner.center(), 9., fill);
            Icon::Close.draw(ui.painter(), corner.center(), 11., FG);
            if art::named(remove, "Remove image").clicked() {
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
impl App {
    pub(super) fn attach(&mut self, ctx: &Context, path: Option<PathBuf>) {
        if self.desk.session().draft.images.len() + self.paint.busy >= 8 {
            self.notice = "Maximum of eight images per prompt.".into();
            return;
        }
        let index = self.desk.active;
        let dir = self.store.media.clone();
        self.paint.busy += 1;
        self.background(ctx, move || {
            let image = match path {
                Some(p) => media::load(&p),
                None => media::paste(),
            };
            Message::Attached(
                index,
                image
                    .and_then(|img| media::store(&dir, img))
                    .map_err(|e| format!("{e:#}")),
            )
        });
    }
    pub(super) fn preview(&mut self, ctx: &Context, path: PathBuf, index: Option<usize>) {
        if !self.paint.failed.contains(&path) {
            self.paint.editor = Some(Editor {
                session: self.desk.active,
                texture: None,
                path: path.clone(),
                index,
                editing: false,
                ink: Ink::Marker,
                colour: [255, 94, 83],
                lines: vec![],
                width: 5.,
            });
            self.background(ctx, move || {
                let image = media::load(&path).map_err(|e| e.to_string());
                Message::Texture(path, true, image)
            });
        }
    }
    pub(super) fn annotation(&mut self, ctx: &Context) {
        let Some(editor) = &mut self.paint.editor else {
            return;
        };
        let Some(texture) = &editor.texture else {
            let modal = egui::Modal::new("image".into()).show(ctx, |ui| {
                ui.horizontal(|ui| {
                    Flick::busy(ui);
                    ui.label("Opening image…");
                });
            });
            if modal.should_close() {
                self.paint.editor = None;
            }
            return;
        };
        let mut close = false;
        let mut apply = false;
        // The picture floats on the dimmed window with its tools in one bar
        // above it, as image viewers in chat apps do.
        let viewer = egui::Modal::new("image".into())
            .backdrop_color(Color32::from_black_alpha(224))
            .frame(Frame::new());
        let modal = viewer.show(ctx, |ui| {
            let area = ctx.content_rect().size() - egui::vec2(72., 150.);
            let size = texture.size_vec2();
            let scale = (area.x / size.x).min(area.y / size.y).min(2.);
            ui.set_width((size.x * scale).max(470.).min(area.x.max(320.)));
            ui.spacing_mut().item_spacing = egui::vec2(6., 8.);
            let from_right = egui::Layout::right_to_left(egui::Align::Center);
            // Opaque, so the dimmed window never shows through the tools.
            let strip = Frame::new()
                .fill(BAR)
                .stroke(Stroke::new(1_f32, EDGE))
                .corner_radius(8)
                .inner_margin(egui::Margin::symmetric(6, 3));
            strip.show(ui, |ui| {
                let bar = egui::vec2(ui.available_width(), 28.);
                ui.allocate_ui_with_layout(bar, from_right, |ui| {
                    let hint = if editor.editing {
                        "Discard marks and close"
                    } else {
                        "Close"
                    };
                    if Icon::Close.button(ui, 28., false, hint).clicked() {
                        close = true;
                    }
                    let tools =
                        egui::Layout::left_to_right(egui::Align::Center).with_main_wrap(true);
                    ui.with_layout(tools, |ui| {
                        if !editor.editing {
                            if editor.index.is_some() && ui.button("Annotate").clicked() {
                                editor.editing = true;
                            }
                            return;
                        }
                        ui.selectable_value(&mut editor.ink, Ink::Marker, "Marker");
                        ui.selectable_value(&mut editor.ink, Ink::Highlight, "Highlight");
                        ui.add_space(4.);
                        for (name, ink) in INKS {
                            let (dot, pick) = ui
                                .allocate_exact_size(egui::Vec2::splat(20.), egui::Sense::click());
                            let [r, g, b] = ink;
                            ui.painter().circle_filled(
                                dot.center(),
                                6.5,
                                Color32::from_rgb(r, g, b),
                            );
                            if editor.colour == ink || pick.hovered() || pick.has_focus() {
                                let ring = if editor.colour == ink { FG } else { FAINT };
                                ui.painter().circle_stroke(
                                    dot.center(),
                                    9.,
                                    Stroke::new(1.5_f32, ring),
                                );
                            }
                            if art::named(pick, name).clicked() {
                                editor.colour = ink;
                            }
                        }
                        ui.add_space(12.);
                        ui.spacing_mut().slider_width = 76.;
                        ui.add(egui::Slider::new(&mut editor.width, 2.0..=32.).show_value(false))
                            .on_hover_text("Width");
                        if ui
                            .add_enabled(!editor.lines.is_empty(), Button::new("Undo"))
                            .clicked()
                            || ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::Z))
                        {
                            editor.lines.pop();
                        }
                    });
                });
            });
            let bar = egui::vec2(ui.available_width(), 28.);
            ui.vertical_centered(|ui| {
                let response = ui.add(
                    egui::Image::new(texture)
                        .fit_to_exact_size(size * scale)
                        .sense(egui::Sense::click_and_drag()),
                );
                // Dark screenshots would otherwise melt into the backdrop.
                let edge = Stroke::new(1_f32, BORDER);
                ui.painter()
                    .rect_stroke(response.rect, 0., edge, egui::StrokeKind::Outside);
                if !editor.editing {
                    return;
                }
                let rect = response.rect;
                let local = |p: egui::Pos2| {
                    let v = (rect.clamp(p) - rect.min) / scale;
                    [v.x, v.y]
                };
                if (response.drag_started() || response.clicked())
                    && let Some(p) = ui
                        .input(|i| i.pointer.press_origin())
                        .or_else(|| response.interact_pointer_pos())
                {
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
                let pen = ui.painter().with_clip_rect(rect);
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
            });
            if editor.editing {
                ui.allocate_ui_with_layout(bar, from_right, |ui| {
                    if ui.add(primary("Apply")).clicked() {
                        apply = true;
                    }
                    if ui.button("Discard").clicked() {
                        close = true;
                    }
                });
            }
        });
        // A stray click beside the picture must not throw away marks.
        let marked = editor.editing && !editor.lines.is_empty();
        if apply {
            let session = editor.session;
            let index = editor.index.unwrap();
            let path = editor.path.clone();
            let strokes = std::mem::take(&mut editor.lines);
            let dir = self.store.media.clone();
            self.paint.busy += 1;
            self.background(ctx, move || {
                let result = media::load(&path).and_then(|original| {
                    media::store(&dir, Annotation { original, strokes }.render())
                });
                Message::Edited(session, index, path, result.map_err(|e| e.to_string()))
            });
            close = true;
        }
        if close || (modal.should_close() && !marked) {
            self.paint.editor = None;
        }
    }
}
