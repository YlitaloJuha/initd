//! CLI prompts travel over stdin only. The existing transport drains bounded
//! pipes and owns the whole process group (a Job Object on Windows).
use super::{Request, SYSTEM, check_cancel, codex};
use crate::process;
use anyhow::{Context, Result, anyhow, ensure};
use serde_json::Value;
use std::{
    env,
    process::Command,
    sync::{atomic::AtomicBool, mpsc},
    time::Duration,
};

const TIMEOUT: Duration = Duration::from_secs(90);

// Match provider::cli: keep the CLI sign-in, never inherit metered API
// credentials from a development shell, including during idle runs.
fn inherited_keys(provider: &str) -> Result<impl Iterator<Item = &'static str>> {
    let auth = match provider {
        "claude" => &[
            "CLAUDE_CONFIG_DIR",
            "CLAUDE_CODE_OAUTH_TOKEN",
            "ANTHROPIC_BASE_URL",
        ][..],
        "codex" => &["CODEX_HOME"][..],
        _ => anyhow::bail!("Unknown Sleep provider."),
    };
    Ok([
        "HOME",
        "USER",
        "PATH",
        "LANG",
        "USERPROFILE",
        "APPDATA",
        "LOCALAPPDATA",
        "SYSTEMROOT",
        "PROGRAMDATA",
        "PATHEXT",
        "COMSPEC",
        "XDG_CONFIG_HOME",
        "XDG_RUNTIME_DIR",
        "DBUS_SESSION_BUS_ADDRESS",
    ]
    .into_iter()
    .chain(auth.iter().copied()))
}

pub(super) fn call(request: &Request, prompt: &str, cancel: &AtomicBool) -> Result<String> {
    check_cancel(cancel)?;
    ensure!(
        request.executable.is_absolute() && request.executable.is_file(),
        "Sleep needs an installed CLI. Check Providers."
    );
    #[cfg(windows)]
    ensure!(
        request
            .executable
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("exe")),
        "Sleep needs the native CLI executable."
    );
    let mut builder = tempfile::Builder::new();
    #[cfg(unix)]
    {
        use std::{fs::Permissions, os::unix::fs::PermissionsExt};
        builder.permissions(Permissions::from_mode(0o700));
    }
    let dir = builder
        .prefix("initd-sleep-")
        .tempdir()
        .map_err(|_| anyhow!("Could not create a temporary Sleep directory."))?;
    let mut cmd = process::command(&request.executable);
    cmd.env_clear()
        .current_dir(dir.path())
        .env("TMPDIR", dir.path())
        .env("TEMP", dir.path())
        .env("TMP", dir.path())
        .env("NO_COLOR", "1")
        .env("GIT_TERMINAL_PROMPT", "0");
    for key in inherited_keys(&request.provider)? {
        if let Some(value) = env::var_os(key) {
            cmd.env(key, value);
        }
    }
    if request.provider == "codex" {
        codex::call(&mut cmd, &request.model, prompt, cancel, TIMEOUT)
    } else {
        claude(&mut cmd, &request.model, prompt, cancel, TIMEOUT)
    }
}

fn claude(
    cmd: &mut Command,
    model: &str,
    prompt: &str,
    cancel: &AtomicBool,
    timeout: Duration,
) -> Result<String> {
    cmd.args([
        "--print",
        "--safe-mode",
        "--restricted",
        "--tools",
        "",
        "--disallowedTools",
        "*",
        "--strict-mcp-config",
        "--disable-slash-commands",
        "--no-chrome",
        "--no-session-persistence",
        "--permission-mode",
        "dontAsk",
        "--max-turns",
        "1",
        "--model",
        model,
        "--system-prompt",
        SYSTEM,
        "--system-prompt-snapshot",
        "off",
        "--settings",
        r#"{"switchModelsOnFlag":false,"disableAllHooks":true}"#,
        "--output-format",
        "json",
    ])
    .env("CLAUDE_CODE_SKIP_PROMPT_HISTORY", "1")
    .env("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC", "1")
    .env("CLAUDE_CODE_MAX_RETRIES", "0")
    .env("CLAUDE_CODE_NONSTREAMING_TIMEOUT_RETRIES", "0")
    .env("CLAUDE_CODE_DISABLE_MODEL_ACCESS_FALLBACK", "1");
    let (tx, rx) = mpsc::channel();
    tx.send(prompt.to_owned()).expect("receiver held locally");
    let out = process::setup_output(cmd, timeout.as_secs(), cancel, Some(&rx), |_| {});
    check_cancel(cancel)?;
    let out = out.map_err(|e| {
        if e.to_string().starts_with("Timed out") {
            anyhow!("Claude analysis timed out.")
        } else {
            anyhow!("Could not start Claude analysis. Check Providers.")
        }
    })?;
    // Neither stream is safe to display. Even an authentication error may
    // contain private URLs, environment details or the supplied examples.
    const FAILURE: &str =
        "Claude analysis failed. Check sign-in, model access, CLI version and network connection.";
    ensure!(
        out.status.success() && out.stdout.len() < 64 * 1024,
        FAILURE
    );
    let value: Value = serde_json::from_slice(&out.stdout).map_err(|_| anyhow!(FAILURE))?;
    ensure!(
        value["type"] == "result"
            && value["is_error"] == false
            && value["subtype"] == "success"
            && value["num_turns"] == 1
            && value["stop_reason"] == "end_turn",
        FAILURE
    );
    Ok(value["result"].as_str().context(FAILURE)?.to_owned())
}

#[test]
#[cfg(unix)]
fn stalled_cli_is_reaped_on_timeout_and_cancellation() {
    use std::{sync::atomic::Ordering, thread, time::Instant};
    for stop in [true, false] {
        let mut cmd = process::command(std::path::Path::new("/bin/sh"));
        cmd.args(["-c", "/bin/sleep 30"]);
        let cancel = AtomicBool::new(false);
        let start = Instant::now();
        thread::scope(|s| {
            if stop {
                s.spawn(|| {
                    thread::sleep(Duration::from_millis(100));
                    cancel.store(true, Ordering::Release);
                });
            }
            let timeout = if stop {
                TIMEOUT
            } else {
                Duration::from_secs(1)
            };
            let error =
                claude(&mut cmd, "fixture", &"x".repeat(90000), &cancel, timeout).unwrap_err();
            assert!(
                error
                    .to_string()
                    .contains(if stop { "cancelled" } else { "timed out" })
            );
        });
        assert!(start.elapsed() < Duration::from_secs(5));
    }
}

#[test]
#[cfg(unix)]
fn only_one_complete_successful_reply_is_accepted() {
    use serde_json::json;
    let ask = |key: &str, value: Value, exit: &str| {
        let mut reply = json!({
            "type":"result", "is_error":false, "subtype":"success", "num_turns":1,
            "stop_reason":"end_turn", "result":"analysis"
        });
        reply[key] = value;
        let mut cmd = process::command(std::path::Path::new("/bin/sh"));
        cmd.args([
            "-c",
            r#"cat > /dev/null; printf '%s\n' "$REPLY"; exit "$EXIT""#,
        ])
        .env("REPLY", reply.to_string())
        .env("EXIT", exit);
        claude(&mut cmd, "fixture", "", &AtomicBool::new(false), TIMEOUT)
    };
    assert_eq!(ask("type", json!("result"), "0").unwrap(), "analysis");
    for (key, value, exit) in [
        ("type", json!("assistant"), "0"),
        ("is_error", json!(true), "0"),
        ("subtype", json!("error_during_execution"), "0"),
        ("num_turns", json!(2), "0"),
        ("stop_reason", json!("max_tokens"), "0"),
        ("type", json!("result"), "1"),
    ] {
        let error = ask(key, value, exit).unwrap_err().to_string();
        assert!(error.starts_with("Claude analysis failed"), "{key}");
    }
}

#[test]
fn api_keys_in_the_shell_never_reach_chat_or_sleep() -> Result<()> {
    for provider in ["claude", "codex"] {
        let chat = crate::provider::cli(std::path::Path::new(provider));
        let excluded = |key: &str| {
            chat.get_envs()
                .any(|(name, value)| name == key && value.is_none())
        };
        for key in [
            "ANTHROPIC_API_KEY",
            "ANTHROPIC_AUTH_TOKEN",
            "OPENAI_API_KEY",
            "CODEX_API_KEY",
        ] {
            assert!(excluded(key), "{provider} must exclude {key}");
        }
        for key in inherited_keys(provider)? {
            assert!(!excluded(key), "{provider} Sleep must exclude {key}");
        }
    }
    Ok(())
}
