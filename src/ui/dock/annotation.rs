//! Freeze the captured viewport so dragging an annotation never clicks the
//! page behind it. Coordinates are normalized to survive resizing and DPI.
use super::*;
use egui::{Pos2, StrokeKind, pos2};

pub(super) struct Annotation {
    image: image::RgbaImage,
    texture: egui::TextureHandle,
    selection: Option<Rect>,
    gesture: Gesture,
    selector: String,
    note: String,
    focus: bool,
}
#[derive(Clone, Copy)]
enum Gesture {
    Idle,
    Picking,
    Dragging(Pos2),
}

pub(super) enum Edit {
    Continue,
    Cancel,
    Add,
    Pick(Pos2),
}
impl Annotation {
    pub(super) fn from_png(ctx: &Context, png: &[u8]) -> Result<Self> {
        let image = image::load_from_memory_with_format(png, image::ImageFormat::Png)?.into_rgba8();
        let size = [image.width() as usize, image.height() as usize];
        let texture = ctx.load_texture(
            "Page annotation",
            egui::ColorImage::from_rgba_unmultiplied(size, &image),
            egui::TextureOptions::LINEAR,
        );
        Ok(Self {
            image,
            texture,
            selection: None,
            gesture: Gesture::Idle,
            selector: String::new(),
            note: String::new(),
            focus: false,
        })
    }
    pub(super) fn picked(&mut self, data: &serde_json::Value) {
        // The browser matches replies to clicks. A drag makes no browser
        // request, but supersedes the last click just the same.
        if !matches!(self.gesture, Gesture::Picking) {
            return;
        }
        self.gesture = Gesture::Idle;
        if let Ok([l, t, r, b]) = serde_json::from_value::<[f32; 4]>(data["bounds"].clone()) {
            let rect = Rect::from_min_max(pos2(l, t), pos2(r, b)).intersect(unit());
            if rect.is_positive() && rect.is_finite() {
                self.selection = Some(rect);
                self.selector = data["selector"]
                    .as_str()
                    .unwrap_or("")
                    .chars()
                    .filter(|c| !c.is_control())
                    .take(512)
                    .collect();
                self.focus = true;
            }
        }
    }
    pub(super) fn show(&mut self, ui: &mut Ui, id: u64) -> Edit {
        let mut next = Edit::Continue;
        let caption = if self.selector.is_empty() {
            "Click an element or drag around an area"
        } else {
            self.selector.as_str()
        };
        ui.add(egui::Label::new(label(caption)).truncate())
            .on_hover_text(caption);
        let bounds = ui.available_rect_before_wrap().shrink(4.);
        let mut area = bounds;
        area.min.y += 41.;
        if area.width() < 8. || area.height() < 8. {
            return self.comment(ui, id);
        }
        let size = self.texture.size_vec2();
        let r = Rect::from_center_size(
            area.center(),
            size * (area.width() / size.x).min(area.height() / size.y),
        );
        let resp = ui
            .interact(r, ui.id().with("mark"), Sense::click_and_drag())
            .on_hover_cursor(egui::CursorIcon::Crosshair);
        let to_img = egui::emath::RectTransform::from_to(r, unit());
        let painter = ui.painter();
        painter.image(self.texture.id(), r, unit(), Color32::WHITE);
        if resp.clicked()
            && let Some(p) = resp.interact_pointer_pos()
        {
            let at = unit().clamp(to_img * p);
            self.selection = Some(Rect::from_center_size(at, vec2(0.06, 0.06)).intersect(unit()));
            self.gesture = Gesture::Picking;
            self.selector.clear();
            next = Edit::Pick(at);
        }
        if resp.drag_started() {
            self.gesture = ui
                .input(|i| i.pointer.press_origin())
                .map_or(Gesture::Idle, |p| {
                    Gesture::Dragging(unit().clamp(to_img * p))
                });
            self.selector.clear();
        }
        if (resp.dragged() || resp.drag_stopped())
            && let (Gesture::Dragging(a), Some(b)) = (self.gesture, resp.interact_pointer_pos())
        {
            let rect = Rect::from_two_pos(a, unit().clamp(to_img * b));
            if rect.is_positive() {
                self.selection = Some(rect);
            }
        }
        if resp.drag_stopped() {
            self.focus = true;
            self.gesture = Gesture::Idle;
        }
        if let Some(selected) = self.selection {
            let rect = to_img.inverse().transform_rect(selected);
            // The captured page may be any colour. Pair the white mark with
            // a dark keyline so it remains visible regardless of app theme.
            painter.rect_filled(rect, 2., Color32::from_white_alpha(25));
            painter.rect_stroke(
                rect,
                2.,
                Stroke::new(3_f32, Color32::from_gray(28)),
                StrokeKind::Inside,
            );
            painter.rect_stroke(
                rect,
                2.,
                Stroke::new(1.5_f32, Color32::WHITE),
                StrokeKind::Inside,
            );
        }
        // Keep the captured page fixed while dragging. Fall back to the
        // reserved strip when there isn't space above the selection.
        let mut bar = bounds;
        bar.max.y = bar.min.y + 37.;
        if !matches!(self.gesture, Gesture::Dragging(_))
            && let Some(selected) = self.selection
        {
            let top = to_img.inverse().transform_rect(selected).top();
            bar = bar.translate(vec2(0., (top - bar.bottom() - 5.).max(0.)));
        }
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(bar));
        let action = Frame::new()
            .fill(colors().bar)
            .corner_radius(8)
            .stroke(Stroke::new(1_f32, colors().border))
            .inner_margin(5)
            .show(&mut child, |ui| self.comment(ui, id))
            .inner;
        if matches!(action, Edit::Continue) {
            next
        } else {
            action
        }
    }

    fn comment(&mut self, ui: &mut Ui, id: u64) -> Edit {
        let mut next = Edit::Continue;
        ui.horizontal(|ui| {
            ui.add_space(3.);
            let selected = self.selection.is_some();
            if ui.button("Cancel").clicked() {
                next = Edit::Cancel;
            }
            let edit = ui.add_sized(
                [(ui.available_width() - 100.).max(60.), 25.],
                TextEdit::singleline(&mut self.note)
                    .id(edit_id(id).with("comment"))
                    .hint_text("Add a comment…"),
            );
            if self.focus {
                edit.request_focus();
                self.focus = false;
            }
            if ui.add_enabled(selected, primary("Add to chat")).clicked()
                || (selected && edit.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)))
            {
                next = Edit::Add;
            }
        });
        next
    }
    pub(super) fn attach(&self, app: &mut App, ctx: &Context, source: &str) -> Result<()> {
        ensure!(
            app.paint
                .can_attach(app.desk.active, &app.desk.session().draft),
            "Maximum of eight images per prompt."
        );
        let rect = self.selection.context("Choose an area on the page")?;
        let mut image = self.image.clone();
        let (w, h) = image.dimensions();
        let pixels = egui::emath::RectTransform::from_to(
            unit(),
            Rect::from_min_size(Pos2::ZERO, vec2(w as f32, h as f32)),
        )
        .transform_rect(rect);
        let l = (pixels.left() as u32).min(w - 1);
        let r = (pixels.right().ceil() as u32).min(w - 1);
        let t = (pixels.top() as u32).min(h - 1);
        let b = (pixels.bottom().ceil() as u32).min(h - 1);
        let stroke = (w.max(h) / 420).clamp(2, 8);
        for y in t..=b {
            for x in l..=r {
                let edge = (x - l).min(r - x).min(y - t).min(b - y);
                if edge < stroke {
                    let gray = if edge < stroke.div_ceil(2) { 255 } else { 28 };
                    image.put_pixel(x, y, image::Rgba([gray, gray, gray, 255]));
                }
            }
        }
        let largest = w.max(h);
        if largest > 2048 {
            image = image::DynamicImage::ImageRgba8(image)
                .resize(2048, 2048, image::imageops::FilterType::Triangle)
                .into_rgba8();
        }
        let path = media::store(&app.store.media, image)?;
        let mut text = format!(
            "Browser annotation on {} ({} × {} px, area {},{}–{},{})",
            browser::page_name(source),
            w,
            h,
            l,
            t,
            r,
            b
        );
        if !self.selector.is_empty() {
            text.push_str(&format!("\nElement {}", self.selector));
        }
        if !self.note.trim().is_empty() {
            text.push('\n');
            text.push_str(self.note.trim());
        }
        let ticket = app.paint.reserve(app.desk.active, None);
        if let Some(error) = app.paint.finish_write(
            app.desk.active,
            ticket,
            Ok(path),
            &mut app.desk.session_mut().draft,
        ) {
            bail!("{error}");
        }
        app.add_to_draft(ctx, &text);
        Ok(())
    }
}
fn unit() -> Rect {
    Rect::from_min_max(Pos2::ZERO, pos2(1., 1.))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pointer(mark: &mut Annotation, ctx: &Context, pos: Pos2, pressed: Option<bool>) -> Edit {
        let mut events = vec![egui::Event::PointerMoved(pos)];
        if let Some(pressed) = pressed {
            events.push(egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            });
        }
        let input = egui::RawInput {
            events,
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(600., 500.))),
            ..Default::default()
        };
        let mut edit = Edit::Continue;
        let _ = ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| edit = mark.show(ui, 1));
        });
        edit
    }

    fn clicked() -> Result<(Context, Annotation)> {
        let ctx = Context::default();
        configure(&ctx);
        let mut png = std::io::Cursor::new(Vec::new());
        image::RgbaImage::new(100, 50).write_to(&mut png, image::ImageFormat::Png)?;
        let mut mark = Annotation::from_png(&ctx, &png.into_inner())?;
        let at = pos2(300., 280.);
        pointer(&mut mark, &ctx, at, None);
        pointer(&mut mark, &ctx, at, Some(true));
        assert!(matches!(
            pointer(&mut mark, &ctx, at, Some(false)),
            Edit::Pick(_)
        ));
        Ok((ctx, mark))
    }

    #[test]
    fn a_late_element_lookup_cannot_replace_the_area_just_drawn() -> Result<()> {
        let (ctx, mut mark) = clicked()?;
        let click = mark.selection.unwrap();
        let (from, to) = (pos2(100., 190.), pos2(215., 250.));
        pointer(&mut mark, &ctx, from, Some(true));
        pointer(&mut mark, &ctx, to, None);
        pointer(&mut mark, &ctx, to, Some(false));
        let drawn = mark.selection.unwrap();
        assert!(drawn.is_positive() && drawn.right() < click.left());
        mark.picked(&serde_json::json!({"selector":"#checkout","bounds":[0.25,0.2,0.75,0.8]}));
        assert_eq!(mark.selection, Some(drawn));
        assert!(mark.selector.is_empty());
        Ok(())
    }

    #[test]
    fn selected_element_is_attached_to_the_editable_draft() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let (store, desk) = Store::open(temp.path().join("store"))?;
        let mut app = App::new(store, desk);
        app.desk.session_mut().draft.text = "Keep my draft".into();
        let (ctx, mut mark) = clicked()?;
        mark.picked(&serde_json::json!({"selector":"#checkout","bounds":[0.25,0.2,0.75,0.8]}));
        mark.note = "Move this button".into();
        mark.attach(&mut app, &ctx, "https://demo.test/cart?token=private#extra")?;
        let draft = &app.desk.session().draft;
        assert!(draft.text.starts_with("Keep my draft"));
        assert!(draft.text.contains("#checkout"));
        assert!(draft.text.contains("Move this button"));
        assert!(!draft.text.contains("private") && !draft.text.contains("extra"));
        let image = media::load(&draft.images[0])?;
        assert_eq!(image.get_pixel(25, 10).0, [255, 255, 255, 255]);
        assert_eq!(image.get_pixel(26, 11).0, [28, 28, 28, 255]);
        assert!(app.desk.session().queue.is_empty());
        Ok(())
    }
}
