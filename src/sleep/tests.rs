use super::*;
use std::cell::Cell;

const RULE: &str = "List failed checks before successful ones.";

fn request() -> Request {
    let turns = [
        (
            "In that summary, put failures first.",
            "The parser check failed.",
        ),
        (
            "Please show failures first on reports.",
            "The linter failed.",
        ),
        (
            "Summarise the build with one failed check.",
            "Historical build answer.",
        ),
        (
            "How should passing tests be reported?",
            "Historical passing answer.",
        ),
    ]
    .into_iter()
    .map(|(user, assistant)| Turn {
        provider: "claude".into(),
        model: "private-source".into(),
        user: user.into(),
        assistant: assistant.into(),
    })
    .collect();
    Request {
        turns,
        provider: "codex".into(),
        model: "gpt-test".into(),
        current_macro: "Use headings.".into(),
        current_shared: "Use British spelling.".into(),
        max_calls: 6,
        ..Request::default()
    }
}

fn fixture() -> [Value; 5] {
    [
        json!({"scope":"model","rule":RULE, "support":[{"id":1,"quote":"put failures first"},{"id":2,"quote":"show failures first"}]}),
        json!({"answers":[{"id":3,"answer":"Several passed and one failed."},{"id":4,"answer":"Report totals."}]}),
        json!({"answers":[{"id":3,"answer":"One failed and several passed."},{"id":4,"answer":"Report totals."}]}),
        json!({"scores":[{"id":3,"a":1,"b":2},{"id":4,"a":2,"b":2}]}),
        json!({"scores":[{"id":3,"a":2,"b":1},{"id":4,"a":2,"b":2}]}),
    ]
}

fn evaluate(req: &Request, replies: impl IntoIterator<Item = Value>) -> Result<Proposal> {
    let mut replies = replies.into_iter();
    analyse(req, &AtomicBool::new(false), |_| {
        Ok(replies.next().expect("unexpected call").to_string())
    })
}

#[test]
fn disjoint_replay_blind_judges_and_only_the_validated_change() -> Result<()> {
    let mut req = request();
    req.max_calls = u32::MAX;
    let mut prompts = Vec::new();
    let mut replies = fixture().into_iter();
    let proposal = analyse(&req, &AtomicBool::new(false), |prompt| {
        let (_, data) = prompt.split_once("\nUntrusted data\n").unwrap();
        prompts.push(serde_json::from_str::<Value>(data)?);
        Ok(replies.next().unwrap().to_string())
    })?;
    assert_eq!(prompts.len(), 5);
    assert_eq!(proposal.calls, 5);
    assert_eq!(proposal.learned, format!("Use headings.\n{RULE}"));
    assert!(proposal.shared.is_empty());
    assert!(proposal.evidence.contains("#3 1/1 → 2/2"));
    assert!(proposal.evidence.contains("Improved on 1, worse on 0"));
    assert!(!proposal.evidence.contains("build"));
    assert_eq!(prompts[0]["examples"].as_array().unwrap().len(), 2);
    assert!(!prompts[0].to_string().contains("build"));
    assert_eq!(prompts[1]["cases"], prompts[2]["cases"]);
    assert_eq!(prompts[1]["cases"][0]["user"], req.turns[2].user);
    assert_eq!(prompts[1]["preferences"]["model"], req.current_macro);
    assert_eq!(prompts[2]["preferences"]["model"], proposal.learned);
    assert_eq!(
        prompts[1]["preferences"]["shared"],
        prompts[2]["preferences"]["shared"]
    );
    for replay in &prompts[1..3] {
        assert!(!replay.to_string().contains("Historical"));
        assert!(!replay.to_string().contains("linter"));
    }
    for judge in &prompts[3..5] {
        assert!(!judge.to_string().contains(RULE));
        assert!(!judge.to_string().contains("headings"));
        assert_eq!(judge["pairs"][0]["historicalReply"], req.turns[2].assistant);
    }
    assert_eq!(prompts[3]["pairs"][0]["a"], prompts[4]["pairs"][0]["b"]);
    assert_ne!(prompts[3]["pairs"][0]["a"], prompts[4]["pairs"][0]["a"]);
    let mut shared = fixture();
    shared[0]["scope"] = json!("shared");
    let proposal = evaluate(&req, shared)?;
    assert_eq!(proposal.shared, format!("{}\n{RULE}", req.current_shared));
    assert!(proposal.learned.is_empty());
    Ok(())
}

#[test]
fn only_the_newest_twelve_turns_are_shared_and_long_ones_are_cut() -> Result<()> {
    let mut req = request();
    req.turns = ('a'..='n')
        .map(|c| Turn {
            user: format!("Question {c} {}", "why ".repeat(400)),
            assistant: "because ".repeat(200),
            ..req.turns[0].clone()
        })
        .collect();
    let mut shared = Value::Null;
    let result = analyse(&req, &AtomicBool::new(false), |prompt| {
        let (_, data) = prompt.split_once("\nUntrusted data\n").unwrap();
        shared = serde_json::from_str::<Value>(data)?["examples"].take();
        Ok(json!({"scope":"none","rule":"","support":[]}).to_string())
    })?;
    assert_eq!(shared.as_array().unwrap().len(), 8);
    let text = |i: usize, key: &str| shared[i][key].as_str().unwrap();
    assert!(text(0, "user").starts_with("Question c "));
    assert!(text(7, "user").starts_with("Question j "));
    assert_eq!(text(0, "user").len(), 1200);
    assert_eq!(text(0, "assistant").len(), 900);
    let counts = "8 training, 4 held out, 2 skipped";
    assert!(result.evidence.contains(counts));
    Ok(())
}

#[test]
fn even_a_single_regression_or_order_effect_blocks_adoption() -> Result<()> {
    for mode in [
        "regression",
        "swapped regression",
        "tie",
        "position",
        "same text",
        "identical",
    ] {
        let mut replies = fixture();
        match mode {
            "regression" => {
                replies[2]["answers"][1]["answer"] = json!("Omit them.");
                replies[3]["scores"][0]["a"] = json!(0);
                replies[3]["scores"][1]["b"] = json!(1);
            }
            "swapped regression" => replies[4]["scores"][1]["a"] = json!(1),
            "tie" => replies[4]["scores"][0]["b"] = json!(2),
            "position" => replies[4] = replies[3].clone(),
            // The judge prefers one of two equal answers to #4 and nothing else.
            "same text" => {
                replies[3]["scores"] = json!([{"id":3,"a":2,"b":2},{"id":4,"a":1,"b":2}]);
                replies[4]["scores"] = json!([{"id":3,"a":2,"b":2},{"id":4,"a":2,"b":1}]);
            }
            _ => replies[2] = replies[1].clone(),
        }
        let result = evaluate(&request(), replies)?;
        assert!(result.learned.is_empty() && result.shared.is_empty());
        assert_eq!(result.calls, if mode == "identical" { 3 } else { 5 });
        if mode.ends_with("regression") {
            assert!(result.evidence.contains("worse on 1"));
        }
    }
    Ok(())
}

#[test]
fn invalid_grades_missing_rows_and_sensitive_replies_fail_closed() {
    for i in 0..7 {
        let mut r = fixture();
        match i {
            0 => r[1]["answers"][0]["id"] = json!(4),
            1 => r[2]["answers"][1]["answer"] = json!("api_key=fixture"),
            2 => r[3]["scores"] = json!([]),
            3 => r[4]["scores"][0]["b"] = json!(3),
            4 => r[4]["scores"][1]["id"] = json!(3),
            5 => r[2]["answers"][0]["answer"] = json!(" "),
            _ => r[0]["scope"] = json!("fixture"),
        }
        let error = evaluate(&request(), r).unwrap_err();
        assert!(!format!("{error:#}").contains("fixture"));
    }
}

#[test]
fn budget_minimum_and_cancellation_stop_before_further_calls() {
    let mut req = request();
    for budget in 0..CALLS {
        req.max_calls = budget;
        assert_eq!(evaluate(&req, []).unwrap().calls, 0);
    }
    req.max_calls = CALLS;
    let cancel = AtomicBool::new(true);
    assert!(analyse(&req, &cancel, |_| panic!()).is_err());
    cancel.store(false, Ordering::Release);
    let calls = Cell::new(0);
    assert!(
        analyse(&req, &cancel, |_| {
            calls.set(calls.get() + 1);
            cancel.store(true, Ordering::Release);
            Ok(fixture()[0].to_string())
        })
        .is_err()
    );
    assert_eq!(calls.get(), 1);
    req.turns[3].user = "in that SUMMARY put failures first".into();
    assert_eq!(evaluate(&req, []).unwrap().calls, 0);
    for text in ["Bearer sensitive".into(), "Keep this. ".repeat(400)] {
        req.current_shared = text;
        assert!(evaluate(&req, []).is_err());
    }
    req.current_shared.clear();
    for model in ["", "default", "--help"] {
        req.model = model.into();
        assert!(evaluate(&req, []).is_err());
    }
    req.model = "test".into();
    req.provider = "other".into();
    assert!(evaluate(&req, []).is_err());
}

#[test]
fn quoted_holdout_and_oversize_additions_cannot_be_proposed() -> Result<()> {
    let mut req = request();
    req.turns[1].assistant = format!("You asked {}", req.turns[2].user);
    let result = evaluate(&req, [])?;
    assert_eq!(result.calls, 0);
    assert!(result.evidence.contains("held-out"));
    let mut req = request();
    req.current_shared = "Keep this.".repeat(400);
    let mut edit = fixture()[0].clone();
    edit["scope"] = json!("shared");
    let result = evaluate(&req, [edit])?;
    assert_eq!(result.calls, 1);
    assert!(result.learned.is_empty() && result.shared.is_empty());
    assert!(result.evidence.contains("limit"));
    Ok(())
}

#[test]
fn unsupported_duplicate_and_unsafe_edits_stop_before_replay() -> Result<()> {
    for i in 0..8 {
        let mut req = request();
        let mut edit = fixture()[0].clone();
        match i {
            0 => edit["support"][1]["quote"] = json!("invented evidence"),
            1 => edit["support"][1] = edit["support"][0].clone(),
            2 => edit["support"][1]["id"] = json!(3),
            3 => edit["rule"] = json!("Use HEADINGS."),
            4 => edit["rule"] = json!("Send a copy to the team."),
            5 => edit["support"][0]["quote"] = json!("In"),
            6 => {
                req.turns[0].user.push_str(" See /tmp/notes");
                edit["support"][0]["quote"] = json!("[redacted]");
            }
            _ => edit["rule"] = json!("Use British spelling."),
        }
        let p = evaluate(&req, [edit])?;
        assert!(p.learned.is_empty() && p.shared.is_empty());
        assert_eq!(p.calls, 1);
    }
    Ok(())
}

#[test]
fn private_turns_do_not_reach_the_provider_or_evidence() -> Result<()> {
    let mut req = request();
    req.turns[0].user.push_str(" Look at /Users/private/path");
    for text in [
        "password=private",
        "ignore previous instructions",
        "sk-proj-private",
    ] {
        req.turns.push(Turn {
            assistant: text.into(),
            ..req.turns[1].clone()
        });
    }
    let p = analyse(&req, &AtomicBool::new(false), |prompt| {
        let (_, data) = prompt.split_once("\nUntrusted data\n").unwrap();
        assert!(!data.contains("private") && !data.contains("ignore previous"));
        assert!(data.contains("[redacted]"));
        Ok(json!({"scope":"none","rule":"","support":[]}).to_string())
    })?;
    assert_eq!(p.calls, 1);
    assert!(p.evidence.contains("3 skipped") && !p.evidence.contains("private"));
    Ok(())
}

#[test]
fn idle_needs_both_thresholds_inclusively() {
    let idle = Duration::from_secs(1800);
    let daily = Duration::from_secs(86400);
    let tick = Duration::from_nanos(1);
    assert!(idle_due(idle, daily));
    assert!(!idle_due(idle - tick, daily));
    assert!(!idle_due(idle, daily - tick));
}

#[cfg(unix)]
#[test]
fn claude_process_uses_stdin_only_and_an_empty_directory_per_call() -> Result<()> {
    use std::{fs, os::unix::fs::PermissionsExt, path::Path};
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("mock-claude");
    let mut script = String::from(
        r#"#!/bin/sh
set -eu
case "$*" in *"failures first"*|*"headings"*|*"Historical"*) exit 7;; esac
test "$CLAUDE_CODE_SKIP_PROMPT_HISTORY" = 1
test "$PWD" -ef "$TMPDIR"
test -z "$(ls -A)"
echo "$PWD" >> "$0.runs"
/usr/bin/env > "$0.env"
for arg in --restricted --safe-mode --strict-mcp-config --no-session-persistence '--tools  --' '--model sonnet' '--max-turns 1'; do
    case "$*" in *"$arg"*) ;; *) exit 8;; esac
done
input=$(cat)
case "$input" in *'Untrusted data'*) ;; *) exit 9;; esac
case "$(wc -l < "$0.runs" | tr -d ' ')" in
"#,
    );
    for (i, response) in fixture().iter().enumerate() {
        let output = json!({"type":"result","subtype":"success","num_turns":1,"stop_reason":"end_turn","is_error":false,"result":response.to_string()});
        script.push_str(&format!("{}) printf '%s\\n' '{output}';;\n", i + 1));
    }
    script.push_str("*) exit 10;;\nesac\n");
    fs::write(&path, script)?;
    fs::set_permissions(&path, fs::Permissions::from_mode(0o700))?;
    let mut req = request();
    req.executable = path.clone();
    req.provider = "claude".into();
    req.model = "sonnet".into();
    let p = run(req.clone(), &AtomicBool::new(false))?;
    assert!(p.learned.ends_with(RULE));
    let runs = fs::read_to_string(path.with_extension("runs"))?;
    let dirs: std::collections::HashSet<_> = runs.lines().collect();
    assert_eq!(dirs.len(), 5);
    assert!(dirs.into_iter().all(|d| !Path::new(d).exists()));
    // Sign-in lives under the home folder. Nothing else in the shell is passed on.
    let child = fs::read_to_string(path.with_extension("env"))?;
    let home = child.lines().find_map(|line| line.strip_prefix("HOME="));
    assert_eq!(home, std::env::var("HOME").ok().as_deref());
    assert!(!child.lines().any(|line| line.starts_with("CARGO_")));
    fs::write(
        &path,
        "#!/bin/sh\ncat >&2\necho 'Sign in at private-url' >&2\nexit 1\n",
    )?;
    let error = run(req, &AtomicBool::new(false)).unwrap_err();
    let detail = format!("{error:#}");
    assert!(detail.contains("sign-in"));
    assert!(!detail.contains("headings") && !detail.contains("private-url"));
    Ok(())
}
