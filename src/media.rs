use crate::workspace::replace;
use anyhow::{Context, Result, bail, ensure};
use image::{
    DynamicImage, ImageDecoder, ImageFormat, ImageReader, RgbaImage, imageops::FilterType,
    metadata::Orientation,
};
use sha2::{Digest, Sha256};
use std::{
    io::{Cursor, Write},
    path::{Path, PathBuf},
};

const MAX_EDGE: u32 = 2048;
const BYTES: usize = 5 * 1024 * 1024;
const MAX_DECODED: u64 = 128 * 1024 * 1024;

pub fn paste() -> Result<RgbaImage> {
    let mut clipboard = arboard::Clipboard::new()?;
    let pixels = clipboard.get_image().context("No image on the clipboard")?;
    ensure!(
        pixels.width <= 16000
            && pixels.height <= 16000
            && pixels.width * pixels.height <= 32_000_000,
        "Image too large"
    );
    let rgba = RgbaImage::from_raw(
        pixels.width as u32,
        pixels.height as u32,
        pixels.bytes.into_owned(),
    )
    .context("Invalid clipboard image")?;
    fit(rgba)
}

pub fn load(path: &Path) -> Result<RgbaImage> {
    let mut reader = ImageReader::open(path)?.with_guessed_format()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(16_000);
    limits.max_image_height = Some(16_000);
    limits.max_alloc = Some(MAX_DECODED);
    reader.limits(limits);
    let mut decoder = reader.into_decoder()?;
    ensure!(decoder.total_bytes() <= MAX_DECODED, "Image too large");
    // Attachments are stored as PNG without Exif, so apply its rotation here.
    let turn = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    let mut img = DynamicImage::from(fit(DynamicImage::from_decoder(decoder)?.into_rgba8())?);
    img.apply_orientation(turn);
    Ok(img.into_rgba8())
}
fn fit(img: RgbaImage) -> Result<RgbaImage> {
    ensure!(img.width() > 0 && img.height() > 0, "Empty image");
    if img.width().max(img.height()) <= MAX_EDGE {
        return Ok(img);
    }
    Ok(DynamicImage::ImageRgba8(img)
        .resize(MAX_EDGE, MAX_EDGE, FilterType::Triangle)
        .into_rgba8())
}

pub fn store(dir: &Path, mut img: RgbaImage) -> Result<PathBuf> {
    loop {
        let mut bytes = Cursor::new(Vec::new());
        img.write_to(&mut bytes, ImageFormat::Png)?;
        let bytes = bytes.into_inner();
        if bytes.len() <= BYTES {
            return save_png(dir, &bytes);
        }
        let edge = img.width().max(img.height()) * 3 / 4;
        if edge < 256 {
            bail!("Cannot compress this image")
        }
        img = DynamicImage::ImageRgba8(img)
            .resize(edge, edge, FilterType::Triangle)
            .into_rgba8();
    }
}

fn save_png(dir: &Path, bytes: &[u8]) -> Result<PathBuf> {
    let path = dir.join(format!("{:x}.png", Sha256::digest(bytes)));
    if !path.try_exists()? {
        let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
        tmp.write_all(bytes)?;
        tmp.as_file().sync_all()?;
        match replace::create(tmp.into_temp_path(), &path) {
            Ok(()) => return Ok(path),
            // Another import of the same image may have finished first.
            Err(e) if e.error.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e.into()),
        }
    }
    ensure!(
        replace::matches(&path, bytes)?,
        "The saved image at {} has changed. Check it before attaching this image.",
        path.display()
    );
    Ok(path)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ink {
    Marker,
    Highlight,
}
#[derive(Clone)]
pub struct Stroke {
    pub points: Vec<[f32; 2]>,
    pub ink: Ink,
    pub colour: [u8; 3],
    pub radius: f32,
}
impl Stroke {
    // Use a coverage mask per stroke, so overlapping segments of the same
    // translucent highlight do not turn opaque at every sampled point.
    pub fn paint(&self, img: &mut RgbaImage) {
        let mut mask = vec![false; img.width() as usize * img.height() as usize];
        let r = self.radius;
        let mut dot = |[x, y]: [f32; 2]| {
            let maxx = ((x + r).ceil() as u32).min(img.width() - 1);
            let maxy = ((y + r).ceil() as u32).min(img.height() - 1);
            for j in (y - r) as u32..=maxy {
                for i in (x - r) as u32..=maxx {
                    let k = (j * img.width() + i) as usize;
                    if mask[k] || (x - i as f32).powi(2) + (y - j as f32).powi(2) > r * r {
                        continue;
                    }
                    mask[k] = true;
                    let pixel = img.get_pixel_mut(i, j);
                    let alpha = if self.ink == Ink::Marker { 255 } else { 88 };
                    image::Pixel::blend(
                        pixel,
                        &image::Rgba([self.colour[0], self.colour[1], self.colour[2], alpha]),
                    );
                }
            }
        };
        if let Some(point) = self.points.first() {
            dot(*point);
        }
        for pair in self.points.windows(2) {
            let [x, y] = pair[0];
            let dx = pair[1][0] - x;
            let dy = pair[1][1] - y;
            let steps = (dx.hypot(dy) / (r * 0.45).max(0.5)).ceil() as usize;
            for step in 1..=steps {
                let t = step as f32 / steps as f32;
                dot([x + t * dx, y + t * dy]);
            }
        }
    }
}

pub struct Annotation {
    pub original: RgbaImage,
    pub strokes: Vec<Stroke>,
}
impl Annotation {
    pub fn render(&self) -> RgbaImage {
        let mut image = self.original.clone();
        for stroke in &self.strokes {
            stroke.paint(&mut image);
        }
        image
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn simultaneous_imports_share_one_complete_attachment() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let image = RgbaImage::from_pixel(16, 8, image::Rgba([1, 2, 3, 255]));
        let start = std::sync::Barrier::new(4);
        let import = || {
            start.wait();
            store(dir.path(), image.clone())
        };
        let paths = std::thread::scope(|s| {
            let tasks = [(); 4].map(|_| s.spawn(import));
            tasks.map(|task| task.join().unwrap())
        });
        for path in paths {
            assert_eq!(load(&path?)?, image);
        }
        assert_eq!(dir.path().read_dir()?.count(), 1);
        Ok(())
    }

    #[test]
    fn an_existing_attachment_must_still_hold_the_same_image() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let image = RgbaImage::new(8, 8);
        let path = store(dir.path(), image.clone())?;
        assert_eq!(store(dir.path(), image.clone())?, path);

        let mut damaged = std::fs::read(&path)?;
        damaged[0] ^= 1;
        std::fs::write(&path, &damaged)?;
        assert!(store(dir.path(), image.clone()).is_err());
        assert_eq!(std::fs::read(&path)?, damaged);
        std::fs::remove_file(&path)?;
        std::fs::create_dir(&path)?;
        assert!(store(dir.path(), image).is_err());
        assert!(path.is_dir());
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn a_link_cannot_substitute_for_an_attachment() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let image = RgbaImage::new(8, 8);
        let path = store(dir.path(), image.clone())?;
        let target = dir.path().join("elsewhere.png");
        std::fs::rename(&path, &target)?;
        std::os::unix::fs::symlink(&target, &path)?;
        assert!(store(dir.path(), image).is_err());
        assert!(path.is_symlink() && target.is_file());
        Ok(())
    }

    #[test]
    fn undo_and_apply_never_modify_source() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let original = RgbaImage::from_pixel(100, 50, image::Rgba([255; 4]));
        let first = store(dir.path(), original.clone())?;
        let mut a = Annotation {
            original,
            strokes: vec![Stroke {
                points: vec![[1., 0.], [99., 0.], [45., 0.]],
                ink: Ink::Highlight,
                colour: [255, 200, 0],
                radius: 7.,
            }],
        };
        let highlighted = a.render();
        assert_eq!(highlighted.get_pixel(45, 0), highlighted.get_pixel(12, 0));
        assert_ne!(highlighted.get_pixel(45, 0), a.original.get_pixel(45, 0));
        let next = store(dir.path(), highlighted)?;
        assert_ne!(first, next);
        assert_eq!(load(&first)?, a.original);
        a.strokes.pop();
        assert_eq!(a.render(), a.original);
        Ok(())
    }
    #[test]
    fn a_stroke_follows_the_pointer_to_the_edge_of_the_picture() {
        let image = Annotation {
            original: RgbaImage::from_pixel(60, 50, image::Rgba([255; 4])),
            strokes: vec![Stroke {
                points: vec![[10., 10.], [10., 40.], [59., 49.]],
                ink: Ink::Marker,
                colour: [255, 0, 0],
                radius: 5.,
            }],
        }
        .render();
        let inked = |[x, y]: [u32; 2]| image.get_pixel(x, y).0 == [255, 0, 0, 255];
        for point in [[10, 10], [10, 25], [14, 25], [59, 49]] {
            assert!(inked(point), "{point:?}");
        }
        // The tip is round, so the corner beside its start stays clean.
        for point in [[6, 6], [10, 4], [16, 25], [59, 0]] {
            assert!(!inked(point), "{point:?}");
        }
    }
    #[test]
    fn large_pictures_are_reduced_and_huge_ones_refused_unread() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("picture");
        for (size, reduced) in [((4096, 100), (2048, 50)), ((100, 4096), (50, 2048))] {
            RgbaImage::new(size.0, size.1).save_with_format(&path, ImageFormat::Png)?;
            assert_eq!(load(&path)?.dimensions(), reduced);
        }
        // A small file can claim any size. This one would need 432 MB.
        let mut jpeg = Cursor::new(Vec::new());
        image::RgbImage::new(64, 32).write_to(&mut jpeg, ImageFormat::Jpeg)?;
        let mut bytes = jpeg.into_inner();
        let frame = bytes.windows(2).position(|w| w == b"\xff\xc0").unwrap();
        let side = 12_000_u16.to_be_bytes();
        bytes[frame + 5..frame + 9].copy_from_slice(&[side, side].concat());
        std::fs::write(&path, bytes)?;
        assert_eq!(load(&path).unwrap_err().to_string(), "Image too large");
        Ok(())
    }
    // Phones store a portrait photo as landscape pixels plus an Exif flag.
    #[test]
    fn photos_are_attached_the_right_way_up() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("photo.jpg");
        let mut jpeg = Cursor::new(Vec::new());
        image::RgbImage::new(64, 32).write_to(&mut jpeg, ImageFormat::Jpeg)?;
        let mut bytes = jpeg.into_inner();
        // One big-endian IFD entry: orientation (0x112), short, 6 = turn right.
        let exif = b"\xff\xe1\0\x22Exif\0\0MM\0*\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0\x06\0\0\0\0\0\0";
        bytes.splice(2..2, exif.iter().copied());
        std::fs::write(&path, bytes)?;
        assert_eq!(load(&path)?.dimensions(), (32, 64));
        Ok(())
    }
    #[cfg(windows)]
    #[test]
    #[ignore = "requires a disposable Windows clipboard seeded with initd-test-Ω or a 42×30 bitmap"]
    fn native_clipboard_fixture() -> Result<()> {
        match std::env::var("INITD_TEST_CLIPBOARD")?.as_str() {
            "text" => ensure!(
                arboard::Clipboard::new()?.get_text()? == "initd-test-Ω",
                "Unexpected clipboard text"
            ),
            "bitmap" => assert_eq!(paste()?.dimensions(), (42, 30)),
            _ => bail!("Expected text or bitmap fixture"),
        }
        Ok(())
    }
}
