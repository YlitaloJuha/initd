//! Text in the project files: with Git where it knows a folder, otherwise in the files listed.
use super::*;
use crate::text;
use std::{
    io::{BufRead, Read},
    ops::Range,
    sync::atomic::{AtomicBool, Ordering},
    time::Instant,
};

const LINES: usize = 200;
// A generated file must not crowd out the rest.
const LINES_IN_FILE: usize = 20;

pub struct Line {
    /// Where the match starts, counted in letters from 1.
    pub column: usize,
    /// The line, cut around the match.
    pub text: String,
    pub hit: Range<usize>,
}

#[derive(Default)]
pub struct Found {
    /// The lines that match by their number, for each file.
    pub files: BTreeMap<PathBuf, BTreeMap<usize, Line>>,
    pub more: bool,
    /// The search ran out of time, files or space for a matching line.
    pub partial: bool,
}

struct Search<'a> {
    query: &'a str,
    cancel: &'a AtomicBool,
    until: Instant,
    lines: usize,
    found: Found,
}

/// Ignores case. Files with unsaved edits are read as they are on disk.
pub fn search(dirs: &[PathBuf], query: &str, until: Instant, cancel: &AtomicBool) -> Found {
    if query.is_empty() || query.contains('\n') {
        return Found::default();
    }
    let mut search = Search {
        query,
        cancel,
        until,
        lines: 0,
        found: Found::default(),
    };
    for dir in dirs {
        if search.over() {
            break;
        }
        if !search.grep(dir).unwrap_or_default() {
            search.read(dir, dirs);
        }
    }
    search.over();
    search.found
}

impl Search<'_> {
    fn over(&mut self) -> bool {
        let expired = Instant::now() >= self.until;
        self.found.partial |= expired;
        expired || self.found.more && self.lines == LINES || self.cancel.load(Ordering::Acquire)
    }

    fn run<T: Send + 'static>(
        &mut self,
        cmd: &mut Command,
        read: impl FnMut(&mut dyn BufRead) -> Option<T> + Send + 'static,
        mut each: impl FnMut(&mut Self, T) -> bool,
    ) -> Result<Option<i32>> {
        let (until, cancel) = (self.until, self.cancel);
        process::stream(
            cmd,
            std::process::Stdio::null(),
            until,
            cancel,
            read,
            |item| each(self, item),
        )
    }

    /// Whether Git could search this folder.
    fn grep(&mut self, dir: &Path) -> Result<bool> {
        // It would find nothing in a folder that it ignores. A pattern such as * also names the
        // top of a new repository, which Git does search.
        let mut check = history::git(dir)?;
        check.args(["check-ignore", "-q", "."]);
        if !dir.join(".git").exists()
            && self.run(&mut check, |_| None::<()>, |_, _| true)? != Some(1)
        {
            return Ok(false);
        }
        // `--untracked` leaves out tracked files that match an ignore rule.
        let mut hidden = false;
        let mut list = history::git(dir)?;
        list.args(["ls-files", "--cached", "--ignored", "--exclude-standard"]);
        let any = |out: &mut dyn BufRead| (!out.fill_buf().ok()?.is_empty()).then_some(());
        self.run(&mut list, any, |_, _| {
            hidden = true;
            false
        })?;
        for which in ["--untracked", "--no-untracked"] {
            if self.over() || which == "--no-untracked" && !hidden {
                break;
            }
            let mut grep = history::git(dir)?;
            // Git ignores the case of a letter such as Ä only with this.
            grep.env("LC_ALL", "en_US.UTF-8")
                .args(["grep", "-I", "-n", "-z", "-i", "-F", "--no-textconv"])
                .args(["--no-color", "--no-column", "--no-full-name"])
                .args(["--no-recurse-submodules", which, "-e", self.query]);
            let code = self.run(&mut grep, line, |search, (name, number, text)| {
                let path: PathBuf = Path::new(&name).iter().collect();
                #[cfg(target_os = "macos")]
                let path = stored_name(dir, path);
                // Git reports other files in the same stream.
                search.add(dir.join(path), number, &text);
                !search.over()
            })?;
            if !matches!(code, None | Some(0 | 1)) {
                return Ok(false);
            }
        }
        Ok(true)
    }

    fn read(&mut self, dir: &Path, dirs: &[PathBuf]) {
        let lower = text::lower(self.query);
        let other = |path: &Path| dirs.iter().any(|dir| dir == path);
        for (n, e) in walk(dir, other).enumerate() {
            if n == ENTRIES {
                self.found.partial = true;
                return;
            }
            if self.over() {
                return;
            }
            let small =
                |e: &walkdir::DirEntry| e.metadata().is_ok_and(|m| m.len() <= DOCUMENT_LIMIT);
            if !e.file_type().is_file() || !small(&e) {
                continue;
            }
            // A file can grow between the directory scan and the read.
            let Ok(file) = fs::File::open(e.path()) else {
                continue;
            };
            let mut bytes = vec![];
            if file
                .take(DOCUMENT_LIMIT + 1)
                .read_to_end(&mut bytes)
                .is_err()
                || bytes.len() as u64 > DOCUMENT_LIMIT
            {
                continue;
            }
            // This is how Git recognises a binary file.
            if bytes.iter().take(8000).any(|b| *b == 0) {
                continue;
            }
            let body = String::from_utf8_lossy(&bytes);
            if !text::contains(&body, &lower) {
                continue;
            }
            for (n, line) in body.lines().enumerate() {
                if n % 256 == 0 && self.over() {
                    return;
                }
                if text::contains(line, &lower) && !self.add(e.path().into(), n + 1, line) {
                    break;
                }
            }
        }
    }

    /// Whether to keep looking in this file.
    fn add(&mut self, path: PathBuf, number: usize, text: &str) -> bool {
        let lines = self.found.files.get(&path);
        if lines.is_some_and(|lines| lines.contains_key(&number)) {
            return true;
        }
        if self.lines == LINES || lines.is_some_and(|lines| lines.len() == LINES_IN_FILE) {
            self.found.more = true;
            return false;
        }
        // Document::open treats just the first mark of the file as metadata.
        let text = if number == 1 {
            text.strip_prefix('\u{feff}').unwrap_or(text)
        } else {
            text
        };
        // Git may have matched beyond the part of a long line that we kept.
        // Keep reading later lines without making up a location for this one.
        let Some(hit) = text::first(text, self.query) else {
            self.found.partial = true;
            return true;
        };
        self.lines += 1;
        let column = text[..hit.start].chars().count() + 1;
        let (text, hit) = text::around(text, hit, 24);
        let lines = self.found.files.entry(path).or_default();
        lines.insert(number, Line { column, text, hit });
        true
    }
}

// Git writes the name of the file, a NUL, the number, a NUL and the line.
fn line(out: &mut dyn BufRead) -> Option<(String, usize, String)> {
    let mut field = |end: u8| {
        let mut bytes = vec![];
        let mut start = Read::take(&mut *out, DOCUMENT_LIMIT);
        start.read_until(end, &mut bytes).ok()?;
        if bytes.pop_if(|b| *b == end).is_none() {
            out.skip_until(end).ok()?;
        }
        Some(String::from_utf8_lossy(&bytes).into_owned())
    };
    Some((field(0)?, field(0)?.parse().ok()?, field(b'\n')?))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(dir: &Path, args: &[&str]) -> Result<()> {
        let mut cmd = git(dir)?;
        cmd.args(["-c", "user.name=A", "-c", "user.email=a@b.c"]);
        cmd.args(["-c", "protocol.file.allow=always"]).args(args);
        process::output(&mut cmd, 20, 1 << 20).map(drop)
    }

    fn write(dir: &Path, files: &[(&str, &str)]) -> Result<()> {
        for (name, text) in files {
            let path = dir.join(name);
            fs::create_dir_all(path.parent().unwrap())?;
            fs::write(path, text)?;
        }
        Ok(())
    }

    fn soon() -> Instant {
        Instant::now() + std::time::Duration::from_secs(30)
    }

    /// `file:line:column text`, with the match in brackets.
    fn list(root: &Path, dirs: &[PathBuf], query: &str) -> Vec<String> {
        let found = search(dirs, query, soon(), &AtomicBool::new(false));
        assert!(!found.more && !found.partial);
        let mut rows = vec![];
        for (path, lines) in &found.files {
            let name = path.strip_prefix(root).unwrap().iter().collect::<Vec<_>>();
            let name = name.join(OsStr::new("/")).to_string_lossy().into_owned();
            for (number, Line { column, text, hit }) in lines {
                let (before, rest) = text.split_at(hit.start);
                let (hit, after) = rest.split_at(hit.len());
                rows.push(format!("{name}:{number}:{column} {before}[{hit}]{after}"));
            }
        }
        rows
    }

    #[test]
    fn git_folders_list_what_people_write_and_run_nothing() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = normalise(dir.path())?;
        let (shop, lib) = (root.join("shop"), root.join("lib"));
        write(&lib, &[("rates.txt", "Åland rate\n")])?;
        run(&lib, &["init", "-q"])?;
        run(&lib, &["add", "."])?;
        run(&lib, &["commit", "-qm", "lib"])?;
        let long = format!("{}ÅLAND{}\n", "x".repeat(300_000), "y".repeat(300_000));
        write(
            &shop,
            &[
                (".gitignore", "*.log\nbuild/\n"),
                ("src/a.rs", "// one\r\n\tlet rate = åland(); // Åland\r\n"),
                ("kept.log", "åland was added by force\n"),
                ("--help.md", "a -e åland b\n"),
                ("src/bin.dat", "åland\0\n"),
                ("web/app.min.js", &long),
            ],
        )?;
        run(&shop, &["init", "-q"])?;
        run(&shop, &["add", "."])?;
        run(&shop, &["add", "-f", "kept.log"])?;
        run(
            &shop,
            &["submodule", "--quiet", "add", lib.to_str().unwrap(), "sub"],
        )?;
        run(&shop, &["commit", "-qm", "shop"])?;
        write(
            &shop,
            &[
                ("new.log", "åland ignored\n"),
                ("build/out.js", "åland ignored\n"),
                ("untracked.md", "To Åland\n"),
                ("nested/inner.md", "In Åland\n"),
                ("nested/deep/x.md", "åland\n"),
            ],
        )?;
        // Longer than any file that opens here, and a file with as many lines as are listed.
        let huge = format!("Wombat{}\nwombat\n", "x".repeat(2_200_000));
        let full = "zebra\n".repeat(LINES_IN_FILE);
        write(&shop, &[("huge.txt", &huge), ("sub.txt", &full)])?;
        run(&shop, &["add", "sub.txt"])?;
        #[cfg(unix)]
        write(&shop, &[("od\"d\n\u{1b}[1mname:3:\t.md", "åland\n")])?;
        run(&shop.join("nested"), &["init", "-q"])?;
        // What a hostile repository could set to run a command or to change the output.
        let trap = root.join("trap");
        let touch = format!("touch '{}';", trap.display());
        for (key, value) in [
            ("core.pager", touch.as_str()),
            ("core.fsmonitor", &touch),
            ("pager.grep", &touch),
            ("diff.x.textconv", &touch),
            ("filter.x.clean", &touch),
            ("filter.x.smudge", &touch),
            ("alias.grep", &format!("!{touch}")),
            ("grep.patternType", "perl"),
            ("grep.fullName", "true"),
            ("grep.column", "true"),
            ("color.ui", "always"),
            ("submodule.recurse", "true"),
        ] {
            run(&shop, &["config", key, value])?;
        }
        write(&shop, &[(".gitattributes", "*.md diff=x filter=x\n")])?;

        let ws = scan(vec![shop.clone()]);
        // Only the search counts here. Git status can use the filters above.
        let _ = fs::remove_file(&trap);
        let found = list(&shop, &ws.tabs(), "åLAND");
        let (long, found): (Vec<_>, Vec<_>) = found
            .into_iter()
            .partition(|row| row.starts_with("web/app.min.js:1:300001 …x"));
        assert!(long.len() == 1 && long[0].contains("x[ÅLAND]y") && long[0].len() < 300);
        let mut expected = vec![
            "--help.md:1:6 a -e [åland] b",
            "kept.log:1:1 [åland] was added by force",
            "nested/deep/x.md:1:1 [åland]",
            "nested/inner.md:1:4 In [Åland]",
            "src/a.rs:2:13 let rate = [åland](); // Åland",
            "sub/rates.txt:1:1 [Åland] rate",
            "untracked.md:1:4 To [Åland]",
        ];
        if cfg!(unix) {
            expected.insert(4, "od\"d\n\u{1b}[1mname:3:\t.md:1:1 [åland]");
        }
        assert_eq!(found, expected);
        let rows = list(&shop, &ws.tabs(), "WOMBAT");
        assert!(rows.len() == 2 && rows[1] == "huge.txt:2:1 [wombat]");
        assert_eq!(list(&shop, &ws.tabs(), "zebra").len(), LINES_IN_FILE);
        // Text is only ever text, and a folder inside a repository follows its rules.
        assert_eq!(
            list(&shop, &ws.tabs(), "-e å"),
            ["--help.md:1:3 a [-e å]land b"]
        );
        assert!(list(&shop, &ws.tabs(), "--open-files-in-pager=touch").is_empty());
        assert!(list(&shop, &ws.tabs(), "l.nd").is_empty());
        let src = list(&shop, &[shop.join("src")], "let RATE");
        assert_eq!(src, ["src/a.rs:2:2 [let rate] = åland(); // Åland"]);
        let build = list(&shop, &[shop.join("build")], "åland");
        assert_eq!(build, ["build/out.js:1:1 [åland] ignored"]);
        assert!(!trap.exists());
        // A new repository can ignore everything except what it names.
        let new = root.join("new");
        write(
            &new,
            &[
                (".gitignore", "*\n!*.md\n"),
                ("a.md", "åland\n"),
                ("b.log", "åland\n"),
            ],
        )?;
        run(&new, &["init", "-q"])?;
        assert_eq!(
            list(&new, std::slice::from_ref(&new), "åland"),
            ["a.md:1:1 [åland]"]
        );
        Ok(())
    }
    #[test]
    fn only_the_first_byte_order_mark_is_outside_the_editor_columns() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = normalise(dir.path())?;
        let roots = std::slice::from_ref(&root);
        write(
            &root,
            &[("a.txt", "\u{feff}\u{feff}hit\r\n\u{feff}ä hit\r\nhit")],
        )?;
        let doc = Document::open(root.join("a.txt"), roots)?;
        assert_eq!(doc.text(), "\u{feff}hit\n\u{feff}ä hit\nhit");
        let expected = ["a.txt:1:2 [hit]", "a.txt:2:4 ä [hit]", "a.txt:3:1 [hit]"];
        assert_eq!(list(&root, roots, "hit"), expected);
        run(&root, &["init", "-q"])?;
        assert_eq!(list(&root, roots, "hit"), expected);
        Ok(())
    }

    #[test]
    fn a_truncated_git_line_never_invents_a_match_at_column_one() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = normalise(dir.path())?;
        run(&root, &["init", "-q"])?;
        let text = format!(
            "{}needle\nÅland needle\n",
            "a".repeat(DOCUMENT_LIMIT as usize)
        );
        write(&root, &[("long.txt", &text), ("other.txt", "a needle\n")])?;
        let found = search(
            std::slice::from_ref(&root),
            "needle",
            soon(),
            &AtomicBool::new(false),
        );
        let lines = &found.files[&root.join("long.txt")];
        assert_eq!(lines.keys().copied().collect::<Vec<_>>(), [2]);
        let second = &lines[&2];
        assert_eq!(second.column, 7);
        assert_eq!(&second.text[second.hit.clone()], "needle");
        assert_eq!(found.files[&root.join("other.txt")][&1].column, 3);
        assert!(found.partial && !found.more);
        Ok(())
    }

    #[test]
    fn the_first_line_past_the_limit_does_not_add_an_empty_file() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = normalise(dir.path())?;
        let full = "hit\n".repeat(LINES_IN_FILE);
        for n in 0..=LINES / LINES_IN_FILE {
            write(&root, &[(&format!("{n}.txt"), &full)])?;
        }
        let found = search(&[root], "hit", soon(), &AtomicBool::new(false));
        assert!(found.more && !found.partial);
        assert_eq!(found.files.len(), LINES / LINES_IN_FILE);
        assert!(
            found
                .files
                .values()
                .all(|lines| lines.len() == LINES_IN_FILE)
        );
        Ok(())
    }

    #[test]
    fn a_plain_folder_is_read_like_it_is_listed_and_says_what_is_missing() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = normalise(dir.path())?;
        let much = "total\n".repeat(30);
        write(
            &root,
            &[
                ("\u{feff}a.txt", "\u{feff}The TOTAL\r\n"),
                ("b/repo/in.txt", "total in Git\n"),
                ("b/repo/out.txt", "total\n"),
                ("b/repo/.gitignore", "out.txt\n"),
                ("bin.dat", "total\0"),
                ("node_modules/x/index.js", "total\n"),
                ("huge.txt", &"total ".repeat(400_000)),
            ],
        )?;
        fs::write(root.join("latin.txt"), b"m\xe4\xe4r\xe4 total\n")?;
        run(&root.join("b/repo"), &["init", "-q"])?;
        let ws = scan(vec![root.clone()]);
        let expected = [
            "b/repo/in.txt:1:1 [total] in Git",
            "latin.txt:1:7 m\u{fffd}\u{fffd}r\u{fffd} [total]",
            "\u{feff}a.txt:1:5 The [TOTAL]",
        ];
        assert_eq!(list(&root, &ws.tabs(), "total"), expected);

        for n in 0..12 {
            write(&root, &[(&format!("many/{n}.txt"), &much)])?;
        }
        let limits = |until, stop| {
            let found = search(&ws.tabs(), "total", until, &AtomicBool::new(stop));
            let lines = found.files.values().map(BTreeMap::len);
            let most = lines.clone().max().unwrap_or_default();
            (lines.sum(), most, found.more, found.partial)
        };
        assert_eq!(limits(soon(), false), (LINES, LINES_IN_FILE, true, false));
        assert_eq!(limits(Instant::now(), false), (0, 0, false, true));
        assert_eq!(limits(soon(), true), (0, 0, false, false));
        Ok(())
    }
}
