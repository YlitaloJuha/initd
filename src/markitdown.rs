//! Optional local document conversion. Only an explicit composer action starts
//! a reader. Send the bytes on stdin so a path can never be treated as a URL.
use crate::{
    model::{Draft, normalise},
    process,
};
use anyhow::{Context, Result, bail, ensure};
use std::{
    fs::{self, File},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::atomic::{AtomicBool, Ordering},
};

pub(crate) const EXTENSIONS: &[&str] =
    &["pdf", "docx", "pptx", "xls", "xlsx", "csv", "html", "htm"];
const PACKAGE: &str = "markitdown[docx,pdf,pptx,xls,xlsx]==0.1.10";
const SOURCE_BYTES: u64 = 32 * 1024 * 1024;
const MAX_TEXT: usize = 128 * 1024;

fn extension(path: &Path) -> Option<String> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    EXTENSIONS.contains(&ext.as_str()).then_some(ext)
}

fn fence_length(text: &str) -> usize {
    let ticks = text
        .split(|c| c != '`')
        .map(str::len)
        .max()
        .unwrap_or_default();
    (ticks + 1).max(3)
}

impl Draft {
    pub fn documents(&self) -> Vec<PathBuf> {
        let mut paths = Vec::new();
        for (reference, path) in &self.references {
            if extension(path).is_none()
                || paths.contains(path)
                || reference.ends_with("/\x60")
                || reference == "\x60.\x60"
            {
                continue;
            }
            // Editing @report.pdf to @report.pdf.bak must detach the PDF.
            if self.text.match_indices(reference).any(|(i, _)| {
                if !reference.starts_with('@') {
                    return true;
                }
                let before = self.text[..i].chars().next_back();
                let after = self.text[i + reference.len()..]
                    .trim_start_matches(['.', ',', ':', ';', '!', '?', ')', ']']);
                before.is_none_or(char::is_whitespace)
                    && after.chars().next().is_none_or(char::is_whitespace)
            }) {
                paths.push(path.clone());
            }
        }
        paths
    }

    pub fn attach_document(&mut self, path: &Path, roots: &[PathBuf]) -> Result<()> {
        let file = normalise(path)?;
        ensure!(
            file.is_file() && extension(&file).is_some(),
            "Choose a supported document."
        );
        if self.documents().contains(&file) {
            return Ok(());
        }
        if roots.iter().any(|root| file.starts_with(root)) {
            return self.mention(&file, roots);
        }
        // Only the explicit document picker can insert an external path. Show
        // the full reference in the editable draft, even with conversion off.
        let reference = format!("\x60{}\x60", file.display());
        self.add_reference(reference, file);
        Ok(())
    }

    pub fn append_markdown(&mut self) {
        if self.markdown.is_empty() || self.text.trim_start().starts_with('/') {
            return;
        }
        let paths = self.documents();
        for (file, text) in self.markdown.drain(..) {
            if paths.contains(&file) {
                let name = file.file_name().unwrap_or_default().to_string_lossy();
                // Use a fence longer than any run in the extracted document.
                let fence = "`".repeat(fence_length(&text));
                self.text.push_str(&format!(
                    "\n\nAttachment · {name} (MarkItDown)\n{fence}markdown\n{text}\n{fence}"
                ));
            }
        }
    }
}

pub(crate) enum Reader {
    Cli(PathBuf),
    Python(PathBuf),
}

fn env_python(data: &Path) -> PathBuf {
    data.join("markitdown-0.1.10").join(if cfg!(windows) {
        "Scripts/python.exe"
    } else {
        "bin/python"
    })
}

impl Reader {
    pub fn find(data: &Path) -> Option<Self> {
        let exe = env_python(data);
        if exe.is_file() && exe.with_extension("ready").is_file() {
            return Some(Self::Python(exe));
        }
        process::locate("markitdown").map(Self::Cli)
    }

    // Private to the app data directory. No shell, global Python changes,
    // implicit downloads or installation inside the user's project.
    pub fn install(data: &Path, cancel: &AtomicBool) -> Result<Self> {
        let python = env_python(data);
        let folder = python.parent().unwrap().parent().unwrap();
        let run = |cmd: &mut Command| -> Result<()> {
            let result = process::setup_output(cmd.current_dir(data), 300, cancel, None, |_| {})?;
            ensure!(
                result.status.success(),
                "MarkItDown setup failed. Check Python 3.10+ and internet access, or install '{PACKAGE}' with pipx."
            );
            Ok(())
        };
        if let Some(uv) = process::locate("uv") {
            if !python.is_file() {
                run(process::command(&uv)
                    .args(["venv", "--no-project", "--python", ">=3.10"])
                    .arg(folder))?;
            }
            run(process::command(&uv)
                .args(["pip", "install", "--python"])
                .arg(&python)
                .arg(PACKAGE))?;
        } else {
            let exe = process::locate("python3")
                .or_else(|| process::locate("python"))
                .or_else(|| process::locate("py"))
                .context("Install Python 3.10+ or uv first, then retry.")?;
            run(process::command(&exe)
                .args(["-I", "-m", "venv"])
                .arg(folder))?;
            run(process::command(&python).args([
                "-I",
                "-m",
                "pip",
                "--isolated",
                "install",
                "--disable-pip-version-check",
                PACKAGE,
            ]))?;
        }
        run(process::command(&python).args(["-I", "-m", "markitdown", "--help"]))?;
        fs::write(python.with_extension("ready"), b"")?;
        Ok(Self::Python(python))
    }

    pub fn convert(
        &self,
        files: &[PathBuf],
        cancel: &AtomicBool,
    ) -> Result<Vec<(PathBuf, String)>> {
        let mut converted = Vec::new();
        let mut remaining = MAX_TEXT;
        let temp = tempfile::tempdir()?;
        for file in files {
            ensure!(!cancel.load(Ordering::Acquire), "Cancelled");
            let ext = extension(file).context("Unsupported attachment")?;
            ensure!(
                file.is_absolute() && normalise(file)? == *file && file.is_file(),
                "Document path changed. Attach it again."
            );
            let input = File::open(file)?;
            ensure!(
                input.metadata()?.len() <= SOURCE_BYTES,
                "MarkItDown accepts files up to 32 MiB each."
            );
            let mut cmd = match self {
                Self::Cli(path) => process::command(path),
                Self::Python(path) => {
                    let mut cmd = process::command(path);
                    cmd.args(["-I", "-X", "utf8", "-m", "markitdown"]);
                    cmd
                }
            };
            cmd.current_dir(temp.path())
                .env_remove("PYTHONPATH")
                .env_remove("PYTHONHOME")
                .env("PYTHONUTF8", "1")
                .env("PYTHONIOENCODING", "utf-8")
                .arg("--extension")
                .arg(ext);
            let name = file.file_name().unwrap_or_default().to_string_lossy();
            let bytes = process::read_output(&mut cmd, 60, MAX_TEXT, Stdio::from(input), cancel)
                .with_context(|| format!("Could not convert {name}. Check the file, the installed readers and the 128 KiB text limit."))?;
            let text = String::from_utf8(bytes)?.trim().to_owned();
            ensure!(
                !text.is_empty(),
                "No readable text in {name}. Scanned pages may need OCR."
            );
            // Bound the *outgoing* text, including fences in code-heavy files.
            let Some(left) =
                remaining.checked_sub(text.len() + 2 * fence_length(&text) + name.len() + 64)
            else {
                bail!("Converted text exceeds 128 KiB. Choose fewer or smaller documents.");
            };
            remaining = left;
            converted.push((file.clone(), text));
        }
        Ok(converted)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Order, Pending, Provider, Route};

    #[test]
    fn only_active_document_references_are_converted() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = normalise(dir.path())?;
        let file = root.join("report.XLSX");
        fs::write(&file, b"")?;
        let mut d = Draft::default();
        for other in [
            "x.png",
            "README.md",
            "script.rs",
            "audio.mp3",
            "paper.pdf.bak",
        ] {
            let path = root.join(other);
            fs::write(&path, b"")?;
            d.mention(&path, std::slice::from_ref(&root))?;
        }
        let folder = root.join("folder.pdf");
        fs::create_dir(&folder)?;
        d.mention(&folder, std::slice::from_ref(&root))?;
        assert!(d.documents().is_empty());
        d.attach_document(&file, &[])?;
        d.attach_document(&file, &[])?;
        assert_eq!(d.documents(), std::slice::from_ref(&file));
        d.text = "@report.XLSX".into();
        d.references.push((d.text.clone(), file.clone()));
        assert_eq!(d.documents(), std::slice::from_ref(&file));
        d.markdown
            .push((file, "|Test|\n|---|\n|\x60\x60\x60|".into()));
        let mut item = Pending {
            draft: d,
            order: Order::new(Route::Single(Provider::Claude)),
        };
        for p in crate::model::BOTH {
            let sent = item.for_provider(p);
            assert!(sent.text.contains("\x60\x60\x60\x60markdown"));
            assert_eq!(sent.text.matches("|Test|").count(), 1);
        }
        item.draft.text.push_str(".tmp");
        assert_eq!(item.for_provider(Provider::Claude).text, "@report.XLSX.tmp");
        Ok(())
    }

    #[test]
    fn oversized_or_cancelled_documents_never_start_the_reader() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = normalise(dir.path())?;
        let file = root.join("large.pdf");
        File::create(&file)?.set_len(SOURCE_BYTES + 1)?;
        let reader = Reader::Cli(root.join("does-not-exist"));
        let result = reader.convert(std::slice::from_ref(&file), &AtomicBool::new(false));
        assert!(result.unwrap_err().to_string().contains("32 MiB"));
        let result = reader.convert(&[file], &AtomicBool::new(true));
        assert_eq!(result.unwrap_err().to_string(), "Cancelled");
        Ok(())
    }

    #[test]
    #[ignore = "Downloads a temporary private MarkItDown environment"]
    fn private_install() -> Result<()> {
        let data = tempfile::tempdir()?;
        let flag = AtomicBool::new(false);
        Reader::install(data.path(), &flag)?;
        let reader = Reader::find(data.path()).context("No installed reader")?;
        assert!(matches!(reader, Reader::Python(_)));
        let file = normalise(data.path())?.join("sample.csv");
        fs::write(&file, "City,Stock\nHämeenlinna,17\n")?;
        let files = reader.convert(&[file], &flag)?;
        assert!(files[0].1.contains("Hämeenlinna"));
        Ok(())
    }

    #[test]
    #[ignore = "Uses a local MarkItDown install with synthetic document files"]
    fn real_conversions() -> Result<()> {
        let fixtures = PathBuf::from(std::env::var_os("INITD_DOCUMENT_FIXTURES").unwrap());
        let reader = Reader::find(&fixtures).context("MarkItDown CLI required")?;
        let docs = [
            ("Meeting.pdf", "Ferry tickets"),
            ("Word file.docx", "Test word data"),
            ("Forecast.XLSX", "Raincoats"),
            ("Slides.pptx", "Harbor trip"),
            ("Data.csv", "Turku"),
            ("Website.html", "April report"),
        ];
        let files = docs.map(|(name, _)| normalise(&fixtures.join(name)).unwrap());
        let output = reader.convert(&files, &AtomicBool::new(false))?;
        assert_eq!(output.len(), docs.len());
        for ((path, text), (_, expected)) in output.iter().zip(docs) {
            assert!(text.contains(expected), "{}: {text}", path.display());
        }
        Ok(())
    }
}
