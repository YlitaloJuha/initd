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
    pub busy: usize,
    pub editor: Option<Editor>,
    pub text_paste: bool,
    textures: HashMap<PathBuf, TextureHandle>,
    loading: HashSet<PathBuf>,
    failed: HashSet<PathBuf>,
}
impl Images {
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
                    if self.textures.len() >= 24 {
                        self.textures.clear();
                    }
                    self.textures.insert(path, texture);
                }
            }
            Err(e) => {
                self.failed.insert(path);
                *notice = e;
                if full {
                    self.editor = None;
                }
            }
        }
    }
    pub fn thumbnail(
        &mut self,
        path: &Path,
        ui: &mut Ui,
        ctx: &Context,
        tx: &Sender<Message>,
    ) -> bool {
        self.fetch(path, ctx, tx);
        if let Some(texture) = self.textures.get(path) {
            let image = egui::Image::new(texture)
                .max_size(egui::vec2(80., 54.))
                .corner_radius(4.)
                .alt_text("Preview and annotate image");
            ui.add(Button::image(image))
                .on_hover_text("Preview and annotate")
                .clicked()
        } else {
            ui.label(label(if self.failed.contains(path) {
                "Unavailable"
            } else {
                "Loading…"
            }));
            false
        }
    }
}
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
                    ui.spinner();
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
        let modal = egui::Modal::new("image".into()).show(ctx, |ui| {
            let area = ctx.content_rect().size() - egui::vec2(100., 220.);
            let size = texture.size_vec2();
            let scale = (area.x / size.x).min(area.y / size.y).min(2.);
            ui.set_width((size.x * scale).max(430.));
            ui.horizontal(|ui| {
                ui.label(title(if editor.editing {
                    "Annotate image"
                } else {
                    "Preview"
                }));
                if !editor.editing && editor.index.is_some() && ui.button("Edit").clicked() {
                    editor.editing = true;
                }
            });
            if editor.editing {
                ui.horizontal_wrapped(|ui| {
                    ui.selectable_value(&mut editor.ink, Ink::Marker, "Marker");
                    ui.selectable_value(&mut editor.ink, Ink::Highlight, "Highlight");
                    ui.color_edit_button_srgb(&mut editor.colour);
                    ui.add(egui::Slider::new(&mut editor.width, 2.0..=32.).text("Width"));
                    if ui
                        .add_enabled(!editor.lines.is_empty(), Button::new("Undo"))
                        .clicked()
                        || ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::Z))
                    {
                        editor.lines.pop();
                    }
                });
            }
            ui.vertical_centered(|ui| {
                let response = ui.add(
                    egui::Image::new(texture)
                        .fit_to_exact_size(size * scale)
                        .sense(egui::Sense::click_and_drag()),
                );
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
            ui.horizontal(|ui| {
                if ui
                    .button(if editor.editing { "Discard" } else { "Close" })
                    .clicked()
                {
                    close = true;
                }
                if editor.editing && ui.add(primary("Apply")).clicked() {
                    apply = true;
                }
            });
        });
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
        if close || modal.should_close() {
            self.paint.editor = None;
        }
    }
}
