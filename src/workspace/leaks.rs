//! Reads what commits add and looks for keys and passwords in it. Only added lines count, but
//! of every commit, also what a later one removed again. Nothing is downloaded for this.
mod reader;

use super::{history, own_git::OwnGit, process, trees};
use crate::{
    provider::interaction::visible,
    secrets::{self, Fine, Id, scan},
};
use anyhow::{Result, ensure};
use std::{
    collections::{BTreeSet, HashMap, HashSet, hash_map::Entry},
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
    let scan = CommitScan {
        root,
        env,
        fine,
        stop,
    };
    let mut report = scan.whole(ids)?;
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
    let done = scan.read(&again, HALF, until, &mut near);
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

/// Each pass over a range must use the same repository, exceptions and stop signal.
struct CommitScan<'a> {
    root: &'a Path,
    env: &'a Env,
    fine: &'a Fine,
    stop: &'a AtomicBool,
}

impl CommitScan<'_> {
    fn whole(&self, ids: &[String]) -> Result<Report> {
        let mut report = Report::default();
        // Without a commit Git would read everything.
        if ids.is_empty() {
            return Ok(report);
        }
        let until = Instant::now() + LONGEST;
        let done = self.read(ids, ALL, until, &mut report);
        ensure!(!self.stop.load(Ordering::Acquire), "Stopped.");
        let Err(why) = done else {
            return Ok(report);
        };
        // Git stops at the first file that a partial clone does not have.
        let lacks = lacking(self.root, self.env, ids, self.stop).unwrap_or_default();
        ensure!(!self.stop.load(Ordering::Acquire), "Stopped.");
        let rest = ids.iter().filter(|id| !lacks.contains_key(*id));
        let rest: Vec<_> = rest.cloned().collect();
        let mut again = Report::default();
        if !lacks.is_empty()
            && (rest.is_empty() || self.read(&rest, ALL, until, &mut again).is_ok())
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
        ensure!(!self.stop.load(Ordering::Acquire), "Stopped.");
        Ok(report)
    }

    fn read(&self, ids: &[String], alike: &str, until: Instant, report: &mut Report) -> Result<()> {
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
            let (mut git, input) = log(self.root, self.env, ids, alike)?;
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
            let mut reader = reader::Reader::new(self.fine);
            let mut failed = None;
            let next = move |out: &mut dyn BufRead| match reader.next(out) {
                Ok(part) => part,
                Err(e) => Some(Part::Failed(e)),
            };
            let code = process::stream(&mut git, input, until, self.stop, next, |part| {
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
mod tests;
