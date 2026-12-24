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

pub(crate) fn extension(path: &Path) -> Option<String> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    EXTENSIONS.contains(&ext.as_str()).then_some(ext)
}

pub(crate) fn fence_length(text: &str) -> usize {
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

const READER_DIR: &str = "markitdown-0.1.10-compatible";
fn env_python(data: &Path, name: &str) -> PathBuf {
    data.join(name).join(if cfg!(windows) {
        "Scripts/python.exe"
    } else {
        "bin/python"
    })
}

impl Reader {
    pub fn find(data: &Path) -> Option<Self> {
        for name in [READER_DIR, "markitdown-0.1.10"] {
            let exe = env_python(data, name);
            if exe.is_file() && exe.with_extension("ready").is_file() {
                return Some(Self::Python(exe));
            }
        }
        process::locate("markitdown").map(Self::Cli)
    }

    // Private to the app data directory. No shell, global Python changes,
    // implicit downloads or installation inside the user's project.
    pub fn install(data: &Path, cancel: &AtomicBool) -> Result<Self> {
        let python = env_python(data, READER_DIR);
        let folder = data.join(READER_DIR);
        let run = |cmd: &mut Command, step: &str| -> Result<()> {
            let result = process::setup_output(cmd.current_dir(data), 300, cancel, None, |_| {})?;
            // Package manager stderr can include private index URLs and tokens.
            ensure!(
                result.status.success(),
                "MarkItDown {step} failed ({}). Use uv or Python 3.11–3.14 with internet access, or install '{PACKAGE}' with pipx.",
                result.status
            );
            Ok(())
        };
        // Keep working legacy environments intact. Failed 3.15 installs have
        // no ready marker and must never be reused by the new installer.
        let uv = process::locate("uv");
        if !python.is_file() {
            if let Some(uv) = &uv {
                run(
                    process::command(uv)
                        .args(["venv", "--no-project", "--python", "3.13"])
                        .arg(&folder),
                    "Python 3.13 environment creation",
                )?;
            } else {
                let exe = process::locate("python3")
                    .or_else(|| process::locate("python"))
                    .or_else(|| process::locate("py"))
                    .context("Install Python 3.11–3.14 or uv first, then retry.")?;
                run(
                    process::command(&exe).args([
                        "-I",
                        "-c",
                        "import sys; sys.exit(not ((3,11) <= sys.version_info[:2] < (3,15)))",
                    ]),
                    "Python version check",
                )?;
                run(
                    process::command(&exe)
                        .args(["-I", "-m", "venv"])
                        .arg(&folder),
                    "environment creation",
                )?;
            }
        }
        if let Some(uv) = uv {
            run(
                process::command(&uv)
                    .args(["pip", "install", "--python"])
                    .arg(&python)
                    .arg(PACKAGE),
                "dependency resolution and download",
            )?;
        } else {
            run(
                process::command(&python).args([
                    "-I",
                    "-m",
                    "pip",
                    "--isolated",
                    "install",
                    "--disable-pip-version-check",
                    PACKAGE,
                ]),
                "dependency resolution and download",
            )?;
        }
        run(
            process::command(&python).args(["-I", "-m", "markitdown", "--help"]),
            "reader validation",
        )?;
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
        File::create(&file)?.set_len(SOURCE_BYTES)?;
        let result = reader.convert(std::slice::from_ref(&file), &AtomicBool::new(false));
        assert!(
            result
                .unwrap_err()
                .to_string()
                .contains("Could not convert")
        );
        let result = reader.convert(&[file], &AtomicBool::new(true));
        assert_eq!(result.unwrap_err().to_string(), "Cancelled");
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn only_the_attached_file_is_read_and_its_text_fits_the_message() -> Result<()> {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let dir = tempfile::tempdir()?;
        let root = normalise(dir.path())?;
        // Stands in for MarkItDown and returns whatever it is given.
        let cli = root.join("reader");
        fs::write(
            &cli,
            "#!/bin/sh\n[ \"$*\" = '--extension csv' ] && exec cat",
        )?;
        fs::set_permissions(&cli, fs::Permissions::from_mode(0o700))?;
        let reader = Reader::Cli(cli);
        let files = ["a".repeat(200), "b".into()].map(|name| root.join(name + ".csv"));
        let convert = |files: &[PathBuf]| reader.convert(files, &AtomicBool::new(false));
        let refused = |files: &[PathBuf]| convert(files).unwrap_err().to_string();
        for file in &files {
            fs::write(file, format!("City\n{}\n", "x".repeat(MAX_TEXT / 2)))?;
        }
        let text = &convert(&files[..1])?[0].1;
        assert!(text.starts_with("City\nx") && text.ends_with('x'));
        assert!(refused(&files).contains("exceeds 128 KiB"));
        // The name and the fences are sent too.
        fs::write(&files[0], "x".repeat(MAX_TEXT - 100))?;
        assert!(refused(&files[..1]).contains("exceeds 128 KiB"));
        // The path now leads to a file the user did not attach.
        fs::remove_file(&files[0])?;
        symlink(&files[1], &files[0])?;
        assert!(refused(&files[..1]).contains("Attach it again"));
        Ok(())
    }

    #[test]
    #[ignore = "Downloads a temporary private MarkItDown environment"]
    fn private_install() -> Result<()> {
        let data = tempfile::tempdir()?;
        let flag = AtomicBool::new(false);
        let stale = env_python(data.path(), "markitdown-0.1.10");
        fs::create_dir_all(stale.parent().unwrap())?;
        fs::write(&stale, b"incomplete")?;
        assert!(Reader::find(data.path()).is_none_or(|r| matches!(r, Reader::Cli(_))));
        Reader::install(data.path(), &flag)?;
        assert_eq!(fs::read(stale)?, b"incomplete");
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
