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
            "two\nlines",
            &"x".repeat(181),
        ] {
            assert_eq!(clean(raw), None);
        }
        assert_eq!(clean("  Show the diff  ").as_deref(), Some("Show the diff"));
    }
}
