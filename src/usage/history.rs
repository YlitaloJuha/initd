//! Optional, one-shot usage import. Keep counters in memory only. Never read
//! sign-in files, send transcript data or store message text in the report.
use super::{Charge, Provider, Record, Tokens};
use anyhow::{Context, Result, ensure};
use ruzstd::decoding::{BlockDecodingStrategy, FrameDecoder};
use serde_json::Value;
use std::{
    collections::{HashMap, HashSet},
    fs::File,
    io::{self, BufRead, BufReader, Read},
    path::{Path, PathBuf},
};

const MAX_LINE: u64 = 4 * 1024 * 1024;
const MAX_BYTES: u64 = 512 * 1024 * 1024;
const MAX_RECORDS: usize = 250_000;

fn identifier(value: &Value) -> Option<&str> {
    value.as_str().filter(|s| !s.is_empty() && s.len() <= 256)
}
pub const RETENTION: i64 = 90 * 86_400;
#[derive(Default)]
pub struct Imported {
    pub rows: Vec<Record>,
    /// The transcript session of each row, numbered in order of discovery.
    pub sessions: Vec<u32>,
    names: HashMap<String, u32>,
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

pub fn roots(p: Provider, root: &Path) -> Vec<PathBuf> {
    let mut roots = vec![root.to_owned()];
    if p == Provider::Codex && root.ends_with("sessions") {
        roots.push(root.with_file_name("archived_sessions"));
    }
    roots
}

pub fn scan(p: Provider, root: &Path, ours: &HashSet<String>, now: i64) -> Result<Imported> {
    let roots = roots(p, root);
    ensure!(
        roots.iter().any(|d| d.is_dir()),
        "No local transcript directory"
    );
    let mut result = Imported::default();
    let mut files = vec![];
    for (root, e) in roots.iter().filter(|d| d.is_dir()).flat_map(|root| {
        walkdir::WalkDir::new(root)
            .max_depth(12)
            .follow_root_links(false)
            .into_iter()
            .map(move |e| (root, e))
    }) {
        let Ok(e) = e else {
            result.skipped += 1;
            continue;
        };
        if !e.file_type().is_file() {
            continue;
        }
        let name = e.file_name().to_string_lossy();
        let plain = if p == Provider::Codex {
            name.strip_suffix(".zst").unwrap_or(&name)
        } else {
            &name
        };
        let Some(stem) = plain.strip_suffix(".jsonl") else {
            continue;
        };
        if ours.contains(stem) || (p == Provider::Codex && !stem.starts_with("rollout")) {
            continue;
        }
        if e.path()
            .strip_prefix(root)?
            .components()
            .any(|c| c.as_os_str().to_str().is_some_and(|s| ours.contains(s)))
        {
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
        if size > remaining || remaining == 0 || result.rows.len() >= MAX_RECORDS {
            result.limited = true;
            break;
        }
        let Ok(file) = File::open(&path) else {
            result.skipped += 1;
            continue;
        };
        let source: Box<dyn Read> = if path.extension().is_some_and(|s| s == "zst") {
            Box::new(Frames::new(file))
        } else {
            Box::new(file)
        };
        let mut reader = BufReader::new(source.take(remaining));
        if read_file(p, &mut reader, ours, now, &mut result, &mut seen).is_err() {
            result.skipped += 1;
        }
        // Bound both the original files and the expanded bytes across all
        // transcripts, including malformed and partially read archives.
        let left = reader.into_inner().limit();
        if left == 0 && path.extension().is_some_and(|s| s == "zst") {
            result.limited = true;
        }
        remaining = left.min(remaining - size);
    }
    Ok(result)
}

// Rollouts can contain multiple concatenated Zstandard frames. Stream them
// without expanding the transcript into memory or writing a temporary file.
struct Frames {
    source: BufReader<File>,
    decoder: FrameDecoder,
    active: bool,
}
impl Frames {
    fn new(file: File) -> Self {
        let mut decoder = FrameDecoder::new();
        decoder.set_max_window_size(32 * 1024 * 1024);
        Self {
            source: BufReader::new(file),
            decoder,
            active: false,
        }
    }
}
impl Read for Frames {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        loop {
            if !self.active {
                if self.source.fill_buf()?.is_empty() {
                    return Ok(0);
                }
                self.decoder
                    .init(&mut self.source)
                    .map_err(io::Error::other)?;
                self.active = true;
            }
            let n = self.decoder.read(buf)?;
            if n > 0 {
                return Ok(n);
            }
            if self.decoder.is_finished() {
                if self
                    .decoder
                    .get_checksum_from_data()
                    .is_some_and(|sum| Some(sum) != self.decoder.get_calculated_checksum())
                {
                    return Err(io::Error::other("Invalid compressed history checksum"));
                }
                self.active = false;
            } else {
                self.decoder
                    .decode_blocks(&mut self.source, BlockDecodingStrategy::UptoBlocks(1))
                    .map_err(io::Error::other)?;
            }
        }
    }
}

#[derive(Default)]
struct Rollout {
    session: String,
    previous: Option<Tokens>,
    snapshot_at: Option<i64>,
    last: Option<Tokens>,
    per_request: bool,
    copied_at: Option<i64>,
    responses: HashSet<String>,
}

impl Rollout {
    fn identify(&mut self, payload: &Value, at: Option<i64>) -> Result<()> {
        if self.session.is_empty() {
            self.session = identifier(&payload["id"])
                .or_else(|| identifier(&payload["session_id"]))
                .context("Missing session ID")?
                .into();
            if payload["forked_from_id"].is_string()
                || payload["source"]["subagent"]["thread_spawn"]["parent_thread_id"].is_string()
            {
                self.copied_at = at;
            }
        }
        Ok(())
    }

    fn usage(&mut self, kind: &str, payload: &Value, at: i64) -> Option<(Tokens, String)> {
        if self.session.is_empty()
            || !(kind == "token_usage_record"
                || kind == "event_msg" && payload["type"] == "token_count")
        {
            return None;
        }
        // Codex can copy an ancestor's transcript into a fork in a burst
        // at creation. Use it only to establish the counter baseline.
        let copied = self
            .copied_at
            .is_some_and(|stamp| at.saturating_sub(stamp) < 1000);
        self.copied_at = copied.then_some(at);
        if kind == "token_usage_record" {
            let t = Tokens::from_usage(Provider::Codex, &payload["usage"])?;
            let response = identifier(&payload["response_id"])?;
            if copied || !self.responses.insert(response.to_owned()) {
                return None;
            }
            self.per_request = true;
            self.previous.get_or_insert_default().add(t);
            return Some((t, format!("{}:request:{response}", self.session)));
        }
        let info = &payload["info"];
        if self.snapshot_at.is_some_and(|stamp| at < stamp) {
            return None;
        }
        let last = Tokens::from_usage(Provider::Codex, &info["last_token_usage"]);
        let current = Tokens::from_usage(Provider::Codex, &info["total_token_usage"]);
        let before = self.previous;
        if let Some(t) = current {
            if self.snapshot_at == Some(at)
                && t.total() != 0
                && before.is_some_and(|used| t.total() < used.total())
            {
                return None;
            }
            self.previous = Some(t);
            self.snapshot_at = Some(at);
        }
        if copied {
            if current.is_none()
                && self.last != last
                && let Some(t) = last
            {
                self.previous.get_or_insert_default().add(t);
            }
            self.last = last;
            return None;
        }
        // A post-compaction marker can report a context size in total_tokens
        // while all billable components are zero. Keep the new baseline.
        if self.per_request
            || last.is_some_and(|t| {
                t.total() == 0
                    || info["last_token_usage"]["total_tokens"]
                        .as_u64()
                        .is_some_and(|n| n != t.total())
            })
            || (!info["total_token_usage"].is_null() && current.is_none())
        {
            return None;
        }
        let delta = if let Some(total) = current {
            if Some(total) == before {
                return None;
            }
            // A fresh process can inherit an unseen prefix of the previous
            // conversation. Attribute only the request reported for this model.
            if let Some(last) = last {
                total.delta(last)?;
                last
            } else {
                match before {
                    Some(used) => total.delta(used)?,
                    None => total,
                }
            }
        } else {
            let t = last?;
            if self.last == Some(t) {
                return None;
            }
            self.previous.get_or_insert_default().add(t);
            self.snapshot_at = Some(at);
            t
        };
        self.last = last;
        if delta.total() == 0 {
            return None;
        }
        let count = self.previous.unwrap_or_default();
        Some((
            delta,
            format!(
                "{}:snapshot:{at}:{}:{}",
                self.session,
                count.all_input(),
                count.output
            ),
        ))
    }
}

fn read_file(
    p: Provider,
    reader: &mut impl BufRead,
    ours: &HashSet<String>,
    now: i64,
    result: &mut Imported,
    seen: &mut HashMap<String, usize>,
) -> Result<()> {
    let mut bytes = vec![];
    let mut model = String::new();
    let mut fast = false;
    let mut rollout = Rollout::default();
    let is_fast = |v: &Value| matches!(v["service_tier"].as_str(), Some("fast" | "priority"));
    result.scanned += 1;
    loop {
        if rollout.responses.len() >= MAX_RECORDS {
            result.limited = true;
            break;
        }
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
        let timestamp = v["timestamp"]
            .as_str()
            .and_then(|s| s.parse::<jiff::Timestamp>().ok())
            .map(|d| d.as_millisecond());
        let at = timestamp.map(|t| t.div_euclid(1000));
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
                let request = identifier(&v["requestId"]);
                let Some(id) = identifier(&msg["id"]).or(request) else {
                    continue;
                };
                model = identifier(&msg["model"]).unwrap_or_default().into();
                if model == "<synthetic>" {
                    continue;
                }
                fast = msg["usage"]["speed"] == "fast";
                (t, format!("{}:{}", id, request.unwrap_or_default()))
            }
            Provider::Codex => {
                if kind == "session_meta" {
                    rollout.identify(payload, timestamp)?;
                    if ours.contains(&rollout.session) {
                        return Ok(());
                    }
                    continue;
                }
                if kind == "turn_context" {
                    rollout.per_request = false;
                    if let Some(value) = identifier(&payload["model"]) {
                        model = value.into();
                    }
                    if payload.get("service_tier").is_some() {
                        fast = is_fast(payload);
                    }
                    continue;
                }
                if payload["type"] == "thread_settings_applied" {
                    fast = is_fast(&payload["thread_settings"]);
                    continue;
                }
                let Some(stamp) = timestamp else { continue };
                let Some(row) = rollout.usage(kind, payload, stamp) else {
                    continue;
                };
                row
            }
        };
        let Some(at) = at.filter(|t| *t <= now && *t >= now - RETENTION) else {
            continue;
        };
        let mut row = Record {
            at,
            provider: p,
            fast,
            freehand: false,
            background: false,
            ms: 0,
            failed: false,
            charges: vec![Charge {
                model: model.clone(),
                tokens: Some(tokens),
                usd: None,
            }],
        };
        if p == Provider::Claude {
            row.charges[0].usd = v["costUSD"].as_f64().filter(|n| *n >= 0.);
            for other in v["message"]["usage"]["iterations"]
                .as_array()
                .into_iter()
                .flatten()
            {
                if other["type"] == "advisor_message"
                    && let Some(name) = identifier(&other["model"]).filter(|s| *s != "<synthetic>")
                    && let Some(usage) = Tokens::from_usage(p, other)
                {
                    row.charges.push(Charge {
                        model: name.into(),
                        tokens: Some(usage),
                        usd: None,
                    });
                }
            }
        }
        if let Some(&i) = seen.get(&id) {
            // A split assistant message can contain the final counters only
            // on its last block. Never add duplicate token snapshots.
            if p == Provider::Claude
                && tokens.total() >= result.rows[i].charges[0].tokens.unwrap().total()
            {
                result.rows[i] = row;
            }
        } else {
            // Live and archived copies of one session share its ID.
            let name = match p {
                Provider::Claude => identifier(&v["sessionId"]).map(str::to_owned),
                Provider::Codex => Some(rollout.session.clone()).filter(|s| !s.is_empty()),
            }
            .unwrap_or_else(|| format!("file {}", result.scanned));
            let next = result.names.len() as u32;
            let session = *result.names.entry(name).or_insert(next);
            seen.insert(id, result.rows.len());
            result.rows.push(row);
            result.sessions.push(session);
        }
        if result.rows.len() >= MAX_RECORDS {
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
    fn archived_rollouts_read_concatenated_frames_and_deduplicate_live_copies() -> Result<()> {
        use ruzstd::encoding::{CompressionLevel, compress_to_vec};
        let d = tempfile::tempdir()?;
        let live = d.path().join("sessions");
        let archive = d.path().join("archived_sessions");
        std::fs::create_dir(&live)?;
        std::fs::create_dir(&archive)?;
        let now = "2026-12-16T12:01:00Z"
            .parse::<jiff::Timestamp>()?
            .as_second();
        let header = [
            json!({"type":"session_meta","payload":{"id":"a"}}),
            json!({"type":"turn_context","payload":{"model":"demo"}}),
            json!({"type":"event_msg","payload":{"type":"thread_settings_applied","thread_settings":{"service_tier":"priority"}}}),
        ].map(|v| v.to_string()).join("\n");
        let token = |second, n| {
            json!({"type":"event_msg","timestamp":format!("2026-12-16T12:00:{second:02}Z"),"payload":{
            "type":"token_count","info":{"last_token_usage":{"input_tokens":100,"output_tokens":n,
                "cached_input_tokens":40,"cache_write_input_tokens":10}}
        }}).to_string()
        };
        let first = format!("{header}\n{}\n", token(1, 7));
        let next = format!("{}\n{}\n", token(2, 7), token(3, 8));
        std::fs::write(live.join("rollout-a.jsonl"), &first)?;
        let mut frames = compress_to_vec(first.as_bytes(), CompressionLevel::Fastest);
        frames.extend(compress_to_vec(next.as_bytes(), CompressionLevel::Fastest));
        std::fs::write(archive.join("rollout-a.jsonl.zst"), frames)?;
        std::fs::write(archive.join("rollout-damaged.jsonl.zst"), b"invalid")?;
        let mut altered = compress_to_vec(first.as_bytes(), CompressionLevel::Fastest);
        *altered.last_mut().unwrap() ^= 1;
        std::fs::write(archive.join("rollout-altered.jsonl.zst"), altered)?;
        let result = scan(Provider::Codex, &live, &HashSet::new(), now)?;
        assert_eq!(
            (result.rows.len(), result.scanned, result.skipped),
            (2, 4, 2)
        );
        assert!(result.rows.iter().all(|r| r.fast));
        // The live rollout and its archive are one session.
        assert_eq!(result.sessions, [0, 0]);
        assert_eq!(
            result
                .rows
                .iter()
                .map(|r| r.charges[0].tokens.unwrap().total())
                .sum::<u64>(),
            215
        );
        assert!(
            scan(
                Provider::Codex,
                &live,
                &HashSet::from(["a".to_owned()]),
                now
            )?
            .rows
            .is_empty()
        );
        Ok(())
    }

    #[test]
    fn an_archive_that_expands_past_the_limit_makes_the_scan_partial() -> Result<()> {
        let d = tempfile::tempdir()?;
        // Each four-byte block stands for 128 KiB of one repeated byte.
        let mut frame = vec![0x28, 0xb5, 0x2f, 0xfd, 0x00, 0x38];
        for _ in 0..=MAX_BYTES >> 17 {
            frame.extend([0x02, 0x00, 0x10, b'x']);
        }
        frame.extend([0x01, 0x00, 0x00]);
        std::fs::write(d.path().join("rollout-large.jsonl.zst"), frame)?;
        let now = jiff::Timestamp::now().as_second();
        assert!(scan(Provider::Codex, d.path(), &HashSet::new(), now)?.limited);
        Ok(())
    }

    #[test]
    fn fork_baseline_and_identified_records_are_not_counted_twice() -> Result<()> {
        let d = tempfile::tempdir()?;
        let path = d.path().join("rollout-child.jsonl");
        let now = "2026-12-16T12:01:00Z"
            .parse::<jiff::Timestamp>()?
            .as_second();
        let event = |ms: u32, kind: &str, payload: Value| {
            let at = format!("2026-12-16T12:00:{:02}.{:03}Z", ms / 1000, ms % 1000);
            json!({"type":kind,"timestamp":at,"payload":payload}).to_string()
        };
        let count =
            |ms, info: Value| event(ms, "event_msg", json!({"type":"token_count","info":info}));
        let total = |ms, input: u64, output: u64| {
            count(
                ms,
                json!({"total_token_usage":{"input_tokens":input,"output_tokens":output}}),
            )
        };
        let last = |ms, n: u64| {
            count(
                ms,
                json!({"last_token_usage":{"input_tokens":n,"output_tokens":0}}),
            )
        };
        let request = |ms, id: &str, input: u64, output: u64| {
            event(
                ms,
                "token_usage_record",
                json!({
                    "response_id":id,"usage":{"input_tokens":input,"output_tokens":output}
                }),
            )
        };
        let turn = |ms| event(ms, "turn_context", json!({"model":"demo"}));
        let forked = [
            event(
                1000,
                "session_meta",
                json!({"forked_from_id":"parent","id":"child"}),
            ),
            event(1001, "session_meta", json!({"id":"parent"})),
        ];
        let used = |lines: &[String]| -> Result<Vec<u64>> {
            std::fs::write(&path, [&forked, lines].concat().join("\n"))?;
            // The parent can be a conversation that initd has already counted.
            let ours = HashSet::from(["parent".to_owned()]);
            let rows = scan(Provider::Codex, d.path(), &ours, now)?.rows;
            Ok(rows
                .iter()
                .map(|r| r.charges[0].tokens.unwrap().total())
                .collect())
        };
        let counted = used(&[
            request(1002, "parent", 90, 1),
            total(1003, 800, 0),
            turn(3000),
            total(3001, 850, 0),
            request(4000, "a", 7, 2),
            total(4001, 900, 2),
            request(5000, "b", 4, 1),
            request(5001, "b", 4, 1),
            turn(6000),
            total(6001, 914, 3),
        ])?;
        assert_eq!(counted, [50, 9, 5, 10]);
        // Older transcripts have no totals, only the latest request.
        assert_eq!(used(&[last(1002, 5), last(3000, 5), last(4000, 6)])?, [6]);
        Ok(())
    }

    #[test]
    fn stale_snapshots_context_markers_and_inherited_tokens_are_not_requests() {
        let mut rollout = Rollout {
            session: "demo".into(),
            ..Default::default()
        };
        let mut count = |at, total, last, stated| {
            rollout.usage("event_msg", &json!({
            "type":"token_count", "info":{
                "total_token_usage":{"input_tokens":total, "output_tokens":0},
                "last_token_usage":{"input_tokens":last,"output_tokens":0,"total_tokens":stated}
            }
        }), at).map(|row| row.0.input)
        };
        assert_eq!(count(2000, 100, 5, 5), Some(5));
        assert_eq!(count(1000, 80, 5, 5), None);
        assert_eq!(count(2000, 90, 5, 5), None);
        assert_eq!(count(3000, 100, 5, 5), None);
        assert_eq!(count(4000, 200, 0, 300), None);
        assert_eq!(count(5000, 207, 7, 7), Some(7));
        assert_eq!(count(6000, 240, 2, 2), Some(2));
        assert_eq!(count(7000, 245, 5, 42), None);
        assert_eq!(count(8000, 3, 3, 3), Some(3));
    }

    #[test]
    fn advisor_and_thinking_counts_are_separate_from_primary_output() -> Result<()> {
        let d = tempfile::tempdir()?;
        let ts = "2026-12-16T12:00:00Z";
        let now = ts.parse::<jiff::Timestamp>()?.as_second();
        let entry = json!({"type":"assistant","timestamp":ts,"costUSD":0.002,"requestId":"req","message":{
            "model":"abc","id":"m","usage":{"input_tokens":6,"output_tokens":4,
                "output_tokens_details":{"thinking_tokens":3},
                "iterations":[{"type":"advisor_message","model":"advisor","input_tokens":9,"output_tokens":1}]}
        }});
        let [mut free, mut negative, mut notice] = [0; 3].map(|_| entry.clone());
        (free["message"]["id"], free["costUSD"]) = (json!("free"), json!(0));
        free["message"]["usage"]["speed"] = json!("fast");
        (negative["message"]["id"], negative["costUSD"]) = (json!("negative"), json!(-1));
        // Claude Code writes its own messages into the transcript too.
        (notice["message"]["id"], notice["message"]["model"]) =
            (json!("notice"), json!("<synthetic>"));
        std::fs::write(
            d.path().join("main.jsonl"),
            format!("{entry}\n{entry}\n{free}\n{negative}\n{notice}"),
        )?;
        let result = scan(Provider::Claude, d.path(), &HashSet::new(), now)?;
        let costs = result
            .rows
            .iter()
            .map(|r| (r.fast, r.charges[0].usd))
            .collect::<Vec<_>>();
        assert_eq!(
            costs,
            [(false, Some(0.002)), (true, Some(0.)), (false, None)]
        );
        let charges = &result.rows[0].charges;
        assert_eq!(charges.len(), 2);
        assert_eq!(charges[0].tokens.unwrap().reasoning, 3);
        assert_eq!(charges[1].model, "advisor");
        assert_eq!(
            charges
                .iter()
                .map(|c| c.tokens.unwrap().total())
                .sum::<u64>(),
            20
        );
        Ok(())
    }
    #[test]
    fn imports_deduplicate_and_ignore_initd_history_and_message_content() -> Result<()> {
        let d = tempfile::tempdir()?;
        let ts = "2026-12-16T12:00:00Z";
        let now = ts.parse::<jiff::Timestamp>()?.as_second();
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
        // Claude keeps a session's agents in a folder named after it.
        let agents = d.path().join("local/subagents");
        std::fs::create_dir_all(&agents)?;
        std::fs::write(agents.join("agent.jsonl"), row("c", "agent", 60))?;
        let history = scan(Provider::Claude, d.path(), &ignored, now)?;
        assert_eq!(history.rows.len(), 1);
        assert_eq!(history.rows[0].charges[0].tokens.unwrap().total(), 47);
        assert!(!serde_json::to_string(&history.rows)?.contains("private sample"));
        assert_eq!(history.sessions, [0]);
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
