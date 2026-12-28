//! Parse recorded provider output without running a command or reading a reported path.
use crate::model::Provider;

pub(super) fn read_line(line: &str) -> &str {
    let line = line.trim_start();
    line.split_once(['\t', '→'])
        .filter(|(number, _)| number.parse::<usize>().is_ok())
        .map_or(line, |(_, s)| s.trim_start())
}

// Only typed assistant text is a reply. Keep diagnostics and command
// results under their original CLI output label.
pub(super) fn cli_reply(provider: Provider, output: &str) -> Option<String> {
    if output.len() > 512 * 1024 {
        return None;
    }
    let mut messages = vec![];
    let mut failed = false;
    for line in output.lines() {
        let line = read_line(line);
        if !line.starts_with('{') {
            continue;
        }
        let Ok(event) = serde_json::from_str::<serde_json::Value>(line) else {
            continue;
        };
        match provider {
            Provider::Codex if matches!(event["type"].as_str(), Some("turn.failed" | "error")) => {
                failed = true;
            }
            Provider::Codex if event["type"] == "turn.completed" => failed = false,
            Provider::Codex if event["type"] == "turn.started" && failed => {
                messages.clear();
                failed = false;
            }
            Provider::Claude if event["type"] == "result" && event["is_error"] == false => {
                return event["result"]
                    .as_str()
                    .filter(|s| !s.trim().is_empty())
                    .map(str::to_owned);
            }
            Provider::Codex
                if event["type"] == "item.completed"
                    && event["item"]["type"] == "agent_message" =>
            {
                if let Some(text) = event["item"]["text"]
                    .as_str()
                    .filter(|s| !s.trim().is_empty())
                {
                    messages.push(text.to_owned());
                }
            }
            _ => {}
        }
    }
    (!failed && !messages.is_empty()).then(|| messages.join("\n\n"))
}

pub(super) fn report(text: &str) -> Option<String> {
    let value: serde_json::Value = serde_json::from_str(text).ok()?;
    let mut body = if let Some(verdict) = value["verdict"].as_str() {
        format!("**Verdict · {verdict}**\n\n{}", value["feedback"].as_str()?)
    } else {
        format!(
            "{}\n\n{}",
            value["outcome"].as_str()?,
            value["evidence"].as_str()?
        )
    };
    if let Some(items) = value["findings"].as_array() {
        for finding in items {
            body.push_str(&format!(
                "\n\n**{}**\n\n{}\n\n{}",
                finding["location"].as_str()?,
                finding["evidence"].as_str()?,
                finding["action"].as_str()?
            ));
        }
    }
    for (key, title) in [
        ("checks", "Checks"),
        ("uncertainties", "Uncertainties"),
        ("files", "Files"),
    ] {
        if let Some(items) = value[key].as_array().filter(|a| !a.is_empty()) {
            body.push_str(&format!("\n\n**{title}**\n"));
            for item in items {
                body.push_str(&format!("\n- {}", item.as_str()?));
            }
        }
    }
    Some(body)
}

#[test]
fn a_failed_codex_turn_does_not_promote_its_progress_to_a_reply() {
    let message =
        r#"{"type":"item.completed","item":{"type":"agent_message","text":"Checking now."}}"#;
    for ending in [
        r#"{"type":"turn.failed","error":{"message":"No result"}}"#,
        r#"{"type":"error","message":"Interrupted"}"#,
    ] {
        assert!(cli_reply(Provider::Codex, &format!("{message}\n{ending}")).is_none());
        let retry = format!(
            "{message}\n{ending}\n{}\n{}\n{}",
            r#"{"type":"turn.started"}"#,
            message.replace("Checking now.", "Done."),
            r#"{"type":"turn.completed"}"#
        );
        assert_eq!(cli_reply(Provider::Codex, &retry).as_deref(), Some("Done."));
    }
}

#[test]
fn cli_transcripts_exclude_tools_and_failed_results() {
    let line = r#"{"type":"item.completed","item":{"type":"agent_message","text":"yes"}}"#;
    assert_eq!(
        cli_reply(Provider::Codex, &format!("1\t{line}")).as_deref(),
        Some("yes")
    );
    let events = r#"{"type":"item.completed","item":{"type":"command_execution","text":"not a reply"}}
{"type":"item.completed","item":{"type":"agent_message","text":"Reviewed"}}
{"type":"item.completed","item":{"type":"agent_message","text":"Looks good"}}"#;
    assert_eq!(
        cli_reply(Provider::Codex, events).as_deref(),
        Some("Reviewed\n\nLooks good")
    );
    assert_eq!(
        cli_reply(
            Provider::Claude,
            r#"{"type":"result","is_error":false,"result":"Confirmed"}"#
        )
        .as_deref(),
        Some("Confirmed")
    );
    assert!(
        cli_reply(
            Provider::Claude,
            r#"{"type":"result","is_error":true,"result":"error"}"#
        )
        .is_none()
    );
    assert!(cli_reply(Provider::Codex, "exit code 0").is_none());
}
