//! Optional, one-shot usage import. Keep counters in memory only. Never read
//! sign-in files, send transcript data or store message text in the report.
use super::{Charge, Provider, Record, Tokens};
use anyhow::{Context, Result, ensure};
use serde_json::Value;
use std::{
    collections::{HashMap, HashSet},
    fs::File,
    io::{BufRead, BufReader, Read},
    path::{Path, PathBuf},
};

const MAX_LINE: u64 = 4 * 1024 * 1024;
const MAX_BYTES: u64 = 512 * 1024 * 1024;
pub const RETENTION: i64 = 90 * 86_400;
#[derive(Default)]
pub struct Imported {
    pub rows: Vec<Record>,
    pub skipped: usize,
    pub scanned: usize,
    pub limited: bool,
}

pub fn directory(p: Provider) -> Option<PathBuf> {
    let home = directories::BaseDirs::new()?.home_dir().to_owned();
    let (key, default, subdir) = match p {
        Provider::Claude => ("CLAUDE_CONFIG_DIR", ".claude", "projects"),
        Provider::Codex => ("CODEX_HOME", ".codex", "sessions"),
    };
    let base = std::env::var_os(key)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join(default));
    let base = if let Ok(rel) = base.strip_prefix("~") {
        home.join(rel)
    } else {
        base
    };
    base.is_absolute().then(|| base.join(subdir))
}

pub fn scan(p: Provider, root: &Path, ours: &HashSet<String>, now: i64) -> Result<Imported> {
    ensure!(root.is_dir(), "No local transcript directory");
    let mut result = Imported::default();
    let mut files = vec![];
    for e in walkdir::WalkDir::new(root)
        .max_depth(12)
        .follow_root_links(false)
    {
        let Ok(e) = e else {
            result.skipped += 1;
            continue;
        };
        if !e.file_type().is_file() || e.path().extension().is_none_or(|s| s != "jsonl") {
            continue;
        }
        if e.path()
            .strip_prefix(root)?
            .components()
            .any(|c| c.as_os_str().to_str().is_some_and(|s| ours.contains(s)))
        {
            continue;
        }
        let stem = e
            .path()
            .file_stem()
            .and_then(|n| n.to_str())
            .unwrap_or_default();
        if ours.contains(stem) || (p == Provider::Codex && !stem.starts_with("rollout-")) {
            continue;
        }
        let Ok(md) = e.metadata() else {
            result.skipped += 1;
            continue;
        };
        let stamp = md
            .modified()
            .ok()
            .and_then(|v| v.duration_since(std::time::UNIX_EPOCH).ok())
            .map_or(now, |s| s.as_secs() as i64);
        if stamp < now - RETENTION {
            continue;
        }
        files.push((stamp, md.len(), e.into_path()));
        if files.len() >= 20_000 {
            result.limited = true;
            break;
        }
    }
    files.sort_unstable_by_key(|row| std::cmp::Reverse(row.0));
    let mut remaining = MAX_BYTES;
    let mut seen = HashMap::new();
    for (_, size, path) in files {
        if size > remaining || result.rows.len() >= 250_000 {
            result.limited = true;
            break;
        }
        remaining -= size;
        if read_file(p, &path, ours, now, &mut result, &mut seen).is_err() {
            result.skipped += 1;
        }
    }
    Ok(result)
}
fn read_file(
    p: Provider,
    path: &Path,
    ours: &HashSet<String>,
    now: i64,
    result: &mut Imported,
    seen: &mut HashMap<String, usize>,
) -> Result<()> {
    let mut reader = BufReader::new(File::open(path)?.take(MAX_BYTES));
    let mut bytes = vec![];
    let mut model = String::new();
    let mut fast = false;
    let mut previous = Tokens::default();
    let mut session = String::new();
    result.scanned += 1;
    loop {
        bytes.clear();
        let n = reader
            .by_ref()
            .take(MAX_LINE)
            .read_until(b'\n', &mut bytes)?;
        if n == 0 {
            break;
        }
        if n as u64 == MAX_LINE {
            if bytes.last() != Some(&b'\n') {
                reader.skip_until(b'\n')?;
            }
            result.skipped += 1;
            continue;
        }
        let Ok(v) = serde_json::from_slice::<Value>(&bytes) else {
            result.skipped += 1;
            continue;
        };
        let kind = v["type"].as_str().unwrap_or_default();
        let payload = &v["payload"];
        let at = v["timestamp"]
            .as_str()
            .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
            .map(|d| d.timestamp());
        let (tokens, id) = match p {
            Provider::Claude => {
                if kind != "assistant" {
                    continue;
                }
                if v["sessionId"].as_str().is_some_and(|s| ours.contains(s)) {
                    continue;
                }
                let msg = &v["message"];
                let Some(t) = Tokens::from_usage(p, &msg["usage"]) else {
                    continue;
                };
                let Some(id) = msg["id"].as_str().or_else(|| v["requestId"].as_str()) else {
                    continue;
                };
                model = msg["model"].as_str().unwrap_or_default().into();
                if model == "<synthetic>" {
                    continue;
                }
                fast = msg["usage"]["speed"] == "fast";
                (t, id.to_owned())
            }
            Provider::Codex => {
                if kind == "session_meta" {
                    session = payload["id"].as_str().context("Missing session ID")?.into();
                    if ours.contains(&session) {
                        return Ok(());
                    }
                    continue;
                }
                if kind == "turn_context" {
                    model = payload["model"].as_str().unwrap_or_default().into();
                    fast = matches!(payload["service_tier"].as_str(), Some("fast" | "priority"));
                    continue;
                }
                if session.is_empty() || kind != "event_msg" || payload["type"] != "token_count" {
                    continue;
                }
                let info = &payload["info"];
                let Some(t) = Tokens::from_usage(p, &info["total_token_usage"]) else {
                    continue;
                };
                let delta = t
                    .delta(previous)
                    .or_else(|| Tokens::from_usage(p, &info["last_token_usage"]));
                previous = t;
                let Some(delta) = delta else { continue };
                if delta.total() == 0 {
                    continue;
                }
                (
                    delta,
                    format!("{}-{}-{}", session, t.total(), at.unwrap_or_default()),
                )
            }
        };
        let Some(at) = at.filter(|t| *t <= now && *t >= now - RETENTION) else {
            continue;
        };
        let row = Record {
            at,
            provider: p,
            fast,
            duet: false,
            ms: 0,
            failed: false,
            charges: vec![Charge {
                model: model.clone(),
                tokens: Some(tokens),
                usd: None,
            }],
        };
        if let Some(&i) = seen.get(&id) {
            // A split assistant message can contain the final counters only
            // on its last block. Never add duplicate token snapshots.
            if p == Provider::Claude
                && tokens.total() >= result.rows[i].charges[0].tokens.unwrap().total()
            {
                result.rows[i] = row;
            }
        } else {
            seen.insert(id, result.rows.len());
            result.rows.push(row);
        }
        if result.rows.len() >= 250_000 {
            result.limited = true;
            break;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn imports_deduplicate_and_ignore_initd_history_and_message_content() -> Result<()> {
        let d = tempfile::tempdir()?;
        let ts = "2026-12-16T12:00:00Z";
        let now = chrono::DateTime::parse_from_rfc3339(ts)?.timestamp();
        let ignored = HashSet::from(["local".to_owned()]);
        let row = |id: &str, session: &str, n: u64| {
            json!({"type":"assistant","sessionId":session,"timestamp":ts,"message":{"id":id,"model":"example","content":"private sample","usage":{"input_tokens":n,"output_tokens":5}}}).to_string()
        };
        std::fs::write(
            d.path().join("claude.jsonl"),
            [
                row("a", "local", 50),
                row("b", "other", 40),
                row("b", "other", 42),
            ]
            .join("\n"),
        )?;
        let history = scan(Provider::Claude, d.path(), &ignored, now)?;
        assert_eq!(history.rows.len(), 1);
        assert_eq!(history.rows[0].charges[0].tokens.unwrap().total(), 47);
        assert!(!serde_json::to_string(&history.rows)?.contains("private sample"));
        let header = |id: &str| json!({"type":"session_meta","payload":{"id":id}}).to_string();
        let token = |n| {
            json!({"type":"event_msg","timestamp":ts,"payload":{"type":"token_count","info":{"total_token_usage":{"input_tokens":n,"output_tokens":5,"cached_input_tokens":3}}}}).to_string()
        };
        std::fs::write(
            d.path().join("rollout-first.jsonl"),
            [header("other"), token(8), token(8), token(16)].join("\n"),
        )?;
        std::fs::write(
            d.path().join("rollout-second.jsonl"),
            [header("local"), token(123)].join("\n"),
        )?;
        let history = scan(Provider::Codex, d.path(), &ignored, now)?;
        assert_eq!(history.rows.len(), 2);
        assert_eq!(
            history
                .rows
                .iter()
                .map(|r| r.charges[0].tokens.unwrap().total())
                .sum::<u64>(),
            21
        );
        assert!(
            scan(Provider::Codex, d.path(), &ignored, now + RETENTION + 10)?
                .rows
                .is_empty()
        );
        Ok(())
    }
}
