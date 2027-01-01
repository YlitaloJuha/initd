//! Editable file references shared by the composer, history and document conversion.
use super::*;
use std::{
    borrow::Cow,
    cmp::Reverse,
    collections::{HashMap, HashSet},
    ops::Range,
};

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

/// How a prompt writes a file as code. `shop/plan.csv` can be in the first folder, or in another
/// one that is called "shop". Once one of the two has that name, the other gets its whole path.
fn code_name(path: &Path, roots: &[PathBuf], taken: impl Fn(&str) -> bool) -> Result<String> {
    let name = name_in(path, roots)?;
    let short = code_path(&name);
    if !taken(&short) {
        return Ok(short);
    }
    let end = if name.ends_with('/') { "/" } else { "" };
    Ok(code_path(&format!("{}{end}", path.display())))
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
    (!display.is_empty() && !display.contains(['\n', '\r', '"'])).then_some(display)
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

/// Letters that would make a word longer. From Thai on, most scripts put no space
/// between words, so theirs can follow a path at once.
fn joins(c: char) -> bool {
    let apart = c >= '\u{e00}' && !('\u{1e00}'..'\u{2000}').contains(&c);
    c.is_alphanumeric() && !apart
}

/// Whether what follows a path could still belong to its last name. A line number,
/// a heading or a bracket does not, and neither does the end of a sentence.
fn goes_on(reference: &str, after: &str) -> bool {
    if reference.ends_with('"') {
        return false;
    }
    // Finnish or German put an ending behind a hyphen, as in "main.rs-tiedosto". But
    // "report.docx-signed.pdf" is another file, and LICENSE-MIT can be one.
    if let Some(rest) = after.strip_prefix('-') {
        let part = |c: char| c.is_alphanumeric() || "-_~./".contains(c);
        let end = rest.find(|c| !part(c)).unwrap_or(rest.len());
        let word = rest[..end].trim_end_matches(['.', '/']);
        let name = Path::new(reference.trim_start_matches('@'));
        return word.contains(['.', '/']) || name.extension().is_none() && !word.is_empty();
    }
    if after.starts_with(|c| c == '#' || BRACKETS.iter().any(|(open, _)| *open == c)) {
        return renamed(Path::new(reference), after);
    }
    // "src/" is still the folder, and "src/main.rs" or "app/[id]" is something else.
    let (after, more) = match after.strip_prefix('/') {
        Some(inside) => (inside, "-_~@.[({"),
        None => (after, "-_~@\\/"),
    };
    // The full stop of "report.pdf." ends a sentence, that of "report.pdf.bak" does not.
    let next = after.trim_start_matches('.').chars().next();
    next.is_some_and(|c| joins(c) || more.contains(c))
}

const BRACKETS: [(char, char); 5] = [
    ('[', ']'),
    ('(', ')'),
    ('{', '}'),
    ('（', '）'),
    ('【', '】'),
];

/// Whether brackets or "#" lead to a folder or to another extension. "report.pdf[1].pdf" is
/// another file, but "cart.rs(12,5)", "data.json[0].name" and "guide.html#sec1.2" are not.
fn renamed(file: &Path, after: &str) -> bool {
    use crate::markitdown::{EXTENSIONS, extension};
    let mut rest = after;
    while let Some((_, close)) = BRACKETS.iter().find(|(open, _)| rest.starts_with(*open))
        && let Some((_, more)) = rest.split_once(*close)
    {
        rest = more;
    }
    let brackets = rest.len() < after.len();
    let rest = rest.trim_start_matches('#');
    let end = rest.find(|c| !joins(c) && !"-_~./".contains(c));
    let word = rest[..end.unwrap_or(rest.len())].trim_end_matches(['.', '/']);
    if word.contains('/') {
        return brackets;
    }
    let known = |part: &str| {
        let ext = part.split(['-', '_', '~']).next().unwrap_or_default();
        file.extension()
            .is_some_and(|own| own.eq_ignore_ascii_case(ext))
            || EXTENSIONS.contains(&ext.to_ascii_lowercase().as_str())
    };
    // The text of a document can be sent along, so there any extension will do.
    word.split('.').skip(1).any(known)
        || brackets && word.contains('.') && extension(file).is_some()
}

// An edited @report.pdf.bak no longer names @report.pdf. Backtick paths
// have their own end delimiter and can be followed by other text.
fn stands(text: &str, place: &Range<usize>) -> bool {
    let reference = &text[place.clone()];
    if reference.starts_with('@') {
        // It can stand in brackets or quotes, but not in the middle of an address.
        let before = text[..place.start].chars().next_back();
        let inside = |c: char| joins(c) || "._+%/\\@".contains(c);
        return !before.is_some_and(inside) && !goes_on(reference, &text[place.end..]);
    }
    !reference.is_empty()
}

fn included(text: &str, reference: &str) -> bool {
    text.match_indices(reference)
        .any(|(start, _)| stands(text, &(start..start + reference.len())))
}

/// Where a text holds these names, each with its number. The longest one counts, as "@report.pdf"
/// also begins "@report.pdf[1].pdf". Two files with the same name share its places.
fn places<'a>(text: &str, names: impl Iterator<Item = &'a String>) -> Vec<(Range<usize>, usize)> {
    let mut places: Vec<_> = names
        .enumerate()
        .flat_map(|(n, name)| {
            let places = text.match_indices(name.as_str());
            places.map(move |(start, _)| (start..start + name.len(), n))
        })
        .collect();
    places.sort_by_key(|(place, _)| (place.start, Reverse(place.end)));
    let mut last = 0..0;
    places.retain(|(place, _)| {
        let counts = place.start >= last.end || *place == last;
        if counts {
            last = place.clone();
        }
        counts && stands(text, place)
    });
    places
}

/// The files of a prompt that is drafted again, with what the text calls them. Each gets a name
/// of its own if the text has one for it.
pub(super) fn restored(text: &str, files: &[PathBuf], roots: &[PathBuf]) -> Vec<(String, PathBuf)> {
    let mut names: Vec<_> = files.iter().map(|f| spellings(text, f, roots)).collect();
    let held: HashSet<_> = places(text, names.iter().flatten().map(|(name, _)| name))
        .into_iter()
        .map(|(place, _)| &text[place])
        .collect();
    for names in &mut names {
        names.retain(|(name, _)| held.contains(name.as_str()));
    }
    // Without a name of its own, a file shares the likeliest one.
    let mut owners = HashMap::new();
    let shares: Vec<_> = (0..files.len())
        .map(|n| !claim(n, &names, &mut owners, &mut HashSet::new()))
        .collect();
    // One file can also be written in two ways.
    for (n, names) in names.iter().enumerate() {
        for (name, _) in names.iter().filter(|(_, sure)| *sure) {
            owners.entry(name).or_insert(n);
        }
    }
    let mut references = vec![];
    for (n, file) in files.iter().enumerate() {
        let shared = names[n].first().filter(|_| shares[n]);
        let own = (names[n].iter()).filter(|(name, _)| owners.get(name) == Some(&n));
        references.extend(
            own.chain(shared)
                .map(|(name, _)| (name.clone(), file.clone())),
        );
    }
    references
}

/// Finds a free name for a file. Another file makes room if the text has one more for it.
fn claim<'a>(
    n: usize,
    names: &'a [Vec<(String, bool)>],
    owners: &mut HashMap<&'a String, usize>,
    tried: &mut HashSet<&'a String>,
) -> bool {
    for (name, _) in &names[n] {
        if tried.insert(name)
            && owners
                .get(name)
                .copied()
                .is_none_or(|other| claim(other, names, owners, tried))
        {
            owners.insert(name, n);
            return true;
        }
    }
    false
}

/// What a text calls a file, and whether that can be no other one. The longest comes first, as
/// "README.md" can be another file than "docs/README.md". The end of a path only counts in a
/// text that has no name of the file itself.
fn spellings(text: &str, file: &Path, roots: &[PathBuf]) -> Vec<(String, bool)> {
    // Outside the first folder `shop/plan.csv` can also be a file that is still to be made there.
    let short = name_in(file, roots).ok().map(|name| {
        let sure = roots[0].join(&name) == file;
        (code_path(&name), sure)
    });
    let relatives: Vec<_> = file
        .ancestors()
        .skip(1)
        .filter_map(|dir| file.strip_prefix(dir).ok())
        .collect();
    let whole = at_reference(file, roots)
        .into_iter()
        .chain(written(text, file));
    let mut names: Vec<_> = whole.map(|name| (name, true)).chain(short).collect();
    if !names.iter().any(|(name, _)| included(text, name)) {
        for path in relatives.into_iter().rev() {
            names.extend(written(text, path).into_iter().map(|name| (name, false)));
        }
    }
    let mut seen = HashSet::new();
    names.retain(|(name, _)| included(text, name) && seen.insert(name.clone()));
    names
}

// Check the whole spelling, including any @ or backtick within the directory name.
fn written(text: &str, path: &Path) -> Vec<String> {
    let last = path.file_name().and_then(|name| name.to_str());
    if !last.is_some_and(|name| text.contains(name)) {
        return vec![];
    }
    let (name, visible) = (path.to_string_lossy(), display_path(path));
    // A folder is written with a slash at its end, or that of the system.
    let forms = ["", "/", std::path::MAIN_SEPARATOR_STR].map(|end| {
        [
            code_path(&format!("{name}{end}")),
            format!("@{visible}{end}"),
            format!("@\"{visible}{end}\""),
        ]
    });
    let held = |names: &[String; 3]| names.iter().any(|name| included(text, name));
    forms.into_iter().find(held).into_iter().flatten().collect()
}

impl Draft {
    pub(crate) fn active_references(&self) -> impl Iterator<Item = &(String, PathBuf)> {
        let held: HashSet<_> = places(&self.text, self.references.iter().map(|(name, _)| name))
            .into_iter()
            .map(|(place, _)| &self.text[place])
            .collect();
        (self.references.iter()).filter(move |(name, _)| held.contains(name.as_str()))
    }

    // A worktree can have a different parent and a different name. Render
    // the whole reference using the same rules as the original picker.
    pub(crate) fn remap_references(
        &mut self,
        roots: &[PathBuf],
        moved: impl Fn(&Path) -> Option<PathBuf>,
    ) {
        // All offsets refer to the original draft. A new path must not be
        // edited again if it happens to contain another old reference.
        let mut edits = places(&self.text, self.references.iter().map(|(name, _)| name));
        let old = self.references.clone();
        let targets: Vec<_> = old.iter().map(|(_, path)| moved(path)).collect();
        for (n, target) in targets.iter().enumerate() {
            let Some(target) = target else { continue };
            let (reference, path) = &old[n];
            // Another file can already have the name that this one would get.
            let taken = |name: &str| {
                name != reference
                    && (self.references.iter().zip(&targets)).any(|((other, path), to)| {
                        other == name && to.as_ref().unwrap_or(path) != target
                    })
            };
            let absolute = || code_path(&target.to_string_lossy());
            let updated = if reference.starts_with('@') {
                at_reference(target, roots).unwrap_or_else(absolute)
            } else if reference.starts_with('`') {
                if *reference == code_path(&path.to_string_lossy()) {
                    absolute()
                } else {
                    code_name(target, roots, taken).unwrap_or_else(|_| absolute())
                }
            } else {
                // Older saved drafts can have plain, user-written labels.
                reference.clone()
            };
            // Letters can follow the closing quote at once.
            let updated = match updated.strip_prefix('@') {
                Some(name) if reference.starts_with("@\"") && !name.starts_with('"') => {
                    format!("@\"{name}\"")
                }
                _ => updated,
            };
            self.references[n] = (updated, target.clone());
        }
        edits.retain(|(_, n)| self.references[*n].0 != old[*n].0);
        if edits.is_empty() {
            return;
        }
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
        let taken = |name: &str| self.references.iter().any(|(n, p)| n == name && *p != path);
        let name = code_name(&path, roots, taken)?;
        self.add_reference(name, path);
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
    fn named(text: &str, file: &Path) -> Option<String> {
        Some(spellings(text, file, &[]).into_iter().next()?.0)
    }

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
        // Another file can have the same name. An @ path has the same slashes everywhere.
        let docs = Path::new("root").join("docs").join("README.md");
        let top = Path::new("root").join("README.md");
        let system = |text: &str| text.replace('/', std::path::MAIN_SEPARATOR_STR);
        for (text, own) in [
            (
                system("Compare `README.md` with `docs/README.md`"),
                system("`docs/README.md`"),
            ),
            (
                "Copy `README.md` into @docs/README.md".into(),
                "@docs/README.md".into(),
            ),
        ] {
            assert_eq!(named(&text, &docs), Some(own));
            assert_eq!(named(&text, &top), Some("`README.md`".into()));
        }
        let folder = Path::new("root").join("my src");
        for text in ["`my src/`", "@\"my src/\""] {
            assert_eq!(
                named(&format!("Review {text} please"), &folder),
                Some(text.into())
            );
        }
    }

    #[test]
    fn a_prompt_drafted_again_keeps_its_files_apart_in_another_checkout() {
        let system = |text: &str| text.replace('/', std::path::MAIN_SEPARATOR_STR);
        let root = std::env::temp_dir().join("initd-none").join("shop");
        let other = root.with_file_name("review");
        let top = root.join("config.py");
        let inner = root.join("shop").join("config.py");
        let moved = |path: &Path| Some(other.join(path.strip_prefix(&root).ok()?));
        for text in [
            system("Compare `config.py` with `shop/config.py`"),
            system("Compare `shop/config.py` with `config.py`"),
            "Compare @config.py with @shop/config.py".into(),
            format!("Move @config.py to {}", system("`shop/config.py`")),
        ] {
            let roots = std::slice::from_ref(&root);
            let mut draft = Draft {
                text: text.clone(),
                references: restored(&text, &[top.clone(), inner.clone()], roots),
                ..Draft::default()
            };
            assert_eq!(draft.inputs(), [top.clone(), inner.clone()], "{text}");
            draft.remap_references(std::slice::from_ref(&other), moved);
            assert_eq!(draft.text, text);
            let after = [&top, &inner].map(|path| moved(path).unwrap());
            assert_eq!(draft.inputs(), after, "{text}");
        }
    }

    #[test]
    fn two_files_that_would_get_one_name_are_told_apart() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let base = normalise(dir.path())?;
        let work = base.join("work");
        let shop = base.join("other").join("shop");
        let review = base.join("linked").join("review");
        for folder in [&work.join("shop"), &work.join("review"), &shop, &review] {
            std::fs::create_dir_all(folder.join("plan.pdf"))?;
            std::fs::write(folder.join("plan.csv"), "")?;
        }
        let roots = [work.clone(), shop.clone()];
        let whole = |path: &Path| code_path(&path.to_string_lossy());
        let short = |name: &str| code_path(&name.replace('/', std::path::MAIN_SEPARATOR_STR));
        let first = work.join("shop").join("plan.csv");
        let second = shop.join("plan.csv");
        let mut draft = Draft::default();
        for file in [&first, &second, &second] {
            draft.mention(file, &roots)?;
        }
        let (a, b) = (short("shop/plan.csv"), whole(&second));
        assert_eq!(draft.text, format!("{a} {b} {b} "));
        for (text, left) in [(&a, &first), (&b, &second)] {
            draft.text = text.clone();
            assert_eq!(draft.documents(), std::slice::from_ref(left));
        }
        // A file that was removed does not come back with one that is added later.
        let mut draft = Draft::default();
        draft.mention(&first, &roots)?;
        draft.text.clear();
        draft.mention(&second, &roots)?;
        assert_eq!(draft.inputs(), std::slice::from_ref(&second));
        // A folder keeps its slash, as it is no document even with the name of one.
        for root in [work.join("shop"), shop.clone()] {
            draft.mention(&root.join("plan.pdf"), &roots)?;
        }
        assert_eq!(
            (draft.inputs().len(), draft.documents()),
            (3, vec![second.clone()])
        );

        // Another checkout can bring the name that the first folder already has.
        let kept = work.join("review").join("plan.csv");
        let mut draft = Draft::default();
        for file in [&kept, &second] {
            draft.mention(file, &roots)?;
        }
        let after = review.join("plan.csv");
        draft.remap_references(&[work, review], |path| {
            (*path == second).then(|| after.clone())
        });
        let (a, b) = (short("review/plan.csv"), whole(&after));
        assert_eq!(draft.text, format!("{a} {b} "));
        assert_eq!(draft.inputs(), [kept, after.clone()]);
        draft.text = b;
        assert_eq!(draft.inputs(), [after]);
        Ok(())
    }

    #[test]
    fn a_prompt_drafted_again_gives_each_file_a_name_of_its_own() {
        let system = |text: &str| text.replace('/', std::path::MAIN_SEPARATOR_STR);
        let base = std::env::temp_dir().join("initd-none");
        let roots = [base.join("work"), base.join("other").join("shop")];
        let first = roots[0].join("shop").join("plan.csv");
        let second = roots[1].join("plan.csv");
        let short = system("`shop/plan.csv`");
        let at = format!("@{}", display_path(&second));
        let whole = code_path(&second.to_string_lossy());
        let quoted = format!("@\"{}\"", display_path(&second));
        for (a, b) in [
            (&short, &at),
            (&short, &whole),
            (&short, &quoted),
            (&"@shop/plan.csv".to_owned(), &short),
        ] {
            for text in [format!("Compare {a} with {b}"), format!("{b}, then {a}.")] {
                for files in [[&first, &second], [&second, &first]] {
                    let mut draft = Draft {
                        text: text.clone(),
                        references: restored(&text, &files.map(Clone::clone), &roots),
                        ..Draft::default()
                    };
                    assert_eq!(draft.inputs(), files.map(Clone::clone), "{text}");
                    for (name, left) in [(a, &second), (b, &first)] {
                        draft.text = text.replace(name.as_str(), "it");
                        assert_eq!(draft.inputs(), std::slice::from_ref(left), "{text}");
                    }
                }
            }
        }
        // One file can have two names. The short one may be a file that is still to be made.
        let text = format!("Compare {at} with {whole}, then write {short}");
        let twice = restored(&text, std::slice::from_ref(&second), &roots);
        assert_eq!(
            twice,
            [&at, &whole].map(|name| (name.clone(), second.clone()))
        );
        // The start of a longer name is no name.
        let files = ["report.pdf", "report.pdf,v2.pdf"].map(|name| roots[1].join(name));
        let text = format!(
            "Compare {} with @{}",
            system("`shop/report.pdf`"),
            display_path(&files[1])
        );
        let draft = Draft {
            references: restored(&text, &files, &roots),
            text,
            ..Draft::default()
        };
        assert_eq!(draft.inputs(), files);
        // Two files can have been sent with the same one.
        let files = [first.clone(), second.clone()];
        let mut draft = Draft {
            text: short.clone(),
            references: restored(&short, &files, &roots),
            ..Draft::default()
        };
        assert_eq!(draft.inputs(), files);
        let after = base.join("linked").join("shop").join("plan.csv");
        let new = [roots[0].clone(), base.join("linked").join("shop")];
        draft.remap_references(&new, |path| (*path == second).then(|| after.clone()));
        assert_eq!((draft.inputs(), draft.text), (vec![first, after], short));
    }

    #[test]
    fn files_that_share_a_name_do_not_take_that_of_a_third() {
        let system = |text: &str| text.replace('/', std::path::MAIN_SEPARATOR_STR);
        let base = std::env::temp_dir().join("initd-none");
        let roots = ["proj", "a/web", "b/web"].map(|dir| base.join(system(dir)));
        let files = [1, 2, 0].map(|n: usize| roots[n].join("plan.csv"));
        let (web, own) = (system("`web/plan.csv`"), "`plan.csv`");
        // Older versions wrote the same name for both.
        let text = format!("Compare {web} {web} with {own}");
        let draft = |text: &str| Draft {
            text: text.into(),
            references: restored(&format!("Compare {web} {web} with {own}"), &files, &roots),
            ..Draft::default()
        };
        assert_eq!(draft(&text).inputs(), files);
        assert_eq!(draft(own).inputs(), files[2..]);
        assert_eq!(draft(&web).inputs(), files[..2]);
        let new = [roots[0].clone(), base.join("web-1"), base.join("web-2")];
        let mut draft = draft(&text);
        draft.remap_references(&new, |path| {
            (1..3).find_map(|n| Some(new[n].join(path.strip_prefix(&roots[n]).ok()?)))
        });
        assert!(
            draft.text.ends_with(&format!(" with {own}")),
            "{}",
            draft.text
        );
        assert!(draft.inputs().contains(&files[2]));
    }

    #[test]
    fn quotes_stay_around_a_path_that_no_longer_needs_them() {
        let dir = std::env::temp_dir().join("initd-none");
        let roots = |name: &str| [dir.join("notes"), dir.join(name)];
        let (old, new) = (roots("my app"), roots("my-app"));
        let file = old[1].join("main.rs");
        let name = at_reference(&file, &old).unwrap();
        let mut draft = Draft {
            text: format!("Avaa {name}n sisältö"),
            references: vec![(name, file)],
            ..Draft::default()
        };
        let after = new[1].join("main.rs");
        draft.remap_references(&new, |_| Some(after.clone()));
        let shown = display_path(&after).into_owned();
        assert_eq!(draft.text, format!("Avaa @\"{shown}\"n sisältö"));
        assert_eq!(draft.inputs(), [after]);
    }

    #[test]
    fn a_reference_counts_wherever_a_sentence_can_hold_it() {
        let path = PathBuf::from("cart.rs");
        let draft = |text: &str| Draft {
            text: text.into(),
            references: vec![("@src/cart.rs".into(), path.clone())],
            ..Draft::default()
        };
        for text in [
            "@src/cart.rs",
            "See @src/cart.rs:42 first",
            "See @src/cart.rs:42:7.",
            "See @src/cart.rs#L42",
            "See (@src/cart.rs), then stop",
            "See \"@src/cart.rs\"",
            "@src/cart.rs's total",
            "@src/cart.rs’s total",
            "Is it @src/cart.rs?",
            "Read @src/cart.rs...",
            "Files:@src/cart.rs,@src/b.rs",
            "@src/cart.rs(12,5): error",
            "@src/cart.rs#totals",
            "@src/cart.rs-tiedosto",
            "@src/cart.rs- fix it",
            "@src/cart.rs->@src/b.rs",
            "-@src/cart.rs",
            "@src/cart.rs를 고쳐줘",
            "请看@src/cart.rs的第三行。",
            "See @src/cart.rs(12,5).",
            "See @src/cart.rs[1], then stop",
            "[@src/cart.rs](https://example.com/a.rs)",
            "比较@src/cart.rs(12,5)和b.rs",
            "请看@src/cart.rs（第3行）。",
            "@src/cart.rs[0].name",
            "@src/cart.rs#sec1.2",
            "@src/cart.rs#/a/b.rs",
        ] {
            assert_eq!(draft(text).inputs(), std::slice::from_ref(&path), "{text}");
        }
        for text in [
            "@src/cart.rs.bak",
            "@src/cart.rs2",
            "@src/cart.rs/x",
            "@src/cart.rs/[id]",
            "@src/cart.rs/.env",
            "@src/cart.rsä",
            "@src/cart.rs-signed.pdf",
            "@src/cart.rs-snapshots/a.png",
            "@src/cart.rs[1].rs",
            "@src/cart.rs(1)(2).RS, then stop",
            "(@src/cart.rs{1}-final.pdf)",
            "@src/cart.rs（最終）.rs를 고쳐줘",
            "@src/cart.rs[id]/page.tsx",
            "@src/cart.rs#2.rs",
            "me@src/cart.rs",
            "lib/@src/cart.rs",
        ] {
            assert!(draft(text).inputs().is_empty(), "{text}");
        }
        for (name, text, counts) in [
            ("@.env", "Copy @.env-example", false),
            ("@.env", "Copy @.env- now", true),
            ("@LICENSE", "Read @LICENSE-MIT", false),
            ("@LICENSE", "Read @LICENSE->@NOTICE", true),
        ] {
            let mut draft = draft(text);
            draft.references[0].0 = name.into();
            assert_eq!(draft.inputs().len(), usize::from(counts), "{text}");
        }
        let mut quoted = draft("@\"my cart.rs\"를 and more");
        quoted.references[0].0 = "@\"my cart.rs\"".into();
        assert_eq!(quoted.inputs(), std::slice::from_ref(&path));
        // A folder can be written with the slash at its end.
        let mut folder = draft("Look in @src/ now");
        folder.references[0].0 = "@src".into();
        assert_eq!(folder.inputs(), [path]);
        for text in ["Look at @src/cart.rs", "Look at @src-old"] {
            folder.text = text.into();
            assert!(folder.inputs().is_empty(), "{text}");
        }
    }

    #[cfg(windows)]
    #[test]
    fn referencing_a_second_drive_preserves_the_drive_letter() -> Result<()> {
        let roots = [PathBuf::from("C:\\work"), PathBuf::from("D:\\")];
        assert_eq!(name_in(Path::new("D:\\plan.txt"), &roots)?, "D:\\plan.txt");
        // The folder itself is written with the separator of the system.
        let roots = [PathBuf::from("C:\\work"), PathBuf::from("C:\\shop")];
        let name = code_path(&name_in(&roots[1], &roots)?);
        assert_eq!(name, "`shop\\`");
        let text = format!("Review {name} please");
        assert_eq!(named(&text, &roots[1]), Some(name));
        Ok(())
    }
}
