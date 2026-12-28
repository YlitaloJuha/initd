//! Upgrade saved session data before deserializing the current format.
use super::{Desk, Snapshot};
use crate::model::{BOTH, Pending, Provider, Route, Session};
use anyhow::{Context, Result};
use serde_json::Value;
use std::io::Read;

fn restore_provider(order: &mut Value) -> Result<bool> {
    if order["route"] != "Duet" {
        return Ok(false);
    }
    let primary = serde_json::from_value::<Option<Provider>>(order["duet_primary"].take())?
        .unwrap_or(Provider::Claude);
    order["route"] = serde_json::to_value(Route::Single(primary))?;
    // The old permission presets were dormant while each side ran on a copy.
    for p in BOTH {
        let mode = order
            .pointer_mut(&format!("/profiles/{}/mode", p as usize))
            .context("Missing permission mode in saved profile")?;
        *mode = Value::from(p.modes()[0].0);
    }
    Ok(true)
}

// Preserve previously approved one-time text as visible, editable draft text.
fn recover_note(task: &mut Value) {
    if let (Some(note), Some(text)) = (
        task["order"]["decision"].as_str(),
        task["draft"]["text"].as_str(),
    ) && !note.trim().is_empty()
        && task["order"]["compact"] != true
        && task["order"]["clear"] != true
        && !text.trim_start().starts_with('/')
    {
        task["draft"]["text"] = Value::String(format!("Session note\n{note}\n\nRequest\n{text}"));
    }
}

pub(super) fn read(reader: impl Read) -> Result<Snapshot<Desk>> {
    let mut raw: Value = serde_json::from_reader(reader)?;
    // The previous 110% size is now the baseline. New saves use
    // interface_scale so a new selection of 110% survives future restarts.
    if raw["appearance"]["scale"] == 110 {
        raw["appearance"]["scale"] = Value::from(100);
    }
    if raw["default_route"] == "Duet" {
        raw["default_route"] = Value::Null;
    }
    let mut drafts = vec![];
    let mut notes = vec![];
    if let Some(sessions) = raw.get_mut("sessions").and_then(Value::as_array_mut) {
        for (index, s) in sessions.iter_mut().enumerate() {
            restore_provider(s.get_mut("order").context("Missing session order")?)?;
            // Earlier temporary chats kept only the old path. Their links
            // resolved against the first folder, if the chat still had one.
            if s["moved"].is_string() {
                let old = s["moved"].take();
                s["moved"] = match s["folders"].as_array().and_then(|dirs| dirs.first()) {
                    Some(current) => Value::Array(vec![old, current.clone()]),
                    None => Value::Null,
                };
            }
            if let Some(note) = s["decision"].as_str().filter(|n| !n.trim().is_empty()) {
                notes.push((index, note.to_owned()));
            }
            if let Some(queue) = s.get_mut("queue").and_then(Value::as_array_mut) {
                for task in queue.iter_mut() {
                    recover_note(task);
                    if restore_provider(task.get_mut("order").context("Missing queue order")?)? {
                        // A queue resume must never execute work originally meant for a copy.
                        drafts.push((index, serde_json::from_value::<Pending>(task.take())?));
                    }
                }
                queue.retain(|v| !v.is_null());
            }
        }
    }
    if let Some(schedules) = raw.get_mut("schedules").and_then(Value::as_array_mut) {
        for a in schedules {
            if restore_provider(
                a.pointer_mut("/task/order")
                    .context("Missing schedule order")?,
            )? {
                a["enabled"] = Value::Bool(false);
                a["status"] = Value::from(
                    "Paused after upgrade. Review before enabling. This now runs in the original project.",
                );
            }
        }
    }
    let mut snapshot: Snapshot<Desk> = serde_json::from_value(raw)?;
    for (index, task) in drafts {
        let source = &snapshot.desk.sessions[index];
        let mut recovered = Session::new(source.folders.clone(), task.order.route);
        recovered.title = format!("Recovered draft · {}", source.name());
        recovered.order.profiles = task.order.profiles;
        recovered.draft = task.draft;
        snapshot.desk.sessions.push(recovered);
    }
    // A private note was never part of chat history or the current draft.
    // Keep it out of both, including when recent history is shared with a worker.
    for (index, note) in notes {
        let source = &snapshot.desk.sessions[index];
        let mut recovered = Session::new(source.folders.clone(), source.order.route);
        recovered.title = format!("Recovered note · {}", source.name());
        recovered.draft.text = note;
        snapshot.desk.sessions.push(recovered);
    }
    Ok(snapshot)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Store;
    use serde_json::json;
    use std::fs;

    #[test]
    fn a_chat_saved_before_the_destination_was_stored_still_opens() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = crate::model::normalise(dir.path())?;
        let profile = root.join("profile");
        let old = profile.join("initd-scratch/0123456789ab/temporary");
        let current = root.join("shop");
        let other = root.join("other");
        fs::create_dir(&current)?;
        fs::create_dir(&other)?;
        let (mut store, mut desk) = Store::open(profile.clone())?;
        desk.session_mut().folders = vec![current.clone(), other.clone()];
        desk.session_mut().draft.text = "unsent draft".into();
        store.save(&mut desk)?;
        drop(store);

        let index = profile.join("sessions.json");
        let mut raw: Value = serde_json::from_slice(&fs::read(&index)?)?;
        raw["sessions"][0]["moved"] = json!(old);
        fs::write(&index, serde_json::to_vec(&raw)?)?;
        let (mut store, mut desk) = Store::open(profile.clone())?;
        assert_eq!(desk.session().current(&old.join("a")), current.join("a"));
        // After migration, changing the first folder must not retarget a link.
        desk.session_mut().folders.swap(0, 1);
        store.save(&mut desk)?;
        drop(store);
        let (_store, desk) = Store::open(profile)?;
        assert_eq!(desk.session().draft.text, "unsent draft");
        assert_eq!(desk.session().folders[0], other);
        assert_eq!(desk.session().current(&old.join("a")), current.join("a"));
        Ok(())
    }

    #[test]
    fn previous_interface_scale_is_rebased_only_once() -> Result<()> {
        for (old, expected) in [(90, 90), (100, 100), (110, 100), (125, 125)] {
            let mut raw = serde_json::to_value(Desk::default())?;
            raw["appearance"]
                .as_object_mut()
                .unwrap()
                .remove("interface_scale");
            raw["appearance"]["scale"] = json!(old);
            let mut saved = read(serde_json::to_vec(&raw)?.as_slice())?;
            assert_eq!(saved.desk.appearance.scale, expected);
            saved.desk.appearance.scale = 110;
            assert_eq!(
                read(serde_json::to_vec(&saved)?.as_slice())?
                    .desk
                    .appearance
                    .scale,
                110
            );
        }
        Ok(())
    }

    #[test]
    fn incomplete_saved_profiles_return_an_error() {
        let mut order = json!({"route":"Duet", "profiles":[]});
        assert!(restore_provider(&mut order).is_err());
    }

    #[test]
    fn old_two_provider_jobs_are_never_dispatched_on_the_original_project() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let (mut store, mut desk) = Store::open(dir.path().into())?;
        let s = desk.session_mut();
        s.folders.push(dir.path().into());
        s.title = "Checkout".into();
        s.draft.text = "Unsent changes".into();
        s.note("Old transcript", false);
        s.threads[1].id = Some("codex-thread".into());
        store.save(&mut desk)?;
        drop(store);
        let path = dir.path().join("sessions.json");
        let mut raw: Value = serde_json::from_slice(&fs::read(&path)?)?;
        raw["default_route"] = json!("Duet");
        let s = &mut raw["sessions"][0];
        let single = s["order"].clone();
        s["decision"] = json!("Private note");
        s["order"]["route"] = json!("Duet");
        s["order"]["duet_primary"] = json!("Codex");
        s["order"]["profiles"][1]["mode"] = json!("on-request");
        let mut old =
            json!({"order":s["order"],"draft":{"text":"Compare edits","images":["test.png"]}});
        old["order"]["decision"] = json!("Keep the threshold.");
        s["queue"] = json!([old,{"order":single,"draft":{"text":"Ordinary task","images":[]}}]);
        old["order"].as_object_mut().unwrap().remove("duet_primary");
        old["draft"] = json!({"text":"Weekly changes","images":[]});
        let id = s["id"].clone();
        raw["schedules"] = json!([{"session":id,"task":old,"hour":9,"minute":15,"weekdays":true,"enabled":true,"status":"Scheduled"}]);
        fs::write(&path, serde_json::to_vec(&raw)?)?;
        for _ in 0..2 {
            let (mut store, mut desk) = Store::open(dir.path().into())?;
            assert_eq!(desk.default_route, None);
            let s = desk.session();
            assert_eq!(s.order.primary(), Provider::Codex);
            assert_eq!(s.order.profiles[1].mode, "untrusted");
            assert_eq!(s.threads[1].id.as_deref(), Some("codex-thread"));
            assert_eq!(s.history[0].body, "Old transcript");
            assert_eq!(s.draft.text, "Unsent changes");
            assert!(s.paused && s.queue.len() == 1);
            assert_eq!(s.queue[0].draft.text, "Ordinary task");
            assert_eq!(s.history.len(), 1);
            assert_eq!(desk.sessions.len(), 3);
            let note = &desk.sessions[2];
            assert_eq!(note.title, "Recovered note · Checkout");
            assert_eq!(note.draft.text, "Private note");
            assert!(note.queue.is_empty() && note.history.is_empty());
            let recovered = &desk.sessions[1];
            assert_eq!(recovered.title, "Recovered draft · Checkout");
            assert_eq!(recovered.folders, s.folders);
            assert_eq!(recovered.order.primary(), Provider::Codex);
            assert_eq!(recovered.order.profiles[1].mode, "untrusted");
            assert_eq!(
                recovered.draft.text,
                "Session note\nKeep the threshold.\n\nRequest\nCompare edits"
            );
            assert_eq!(recovered.draft.images[0].to_str(), Some("test.png"));
            assert!(recovered.queue.is_empty());
            let schedule = &desk.schedules[0];
            assert!(!schedule.enabled && schedule.status.starts_with("Paused after upgrade"));
            assert_eq!(schedule.task.order.primary(), Provider::Claude);
            assert_eq!(schedule.task.draft.text, "Weekly changes");
            store.save(&mut desk)?;
        }
        Ok(())
    }
}
