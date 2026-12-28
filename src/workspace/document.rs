//! An editor buffer, its on-disk encoding and the last successfully saved revision.
use super::{DOCUMENT_LIMIT, replace};
use crate::model::normalise;
use anyhow::{Context, Result, ensure};
use std::{
    fs,
    io::Write,
    path::PathBuf,
    sync::{Arc, Weak},
};

#[derive(Clone)]
pub struct Document {
    pub path: PathBuf,
    text: Arc<String>,
    saved: Arc<String>,
    crlf: bool,
    bom: bool,
}
impl Document {
    pub fn same_revision(&self, other: &Self) -> bool {
        self.saved == other.saved && self.crlf == other.crlf && self.bom == other.bom
    }
    pub fn open(path: PathBuf, roots: &[PathBuf]) -> Result<Self> {
        let path = normalise(&path)?;
        ensure!(
            roots.iter().any(|r| path.starts_with(r)),
            "Outside the session folders"
        );
        ensure!(
            path.is_file() && path.metadata()?.len() <= DOCUMENT_LIMIT,
            "Open text files up to 2 MiB"
        );
        let text = fs::read_to_string(&path).context("Not a UTF-8 text file")?;
        ensure!(!text.contains('\0'), "Binary file");
        let bom = text.starts_with('\u{feff}');
        let body = text.strip_prefix('\u{feff}').unwrap_or(&text);
        // egui inserts LF on Enter. Convert only uniform Windows files, so
        // opening a mixed file never silently normalises the whole document.
        // CR CR LF would lose a CR on the way back.
        let crlf = body.contains("\r\n")
            && !body.contains("\r\r\n")
            && body
                .split_inclusive('\n')
                .all(|line| !line.ends_with('\n') || line.ends_with("\r\n"));
        let text = if crlf {
            body.replace("\r\n", "\n")
        } else {
            body.to_owned()
        };
        let text = Arc::new(text);
        Ok(Self {
            path,
            text: text.clone(),
            saved: text,
            crlf,
            bom,
        })
    }
    pub fn text(&self) -> &str {
        &self.text
    }
    /// Tells whether the text is still the same without comparing it. While
    /// this is held, an edit has to move the text to a new allocation.
    pub fn revision(&self) -> Weak<String> {
        Arc::downgrade(&self.text)
    }

    // Sharing an unchanged revision keeps open tabs and in-flight saves
    // cheap. Compare text only on edits, including undo, never on a frame.
    pub fn edit(&mut self, f: impl FnOnce(&mut String)) {
        f(Arc::make_mut(&mut self.text));
        self.reconcile();
    }
    fn reconcile(&mut self) {
        if self.text == self.saved {
            self.text = self.saved.clone();
        }
    }
    pub fn dirty(&self) -> bool {
        !Arc::ptr_eq(&self.text, &self.saved)
    }
    fn encoded(&self, text: &str) -> String {
        let mut out = if self.bom {
            "\u{feff}".to_owned()
        } else {
            String::new()
        };
        if self.crlf {
            out.push_str(&text.replace("\r\n", "\n").replace('\n', "\r\n"));
        } else {
            out.push_str(text);
        }
        out
    }

    /// Completing an asynchronous save advances the baseline only. A newer
    /// keystroke made during the write still belongs to the editor.
    pub fn acknowledge(&mut self, snapshot: Self) {
        self.saved = snapshot.saved;
        self.reconcile();
        self.crlf = snapshot.crlf;
        self.bom = snapshot.bom;
    }
    pub fn save(&mut self) -> Result<()> {
        ensure!(
            normalise(&self.path)? == self.path,
            "The file moved on disk"
        );
        let bytes = self.encoded(&self.text);
        ensure!(
            bytes.len() as u64 <= DOCUMENT_LIMIT,
            "File exceeds 2 MiB after encoding. Your edits are still open. Shorten the file or copy the text to a new document."
        );
        let mut tmp = tempfile::NamedTempFile::new_in(self.path.parent().unwrap())?;
        tmp.write_all(bytes.as_bytes())?;
        tmp.as_file()
            .set_permissions(self.path.metadata()?.permissions())?;
        ensure!(
            normalise(&self.path)? == self.path
                && fs::read_to_string(&self.path)? == self.encoded(&self.saved),
            "The file changed on disk. Copy your edits before reloading."
        );
        replace::existing(tmp, &self.path)?;
        self.saved.clone_from(&self.text);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn save_preserves_windows_encoding_and_later_edits() -> Result<()> {
        let d = tempfile::tempdir()?;
        let f = d.path().join("windows.txt");
        let root = normalise(d.path())?;
        fs::write(&f, "\u{feff}one\r\ntwo\r\n")?;
        let mut doc = Document::open(f.clone(), std::slice::from_ref(&root))?;
        assert_eq!(doc.text(), "one\ntwo\n");
        doc.edit(|s| s.push_str("three\n"));
        let mut task = doc.clone();
        doc.edit(|s| s.push_str("four\n"));
        task.save()?;
        doc.acknowledge(task);
        assert!(doc.dirty());
        assert_eq!(fs::read_to_string(&f)?, "\u{feff}one\r\ntwo\r\nthree\r\n");
        doc.save()?;
        assert!(!doc.dirty());
        assert_eq!(
            fs::read_to_string(&f)?,
            "\u{feff}one\r\ntwo\r\nthree\r\nfour\r\n"
        );
        fs::write(&f, "one\ntwo\r\n")?;
        let mut mixed = Document::open(f.clone(), std::slice::from_ref(&root))?;
        mixed.edit(|s| s.push_str("three"));
        mixed.save()?;
        assert_eq!(fs::read_to_string(&f)?, "one\ntwo\r\nthree");
        // A Windows text-mode write turns CRLF into CR CR LF.
        fs::write(&f, "one\r\r\ntwo\r\r\n")?;
        let mut doubled = Document::open(f.clone(), std::slice::from_ref(&root))?;
        doubled.edit(|s| s.push_str("three"));
        doubled.save()?;
        assert_eq!(fs::read_to_string(&f)?, "one\r\r\ntwo\r\r\nthree");
        Ok(())
    }
    #[test]
    fn encoded_limit_and_hard_links_preserve_unsaved_edits() -> Result<()> {
        let d = tempfile::tempdir()?;
        let root = normalise(d.path())?;
        let roots = std::slice::from_ref(&root);
        let path = root.join("document");
        let text = format!("\u{feff}{}\r\n", "a".repeat(DOCUMENT_LIMIT as usize - 6));
        fs::write(&path, &text)?;
        let mut doc = Document::open(path.clone(), roots)?;
        doc.edit(|s| s.push('é'));
        assert!(doc.save().is_err() && doc.dirty());
        assert_eq!(fs::read_to_string(&path)?, text);
        doc.edit(|s| {
            s.pop();
            s.push('b');
        });
        doc.save()?;
        assert_eq!(path.metadata()?.len(), DOCUMENT_LIMIT);
        let mut doc = Document::open(path.clone(), roots)?;
        let alias = root.join("alias");
        fs::hard_link(&path, &alias)?;
        doc.edit(|s| s.clear());
        assert!(doc.save().is_err() && doc.dirty());
        assert_eq!(fs::read(&path)?, fs::read(alias)?);
        assert_eq!(path.metadata()?.len(), DOCUMENT_LIMIT);
        Ok(())
    }

    #[cfg(any(target_os = "macos", windows))]
    #[test]
    fn save_retains_attached_metadata() -> Result<()> {
        let d = tempfile::tempdir()?;
        let path = d.path().join("file");
        fs::write(&path, "old")?;
        #[cfg(target_os = "macos")]
        let attr = |args: &[&str]| {
            std::process::Command::new("/usr/bin/xattr")
                .args(args)
                .arg(&path)
                .output()
        };
        #[cfg(target_os = "macos")]
        assert!(attr(&["-w", "dev.initd.test", "kept"])?.status.success());
        #[cfg(windows)]
        let stream = path.with_file_name("file:initd-test");
        #[cfg(windows)]
        fs::write(&stream, "kept")?;
        let mut doc = Document::open(path.clone(), &[normalise(d.path())?])?;
        doc.edit(|s| s.push('!'));
        doc.save()?;
        assert_eq!(fs::read_to_string(&path)?, "old!");
        #[cfg(target_os = "macos")]
        assert_eq!(attr(&["-p", "dev.initd.test"])?.stdout, b"kept\n");
        #[cfg(windows)]
        assert_eq!(fs::read_to_string(stream)?, "kept");
        Ok(())
    }

    // Finder calls this attribute Locked.
    #[cfg(target_os = "macos")]
    #[test]
    fn a_locked_file_keeps_its_text_and_the_unsaved_edits() -> Result<()> {
        use std::os::unix::ffi::OsStrExt;
        let d = tempfile::tempdir()?;
        let root = normalise(d.path())?;
        let path = root.join("file");
        fs::write(&path, "old")?;
        let mut doc = Document::open(path.clone(), &[root])?;
        doc.edit(|s| s.push('!'));
        let name = std::ffi::CString::new(path.as_os_str().as_bytes())?;
        // SAFETY: the path is a valid C string for both calls.
        let lock = |flags| unsafe { libc::chflags(name.as_ptr(), flags) };
        assert_eq!(lock(libc::UF_IMMUTABLE), 0);
        let saved = doc.save();
        assert_eq!(lock(0), 0);
        assert!(saved.is_err() && doc.dirty());
        assert_eq!(fs::read_to_string(&path)?, "old");
        doc.save()?;
        assert_eq!(fs::read_to_string(&path)?, "old!");
        Ok(())
    }

    #[test]
    fn stale_editor_cannot_overwrite_agent_changes() -> Result<()> {
        let d = tempfile::tempdir()?;
        let f = d.path().join("f");
        fs::write(&f, "a")?;
        let mut doc = Document::open(f.clone(), &[normalise(d.path())?])?;
        doc.edit(|s| *s = "edit".into());
        fs::write(&f, "b")?;
        assert!(doc.save().is_err());
        assert_eq!(fs::read_to_string(f)?, "b");
        Ok(())
    }
}
