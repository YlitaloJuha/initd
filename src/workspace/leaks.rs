//! Reads what commits add and looks for keys and passwords in it. Only added lines count, but
//! of every commit, also what a later one removed again. Nothing is downloaded for this.
use super::{history, own_git::OwnGit, process, trees};
use crate::{
    provider::interaction::visible,
    secrets::{self, Fine, Id, scan},
};
use anyhow::{Context, Result, ensure};
use std::{
    collections::{BTreeSet, HashMap, HashSet, VecDeque, hash_map::Entry},
    ffi::OsString,
    fs,
    io::{BufRead, Seek, Write},
    path::Path,
    process::{Command, Stdio},
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

/// Longer than this nobody waits for a push.
const LONGEST: Duration = Duration::from_secs(10 * 60);
/// And no longer than this only to leave out what is not new.
const LONGER: Duration = Duration::from_secs(60);

/// The text that something was found in.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Text {
    /// The path as Git has it.
    File(String),
    /// Of a commit.
    Message,
    /// Of a pull request.
    Title,
    Description,
}

/// Where something looks like a key or password.
#[derive(Clone, Debug)]
pub(crate) struct Leak {
    /// Empty for a text that is not in a commit.
    pub commit: String,
    pub text: Text,
    pub line: usize,
    pub kind: &'static str,
    pub id: Id,
}
impl Leak {
    /// The place for the person. Any character can be in a name.
    pub fn place(&self) -> String {
        match &self.text {
            Text::File(file) => format!("{}:{}", visible(file, &[]), self.line),
            Text::Message => format!("message, line {}", self.line),
            Text::Title => "title".into(),
            Text::Description => format!("description, line {}", self.line),
        }
    }
}

/// What the check has to say about some commits.
#[derive(Clone, Debug, Default)]
pub(crate) struct Report {
    pub leaks: Vec<Leak>,
    /// There are more than these.
    pub more: bool,
    /// What could not be checked, and why.
    pub unread: Vec<String>,
    /// The files of a commit that is about to be made, as one ID. Every other commit has another.
    pub tree: String,
}
impl Report {
    pub fn clear(&self) -> bool {
        self.leaks.is_empty() && self.unread.is_empty()
    }
    /// Leave out what the person has seen in another report. Nobody has seen what a list does not
    /// name, so without the rest of it only the same files count as seen.
    pub fn except(mut self, seen: &Self) -> Self {
        let place = |leak: &Leak| (leak.id, leak.text.clone());
        let known: HashSet<_> = seen.leaks.iter().map(place).collect();
        self.leaks.retain(|leak| !known.contains(&place(leak)));
        if self.tree == seen.tree {
            self.more &= !seen.more;
            if !seen.unread.is_empty() {
                self.unread.clear();
            }
        }
        self
    }
    /// The person says that this value is no secret.
    pub fn forget(&mut self, id: Id) {
        self.leaks.retain(|leak| leak.id != id);
    }
}

/// Reads these commits, given with the newest first and none after its parents. It fails only when
/// it is stopped. What it could not read is in the report, so that nothing passes for checked.
pub(crate) fn commits(
    root: &Path,
    ids: &[String],
    fine: &Fine,
    stop: &AtomicBool,
) -> Result<Report> {
    // Where something was added first is the commit to change.
    let ids: Vec<_> = ids.iter().rev().cloned().collect();
    check(root, &[], &ids, fine, stop)
}

/// Reads the title and description of a pull request.
pub(crate) fn request(title: &str, description: &str, fine: &Fine) -> Report {
    let mut finds = secrets::text(&format!("{title}\n{description}"), fine);
    let more = finds.len() > scan::MOST;
    finds.truncate(scan::MOST);
    let leaks = finds.into_iter().map(|find| {
        let (text, line) = match find.line {
            1 => (Text::Title, 1),
            line => (Text::Description, line - 1),
        };
        Leak {
            commit: String::new(),
            text,
            line,
            kind: find.kind,
            id: find.id,
        }
    });
    Report {
        leaks: leaks.collect(),
        more,
        ..Report::default()
    }
}

type Env = [(&'static str, OsString)];

/// How much of a file is the same when Git calls it moved.
const ALL: &str = "-M100%";
const HALF: &str = "-M50%";

fn check(root: &Path, env: &Env, ids: &[String], fine: &Fine, stop: &AtomicBool) -> Result<Report> {
    let mut report = whole(root, env, ids, fine, stop)?;
    // A file that moved and changed at once passes for a new one, with all that it had before.
    let file = |leak: &Leak| leak.text != Text::Message;
    let some = report.leaks.iter().filter(|leak| file(leak));
    let some: HashSet<_> = some.map(|leak| leak.commit.clone()).collect();
    if some.is_empty() || report.more {
        return Ok(report);
    }
    // To tell, Git compares files that a partial clone may not have. Then everything stays.
    let again: Vec<_> = ids
        .iter()
        .filter(|id| some.contains(*id))
        .cloned()
        .collect();
    let (until, mut near) = (Instant::now() + LONGER, Report::default());
    let done = read(root, env, &again, fine, HALF, until, stop, &mut near);
    ensure!(!stop.load(Ordering::Acquire), "Stopped.");
    // Beside an earlier file with zero bytes, Git does not show what a merge has.
    let hidden = |what| !report.unread.contains(what);
    if done.is_ok() && !near.more && !near.unread.iter().any(hidden) {
        report.leaks.retain(|leak| !file(leak));
        report.leaks.extend(near.leaks.into_iter().filter(file));
    }
    let at: HashMap<_, _> = ids.iter().zip(0..).collect();
    report
        .leaks
        .sort_by_key(|leak| at.get(&leak.commit).copied());
    Ok(report)
}

fn whole(root: &Path, env: &Env, ids: &[String], fine: &Fine, stop: &AtomicBool) -> Result<Report> {
    let mut report = Report::default();
    // Without a commit Git would read everything.
    if ids.is_empty() {
        return Ok(report);
    }
    let until = Instant::now() + LONGEST;
    let done = read(root, env, ids, fine, ALL, until, stop, &mut report);
    ensure!(!stop.load(Ordering::Acquire), "Stopped.");
    let Err(why) = done else {
        return Ok(report);
    };
    // Git stops at the first file that a partial clone does not have.
    let lacks = lacking(root, env, ids, stop).unwrap_or_default();
    ensure!(!stop.load(Ordering::Acquire), "Stopped.");
    let rest = ids.iter().filter(|id| !lacks.contains_key(*id));
    let rest: Vec<_> = rest.cloned().collect();
    let mut again = Report::default();
    if !lacks.is_empty()
        && (rest.is_empty() || read(root, env, &rest, fine, ALL, until, stop, &mut again).is_ok())
    {
        for (id, file) in ids.iter().filter_map(|id| lacks.get_key_value(id)) {
            let file = visible(file, &[]);
            again
                .unread
                .push(format!("Commit {}: {file} is not in this clone.", &id[..7]));
        }
        let how = "To download it, run git show with the ID of the commit in a terminal.";
        again.unread.push(how.into());
        let first = report.except(&again);
        again.leaks.extend(first.leaks);
        report = again;
    } else {
        let commits = crate::model::count(ids.len(), "commit");
        report.unread.push(format!(
            "Not all of {commits} could be read. {}",
            visible(&format!("{why:#}"), &[])
        ));
    }
    ensure!(!stop.load(Ordering::Acquire), "Stopped.");
    Ok(report)
}

fn log(root: &Path, env: &Env, ids: &[String], alike: &str) -> Result<(Command, Stdio)> {
    let mut list = tempfile::tempfile()?;
    for id in ids {
        ensure!(history::object_id(id), "Invalid commit ID");
        writeln!(list, "{id}")?;
    }
    list.rewind()?;
    let mut git = history::git(root)?;
    git.envs(env.iter().map(|(name, value)| (name, value)))
        .args(["-c", "core.quotePath=false"])
        .args(["-c", "log.showRoot=true"])
        .args(["-c", "diff.suppressBlankEmpty=false"])
        // With one file alone it would go on below the earlier name, and call nothing new.
        .args(["-c", "log.follow=false"])
        .args(["log", "--no-walk=unsorted", "--stdin"])
        .args(["--encoding=UTF-8", "--no-color", "--no-notes"])
        .args(["--no-show-signature", "--no-ext-diff", "--no-textconv"])
        // A merge has only what is in none of its parents. A file that only moved adds nothing.
        .args(["-c", alike, "--submodule=short"]);
    Ok((git, list.into()))
}

/// Something that the reader came across.
enum Part {
    Found(Leak),
    /// A commit and what of it Git does not show.
    Hidden(String),
    /// A commit and the new name of a file. Git shows nothing of a file that only moved.
    Moved(String, String),
    Failed(anyhow::Error),
}

#[allow(clippy::too_many_arguments)]
fn read(
    root: &Path,
    env: &Env,
    ids: &[String],
    fine: &Fine,
    alike: &str,
    until: Instant,
    stop: &AtomicBool,
    report: &mut Report,
) -> Result<()> {
    let at: HashMap<_, _> = ids.iter().zip(0..).collect();
    let at = |leak: &Leak| at.get(&leak.commit).copied();
    let mut seen = HashMap::new();
    let mut some = |ids: &[String], files: &[String], report: &mut Report| {
        let mut moved = vec![];
        // These are read as new ones, also when another of them is the earlier name.
        let alike = if files.is_empty() {
            alike
        } else {
            "--no-renames"
        };
        let (mut git, input) = log(root, env, ids, alike)?;
        // Without a line around each change, Git 2.54 can count wrong at the end of a merged
        // file. Three show where a private key begins whose other lines changed.
        // The raw rows name what a merge only moved, which has no patch, with its earlier names.
        git.args(["--format=%x00%H%x00%B%x00", "--raw", "-p"])
            .arg("--combined-all-paths")
            .args(["--unified=3", "--text"])
            .args([
                "--inter-hunk-context=0",
                "--src-prefix=a/",
                "--dst-prefix=b/",
            ]);
        if !files.is_empty() {
            let files = files.iter().map(|file| format!(":(top,literal){file}"));
            git.arg("--").args(files);
        }
        let mut reader = Reader {
            fine: fine.clone(),
            ..Reader::default()
        };
        let mut failed = None;
        let next = move |out: &mut dyn BufRead| match reader.next(out) {
            Ok(part) => part,
            Err(e) => Some(Part::Failed(e)),
        };
        let code = process::stream(&mut git, input, until, stop, next, |part| {
            match part {
                Part::Found(leak) => match seen.entry((leak.id, leak.text.clone())) {
                    // The same value again in a file is one thing to look at. Files that only
                    // moved come last, and one of them can have had it first.
                    Entry::Occupied(n) => {
                        let first: &mut Leak = &mut report.leaks[*n.get()];
                        if at(&leak) < at(first) {
                            *first = leak;
                        }
                    }
                    Entry::Vacant(_) if report.leaks.len() == scan::MOST => report.more = true,
                    Entry::Vacant(new) => {
                        new.insert(report.leaks.len());
                        report.leaks.push(leak);
                    }
                },
                Part::Hidden(what) => report.unread.push(what),
                Part::Moved(commit, file) => moved.push((commit, file)),
                Part::Failed(e) => failed = Some(e),
            }
            !report.more && failed.is_none()
        })?;
        match failed {
            Some(e) => Err(e),
            // Without a code there was more than enough.
            None => {
                ensure!(matches!(code, None | Some(0)), "Git stopped.");
                Ok(moved)
            }
        }
    };
    let moved = some(ids, &[], report)?;
    // Asked for by its new name alone, such a file is new to Git.
    for part in moved.chunks(100) {
        if report.more {
            break;
        }
        let (mut ids, mut files): (Vec<_>, Vec<_>) = part.iter().cloned().unzip();
        ids.dedup();
        files.sort();
        files.dedup();
        some(&ids, &files, report)?;
    }
    Ok(())
}

/// The commits that need a file which is not here, each with one of those files.
fn lacking(
    root: &Path,
    env: &Env,
    ids: &[String],
    stop: &AtomicBool,
) -> Result<HashMap<String, String>> {
    const MOST: usize = 256 * 1024 * 1024;
    let (mut git, input) = log(root, env, ids, ALL)?;
    git.args(["--format=%H", "--raw", "--no-abbrev"]);
    let rows = process::read_output(&mut git, 60, MOST, input, stop)?;
    let rows = String::from_utf8_lossy(&rows);
    let (mut commit, mut needs) = ("", vec![]);
    for row in rows.lines() {
        // One mode and ID for each side, then what happened to the file.
        let Some((sides, file)) = row.strip_prefix(':').and_then(|r| r.split_once('\t')) else {
            commit = if row.is_empty() { commit } else { row };
            continue;
        };
        let words: Vec<_> = sides.trim_start_matches(':').split(' ').collect();
        let (modes, blobs) = words.split_at(words.len() / 2);
        let blobs = modes.iter().zip(blobs);
        // A submodule has its commits elsewhere.
        let blobs = blobs.filter(|(mode, id)| **mode != "160000" && id.contains(|c| c != '0'));
        needs.extend(blobs.map(|(_, id)| (*id, commit, file)));
    }
    let mut list = tempfile::tempfile()?;
    for id in needs.iter().map(|need| need.0).collect::<BTreeSet<_>>() {
        writeln!(list, "{id}")?;
    }
    list.rewind()?;
    let mut git = history::git(root)?;
    git.envs(env.iter().map(|(name, value)| (name, value)))
        .args(["cat-file", "--batch-check", "--buffer"]);
    let found = process::read_output(&mut git, 60, MOST, list.into(), stop)?;
    let found = String::from_utf8_lossy(&found);
    let gone = found.lines().filter_map(|row| row.strip_suffix(" missing"));
    let gone: HashSet<_> = gone.collect();
    let needs = needs.iter().filter(|(id, ..)| gone.contains(id));
    let needs = needs.map(|(_, commit, file)| ((*commit).into(), (*file).into()));
    Ok(needs.collect())
}

/// Goes through what `git log -p` prints. The numbers in front of each part say how many lines
/// follow, so no line of a file can pass for something else.
#[derive(Default)]
struct Reader {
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
    fn next(&mut self, out: &mut dyn BufRead) -> Result<Option<Part>> {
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

/// Makes the commit in a place of its own, and reads that. The person's repository and its index
/// stay as they are. `files` is the option that names the files, and `message` the file with the text.
pub(super) fn planned(
    root: &Path,
    env: &Env,
    files: &str,
    message: &str,
    fine: &Fine,
    stop: &AtomicBool,
) -> Result<Report> {
    let temp = tempfile::tempdir()?;
    let objects = temp.path().join("objects");
    fs::create_dir(&objects)?;
    let mut about = trees::command(root)?;
    about.args(["rev-parse", "--path-format=absolute"]);
    let own = process::output(about.args(["--git-path", "objects"]), 10, 64 * 1024)?;
    let own = String::from_utf8(own)?;
    let own = own.trim_end_matches(['\r', '\n']);
    let quoted = own.replace('\\', r"\\").replace('"', "\\\"");
    let place = [
        ("GIT_INDEX_FILE", temp.path().join("index").into()),
        ("GIT_OBJECT_DIRECTORY", objects.into()),
        (
            "GIT_ALTERNATE_OBJECT_DIRECTORIES",
            format!("\"{quoted}\"").into(),
        ),
    ];
    let git = OwnGit::new(root, [env, &place].concat(), stop)?;
    let run = |args: &[&str]| {
        let quiet = [
            "-c",
            "core.hooksPath=/dev/null",
            "-c",
            "core.fsmonitor=false",
        ];
        let args = [&quiet, &["-c", "core.looseCompression=0"][..], args].concat();
        let text = git.read(&args, 30 * 60)?;
        anyhow::Ok(text.trim().to_owned())
    };
    let head = history::head(root)?;
    let parent = match &*head {
        "" => vec![],
        head => {
            run(&["read-tree", head])?;
            vec!["-p", head]
        }
    };
    // The same filters run as for the commit itself, so an encrypted file is read encrypted.
    run(&["add", "--force", files, "--pathspec-file-nul"])?;
    let tree = run(&["write-tree"])?;
    let args = [&["commit-tree", &tree, "-F", message][..], &parent].concat();
    let id = run(&args)?;
    let report = check(root, &place, &[id], fine, stop)?;
    Ok(Report { tree, ..report })
}

/// One find, for tests of what happens then.
#[cfg(test)]
pub(crate) fn made_up() -> Report {
    let mut finds = scan::name(".env", true, b"").into_iter();
    let find = finds.next().unwrap();
    let leak = Leak {
        commit: "1a2b3c4".repeat(6)[..40].into(),
        text: Text::File(".env".into()),
        line: 1,
        kind: "a key",
        id: find.id,
    };
    Report {
        leaks: vec![leak],
        ..Report::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{model::normalise, workspace::fixture_git};
    use std::path::PathBuf;

    struct Shop {
        _temp: tempfile::TempDir,
        root: PathBuf,
    }
    impl Shop {
        fn new() -> Result<Self> {
            let temp = tempfile::tempdir()?;
            let root = normalise(temp.path())?.join("shop");
            fs::create_dir(&root)?;
            let shop = Self { _temp: temp, root };
            shop.git(&["init", "-q", "-b", "main"])?;
            for (key, value) in [
                ("user.name", "Mira Chen"),
                ("user.email", "mira@example.invalid"),
                ("commit.gpgSign", "false"),
                ("core.autocrlf", "false"),
                // Settings of the person that change how Git shows a commit.
                ("diff.noprefix", "true"),
                ("diff.mnemonicPrefix", "true"),
                ("diff.interHunkContext", "9"),
                ("diff.suppressBlankEmpty", "true"),
                ("log.follow", "true"),
                ("log.showRoot", "false"),
                ("log.diffMerges", "off"),
                ("color.ui", "always"),
            ] {
                shop.git(&["config", key, value])?;
            }
            Ok(shop)
        }
        fn git(&self, args: &[&str]) -> Result<String> {
            fixture_git(&self.root, args)
        }
        fn write(&self, name: &str, text: impl AsRef<[u8]>) -> Result<()> {
            let file = self.root.join(name);
            fs::create_dir_all(file.parent().unwrap())?;
            Ok(fs::write(file, text)?)
        }
        fn commit(&self, subject: &str) -> Result<String> {
            self.git(&["add", "-A"])?;
            self.git(&["commit", "-q", "--allow-empty", "-m", subject])?;
            self.git(&["rev-parse", "HEAD"])
        }
        fn check(&self, range: &str) -> Result<Report> {
            let ids = self.git(&["rev-list", range])?;
            let ids: Vec<_> = ids.lines().map(str::to_owned).collect();
            commits(&self.root, &ids, &Fine::default(), &false.into())
        }
        fn found(&self, range: &str) -> Result<Vec<String>> {
            let report = self.check(range)?;
            assert_eq!(report.unread, [""; 0]);
            Ok(rows(&report))
        }
    }
    fn rows(report: &Report) -> Vec<String> {
        let row = |leak: &Leak| format!("{} {}", leak.place(), leak.kind);
        report.leaks.iter().map(row).collect()
    }
    fn key(end: &str) -> String {
        ["ghp_", "Zq7Rk2Wm9Xc4Vb8Nj3Lp6Tf1Hd5Gs0YaAb", end].concat()
    }

    #[test]
    fn a_key_is_found_in_the_commit_that_added_it_also_when_it_is_gone_again() -> Result<()> {
        let shop = Shop::new()?;
        assert!(commits(&shop.root, &[], &Fine::default(), &false.into())?.clear());
        shop.write("src/a.rs", format!("one\ntwo\n{}\n", key("01")))?;
        let first = shop.commit("Start")?;
        shop.write("src/a.rs", "one\ntwo\n")?;
        shop.commit("Take it out")?;
        shop.write("src/a.rs", format!("one\n// {}\ntwo\n", key("01")))?;
        shop.commit("Again")?;
        shop.commit(&format!("Use\n\n{}", key("02")))?;
        let report = shop.check("HEAD")?;
        let found = ["src/a.rs:3 GitHub token", "message, line 3 GitHub token"];
        assert_eq!(rows(&report), found);
        assert_eq!(report.leaks[0].commit, first);
        // What the server has already is not looked at, nor lines that only stand near a change.
        assert_eq!(shop.found("HEAD~2..HEAD~1")?, ["src/a.rs:2 GitHub token"]);
        shop.write("src/a.rs", format!("ONE\n// {}\nTWO\n", key("01")))?;
        shop.commit("Around it")?;
        shop.git(&["mv", "src/a.rs", "src/b.rs"])?;
        shop.commit("Move")?;
        assert_eq!(shop.found("HEAD~2..HEAD")?, [""; 0]);
        Ok(())
    }

    #[test]
    fn no_line_passes_for_another_file_and_no_name_or_encoding_hides_one() -> Result<()> {
        let shop = Shop::new()?;
        shop.write("base", "x")?;
        shop.commit("Start")?;
        let odd = format!(
            "+++ b/other\n@@ -1 +1 @@\ndiff --git a/x b/x\n\n\0\n--- /dev/null\r\n{}",
            key("03")
        );
        shop.write("list.txt", &odd)?;
        shop.write("ä name.txt", key("04"))?;
        let wide: Vec<u8> = key("05").bytes().flat_map(|b| [b, 0]).collect();
        shop.write("wide.txt", [&b"\xff\xfe"[..], &wide].concat())?;
        shop.write(
            "picture.png",
            [b"\x89PNG\0\0\xff ", key("06").as_bytes()].concat(),
        )?;
        shop.write(".env", "PORT=3000\n")?;
        shop.write("web/.env.production", "PORT=3000\nDB_PASSWORD=made-up1\n")?;
        shop.write(".gitattributes", "*.txt -diff\n*.png binary\n")?;
        let mut found = vec![
            ".env:1 a file that usually holds a key or password",
            "list.txt:7 GitHub token",
            "picture.png:1 GitHub token",
            "web/.env.production:2 password or token",
            "wide.txt:1 GitHub token",
            "ä name.txt:1 GitHub token",
        ];
        if cfg!(unix) {
            shop.write("say \"hi\"\n\u{202e}\\", key("07"))?;
            found.insert(3, "say \"hi\"\\n\\u{202e}\\:1 GitHub token");
        }
        shop.commit("All kinds")?;
        let mut rows = shop.found("HEAD")?;
        rows.sort();
        found.sort();
        assert_eq!(rows, found);
        // The name of a file counts once, when it is new.
        shop.write(".env", "PORT=4000\n")?;
        shop.commit("Port")?;
        assert_eq!(shop.found("HEAD~1..HEAD")?, [""; 0]);
        Ok(())
    }

    #[test]
    fn a_merge_has_only_what_was_added_in_it() -> Result<()> {
        let shop = Shop::new()?;
        shop.write("a", "1\n2\n3\n")?;
        shop.commit("Start")?;
        shop.git(&["switch", "-qc", "side"])?;
        shop.write("a", format!("side {}\n2\n3\n", key("08")))?;
        shop.commit("Side")?;
        shop.git(&["switch", "-q", "main"])?;
        shop.write("a", format!("main {}\n2\n3\n", key("09")))?;
        shop.commit("Main")?;
        let _ = shop.git(&["merge", "-q", "side"]);
        let both = format!("main {}\nside {}\n2\n{}\n", key("09"), key("08"), key("10"));
        shop.write("a", both)?;
        shop.commit("Merge")?;
        assert_eq!(shop.git(&["rev-list", "--count", "HEAD"])?, "4");
        let merge = [shop.git(&["rev-parse", "HEAD"])?];
        let report = commits(&shop.root, &merge, &Fine::default(), &false.into())?;
        assert_eq!(rows(&report), ["a:4 GitHub token"]);
        assert_eq!(shop.found("HEAD")?.len(), 3);

        // One side makes a file longer, and the merge drops that again.
        let lines = |first: &str, n| -> String {
            let rest = (2..n).map(|n| format!("{n}\n"));
            format!("{first}\n{}", rest.collect::<String>())
        };
        shop.write("b", lines("1", 20))?;
        shop.commit("Long")?;
        shop.git(&["switch", "-qc", "other"])?;
        shop.write("b", lines("side", 20))?;
        shop.commit("Side")?;
        shop.git(&["switch", "-q", "main"])?;
        shop.write("b", lines("main", 25))?;
        shop.commit("Main")?;
        let _ = shop.git(&["merge", "-q", "other"]);
        shop.write("b", lines(&key("14"), 20))?;
        shop.commit("Merge")?;
        assert_eq!(shop.found("HEAD~1..HEAD")?, ["b:1 GitHub token"]);
        Ok(())
    }

    #[test]
    fn a_new_private_key_between_the_same_two_lines_is_found() -> Result<()> {
        let shop = Shop::new()?;
        let begin = ["-----BEGIN OPENSSH ", "PRIVATE KEY-----"].concat();
        let end = begin.replace("BEGIN", "END");
        let body = |start: &str| format!("{start}Rk2Wm9Xc4Vb8Nj3Lp6Tf1Hd5Gs0YaZq7Rk2Wm9Xc4Vb8N\n");
        // The first and last line of such a file are the same in every key.
        let file = |key: &str| {
            let (same, last) = (body("b3BlbnNzaC1r"), "BAgMEBQ==");
            format!("{begin}\n{same}{key}{last}\n{end}\nafter\n")
        };
        shop.write("deploy.key", file(&body("One")))?;
        shop.commit("Key")?;
        shop.write("deploy.key", file(&(body("Two") + &body("More"))))?;
        shop.commit("New key")?;
        assert_eq!(shop.found("HEAD~1..HEAD")?, ["deploy.key:1 private key"]);
        // What is no secret about one key says nothing about the other.
        let ids = |range| anyhow::Ok(shop.check(range)?.leaks.remove(0).id);
        let two = ids("HEAD~1..HEAD")?;
        assert_ne!(ids("HEAD~1")?, two);
        shop.git(&["switch", "-qc", "side", "HEAD~1"])?;
        let more = file(&(body("Two") + &body("More"))) + "2\n3\n4\n5\n6\n7\nend\n";
        shop.write("deploy.key", more)?;
        shop.commit("New key and more below")?;
        assert_eq!(ids("HEAD~1..HEAD")?, two);
        shop.git(&["switch", "-q", "main"])?;
        // A change beside a key is none in it.
        let checksum = body("Sum");
        let text = file(&(body("Two") + &body("More"))).replace("after\n", &checksum);
        shop.write("deploy.key", format!("before\n{text}"))?;
        shop.commit("Around it")?;
        let line = format!("key = \"{begin}\\n{}\"\n", body("One").trim());
        shop.write("a.toml", format!("{line}port = 1\n"))?;
        shop.commit("In one line")?;
        shop.write("a.toml", format!("{line}port = 2\n{checksum}"))?;
        shop.commit("Port")?;
        assert_eq!(shop.found("HEAD~3..HEAD~2")?, [""; 0]);
        assert_eq!(shop.found("HEAD~2..HEAD~1")?, ["a.toml:1 private key"]);
        assert_eq!(shop.found("HEAD~1..HEAD")?, [""; 0]);
        Ok(())
    }

    #[test]
    fn another_openssh_key_is_another_find() -> Result<()> {
        // Made up, but every OpenSSH key of one type begins with the same line.
        let head = ["-----BEGIN OPENSSH ", "PRIVATE KEY-----"].concat();
        let same = "b3BlbnNzaC1rZXktdjEAAAAABG5vbmUAAAAEbm9uZQAAAAAAAAABAAAAMwAAAAtzc2gtZW";
        let file = |key: &str| {
            format!(
                "{head}\n{same}\n{key}Rk2Wm9Xc4Vb8Nj3Lp6Tf1Hd5Gs0Ya\n{}\n",
                head.replace("BEGIN", "END")
            )
        };
        let shop = Shop::new()?;
        shop.write("sample.key", file("One"))?;
        shop.commit("Sample")?;
        let profile = tempfile::tempdir()?;
        Fine::add(profile.path(), shop.check("HEAD")?.leaks[0].id)?;
        shop.write("prod.key", file("Two"))?;
        let ids = [shop.commit("Real")?];
        let report = commits(&shop.root, &ids, &Fine::load(profile.path()), &false.into())?;
        assert_eq!(rows(&report), ["prod.key:1 private key"]);
        Ok(())
    }

    #[test]
    fn keys_in_programs_and_in_wide_text_are_found() -> Result<()> {
        let shop = Shop::new()?;
        let aws = ["ASIA", "QWERTYUIOPASDFGH"].concat();
        let (token, aws) = (key("31"), aws.as_bytes());
        let program = [b"\x7fELF\0\0name\0", token.as_bytes(), b"\0next\n\0"].concat();
        shop.write("program", [&program, aws, b"\0n\0"].concat())?;
        let wide = |big: bool, size: usize| -> Vec<u8> {
            let text = format!("\u{feff}{}\r\nx {}", key("32"), key("33"));
            let one = |c: char| {
                let mut one = (c as u32).to_le_bytes()[..size].to_vec();
                if big {
                    one.reverse();
                }
                one
            };
            text.chars().flat_map(one).collect()
        };
        for (name, big, size) in [
            ("a16", false, 2),
            ("b16", true, 2),
            ("c32", false, 4),
            ("d32", true, 4),
        ] {
            shop.write(name, wide(big, size))?;
        }
        let texts = ["title", "x", &key("36"), "end"].map(|text| {
            let text = format!("{text}\0");
            let bytes: Vec<u8> = text.encode_utf16().flat_map(u16::to_le_bytes).collect();
            bytes
        });
        shop.write("windows", texts.concat())?;
        shop.commit("Binary")?;
        let two = |name| [1, 2].map(|line| format!("{name}:{line} GitHub token"));
        let mut found = ["a16", "b16", "c32", "d32"].map(two).concat();
        found.push("program:1 GitHub token".into());
        found.push("program:2 AWS access key ID".into());
        found.push("windows:1 GitHub token".into());
        assert_eq!(shop.found("HEAD")?, found);
        Ok(())
    }

    #[test]
    fn a_merged_picture_is_named_and_hides_no_later_commit() -> Result<()> {
        let shop = Shop::new()?;
        let picture = |n: &str| [b"\x89PNG\0\0", n.as_bytes(), &[0; 50]].concat();
        shop.write("a b.png", picture("1"))?;
        shop.commit("Start")?;
        shop.git(&["switch", "-qc", "side"])?;
        shop.write("a b.png", picture("2"))?;
        shop.commit("Side")?;
        shop.git(&["switch", "-q", "main"])?;
        shop.write("a b.png", picture("3"))?;
        shop.commit("Main")?;
        let _ = shop.git(&["merge", "-q", "side"]);
        shop.write("a b.png", picture("4"))?;
        shop.write("also", key("34"))?;
        let merge = shop.commit("Merge")?;
        shop.write("later", key("35"))?;
        shop.commit("Later")?;
        let report = shop.check("HEAD~2..HEAD")?;
        assert_eq!(
            rows(&report),
            ["also:1 GitHub token", "later:1 GitHub token"]
        );
        let commit = &merge[..7];
        let what =
            format!("Commit {commit}: Git does not show what this merge changes in a b.png.");
        assert_eq!(report.unread, [what]);
        Ok(())
    }

    #[test]
    fn a_file_with_a_new_name_or_a_new_key_counts_like_a_new_file() -> Result<()> {
        const FILE: &str = "a file that usually holds a key or password";
        let shop = Shop::new()?;
        shop.write("conf ä", "PORT=1\nDB_PASSWORD=made-up1\n")?;
        shop.write("plain", "x\ny\n")?;
        shop.write("a.p12", [1, 0, 2, 3])?;
        shop.commit("Start")?;
        shop.git(&["mv", "conf ä", ".env"])?;
        shop.git(&["mv", "plain", "id_rsa"])?;
        shop.commit("Move")?;
        let moved = [
            ".env:2 password or token".to_owned(),
            format!(".env:1 {FILE}"),
            format!("id_rsa:1 {FILE}"),
        ];
        assert_eq!(shop.found("HEAD~1..HEAD")?, moved);
        // One file alone too, whatever Git is set to follow.
        shop.git(&["mv", "id_rsa", "id_ed25519"])?;
        shop.git(&["mv", "a.p12", "b"])?;
        shop.commit("Another name")?;
        assert_eq!(shop.found("HEAD~1..HEAD")?, [""; 0]);
        shop.git(&["mv", "b", "a.p12"])?;
        shop.commit("Back")?;
        assert_eq!(shop.found("HEAD~1..HEAD")?, [format!("a.p12:1 {FILE}")]);
        // From one folder to another it is the same file.
        shop.write("web/x", "1\n")?;
        shop.git(&["mv", ".env", "web/.env"])?;
        shop.commit("Folder")?;
        assert_eq!(shop.found("HEAD~1..HEAD")?, [""; 0]);
        let first = shop.check("HEAD~4")?.leaks.remove(0).id;
        shop.write("a.p12", [1, 0, 9, 9])?;
        shop.commit("New key")?;
        let report = shop.check("HEAD~1..HEAD")?;
        assert_eq!(rows(&report), [format!("a.p12:1 {FILE}")]);
        // What was no secret about the old one says nothing about this one.
        assert_ne!(report.leaks[0].id, first);
        Ok(())
    }

    #[test]
    fn a_file_that_only_a_merge_moved_counts_like_a_new_file() -> Result<()> {
        let shop = Shop::new()?;
        shop.write("conf", "PORT=1\nDB_PASSWORD=made-up1\n")?;
        shop.write("a", "1\n")?;
        shop.commit("Start")?;
        shop.git(&["switch", "-qc", "side"])?;
        shop.write("b", "1\n")?;
        shop.git(&["mv", "a", "id_rsa"])?;
        shop.commit("Side")?;
        shop.git(&["switch", "-q", "main"])?;
        shop.write("c", "1\n")?;
        shop.commit("Main")?;
        shop.git(&["merge", "-q", "--no-commit", "--no-ff", "side"])?;
        shop.git(&["mv", "conf", ".env"])?;
        shop.commit("Merge")?;
        // What a side moved is found in its own commit.
        let merge = [shop.git(&["rev-parse", "HEAD"])?];
        let report = commits(&shop.root, &merge, &Fine::default(), &false.into())?;
        let found = [
            ".env:2 password or token",
            ".env:1 a file that usually holds a key or password",
        ];
        assert_eq!(
            (rows(&report), report.unread.len()),
            (found.map(str::to_owned).into(), 0)
        );
        Ok(())
    }

    #[test]
    fn a_move_in_a_merge_of_many_is_found_whatever_the_name_or_the_text_says() -> Result<()> {
        let shop = Shop::new()?;
        for name in ["conf", "other"] {
            shop.write(name, format!("PORT=1\nDB_PASSWORD=made-up-{name}\n"))?;
        }
        shop.write("a", "1\n")?;
        shop.commit("Start")?;
        for side in ["one", "two"] {
            shop.git(&["switch", "-qc", side, "main"])?;
            shop.write(side, "1\n")?;
            shop.commit(side)?;
        }
        shop.git(&["switch", "-q", "main"])?;
        shop.git(&["merge", "-q", "--no-commit", "--no-ff", "one", "two"])?;
        shop.git(&["mv", "conf", ".env"])?;
        let odd = if cfg!(unix) {
            "x\ty\n::1 \"ä/.env"
        } else {
            "x ä/.env"
        };
        fs::create_dir(shop.root.join(odd).parent().unwrap())?;
        shop.git(&["mv", "other", odd])?;
        // Such a row in a text is only text.
        let row = "::100644 100644 100644 1111111 2222222 3333333 RR\ta\ta\tb/.env";
        shop.write("a", format!("{row}\n1\n{row}\n{}\n", key("61")))?;
        shop.commit(&format!("Merge\n\n{row}\n{}\n{row}", key("62")))?;
        assert_eq!(
            shop.git(&["log", "-1", "--format=%p"])?.split(' ').count(),
            3
        );
        let odd = visible(odd, &[]);
        let mut found = [
            "message, line 4 GitHub token".to_owned(),
            "a:4 GitHub token".into(),
            ".env:2 password or token".into(),
            ".env:1 a file that usually holds a key or password".into(),
            format!("{odd}:2 password or token"),
            format!("{odd}:1 a file that usually holds a key or password"),
        ];
        let mut rows = shop.found("HEAD~1..HEAD")?;
        found.sort();
        rows.sort();
        assert_eq!(rows, found);
        Ok(())
    }

    /// The server can have that change already, and nobody added it in the merge.
    #[test]
    fn a_change_in_a_file_that_the_other_side_moved_is_not_new_in_the_merge() -> Result<()> {
        for (from, to, found) in [
            ("app.yml", "web/app.yml", ""),
            (".env", "web/.env", ""),
            ("a.p12", "b.p12", ""),
            // Nobody looked for a value without quotes under the earlier name.
            ("conf", ".env", ".env:9 password or token"),
        ] {
            let shop = Shop::new()?;
            let lines: String = (1..9).map(|n| format!("{n}\n")).collect();
            shop.write(from, &lines)?;
            shop.commit("Start")?;
            shop.git(&["switch", "-qc", "side"])?;
            fs::create_dir(shop.root.join("web"))?;
            shop.git(&["mv", from, to])?;
            shop.commit("Move")?;
            shop.git(&["switch", "-q", "main"])?;
            shop.write(from, lines + "DB_PASSWORD=Zq7Rk2Wm9Xc4Vb8N\n")?;
            shop.commit("Change")?;
            for (into, other) in [("side", "main"), ("main", "side")] {
                shop.git(&["switch", "-q", into])?;
                shop.git(&["merge", "-q", "--no-ff", "--no-edit", other])?;
                let merge = [shop.git(&["rev-parse", "HEAD"])?];
                let report = commits(&shop.root, &merge, &Fine::default(), &false.into())?;
                assert_eq!(rows(&report).join(", "), found, "{to} in {into}");
                shop.git(&["reset", "-q", "--hard", "HEAD~1"])?;
            }
        }
        Ok(())
    }

    /// Its text was there before, so the server can have it already.
    #[test]
    fn a_file_that_moved_and_changed_at_once_has_only_its_new_lines() -> Result<()> {
        const FILE: &str = "a file that usually holds a key or password";
        let shop = Shop::new()?;
        let lines: String = (1..30).map(|n| format!("line {n}\n")).collect();
        let old = |n: &str| format!("{lines}DB_PASSWORD=\"Zq7Rk2Wm9Xc4Vb{n}\"\n");
        for name in ["app.yml", "conf"] {
            shop.write(name, old("01"))?;
        }
        shop.write("a.p12", [vec![7; 200], vec![1]].concat())?;
        shop.commit("Start")?;
        shop.git(&["switch", "-qc", "side"])?;
        fs::create_dir(shop.root.join("web"))?;
        shop.git(&["mv", "app.yml", "web/app.yml"])?;
        shop.write("web/app.yml", old("01").replace("line 1\n", "first\n"))?;
        shop.commit("Move and change")?;
        assert_eq!(shop.found("HEAD~1..HEAD")?, [""; 0]);

        // What the other side of a merge added is not new in it either.
        shop.git(&["switch", "-q", "main"])?;
        shop.write("app.yml", old("01") + &key("71"))?;
        shop.commit("Change")?;
        shop.git(&["merge", "-q", "--no-ff", "--no-edit", "side"])?;
        let merge = [shop.git(&["rev-parse", "HEAD"])?];
        let report = commits(&shop.root, &merge, &Fine::default(), &false.into())?;
        assert_eq!((rows(&report), report.unread), (vec![], vec![]));

        // New lines count, and so does a name that says more than the earlier one.
        shop.git(&["mv", "web/app.yml", "b.yml"])?;
        shop.write("b.yml", old("02") + &key("71"))?;
        shop.git(&["mv", "conf", ".env"])?;
        shop.write(".env", old("01") + "PORT=1\n")?;
        shop.git(&["mv", "a.p12", "b.p12"])?;
        shop.write("b.p12", [vec![7; 200], vec![2]].concat())?;
        shop.commit(&format!("Again\n\n{}", key("72")))?;
        shop.write("last", key("73"))?;
        shop.commit("Last")?;
        let mut found = shop.found("HEAD~2..HEAD")?;
        // The commits stay in order.
        assert_eq!(found.pop().as_deref(), Some("last:1 GitHub token"));
        // A key in several messages is one thing to look at.
        shop.write("last", key("74"))?;
        shop.commit(&format!("Same\n\n{}", key("72")))?;
        assert_eq!(shop.found("HEAD~3..HEAD")?.len(), found.len() + 2);
        found.sort();
        let new = [
            format!(".env:1 {FILE}"),
            ".env:30 password or token".into(),
            format!("b.p12:1 {FILE}"),
            "b.yml:30 password or token".into(),
            "message, line 3 GitHub token".into(),
        ];
        assert_eq!(found, new);
        Ok(())
    }

    /// Such a merge has files that are neither on the disk nor in the clone.
    #[test]
    fn a_merge_in_a_clone_with_a_part_of_the_files_is_read() -> Result<()> {
        let shop = Shop::new()?;
        shop.git(&["config", "uploadpack.allowFilter", "true"])?;
        let lines = |name: &str| -> String { (1..30).map(|n| format!("{name} {n}\n")).collect() };
        shop.write("in/a", lines("a"))?;
        shop.write("out/old", lines("old"))?;
        shop.commit("Start")?;
        let above = shop.root.parent().unwrap();
        let from = format!("file://{}", shop.root.display());
        let clone = [
            "clone",
            "-q",
            "--filter=blob:none",
            "--sparse",
            &from,
            "part",
        ];
        fixture_git(above, &clone)?;
        let part = Shop {
            root: above.join("part"),
            ..Shop::new()?
        };
        part.git(&["sparse-checkout", "set", "in"])?;
        part.git(&["switch", "-qc", "topic"])?;
        part.write("in/a", lines("a") + "mine\n")?;
        part.commit("Mine")?;
        shop.git(&["mv", "out/old", "out/new"])?;
        shop.write("out/new", lines("old") + "more\n")?;
        shop.commit("Theirs")?;
        part.git(&["fetch", "-q"])?;
        for file in ["", "in/b"] {
            part.git(&["merge", "-q", "--no-ff", "--no-commit", "origin/main"])?;
            if !file.is_empty() {
                part.write(file, key("74"))?;
            }
            part.git(&["add", "in"])?;
            part.git(&["commit", "-qm", "Merge"])?;
            // Only a find makes Git compare files, and it stays when one is not here.
            let found = if file.is_empty() {
                vec![]
            } else {
                vec!["in/b:1 GitHub token"]
            };
            assert_eq!(part.found("origin/main..HEAD")?, found);
            part.git(&["reset", "-q", "--hard", "HEAD~1"])?;
        }
        Ok(())
    }

    #[test]
    fn a_copy_or_a_file_with_little_of_an_earlier_one_is_new() -> Result<()> {
        let shop = Shop::new()?;
        let lines = |name: &str| -> String { (1..30).map(|n| format!("{name} {n}\n")).collect() };
        let key = key("83");
        for file in ["copied", "gone"] {
            shop.write(file, format!("{}{key}\n", lines(file)))?;
        }
        shop.commit("Start")?;
        shop.write("copied", format!("{}{key}\nmore\n", lines("copied")))?;
        shop.write("copy", format!("{}{key}\nother\n", lines("copied")))?;
        shop.git(&["rm", "-q", "gone"])?;
        shop.write("other", format!("{}{key}\n", lines("other")))?;
        shop.commit("Copy and write")?;
        let found = ["copy:30 GitHub token", "other:30 GitHub token"];
        assert_eq!(shop.found("HEAD~1..HEAD")?, found);
        Ok(())
    }

    #[test]
    fn a_find_stays_when_git_does_not_show_it_beside_the_earlier_file() -> Result<()> {
        let shop = Shop::new()?;
        let lines: String = (1..30).map(|n| format!("line {n}\n")).collect();
        shop.commit("Start")?;
        shop.git(&["switch", "-qc", "side"])?;
        shop.write("old", format!("{lines}\0\n"))?;
        shop.commit("Side")?;
        shop.git(&["switch", "-q", "main"])?;
        shop.commit("Main")?;
        shop.git(&["merge", "-q", "--no-ff", "--no-commit", "side"])?;
        shop.git(&["mv", "-f", "old", "new"])?;
        shop.write("new", format!("{lines}{}\n", key("82")))?;
        shop.commit("Merge")?;
        assert_eq!(shop.found("HEAD~1..HEAD")?, ["new:30 GitHub token"]);
        Ok(())
    }

    /// The first name of it says nothing, and the second one is an earlier name too.
    #[test]
    fn a_file_that_moved_twice_is_read_under_its_last_name() -> Result<()> {
        let lines: String = (1..30).map(|n| format!("line {n}\n")).collect();
        for more in ["", "more\n"] {
            let shop = Shop::new()?;
            shop.write("list.txt", lines.clone() + "one\ntwo\n")?;
            shop.commit("Start")?;
            let text = lines.clone() + "DB_PASS=hunter22\n" + &key("81") + "\n";
            for (from, to) in [("list.txt", "app.conf"), ("app.conf", ".env")] {
                let more = if to == ".env" { more } else { "" };
                shop.git(&["mv", from, to])?;
                shop.write(to, text.clone() + more)?;
                shop.commit(to)?;
            }
            let mut found = shop.found("HEAD~2..HEAD")?;
            found.sort();
            let new = [
                ".env:1 a file that usually holds a key or password",
                ".env:30 password or token",
                ".env:31 GitHub token",
                "app.conf:31 GitHub token",
            ];
            assert_eq!(found, new, "{more:?}");
        }
        Ok(())
    }

    /// Nothing says it in the first name, and in the last commit it only comes back.
    #[test]
    fn a_password_in_a_file_that_moved_away_and_back_is_found_where_it_came_first() -> Result<()> {
        let lines: String = (1..30).map(|n| format!("line {n}\n")).collect();
        let text = lines + "password: Zq7Rk2Wm9Xc4Vb8N\n";
        for back in ["", "more\n"] {
            let shop = Shop::new()?;
            shop.commit("Start")?;
            shop.write("notes.txt", &text)?;
            shop.commit("Notes")?;
            let mut ids = vec![];
            for (from, to) in [
                ("notes.txt", "a.yml"),
                ("a.yml", "b.yml"),
                ("b.yml", "a.yml"),
            ] {
                shop.git(&["mv", from, to])?;
                let more = if ids.len() == 2 { back } else { "" };
                shop.write(to, text.clone() + more)?;
                ids.push(shop.commit(to)?);
            }
            let report = shop.check("HEAD~4..HEAD")?;
            assert_eq!(rows(&report), ["a.yml:30 password or token"], "{back:?}");
            assert_eq!(report.leaks[0].commit, ids[0], "{back:?}");
        }
        Ok(())
    }

    /// Tools that lay out code put a long value on a line of its own.
    #[test]
    fn a_new_value_below_the_same_name_is_found() -> Result<()> {
        let lines: String = (1..30).map(|n| format!("line {n}\n")).collect();
        let text = |value: &str| {
            format!(
                "{lines}export const sessionSecret: string =\n  \"{value}\";\nh.set(\n  \
                 'Authorization',\n  'Bearer {value}');\nconst id =\n  \"{value}x\";\n"
            )
        };
        let shop = Shop::new()?;
        shop.write("a.ts", text("process.env.SECRET"))?;
        shop.commit("Start")?;
        let new = "Zq7Rk2Wm9Xc4Vb8Nj3Lp6Tf1Hd5Gs0Ya";
        for name in ["a.ts", "b.ts"] {
            fs::remove_file(shop.root.join("a.ts"))?;
            shop.write(name, text(new))?;
            shop.commit("Value")?;
            let found = ["30 password or token", "33 token in a header"];
            let found = found.map(|row| format!("{name}:{row}"));
            // One value is one thing to look at.
            assert_eq!(shop.found("HEAD~1..HEAD")?, found[..1]);
            shop.write(name, text(new).replacen(new, "process.env.SECRET", 1))?;
            shop.git(&["commit", "-qam", "Value", "--amend"])?;
            assert_eq!(shop.found("HEAD~1..HEAD")?, found[1..]);
            shop.git(&["reset", "-q", "--hard", "HEAD~1"])?;
        }
        // Only what is right below the name belongs to it.
        shop.write("a.ts", "token:\n  a,\n  old,\nsecret:\n  old,\n")?;
        shop.commit("Names")?;
        let far = format!("token:\n  a,\n  \"{new}\",\nsecret:\n  // {new}x\n  \"{new}\",\n");
        shop.write("a.ts", far)?;
        shop.commit("Further down")?;
        assert_eq!(shop.found("HEAD~1..HEAD")?, [""; 0]);
        // The name is in another file.
        shop.write("a.ts", "first\nconst token =\n")?;
        shop.commit("Name")?;
        shop.write("a.ts", "other\nconst token =\n")?;
        shop.write("b.ts", format!("\"{new}\"\n"))?;
        shop.commit("Another file")?;
        assert_eq!(shop.found("HEAD~1..HEAD")?, [""; 0]);
        Ok(())
    }

    #[test]
    fn a_long_list_ends_and_what_is_no_secret_is_left_out() -> Result<()> {
        let shop = Shop::new()?;
        let all: String = (0..1200).map(|n| key(&format!("{n}\n"))).collect();
        shop.write("a", &all)?;
        shop.commit("Many")?;
        shop.write("b", &all)?;
        shop.commit("More")?;
        let report = shop.check("HEAD")?;
        assert!(report.leaks.len() == scan::MOST && report.more);
        // Nobody has seen the rest, so it counts as seen for the same files only.
        assert!(!report.clone().except(&report).more);
        let mut other = report.clone();
        other.tree = "another".into();
        assert!(other.except(&report).more);
        // They were there before, but a new one can come after so many.
        shop.git(&["mv", "a", "z"])?;
        shop.write("z", format!("{all}more\n"))?;
        shop.commit("Move")?;
        shop.write("last", key("last"))?;
        shop.commit("Last")?;
        let report = shop.check("HEAD~2..HEAD")?;
        assert!(report.leaks.len() == scan::MOST && report.more);
        shop.git(&["reset", "-q", "--hard", "HEAD~3"])?;
        shop.write("c", key("11"))?;
        let head = [shop.commit("One")?];
        let profile = tempfile::tempdir()?;
        let check = || {
            let fine = Fine::load(profile.path());
            commits(&shop.root, &head, &fine, &false.into())
        };
        Fine::add(profile.path(), check()?.leaks[0].id)?;
        assert!(check()?.clear());
        let stopped = commits(&shop.root, &head, &Fine::default(), &true.into());
        assert_eq!(stopped.unwrap_err().to_string(), "Stopped.");
        Ok(())
    }

    /// Nothing is downloaded, and what is missing is never called checked.
    #[test]
    fn files_that_a_partial_clone_does_not_have_are_named() -> Result<()> {
        let shop = Shop::new()?;
        shop.git(&["config", "uploadpack.allowFilter", "true"])?;
        shop.write("a", "1\n")?;
        shop.commit("Start")?;
        shop.write("far.txt", key("12"))?;
        let far = shop.commit("Not here")?;
        shop.git(&["rm", "-q", "far.txt"])?;
        shop.commit("Gone")?;
        let above = shop.root.parent().unwrap();
        let from = format!("file://{}", shop.root.display());
        for (filter, name) in [("blob:none", "part"), ("tree:0", "less")] {
            let filter = format!("--filter={filter}");
            fixture_git(above, &["clone", "-q", &filter, &from, name])?;
        }
        let part = Shop {
            root: above.join("part"),
            ..Shop::new()?
        };
        for (key, value) in [
            ("user.name", "Mira"),
            ("user.email", "mira@example.invalid"),
        ] {
            part.git(&["config", key, value])?;
        }
        part.write("b", key("13"))?;
        part.commit("Here")?;
        let report = part.check("HEAD")?;
        assert_eq!(rows(&report), ["b:1 GitHub token"]);
        assert_eq!(
            report.unread[0],
            format!("Commit {}: far.txt is not in this clone.", &far[..7])
        );
        // Without the lists of files nobody can tell.
        let less = Shop {
            root: above.join("less"),
            ..Shop::new()?
        };
        let report = less.check("HEAD")?;
        assert!(report.unread[0].starts_with("Not all of 3 commits could be read."));
        // Git also wants a file that a commit removes.
        assert_eq!(part.check("HEAD")?.unread.len(), 3);
        for (dir, blob) in [
            (&part.root, "HEAD~2:far.txt"),
            (&less.root, "HEAD~1:far.txt"),
        ] {
            let there = std::process::Command::new("git")
                .env("GIT_NO_LAZY_FETCH", "1")
                .env("GIT_ALLOW_PROTOCOL", "")
                .current_dir(dir)
                .args(["cat-file", "-e", blob])
                .output()?;
            assert!(!there.status.success(), "it was downloaded");
        }
        Ok(())
    }

    /// INITD_CHECK names a repository, and INITD_RANGE what to read of it.
    #[test]
    #[ignore = "reads a repository of your choice"]
    fn chosen_repository() -> Result<()> {
        let root = PathBuf::from(std::env::var_os("INITD_CHECK").context("INITD_CHECK")?);
        let range = std::env::var("INITD_RANGE").unwrap_or("HEAD".into());
        let mut git = history::git(&root)?;
        let ids = process::output(git.args(["rev-list", &range]), 60, 256 * 1024 * 1024)?;
        let ids: Vec<_> = std::str::from_utf8(&ids)?
            .lines()
            .map(str::to_owned)
            .collect();
        let start = Instant::now();
        let report = commits(&root, &ids, &Fine::default(), &false.into())?;
        println!("{} commits in {:?}", ids.len(), start.elapsed());
        for leak in &report.leaks {
            println!("{} {} {}", &leak.commit[..9], leak.place(), leak.kind);
        }
        println!("{} finds, more: {}", report.leaks.len(), report.more);
        println!("{}", report.unread.join("\n"));
        Ok(())
    }
}
