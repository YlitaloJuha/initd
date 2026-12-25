//! Comments on lines of a diff, and finding those lines again once the file has changed.
use crate::{
    coordination::cut,
    workspace::patch::{self, Row},
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

/// How many comments a chat can hold, and how long each of them, its quote and all of them
/// together can be. A message with all of them always fits.
pub const COMMENTS: usize = 50;
pub const TEXT: usize = 4 * 1024;
const QUOTE: usize = 2 * 1024;
const MESSAGE: usize = 128 * 1024;
/// How many lines one comment can be about.
pub const ROWS: usize = 1000;
/// How many lines around the chosen ones tell equal places apart.
const AROUND: usize = 3;

/// Which diff a comment is on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Source {
    /// Uncommitted changes, compared with this commit.
    Working { base: String },
}

/// One file in one diff.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Subject {
    /// The repository.
    pub root: PathBuf,
    /// The path in it, with slashes.
    pub file: String,
    pub source: Source,
}

impl Subject {
    /// Whether both are in the same diff. Uncommitted changes stay the same after a commit.
    pub fn beside(&self, other: &Self) -> bool {
        self.root == other.root
            && match (&self.source, &other.source) {
                (Source::Working { .. }, Source::Working { .. }) => true,
            }
    }

    pub fn same(&self, other: &Self) -> bool {
        self.file == other.file && self.beside(other)
    }
}

/// The first and the last line number, before and after the change.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Lines {
    pub old: Option<(u32, u32)>,
    pub new: Option<(u32, u32)>,
}

impl Lines {
    pub fn of(rows: &[Row]) -> Self {
        let range = |side: fn(&Row) -> Option<u32>| {
            let first = rows.iter().find_map(side)?;
            Some((first, rows.iter().rev().find_map(side)?))
        };
        Self {
            old: range(|r| r.old),
            new: range(|r| r.new),
        }
    }

    /// The last of these rows in a diff that has all of them.
    pub fn end(&self, rows: &[Row]) -> Option<usize> {
        let last = |row: &Row| {
            self.new.is_some_and(|(_, n)| row.new == Some(n))
                || self.old.is_some_and(|(_, n)| row.old == Some(n))
        };
        rows.iter().rposition(last)
    }

    /// Such as “line 4” or “lines 4 to 6 before the change”.
    pub fn name(&self) -> String {
        let (range, side) = match (self.new, self.old) {
            (Some(new), _) => (new, ""),
            (None, Some(old)) => (old, " before the change"),
            (None, None) => return "no line".into(),
        };
        match range {
            (a, b) if a == b => format!("line {a}{side}"),
            (a, b) => format!("lines {a} to {b}{side}"),
        }
    }
}

/// The chosen lines without their text, to find them again.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Block {
    rows: usize,
    first: u64,
    /// All lines with and without their signs.
    signed: u64,
    plain: u64,
    /// Whether some of them are removed or added.
    removed: bool,
    added: bool,
    /// The lines of the new file around them, the nearest first.
    before: Vec<u64>,
    after: Vec<u64>,
}

/// Where the lines of a comment are now.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Place {
    /// In the diff.
    Shown,
    /// No longer in the diff, because they were committed.
    Committed,
    /// Only in the file, which has no changes there any more.
    Unchanged,
    /// Nowhere, or in several places that look the same.
    Changed,
}

impl Place {
    pub fn note(self) -> Option<&'static str> {
        match self {
            Self::Shown => None,
            Self::Committed => Some("Committed since you wrote this"),
            Self::Unchanged => Some("No longer part of a change"),
            Self::Changed => Some("These lines have changed"),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Comment {
    pub id: u64,
    pub subject: Subject,
    block: Block,
    pub lines: Lines,
    pub place: Place,
    /// The start of the chosen lines, with hidden characters written out.
    pub quote: String,
    pub text: String,
    /// Whether the person saw that the lines have changed.
    #[serde(default)]
    pub warned: bool,
}

/// Where the lines of one comment were found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Found {
    pub id: u64,
    pub place: Place,
    pub lines: Option<Lines>,
}

fn short(hash: Sha256) -> u64 {
    let bytes = hash.finalize();
    u64::from_be_bytes(bytes[..8].try_into().unwrap())
}

/// Tells lines apart without keeping their text.
pub fn key(line: &str) -> u64 {
    short(Sha256::new_with_prefix(line))
}

fn sign(row: &Row) -> u8 {
    match (row.old, row.new) {
        (_, None) => b'-',
        (None, _) => b'+',
        _ => b' ',
    }
}

fn signed(rows: &[Row], keys: &[u64]) -> u64 {
    let mut hash = Sha256::new();
    for (row, key) in rows.iter().zip(keys) {
        hash.update([sign(row)]);
        hash.update(key.to_be_bytes());
    }
    short(hash)
}

fn plain(keys: &[u64]) -> u64 {
    let mut hash = Sha256::new();
    for key in keys {
        hash.update(key.to_be_bytes());
    }
    short(hash)
}

/// The lines of the new file next to a place in a diff, as far as the diff shows them.
fn around<'a>(rows: impl Iterator<Item = &'a Row>) -> Vec<u64> {
    rows.take_while(|r| r.numbered() || r.text.starts_with('\\'))
        .filter(|r| r.new.is_some())
        .take(AROUND)
        .map(Row::key)
        .collect()
}

/// How many lines around a place are the same in this order, and out of how many. A new line
/// between them does not hide the others.
fn alike(kept: &[u64], here: &[u64]) -> (usize, usize) {
    let mut rest = here.iter();
    let same = kept.iter().filter(|key| {
        let mut ahead = rest.clone();
        let found = ahead.any(|k| k == *key);
        if found {
            rest = ahead;
        }
        found
    });
    let same = same.count();
    (same, kept.len().min(here.len()))
}

/// The best place, if no other is as good. Among equal ones, the lines have not moved.
fn clear(places: &[(usize, usize)], still: impl Fn(usize) -> bool) -> Option<usize> {
    let best = places.iter().map(|p| p.1).max()?;
    let mut best = places.iter().filter(|p| p.1 == best).map(|p| p.0);
    let first = best.next()?;
    let mut rest = best.peekable();
    if rest.peek().is_none() {
        return Some(first);
    }
    std::iter::once(first).chain(rest).find(|&n| still(n))
}

impl Block {
    fn new(rows: &[Row], from: usize, to: usize) -> Self {
        let chosen = &rows[from..=to];
        let keys: Vec<_> = chosen.iter().map(Row::key).collect();
        Self {
            rows: chosen.len(),
            first: keys[0],
            signed: signed(chosen, &keys),
            plain: plain(&keys),
            removed: chosen.iter().any(|r| r.new.is_none()),
            added: chosen.iter().any(|r| r.old.is_none()),
            before: around(rows[..from].iter().rev()),
            after: around(rows[to + 1..].iter()),
        }
    }

    /// Whether enough of the lines around a place are the same, and how many.
    fn score(&self, [before, after]: [(usize, usize); 2]) -> Option<usize> {
        let (same, of) = (before.0 + after.0, before.1 + after.1);
        let alone = self.before.is_empty() && self.after.is_empty();
        (same * 2 >= of && (of > 0 || alone)).then_some(same)
    }

    /// The first row of these lines in a diff.
    fn in_diff(&self, rows: &[Row], keys: &[u64], lines: &Lines) -> Option<usize> {
        let mut places = vec![];
        for (n, _) in keys.iter().enumerate().filter(|(_, k)| **k == self.first) {
            let Some(here) = rows.get(n..n + self.rows) else {
                break;
            };
            if !here.iter().all(Row::numbered)
                || signed(here, &keys[n..n + self.rows]) != self.signed
            {
                continue;
            }
            let before = alike(&self.before, &around(rows[..n].iter().rev()));
            let after = alike(&self.after, &around(rows[n + self.rows..].iter()));
            places.extend(self.score([before, after]).map(|score| (n, score)));
        }
        clear(&places, |n| Lines::of(&rows[n..n + self.rows]) == *lines)
    }

    /// The first of these lines in the file, counted from zero.
    fn in_file(&self, keys: &[u64], lines: &Lines) -> Option<usize> {
        let mut places = vec![];
        for (n, _) in keys.iter().enumerate().filter(|(_, k)| **k == self.first) {
            let end = n + self.rows;
            let Some(here) = keys.get(n..end) else { break };
            if plain(here) != self.plain {
                continue;
            }
            // The whole file is here, so a line that is missing counts as another one.
            let before: Vec<_> = keys[..n].iter().rev().take(AROUND).copied().collect();
            let before = (alike(&self.before, &before).0, self.before.len());
            let after = (
                alike(&self.after, &keys[end..keys.len().min(end + AROUND)]).0,
                self.after.len(),
            );
            places.extend(self.score([before, after]).map(|score| (n, score)));
        }
        let still = |n| lines.new.is_some_and(|(first, _)| first as usize == n + 1);
        clear(&places, still)
    }
}

/// Characters that do not show, or that change how the text around them looks.
fn hidden(c: char) -> bool {
    matches!(c,
        '\u{ad}' | '\u{61c}' | '\u{180e}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}'
        | '\u{2060}'..='\u{206f}' | '\u{feff}' | '\u{e0000}'..='\u{e0fff}')
        || c.is_control() && c != '\t'
}

/// Writes hidden characters out, such as `<U+202E>`.
fn visible(line: &str) -> String {
    let mut text = String::new();
    for c in line.chars() {
        if hidden(c) {
            text += &format!("<U+{:04X}>", c as u32);
        } else {
            text.push(c);
        }
    }
    text
}

fn quote(rows: &[Row]) -> String {
    let mut text = String::new();
    for row in rows {
        let line = visible(&row.text);
        if text.len() + line.len() + 1 > QUOTE {
            let room = QUOTE - text.len();
            text += cut(&line, room);
            text.push('…');
            return text;
        }
        if !text.is_empty() {
            text.push('\n');
        }
        text += &line;
    }
    text
}

impl Comment {
    /// An empty comment on these rows, both included. They all have numbers.
    pub fn new(subject: Subject, rows: &[Row], from: usize, to: usize) -> Self {
        let chosen = &rows[from..=to];
        Self {
            id: uuid::Uuid::new_v4().as_u64_pair().0,
            subject,
            block: Block::new(rows, from, to),
            lines: Lines::of(chosen),
            place: Place::Shown,
            quote: quote(chosen),
            text: String::new(),
            warned: false,
        }
    }

    pub fn blank(&self) -> bool {
        self.text.trim().is_empty()
    }

    pub fn rows(&self) -> usize {
        self.block.rows
    }

    /// Takes over where its lines are now. Says whether that is news.
    pub fn moved(&mut self, found: &Found) -> bool {
        let lines = found.lines.unwrap_or(self.lines);
        let news = (self.place, self.lines) != (found.place, lines);
        (self.place, self.lines) = (found.place, lines);
        self.warned &= self.place == Place::Changed;
        news
    }

    /// Leaves out what is too much for this comment. `room` is what the others leave.
    pub fn trim(&mut self, room: usize) -> bool {
        let most = TEXT.min(room);
        let full = self.text.len() > most;
        if full {
            self.text = cut(&self.text, most).into();
        }
        full
    }

    /// The most that this comment adds to a message beside its own text.
    pub fn frame(&self) -> usize {
        let path = self.subject.root.as_os_str().len() + self.subject.file.len();
        path * 2 + self.quote.len() + 500
    }
}

/// How many bytes one more text can have, so that all comments fit in one message.
pub fn room<'a>(others: impl Iterator<Item = &'a Comment>) -> usize {
    MESSAGE.saturating_sub(others.map(|c| c.frame() + c.text.len()).sum::<usize>() + 1000)
}

/// Whether another comment can be added.
pub fn full(comments: &[Comment]) -> bool {
    comments.len() >= COMMENTS || room(comments.iter()) < QUOTE + 4000
}

/// Finds the lines of comments on one file with uncommitted changes. `rows` is its diff
/// with the commit `base`.
pub fn find(root: &Path, file: &str, base: &str, rows: &[Row], comments: &[Comment]) -> Vec<Found> {
    if comments.is_empty() {
        return vec![];
    }
    let keys: Vec<_> = rows.iter().map(Row::key).collect();
    let mut older: Vec<(String, Vec<Row>, Vec<u64>)> = vec![];
    let mut saved: Option<Vec<u64>> = None;
    let mut one = |c: &Comment| {
        let at = |rows: &[Row], n: usize| Some(Lines::of(&rows[n..n + c.block.rows]));
        if let Some(n) = c.block.in_diff(rows, &keys, &c.lines) {
            return (Place::Shown, at(rows, n));
        }
        let Source::Working { base: then } = &c.subject.source;
        if then != base && (c.block.removed || c.block.added) {
            if !older.iter().any(|(id, ..)| id == then) {
                // A commit that is gone shows nothing.
                let rows = patch::working(root, file, then).unwrap_or_default();
                let keys = rows.iter().map(Row::key).collect();
                older.push((then.clone(), rows, keys));
            }
            let (_, rows, keys) = older.iter().find(|(id, ..)| id == then).unwrap();
            if let Some(n) = c.block.in_diff(rows, keys, &c.lines) {
                return (Place::Committed, at(rows, n));
            }
        }
        if !c.block.removed {
            let saved = saved.get_or_insert_with(|| patch::saved(root, file));
            if let Some(n) = c.block.in_file(saved, &c.lines) {
                let first = n as u32 + 1;
                let last = first + c.block.rows as u32 - 1;
                let start = rows.iter().position(|r| r.new == Some(first));
                let here = start.and_then(|n| rows.get(n..n + c.block.rows));
                if let Some(here) = here.filter(|rows| rows.iter().all(|r| r.new.is_some())) {
                    return (Place::Shown, Some(Lines::of(here)));
                }
                let lines = Lines {
                    old: None,
                    new: Some((first, last)),
                };
                return (Place::Unchanged, Some(lines));
            }
        }
        (Place::Changed, None)
    };
    let found = comments.iter().map(|c| {
        let (place, lines) = one(c);
        Found {
            id: c.id,
            place,
            lines,
        }
    });
    found.collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace::fixture_git;
    use anyhow::Result;
    use std::fs;

    struct Repo {
        dir: tempfile::TempDir,
    }

    impl Repo {
        /// A repository with these lines of `a` committed.
        fn new(text: &str) -> Result<Self> {
            let repo = Self {
                dir: tempfile::tempdir()?,
            };
            repo.git(&["init", "-q", "-b", "main"])?;
            repo.git(&["config", "core.autocrlf", "false"])?;
            repo.write(text)?;
            repo.commit()?;
            Ok(repo)
        }
        fn git(&self, args: &[&str]) -> Result<String> {
            fixture_git(self.dir.path(), args)
        }
        fn write(&self, text: &str) -> Result<()> {
            Ok(fs::write(self.dir.path().join("a"), text)?)
        }
        fn commit(&self) -> Result<()> {
            self.git(&["add", "."])?;
            self.git(&["commit", "-qm", "step"])?;
            Ok(())
        }
        fn rows(&self) -> Result<(String, Vec<Row>)> {
            let base = patch::base(self.dir.path())?;
            let rows = patch::working(self.dir.path(), "a", &base)?;
            Ok((base, rows))
        }
        /// A comment on the rows from one with this text to another.
        fn comment(&self, from: &str, to: &str) -> Result<Comment> {
            let (base, rows) = self.rows()?;
            let row = |text| rows.iter().position(|r| r.text == text).unwrap();
            let subject = Subject {
                root: self.dir.path().into(),
                file: "a".into(),
                source: Source::Working { base },
            };
            Ok(Comment::new(subject, &rows, row(from), row(to)))
        }
        fn find(&self, c: &Comment) -> Result<(Place, Lines)> {
            let (base, rows) = self.rows()?;
            let found = find(self.dir.path(), "a", &base, &rows, std::slice::from_ref(c));
            let mut c = c.clone();
            c.moved(&found[0]);
            Ok((c.place, c.lines))
        }
    }

    fn lines(old: Option<(u32, u32)>, new: Option<(u32, u32)>) -> Lines {
        Lines { old, new }
    }

    /// `n` lines that differ, with some of them replaced.
    fn text(n: usize, edits: &[(usize, &str)]) -> String {
        let line = |i| {
            let edit = edits.iter().find(|(at, _)| *at == i);
            edit.map_or(format!("line {i}\n"), |(_, text)| (*text).into())
        };
        (1..=n).map(line).collect()
    }

    #[test]
    fn lines_are_found_where_they_moved_to() -> Result<()> {
        let repo = Repo::new(&text(40, &[]))?;
        repo.write(&text(40, &[(20, "twenty\nand more\n")]))?;
        let mixed = repo.comment("-line 20", "+and more")?;
        assert_eq!(mixed.lines, lines(Some((20, 20)), Some((20, 21))));
        let added = repo.comment("+and more", "+and more")?;
        let context = repo.comment(" line 18", " line 18")?;
        // Added above, and one of the lines around it edited.
        let edits = [
            (3, "3\n3\n3\n"),
            (19, "nineteen\n"),
            (20, "twenty\nand more\n"),
        ];
        repo.write(&text(40, &edits))?;
        let shown = |c: &Comment| repo.find(c).map(|(place, lines)| (place, lines.new));
        assert_eq!(shown(&added)?, (Place::Shown, Some((23, 23))));
        assert_eq!(shown(&context)?, (Place::Shown, Some((20, 20))));
        // Git now lists both removed lines before the added ones, so this is another block.
        assert_eq!(shown(&mixed)?.0, Place::Changed);

        repo.write(&text(40, &[(3, ""), (20, "twenty\nand more\n")]))?;
        assert_eq!(shown(&mixed)?, (Place::Shown, Some((19, 20))));
        repo.write(&text(40, &[(20, "twenty\nand less\n")]))?;
        assert_eq!(shown(&mixed)?, (Place::Changed, Some((20, 21))));
        assert_eq!(shown(&added)?.0, Place::Changed);
        assert_eq!(shown(&context)?.0, Place::Shown);
        repo.write(&text(40, &[]))?;
        assert_eq!(shown(&context)?, (Place::Unchanged, Some((18, 18))));
        fs::remove_file(repo.dir.path().join("a"))?;
        assert_eq!(shown(&added)?.0, Place::Changed);
        Ok(())
    }

    #[test]
    fn a_commit_does_not_lose_lines() -> Result<()> {
        let repo = Repo::new(&text(40, &[]))?;
        repo.write(&text(40, &[(20, "twenty\n"), (30, "")]))?;
        let comments = [
            repo.comment("-line 20", "+twenty")?,
            repo.comment("-line 30", "-line 30")?,
            repo.comment("+twenty", "+twenty")?,
            repo.comment(" line 19", " line 19")?,
        ];
        repo.commit()?;
        let places = || -> Result<Vec<_>> {
            let found = comments.iter().map(|c| repo.find(c).map(|f| f.0));
            found.collect()
        };
        use Place::*;
        assert_eq!(places()?, [Committed, Committed, Committed, Unchanged]);
        // An edit elsewhere moves them, and the numbers follow.
        repo.write(&text(40, &[(2, "2\n2\n"), (20, "twenty\n"), (30, "")]))?;
        assert_eq!(places()?, [Committed, Committed, Committed, Unchanged]);
        assert_eq!(repo.find(&comments[2])?.1.new, Some((21, 21)));
        repo.git(&["commit", "-qa", "--amend", "-m", "again"])?;
        assert_eq!(places()?, [Committed, Committed, Committed, Unchanged]);
        // Half of a mixed block is not enough.
        repo.write(&text(40, &[(20, "line 20\ntwenty\n"), (30, "")]))?;
        assert_eq!(places()?, [Changed, Committed, Committed, Shown]);

        // The commit it was compared with is gone.
        let mut gone = comments.clone();
        for c in &mut gone {
            c.subject.source = Source::Working {
                base: "1".repeat(40),
            };
        }
        repo.commit()?;
        let found = gone.iter().map(|c| repo.find(c).map(|f| f.0));
        let found = found.collect::<Result<Vec<_>>>()?;
        assert_eq!(found, [Changed, Changed, Unchanged, Unchanged]);
        Ok(())
    }

    #[test]
    fn equal_lines_are_told_apart_by_those_around_them() -> Result<()> {
        let one = "fn one() {\n    a();\n}\n\n";
        let two = "fn two() {\n    b();\n}\n\n";
        let repo = Repo::new("")?;
        repo.write(&format!("{one}{two}"))?;
        let (base, rows) = repo.rows()?;
        let end = rows.iter().rposition(|r| r.text == "+}").unwrap();
        let subject = Subject {
            root: repo.dir.path().into(),
            file: "a".into(),
            source: Source::Working { base },
        };
        let c = Comment::new(subject, &rows, end, end);
        assert_eq!(c.lines.new, Some((7, 7)));
        repo.write(&format!("// Start\n{one}{two}"))?;
        assert_eq!(repo.find(&c)?, (Place::Shown, lines(None, Some((8, 8)))));
        // Its function is gone. The other one is never taken for it.
        repo.write(one)?;
        assert_eq!(repo.find(&c)?.0, Place::Changed);
        // Two copies are as good as each other, unless one is still in its place.
        repo.write(&format!("{one}{two}{two}"))?;
        assert_eq!(repo.find(&c)?.1.new, Some((7, 7)));
        repo.write(&format!("// Start\n{one}{two}{one}{two}"))?;
        assert_eq!(repo.find(&c)?.0, Place::Changed);
        Ok(())
    }

    #[test]
    fn long_lines_and_long_quotes_are_found_too() -> Result<()> {
        let long = "x".repeat(5000);
        let repo = Repo::new("a\n")?;
        repo.write(&format!("a\n{long}\nb\n{}", text(300, &[])))?;
        let cut = format!("+{}…", "x".repeat(1999));
        let line = repo.comment(&cut, &cut)?;
        assert_eq!(line.quote, cut);
        let all = repo.comment("+line 1", "+line 300")?;
        assert!(all.quote.len() <= QUOTE + 3 && all.quote.ends_with('…'));
        repo.write(&format!("a\nnew\n{long}\nb\n{}", text(300, &[])))?;
        assert_eq!(repo.find(&line)?.1.new, Some((3, 3)));
        assert_eq!(repo.find(&all)?.1.new, Some((5, 304)));
        // The end of the line is not on the screen, but it counts.
        repo.write(&format!("a\n{long}y\nb\n{}", text(300, &[(299, "")])))?;
        assert_eq!(repo.find(&line)?.0, Place::Changed);
        assert_eq!(repo.find(&all)?.0, Place::Changed);
        Ok(())
    }

    #[test]
    fn a_quote_shows_what_is_hidden() {
        let row = |text: &str| {
            let mut row = Row::default();
            row.text = text.into();
            row
        };
        let rows = [
            row("+\tif admin\u{202e} { \u{200b}"),
            row("+ä 🦊\u{1b}[31m"),
        ];
        let expected = "+\tif admin<U+202E> { <U+200B>\n+ä 🦊<U+001B>[31m";
        assert_eq!(quote(&rows), expected);
    }
}
