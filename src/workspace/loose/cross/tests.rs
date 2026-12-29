use super::*;
#[cfg(windows)]
use windows_sys::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_NORMAL, FILE_ATTRIBUTE_READONLY};

#[test]
fn a_failed_second_look_leaves_no_copies() -> Result<()> {
    let home = tempfile::tempdir()?;
    let base = normalise(home.path())?;
    let from = base.join("chat");
    let to = base.join("project");
    fs::create_dir_all(from.join("src"))?;
    fs::create_dir(&to)?;
    fs::write(from.join("notes.md"), "Notes")?;
    fs::write(from.join("src/app.py"), "print()")?;
    let mut stage = Staging::new(&to)?;
    let copies = ["notes.md", "src"].map(|name| Tree::stage(&from, &mut stage, OsStr::new(name)));
    let copies = copies.into_iter().collect::<Result<_>>()?;
    // The number of top-level names is unchanged, but the second look
    // at src/app.py must fail before even notes.md becomes visible.
    fs::rename(from.join("src"), from.join("renamed"))?;
    let error = publish(&from, &to, stage, copies).unwrap_err();
    assert_eq!(
        error.downcast_ref::<io::Error>().unwrap().kind(),
        io::ErrorKind::NotFound
    );
    assert!(names(&to)?.is_empty());
    assert_eq!(fs::read_to_string(from.join("renamed/app.py"))?, "print()");
    assert_eq!(fs::read_to_string(from.join("notes.md"))?, "Notes");
    Ok(())
}

#[test]
fn what_is_written_during_a_copy_is_not_lost() -> Result<()> {
    let home = tempfile::tempdir()?;
    let base = normalise(home.path())?;
    let from = base.join("chat");
    let to = base.join("project");
    fs::create_dir(&from)?;
    fs::create_dir(&to)?;
    fs::write(from.join("notes.md"), "Notes")?;
    let mut stage = Staging::new(&to)?;
    let tree = Tree::stage(&from, &mut stage, OsStr::new("notes.md"))?;
    // Write at the exact boundary, without waiting for a worker to
    // notice a temporary name that might already have disappeared.
    fs::write(from.join("late.txt"), "late")?;
    assert!(publish(&from, &to, stage, vec![tree]).is_err());
    assert!(names(&to)?.is_empty());
    assert_eq!(fs::read_to_string(from.join("notes.md"))?, "Notes");
    assert_eq!(fs::read_to_string(from.join("late.txt"))?, "late");
    Ok(())
}

#[test]
fn staging_removes_only_the_unpublished_copies() -> Result<()> {
    let home = tempfile::tempdir()?;
    let base = normalise(home.path())?;
    let from = base.join("chat");
    let to = base.join("project");
    fs::create_dir_all(from.join("src"))?;
    fs::create_dir(&to)?;
    fs::write(from.join("src/app"), "code")?;
    fs::write(from.join("notes"), "mine")?;
    let mut stage = Staging::new(&to)?;
    let root = stage.root.clone();
    let mut notes = Tree::stage(&from, &mut stage, OsStr::new("notes"))?;
    Tree::stage(&from, &mut stage, OsStr::new("src"))?;
    stage.publish(&mut notes, &to)?;
    fs::write(root.join("notes"), "late")?;
    drop(stage);
    assert_eq!(names(&root)?, ["notes"]);
    assert_eq!(fs::read_to_string(root.join("notes"))?, "late");
    assert_eq!(fs::read_to_string(to.join("notes"))?, "mine");
    assert_eq!(fs::read_to_string(from.join("src/app"))?, "code");
    Ok(())
}

#[test]
fn neither_completion_nor_rollback_can_delete_late_work() -> Result<()> {
    for side in [Side::Originals, Side::Copies] {
        for new in [true, false] {
            let home = tempfile::tempdir()?;
            let dir = normalise(home.path())?;
            let from = dir.join("chat");
            let to = dir.join("project");
            fs::create_dir_all(from.join("src"))?;
            fs::create_dir(&to)?;
            fs::write(from.join("src/app"), "first")?;
            let mut stage = Staging::new(&to)?;
            let mut tree = Tree::stage(&from, &mut stage, OsStr::new("src"))?;
            stage.publish(&mut tree, &to)?;
            let changed = match side {
                Side::Originals => &from,
                Side::Copies => &to,
            };
            let file = changed.join(if new { "src/late" } else { "src/app" });
            if new {
                fs::write(&file, "later")?;
            } else {
                // Same size and timestamp, as on a disk with a coarse clock.
                let when = fs::metadata(&file)?.modified()?;
                fs::write(&file, "later")?;
                File::options()
                    .write(true)
                    .open(&file)?
                    .set_modified(when)?;
            }
            // A folder that got a late file stays, whether its time shows that or not.
            let cleaned = clean(&[tree], &from, &to, side);
            assert!(cleaned.is_err() || new && side == Side::Originals);
            assert_eq!(fs::read_to_string(&file)?, "later");
            assert!(from.join("src/app").is_file() || to.join("src/app").is_file());
        }
    }
    Ok(())
}

#[test]
fn a_change_in_the_last_entry_stops_cleanup_before_the_first_removal() -> Result<()> {
    let home = tempfile::tempdir()?;
    let dir = normalise(home.path())?;
    let from = dir.join("chat");
    let to = dir.join("project");
    fs::create_dir(&from)?;
    fs::create_dir(&to)?;
    let mut stage = Staging::new(&to)?;
    let mut trees = Vec::new();
    // The last file belongs to a different reader than the first.
    for n in 0..100 {
        let name = format!("file-{n}");
        fs::write(from.join(&name), "original")?;
        let mut tree = Tree::stage(&from, &mut stage, OsStr::new(&name))?;
        stage.publish(&mut tree, &to)?;
        trees.push(tree);
    }
    let last = from.join("file-99");
    let when = fs::metadata(&last)?.modified()?;
    fs::write(&last, "modified")?;
    File::options()
        .write(true)
        .open(&last)?
        .set_modified(when)?;
    assert!(clean(&trees, &from, &to, Side::Originals).is_err());
    assert_eq!(names(&from)?.len(), trees.len());
    assert_eq!(fs::read_to_string(&last)?, "modified");
    assert_eq!(fs::read_to_string(from.join("file-0"))?, "original");
    assert_eq!(fs::read_to_string(to.join("file-99"))?, "original");
    Ok(())
}

#[cfg(any(target_os = "macos", windows))]
#[test]
fn a_late_metadata_edit_prevents_cleanup() -> Result<()> {
    for side in [Side::Originals, Side::Copies] {
        for item in ["src", "src/app"] {
            let home = tempfile::tempdir()?;
            let root = normalise(home.path())?;
            let from = root.join("chat");
            let to = root.join("project");
            fs::create_dir_all(from.join("src"))?;
            fs::create_dir(&to)?;
            fs::write(from.join("src/app"), "data")?;
            #[cfg(windows)]
            fs::write(from.join(format!("{item}:extra")), "first")?;
            let mut stage = Staging::new(&to)?;
            let mut tree = Tree::stage(&from, &mut stage, OsStr::new("src"))?;
            stage.publish(&mut tree, &to)?;
            let changed = match side {
                Side::Originals => &from,
                Side::Copies => &to,
            };
            let path = changed.join(item);
            let when = fs::metadata(&path)?.modified()?;
            #[cfg(target_os = "macos")]
            {
                assert!(
                    std::process::Command::new("/usr/bin/xattr")
                        .args(["-w", "dev.initd.test", "later"])
                        .arg(&path)
                        .status()?
                        .success()
                );
            }
            #[cfg(windows)]
            {
                use std::os::windows::fs::OpenOptionsExt;
                use windows_sys::Win32::Storage::FileSystem::{
                    FILE_FLAG_BACKUP_SEMANTICS, FILE_WRITE_ATTRIBUTES,
                };
                fs::write(changed.join(format!("{item}:extra")), "later")?;
                File::options()
                    .access_mode(FILE_WRITE_ATTRIBUTES)
                    .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
                    .open(&path)?
                    .set_modified(when)?;
            }
            assert_eq!(fs::metadata(&path)?.modified()?, when);
            assert!(clean(&[tree], &from, &to, side).is_err());
            #[cfg(target_os = "macos")]
            {
                let value = std::process::Command::new("/usr/bin/xattr")
                    .args(["-p", "dev.initd.test"])
                    .arg(path)
                    .output()?;
                assert!(value.status.success());
                assert_eq!(value.stdout, b"later\n");
            }
            #[cfg(windows)]
            assert_eq!(
                fs::read_to_string(changed.join(format!("{item}:extra")))?,
                "later"
            );
            assert_eq!(fs::read_to_string(changed.join("src/app"))?, "data");
        }
    }
    Ok(())
}

#[test]
fn content_comparison_reaches_the_last_byte_past_a_buffer_boundary() -> Result<()> {
    let home = tempfile::tempdir()?;
    let a = home.path().join("a");
    let b = home.path().join("b");
    let mut bytes = vec![0; 32 * 1024 + 1];
    fs::write(&a, &bytes)?;
    fs::write(&b, &bytes)?;
    assert!(same_bytes(&a, &b)?);
    *bytes.last_mut().unwrap() = 1;
    fs::write(&b, &bytes)?;
    assert!(!same_bytes(&a, &b)?);
    fs::write(&a, &bytes[..bytes.len() - 1])?;
    assert!(!same_bytes(&a, &b)?);
    Ok(())
}

#[test]
fn a_late_collision_rolls_back_only_the_published_copies() -> Result<()> {
    let home = tempfile::tempdir()?;
    let from = home.path().join("chat");
    let to = home.path().join("project");
    fs::create_dir_all(from.join("src"))?;
    fs::create_dir(&to)?;
    fs::write(from.join("src/app"), "code")?;
    fs::write(from.join("notes"), "mine")?;
    let (from, to) = (normalise(&from)?, normalise(&to)?);
    let mut stage = Staging::new(&to)?;
    let copies = ["src", "notes"].map(|name| Tree::stage(&from, &mut stage, OsStr::new(name)));
    let copies = copies.into_iter().collect::<Result<_>>()?;
    fs::write(to.join("notes"), "theirs")?;
    let error = publish(&from, &to, stage, copies).unwrap_err().to_string();
    assert!(error.contains("notes is already"), "{error}");
    assert_eq!(names(&to)?, ["notes"]);
    assert_eq!(fs::read_to_string(to.join("notes"))?, "theirs");
    assert_eq!(fs::read_to_string(from.join("notes"))?, "mine");
    assert_eq!(fs::read_to_string(from.join("src/app"))?, "code");
    Ok(())
}

#[test]
fn an_original_edited_after_the_comparison_stays() -> Result<()> {
    let home = tempfile::tempdir()?;
    let dir = normalise(home.path())?;
    let (from, to) = (dir.join("chat"), dir.join("project"));
    fs::create_dir(&from)?;
    fs::create_dir(&to)?;
    fs::write(from.join("notes"), "first")?;
    let mut stage = Staging::new(&to)?;
    let mut tree = Tree::stage(&from, &mut stage, OsStr::new("notes"))?;
    stage.publish(&mut tree, &to)?;
    fs::write(from.join("notes"), "later edit")?;
    assert!(tree.entries[0].remove(&from, &to, Side::Originals).is_err());
    assert_eq!(names(&from)?, ["notes"]);
    assert_eq!(fs::read_to_string(from.join("notes"))?, "later edit");
    assert_eq!(fs::read_to_string(to.join("notes"))?, "first");
    Ok(())
}

#[test]
fn copies_of_read_only_files_go_as_easily_as_others() -> Result<()> {
    let home = tempfile::tempdir()?;
    let dir = normalise(home.path())?;
    let (from, to) = (dir.join("chat"), dir.join("project"));
    fs::create_dir_all(from.join("src"))?;
    fs::create_dir(&to)?;
    fs::write(from.join("src/object"), "blob")?;
    for path in ["src/object", "src"] {
        let mut access = fs::metadata(from.join(path))?.permissions();
        access.set_readonly(true);
        fs::set_permissions(from.join(path), access)?;
    }
    let mut stage = Staging::new(&to)?;
    Tree::stage(&from, &mut stage, OsStr::new("src"))?;
    drop(stage);
    assert!(names(&to)?.is_empty());
    assert!(
        fs::metadata(from.join("src/object"))?
            .permissions()
            .readonly()
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(from.join("src"), fs::Permissions::from_mode(0o755))?;
    }
    // The same goes for one that had its place already.
    let mut stage = Staging::new(&to)?;
    let mut tree = Tree::stage(&from, &mut stage, OsStr::new("src"))?;
    stage.publish(&mut tree, &to)?;
    clean(&[tree], &from, &to, Side::Copies)?;
    drop(stage);
    assert!(names(&to)?.is_empty());
    assert_eq!(fs::read_to_string(from.join("src/object"))?, "blob");
    Ok(())
}

/// Git, Finder or a sync program can be at a new folder before we are done.
#[test]
fn what_other_programs_do_to_a_copy_is_no_reason_to_go_back() -> Result<()> {
    let home = tempfile::tempdir()?;
    let dir = normalise(home.path())?;
    let (from, to) = (dir.join("chat"), dir.join("project"));
    fs::create_dir_all(from.join("shop/src"))?;
    fs::create_dir(&to)?;
    for name in ["index", "touched", "gone", "plain", "src/app"] {
        fs::write(from.join("shop").join(name), "first")?;
    }
    let mut stage = Staging::new(&to)?;
    let mut tree = Tree::stage(&from, &mut stage, OsStr::new("shop"))?;
    stage.publish(&mut tree, &to)?;
    let copy = to.join("shop");
    fs::write(copy.join("index"), "refreshed")?;
    fs::write(copy.join(".DS_Store"), "Finder")?;
    let later = std::time::SystemTime::now() + std::time::Duration::from_secs(60);
    let touched = File::options().write(true).open(copy.join("touched"))?;
    touched.set_modified(later)?;
    fs::remove_file(copy.join("gone"))?;
    clean(&[tree], &from, &to, Side::Originals)?;
    // Only what the other place does not have stays.
    assert_eq!(names(&from)?, ["shop"]);
    let mut left = names(&from.join("shop"))?;
    left.sort();
    assert_eq!(left, ["gone", "index"]);
    for name in left {
        assert_eq!(fs::read_to_string(from.join("shop").join(name))?, "first");
    }
    assert_eq!(fs::read_to_string(copy.join("index"))?, "refreshed");
    assert_eq!(fs::read_to_string(copy.join("src/app"))?, "first");
    Ok(())
}

/// A virus scanner or backup can keep a file to itself for a moment.
#[cfg(any(unix, windows))]
#[test]
fn a_file_that_cannot_be_compared_keeps_only_its_own_original() -> Result<()> {
    for side in [Side::Originals, Side::Copies] {
        let home = tempfile::tempdir()?;
        let dir = normalise(home.path())?;
        let (from, to) = (dir.join("chat"), dir.join("project"));
        fs::create_dir_all(from.join("shop"))?;
        fs::create_dir(&to)?;
        for name in ["busy", "plain"] {
            fs::write(from.join("shop").join(name), name)?;
        }
        let mut stage = Staging::new(&to)?;
        let mut tree = Tree::stage(&from, &mut stage, OsStr::new("shop"))?;
        stage.publish(&mut tree, &to)?;
        // One of both sides, which looks the same from outside.
        let entry = tree.entries.iter_mut();
        let entry = entry.into_iter().find(|e| e.relative.ends_with("busy"));
        let [(busy, _), _] = entry.as_ref().unwrap().paths(&from, &to, side);
        #[cfg(windows)]
        let held = {
            use std::os::windows::fs::OpenOptionsExt;
            File::options().read(true).share_mode(0).open(&busy)?
        };
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&busy, fs::Permissions::from_mode(0o0))?;
            let now = busy.symlink_metadata()?;
            let entry = entry.unwrap();
            match side {
                Side::Originals => entry.source = now,
                Side::Copies => entry.copy = now,
            }
        }
        clean(&[tree], &from, &to, Side::Originals)?;
        assert_eq!(names(&from.join("shop"))?, ["busy"]);
        #[cfg(windows)]
        drop(held);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&busy, fs::Permissions::from_mode(0o644))?;
        }
        for root in [&from, &to] {
            assert_eq!(fs::read_to_string(root.join("shop/busy"))?, "busy");
        }
        assert_eq!(fs::read_to_string(to.join("shop/plain"))?, "plain");
    }
    Ok(())
}

#[cfg(target_os = "macos")]
#[test]
fn only_a_disk_that_cannot_flush_a_folder_is_excused() {
    let error = |code| Err(io::Error::from_raw_os_error(code));
    let cannot = || error(libc::ENOTSUP);
    let broken = || error(libc::EIO);
    assert!(staging::settle(Ok(()), || panic!("no need")).is_ok());
    assert!(staging::settle(cannot(), || Ok(())).is_ok());
    assert!(staging::settle(cannot(), cannot).is_ok());
    assert!(staging::settle(cannot(), broken).is_err());
    assert!(staging::settle(broken(), || Ok(())).is_err());
    // The device folder cannot do it either.
    assert!(staging::flush(Path::new("/dev")).is_ok());
}

/// Without this both sides could be one file, and removing one would lose it.
#[cfg(unix)]
#[test]
fn a_copy_replaced_by_a_link_back_does_not_take_the_original_along() -> Result<()> {
    use std::os::unix::fs::symlink;
    for whole in [true, false] {
        let home = tempfile::tempdir()?;
        let dir = normalise(home.path())?;
        let (from, to) = (dir.join("chat"), dir.join("project"));
        fs::create_dir_all(from.join("shop"))?;
        fs::create_dir(&to)?;
        fs::write(from.join("shop/app"), "mine")?;
        let mut stage = Staging::new(&to)?;
        let mut tree = Tree::stage(&from, &mut stage, OsStr::new("shop"))?;
        stage.publish(&mut tree, &to)?;
        let name = if whole { "shop" } else { "shop/app" };
        fs::rename(to.join(name), dir.join("aside"))?;
        symlink(from.join(name), to.join(name))?;
        clean(&[tree], &from, &to, Side::Originals)?;
        assert_eq!(fs::read_to_string(from.join("shop/app"))?, "mine");
    }
    Ok(())
}

/// The folders of a home folder have such a rule, and `cp -Rp` takes it along.
#[cfg(target_os = "macos")]
#[test]
fn a_rule_against_deleting_stops_neither_the_move_nor_the_way_back() -> Result<()> {
    let run = |args: &[&str], path: &Path| -> Result<String> {
        let out = std::process::Command::new(args[0])
            .args(&args[1..])
            .arg(path)
            .output()?;
        ensure!(out.status.success(), "{args:?}");
        Ok(String::from_utf8(out.stdout)?)
    };
    let home = tempfile::tempdir()?;
    let dir = normalise(home.path())?;
    let (from, to) = (dir.join("chat"), dir.join("project"));
    fs::create_dir_all(from.join("doc/in"))?;
    fs::create_dir(&to)?;
    let kept = ["doc", "doc/in", "doc/in/a", "file"];
    fs::write(from.join("doc/in/a"), "a")?;
    fs::write(from.join("file"), "file")?;
    fs::write(from.join("plain"), "plain")?;
    for name in kept {
        let rule = ["/bin/chmod", "+a", "everyone deny delete"];
        run(&rule, &from.join(name))?;
    }
    let stage = || -> Result<_> {
        let mut stage = Staging::new(&to)?;
        let copies = ["doc", "file", "plain"].map(|n| Tree::stage(&from, &mut stage, n.as_ref()));
        Ok((stage, copies.into_iter().collect::<Result<Vec<_>>>()?))
    };
    // Our own copies can go again, before and after they have their place.
    drop(stage()?);
    assert!(names(&to)?.is_empty());
    let (staging, copies) = stage()?;
    fs::write(to.join("plain"), "theirs")?;
    assert!(publish(&from, &to, staging, copies).is_err());
    assert_eq!(names(&to)?, ["plain"]);
    fs::remove_file(to.join("plain"))?;

    let (staging, copies) = stage()?;
    publish(&from, &to, staging, copies)?;
    for name in kept {
        let shown = run(&["/bin/ls", "-led"], &to.join(name))?;
        assert!(shown.contains("deny delete"), "{name} {shown}");
    }
    assert_eq!(fs::read_to_string(to.join("doc/in/a"))?, "a");
    // The originals obey the rule too.
    let mut left = names(&from)?;
    left.sort();
    assert_eq!(left, ["doc", "file"]);
    for root in [&from, &to] {
        run(&["/bin/chmod", "-RN"], root)?;
    }
    Ok(())
}

#[cfg(windows)]
#[test]
fn windows_moves_files_without_an_archive_bit_and_with_long_paths() -> Result<()> {
    use std::os::windows::fs::MetadataExt;
    let home = tempfile::tempdir()?;
    let dir = normalise(home.path())?;
    let (from, to) = (dir.join("chat"), dir.join("project"));
    let deep = (0..6).fold(PathBuf::from("deep"), |path, _| path.join("n".repeat(50)));
    fs::create_dir_all(from.join(&deep))?;
    fs::create_dir(&to)?;
    let files = [PathBuf::from("top"), deep.join("inside")];
    for file in &files {
        let path = from.join(file);
        fs::write(&path, "text")?;
        set_attributes(&path, FILE_ATTRIBUTE_READONLY)?;
    }
    across(&from, &to, &names(&from)?)?;
    assert!(names(&from)?.is_empty());
    for file in &files {
        let path = to.join(file);
        assert_eq!(fs::read_to_string(&path)?, "text");
        assert_ne!(
            path.metadata()?.file_attributes() & FILE_ATTRIBUTE_READONLY,
            0
        );
        set_attributes(&path, FILE_ATTRIBUTE_NORMAL)?;
    }
    Ok(())
}

#[cfg(windows)]
fn set_attributes(path: &Path, attributes: u32) -> io::Result<()> {
    use windows_sys::Win32::Storage::FileSystem::SetFileAttributesW;
    let path = crate::workspace::wide_path(path);
    // SAFETY: the path is NUL-terminated and lives through the call.
    match unsafe { SetFileAttributesW(path.as_ptr(), attributes) } {
        0 => Err(io::Error::last_os_error()),
        _ => Ok(()),
    }
}
