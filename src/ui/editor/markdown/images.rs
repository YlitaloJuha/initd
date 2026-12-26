use super::*;
use egui::text::{CCursor, CCursorRange};
use tempfile::NamedTempFile;

fn directory<'a>(doc: &'a Path, roots: &[PathBuf]) -> Result<&'a Path> {
    let dir = doc.parent().context("No folder for this document")?;
    ensure!(
        roots.iter().any(|root| dir.starts_with(root)) && model::normalise(dir)? == dir,
        "Document folder changed or is outside the workspace"
    );
    Ok(dir)
}

pub(in crate::ui::editor) struct Paste {
    id: egui::Id,
    original: String,
    selection: CCursorRange,
    result: Receiver<Result<NamedTempFile>>,
    pub save: bool,
}

impl Paste {
    pub fn start(
        ctx: &Context,
        id: egui::Id,
        text: &str,
        doc: &Path,
        roots: &[PathBuf],
        read: impl FnOnce() -> Result<image::RgbaImage> + Send + 'static,
    ) -> Self {
        let selection = TextEdit::load_state(ctx, id)
            .and_then(|state| state.cursor.char_range())
            .unwrap_or_else(|| CCursorRange::one(CCursor::new(text.chars().count())));
        let (tx, result) = mpsc::channel();
        let (ctx, doc, roots) = (ctx.clone(), doc.to_owned(), roots.to_vec());
        thread::spawn(move || {
            let stage = || -> Result<NamedTempFile> {
                let pixels = read()?;
                let mut tmp = NamedTempFile::new_in(directory(&doc, &roots)?)?;
                pixels.write_to(tmp.as_file_mut(), image::ImageFormat::Png)?;
                Ok(tmp)
            };
            let _ = tx.send(stage());
            ctx.request_repaint();
        });
        Self {
            id,
            original: text.to_owned(),
            selection,
            result,
            save: false,
        }
    }

    pub fn poll(
        &self,
        ctx: &Context,
        id: egui::Id,
        text: &str,
        doc: &Path,
        roots: &[PathBuf],
    ) -> Result<Option<String>> {
        let tmp = match self.result.try_recv() {
            Ok(tmp) => tmp?,
            Err(mpsc::TryRecvError::Empty) => return Ok(None),
            Err(_) => bail!("Image paste interrupted"),
        };
        ensure!(
            id == self.id && text == self.original,
            "Document changed. Paste the image again."
        );
        let name = format!("image-{}.png", uuid::Uuid::new_v4().simple());
        let target = directory(doc, roots)?.join(&name);
        tmp.persist_noclobber(target)
            .context("Could not save pasted image")?;
        let link = format!("![Image]({name})");
        let range = self.selection.as_sorted_char_range();
        let mut updated = text.to_owned();
        updated.replace_range(byte(text, range.start)..byte(text, range.end), &link);
        let after = CCursorRange::one(CCursor::new(range.start + link.len()));
        let mut state = TextEdit::load_state(ctx, id).unwrap_or_default();
        let mut undo = state.undoer();
        undo.add_undo(&(self.selection, text.to_owned()));
        undo.add_undo(&(after, updated.clone()));
        state.set_undoer(undo);
        state.cursor.set_char_range(Some(after));
        state.store(ctx, id);
        Ok(Some(updated))
    }
}

// One bounded cache for the active document, including negative results.
// Never hand a Markdown URL to a network or OS image loader.
#[derive(Default)]
pub(in crate::ui) struct Images {
    doc: PathBuf,
    page: Option<egui::Id>,
    roots: Vec<PathBuf>,
    entries: HashMap<String, Option<egui::TextureHandle>>,
    pending: HashMap<String, Receiver<Option<egui::ColorImage>>>,
}

fn relative(dest: &str) -> Option<PathBuf> {
    let path = dest.split(['#', '?']).next()?;
    if path.starts_with('/') || path.contains([':', '\\']) || path.chars().any(char::is_control) {
        return None;
    }
    let file = PathBuf::from(path.replace("%20", " "));
    paint::is_image(&file).then_some(file)
}

fn decode(doc: &Path, roots: &[PathBuf], file: &Path) -> Result<egui::ColorImage> {
    let path = model::normalise(&directory(doc, roots)?.join(file))?;
    ensure!(
        roots.iter().any(|r| path.starts_with(r)) && paint::is_image(&path),
        "Outside workspace"
    );
    let meta = path.metadata()?;
    ensure!(
        meta.is_file() && meta.len() <= 32 * 1024 * 1024,
        "Not a supported image"
    );
    let img = image::DynamicImage::ImageRgba8(media::load(&path)?);
    let img = if img.width() > 960 || img.height() > 640 {
        img.thumbnail(960, 640)
    } else {
        img
    }
    .into_rgba8();
    Ok(egui::ColorImage::from_rgba_unmultiplied(
        [img.width() as usize, img.height() as usize],
        &img,
    ))
}

impl Images {
    pub fn scope(&mut self, doc: &Path, roots: &[PathBuf], page: egui::Id, ctx: &Context) {
        if self.page != Some(page) || self.roots != roots {
            *self = Self {
                doc: doc.to_owned(),
                page: Some(page),
                roots: roots.to_vec(),
                ..Default::default()
            };
        }
        self.pending.retain(|name, rx| {
            let image = match rx.try_recv() {
                Ok(img) => img,
                Err(mpsc::TryRecvError::Disconnected) => None,
                Err(mpsc::TryRecvError::Empty) => return true,
            };
            let texture = image
                .map(|img| ctx.load_texture("markdown image", img, egui::TextureOptions::LINEAR));
            self.entries.insert(name.clone(), texture);
            false
        });
    }

    pub fn texture(&mut self, ctx: &Context, dest: &str) -> Option<egui::TextureHandle> {
        if let Some(texture) = self.entries.get(dest) {
            return texture.clone();
        }
        if self.pending.len() >= 2
            || self.pending.contains_key(dest)
            || self.entries.len() + self.pending.len() >= 24
        {
            return None;
        }
        let file = relative(dest)?;
        let (tx, rx) = mpsc::channel();
        self.pending.insert(dest.to_owned(), rx);
        let (ctx, doc, roots) = (ctx.clone(), self.doc.clone(), self.roots.clone());
        thread::spawn(move || {
            let _ = tx.send(decode(&doc, &roots, &file).ok());
            ctx.request_repaint();
        });
        None
    }
}

#[test]
fn preview_accepts_only_local_workspace_images() -> Result<()> {
    for dest in [
        "https://example.org/a.png",
        "file:///a.png",
        "data:a.png",
        "//share/a.png",
        "C:a.png",
        r"\\server\a.png",
        "/a.png",
    ] {
        assert!(relative(dest).is_none());
    }
    let dir = tempfile::tempdir()?;
    let base = model::normalise(dir.path())?;
    let root = base.join("project");
    std::fs::create_dir(&root)?;
    let doc = root.join("guide.md");
    let roots = std::slice::from_ref(&root);
    let img = image::RgbaImage::new(5, 3);
    img.save(root.join("my image.png"))?;
    img.save(base.join("external.png"))?;
    assert_eq!(
        decode(&doc, roots, &relative("my%20image.png").unwrap())?.size,
        [5, 3]
    );
    assert!(decode(&doc, roots, Path::new("../external.png")).is_err());
    // Pasted images are written beside the document, so its folder counts too.
    assert_eq!(directory(&doc, roots)?, root);
    assert!(directory(&base.join("guide.md"), roots).is_err());
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&base, root.join("linked"))?;
        assert!(directory(&root.join("linked/guide.md"), roots).is_err());
        std::os::unix::fs::symlink(base.join("external.png"), root.join("link.png"))?;
        assert!(decode(&doc, roots, Path::new("link.png")).is_err());
    }
    Ok(())
}

#[test]
fn images_belong_to_their_document_and_stay_bounded() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let base = model::normalise(dir.path())?;
    let ctx = Context::default();
    let mut images = Images::default();
    let deadline = Instant::now() + Duration::from_secs(120);
    for width in [5, 7] {
        let root = base.join(width.to_string());
        std::fs::create_dir(&root)?;
        image::RgbaImage::new(width, 3).save(root.join("logo.png"))?;
        let (doc, page) = (root.join("guide.md"), egui::Id::new(width));
        let logo = loop {
            images.scope(&doc, std::slice::from_ref(&root), page, &ctx);
            if let Some(texture) = images.texture(&ctx, "logo.png") {
                break texture;
            }
            ensure!(Instant::now() < deadline, "no image");
            thread::sleep(Duration::from_millis(5));
        };
        assert_eq!(logo.size(), [width as usize, 3]);
        // Missing files count towards the limit as well.
        loop {
            images.scope(&doc, std::slice::from_ref(&root), page, &ctx);
            for i in 0..40 {
                images.texture(&ctx, &format!("{i}.png"));
            }
            if images.pending.is_empty() {
                break;
            }
            ensure!(Instant::now() < deadline, "images still loading");
            thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(images.entries.len(), 24);
    }
    Ok(())
}
