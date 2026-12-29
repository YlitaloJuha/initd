//! Offscreen rendering and the files saved by this run.
use super::*;
use std::{collections::BTreeSet, sync::Mutex};

mod scenes;
mod standard;
mod variants;

pub(super) fn run() -> Result<()> {
    let names = std::env::var("INITD_SHOTS").ok();
    let files = Files::new(Path::new("build"), names.as_deref());
    std::fs::create_dir_all(files.folder)?;
    scenes::write(&files)?;
    files.check()
}

pub(super) struct Files<'a> {
    folder: &'a Path,
    names: Option<&'a str>,
    saved: Mutex<BTreeSet<String>>,
}

impl<'a> Files<'a> {
    fn new(folder: &'a Path, names: Option<&'a str>) -> Self {
        Self {
            folder,
            names,
            saved: Mutex::default(),
        }
    }

    pub(super) fn selected(&self, name: &str) -> bool {
        self.names
            .is_none_or(|list| list.split(',').any(|s| s == name))
    }

    pub(super) fn save(&self, name: &str, picture: &image::RgbImage) -> Result<()> {
        picture.save(self.folder.join(format!("{name}.png")))?;
        self.saved.lock().unwrap().insert(name.into());
        Ok(())
    }

    // Stale PNGs in build/ and the narrow image needed by the attachment
    // example cannot stand in for a missing selection.
    fn check(&self) -> Result<()> {
        let saved = self.saved.lock().unwrap();
        if let Some(list) = self.names {
            let missing: Vec<_> = list
                .split(',')
                .filter(|name| !saved.contains(*name))
                .collect();
            ensure!(
                missing.is_empty(),
                "Requested previews were not written: {missing:?}"
            );
        }
        ensure!(!saved.is_empty(), "No previews were written");
        Ok(())
    }
}

#[test]
fn only_images_written_by_this_run_satisfy_the_request() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let image = image::RgbImage::new(2, 3);
    image.save(dir.path().join("second.png"))?;
    let files = Files::new(dir.path(), Some("first,second"));
    assert!(files.selected("second"));
    assert!(!files.selected("sec"));
    files.save("narrow", &image)?;
    files.save("first", &image)?;
    assert!(files.check().unwrap_err().to_string().contains("second"));
    files.save("second", &image)?;
    files.check()?;
    assert_eq!(
        image::image_dimensions(dir.path().join("first.png"))?,
        (2, 3)
    );
    let all = Files::new(dir.path(), None);
    assert!(all.check().is_err());
    all.save("demo", &image)?;
    all.check()
}

fn renderer<'a>(
    ctx: Context,
    files: &'a Files<'_>,
) -> impl FnMut(&mut App, &str, [u32; 2]) -> Result<()> + 'a {
    let mut textures = HashMap::new();
    let mut time = 0.;
    let mut seen = std::collections::HashSet::new();
    move |app: &mut App, name: &str, size: [u32; 2]| -> Result<()> {
        ensure!(
            seen.insert(name.to_owned()),
            "Duplicate preview name {name}"
        );
        // These do not build on each other.
        if name.starts_with("slider-") && !files.selected(name) {
            return Ok(());
        }
        let scale = if name.starts_with("plugins")
            || name.starts_with("loose-")
            || name.starts_with("slider")
            || name.starts_with("tooltip")
            || name.starts_with("emoji")
            || name.starts_with("scripts")
            || name.starts_with("dialog-")
            || name.starts_with("agent-")
            || matches!(
                name,
                "demo" | "stacks-retina" | "collaboration" | "group-dark" | "group-light"
            ) {
            2.
        } else {
            1.
        };
        let expected = match name {
            "automation-picker" => Some("Done"),
            "commands" => Some("Commands"),
            "freehand-tooltip" => Some(chat::FREEHAND_HINT),
            "commit-tree" => Some("Merge cart totals"),
            "commit-details" => Some("diff --git a/src/cart.ts b/src/cart.ts"),
            "review-count" => Some("+2 −0"),
            "review" | "review-light" | "review-small" => Some("+++ b/src/cart.ts"),
            "review-long" => Some("+++ b/src/shipping/rates/international-express.ts"),
            "info-closed" => None,
            _ if name.starts_with("info-") => Some("+6"),
            _ if name.starts_with("text-files") => Some("cart.rsshop/src"),
            _ => None,
        };
        let deadline = Instant::now() + Duration::from_secs(120);
        let mut marker = None;
        let activity = name.starts_with("code-activity");
        let mut picture = None;
        for pass in 0.. {
            time += if name.starts_with("tooltip-") {
                tooltips::step(name, pass)
            } else {
                dialogs::step(app, &ctx, name, pass)
            };
            let modifiers = if ["shortcuts", "jump-links", "jump-keys"]
                .iter()
                .any(|n| name.starts_with(n))
            {
                command()
            } else {
                egui::Modifiers::NONE
            };
            let events = if name == "polish-hover" {
                hover(egui::pos2(300., 465.))
            } else if pass == 0 && name.starts_with("tabs-hover") {
                let x = if name.ends_with("dark") { 60. } else { 560. };
                hover(egui::pos2(x, 18.))
            } else if pass == 1 && name.starts_with("lines") {
                vec![key_with(Key::ArrowDown, true, egui::Modifiers::SHIFT); 3]
            } else if pass == 1 && name.starts_with("recall") {
                vec![key(Key::ArrowUp)]
            } else if name.starts_with("find") && matches!(pass, 1 | 2) {
                [typed("shipping"), vec![key(Key::Enter)]][pass - 1].clone()
            } else if name.starts_with("text-") && pass == 1 {
                typed("ship")
            } else if name == "text-chat-light" && pass == 2 {
                vec![key(Key::Enter)]
            } else if name.starts_with("search") && pass == 1 {
                typed(["ship", "@ship"][usize::from(name.contains("mention"))])
            } else if name.starts_with("reorder-") {
                reorder::held(&ctx, pass)
            } else if let Some(at) = marker {
                let mut events = hover(at);
                if name.starts_with("lines") && matches!(pass, 3 | 4) {
                    events.push(pointer(at, egui::PointerButton::Secondary, pass == 3));
                }
                if (activity || matches!(name, "automation-picker" | "find-write"))
                    && matches!(pass, 3 | 4)
                {
                    events.push(primary(at, pass == 3));
                }
                events
            } else {
                vec![]
            };
            let out = if name.starts_with("drop") {
                compose::files(app, &ctx, size, &["shot.png".into()], false)
            } else {
                let events = events.into_iter().chain(picture.take()).collect();
                frame_at_scale(app, &ctx, size, time, events, scale, modifiers)
            };
            if name.starts_with("lines") && pass == 2 {
                marker = Some(compose::line_at(&out, "export function"));
            }
            if activity && pass == 2 {
                marker = Some(label_pos(&out, "Index activity"));
            }
            #[cfg(any(windows, target_os = "macos"))]
            if name.starts_with("jump-links") && pass == 2 {
                marker = Some(jump::links::at(&out, "://"));
            }
            if name == "find-write" && pass == 2 {
                marker = Some(label_pos(&out, "Write"));
            }
            if name.starts_with("tooltip-") {
                marker = tooltips::next(name, pass, &out);
            }
            if name == "automation-picker" && pass == 2 {
                marker = Some(label_pos(&out, "09:00 · Weekdays"));
            }
            if name == "freehand-tooltip" {
                marker = (pass == 2).then(|| label_pos(&out, "FreeHand on"));
            }
            #[cfg(any(windows, target_os = "macos"))]
            if name.starts_with("tabs-setting") && pass == 2 {
                marker = Some(label_pos(&out, "Stay awake while agents work"));
            }
            if name.starts_with("chapters") && marker.is_none() {
                marker = chat_transcript::chapter_marks(&out).get(3).copied();
            }
            let missing = expected.filter(|text| !shows(&out, text));
            for (id, delta) in out.textures_delta.set {
                let ImageData::Color(img) = delta.image;
                if let Some([x, y]) = delta.pos {
                    let dst: &mut ColorImage = textures.get_mut(&id).unwrap();
                    for j in 0..img.height() {
                        for k in 0..img.width() {
                            dst[(x + k, y + j)] = img[(k, j)];
                        }
                    }
                } else {
                    textures.insert(id, (*img).clone());
                }
            }
            // The app asks its renderer for a picture of the window.
            let asked = out.viewport_output.values().flat_map(|v| &v.commands);
            let asked = asked.filter_map(|command| match command {
                egui::ViewportCommand::Screenshot(which) => Some(which.clone()),
                _ => None,
            });
            for user_data in asked {
                let shapes = ctx.tessellate(out.shapes.clone(), out.pixels_per_point);
                let window = paint(size, &textures, shapes, out.pixels_per_point);
                let wide = [window.width() as usize, window.height() as usize];
                picture = Some(egui::Event::Screenshot {
                    viewport_id: egui::ViewportId::ROOT,
                    user_data,
                    image: ColorImage::from_rgb(wide, &window).into(),
                });
            }
            if name.starts_with("stacks") && pass < 12 {
                thread::sleep(Duration::from_millis(12));
                continue;
            }
            if pass < 3.max(dialogs::last(name))
                || (name.starts_with("reorder-") && pass < 6)
                || (name.starts_with("tooltip-") && pass < tooltips::LAST)
                || ((activity
                    || name == "automation-picker"
                    || ["find", "lines", "jump-links", "recall"]
                        .iter()
                        .any(|n| name.starts_with(n)))
                    && pass < 8)
                || ((name == "freehand-tooltip"
                    || name.starts_with("tabs-hover")
                    || name.starts_with("plugins")
                    || name.starts_with("settings")
                    || name.starts_with("tabs-setting"))
                    && pass < 12)
            {
                continue;
            }
            if let Some(text) = missing {
                ensure!(
                    Instant::now() < deadline,
                    "Preview timed out waiting for {text}"
                );
                thread::sleep(Duration::from_millis(20));
                continue;
            }
            if name == "narrow" || files.selected(name) {
                let shapes = ctx.tessellate(out.shapes, out.pixels_per_point);
                let picture = paint(size, &textures, shapes, out.pixels_per_point);
                files.save(name, &picture)?;
            }
            break;
        }
        Ok(())
    }
}

pub(super) fn paint(
    size: [u32; 2],
    tex: &HashMap<TextureId, ColorImage>,
    shapes: Vec<egui::ClippedPrimitive>,
    scale: f32,
) -> image::RgbImage {
    let size = size.map(|x| (x as f32 * scale).round() as u32);
    let mut out = image::RgbImage::new(size[0], size[1]);
    for shape in shapes {
        let Primitive::Mesh(mesh) = shape.primitive else {
            continue;
        };
        let atlas = &tex[&mesh.texture_id];
        for tri in mesh.indices.as_chunks::<3>().0 {
            let v = [0, 1, 2].map(|i| mesh.vertices[tri[i] as usize]);
            let [a, b, c] = v.map(|p| p.pos * scale);
            let clip =
                egui::Rect::from_min_max(shape.clip_rect.min * scale, shape.clip_rect.max * scale);
            let area = egui::Rect::from_points(&[a, b, c]).intersect(clip);
            let cross = |a: egui::Vec2, b: egui::Vec2| a.x * b.y - a.y * b.x;
            let total = cross(b - a, c - a);
            if total.abs() < 0.0001 {
                continue;
            }
            for y in area.min.y as u32..(area.max.y.ceil() as u32).min(size[1]) {
                for x in area.min.x as u32..(area.max.x.ceil() as u32).min(size[0]) {
                    // Beside the center, so that two triangles rarely share a pixel.
                    let p = egui::pos2(x as f32 + 0.501, y as f32 + 0.5);
                    let u = cross(b - p, c - p) / total;
                    let w = cross(c - p, a - p) / total;
                    let t = 1. - u - w;
                    if u < -0.00001 || w < -0.00001 || t < -0.00001 {
                        continue;
                    }
                    let interp = |values: [f32; 3]| u * values[0] + w * values[1] + t * values[2];
                    let tx = interp(v.map(|p| p.uv.x)) * atlas.width() as f32;
                    let ty = interp(v.map(|p| p.uv.y)) * atlas.height() as f32;
                    let pix = atlas[(
                        (tx as usize).min(atlas.width() - 1),
                        (ty as usize).min(atlas.height() - 1),
                    )];
                    let ch = |i: usize| interp(v.map(|p| p.color[i] as f32)) * pix[i] as f32 / 255.;
                    let dst = out.get_pixel_mut(x, y);
                    for i in 0..3 {
                        dst[i] = (ch(i) + dst[i] as f32 * (1. - ch(3) / 255.)) as u8;
                    }
                }
            }
        }
    }
    out
}
