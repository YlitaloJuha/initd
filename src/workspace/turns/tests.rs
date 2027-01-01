//! Undoing in real repositories in which something is unusual, or happens at a bad moment.
use super::*;
use crate::{model::normalise, workspace::fixture_git};
use std::{os::unix::fs::MetadataExt, sync::atomic::Ordering};

struct Project {
    _dir: tempfile::TempDir,
    root: PathBuf,
    store: PathBuf,
}
impl Project {
    /// A repository with a commit of what this makes.
    fn new(script: &str) -> Result<Self> {
        let dir = tempfile::tempdir()?;
        let top = normalise(dir.path())?;
        let new = Self {
            root: top.join("shop"),
            store: top.join("changes"),
            _dir: dir,
        };
        fs::create_dir(&new.root)?;
        fixture_git(&new.root, &["init", "-q", "-b", "main"])?;
        new.sh(script)?;
        fixture_git(&new.root, &["add", "."])?;
        fixture_git(&new.root, &["commit", "-qm", "Base", "--allow-empty"])?;
        Ok(new)
    }
    fn sh(&self, script: &str) -> Result<()> {
        let mut sh = Command::new("/bin/sh");
        let done = sh.current_dir(&self.root).args(["-ec", script]).output()?;
        ensure!(done.status.success(), "{script}: {done:?}");
        Ok(())
    }
    /// Returns the ID of the changes that a turn with this script made.
    fn reply(&self, script: &str) -> Result<String> {
        let before = begin(std::slice::from_ref(&self.root), &self.store).context("No reading")?;
        self.sh(script)?;
        let (changes, _) = finish(before, &self.store).context("No changes")?;
        Ok(changes.id)
    }
    fn listed(&self, id: &str) -> Result<Vec<String>> {
        let rows = rows(&open(&self.store, id)?);
        Ok(rows.iter().map(|(s, name)| format!("{s} {name}")).collect())
    }
    /// Does what the list offers. Returns what was left alone.
    fn undo(&self, id: &str, redo: bool) -> Result<Vec<String>> {
        let plan = restore(&self.store, id, redo, &[], None)?;
        let chosen = plan.done.into_iter().collect();
        let outcome = restore(&self.store, id, redo, &[], Some(&chosen))?;
        let rows = rows(&open(&self.store, id)?);
        let left = plan.left.iter().chain(&outcome.left);
        Ok(left
            .map(|(n, why)| format!("{} {why}", rows[*n].1))
            .collect())
    }
    /// What the person has: every name as it is on disk, with the content. On exFAT and FAT
    /// a Mac keeps the attributes of a file in one that it hides.
    fn files(&self) -> BTreeMap<String, String> {
        let entries = walkdir::WalkDir::new(&self.root).into_iter();
        let entries = entries.filter_entry(|e| e.file_name() != ".git").flatten();
        let hidden = |e: &walkdir::DirEntry| e.file_name().to_string_lossy().starts_with("._");
        let files = entries.filter(|e| e.file_type().is_file() && !hidden(e));
        let row = |e: walkdir::DirEntry| {
            let name = e.path().strip_prefix(&self.root).unwrap();
            let text = fs::read_to_string(e.path()).unwrap();
            (name.to_string_lossy().into(), text)
        };
        files.map(row).collect()
    }
}

/// Git can be set to tell names apart that the disk does not.
#[test]
fn a_file_with_two_spellings_is_one_file() -> Result<()> {
    for (key, old, new) in [
        ("core.ignorecase", "Notes.md", "notes.md"),
        ("core.precomposeunicode", "\u{e4}.md", "a\u{308}.md"),
    ] {
        let p = Project::new(&format!("echo Base > {old}"))?;
        fixture_git(&p.root, &["config", key, "false"])?;
        p.sh(&format!("echo Mine > {old}"))?;
        let before = p.files();
        let id = p.reply(&format!("mv {old} x; mv x {new}"))?;
        assert_eq!(p.listed(&id)?.len(), 2);
        assert!(p.undo(&id, false)?.is_empty());
        assert_eq!(p.files(), before);
    }
    Ok(())
}

/// Editors put a new file in the place of the old one, and can do that at any moment.
#[test]
fn what_is_saved_during_an_undo_stays() -> Result<()> {
    let p = Project::new("for n in $(seq 40); do echo Base > $n; done")?;
    for _ in 0..4 {
        let id = p.reply("for n in $(seq 80); do echo Agent > $n; done")?;
        let plan = restore(&p.store, &id, false, &[], None)?.done;
        let done = AtomicBool::new(false);
        let edit = &|editor: usize| {
            let mut names: Vec<_> = (editor..80).step_by(4).map(|n| n * 37 % 80 + 1).collect();
            names.retain(|name| {
                let temp = p.store.join(format!("editor {editor}"));
                fs::write(&temp, "Mine\n").unwrap();
                thread::sleep(Duration::from_millis(10));
                let save = || fs::rename(temp, p.root.join(name.to_string())).is_ok();
                !done.load(Ordering::SeqCst) && save()
            });
            names
        };
        let saved = thread::scope(|s| {
            let editors = [0, 1, 2, 3].map(|n| s.spawn(move || edit(n)));
            restore(&p.store, &id, false, &[], Some(&plan.into_iter().collect()))?;
            done.store(true, Ordering::SeqCst);
            anyhow::Ok(editors.map(|e| e.join().unwrap()).concat())
        })?;
        let files = p.files();
        for name in saved {
            let text = files.get(&name.to_string()).map(|text| &**text);
            assert_eq!(text, Some("Mine\n"), "{name}");
        }
        p.sh("rm *; git checkout -q .")?;
    }
    Ok(())
}

/// The work of the person can be in a file that the reply only moved.
#[test]
fn a_moved_file_stays_while_its_old_place_is_taken() -> Result<()> {
    let p = Project::new("echo Mine > plan.md; mkdir locked; echo Mine too > locked/list.md")?;
    let id = p.reply("mv plan.md docs.md; mv locked/list.md list.md; echo x > new.md")?;
    p.sh("echo Another > plan.md")?;
    let left = p.undo(&id, false)?;
    let why = "docs.md It has the content of plan.md, which cannot be put back.";
    assert_eq!(left, ["plan.md Another file has its name now.", why]);
    let files = p.files();
    let names: Vec<_> = files.keys().map(|name| &**name).collect();
    assert_eq!(names, ["docs.md", "locked/list.md", "plan.md"]);
    assert_eq!(files["docs.md"], "Mine\n");

    // The place can also be lost while the undo runs.
    let id = p.reply("mv locked/list.md list.md")?;
    let plan = restore(&p.store, &id, false, &[], None)?.done;
    assert_eq!(plan.len(), 2);
    p.sh("chmod 555 locked")?;
    let file = p.root.join("list.md").metadata()?.ino();
    let outcome = restore(&p.store, &id, false, &[], Some(&plan.into_iter().collect()))?;
    p.sh("chmod 755 locked")?;
    assert_eq!((outcome.done.len(), outcome.left.len()), (0, 2));
    assert_eq!(
        p.root.join("list.md").metadata()?.ino(),
        file,
        "it was not touched"
    );
    // Nothing of it was undone, so it can be tried again.
    assert!(p.undo(&id, false)?.is_empty());
    assert_eq!(p.files()["locked/list.md"], "Mine too\n");
    Ok(())
}

#[test]
fn a_link_in_place_of_the_folder_is_not_followed() -> Result<()> {
    let p = Project::new("echo Base > a.txt")?;
    let id = p.reply("echo Agent > a.txt")?;
    p.sh("cd ..; mv shop elsewhere; ln -s elsewhere shop")?;
    let left = p.undo(&id, false)?;
    assert_eq!(left, ["a.txt Its folder was moved or removed."]);
    assert_eq!(p.files()["a.txt"], "Agent\n");
    Ok(())
}

#[test]
fn reading_adds_nothing_to_a_sparse_repository() -> Result<()> {
    let p = Project::new("mkdir -p src far; echo Base | tee src/a.txt far/b.txt")?;
    p.sh("git sparse-checkout set --cone --sparse-index src; echo Mine > src/a.txt; git add src")?;
    let objects = || walkdir::WalkDir::new(p.root.join(".git/objects")).into_iter();
    let before = objects().count();
    let id = p.reply("echo Agent > src/a.txt")?;
    assert_eq!(objects().count(), before);
    assert_eq!(p.listed(&id)?, ["M src/a.txt"]);
    Ok(())
}

/// The editor knows a file by its name on disk, which Git can spell in another way.
#[test]
fn unsaved_edits_are_found_under_every_spelling() -> Result<()> {
    for (git, disk) in [("\u{e4}.md", "a\u{308}.md"), ("notes.md", "Notes.md")] {
        let p = Project::new(&format!("echo Base > {git}; ln -s nowhere link"))?;
        p.sh(&format!("mv {git} x; mv x {disk}"))?;
        let id = p.reply(&format!("echo Agent > {disk}; ln -sfn {disk} link"))?;
        let unsaved = [normalise(&p.root.join(disk))?];
        let plan = restore(&p.store, &id, false, &unsaved, None)?;
        assert_eq!((plan.done.len(), plan.left.len()), (1, 1));
        assert_eq!(plan.left[0].1, "It has unsaved edits in the editor.");
    }
    Ok(())
}

/// initd can end at any moment. The test runs itself again and ends that process.
#[test]
fn an_undo_that_is_cut_short_can_be_taken_back_and_repeated() -> Result<()> {
    const JOB: &str = "INITD_TEST_UNDO";
    if let Ok(job) = std::env::var(JOB) {
        let (id, store) = job.split_once(' ').unwrap();
        let plan = restore(Path::new(store), id, false, &[], None)?.done;
        let chosen = plan.into_iter().collect();
        restore(Path::new(store), id, false, &[], Some(&chosen))?;
        return Ok(());
    }
    let p = Project::new(
        "for n in $(seq 60); do echo Base > $n; done; mkdir 0 y; echo 1 | tee 0/one y/one z",
    )?;
    let before = p.files();
    let id = p.reply(
        "for n in $(seq 60); do echo Agent > $n; done; rm -r 0 y z; mkdir z; echo 2 | tee y z/two",
    )?;
    let after = p.files();
    let mut again = crate::test_support::this_test()?;
    again.env(JOB, format!("{id} {}", p.store.display()));
    let mut again = again.stdout(std::process::Stdio::null()).spawn()?;
    let start = std::time::Instant::now();
    while !p.root.join("0/one").exists() {
        ensure!(again.try_wait()?.is_none(), "It ended by itself");
        if start.elapsed() > Duration::from_secs(30) {
            again.kill()?;
            again.wait()?;
            anyhow::bail!("Timed out waiting for the first file to be restored");
        }
        thread::sleep(Duration::from_millis(1));
    }
    again.kill()?;
    again.wait()?;
    // What was about to take the place of a file can be left.
    p.sh("rm -f .tmp*")?;
    assert!(busy(&open(&p.store, &id)?));
    assert!(p.files() != before && p.files() != after);
    for (redo, wanted) in [(true, after), (false, before)] {
        assert!(p.undo(&id, redo)?.is_empty());
        assert_eq!(p.files(), wanted);
        assert!(p.root.join("0").exists() != redo);
        assert!(!busy(&open(&p.store, &id)?));
    }
    Ok(())
}

/// Git tells by the second and the size whether a file was written again since it was read.
#[test]
fn a_file_written_twice_in_a_second_comes_back_as_it_was() -> Result<()> {
    let p = Project::new("echo Base > a.txt; for n in $(seq 30); do mkfile -n 10m big$n; done")?;
    let at = |part: Duration| loop {
        let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH);
        if (part..part + Duration::from_millis(9))
            .contains(&Duration::from_nanos(now.unwrap().subsec_nanos().into()))
        {
            break;
        }
        thread::sleep(Duration::from_millis(3));
    };
    at(Duration::from_millis(650));
    p.sh("echo Base > a.txt")?;
    let before = thread::scope(|s| {
        // The large files keep Git busy until the next second.
        s.spawn(|| {
            at(Duration::from_millis(940));
            p.sh("echo Mine > a.txt").unwrap();
        });
        begin(std::slice::from_ref(&p.root), &p.store)
    });
    finish(before.context("No reading")?, &p.store);
    let id = p.reply("sleep 1; echo Agent > a.txt")?;
    p.undo(&id, false)?;
    assert_eq!(fs::read_to_string(p.root.join("a.txt"))?, "Mine\n");
    Ok(())
}

/// A program that another test starts at the same moment holds our locks until it runs.
fn pruned(store: &Path, copies: &Path) -> bool {
    (0..200).any(|n| {
        thread::sleep(Duration::from_millis(n.min(20)));
        prune(store);
        !copies.exists()
    })
}

#[test]
fn old_copies_are_not_deleted_while_something_needs_them() -> Result<()> {
    let p = Project::new("echo Base > a.txt")?;
    let id = p.reply("for n in $(seq 40); do echo Agent > $n; done")?;
    let old = SystemTime::now() - KEEP * 2;
    let age = || -> Result<()> {
        for entry in walkdir::WalkDir::new(&p.store).into_iter().flatten() {
            fs::File::open(entry.path())?.set_modified(old)?;
        }
        Ok(())
    };
    let running = begin(std::slice::from_ref(&p.root), &p.store).context("No reading")?;
    age()?;
    prune(&p.store);
    let read = running[0].cache.clone();
    assert!(read.exists() && open(&p.store, &id).is_err());
    drop(running);
    assert!(pruned(&p.store, &read));
    Ok(())
}

/// Another turn in the same folder can end first, when much was read into it over time.
#[test]
fn a_turn_keeps_its_copies_until_it_ends() -> Result<()> {
    let p = Project::new("echo Base > a.txt")?;
    p.sh("echo Mine > a.txt")?;
    let before = begin(std::slice::from_ref(&p.root), &p.store).context("No reading")?;
    let copies = before[0].cache.clone();
    fs::File::create(copies.join("large"))?.set_len(2 * COPY_LIMIT + 1)?;
    prune(&p.store);
    p.sh("echo Agent > a.txt")?;
    let id = finish(before, &p.store).context("No changes")?.0.id;
    assert!(pruned(&p.store, &copies));
    assert!(p.undo(&id, false)?.is_empty());
    assert_eq!(p.files()["a.txt"], "Mine\n");
    Ok(())
}

#[test]
fn a_file_can_come_back_where_the_reply_made_a_folder() -> Result<()> {
    let p = Project::new("echo Base > notes")?;
    let before = p.files();
    let id = p.reply("rm notes; mkdir -p Notes/old; echo Agent > Notes/old/x")?;
    assert!(p.undo(&id, false)?.is_empty());
    assert_eq!(p.files(), before);
    Ok(())
}

#[test]
fn a_folder_comes_back_where_the_reply_put_a_link() -> Result<()> {
    let p = Project::new("mkdir data; echo Base > data/x")?;
    let before = p.files();
    let id = p.reply("rm -r data; mkdir ../other; echo Other > ../other/x; ln -s ../other data")?;
    assert!(p.undo(&id, false)?.is_empty());
    assert_eq!(p.files(), before);
    assert_eq!(fs::read_to_string(p.root.join("../other/x"))?, "Other\n");
    Ok(())
}

/// Between the question and the answer everything can change.
#[test]
fn a_moved_file_that_was_touched_since_is_not_called_undone() -> Result<()> {
    let p = Project::new("mkdir locked; echo Mine > locked/a; echo Mine too > locked/b")?;
    let id = p.reply("mv locked/a a; mv locked/b b")?;
    let plan = restore(&p.store, &id, false, &[], None)?.done;
    assert_eq!(plan.len(), 4);
    p.sh("chmod 555 locked; echo More >> a; rm b")?;
    let before = p.files();
    let outcome = restore(&p.store, &id, false, &[], Some(&plan.into_iter().collect()))?;
    p.sh("chmod 755 locked")?;
    assert_eq!(p.files(), before);
    let a = p.listed(&id)?.iter().position(|row| row == "A a").unwrap();
    let left = outcome.left.iter().find(|(n, _)| *n == a);
    assert_eq!(left.map(|(_, why)| &**why), Some("It was changed since."));
    Ok(())
}

#[test]
fn a_file_moved_to_another_repository_stays_too() -> Result<()> {
    let p = Project::new("echo Mine > plan.md")?;
    let other = p.root.with_file_name("other");
    fs::create_dir(&other)?;
    fixture_git(&other, &["init", "-q"])?;
    let folders = [p.root.clone(), other.clone()];
    for folders in [folders.clone(), [folders[1].clone(), folders[0].clone()]] {
        let before = begin(&folders, &p.store).context("No reading")?;
        p.sh("cat plan.md > ../other/plan.md; rm plan.md")?;
        let id = finish(before, &p.store).context("No changes")?.0.id;
        p.sh("echo Another > plan.md")?;
        p.undo(&id, false)?;
        assert_eq!(fs::read_to_string(other.join("plan.md"))?, "Mine\n");
        p.sh("mv ../other/plan.md .")?;
    }
    Ok(())
}

/// Agents put worktrees inside a project and take them away when they are done.
#[test]
fn a_repository_that_is_gone_does_not_hide_or_hold_the_others() -> Result<()> {
    let p = Project::new("echo Base > a.txt; echo .trees/ > .gitignore")?;
    p.sh("git worktree add -q .trees/one; echo One > .trees/one/a.txt")?;
    let id = p.reply("cp .trees/one/a.txt .; git worktree remove --force .trees/one")?;
    assert_eq!(p.listed(&id)?, ["M a.txt"]);

    p.sh("git worktree add -q .trees/two")?;
    let id = p.reply("echo Two | tee a.txt .trees/two/a.txt")?;
    p.sh("git worktree remove --force .trees/two")?;
    let left = p.undo(&id, false)?;
    assert_eq!(left, ["two/a.txt Its folder was moved or removed."]);
    assert_eq!(p.files()["a.txt"], "One\n");
    Ok(())
}

/// A folder full of data must not take away the row, or what a reply can say about the rest.
#[test]
fn what_is_too_much_to_copy_is_only_named_when_it_changed() -> Result<()> {
    let p = Project::new("echo Base > a.txt")?;
    let data = |name: &str| -> Result<()> {
        for n in 0..COPY_LIMIT / FILE_LIMIT + 2 {
            let file = fs::File::create(p.root.join(format!("{name}{n}")))?;
            file.set_len(FILE_LIMIT - 10)?;
        }
        Ok(())
    };
    data("mine")?;
    let before = begin(std::slice::from_ref(&p.root), &p.store).context("No reading")?;
    p.sh("echo Agent > a.txt; echo x >> mine1; chmod +x mine2")?;
    data("theirs")?;
    let id = finish(before, &p.store).context("No changes")?.0.id;
    let rows = p.listed(&id)?;
    assert_eq!(rows[..3], ["M a.txt", "M mine1", "M mine2"]);
    assert!(rows.len() > 20 && rows[3..].iter().all(|row| row.starts_with("A theirs")));
    // The small files still have their copies.
    let left = p.undo(&id, false)?;
    assert!(left.contains(&format!("mine1 {MANY}")));
    assert_eq!(fs::read_to_string(p.root.join("a.txt"))?, "Base\n");
    Ok(())
}

/// Every object and file below this folder, unpacked, as one text.
fn stored(store: &Path) -> Result<String> {
    let mut text = String::new();
    for entry in walkdir::WalkDir::new(store).into_iter().flatten() {
        if entry.file_type().is_file() {
            text += &String::from_utf8_lossy(&fs::read(entry.path())?);
        }
        if entry.file_type().is_dir() && entry.path().join("HEAD").is_file() {
            // What is committed in the project is not a copy.
            let _ = fs::remove_file(entry.path().join("objects/info/alternates"));
            let mut git = Command::new("git");
            git.arg("--git-dir").arg(entry.path());
            let all = ["--batch-all-objects", "--batch=%(objectname)", "--buffer"];
            let all = git.arg("cat-file").args(all).output()?;
            ensure!(all.status.success(), "{all:?}");
            text += &String::from_utf8_lossy(&all.stdout);
        }
    }
    Ok(text)
}

#[test]
fn files_for_keys_are_named_but_never_copied() -> Result<()> {
    let p = Project::new("echo KEY= > .env.example; echo OLD=made-up-1 > prod.pem")?;
    p.sh("echo OLD=made-up-2 | tee .env prod.pem; echo OLD=made-up-3 > .env.local")?;
    let id = p.reply(
        "echo NEW=made-up-4 | tee .env prod.pem; rm .env.local; mkdir a; echo made-up-5 > a/ID_RSA
         echo KEY=x > .env.example; echo Agent > notes.md",
    )?;
    let rows = [
        "M .env",
        "M .env.example",
        "D .env.local",
        "A a/ID_RSA",
        "A notes.md",
        "M prod.pem",
    ];
    assert_eq!(p.listed(&id)?, rows);
    let repos = open(&p.store, &id)?;
    let shown = lines(&p.store, &id, &repos, 0)?;
    assert!(matches!(&shown[..], [row] if row.text == KEYS && !row.numbered()));
    let text = stored(&p.store)?;
    assert!(text.contains("Agent") && text.contains("KEY=x"));
    assert!(!text.contains("made-up"));

    let names = [".env", ".env.local", "a/ID_RSA", "prod.pem"];
    let mut left = p.undo(&id, false)?;
    left.sort();
    assert_eq!(left, names.map(|name| format!("{name} {KEYS}")));
    let files = p.files();
    assert_eq!(files[".env"], "NEW=made-up-4\n");
    assert_eq!(files[".env.example"], "KEY=\n");
    assert!(!files.contains_key("notes.md"));
    Ok(())
}

/// The file for keys cannot come back, so its content must not go from where it is now.
#[test]
fn an_undo_does_not_remove_what_was_in_a_file_for_keys() -> Result<()> {
    let p = Project::new("echo Base > settings.txt")?;
    let other = p.root.with_file_name("other");
    fs::create_dir(&other)?;
    fixture_git(&other, &["init", "-q"])?;
    let folders = [other.clone(), p.root.clone()];
    p.sh("echo A=made-up-1 > .env; echo B=made-up-22 > .env.b; echo C=made-up-333 > .env.c; touch .env.d")?;
    let before = begin(&folders, &p.store).context("No reading")?;
    p.sh(
        "cat .env > new.txt; cat .env.b > settings.txt; cat .env.c > ../other/new.txt; rm .env*
         touch empty",
    )?;
    let id = finish(before, &p.store).context("No changes")?.0.id;
    assert!(!stored(&p.store)?.contains("made-up"));
    let left = p.undo(&id, false)?;
    assert_eq!(left.iter().filter(|row| row.ends_with(SAME)).count(), 3);
    let files = p.files();
    assert_eq!(files["new.txt"], "A=made-up-1\n");
    assert_eq!(files["settings.txt"], "B=made-up-22\n");
    assert!(!files.contains_key("empty"));
    assert_eq!(
        fs::read_to_string(other.join("new.txt"))?,
        "C=made-up-333\n"
    );
    Ok(())
}

/// Git can have the content of a file for keys, or get it during the reply.
#[test]
fn what_was_in_a_file_for_keys_stays_when_git_has_it_too() -> Result<()> {
    let tracked = "echo A=made-up > .env";
    let settings = "echo A=made-up > .env; echo Base > config.txt";
    let ignored = "echo .env > .gitignore; echo A=made-up > .env";
    let copy = "cat .env > config.txt; rm .env";
    let commit = "git -c user.name=A -c user.email=a@example.com commit -qm Agent";
    for (base, then, reply) in [
        (tracked, "", copy),
        (settings, "", copy),
        (tracked, "", "mv .env config.txt"),
        (tracked, "", "git mv .env config.txt"),
        ("", "echo A=made-up > .env; git add .env", copy),
        ("", tracked, &format!("{copy}; git add config.txt")),
        (
            "",
            tracked,
            &format!("{copy}; git add config.txt; {commit}"),
        ),
        (ignored, "", copy),
    ] {
        let p = Project::new(base)?;
        p.sh(then)?;
        let id = p.reply(&format!("{reply}; echo Agent > notes.md"))?;
        assert!(!stored(&p.store)?.contains("made-up"), "{base} {reply}");
        assert!(!keys_changed(&open(&p.store, &id)?), "{base} {reply}");
        let left = p.undo(&id, false)?;
        assert!(left.contains(&format!("config.txt {SAME}")), "{left:?}");
        let files = p.files();
        assert_eq!(files["config.txt"], "A=made-up\n", "{base} {reply}");
        assert!(!files.contains_key("notes.md"));
    }
    Ok(())
}

/// What was changed on the way is not recognised, so the question before an undo warns.
#[test]
fn a_reply_tells_whether_the_content_of_a_file_for_keys_went() -> Result<()> {
    for ignored in ["", ".env*"] {
        for (reply, went) in [
            ("sed s/A/B/ .env > config.txt; rm .env", true),
            ("cat .env .env.b > config.txt; rm .env*", true),
            ("cut -d= -f2 .env.b > config.yml; echo > .env.b", true),
            ("sed s/2/3/ .env.b > new; cat new > .env.b", true),
            ("echo Agent > notes.md", false),
            ("cat .env > config.txt", false),
            ("echo D=made-up-4 >> .env; echo Agent > notes.md", false),
            ("echo C=made-up-3 > .env.c; echo Agent > notes.md", false),
        ] {
            let p = Project::new(&format!("echo '{ignored}' > .gitignore"))?;
            p.sh("echo A=made-up-1 > .env; echo B=made-up-2 > .env.b")?;
            let id = p.reply(reply)?;
            let repos = open(&p.store, &id)?;
            assert_eq!(keys_changed(&repos), went, "{ignored} {reply}");
        }
    }
    Ok(())
}

/// Keynote's files end like those for private keys.
#[test]
fn slides_are_copied() -> Result<()> {
    let p = Project::new("printf 'PK\\003\\004Base' > Slides.key; echo Base > server.key")?;
    let id = p.reply("printf 'PK\\003\\004Agent' > Slides.key; echo Agent > server.key")?;
    assert_eq!(p.undo(&id, false)?, [format!("server.key {KEYS}")]);
    assert_eq!(p.files()["Slides.key"], "PK\u{3}\u{4}Base");
    Ok(())
}

#[test]
fn names_of_files_for_keys() {
    for name in [
        ".env",
        "api/.env.production",
        ".ENV",
        ".env~",
        ".env-prod",
        ".env.example.local",
        ".envrc",
        ".dev.vars",
        "deploy/prod.env",
        "certs/Server.KEY",
        "certs/example.com.pem",
        "id_ed25519_sk",
        "work.ppk",
        ".npmrc",
        ".aws/credentials",
        "credentials-prod.json",
        "credentials.toml",
        ".streamlit/secrets.toml",
        "secrets.prod.yaml",
        "service-account.json",
        "serviceAccountKey.json",
        "service_account.json",
        "client_secret_1.apps.json",
        "shop-firebase-adminsdk-1.json",
        "prod.tfvars",
        "terraform.tfstate.backup",
        "app.keystore",
    ] {
        assert!(holds_keys(name), "{name}");
    }
    for name in [
        ".env.example",
        ".env.local.sample",
        ".env.dist",
        ".env.defaults",
        ".env.schema",
        "example.env",
        "sample.env",
        "example.tfvars",
        "terraform.tfvars.example",
        ".dev.vars.example",
        ".env/lib/site.py",
        ".environment",
        "environment.ts",
        "keys.ts",
        "credentials.ts",
        "credentials.schema.json",
        "locales/en/credentials.json",
        "src/i18n/secrets.yaml",
        "secretsmanager.json",
        "docs/credentials",
        "id_rsa.pub",
        "package.json",
    ] {
        assert!(!holds_keys(name), "{name}");
    }
}

/// Whoever can write to the profile must not reach other files through it.
#[test]
fn a_changed_list_leads_to_no_file_outside_the_project() -> Result<()> {
    let p = Project::new("echo Base > a; echo Agent > ../outside")?;
    let id = p.reply("echo Agent > a")?;
    let list = p.store.join(&id).join("changes.json");
    let text = fs::read_to_string(&list)?;
    let odd = text.replace(r#""path":"a""#, r#""path":"../outside""#);
    assert_ne!(odd, text);
    fs::write(&list, odd)?;
    assert_eq!(
        p.undo(&id, false)?,
        ["../outside Its name is not valid here."]
    );
    p.sh("[ \"$(cat ../outside)\" = Agent ]")?;
    for id in ["../shop", "/", ""] {
        let error = open(&p.store, id).err().unwrap().to_string();
        assert_eq!(error, "Invalid reply");
    }
    Ok(())
}

#[cfg(target_os = "macos")]
#[test]
fn a_file_that_comes_back_keeps_its_attributes() -> Result<()> {
    let p = Project::new("echo Base > a")?;
    p.sh("xattr -w dev.initd.test Mine a")?;
    let id = p.reply("echo Agent > a")?;
    assert!(p.undo(&id, false)?.is_empty());
    p.sh("[ \"$(cat a; xattr -p dev.initd.test a)\" = \"$(printf 'Base\\nMine')\" ]")
}

/// A chat without a folder makes files, and the person keeps them elsewhere. Then the
/// changes of the reply can still be taken back there, and made again.
fn undone_after_a_move(volume: Option<&Path>) -> Result<()> {
    let home = tempfile::tempdir()?;
    let top = normalise(home.path())?;
    let place = match volume {
        Some(volume) => tempfile::tempdir_in(volume)?,
        None => tempfile::tempdir_in(&top)?,
    };
    let to = normalise(place.path())?;
    let from = crate::workspace::loose::create(&top)?;
    fixture_git(&from, &["init", "-q", "-b", "main"])?;
    let mut p = Project {
        root: from.clone(),
        store: top.join("changes"),
        _dir: home,
    };
    p.sh("mkdir src; echo Base > src/a; echo Old > gone; echo Same > same; : > empty")?;
    fixture_git(&p.root, &["add", "."])?;
    fixture_git(&p.root, &["commit", "-qm", "Base"])?;
    let before = p.files();
    let id = p.reply("echo Agent > src/a; rm gone empty; mkdir new; echo New > new/b; : > none")?;
    let after = p.files();
    if volume.is_some() {
        let error = fs::rename(from.join("same"), to.join("same")).unwrap_err();
        assert_eq!(error.kind(), std::io::ErrorKind::CrossesDevices);
    }
    assert_eq!(crate::workspace::loose::keep(&from, &to)?, Some(vec![]));
    relocate(&p.store, &id, &from, &to)?;
    p.root = to;
    assert_eq!(p.files(), after);
    for _ in 0..2 {
        assert_eq!(p.undo(&id, false)?, [""; 0]);
        assert_eq!(p.files(), before);
        assert!(!p.root.join("new").exists());
        assert_eq!(p.undo(&id, true)?, [""; 0]);
        assert_eq!(p.files(), after);
    }
    // Somebody else has the name of a file that would come back.
    p.sh("echo Mine > gone")?;
    let left = p.undo(&id, false)?;
    assert_eq!(left, ["gone Another file has its name now."]);
    let now = p.files();
    assert_eq!((&*now["gone"], &*now["src/a"]), ("Mine\n", "Base\n"));
    Ok(())
}

#[test]
fn a_reply_can_be_undone_and_redone_after_its_files_moved() -> Result<()> {
    undone_after_a_move(None)
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "Set INITD_TEST_VOLUME to a writable directory on a second volume"]
fn a_reply_can_be_undone_and_redone_on_a_second_volume() -> Result<()> {
    let (volume, _lock) = crate::test_support::lock_test_volume()?;
    undone_after_a_move(Some(&volume))
}
