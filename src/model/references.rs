//! Editable file references shared by the composer, history and document conversion.
use super::*;
use std::{borrow::Cow, ops::Range};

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

/// A path as people see and type it, with the same separator on every system.
pub(crate) fn display_path(path: &Path) -> Cow<'_, str> {
    let text = path.to_string_lossy();
    if cfg!(windows) {
        text.replace('\\', "/").into()
    } else {
        text
    }
}

pub(crate) fn at_name<'a>(path: &'a Path, roots: &[PathBuf]) -> Option<Cow<'a, str>> {
    let (n, relative) = roots
        .iter()
        .enumerate()
        .find_map(|(i, r)| path.strip_prefix(r).ok().map(|p| (i, p)))?;
    let display = display_path(if n == 0 { relative } else { path });
    (!display.contains(['\n', '\r', '"'])).then_some(display)
}

pub(crate) fn at_reference(path: &Path, roots: &[PathBuf]) -> Option<String> {
    let display = at_name(path, roots)?;
    let word = format!("@{display}");
    Some(
        if display.contains(char::is_whitespace)
            || display.contains('`')
            || addressed(&word).is_some()
            || BOTH
                .into_iter()
                .any(|p| crate::coordination::mentions(&word, p))
        {
            format!("@\"{display}\"")
        } else {
            word
        },
    )
}

// An edited @report.pdf.bak no longer names @report.pdf. Backtick paths
// have their own end delimiter and can be followed by other text.
fn occurrences<'a>(text: &'a str, reference: &'a str) -> impl Iterator<Item = Range<usize>> + 'a {
    text.match_indices(reference).filter_map(move |(start, _)| {
        let end = start + reference.len();
        if reference.starts_with('@') {
            let before = text[..start].chars().next_back();
            let after = text[end..].trim_start_matches(['.', ',', ':', ';', '!', '?', ')', ']']);
            if !before.is_none_or(char::is_whitespace)
                || !after.chars().next().is_none_or(char::is_whitespace)
            {
                return None;
            }
        }
        (end > start).then_some(start..end)
    })
}

fn included(text: &str, reference: &str) -> bool {
    occurrences(text, reference).next().is_some()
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
        let visible = display_path(path);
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

    // A worktree can have a different parent and a different name. Render
    // the whole reference using the same rules as the original picker.
    pub(crate) fn remap_references(
        &mut self,
        roots: &[PathBuf],
        moved: impl Fn(&Path) -> Option<PathBuf>,
    ) {
        let mut edits = Vec::new();
        for (index, (reference, path)) in self.references.iter_mut().enumerate() {
            let Some(target) = moved(path) else { continue };
            let absolute = || code_path(&target.to_string_lossy());
            let updated = if reference.starts_with('@') {
                at_reference(&target, roots).unwrap_or_else(absolute)
            } else if reference.starts_with('`') {
                if *reference == code_path(&path.to_string_lossy()) {
                    absolute()
                } else {
                    name_in(&target, roots).map_or_else(|_| absolute(), |name| code_path(&name))
                }
            } else {
                // Older saved drafts can have plain, user-written labels.
                reference.clone()
            };
            *path = target;
            if *reference != updated {
                edits.extend(occurrences(&self.text, reference).map(|range| (range, index)));
                *reference = updated;
            }
        }
        // All offsets refer to the original draft. A new path must not be
        // edited again if it happens to contain another old reference.
        if edits.is_empty() {
            return;
        }
        edits.sort_by_key(|(range, _)| (range.start, std::cmp::Reverse(range.end)));
        let text = std::mem::take(&mut self.text);
        let mut end = 0;
        for (range, index) in edits {
            if range.start < end {
                continue;
            }
            self.text.push_str(&text[end..range.start]);
            self.text.push_str(&self.references[index].0);
            end = range.end;
        }
        self.text.push_str(&text[end..]);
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
        self.track_reference(reference, path);
    }

    pub(crate) fn track_reference(&mut self, reference: String, path: PathBuf) {
        let pair = (reference, path);
        if !self.references.contains(&pair) {
            self.references.push(pair);
        }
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
