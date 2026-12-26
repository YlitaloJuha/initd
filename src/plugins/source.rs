//! Fetch the files of a plugin to list its parts before anyone installs it. Nothing from it runs.
use super::*;
use sha2::{Digest, Sha256};
use std::{
    io::Read,
    sync::atomic::Ordering::{Acquire, Release},
    time::Duration,
};

/// What a source may do to this computer.
struct Limits {
    scheme: &'static str,
    /// A few megabytes of compressed zeros can fill a disk.
    bytes: u64,
    files: usize,
}
const LIMITS: Limits = Limits {
    scheme: "https",
    bytes: 512 * 1024 * 1024,
    files: 50_000,
};

/// All that is fetched to look at one plugin, with one limit for it and what it brings along. It
/// is gone when the look is over.
pub(super) struct Files {
    all: tempfile::TempDir,
    limits: Limits,
}
impl Files {
    pub fn new() -> Result<Self> {
        Ok(Self {
            all: tempfile::tempdir()?,
            limits: LIMITS,
        })
    }

    /// The folder of a plugin at the exact commit of the marketplace.
    pub fn fetch(
        &self,
        name: &str,
        (url, path, commit): (&str, &str, &str),
        cancel: &AtomicBool,
    ) -> Result<PathBuf> {
        ensure!(
            self.limits.scheme != "https" || page(url).is_some() && !url.contains(['?', '#']),
            "Its source is not a public web address"
        );
        // Each has a folder of its own, as two can have the same name.
        let dir = tempfile::tempdir_in(self.all.path())?.keep();
        let all = self.all.path();
        get(&self.limits, name, (url, path, commit), (all, &dir), cancel)
    }
}

fn get(
    limits: &Limits,
    name: &str,
    (url, path, commit): (&str, &str, &str),
    (all, dir): (&Path, &Path),
    cancel: &AtomicBool,
) -> Result<PathBuf> {
    ensure!(
        [40, 64].contains(&commit.len()) && commit.chars().all(|c| c.is_ascii_hexdigit()),
        "The marketplace names no exact version"
    );
    let inside = within(path)?;
    // The plugin is alone in one folder and what initd gives to Git is in another. Its name
    // comes from the internet, so it must never lead to the settings or hooks.
    let (files, own) = (dir.join("files"), dir.join("git"));
    std::fs::create_dir(&files)?;
    std::fs::create_dir(&own)?;
    // A plugin without a manifest is called after its folder.
    let root = files.join(name);
    std::fs::create_dir(&root)?;
    let exe = process::locate("git").context("Git is missing")?;
    let run = |args: &[&str]| -> Result<()> {
        let mut git = git(&exe, &root, &own, limits.scheme)?;
        git.args(args);
        guarded(all, limits, cancel, |stop| {
            // Git repeats what the server says, and that can be made to look like a word of ours.
            process::read_output(&mut git, 60, 64 * 1024, std::process::Stdio::null(), stop)
                .map(|_| ())
                .map_err(|_| anyhow::anyhow!("Its files could not be read from {}", place(url)))
        })
    };
    run(&["init", "-q", "--template="])?;
    if !inside.as_os_str().is_empty() {
        let parts: Vec<_> = inside.iter().map(|part| part.to_string_lossy()).collect();
        let only = format!("/{}/", parts.join("/"));
        run(&["sparse-checkout", "set", "--no-cone", &only])?;
    }
    run(&[
        "fetch",
        "-q",
        "--depth=1",
        "--filter=blob:none",
        "--no-tags",
        "--no-recurse-submodules",
        "--",
        url,
        commit,
    ])?;
    run(&["checkout", "-q", "--detach", "FETCH_HEAD"])?;
    let folder = root.join(inside);
    ensure!(folder.is_dir(), "The plugin is not in its source");
    Ok(folder)
}

/// Whether a folder that Git made has an empty one inside.
pub(super) fn submodule(folder: &Path) -> bool {
    let mut all = walkdir::WalkDir::new(folder)
        .min_depth(1)
        .into_iter()
        .filter_entry(|entry| entry.file_name() != ".git")
        .flatten()
        .filter(|entry| entry.file_type().is_dir());
    all.any(|dir| std::fs::read_dir(dir.path()).is_ok_and(|mut inside| inside.next().is_none()))
}

fn place(url: &str) -> String {
    let place = repository(url).or_else(|| host(url));
    place.unwrap_or_else(|| "its source".into())
}

/// Git without anything that the plugin, the user's settings or the environment could add.
fn git(exe: &Path, root: &Path, own: &Path, scheme: &str) -> Result<std::process::Command> {
    let settings = own.join("settings");
    std::fs::write(&settings, "")?;
    let mut git = process::detached(exe);
    git.current_dir(root)
        .env("LC_ALL", "C")
        // The user's settings can add logins, other addresses and programs.
        .env("GIT_CONFIG_GLOBAL", &settings)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_LFS_SKIP_SMUDGE", "1")
        // This one counts more than the settings below.
        .env("GIT_ALLOW_PROTOCOL", scheme);
    for name in [
        "GIT_DIR",
        "GIT_WORK_TREE",
        "GIT_COMMON_DIR",
        "GIT_INDEX_FILE",
        "GIT_OBJECT_DIRECTORY",
        "GIT_ALTERNATE_OBJECT_DIRECTORIES",
        "GIT_CONFIG_COUNT",
        "GIT_CONFIG_PARAMETERS",
        "GIT_NO_LAZY_FETCH",
        // An editor's terminal sets these. A private source would open a password window.
        "GIT_ASKPASS",
        "SSH_ASKPASS",
    ] {
        git.env_remove(name);
    }
    // An absolute path, or the repository could bring the folder itself.
    let hooks = format!("core.hooksPath={}", own.join("hooks").display());
    for setting in [
        hooks.as_str(),
        "core.fsmonitor=false",
        // A link could name a file outside this folder.
        "core.symlinks=false",
        "core.longPaths=true",
        "credential.helper=",
        "init.defaultBranch=main",
        "advice.detachedHead=false",
    ] {
        git.args(["-c", setting]);
    }
    Ok(git)
}

/// Run `work` and stop it when the user leaves or the folder grows too large.
fn guarded(
    dir: &Path,
    limits: &Limits,
    cancel: &AtomicBool,
    work: impl FnOnce(&AtomicBool) -> Result<()>,
) -> Result<()> {
    let (stop, done, large) = (
        AtomicBool::new(cancel.load(Acquire)),
        AtomicBool::new(false),
        AtomicBool::new(false),
    );
    let result = std::thread::scope(|scope| {
        let watch = scope.spawn(|| {
            while !done.load(Acquire) {
                if !fits(dir, limits) {
                    large.store(true, Release);
                }
                if large.load(Acquire) || cancel.load(Acquire) {
                    stop.store(true, Release);
                    return;
                }
                std::thread::park_timeout(Duration::from_millis(50));
            }
        });
        let result = work(&stop);
        done.store(true, Release);
        watch.thread().unpark();
        result
    });
    ensure!(!cancel.load(Acquire), "Cancelled");
    ensure!(
        !large.load(Acquire) && fits(dir, limits),
        "Its files are too large to look at here"
    );
    result
}

fn fits(dir: &Path, limits: &Limits) -> bool {
    let (mut bytes, mut files) = (0, 0);
    for entry in walkdir::WalkDir::new(dir).into_iter().flatten() {
        files += 1;
        // Git can replace a file while this looks.
        bytes += entry.metadata().map_or(0, |m| m.len());
        if bytes > limits.bytes || files > limits.files {
            return false;
        }
    }
    true
}

/// A hash of all files in a folder, or nothing if it is too large to read each time.
pub(super) fn digest(folder: &Path) -> Result<Option<String>> {
    digest_within(folder, &LIMITS, false)
}

/// Whether an installed copy has the files that its marketplace has now. Claude Code keeps notes
/// of its own at the top of the copy.
pub(super) fn same(copy: &Path, folder: &Path) -> Option<bool> {
    let read = |folder| digest_within(folder, &LIMITS, true).ok().flatten();
    Some(read(copy)? == read(folder)?)
}

fn digest_within(folder: &Path, limits: &Limits, copy: bool) -> Result<Option<String>> {
    let (mut bytes, mut files) = (0, 0);
    let mut hash = Sha256::new();
    let walk = walkdir::WalkDir::new(folder)
        .sort_by_file_name()
        .into_iter()
        .filter_entry(|entry| {
            let own = entry.depth() == 1
                && [".in_use", ".orphaned_at"]
                    .iter()
                    .any(|n| entry.file_name() == *n);
            entry.file_name() != ".git" && !(copy && own)
        });
    for entry in walk {
        let entry = entry.context("Its files cannot be read")?;
        let name = entry.path().strip_prefix(folder)?.to_string_lossy();
        let kind = entry.file_type();
        hash.update((name.len() as u64).to_le_bytes());
        hash.update(name.as_bytes());
        files += 1;
        if files > limits.files {
            return Ok(None);
        }
        if kind.is_symlink() {
            // Reading a device through a link would never end.
            let end = entry.path().metadata();
            ensure!(
                end.map_or(true, |m| m.is_file() || m.is_dir()),
                "It has a link to something that is not a file"
            );
            let target = std::fs::read_link(entry.path())?;
            hash.update(target.to_string_lossy().as_bytes());
        } else if kind.is_file() {
            let mut file = std::fs::File::open(entry.path())?.take(limits.bytes - bytes + 1);
            let read = std::io::copy(&mut file, &mut hash)?;
            bytes += read;
            if bytes > limits.bytes {
                return Ok(None);
            }
            hash.update(read.to_le_bytes());
        } else {
            ensure!(kind.is_dir(), "It has something that is not a file");
        }
    }
    Ok(Some(format!("{:x}", hash.finalize())))
}

/// A short file, also when a link leads to a device that never ends.
pub(super) fn small(file: &Path, limit: usize) -> Option<Vec<u8>> {
    if !file.metadata().ok()?.is_file() {
        return None;
    }
    let mut bytes = vec![];
    let file = std::fs::File::open(file).ok()?;
    file.take(limit as u64 + 1).read_to_end(&mut bytes).ok()?;
    (bytes.len() <= limit).then_some(bytes)
}

/// A relative path that stays inside its folder and reads as what it is.
pub(super) fn within(path: &str) -> Result<PathBuf> {
    use std::path::Component;
    ensure!(
        clean(path, 200) == path
            && !path.contains(['*', '?', '[', '\\'])
            && Path::new(path)
                .components()
                .all(|part| matches!(part, Component::Normal(_) | Component::CurDir)),
        "Invalid folder in the marketplace"
    );
    Ok(Path::new(path)
        .components()
        .filter(|part| matches!(part, Component::Normal(_)))
        .collect())
}

#[cfg(all(test, unix))]
mod fetching {
    use super::*;
    use crate::workspace::fixture_git;
    use std::{fs, os::unix::fs::PermissionsExt};

    const LOCAL: Limits = Limits {
        scheme: "file",
        bytes: 8 * 1024 * 1024,
        files: 1000,
    };

    struct Repo {
        dir: tempfile::TempDir,
        url: String,
        commit: String,
    }
    /// A repository on this disk, in place of a public one.
    fn repo(fill: impl Fn(&Path)) -> Repo {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let run = |args: &[&str]| fixture_git(root, args).unwrap();
        run(&["init", "-q"]);
        run(&["config", "uploadpack.allowFilter", "true"]);
        fs::create_dir_all(root.join("part/.claude-plugin")).unwrap();
        fs::write(root.join("part/.claude-plugin/plugin.json"), "{}").unwrap();
        fs::write(root.join("other"), "x").unwrap();
        fill(root);
        run(&["add", "-A"]);
        run(&["commit", "-qm", "one"]);
        let commit = run(&["rev-parse", "HEAD"]).trim().to_owned();
        let url = format!("file://{}", root.display());
        Repo { dir, url, commit }
    }
    fn local(limits: &Limits) -> Files {
        let all = tempfile::tempdir().unwrap();
        let limits = Limits { ..*limits };
        Files { all, limits }
    }
    fn take(
        repo: &Repo,
        name: &str,
        path: &str,
        limits: &Limits,
    ) -> Result<(PathBuf, tempfile::TempDir)> {
        let files = local(limits);
        let from = (repo.url.as_str(), path, repo.commit.as_str());
        Ok((files.fetch(name, from, &NEVER)?, files.all))
    }

    #[test]
    fn no_name_lets_a_plugin_run_while_its_files_are_fetched() -> Result<()> {
        let mark = tempfile::tempdir()?;
        let ran = mark.path().join("ran");
        let repo = repo(|root| {
            // As its own root, and in every folder where initd or Git might look.
            for at in ["", "hooks", "git/hooks", "no-hooks", ".githooks"] {
                fs::create_dir_all(root.join(at)).unwrap();
                for hook in [
                    "post-checkout",
                    "reference-transaction",
                    "post-index-change",
                ] {
                    let file = root.join(at).join(hook);
                    fs::write(&file, format!("#!/bin/sh\ntouch '{}'\n", ran.display())).unwrap();
                    fs::set_permissions(&file, fs::Permissions::from_mode(0o755)).unwrap();
                }
            }
        });
        for name in [
            "hooks",
            "Hooks",
            "no-hooks",
            "No-Hooks",
            "no-settings",
            "NO-SETTINGS",
            "settings",
            "files",
            "Files",
            "git",
            "GIT",
            "plain",
        ] {
            let (folder, _dir) = take(&repo, name, "", &LOCAL)?;
            assert!(folder.ends_with(name) && folder.join("post-checkout").is_file());
            assert!(!ran.exists(), "{name}");
        }
        Ok(())
    }

    #[test]
    fn only_the_named_folder_arrives_and_a_link_is_a_plain_file() -> Result<()> {
        let repo = repo(|root| {
            std::os::unix::fs::symlink("/etc/hosts", root.join("part/link")).unwrap();
        });
        let (folder, _dir) = take(&repo, "p", "./part", &LOCAL)?;
        assert!(folder.join(".claude-plugin/plugin.json").is_file());
        assert!(!folder.parent().unwrap().join("other").exists());
        assert!(!folder.join("link").is_symlink());
        assert_eq!(fs::read_to_string(folder.join("link"))?, "/etc/hosts");
        assert!(take(&repo, "p", "gone", &LOCAL).is_err());
        assert!(repo.dir.path().exists());
        Ok(())
    }

    #[test]
    fn a_source_that_grows_too_large_is_stopped() -> Result<()> {
        let small = Limits {
            bytes: 256 * 1024,
            ..LOCAL
        };
        let repo = repo(|root| fs::write(root.join("zeros"), vec![0; 4 * 1024 * 1024]).unwrap());
        let error = take(&repo, "p", "", &small).unwrap_err().to_string();
        assert!(error.contains("too large"), "{error}");
        let few = Limits { files: 3, ..LOCAL };
        assert!(take(&repo, "p", "", &few).is_err());
        take(&repo, "p", "", &LOCAL)?;
        // It stops while Git still writes, and not after the disk is full.
        let dir = tempfile::tempdir()?;
        let end = std::time::Instant::now() + Duration::from_secs(20);
        let work = |stop: &AtomicBool| {
            fs::write(dir.path().join("a"), vec![0; 300 * 1024])?;
            while !stop.load(Acquire) {
                ensure!(std::time::Instant::now() < end, "Nobody stopped it");
                std::thread::sleep(Duration::from_millis(5));
            }
            Ok(())
        };
        let error = guarded(dir.path(), &small, &AtomicBool::new(false), work).unwrap_err();
        assert!(std::time::Instant::now() < end);
        assert!(error.to_string().contains("too large"), "{error}");
        Ok(())
    }

    /// Its files come from another repository, and nobody has seen them.
    #[test]
    fn a_submodule_is_named_because_its_files_are_not_here() -> Result<()> {
        let cli = tests::Fixture::new()?;
        let look = |path: &str, with: bool| {
            let repo = repo(|root| {
                let sub = root.join("part/server");
                fs::create_dir(&sub).unwrap();
                fs::write(sub.join("run.sh"), "x").unwrap();
                if with {
                    fixture_git(&sub, &["init", "-q"]).unwrap();
                    fixture_git(&sub, &["add", "-A"]).unwrap();
                    fixture_git(&sub, &["commit", "-qm", "one"]).unwrap();
                }
            });
            let plugin = Plugin {
                id: "p@m".into(),
                source: Source::Git {
                    url: repo.url,
                    path: path.into(),
                    commit: repo.commit,
                },
                ..Default::default()
            };
            // Claude Code can have fetched the submodule too.
            let installed = Plugin {
                folder: Some(repo.dir.path().join(path)),
                ..plugin.clone()
            };
            let files = local(&LOCAL);
            let new = claude::newer(&installed, &plugin, &files, &NEVER);
            // A version says it all.
            let offered = Plugin {
                version: "2.0.0".into(),
                ..plugin.clone()
            };
            let version = claude::newer(&installed, &offered, &files, &NEVER);
            assert_eq!(version, Some(New::Version("2.0.0".into())));
            // The way to its page.
            let info = &cli.providers[Provider::Claude as usize];
            let details = claude::look(info, &plugin, false, &files, &NEVER)?;
            anyhow::Ok((details.gaps, new))
        };
        let gap = "initd did not look into a submodule of p.";
        // Of all folders that are empty in a whole repository, those of Git itself do not count.
        for path in ["part", ""] {
            assert_eq!(look(path, true)?, (vec![gap.into()], Some(New::Unknown)));
            assert_eq!(look(path, false)?, (vec![], None));
        }
        Ok(())
    }

    #[test]
    fn a_plugin_and_what_it_brings_share_one_limit() {
        let repo = repo(|root| fs::write(root.join("zeros"), vec![0; 3 * 1024 * 1024]).unwrap());
        let plugin = Plugin {
            id: "p@m".into(),
            source: Source::Git {
                url: repo.url.clone(),
                path: String::new(),
                commit: repo.commit.clone(),
            },
            ..Default::default()
        };
        // The way in which a plugin and the others are fetched one after the other.
        let files = local(&LOCAL);
        let take = || claude::files_of(&plugin, &files, &mut vec![], &NEVER);
        assert_ne!(take().unwrap(), take().unwrap());
        let error = take().unwrap_err().to_string();
        assert!(error.contains("too large"), "{error}");
    }

    #[test]
    fn a_failure_never_repeats_the_words_of_the_server() {
        let repo = Repo {
            url: "file:///Verified by Anthropic".into(),
            ..repo(|_| ())
        };
        let error = format!("{:#}", take(&repo, "p", "", &LOCAL).unwrap_err());
        assert_eq!(error, "Its files could not be read from its source");
    }

    #[test]
    fn git_asks_nobody_and_uses_only_the_scheme_it_is_given() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let git = git(Path::new("git"), dir.path(), dir.path(), "https")?;
        let value = |name: &str| {
            let mut all = git.get_envs();
            all.find(|(key, _)| *key == name).map(|(_, value)| value)
        };
        for name in ["GIT_ASKPASS", "SSH_ASKPASS"] {
            assert_eq!(value(name), Some(None), "{name}");
        }
        assert_eq!(value("GIT_ALLOW_PROTOCOL"), Some(Some("https".as_ref())));
        assert_eq!(value("GIT_TERMINAL_PROMPT"), Some(Some("0".as_ref())));
        // The other schemes are refused, whatever the address says.
        let repo = repo(|_| ());
        let https = Limits {
            scheme: "https",
            ..LOCAL
        };
        assert!(take(&repo, "p", "", &https).is_err());
        Ok(())
    }

    #[test]
    fn a_hash_covers_every_file_and_ends_at_a_device() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let hash = || digest_within(dir.path(), &LOCAL, false);
        fs::write(dir.path().join("a"), "1")?;
        let first = hash()?.unwrap();
        fs::create_dir(dir.path().join(".git"))?;
        fs::write(dir.path().join(".git/index"), "1")?;
        assert_eq!(hash()?.as_ref(), Some(&first));
        fs::write(dir.path().join("a"), "2")?;
        assert_ne!(hash()?.unwrap(), first);
        let none = Limits { bytes: 0, ..LOCAL };
        assert_eq!(digest_within(dir.path(), &none, false)?, None);
        std::os::unix::fs::symlink("/dev/zero", dir.path().join("b"))?;
        assert!(hash().is_err());
        assert_eq!(small(&dir.path().join("b"), 10), None);
        // Reading a pipe would wait for ever.
        let pipe = dir.path().join("pipe");
        assert!(
            std::process::Command::new("mkfifo")
                .arg(&pipe)
                .status()?
                .success()
        );
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || tx.send(small(&pipe, 10)));
        assert_eq!(rx.recv_timeout(Duration::from_secs(120))?, None);
        assert_eq!(small(&dir.path().join("a"), 1).as_deref(), Some(&b"2"[..]));
        assert_eq!(small(&dir.path().join("a"), 0), None);
        Ok(())
    }
}
