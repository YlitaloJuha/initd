use super::*;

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
            assert!(clean(&[tree], &from, &to, side).is_err());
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
