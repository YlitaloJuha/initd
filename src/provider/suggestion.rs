//! Optional, ephemeral composer text. No suggestion can execute a command,
//! approve work, change the answer or advance the queue.
use super::*;

fn clean(raw: &str) -> Option<String> {
    let text = raw.trim();
    (!text.is_empty()
        && text.chars().count() <= 180
        && !text.chars().any(char::is_control)
        && !text.starts_with(['/', '!', '$', '@', '`'])
        && !text.eq_ignore_ascii_case("NONE"))
    .then(|| text.to_owned())
}

const PROMPT: &str = "Predict a short natural next user message following this conversation. Use the user's language. Return only that one line, no quotes or labels. Do not use tools. If no follow-up is likely, return NONE.";
type Target = std::sync::Weak<std::sync::OnceLock<String>>;

// Resolve the foreground job before waiting for a prediction. Dropping the
// empty draft's slot cancels this work, even while the CLI is silent.
fn target(events: &Events) -> Option<Target> {
    if events.stopped() {
        return None;
    }
    let (tx, rx) = mpsc::sync_channel(1);
    events.emit(Signal::OfferSuggestion(tx));
    rx.recv_timeout(Duration::from_secs(2))
        .ok()
        .filter(|t| t.strong_count() > 0)
}

fn receive(
    pipe: &Pipe,
    target: &Target,
    seconds: u64,
    matches: impl Fn(&Value) -> Option<&Value>,
) -> bool {
    let start = Instant::now();
    while target.strong_count() > 0 && start.elapsed() < Duration::from_secs(seconds) {
        let v = match pipe.poll(Duration::from_millis(40)) {
            Ok(Some(v)) => v,
            Ok(None) => continue,
            Err(_) => break,
        };
        if let Some(text) = matches(&v) {
            if let Some(value) = text.as_str().and_then(clean)
                && let Some(slot) = target.upgrade()
            {
                let _ = slot.set(value);
            }
            return true;
        }
    }
    false
}

pub(super) fn codex(pipe: &mut Pipe, events: &Events, thread: &str, turn: &str, id: u64) {
    let Some(target) = target(events) else { return };
    let request = json!({
        "method":"thread/sample","id":id,"params":{"threadId":thread,"expectedTurnId":turn,
        "turnTrigger":"automation","effort":"low","prompt":PROMPT}
    });
    if pipe.send_owned(request).is_ok() {
        receive(pipe, &target, 12, |v| {
            (v["id"] == id && v["method"].is_null() && v["result"]["sourceTurnId"] == turn)
                .then_some(&v["result"]["text"])
        });
    }
}

pub(super) fn claude(pipe: &mut Pipe, events: &Events, t: &Turn, session: Option<&str>) {
    let Some(target) = target(events) else { return };
    if receive(pipe, &target, 3, |v| {
        (v["type"] == "prompt_suggestion").then_some(&v["suggestion"])
    }) {
        return;
    }
    // Some CLI versions accept --prompt-suggestions but produce no event.
    // Ask on an isolated fork, never by appending a turn to the user's chat.
    let Some(id) = session.filter(|id| uuid::Uuid::parse_str(id).is_ok()) else {
        return;
    };
    if target.strong_count() == 0 {
        return;
    }
    let mut cmd = cli(&t.exe);
    cmd.current_dir(&t.folders[0]).args(claude::STREAM).args([
        "--restricted",
        "--strict-mcp-config",
        "--tools",
        "",
        "--no-session-persistence",
        "--resume",
        id,
        "--fork-session",
    ]);
    if !t.profile.model.is_empty() {
        cmd.args(["--model", &t.profile.model]);
    }
    let Ok(mut fork) = Pipe::spawn(&mut cmd) else {
        return;
    };
    let request = json!({"type":"user","message":{"role":"user","content":PROMPT}});
    if fork.send_owned(request).is_ok() {
        receive(&fork, &target, 12, |v| {
            (v["type"] == "result" && v["subtype"] == "success" && v["is_error"] != true)
                .then_some(&v["result"])
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_short_plain_drafts() {
        for raw in [
            "",
            " NONE ",
            " /clear",
            "@file",
            "!run",
            "$skill",
            "`rm`",
            "two\nlines",
            &"x".repeat(181),
        ] {
            assert_eq!(clean(raw), None);
        }
        assert_eq!(clean("  Show the diff  ").as_deref(), Some("Show the diff"));
    }

    // Answer the offer as the composer does, with the slot of an empty draft.
    #[cfg(unix)]
    fn offer(slot: &Target, ask: impl FnOnce(&Events)) {
        let sink = |signal| {
            if let Signal::OfferSuggestion(reply) = signal {
                reply.send(slot.clone()).unwrap();
            }
        };
        ask(&Events::new(&sink, &AtomicBool::new(false)));
    }

    #[cfg(unix)]
    #[test]
    fn codex_fills_an_open_draft_with_the_reply_for_this_turn() -> Result<()> {
        let mut pipe = Pipe::spawn(process::command(Path::new("/bin/sh")).args([
            "-c",
            r#"
                read -r line
                case "$line" in *'"expectedTurnId":"turn"'*) ;; *) exit 1 ;; esac
                echo '{"id":9,"method":"item/tool/call","params":{}}'
                echo '{"id":8,"result":{"sourceTurnId":"turn","text":"Another request"}}'
                echo '{"id":9,"result":{"sourceTurnId":"old","text":"Another turn"}}'
                echo '{"id":9,"result":{"sourceTurnId":"turn","text":" Show the diff "}}'
            "#,
        ]))?;
        let draft = std::sync::Arc::new(std::sync::OnceLock::new());
        let slot = std::sync::Arc::downgrade(&draft);
        offer(&slot, |events| codex(&mut pipe, events, "root", "turn", 9));
        assert_eq!(draft.get().map(String::as_str), Some("Show the diff"));

        // Typing drops the slot. A request then would only spend tokens.
        let mut pipe = Pipe::spawn(&mut process::command(Path::new("/bin/cat")))?;
        drop(draft);
        offer(&slot, |events| codex(&mut pipe, events, "root", "turn", 9));
        pipe.close();
        let nothing_sent = pipe.next(None, || false).unwrap_err();
        assert!(nothing_sent.is::<process::Closed>());
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn claude_asks_a_tool_free_copy_only_without_a_suggestion_of_its_own() -> Result<()> {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir()?;
        let asked = dir.path().join("asked");
        let mut turn = super::super::tests::sample_turn(Provider::Claude);
        turn.exe = dir.path().join("claude");
        turn.folders = vec![dir.path().into()];
        turn.profile.model = "haiku".into();
        std::fs::write(
            &turn.exe,
            r#"#!/bin/sh
echo "$*" > asked
read -r _
echo '{"type":"system","subtype":"init"}'
echo '{"type":"result","subtype":"success","is_error":true,"result":"Credit balance is too low"}'
echo '{"type":"result","subtype":"success","is_error":false,"result":"Run the tests"}'
"#,
        )?;
        std::fs::set_permissions(&turn.exe, std::fs::Permissions::from_mode(0o700))?;
        let session = "0b7c5a52-3f0f-4c56-9a53-6f1f5e2f7a10";
        for (own, expected) in [
            (
                r#"{"type":"prompt_suggestion","suggestion":"Show the diff"}"#,
                "Show the diff",
            ),
            ("", "Run the tests"),
        ] {
            let mut pipe = Pipe::spawn(process::command(Path::new("/usr/bin/printf")).args([
                "%s\n",
                r#"{"type":"system","subtype":"status"}"#,
                own,
            ]))?;
            let draft = std::sync::Arc::new(std::sync::OnceLock::new());
            let slot = std::sync::Arc::downgrade(&draft);
            offer(&slot, |events| {
                claude(&mut pipe, events, &turn, Some(session));
            });
            assert_eq!(draft.get().map(String::as_str), Some(expected));
            assert_eq!(asked.exists(), own.is_empty());
        }
        let args = std::fs::read_to_string(asked)?;
        for arg in [
            "--tools  --",
            "--restricted",
            "--strict-mcp-config",
            "--no-session-persistence",
            &format!("--resume {session} --fork-session"),
            "--model haiku",
        ] {
            assert!(args.contains(arg), "{arg}");
        }
        Ok(())
    }
}
