//! Editable file references shared by the composer, history and document conversion.
use super::*;

/// What a prompt calls a file or folder in the working folders.
pub fn name_in(path: &Path, roots: &[PathBuf]) -> Result<String> {
    let Some((index, dir)) = roots.iter().enumerate().find(|(_, d)| path.starts_with(d)) else {
        bail!("Choose a file inside the working folders")
    };
    let relative = path.strip_prefix(dir)?;
    let display = if index == 0 && relative.as_os_str().is_empty() {
        PathBuf::from(".")
    } else if index == 0 {
        relative.to_owned()
    } else {
        // A second drive root on Windows has no final component.
        PathBuf::from(dir.file_name().unwrap_or(dir.as_os_str())).join(relative)
    };
    let suffix = if path != dir && path.is_dir() {
        "/"
    } else {
        ""
    };
    Ok(format!("{}{suffix}", display.display()))
}

// A backtick in a filename must not end the code span and turn the rest
// of that path into an invitation. Padding separates adjacent delimiters.
pub(crate) fn code_path(name: &str) -> String {
    if name.contains('`') {
        let ticks = "`".repeat(crate::markitdown::fence_length(name));
        format!("{ticks} {name} {ticks}")
    } else {
        format!("`{name}`")
    }
}

// An edited @report.pdf.bak no longer names @report.pdf. Backtick paths
// have their own end delimiter and can be followed by other text.
fn included(text: &str, reference: &str) -> bool {
    if !reference.starts_with('@') {
        return text.contains(reference);
    }
    text.match_indices(reference).any(|(i, _)| {
        let before = text[..i].chars().next_back();
        let after = text[i + reference.len()..]
            .trim_start_matches(['.', ',', ':', ';', '!', '?', ')', ']']);
        before.is_none_or(char::is_whitespace)
            && after.chars().next().is_none_or(char::is_whitespace)
    })
}

// A restored prompt can contain relative or absolute references. Check the
// whole spelling, including any @ or backtick within the directory name.
pub(super) fn named(text: &str, file: &Path) -> Option<String> {
    if !text.contains(file.file_name()?.to_str()?) {
        return None;
    }
    let relatives = file
        .ancestors()
        .skip(1)
        .filter_map(|dir| file.strip_prefix(dir).ok());
    std::iter::once(file).chain(relatives).find_map(|path| {
        let name = path.to_str()?;
        let visible = if cfg!(windows) {
            name.replace('\\', "/")
        } else {
            name.to_owned()
        };
        [
            code_path(name),
            format!("@{visible}"),
            format!("@\"{visible}\""),
        ]
        .into_iter()
        .find(|r| included(text, r))
    })
}

impl Draft {
    pub(crate) fn active_references(&self) -> impl Iterator<Item = &(String, PathBuf)> {
        self.references
            .iter()
            .filter(|(reference, _)| included(&self.text, reference))
    }

    // Visible, editable references. The CLI sees exactly the text the user
    // approves, with no hidden file contents or routing instructions.
    pub fn mention(&mut self, path: &Path, roots: &[PathBuf]) -> Result<()> {
        let path = normalise(path)?;
        let name = name_in(&path, roots)?;
        self.add_reference(code_path(&name), path);
        Ok(())
    }

    pub(crate) fn add_reference(&mut self, reference: String, path: PathBuf) {
        if !self.text.is_empty() && !self.text.ends_with(char::is_whitespace) {
            self.text.push(' ');
        }
        self.text.push_str(&reference);
        self.text.push(' ');
        self.references.push((reference, path));
    }

    pub fn inputs(&self) -> Vec<PathBuf> {
        let mut files = self.images.clone();
        for (_, path) in self.active_references() {
            if !files.contains(path) {
                files.push(path.clone());
            }
        }
        files
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn referencing_the_working_folder_inserts_a_visible_path() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let roots = folders(&[dir.path().to_owned()])?;
        let mut draft = Draft {
            text: "Review".into(),
            ..Draft::default()
        };
        draft.mention(dir.path(), &roots)?;
        assert_eq!(draft.text, "Review `.` ");
        assert_eq!(draft.inputs(), roots);
        draft.text = "Review".into();
        assert!(draft.inputs().is_empty());
        // A file in another folder is named with that folder.
        let other = tempfile::tempdir()?;
        let file = other.path().join("cart.rs");
        std::fs::write(&file, "")?;
        let roots = folders(&[dir.path().to_owned(), other.path().to_owned()])?;
        draft.mention(&file, &roots)?;
        let name = roots[1].file_name().unwrap().to_str().unwrap();
        let path = Path::new(name).join("cart.rs");
        assert_eq!(draft.text, format!("Review `{}` ", path.display()));
        assert!(draft.mention(&file, &roots[..1]).is_err());
        Ok(())
    }

    #[test]
    fn attaching_a_file_with_backticks_cannot_invite_another_account() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let roots = folders(&[dir.path().to_owned()])?;
        let mut s = Session::new(roots, Route::Single(Provider::Claude));
        for name in ["notes` @Codex draft.md", "notes`` @Codex draft.md"] {
            let file = s.folders[0].join(name);
            std::fs::write(&file, "")?;
            s.draft = Draft::default();
            s.draft.mention(&file, &s.folders)?;
            let draft = s.chat_draft(&s.order);
            assert!(draft.peer.is_none(), "{}", draft.text);
            assert_eq!(named(&draft.text, &file), Some(code_path(name)));
            assert_eq!(draft.inputs(), [file]);
            s.draft.text.push_str("Ask @Codex too.");
            assert_eq!(
                s.chat_draft(&s.order).peer.map(|(p, _)| p),
                Some(Provider::Codex)
            );
        }
        Ok(())
    }

    #[test]
    fn restored_references_require_the_whole_path() {
        let file = Path::new("root").join("api@v1").join("totals.pdf");
        let path = "@api@v1/totals.pdf";
        assert_eq!(named(&format!("Read {path}."), &file), Some(path.into()));
        assert!(named(&format!("Read {path}.bak"), &file).is_none());
        assert!(named("Read someone@totals.pdf", &file).is_none());
        assert!(named("Read @other/totals.pdf", &file).is_none());
    }

    #[cfg(windows)]
    #[test]
    fn referencing_a_second_drive_preserves_the_drive_letter() -> Result<()> {
        let roots = [PathBuf::from("C:\\work"), PathBuf::from("D:\\")];
        assert_eq!(name_in(Path::new("D:\\plan.txt"), &roots)?, "D:\\plan.txt");
        Ok(())
    }
}
