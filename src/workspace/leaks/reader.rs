//! Read commit messages, paths and hunks from Git's combined diffs.
use super::{Leak, Part, Text};
use crate::{
    provider::interaction::visible,
    secrets::{self, Fine, scan},
    workspace::history,
};
use anyhow::{Context, Result, ensure};
use std::{collections::VecDeque, io::BufRead};

/// Goes through what `git log -p` prints. The numbers in front of each part say how many lines
/// follow, so no line of a file can pass for something else.
#[derive(Default)]
pub(super) struct Reader {
    fine: Fine,
    commit: String,
    file: String,
    new: bool,
    /// The lines that the commit adds to this file, and where each is.
    text: Vec<u8>,
    lines: Vec<usize>,
    /// The first line of a private key that was there before, right above an added line.
    edge: Option<(Vec<u8>, usize)>,
    /// Whether that key can go on.
    open: bool,
    /// The end of a line that was there before, right above an added line, when it names a secret.
    above: Option<(Vec<u8>, usize)>,
    /// The earlier name of a file that only moved.
    from: String,
    found: VecDeque<Part>,
    line: Vec<u8>,
}

/// More of one file at a time would take too much memory.
const PIECE: usize = 32 * 1024 * 1024;

impl Reader {
    pub(super) fn new(fine: &Fine) -> Self {
        Self {
            fine: fine.clone(),
            ..Self::default()
        }
    }

    pub(super) fn next(&mut self, out: &mut dyn BufRead) -> Result<Option<Part>> {
        loop {
            if let Some(part) = self.found.pop_front() {
                return Ok(Some(part));
            }
            match out.fill_buf()?.first() {
                None if self.text.is_empty() => return Ok(None),
                None => self.scan(),
                Some(0) => self.message(out)?,
                Some(_) => self.header(out)?,
            }
        }
    }

    /// Looks through what there is of the last file.
    fn scan(&mut self) {
        if self.text.is_empty() {
            return;
        }
        let mut finds = scan::file(&self.file, &self.text);
        for find in &mut finds {
            find.line = self.lines[find.line - 1];
        }
        finds.extend(scan::name(&self.file, self.new, &self.text));
        let file = Text::File(self.file.clone());
        self.found(finds, file);
        self.new = false;
        self.text.clear();
        self.lines.clear();
    }

    fn found(&mut self, finds: Vec<scan::Find>, text: Text) {
        let finds = finds.into_iter().filter(|find| !self.fine.has(find.id));
        let leaks = finds.map(|find| Leak {
            commit: self.commit.clone(),
            text: text.clone(),
            line: find.line,
            kind: find.kind,
            id: find.id,
        });
        self.found.extend(leaks.map(Part::Found));
    }

    fn message(&mut self, out: &mut dyn BufRead) -> Result<()> {
        if !self.text.is_empty() {
            self.scan();
            return Ok(());
        }
        let mut field = || -> Result<String> {
            let mut bytes = vec![];
            out.read_until(0, &mut bytes)?;
            ensure!(bytes.pop() == Some(0), "Git stopped.");
            Ok(String::from_utf8_lossy(&bytes).into_owned())
        };
        field()?;
        self.commit = field()?;
        ensure!(history::object_id(&self.commit), "Invalid Git log");
        self.found(secrets::text(&field()?, &self.fine), Text::Message);
        Ok(())
    }

    fn header(&mut self, out: &mut dyn BufRead) -> Result<()> {
        self.line(out)?;
        let named = |name| String::from_utf8_lossy(&unquoted(name)).into_owned();
        if self.line.starts_with(b"diff --") {
            self.scan();
            self.new = true;
            // Only a merge has the name here alone.
            let name = self.line.strip_prefix(b"diff --cc ");
            let name = name.or(self.line.strip_prefix(b"diff --combined "));
            self.file = name.map(named).unwrap_or_default();
        } else if let Some(name) = self.line.strip_prefix(b"rename from ") {
            self.from = named(name);
        } else if let Some(name) = self.line.strip_prefix(b"rename to ") {
            let file = named(name);
            if scan::renamed(&self.from, &file) {
                let part = Part::Moved(self.commit.clone(), file);
                self.found.push_back(part);
            }
        } else if let Some(name) = self.line.strip_prefix(b"--- ") {
            // A merge has one of these for each parent.
            self.new &= name == b"/dev/null";
        } else if let Some(name) = self.line.strip_prefix(b"+++ ") {
            // Git ends a name with a space in it by a tab.
            let name = name.strip_suffix(b"\t").unwrap_or(name);
            let name = named(name);
            self.file = name.strip_prefix("b/").unwrap_or(&name).into();
        } else if self.line.starts_with(b"@@") {
            self.lines(out)?;
        } else if let Some(row) = self.line.strip_prefix(b"::") {
            // Of a merge: one letter and then one name for each parent, and the new name. A side
            // can have moved the file, while the other one changed it.
            let mut row = row.split(|b| *b == b'\t');
            let how = row.next().and_then(|row| row.rsplit(|b| *b == b' ').next());
            let mut names: Vec<_> = row.map(named).collect();
            let file = names.pop().unwrap_or_default();
            let mut sides = how.unwrap_or_default().iter().zip(&names);
            if sides.any(|(how, from)| *how == b'R' && scan::renamed(from, &file)) {
                let part = Part::Moved(self.commit.clone(), file);
                self.found.push_back(part);
            }
        } else if self.line.starts_with(b"Binary files ") {
            // The other commits are still read.
            let file = visible(&self.file, &[]);
            let commit = &self.commit[..7];
            self.found.push_back(Part::Hidden(format!(
                "Commit {commit}: Git does not show what this merge changes in {file}."
            )));
        }
        Ok(())
    }

    fn line(&mut self, out: &mut dyn BufRead) -> Result<()> {
        self.line.clear();
        out.read_until(b'\n', &mut self.line)?;
        ensure!(self.line.pop() == Some(b'\n'), "Git stopped.");
        Ok(())
    }

    /// Keeps the added lines of one part. With several parents each has a column.
    fn lines(&mut self, out: &mut dyn BufRead) -> Result<()> {
        let head = String::from_utf8_lossy(&self.line).into_owned();
        let parents = head.bytes().take_while(|b| *b == b'@').count() - 1;
        let sides = head[parents + 1..].split(' ').skip(1).take(parents + 1);
        let sides = sides.map(|side| {
            let (at, n) = side[1..].split_once(',').unwrap_or((&side[1..], "1"));
            Some((at.parse().ok()?, n.parse().ok()?))
        });
        let sides: Option<Vec<(usize, usize)>> = sides.collect();
        let mut sides = sides.context("Invalid Git patch")?;
        let (mut at, mut left) = sides.pop().context("Invalid Git patch")?;
        while left > 0 || sides.iter().any(|(_, n)| *n > 0) {
            if self.text.len() > PIECE {
                self.scan();
            }
            self.line(out)?;
            if self.line.starts_with(b"\\") {
                // "No newline at end of file"
                continue;
            }
            ensure!(self.line.len() >= parents, "Invalid Git patch");
            let (marks, text) = self.line.split_at(parents);
            let gone = marks.contains(&b'-');
            for (mark, (_, n)) in marks.iter().zip(&mut sides) {
                if *mark == if gone { b'-' } else { b' ' } {
                    *n = n.checked_sub(1).context("Invalid Git patch")?;
                }
            }
            if gone {
                continue;
            }
            left = left.checked_sub(1).context("Invalid Git patch")?;
            if marks.iter().all(|mark| *mark == b'+') {
                if let Some((edge, at)) = self.edge.take() {
                    self.text.extend(edge);
                    self.text.push(b'\n');
                    self.lines.push(at);
                    self.open = true;
                }
                if let Some((name, at)) = self.above.take() {
                    self.text.extend(name);
                    self.text.push(b'\n');
                    self.lines.push(at);
                }
                narrow(text, &mut self.text);
                self.text.push(b'\n');
                self.lines.push(at);
            } else {
                self.above = scan::above(text).map(|name| (name.into(), at));
                if let Some((begins, edge)) = scan::edge(text) {
                    self.edge = begins.then(|| (edge.into(), at));
                    self.close(at);
                }
            }
            at += 1;
        }
        (self.edge, self.above) = (None, None);
        self.close(at);
        Ok(())
    }

    /// What is added further down is not part of that key.
    fn close(&mut self, at: usize) {
        if std::mem::take(&mut self.open) {
            self.text.extend(b"-----\n");
            self.lines.push(at);
        }
    }
}

/// Adds a line without its zero bytes. Those inside the characters of a Windows text go, and
/// others stand between two texts of a program. After one with two bytes for each character there
/// are three, as inside one with four.
fn narrow(line: &[u8], out: &mut Vec<u8>) {
    if !line.contains(&0) {
        out.extend(line);
        return;
    }
    let mut rest = line.strip_prefix(b"\xff\xfe").unwrap_or(line);
    let (mut last, mut gap) = (0, 0);
    while !rest.is_empty() {
        let zeros = rest.iter().take_while(|b| **b == 0).count();
        rest = &rest[zeros..];
        let next = rest.iter().take_while(|b| **b != 0).count();
        let after = rest[next..].iter().take_while(|b| **b == 0).count();
        let wide = zeros == 1 || zeros == 3 && (gap == 3 || gap == 0 && after == 3);
        let joined = last == 1 && next == 1 && wide;
        if last > 0 && next > 0 && !joined {
            out.push(b' ');
        }
        gap = if joined { zeros } else { 0 };
        out.extend(&rest[..next]);
        rest = &rest[next..];
        last = next;
    }
}

/// Git writes a name with a quote, a backslash or a control character like a string in C.
fn unquoted(name: &[u8]) -> Vec<u8> {
    let inner = name.strip_prefix(b"\"").and_then(|n| n.strip_suffix(b"\""));
    let Some(mut rest) = inner else {
        return name.into();
    };
    let mut out = vec![];
    while let [first, more @ ..] = rest {
        rest = more;
        if *first != b'\\' {
            out.push(*first);
            continue;
        }
        let digits = more
            .iter()
            .take(3)
            .take_while(|b| (b'0'..=b'7').contains(b));
        let digits = digits.count();
        if digits == 3 {
            let byte = more[..3]
                .iter()
                .fold(0u32, |n, b| n * 8 + u32::from(b - b'0'));
            out.push(byte as u8);
            rest = &more[3..];
        } else if let [code, more @ ..] = more {
            out.push(match code {
                b'n' => b'\n',
                b't' => b'\t',
                b'r' => b'\r',
                other => *other,
            });
            rest = more;
        }
    }
    out
}
