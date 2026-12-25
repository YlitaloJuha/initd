//! Reads what commits add and looks for keys and passwords in it. Only added lines count, but
//! of every commit, also what a later one removed again. Nothing is downloaded for this.
use super::{history, own_git::OwnGit, process, trees};
use crate::{
    provider::interaction::visible,
    secrets::{self, Fine, Id, scan},
};
use anyhow::{Context, Result, ensure};
use std::{
    collections::{BTreeSet, HashMap, HashSet, VecDeque},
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
}
impl Report {
    pub fn clear(&self) -> bool {
        self.leaks.is_empty() && self.unread.is_empty()
    }
    /// Leave out what the person has seen in another report.
    pub fn except(mut self, seen: &Self) -> Self {
        let place = |leak: &Leak| (leak.id, leak.text.clone());
        let known: HashSet<_> = seen.leaks.iter().map(place).collect();
        self.leaks.retain(|leak| !known.contains(&place(leak)));
        self.more &= !seen.more;
        self
    }
    /// The person says that this value is no secret.
    pub fn forget(&mut self, id: Id) {
        self.leaks.retain(|leak| leak.id != id);
    }
}

/// Reads these commits, given with the newest first. It fails only when it is stopped. What it
/// could not read is in the report, so that nothing passes for checked.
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

fn check(root: &Path, env: &Env, ids: &[String], fine: &Fine, stop: &AtomicBool) -> Result<Report> {
    let mut report = Report::default();
    // Without a commit Git would read everything.
    if ids.is_empty() {
        return Ok(report);
    }
    let until = Instant::now() + LONGEST;
    let done = read(root, env, ids, fine, until, stop, &mut report);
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
        && (rest.is_empty() || read(root, env, &rest, fine, until, stop, &mut again).is_ok())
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

fn log(root: &Path, env: &Env, ids: &[String]) -> Result<(Command, Stdio)> {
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
        .args(["log", "--no-walk=unsorted", "--stdin"])
        .args(["--encoding=UTF-8", "--no-color", "--no-notes"])
        .args(["--no-show-signature", "--no-ext-diff", "--no-textconv"])
        // A merge has only what is in none of its parents. A file that only moved adds nothing.
        .args(["-c", "-M100%", "--submodule=short"]);
    Ok((git, list.into()))
}

/// Something that the reader came across.
enum Part {
    Found(Leak),
    Failed(anyhow::Error),
}

fn read(
    root: &Path,
    env: &Env,
    ids: &[String],
    fine: &Fine,
    until: Instant,
    stop: &AtomicBool,
    report: &mut Report,
) -> Result<()> {
    let (mut git, input) = log(root, env, ids)?;
    // Without a line around each change, Git 2.54 can count wrong at the end of a merged file.
    git.args(["--format=%x00%H%x00%B%x00", "-p", "--unified=1", "--text"])
        .args([
            "--inter-hunk-context=0",
            "--src-prefix=a/",
            "--dst-prefix=b/",
        ]);
    let mut reader = Reader {
        fine: fine.clone(),
        ..Reader::default()
    };
    let mut seen = HashSet::new();
    let mut failed = None;
    let next = move |out: &mut dyn BufRead| match reader.next(out) {
        Ok(leak) => leak.map(Part::Found),
        Err(e) => Some(Part::Failed(e)),
    };
    let code = process::stream(&mut git, input, until, stop, next, |part| {
        match part {
            // The same value again in a file is one thing to look at.
            Part::Found(leak) if !seen.insert((leak.id, leak.text.clone())) => {}
            Part::Found(_) if report.leaks.len() == scan::MOST => report.more = true,
            Part::Found(leak) => report.leaks.push(leak),
            Part::Failed(e) => failed = Some(e),
        }
        !report.more && failed.is_none()
    })?;
    match failed {
        Some(e) => Err(e),
        // Without a code there was more than enough.
        None => {
            ensure!(matches!(code, None | Some(0)), "Git stopped.");
            Ok(())
        }
    }
}

/// The commits that need a file which is not here, each with one of those files.
fn lacking(
    root: &Path,
    env: &Env,
    ids: &[String],
    stop: &AtomicBool,
) -> Result<HashMap<String, String>> {
    const MOST: usize = 256 * 1024 * 1024;
    let (mut git, input) = log(root, env, ids)?;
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
    found: VecDeque<Leak>,
    line: Vec<u8>,
}

/// More of one file at a time would take too much memory.
const PIECE: usize = 32 * 1024 * 1024;

impl Reader {
    fn next(&mut self, out: &mut dyn BufRead) -> Result<Option<Leak>> {
        loop {
            if let Some(leak) = self.found.pop_front() {
                return Ok(Some(leak));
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
        // Another file with this name was new before.
        finds.extend(scan::name(&self.file).filter(|_| self.new));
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
        self.found.extend(leaks);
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
        if self.line.starts_with(b"diff --") {
            self.scan();
        } else if self.line == b"--- /dev/null" {
            self.new = true;
        } else if let Some(name) = self.line.strip_prefix(b"+++ ") {
            // Git ends a name with a space in it by a tab.
            let name = name.strip_suffix(b"\t").unwrap_or(name);
            let name = String::from_utf8_lossy(&unquoted(name)).into_owned();
            self.file = name.strip_prefix("b/").unwrap_or(&name).into();
        } else if self.line.starts_with(b"@@") {
            self.lines(out)?;
        } else if self.line.starts_with(b"Binary files ") {
            anyhow::bail!("A merge has a file that Git does not show.");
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
                // Without its zero bytes, text of Windows programs reads like any other.
                let from = self.text.len();
                self.text.extend(text);
                if text.contains(&0) {
                    let kept = self.text[from..].iter().copied().filter(|b| *b != 0);
                    let kept: Vec<_> = kept.collect();
                    self.text.truncate(from);
                    self.text.extend(kept);
                }
                self.text.push(b'\n');
                self.lines.push(at);
            }
            at += 1;
        }
        Ok(())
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
    check(root, &place, &[id], fine, stop)
}

/// One find, for tests of what happens then.
#[cfg(test)]
pub(crate) fn made_up() -> Report {
    let mut finds = scan::name(".env").into_iter();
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
    fn a_long_list_ends_and_what_is_no_secret_is_left_out() -> Result<()> {
        let shop = Shop::new()?;
        let all: String = (0..1200).map(|n| key(&format!("{n}\n"))).collect();
        shop.write("a", &all)?;
        shop.commit("Many")?;
        shop.write("b", &all)?;
        shop.commit("More")?;
        let report = shop.check("HEAD")?;
        assert!(report.leaks.len() == scan::MOST && report.more);
        shop.git(&["reset", "-q", "--hard", "HEAD~1"])?;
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
