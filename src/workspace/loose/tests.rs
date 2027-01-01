use super::*;
use cross::across;

fn filled(profile: &Path) -> Result<PathBuf> {
    let dir = create(profile)?;
    fs::create_dir(dir.join("src"))?;
    fs::write(dir.join("src/app.py"), "print()")?;
    fs::write(dir.join("notes.md"), "Notes")?;
    Ok(dir)
}

#[test]
fn everything_moves_or_nothing_does() -> Result<()> {
    let home = tempfile::tempdir()?;
    let dir = filled(home.path())?;
    assert!(is(&dir) && !is(home.path()) && !is(&dir.join("src")));
    let to = normalise(home.path())?.join("shop");
    fs::create_dir(&to)?;
    fs::write(to.join("notes.md"), "Mine")?;
    let error = keep(&dir, &to).unwrap_err().to_string();
    assert!(error.starts_with("notes.md is already"), "{error}");
    assert_eq!(fs::read_to_string(to.join("notes.md"))?, "Mine");
    assert!(dir.join("src/app.py").is_file() && !to.join("src").exists());
    assert!(keep(&dir, &dir.join("src")).is_err());
    assert!(keep(&to, home.path()).is_err(), "only a temporary folder");

    fs::rename(to.join("notes.md"), to.join("own.md"))?;
    keep(&dir, &to)?;
    assert_eq!(fs::read_to_string(to.join("src/app.py"))?, "print()");
    assert_eq!(fs::read_to_string(to.join("notes.md"))?, "Notes");
    assert_eq!(fs::read_to_string(to.join("own.md"))?, "Mine");
    assert!(!dir.parent().unwrap().exists());
    Ok(())
}

/// It must not look as if nothing had stayed behind.
#[cfg(unix)]
#[test]
fn a_folder_that_cannot_be_read_again_may_have_originals() -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let home = tempfile::tempdir()?;
    let dir = filled(home.path())?;
    let mut all = left(&dir).context("readable")?;
    all.sort();
    assert_eq!(all, ["notes.md", "src"]);
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o300))?;
    if fs::read_dir(&dir).is_err() {
        assert_eq!(left(&dir), None);
    }
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o700))?;
    assert_eq!(left(&home.path().join("gone")), Some(vec![]));
    Ok(())
}

/// Windows keeps the folder while a program works in it. The CLI may end a moment after its reply.
#[cfg(windows)]
#[test]
fn a_program_that_is_about_to_end_only_delays_the_move() -> Result<()> {
    let home = tempfile::tempdir()?;
    let root = normalise(home.path())?;
    let to = root.join("shop");
    fs::create_dir(&to)?;
    let sits = |dir: &Path, seconds: &str| -> Result<_> {
        let mut ping = std::process::Command::new("ping");
        ping.args(["-n", seconds, "127.0.0.1"]).current_dir(dir);
        let mut ping = ping.stdout(std::process::Stdio::piped()).spawn()?;
        // Its first word says that it is at home there.
        let out = ping.stdout.as_mut().context("No output")?;
        io::Read::read_exact(out, &mut [0])?;
        Ok(ping)
    };
    let dir = filled(home.path())?;
    let mut program = sits(&dir, "2")?;
    keep(&dir, &to)?;
    assert!(!dir.exists() && to.join("notes.md").exists());
    program.wait()?;
    // One that stays keeps its folder, and everything goes back there.
    let dir = filled(home.path())?;
    let other = root.join("other");
    fs::create_dir(&other)?;
    let mut program = sits(&dir, "60")?;
    let error = keep(&dir, &other).unwrap_err();
    assert!(
        format!("{error:#}").contains("changed during the move"),
        "{error:#}"
    );
    assert!(dir.join("notes.md").exists() && names(&other)?.is_empty());
    program.kill()?;
    program.wait()?;
    Ok(())
}

#[test]
fn a_folder_with_files_is_never_discarded() -> Result<()> {
    let home = tempfile::tempdir()?;
    let dir = filled(home.path())?;
    discard(&dir);
    assert!(dir.join("notes.md").is_file());
    let empty = create(home.path())?;
    discard(&empty);
    assert!(!empty.parent().unwrap().exists());
    Ok(())
}

#[test]
fn to_another_disk_the_copy_is_complete_before_the_original_goes() -> Result<()> {
    let home = tempfile::tempdir()?;
    let dir = filled(home.path())?;
    let to = home.path().join("disk");
    fs::create_dir(&to)?;
    fs::create_dir(to.join("src"))?;
    fs::write(to.join("src/theirs"), "Mine")?;
    // It came after the choice. What is there stays, and so do the originals.
    let all = names(&dir)?;
    let error = across(&dir, &to, &all).unwrap_err().to_string();
    assert!(error.contains("src is already"), "{error}");
    assert_eq!(fs::read_to_string(to.join("src/theirs"))?, "Mine");
    assert_eq!(names(&to)?, ["src"]);
    assert!(dir.join("src/app.py").is_file() && dir.join("notes.md").is_file());

    fs::remove_dir_all(to.join("src"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::{PermissionsExt, symlink};
        fs::set_permissions(dir.join("src/app.py"), fs::Permissions::from_mode(0o755))?;
        symlink("app.py", dir.join("src/link"))?;
    }
    across(&dir, &to, &all)?;
    assert!(names(&dir)?.is_empty() && names(&to)?.len() == 2);
    assert_eq!(fs::read_to_string(to.join("src/app.py"))?, "print()");
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        assert_eq!(fs::read_link(to.join("src/link"))?, Path::new("app.py"));
        assert_eq!(fs::metadata(to.join("src/app.py"))?.mode() & 0o777, 0o755);
        // A socket is never a plain file, even for an administrator.
        let dir = filled(home.path())?;
        let socket = home.path().join("socket");
        let _socket = std::os::unix::net::UnixListener::bind(&socket)?;
        fs::rename(socket, dir.join("socket"))?;
        let other = home.path().join("other");
        fs::create_dir(&other)?;
        assert!(across(&dir, &other, &names(&dir)?).is_err());
        assert!(dir.join("notes.md").is_file() && names(&other)?.is_empty());
    }
    Ok(())
}

/// A Mac keeps the attributes of a file on exFAT and FAT in one that it hides.
fn seen(dir: &Path) -> Result<Vec<OsString>> {
    let mut names = names(dir)?;
    names.retain(|name| !name.to_string_lossy().starts_with("._"));
    Ok(names)
}

#[test]
#[ignore = "Set INITD_TEST_VOLUME to a writable directory on a second volume"]
fn keep_files_on_a_second_volume() -> Result<()> {
    let home = tempfile::tempdir()?;
    let dir = filled(home.path())?;
    #[cfg(target_os = "macos")]
    let (volume, _lock) = crate::test_support::lock_test_volume()?;
    #[cfg(not(target_os = "macos"))]
    let volume = std::env::var_os("INITD_TEST_VOLUME").context("Missing INITD_TEST_VOLUME")?;
    let dest = tempfile::tempdir_in(volume)?;
    let to = normalise(dest.path())?;
    let error = rename_new(&dir.join("notes.md"), &to.join("probe")).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::CrossesDevices, "{error}");
    // Not every disk can refuse a taken name in one step.
    for kind in ["file", "folder"] {
        let (a, b) = (to.join(kind), to.join("taken"));
        for path in [&a, &b] {
            match kind {
                "file" => fs::write(path, "")?,
                _ => fs::create_dir(path)?,
            }
        }
        let error = rename_new(&a, &b).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::AlreadyExists, "{kind} {error}");
        let remove = |path: &Path| match kind {
            "file" => fs::remove_file(path),
            _ => fs::remove_dir(path),
        };
        remove(&b)?;
        rename_new(&a, &b)?;
        assert!(!a.exists());
        remove(&b)?;
    }
    // Whatever the disk can do, a program that has a file open goes on with the same one.
    {
        use std::io::Write;
        let path = to.join("log");
        fs::write(&path, "one ")?;
        let mut program = fs::File::options().append(true).open(&path)?;
        let error = crate::workspace::replace::remove(&path, |_| {
            (&program).write_all(b"two ")?;
            anyhow::bail!("It was changed since.")
        });
        let error = format!("{:#}", error.unwrap_err());
        program.write_all(b"three")?;
        drop(program);
        let beside = error
            .strip_prefix("What was there is now in ")
            .and_then(|at| at.strip_suffix(": It was changed since."));
        let now = beside.map_or(path, PathBuf::from);
        assert_eq!(fs::read_to_string(&now)?, "one two three", "{error}");
        fs::remove_file(now)?;
        assert!(seen(&to)?.is_empty());
    }

    fs::write(to.join("notes.md"), "Mine")?;
    assert!(keep(&dir, &to).is_err());
    assert_eq!(seen(&to)?, ["notes.md"]);
    assert_eq!(fs::read_to_string(to.join("notes.md"))?, "Mine");
    assert_eq!(fs::read_to_string(dir.join("notes.md"))?, "Notes");
    assert_eq!(fs::read_to_string(dir.join("src/app.py"))?, "print()");

    fs::remove_file(to.join("notes.md"))?;
    let mut access = fs::metadata(dir.join("src/app.py"))?.permissions();
    let open = access.clone();
    access.set_readonly(true);
    fs::set_permissions(dir.join("src/app.py"), access)?;
    let error = cross::collide(&dir, &to).unwrap_err();
    assert!(error.to_string().contains("is already"), "{error:#}");
    assert_eq!(seen(&to)?, ["notes.md"]);
    assert_eq!(fs::read_to_string(to.join("notes.md"))?, "Mine");
    assert_eq!(fs::read_to_string(dir.join("src/app.py"))?, "print()");
    fs::set_permissions(dir.join("src/app.py"), open)?;

    fs::rename(to.join("notes.md"), to.join("own.md"))?;
    fs::create_dir(dir.join(".empty"))?;
    // Some disks spell such a name in their own way.
    let letters = ["Ty\u{f6}", "\u{d55c}\u{ae00}"];
    for name in letters {
        fs::create_dir(dir.join(name))?;
        fs::write(dir.join(name).join("\u{e4}.txt"), name)?;
    }
    #[cfg(unix)]
    for (to, link) in [("app.py", "src/link"), ("missing", "top")] {
        std::os::unix::fs::symlink(to, dir.join(link))?;
    }
    // What Git and Cargo leave: empty files, and two names of one read-only file.
    let odd = ["empty", "src/__init__.py", "src/object", "src/again"];
    for name in &odd[..3] {
        fs::write(
            dir.join(name),
            if *name == "src/object" { "blob" } else { "" },
        )?;
    }
    let mut access = fs::metadata(dir.join("src/object"))?.permissions();
    access.set_readonly(true);
    fs::set_permissions(dir.join("src/object"), access)?;
    fs::hard_link(dir.join("src/object"), dir.join("src/again"))?;
    assert_eq!(keep(&dir, &to)?, Some(vec![]));
    assert!(!dir.parent().unwrap().exists());
    for name in odd {
        let text = fs::read_to_string(to.join(name))?;
        assert_eq!(
            text,
            if name.contains("/_") || name == "empty" {
                ""
            } else {
                "blob"
            }
        );
        let mut access = fs::metadata(to.join(name))?.permissions();
        #[expect(clippy::permissions_set_readonly_false, reason = "a test file")]
        access.set_readonly(false);
        fs::set_permissions(to.join(name), access)?;
        fs::remove_file(to.join(name))?;
    }
    for name in letters {
        let text = fs::read_to_string(to.join(name).join("\u{e4}.txt"))?;
        assert_eq!(text, name);
        fs::remove_file(to.join(name).join("\u{e4}.txt"))?;
        fs::remove_dir(to.join(name))?;
    }
    #[cfg(unix)]
    {
        assert_eq!(fs::read_link(to.join("top"))?, Path::new("missing"));
        fs::remove_file(to.join("top"))?;
    }
    assert_eq!(seen(&to)?.len(), 4);
    assert!(to.join(".empty").is_dir());
    assert_eq!(fs::read_to_string(to.join("own.md"))?, "Mine");
    assert_eq!(fs::read_to_string(to.join("notes.md"))?, "Notes");
    assert_eq!(fs::read_to_string(to.join("src/app.py"))?, "print()");
    #[cfg(unix)]
    assert_eq!(fs::read_link(to.join("src/link"))?, Path::new("app.py"));
    // FAT has no access rules. Then the original keeps them.
    #[cfg(target_os = "macos")]
    {
        let dir = filled(home.path())?;
        fs::write(dir.join("secret"), "secret")?;
        let run =
            |program: &str, args: &[&str]| std::process::Command::new(program).args(args).output();
        let secret = |dir: &Path| dir.join("secret").to_string_lossy().into_owned();
        let rule = ["+a", "everyone deny execute", &secret(&dir)];
        assert!(run("/bin/chmod", &rule)?.status.success());
        for name in ["src", "notes.md", "own.md"] {
            fs::rename(to.join(name), to.join(format!("{name} before")))?;
        }
        let left = keep(&dir, &to)?.context("readable")?;
        let shown = String::from_utf8(run("/bin/ls", &["-le", &secret(&to)])?.stdout)?;
        let has = shown.contains("deny execute");
        assert_eq!(
            left,
            if has {
                vec![]
            } else {
                vec![OsString::from("secret")]
            }
        );
        assert_eq!(fs::read_to_string(to.join("secret"))?, "secret");
        eprintln!("The disk has access rules: {has}");
    }
    // A Windows share can reject TempDir's recursive removal.
    #[cfg(windows)]
    {
        for file in ["own.md", "notes.md", "src/app.py"] {
            fs::remove_file(to.join(file))?;
        }
        fs::remove_dir(to.join("src"))?;
        fs::remove_dir(to.join(".empty"))?;
        // Some shares accept CopyFileW but silently drop named streams.
        // Either keep the stream or report the problem before publication.
        for name in ["notes.md:initd-test", "src:initd-test"] {
            let dir = filled(home.path())?;
            fs::write(dir.join(name), "extra")?;
            match keep(&dir, &to) {
                Ok(_) => {
                    assert_eq!(
                        fs::read_to_string(to.join(name)).context("missing stream")?,
                        "extra"
                    );
                    fs::remove_file(to.join("notes.md"))?;
                    fs::remove_file(to.join("src/app.py"))?;
                    fs::remove_dir(to.join("src"))?;
                }
                Err(error) => {
                    assert!(format!("{error:#}").contains("stream"), "{error:#}");
                    assert_eq!(fs::read_to_string(dir.join(name))?, "extra");
                    assert_eq!(fs::read_to_string(dir.join("notes.md"))?, "Notes");
                    assert_eq!(fs::read_to_string(dir.join("src/app.py"))?, "print()");
                    assert!(names(&to)?.is_empty());
                }
            }
        }
        fs::remove_dir(dest.keep())?;
    }
    Ok(())
}

#[cfg(any(target_os = "macos", windows))]
#[test]
fn a_cross_volume_move_keeps_attached_file_data() -> Result<()> {
    let home = tempfile::tempdir()?;
    let dir = filled(home.path())?;
    let to = tempfile::tempdir()?;
    #[cfg(target_os = "macos")]
    let attr = |root: &Path, args: &[&str]| {
        std::process::Command::new("/usr/bin/xattr")
            .args(args)
            .arg(root.join("notes.md"))
            .output()
    };
    #[cfg(target_os = "macos")]
    assert!(
        attr(&dir, &["-w", "dev.initd.test", "extra"])?
            .status
            .success()
    );
    #[cfg(windows)]
    {
        fs::write(dir.join("notes.md:initd-test"), "extra")?;
        fs::write(dir.join("src:initd-test"), "folder")?;
    }
    across(&dir, to.path(), &names(&dir)?)?;
    assert_eq!(fs::read_to_string(to.path().join("notes.md"))?, "Notes");
    #[cfg(target_os = "macos")]
    assert_eq!(
        attr(to.path(), &["-p", "dev.initd.test"])?.stdout,
        b"extra\n"
    );
    #[cfg(windows)]
    {
        assert_eq!(
            fs::read_to_string(to.path().join("notes.md:initd-test"))?,
            "extra"
        );
        assert_eq!(
            fs::read_to_string(to.path().join("src:initd-test"))
                .context("The folder lost its alternate data stream")?,
            "folder"
        );
    }
    Ok(())
}

/// Cargo links a program under two names, and a clone of a local repository links its
/// objects to those of the original.
#[test]
fn a_file_with_more_names_becomes_one_file_for_each() -> Result<()> {
    let home = tempfile::tempdir()?;
    let dir = filled(home.path())?;
    let to = home.path().join("disk");
    fs::create_dir(&to)?;
    let outside = home.path().join("outside");
    fs::hard_link(dir.join("notes.md"), dir.join("src/again.md"))?;
    fs::hard_link(dir.join("notes.md"), dir.join("third.md"))?;
    fs::hard_link(dir.join("src/app.py"), &outside)?;
    let time = fs::metadata(&outside)?.modified()?;
    across(&dir, &to, &names(&dir)?)?;
    assert!(names(&dir)?.is_empty());
    for name in ["notes.md", "third.md", "src/again.md"] {
        assert_eq!(fs::read_to_string(to.join(name))?, "Notes", "{name}");
    }
    assert_eq!(fs::read_to_string(to.join("src/app.py"))?, "print()");
    // The name elsewhere keeps the file, and an edit there stays there.
    assert_eq!(fs::metadata(&outside)?.modified()?, time);
    fs::write(&outside, "updated")?;
    assert_eq!(fs::read_to_string(to.join("src/app.py"))?, "print()");
    Ok(())
}

/// Git marks its objects as read-only.
#[test]
fn read_only_files_move_and_stay_read_only() -> Result<()> {
    let home = tempfile::tempdir()?;
    let dir = filled(home.path())?;
    let to = home.path().join("disk");
    fs::create_dir(&to)?;
    let outside = home.path().join("outside");
    let object = dir.join("src/object");
    fs::write(&object, "blob")?;
    fs::hard_link(&object, &outside)?;
    let mut access = fs::metadata(&object)?.permissions();
    access.set_readonly(true);
    fs::set_permissions(&object, access)?;
    across(&dir, &to, &names(&dir)?)?;
    assert!(names(&dir)?.is_empty());
    assert_eq!(fs::read_to_string(to.join("src/object"))?, "blob");
    for path in [to.join("src/object"), outside] {
        assert!(fs::metadata(&path)?.permissions().readonly(), "{path:?}");
    }
    Ok(())
}

/// A Go module cache has read-only folders, and a file can be locked in Finder.
#[cfg(unix)]
#[test]
fn an_original_that_cannot_be_deleted_stays_alone() -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let home = tempfile::tempdir()?;
    let dir = filled(home.path())?;
    let to = home.path().join("disk");
    fs::create_dir(&to)?;
    fs::create_dir_all(dir.join("pkg/a"))?;
    fs::write(dir.join("pkg/a/f"), "module")?;
    fs::write(dir.join("pkg/b"), "more")?;
    let access = |path: &Path, mode| fs::set_permissions(path, fs::Permissions::from_mode(mode));
    access(&dir.join("pkg/a"), 0o555)?;
    if fs::File::create(dir.join("pkg/a/probe")).is_ok() {
        return Ok(()); // An administrator can delete anything.
    }
    across(&dir, &to, &names(&dir)?)?;
    assert_eq!(names(&dir)?, ["pkg"]);
    assert_eq!(names(&dir.join("pkg"))?, ["a"]);
    // It keeps its own name too.
    assert_eq!(names(&dir.join("pkg/a"))?, ["f"]);
    for (name, text) in [
        ("notes.md", "Notes"),
        ("src/app.py", "print()"),
        ("pkg/a/f", "module"),
        ("pkg/b", "more"),
    ] {
        assert_eq!(fs::read_to_string(to.join(name))?, text);
    }
    // A failed copy of such a folder leaves nothing in the new place.
    let other = home.path().join("other");
    fs::create_dir(&other)?;
    let socket = home.path().join("socket");
    let _socket = std::os::unix::net::UnixListener::bind(&socket)?;
    fs::rename(socket, dir.join("socket"))?;
    assert!(across(&dir, &other, &["pkg", "socket"].map(OsString::from)).is_err());
    assert!(names(&other)?.is_empty());
    for path in [&dir, &to] {
        access(&path.join("pkg/a"), 0o755)?;
    }
    Ok(())
}

#[cfg(target_os = "macos")]
#[test]
fn a_move_keeps_attributes_on_folders_and_links_without_following_them() -> Result<()> {
    use std::{os::unix::fs::symlink, process::Command, time::SystemTime};

    let home = tempfile::tempdir()?;
    let dir = filled(home.path())?;
    let to = tempfile::tempdir()?;
    symlink("missing", dir.join("src/link"))?;
    let items = [("src", "folder"), ("src/link", "link")];
    for (name, value) in items {
        let result = Command::new("/usr/bin/xattr")
            .args(["-sw", "dev.initd.test", value])
            .arg(dir.join(name))
            .output()?;
        assert!(result.status.success(), "{result:?}");
    }
    fs::File::open(dir.join("src"))?.set_modified(SystemTime::UNIX_EPOCH)?;
    across(&dir, to.path(), &names(&dir)?)?;
    for (name, value) in items {
        let result = Command::new("/usr/bin/xattr")
            .args(["-sp", "dev.initd.test"])
            .arg(to.path().join(name))
            .output()?;
        assert!(result.status.success(), "{name} {result:?}");
        assert_eq!(result.stdout, format!("{value}\n").as_bytes());
    }
    assert_eq!(
        fs::metadata(to.path().join("src"))?.modified()?,
        SystemTime::UNIX_EPOCH
    );
    assert_eq!(
        fs::read_link(to.path().join("src/link"))?,
        Path::new("missing")
    );
    Ok(())
}

#[test]
fn a_name_that_is_taken_is_never_replaced() -> Result<()> {
    let home = tempfile::tempdir()?;
    let (a, b) = (home.path().join("a"), home.path().join("b"));
    fs::write(&a, "a")?;
    fs::write(&b, "b")?;
    let error = rename_new(&a, &b).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::AlreadyExists);
    assert_eq!(fs::read_to_string(&b)?, "b");
    fs::remove_file(&b)?;
    rename_new(&a, &b)?;
    assert_eq!(fs::read_to_string(&b)?, "a");
    Ok(())
}
#[test]
fn another_profiles_folder_cannot_be_recreated_here() -> Result<()> {
    let home = tempfile::tempdir()?;
    let other = tempfile::tempdir()?;
    let dir = create(other.path())?;
    discard(&dir);
    assert!(prepare(home.path(), &dir).is_err());
    assert!(!dir.exists());
    prepare(other.path(), &dir)?;
    assert!(dir.is_dir());
    Ok(())
}

#[test]
fn a_project_with_similar_folder_names_is_not_scratch_space() -> Result<()> {
    let home = tempfile::tempdir()?;
    let project = normalise(home.path())?
        .join(PARENT)
        .join("release")
        .join(NAME);
    fs::create_dir_all(&project)?;
    discard(&project);
    assert!(project.is_dir());
    assert!(!is(&project));
    Ok(())
}

#[cfg(unix)]
#[test]
fn a_link_substituted_for_the_temporary_folder_is_not_followed() -> Result<()> {
    let home = tempfile::tempdir()?;
    let dir = create(home.path())?;
    let root = normalise(home.path())?;
    let other = root.join("other");
    let to = root.join("project");
    fs::create_dir(&other)?;
    fs::write(other.join("notes"), "mine")?;
    fs::create_dir(&to)?;
    fs::remove_dir(&dir)?;
    std::os::unix::fs::symlink(&other, &dir)?;
    let result = keep(&dir, &to);
    assert_eq!(fs::read_to_string(other.join("notes"))?, "mine");
    assert!(result.is_err() && !to.join("notes").exists());
    Ok(())
}

fn move_batch() -> Result<std::time::Duration> {
    let home = tempfile::tempdir()?;
    let dir = filled(home.path())?;
    fs::create_dir(dir.join("node_modules"))?;
    let body = |n| format!("{n:04}{}", "x".repeat(1996));
    for n in 0..600 {
        fs::write(dir.join(format!("node_modules/{n}")), body(n))?;
    }
    let to = home.path().join("disk");
    fs::create_dir(&to)?;
    let t = std::time::Instant::now();
    across(&dir, &to, &names(&dir)?)?;
    let elapsed = t.elapsed();
    assert!(names(&dir)?.is_empty());
    assert_eq!(names(&to.join("node_modules"))?.len(), 600);
    for n in 0..600 {
        assert_eq!(
            fs::read_to_string(to.join(format!("node_modules/{n}")))?,
            body(n)
        );
    }
    assert_eq!(fs::read_to_string(to.join("src/app.py"))?, "print()");
    assert_eq!(fs::read_to_string(to.join("notes.md"))?, "Notes");
    Ok(elapsed)
}

#[test]
fn every_small_file_keeps_its_own_contents() -> Result<()> {
    move_batch()?;
    Ok(())
}

// Both desktop jobs run this separately. Hundreds of other writes in the
// parallel test suite can hide a regression in the number of disk flushes.
#[test]
#[ignore = "timed on its own after the regular tests"]
fn many_small_files_move_quickly() -> Result<()> {
    // The disk of a shared runner can stall for seconds. Extra flushes are slow
    // every time, so one quick move is enough.
    let limit = std::time::Duration::from_secs(8);
    let mut times = vec![];
    while times.len() < 3 && times.iter().all(|t| *t >= limit) {
        let elapsed = move_batch()?;
        eprintln!("Moved 600 small files in {elapsed:?}");
        times.push(elapsed);
    }
    assert!(times.iter().any(|t| *t < limit), "{times:?}");
    Ok(())
}
