//! Session persistence, publication, recovery and migration.
use super::*;
#[cfg(target_os = "macos")]
use std::io::{Read, Seek};

#[test]
fn old_chats_opt_out_and_new_chats_restore_the_primary_and_model_preference() -> Result<()> {
    let mut saved = serde_json::to_value(Desk::default())?;
    saved.as_object_mut().unwrap().remove("freehand_models");
    let s = saved["sessions"][0].as_object_mut().unwrap();
    s.remove("freehand_threads");
    let mut desk: Desk = serde_json::from_value(saved)?;
    assert!(!desk.chat_order(desk.session()).freehand());
    desk.freehand_models[1].insert("sample".into());
    let s = desk.session_mut();
    s.order.set_primary(Provider::Codex);
    s.order.profiles[1].model = "sample".into();
    s.freehand_threads[1].id = Some("private".into());
    s.freehand_threads[1].usage.used = Some(42);
    s.threads[1].id = Some("ordinary".into());
    assert!(desk.folders_locked(0));
    let mut desk: Desk = serde_json::from_value(serde_json::to_value(&desk)?)?;
    let order = desk.chat_order(desk.session());
    assert_eq!(order.primary(), Provider::Codex);
    assert!(order.freehand());
    assert_eq!(
        order.profiles[1].freehand_meter,
        "At draft time, context 42 tokens."
    );
    desk.session_mut().clear_context(&order);
    assert!(desk.session().freehand_threads[1].id.is_none());
    assert_eq!(desk.session().threads[1].id.as_deref(), Some("ordinary"));
    desk.new_session(true);
    assert!(desk.chat_order(desk.session()).freehand());
    assert!(desk.session().threads[1].id.is_none());
    Ok(())
}

#[test]
fn folders_are_fixed_once_any_work_belongs_to_them() -> Result<()> {
    let desk = Desk::default();
    assert!(!desk.folders_locked(0));
    let fresh = serde_json::to_value(&desk)?;
    let s = desk.session();
    let (order, id) = (s.order.clone(), s.id.clone());
    let task = crate::model::Pending::plain(order, "Check totals");
    let schedule = serde_json::from_value::<Schedule>(serde_json::json!({
        "session": id, "task": task, "hour": 9, "minute": 0, "weekdays": true,
        "enabled": false, "last_day": null, "status": ""
    }))?;
    let started: [&dyn Fn(&mut Desk); 6] = [
        &|d| d.session_mut().note("Reply", false),
        &|d| d.session_mut().queue.push_back(task.clone()),
        &|d| d.session_mut().interrupted = true,
        &|d| d.session_mut().background[1] = true,
        &|d| d.session_mut().freehand_threads[0].id = Some("thread".into()),
        &|d| d.schedules.push(schedule.clone()),
    ];
    for (i, start) in started.into_iter().enumerate() {
        let mut desk: Desk = serde_json::from_value(fresh.clone())?;
        start(&mut desk);
        assert!(desk.folders_locked(0), "{i}");
    }
    Ok(())
}

#[cfg(target_os = "macos")]
#[test]
fn backup_rewinds_and_tracks_external_index_replacement() -> Result<()> {
    use std::os::fd::AsRawFd;
    let temp = tempfile::tempdir()?;
    let dir = temp.path();
    let current = dir.join("sessions.json");
    let previous = dir.join("sessions.previous.json");
    let (mut store, mut desk) = Store::open(dir.into())?;
    desk.session_mut().draft.text = "first".into();
    store.save(&mut desk)?;
    let first = fs::read(&current)?;
    let fd = store.writer.published_index.as_ref().unwrap().as_raw_fd();
    let mut source = store.writer.backup_source(&current)?;
    assert_eq!(source.as_raw_fd(), fd);
    assert_eq!(source.stream_position()?, 0);
    store.writer.published_index = Some(source);
    desk.session_mut().draft.text = "other".into();
    store.save(&mut desk)?;
    assert_eq!(fs::read(&previous)?, first);
    assert_ne!(fs::read(&current)?, first);
    let replacement = dir.join("replacement");
    fs::write(&replacement, &first)?;
    fs::rename(replacement, &current)?;
    desk.session_mut().draft.text = "final".into();
    store.save(&mut desk)?;
    assert_eq!(fs::read(&previous)?, first);
    drop(store);
    let (_, reopened) = Store::open(dir.into())?;
    assert_eq!(reopened.session().draft.text, "final");
    Ok(())
}

#[cfg(unix)]
#[test]
fn failed_open_releases_inherited_lock_before_recovery() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let dir = temp.path();
    let (mut store, mut desk) = Store::open(dir.into())?;
    store.save(&mut desk)?;
    store.save(&mut desk)?;
    drop(store);
    fs::write(dir.join("sessions.json"), b"{")?;
    let lock = ProfileLock::acquire(dir)?;
    // Simulate a child inheriting the descriptor before parsing fails.
    let inherited = lock.0.try_clone()?;
    assert!(Store::read_locked(dir.into(), dir.join("media"), lock, false).is_err());
    assert!(Store::export_previous(dir.into())?.is_file());
    drop(inherited);
    Ok(())
}

#[cfg(unix)]
#[test]
fn reopen_after_close_even_if_a_child_still_has_the_descriptor() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (store, _) = Store::open(dir.path().into())?;
    let inherited = store._lock.0.try_clone()?;
    assert!(Store::open(dir.path().into()).is_err());
    drop(store);
    let (next, _) = Store::open(dir.path().into())?;
    drop(inherited);
    assert!(Store::open(dir.path().into()).is_err());
    drop(next);
    Ok(())
}
#[test]
fn usage_survives_reopen_including_failed_and_resumed_turns() -> Result<()> {
    use crate::usage::{Meter, Tokens};
    let dir = tempfile::tempdir()?;
    let (mut store, mut desk) = Store::open(dir.path().into())?;
    let ledger = &mut desk.session_mut().ledger;
    let record = |ledger: &mut crate::usage::Ledger, input, output, resumed| {
        let mut meter = Meter::default();
        meter.model = "example".into();
        meter.resumed = resumed;
        meter.codex_usage(
            ledger,
            Some(Tokens {
                input,
                output,
                ..Default::default()
            }),
            None,
        );
        meter.finish(Provider::Codex, ledger, 1000, false);
    };
    record(ledger, 800, 12, false);
    Meter::default().finish(Provider::Claude, ledger, 900, true);
    store.save(&mut desk)?;
    store.save(&mut desk)?;
    drop(store);
    let (_, mut desk) = Store::open(dir.path().into())?;
    let ledger = &mut desk.session_mut().ledger;
    assert_eq!(ledger.records.len(), 2);
    assert!(ledger.records[1].failed);
    record(ledger, 910, 22, true);
    assert_eq!(ledger.records[2].charges[0].tokens.unwrap().total(), 120);
    // Opening with some of the records would lock out every later save.
    let log = log_path(dir.path(), &desk.session().id)?.with_extension("usage.jsonl");
    fs::write(&log, "{}")?;
    let error = Store::open(dir.path().into()).err().unwrap();
    assert_eq!(error.to_string(), "Truncated session history");
    Ok(())
}
#[test]
fn previous_index_exports_only_committed_rows_without_repairing_in_place() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let dir = temp.path();
    let (mut store, mut desk) = Store::open(dir.into())?;
    let log = log_path(dir, &desk.session().id)?;
    desk.session_mut().note("saved message", false);
    desk.session_mut().draft.text = "unsent draft".into();
    store.save(&mut desk)?;
    desk.session_mut().note("later message", false);
    store.save(&mut desk)?;
    assert!(Store::export_previous(dir.into()).is_err());
    drop(store);
    let index = dir.join("sessions.json");
    fs::write(&index, b"{")?;
    let before = fs::read(&log)?;
    assert!(Store::open(dir.into()).is_err());
    let exported = fs::read_to_string(Store::export_previous(dir.into())?)?;
    assert!(exported.contains("saved message") && exported.contains("unsent draft"));
    assert!(!exported.contains("later message"));
    assert_eq!(fs::read(index)?, b"{");
    assert_eq!(fs::read(&log)?, before);
    fs::remove_file(log)?;
    assert!(Store::export_previous(dir.into()).is_err());
    Ok(())
}

#[test]
fn a_damaged_or_missing_index_is_never_opened_as_a_smaller_one() -> Result<()> {
    use serde_json::{Value, json};
    let dir = tempfile::tempdir()?;
    let index = dir.path().join("sessions.json");
    let (mut store, mut desk) = Store::open(dir.path().into())?;
    desk.session_mut().note("saved", false);
    let id = desk.session().id.clone();
    store.save(&mut desk)?;
    store.save(&mut desk)?;
    drop(store);
    let refusal = || format!("{:#}", Store::open(dir.path().into()).err().unwrap());
    let mut saved: Value = serde_json::from_slice(&fs::read(&index)?)?;
    saved["open_tabs"] = json!([7, 0, 0]);
    let twice = json!([saved["sessions"][0], saved["sessions"][0]]);
    for (path, value, reason) in [
        ("/active", json!(1), "Invalid session index"),
        ("/sessions", twice, "Duplicate session ID"),
        (
            "/sessions/0/id",
            json!(format!("{{{id}}}")),
            "Invalid session ID",
        ),
        (
            &format!("/history_index/{id}/rows"),
            json!(2),
            "Unexpected history length",
        ),
    ] {
        let mut damaged = saved.clone();
        *damaged.pointer_mut(path).unwrap() = value;
        fs::write(&index, serde_json::to_vec(&damaged)?)?;
        assert!(refusal().contains(reason), "{}", refusal());
    }
    fs::write(&index, serde_json::to_vec(&saved)?)?;
    let desk = Store::open(dir.path().into())?.1;
    assert_eq!(desk.session().history[0].body, "saved");
    assert_eq!(desk.open_tabs, [0]);
    fs::remove_file(index)?;
    assert!(refusal().starts_with("Session index missing"));
    Ok(())
}

#[cfg(unix)]
#[test]
fn an_existing_profile_folder_becomes_private() -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir()?;
    fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o755))?;
    let _open = Store::open(dir.path().into())?;
    assert_eq!(dir.path().metadata()?.permissions().mode() & 0o777, 0o700);
    Ok(())
}

#[test]
fn autosave_exit_before_publication_preserves_last_durable_draft() -> Result<()> {
    const CHILD: &str = "INITD_TEST_EXIT_DURING_AUTOSAVE";
    if let Some(base) = std::env::var_os(CHILD) {
        let profile_stage = std::env::var("INITD_TEST_STAGE")?;
        let profile = PathBuf::from(base).join("profile");
        fs::create_dir(&profile)?;
        let (mut store, mut desk) = Store::open(profile)?;
        desk.session_mut().draft.text = "acknowledged".into();
        store.save(&mut desk)?;
        store.writer.after_backup = profile_stage == "after";
        let (entered, _resume) = store.hold_publication();
        desk.session_mut().draft.text = "publishing".into();
        desk.session_mut().note("never published", false);
        store.start(&mut desk, || {})?;
        entered.recv_timeout(std::time::Duration::from_secs(120))?;
        std::process::exit(78);
    }
    for stage in ["before", "after"] {
        let base = tempfile::tempdir()?;
        let status = crate::test_support::this_test()?
            .env(CHILD, base.path())
            .env("INITD_TEST_STAGE", stage)
            .status()?;
        assert_eq!(status.code(), Some(78));
        let profile = base.path().join("profile");
        let (mut store, mut desk) = Store::open(profile.clone())?;
        assert_eq!(desk.session().draft.text, "acknowledged");
        assert!(desk.session().history.is_empty());
        desk.session_mut().draft.text = "resumed".into();
        desk.session_mut().note("kept", false);
        store.start(&mut desk, || {})?;
        drop(store);
        let (_, desk) = Store::open(profile)?;
        assert_eq!(desk.session().draft.text, "resumed");
        assert_eq!(desk.session().history[0].body, "kept");
    }
    Ok(())
}

#[cfg(target_os = "macos")]
fn disposable_volume() -> Result<(PathBuf, File)> {
    use std::os::unix::fs::MetadataExt;
    const MIB: u64 = 1 << 20;
    let (volume, lock) = crate::test_support::lock_test_volume()?;
    assert_ne!(
        volume.metadata()?.dev(),
        volume.parent().unwrap().metadata()?.dev()
    );
    assert!(fs2::total_space(&volume)? <= 128 * MIB);
    assert!(fs2::available_space(&volume)? >= 80 * MIB);
    Ok((volume, lock))
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "requires INITD_TEST_VOLUME pointing to an empty disposable 96 MiB disk image"]
fn autosave_disk_full_preserves_both_indexes_and_retries() -> Result<()> {
    const MIB: u64 = 1 << 20;
    let (volume, _lock) = disposable_volume()?;
    let base = tempfile::tempdir_in(&volume)?;
    let profile = base.path().join("profile");
    fs::create_dir(&profile)?;
    let (mut store, mut desk) = Store::open(profile.clone())?;
    desk.session_mut().note("retained", false);
    store.save(&mut desk)?;
    let old = "a".repeat(4 * MIB as usize);
    desk.session_mut().draft.text = old;
    store.save(&mut desk)?;
    let indexes = || -> std::io::Result<_> {
        Ok((
            fs::read(profile.join("sessions.json"))?,
            fs::read(profile.join("sessions.previous.json"))?,
        ))
    };
    let before = indexes()?;
    let mut filler = File::create_new(base.path().join("fill"))?;
    let size = fs2::available_space(&volume)? - 2 * MIB;
    std::io::copy(&mut std::io::repeat(1).take(size), &mut filler)?;
    // Fail first while writing the new index, then copying the old one.
    for draft in ["b".repeat(5 * MIB as usize), "retry".into()] {
        desk.session_mut().draft.text = draft;
        store.start(&mut desk, || {})?;
        let error = store.finish(&mut desk).unwrap_err();
        assert_eq!(
            error.downcast_ref::<std::io::Error>().map(|e| e.kind()),
            Some(std::io::ErrorKind::StorageFull),
            "{error:#}"
        );
        assert!(indexes()? == before);
    }
    // Unlinking alone leaves the blocks allocated if another reader has the file open.
    filler.set_len(0)?;
    assert!(fs2::available_space(&volume)? > 8 * MIB);
    store.start(&mut desk, || {})?;
    store.finish(&mut desk)?;
    drop(store);
    let (_, desk) = Store::open(profile)?;
    assert_eq!(desk.session().draft.text, "retry");
    assert_eq!(desk.session().history.len(), 1);
    Ok(())
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "requires INITD_TEST_VOLUME pointing to an empty disposable 96 MiB disk image"]
fn disk_full_at_index_replacement_recovers_a_complete_snapshot() -> Result<()> {
    let (volume, _lock) = disposable_volume()?;
    let base = tempfile::tempdir_in(&volume)?;
    let profile = base.path().join("profile");
    let (mut store, mut desk) = Store::open(profile.clone())?;
    desk.session_mut().note("saved row", false);
    desk.session_mut().draft.text = "before".into();
    store.save(&mut desk)?;
    let before = fs::read(profile.join("sessions.json"))?;
    store.writer.after_backup = true;
    let (entered, resume) = store.hold_publication();
    desk.session_mut().draft.text = "after".into();
    store.start(&mut desk, || {})?;
    entered.recv_timeout(std::time::Duration::from_secs(120))?;
    let mut filler = File::create_new(base.path().join("fill"))?;
    let error = std::io::copy(&mut std::io::repeat(0x55).take(129 << 20), &mut filler).unwrap_err();
    assert_eq!(error.kind(), std::io::ErrorKind::StorageFull);
    // One block can be left, which no file gets.
    assert!(fs2::available_space(&volume)? <= 4096);
    resume.send(())?;
    // A metadata-only rename may still succeed on a full filesystem.
    let result = store.finish(&mut desk);
    filler.set_len(0)?;
    eprintln!("Replacement on full volume: {result:?}");
    assert_eq!(fs::read(profile.join("sessions.previous.json"))?, before);
    let expected = match result {
        Ok(()) => "after",
        Err(e) => {
            assert_eq!(
                e.downcast_ref::<tempfile::PersistError>()
                    .unwrap()
                    .error
                    .kind(),
                std::io::ErrorKind::StorageFull
            );
            assert_eq!(fs::read(profile.join("sessions.json"))?, before);
            "before"
        }
    };
    drop(store);
    let (mut store, mut desk) = Store::open(profile.clone())?;
    assert_eq!(desk.session().draft.text, expected);
    assert_eq!(desk.session().history.len(), 1);
    desk.session_mut().draft.text = "retry".into();
    store.save(&mut desk)?;
    drop(store);
    assert_eq!(Store::open(profile)?.1.session().draft.text, "retry");
    Ok(())
}

#[test]
fn synchronous_save_follows_pending_autosave_and_commits_new_rows() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut store, mut desk) = Store::open(dir.path().into())?;
    desk.session_mut().draft.text = "pending".into();
    store.start(&mut desk, || {})?;
    desk.session_mut().draft.text = "dispatch".into();
    desk.session_mut().note("new row", false);
    store.save(&mut desk)?;
    let previous: Snapshot<Desk> =
        serde_json::from_slice(&fs::read(dir.path().join("sessions.previous.json"))?)?;
    assert_eq!(previous.desk.session().draft.text, "pending");
    desk.session_mut().note("another row", false);
    drop(store);
    let (_, desk) = Store::open(dir.path().into())?;
    assert_eq!(desk.session().draft.text, "dispatch");
    assert_eq!(desk.session().history.len(), 1);
    assert_eq!(desk.session().history[0].body, "new row");
    Ok(())
}

#[test]
fn process_exit_after_log_sync_keeps_acknowledged_checkpoint() -> Result<()> {
    const CHILD: &str = "INITD_TEST_EXIT_AFTER_LOG_SYNC";
    if let Some(base) = std::env::var_os(CHILD) {
        let profile = PathBuf::from(base).join("profile");
        fs::create_dir(&profile)?;
        let (mut store, mut desk) = Store::open(profile.clone())?;
        desk.session_mut().note("saved", false);
        desk.session_mut().draft.text = "acknowledged".into();
        store.save(&mut desk)?;
        desk.session_mut().note("unpublished", false);
        let session = desk.session();
        let (path, last) = (
            log_path(&profile, &session.id)?,
            store.history_index[&session.id],
        );
        let mut rows = vec![];
        push_row(&mut rows, &session.history[1])?;
        append_log(&path, &rows, last.bytes)?;
        // Leave the profile locked and skip all destructors before index publication.
        std::process::exit(77);
    }
    let base = tempfile::tempdir()?;
    let status = crate::test_support::this_test()?
        .env(CHILD, base.path())
        .status()?;
    assert_eq!(status.code(), Some(77));
    let profile = base.path().join("profile");
    let (mut store, mut desk) = Store::open(profile.clone())?;
    assert_eq!(desk.session().draft.text, "acknowledged");
    assert_eq!(desk.session().history.len(), 1);
    assert_eq!(desk.session().history[0].body, "saved");
    desk.session_mut().note("retry", false);
    store.save(&mut desk)?;
    drop(store);
    let (_, desk) = Store::open(profile)?;
    assert_eq!(desk.session().history.len(), 2);
    assert_eq!(desk.session().history[1].body, "retry");
    Ok(())
}

#[test]
fn interrupted_append_is_ignored_and_only_new_entries_are_saved() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let (mut store, mut desk) = Store::open(tmp.path().into())?;
    let log = log_path(tmp.path(), &desk.session().id)?;
    desk.session_mut().note("kept\nwith a newline", false);
    store.save(&mut desk)?;
    let original = fs::read(&log)?;
    desk.session_mut().draft.text = "unsent".into();
    store.save(&mut desk)?;
    assert_eq!(fs::read(&log)?, original);
    File::options()
        .append(true)
        .open(&log)?
        .write_all(b"{incomplete")?;
    drop(store);
    let (mut store, mut desk) = Store::open(tmp.path().into())?;
    assert_eq!(desk.session().history.len(), 1);
    assert_eq!(desk.session().draft.text, "unsent");
    desk.session_mut().note("next", true);
    desk.new_session(false);
    desk.session_mut().note("separate", false);
    store.save(&mut desk)?;
    assert!(fs::read(&log)?.starts_with(&original));
    drop(store);
    let (store, desk) = Store::open(tmp.path().into())?;
    assert_eq!(desk.sessions[0].history.len(), 2);
    assert_eq!(desk.sessions[0].history[1].body, "next");
    assert_eq!(desk.session().history[0].body, "separate");
    drop(store);
    fs::write(log, "incomplete")?;
    assert!(Store::open(tmp.path().into()).is_err());
    Ok(())
}

#[test]
fn opting_out_keeps_the_step_index_and_omits_new_details() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut store, mut desk) = Store::open(dir.path().into())?;
    let mut reply = crate::model::Entry::output("Claude", "Answer");
    reply.work = Some(crate::model::Work {
        secs: 9,
        steps: vec![(false, "Read file".into())],
        details: vec![crate::model::StepDetail {
            input: "private".into(),
            output: "private".repeat(2000),
            ..Default::default()
        }],
        summary: "private".into(),
        todos: vec![(crate::model::Stage::Done, "private".into())],
    });
    desk.appearance.keep_details = false;
    desk.session_mut().history.push(reply);
    store.save(&mut desk)?;
    let log = log_path(dir.path(), &desk.session().id)?;
    assert!(!fs::read_to_string(log)?.contains("private"));
    assert_eq!(fs::read_dir(dir.path().join("history"))?.count(), 1);
    drop(store);
    let (_store, desk) = Store::open(dir.path().into())?;
    assert!(!desk.appearance.keep_details);
    let work = desk.session().history[0].work.as_ref().unwrap();
    assert_eq!(work.steps[0].1, "Read file");
    assert!(work.summary.is_empty() && work.details.is_empty() && work.todos.is_empty());
    Ok(())
}

#[test]
fn a_link_in_place_of_a_history_log_cannot_change_another_file() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut store, mut desk) = Store::open(dir.path().into())?;
    store.save(&mut desk)?;
    let id = desk.session().id.clone();
    let path = log_path(dir.path(), &id)?;
    let other = dir.path().join("another file");
    fs::write(&other, "keep this")?;
    desk.session_mut().note("new message", false);
    let mut check = || -> Result<()> {
        let result = store.save(&mut desk);
        assert_eq!(fs::read_to_string(&other)?, "keep this");
        assert!(result.is_err());
        assert_eq!(store.saved_rows(&id), 0);
        fs::remove_file(&path)?;
        Ok(())
    };
    fs::hard_link(&other, &path)?;
    check()?;
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&other, &path)?;
        check()?;
    }
    store.save(&mut desk)?;
    drop(store);
    let (_store, desk) = Store::open(dir.path().into())?;
    assert_eq!(desk.session().history[0].body, "new message");
    Ok(())
}

#[test]
fn retrying_a_save_never_substitutes_another_tool_result() -> Result<()> {
    use crate::model::{Entry, StepDetail, Work};
    let dir = tempfile::tempdir()?;
    let (mut store, mut desk) = Store::open(dir.path().into())?;
    store.save(&mut desk)?;
    let id = desk.session().id.clone();
    let original = "A".repeat(9000);
    let mut reply = Entry::output("Claude", "Answer");
    reply.work = Some(Work {
        details: vec![StepDetail {
            output: original.clone(),
            ..Default::default()
        }],
        ..Default::default()
    });
    desk.session_mut().history.push(reply);
    let path = log_path(dir.path(), &id)?;
    fs::create_dir(&path)?;
    assert!(store.save(&mut desk).is_err());
    fs::remove_dir(&path)?;
    let work = desk.session().history[0].work.as_ref().unwrap();
    let key = work.details[0].output_file.clone().unwrap();
    let file = log_path(dir.path(), &key)?.with_extension("tool.txt");
    assert_eq!(fs::read_to_string(&file)?, original);
    // The size is unchanged. Check every byte, including the final chunk.
    let mut different = original.clone();
    different.pop();
    different.push('B');
    fs::write(&file, &different)?;
    store.start(&mut desk, || {})?;
    let result = store.finish(&mut desk);
    assert!(desk.session().history[0].work.as_ref().unwrap().details[0].output == original);
    assert_eq!(store.saved_rows(&id), 0);
    assert!(result.unwrap_err().to_string().contains("tool result"));
    assert_eq!(fs::read_to_string(&file)?, different);
    fs::rename(&file, dir.path().join("other result"))?;
    store.save(&mut desk)?;
    drop(store);
    let (_store, desk) = Store::open(dir.path().into())?;
    let detail = &desk.session().history[0].work.as_ref().unwrap().details[0];
    assert_eq!(
        Store::tool_output(dir.path(), detail.output_file.as_deref().unwrap())?,
        original
    );
    Ok(())
}

#[test]
fn a_retried_save_keeps_large_results_that_already_have_a_file() -> Result<()> {
    use crate::model::{Entry, StepDetail, Work};
    let dir = tempfile::tempdir()?;
    let (mut store, mut desk) = Store::open(dir.path().into())?;
    let large = "test passed\n".repeat(1000);
    let mut reply = Entry::output("Claude", "Answer");
    reply.work = Some(Work {
        details: [large.as_str(), "short"]
            .map(|output| StepDetail {
                output: output.into(),
                ..Default::default()
            })
            .into(),
        ..Default::default()
    });
    desk.session_mut().history.push(reply);
    // A folder in the way of the transcript stops the first save halfway.
    let log = log_path(dir.path(), &desk.session().id)?;
    fs::create_dir(&log)?;
    assert!(store.save(&mut desk).is_err());
    fs::remove_dir(&log)?;
    store.save(&mut desk)?;
    drop(store);
    let (_store, desk) = Store::open(dir.path().into())?;
    let details = &desk.session().history[0].work.as_ref().unwrap().details;
    let key = details[0].output_file.as_deref().unwrap();
    assert_eq!(Store::tool_output(dir.path(), key)?, large);
    assert_eq!(details[1].output, "short");
    // The transcript and one result.
    assert_eq!(fs::read_dir(dir.path().join("history"))?.count(), 2);
    Ok(())
}

#[test]
fn a_save_in_the_background_changes_the_desk_only_once_it_is_on_disk() -> Result<()> {
    use crate::model::{Entry, StepDetail, Work};
    let dir = tempfile::tempdir()?;
    let (mut store, mut desk) = Store::open(dir.path().into())?;
    store.save(&mut desk)?;
    let id = desk.session().id.clone();
    let large = "test passed\n".repeat(1000);
    let mut reply = Entry::output("Claude", "Answer");
    reply.work = Some(Work {
        details: vec![StepDetail {
            output: large.clone(),
            ..Default::default()
        }],
        ..Default::default()
    });
    desk.session_mut().history.push(reply);
    let result = |desk: &Desk| {
        let work = desk.session().history[0].work.as_ref().unwrap();
        let detail = &work.details[0];
        (detail.output.clone(), detail.output_file.clone().unwrap())
    };
    let files = || Ok::<_, std::io::Error>(fs::read_dir(dir.path().join("history"))?.count());

    // A folder in the way of the backup stops the first save at its last step.
    let blocked = dir.path().join("sessions.previous.json");
    let _ = fs::remove_file(&blocked);
    fs::create_dir(&blocked)?;
    store.start(&mut desk, || {})?;
    assert!(store.start(&mut desk, || {}).is_err(), "one at a time");
    assert!(store.finish(&mut desk).is_err() && !store.saving());
    assert_eq!(store.saved_rows(&id), 0);
    let (output, key) = result(&desk);
    assert_eq!(output, large);
    assert_eq!(files()?, 2);
    fs::remove_dir(&blocked)?;

    let (entered, resume) = store.hold_publication();
    let (woken, wake) = mpsc::channel();
    store.start(&mut desk, move || woken.send(()).unwrap())?;
    entered.recv_timeout(std::time::Duration::from_secs(120))?;
    // Rows and results that come in meanwhile belong to the next save.
    desk.session_mut().note("later", false);
    assert!(store.poll(&mut desk).is_none() && store.saving());
    assert_eq!(store.saved_rows(&id), 0);
    assert_eq!(result(&desk), (large.clone(), key.clone()));
    resume.send(())?;
    wake.recv_timeout(std::time::Duration::from_secs(120))?;
    store.poll(&mut desk).context("the result is there")??;
    assert_eq!(store.saved_rows(&id), 1);
    assert_eq!(result(&desk), (String::new(), key.clone()));
    assert_eq!(Store::tool_output(dir.path(), &key)?, large);
    assert_eq!(files()?, 2);

    store.save(&mut desk)?;
    drop(store);
    let (_store, desk) = Store::open(dir.path().into())?;
    let bodies: Vec<_> = desk.session().history.iter().map(|e| &e.body).collect();
    assert_eq!(bodies, ["Answer", "later"]);
    assert_eq!(result(&desk), (String::new(), key));
    Ok(())
}

#[test]
fn migrating_an_inline_history_never_fabricates_missing_tool_output() -> Result<()> {
    use crate::model::{Entry, StepDetail, Work};
    let dir = tempfile::tempdir()?;
    let key = uuid::Uuid::new_v4().to_string();
    let mut reply = Entry::output("Claude", "Answer");
    reply.work = Some(Work {
        details: vec![StepDetail {
            output_file: Some(key.clone()),
            ..Default::default()
        }],
        ..Default::default()
    });
    let mut data = serde_json::to_value(Desk::default())?;
    data["sessions"][0]["history"] = serde_json::json!([reply]);
    fs::write(dir.path().join("sessions.json"), serde_json::to_vec(&data)?)?;
    let (mut store, mut desk) = Store::open(dir.path().into())?;
    store.save(&mut desk)?;
    drop(store);
    let (_store, desk) = Store::open(dir.path().into())?;
    let work = desk.session().history[0].work.as_ref().unwrap();
    assert_eq!(work.details[0].output_file.as_deref(), Some(key.as_str()));
    assert!(Store::tool_output(dir.path(), &key).is_err());
    Ok(())
}

#[test]
fn inline_history_migrates_on_first_successful_save() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("sessions.json");
    let mut data = serde_json::to_value(Desk::default())?;
    data["sessions"][0]["history"] =
        serde_json::json!([crate::model::Entry::output("Codex", "legacy")]);
    fs::write(&path, serde_json::to_vec(&data)?)?;
    let (mut store, mut desk) = Store::open(tmp.path().into())?;
    assert_eq!(desk.session().history.len(), 1);
    store.save(&mut desk)?;
    assert!(!fs::read_to_string(path)?.contains("legacy"));
    drop(store);
    let (_, desk) = Store::open(tmp.path().into())?;
    assert_eq!(desk.session().history[0].body, "legacy");
    Ok(())
}
#[test]
fn message_times_are_saved_and_older_history_loads_without_them() -> Result<()> {
    use crate::model::Entry;
    let tmp = tempfile::tempdir()?;
    let mut data = serde_json::to_value(Desk::default())?;
    let mut legacy = serde_json::to_value(Entry::output("Codex", "legacy"))?;
    legacy.as_object_mut().unwrap().remove("sent");
    data["sessions"][0]["history"] = serde_json::json!([legacy]);
    fs::write(tmp.path().join("sessions.json"), serde_json::to_vec(&data)?)?;
    let (mut store, mut desk) = Store::open(tmp.path().into())?;
    let mut prompt = Entry::output("You  ·  Claude", "Check the totals");
    prompt.input = true;
    prompt.sent = Some(1_797_600_000);
    let mut reply = Entry::output("Claude", "Totals match.");
    reply.sent = Some(1_797_600_012);
    desk.session_mut().history.extend([prompt, reply]);
    store.save(&mut desk)?;
    drop(store);
    let (_store, desk) = Store::open(tmp.path().into())?;
    let times: Vec<_> = desk.session().history.iter().map(|e| e.sent).collect();
    assert_eq!(times, [None, Some(1_797_600_000), Some(1_797_600_012)]);
    Ok(())
}
#[test]
fn interrupted_background_tasks_are_settled_once_without_restarting() -> Result<()> {
    use Provider::{Claude, Codex};
    for busy in [vec![Claude], vec![Codex], vec![Claude, Codex]] {
        let dir = tempfile::tempdir()?;
        let (mut store, mut desk) = Store::open(dir.path().into())?;
        let s = desk.session_mut();
        for &provider in &busy {
            s.background[provider as usize] = true;
            s.threads[provider as usize].id = Some(provider.name().into());
            for status in ["running", "completed"] {
                s.subsessions.push_back(crate::model::Subsession {
                    provider,
                    id: status.into(),
                    description: "Check totals".into(),
                    status: status.into(),
                });
            }
        }
        store.save(&mut desk)?;
        drop(store);
        for _ in 0..2 {
            let (mut store, mut desk) = Store::open(dir.path().into())?;
            let s = desk.session();
            assert!(s.paused && !s.interrupted && !s.background.contains(&true));
            assert_eq!(s.history.len(), busy.len());
            for (note, p) in s.history.iter().zip(&busy) {
                let expected = format!("{} background work was interrupted", p.name());
                assert!(note.failed && note.body.starts_with(&expected));
            }
            assert_eq!(s.subsessions.len(), 2 * busy.len());
            for child in &s.subsessions {
                let expected = if child.id == "running" {
                    "interrupted"
                } else {
                    "completed"
                };
                assert_eq!(child.status, expected);
                assert_eq!(
                    s.threads[child.provider as usize].id.as_deref(),
                    Some(child.provider.name())
                );
            }
            store.save(&mut desk)?;
        }
    }
    Ok(())
}
#[test]
fn restored_queues_are_paused_and_do_not_reuse_elevated_permissions() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let (mut store, mut desk) = Store::open(temp.path().into())?;
    let s = desk.session_mut();
    s.folders = vec!["one".into()];
    for p in crate::model::BOTH {
        s.order.route = Route::Single(p);
        s.order.profiles[p as usize].mode = p.modes().last().unwrap().0.into();
        s.push(crate::model::Pending {
            order: s.order.clone(),
            draft: crate::model::Draft {
                text: p.name().into(),
                ..Default::default()
            },
        })?;
    }
    store.save(&mut desk)?;
    drop(store);
    let (_, mut restored) = Store::open(temp.path().into())?;
    let s = restored.session_mut();
    assert!(s.paused && s.take_turn().is_none());
    assert!(s.order.profiles.iter().all(|p| !p.unrestricted()));
    s.paused = false;
    for p in crate::model::BOTH {
        let task = s.take_turn().unwrap();
        assert_eq!(task.draft.text, p.name());
        assert_eq!(task.order.profiles[p as usize].mode, p.modes()[0].0);
        s.finish(true);
    }
    Ok(())
}
#[test]
fn new_with_same_folders_is_a_fresh_thread() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let (mut s, mut desk) = Store::open(temp.path().into())?;
    let chat = desk.session_mut();
    chat.folders = vec!["one".into(), "two".into()];
    chat.threads[0].id = Some("previous".into());
    chat.draft.text = "unsent".into();
    chat.interrupted = true;
    desk.new_session(true);
    assert!(desk.session().threads[0].id.is_none());
    assert_eq!(desk.session().folders, desk.sessions[0].folders);
    assert!(desk.session().draft.text.is_empty());
    s.save(&mut desk)?;
    assert!(Store::open(temp.path().into()).is_err());
    drop(s);
    let (_, restored) = Store::open(temp.path().into())?;
    assert_eq!(restored.sessions[0].draft.text, "unsent");
    assert!(restored.sessions[0].paused);
    Ok(())
}
