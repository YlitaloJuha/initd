//! Claude Code answers with JSON, except for the details and the state of its MCP servers.
use super::*;
use crate::{process::Pipe, provider::claude::STREAM};
use serde_json::{Value, json};
use std::time::{Duration, Instant};

const LIST: usize = 64 * 1024 * 1024;

fn text<'a>(value: &'a Value, key: &str) -> &'a str {
    value[key].as_str().unwrap_or_default()
}

fn list(cli: &Cli, args: &[&str], seconds: u64) -> Result<Value> {
    let bytes = process::output(cli.command().args(args), seconds, LIST)
        .context("Claude Code could not list its plugins. An older version may need an update")?;
    serde_json::from_slice(&bytes).context("Claude Code sent a list that initd cannot read")
}

pub(super) fn installed(info: &Installation) -> Result<Vec<Plugin>> {
    let cli = Cli::new(Provider::Claude, info)?;
    let found = list(&cli, &["plugin", "list", "--json"], 60)?;
    Ok(rows(found.as_array().map_or(&[], Vec::as_slice)))
}

fn rows(found: &[Value]) -> Vec<Plugin> {
    let mut plugins: Vec<Plugin> = vec![];
    for row in found {
        let id = text(row, "id");
        if !valid_id(id) {
            continue;
        }
        let scope = text(row, "scope");
        let fixed = if scope == "managed" || row["lock"].is_string() {
            Some("Your organization decides this.")
        } else if !matches!(scope, "" | "user") {
            Some("Installed for one project. Change it there.")
        } else {
            None
        };
        let version = text(row, "version");
        let plugin = Plugin {
            id: id.into(),
            title: clean(text(row, "displayName"), 80),
            about: clean(text(row, "summary"), 600),
            version: clean(if version == "unknown" { "" } else { version }, 40),
            state: Some(State {
                enabled: row["enabled"].as_bool().unwrap_or_default(),
                builtin: id.ends_with("@builtin"),
                fixed,
            }),
            ..Default::default()
        };
        // The same plugin can be there for the user and for projects.
        match plugins.iter_mut().find(|other| other.id == plugin.id) {
            Some(other) if fixed.is_none() => *other = plugin,
            Some(_) => {}
            None => plugins.push(plugin),
        }
    }
    plugins
}

pub(super) fn catalogue(info: &Installation) -> Result<Vec<Plugin>> {
    let cli = Cli::new(Provider::Claude, info)?;
    let found = list(&cli, &["plugin", "list", "--json", "--available"], 240)?;
    // The marketplaces on this computer know more about their plugins than the list.
    let markets = list(&cli, &["plugin", "marketplace", "list", "--json"], 60)
        .ok()
        .map(|markets| manifests(&markets))
        .unwrap_or_default();
    Ok(available(&found["available"], &markets))
}

#[derive(Default)]
struct Market {
    name: String,
    folder: PathBuf,
    plugins: Vec<Value>,
}

fn manifests(markets: &Value) -> Vec<Market> {
    let read = |market: &Value| {
        let folder = PathBuf::from(market["installLocation"].as_str()?);
        let file = folder.join(".claude-plugin/marketplace.json");
        if file.metadata().ok()?.len() > LIST as u64 {
            return None;
        }
        let mut manifest: Value = serde_json::from_slice(&std::fs::read(file).ok()?).ok()?;
        let Value::Array(plugins) = manifest["plugins"].take() else {
            return None;
        };
        Some(Market {
            name: market["name"].as_str()?.into(),
            folder,
            plugins,
        })
    };
    let markets = markets.as_array().into_iter().flatten();
    markets.filter_map(read).collect()
}

fn available(found: &Value, markets: &[Market]) -> Vec<Plugin> {
    let folder = |market: &str| {
        let market = markets.iter().find(|m| m.name == market)?;
        Some(market.folder.as_path())
    };
    let mut plugins: Vec<Plugin> = vec![];
    let mut uses: Vec<u64> = vec![];
    let mut known: HashMap<String, usize> = HashMap::new();
    for row in found.as_array().into_iter().flatten() {
        let id = text(row, "pluginId");
        if !valid_id(id) || known.contains_key(id) {
            continue;
        }
        known.insert(id.into(), plugins.len());
        uses.push(row["installCount"].as_u64().unwrap_or_default());
        plugins.push(Plugin {
            id: id.into(),
            about: clean(text(row, "description"), 600),
            version: clean(text(row, "version"), 40),
            source: source(&row["source"], folder(text(row, "marketplaceName"))),
            ..Default::default()
        });
    }
    for market in markets {
        for row in &market.plugins {
            let id = format!("{}@{}", text(row, "name"), market.name);
            if !valid_id(&id) {
                continue;
            }
            // The list leaves out what is already installed.
            let i = *known.entry(id.clone()).or_insert_with(|| {
                uses.push(0);
                plugins.push(Plugin {
                    id,
                    about: clean(text(row, "description"), 600),
                    source: source(&row["source"], Some(&market.folder)),
                    ..Default::default()
                });
                plugins.len() - 1
            });
            let plugin = &mut plugins[i];
            plugin.title = clean(text(row, "displayName"), 80);
            plugin.website = page(text(row, "homepage")).unwrap_or_default();
            let author = &row["author"];
            plugin.publisher = clean(
                author["name"].as_str().or(author.as_str()).unwrap_or(""),
                80,
            );
        }
    }
    let mut order: Vec<usize> = (0..plugins.len()).collect();
    order.sort_by_key(|&i| std::cmp::Reverse(uses[i]));
    for (place, i) in order.into_iter().enumerate() {
        plugins[i].place = place as u32;
    }
    plugins
}

fn source(value: &Value, market: Option<&Path>) -> Source {
    if let Some(path) = value.as_str() {
        return match (market, source::within(path)) {
            (Some(folder), Ok(path)) => Source::Folder(folder.join(path)),
            _ => Source::Unknown,
        };
    }
    let kind = text(value, "source");
    let git = |url: String| Source::Git {
        url,
        path: text(value, "path").into(),
        commit: text(value, "sha").into(),
    };
    match kind {
        "url" | "git" | "git-subdir" => match page(text(value, "url")) {
            Some(url) => git(url),
            None => Source::Unknown,
        },
        "github" => match page(&format!("https://github.com/{}", text(value, "repo"))) {
            Some(url) => git(url),
            None => Source::Unknown,
        },
        "command" => Source::Command(clean(text(value, "command"), 400)),
        "npm" => Source::Package(clean(text(value, "package"), 200)),
        _ => Source::Unknown,
    }
}

pub(super) fn details(
    info: &Installation,
    plugin: &Plugin,
    cancel: &AtomicBool,
) -> Result<Details> {
    let cli = Cli::new(Provider::Claude, info)?;
    let mut cmd = cli.command();
    let files = tempfile::tempdir()?;
    let mut name = plugin.id.clone();
    let mut folder = None;
    if plugin.state.is_none() {
        let note = |note: &str| {
            Ok(Details {
                note: note.into(),
                ..Default::default()
            })
        };
        let dir = match &plugin.source {
            Source::Folder(path) => path.clone(),
            Source::Git { url, path, commit } => {
                source::fetch(plugin.name(), (url, path, commit), files.path(), cancel)?
            }
            Source::Command(_) => {
                return note(
                    "Claude Code gets this plugin from a command on this computer, so its parts are not known before you install it.",
                );
            }
            _ => return note("Its files cannot be read before you install it."),
        };
        name = manifest_name(&dir).unwrap_or_else(|| plugin.name().into());
        folder = Some(dir);
    }
    if let Some(dir) = &folder {
        cmd.arg("--plugin-dir").arg(dir);
    }
    let bytes = process::read_output(
        cmd.args(["plugin", "details", &name]),
        60,
        1024 * 1024,
        std::process::Stdio::null(),
        cancel,
    )
    .context("Claude Code could not list what the plugin adds")?;
    Ok(parts(&String::from_utf8_lossy(&bytes)))
}

fn manifest_name(dir: &Path) -> Option<String> {
    let file = dir.join(".claude-plugin/plugin.json");
    if file.metadata().ok()?.len() > 1024 * 1024 {
        return None;
    }
    let manifest: Value = serde_json::from_slice(&std::fs::read(file).ok()?).ok()?;
    let name = manifest["name"].as_str()?;
    valid_name(name).then(|| name.to_owned())
}

/// Read the report that `claude plugin details` prints for people.
fn parts(report: &str) -> Details {
    let mut details = Details::default();
    let mut heading = "";
    let mut always = String::new();
    let mut uses = vec![];
    for line in report.lines() {
        let inner = line.trim();
        if inner.is_empty() {
            continue;
        }
        if !line.starts_with(' ') {
            heading = inner;
            continue;
        }
        if let Some(about) = inner.strip_prefix("Description: ") {
            details.about = clean(about, 2000);
        } else if heading == "Component inventory" {
            let Some((kind, rest)) = inner.split_once(" (") else {
                continue;
            };
            let Some((count, names)) = rest.split_once(')') else {
                continue;
            };
            let Ok(count) = count.parse() else { continue };
            // A remark follows the names after two spaces.
            let names = names.trim_start().split("  (").next().unwrap_or_default();
            details.parts.push(Part {
                kind: clean(kind, 40),
                count,
                names: names
                    .split(", ")
                    .filter(|name| !name.is_empty())
                    .map(|name| clean(name, 100))
                    .collect(),
            });
        } else if heading == "Permissions" && inner != "Nothing pre-approved" {
            details.permissions.push(clean(inner, 400));
        } else if let Some(rest) = inner.strip_prefix("Always-on:") {
            always = rest.trim().split("  ").next().unwrap_or_default().into();
        } else if heading.starts_with("Per-component") {
            let columns: Vec<_> = inner.split_whitespace().collect();
            // Small numbers are written as `< 20`.
            if let [name, .., last] = columns[..]
                && last.starts_with(|c: char| c == '~' || c.is_ascii_digit())
                && line.starts_with("  ")
                && (inner.contains('~') || inner.contains('<'))
                && !inner.ends_with('.')
            {
                uses.push((clean(name, 100), last.to_owned()));
            }
        }
    }
    if !always.is_empty() {
        details.cost = Some((always.replace(" tok", " tokens"), uses));
    }
    details
}

pub(super) fn change(
    info: &Installation,
    plugin: &Plugin,
    change: Change,
    accept: Option<&str>,
) -> Result<Outcome> {
    let cli = Cli::new(Provider::Claude, info)?;
    let mut cmd = cli.command();
    cmd.arg("plugin")
        .arg(match change {
            Change::Install => "install",
            Change::Remove => "uninstall",
            Change::TurnOn => "enable",
            Change::TurnOff => "disable",
        })
        .args([&plugin.id, "--scope", "user", "--json"]);
    if let Some(hash) = accept {
        ensure!(
            change == Change::Install && hash.chars().all(|c| c.is_ascii_hexdigit()),
            "Invalid command"
        );
        cmd.args(["--accept-command", hash]);
    }
    // The answer is JSON for a failure too, so the exit code alone says too little.
    let output = process::setup_output(&mut cmd, 600, &AtomicBool::new(false), None, |_| {})?;
    let answer = String::from_utf8_lossy(&output.stdout);
    let answer: Value = answer
        .lines()
        .rev()
        .find_map(|line| serde_json::from_str(line).ok())
        .with_context(|| {
            format!(
                "Claude Code gave no result. {}",
                said(&String::from_utf8_lossy(&output.stderr))
            )
        })?;
    if answer["outcome"] == "ok" || answer["alreadyInGoalState"] == true {
        let unset = answer["unsetOptionCount"].as_u64().unwrap_or_default();
        let note = if unset > 0 {
            format!(
                "It has {} to fill in first. Run claude plugin configure {} in a terminal.",
                crate::model::count(unset as usize, "setting"),
                plugin.id
            )
        } else {
            String::new()
        };
        return Ok(Outcome::Done { note, apps: vec![] });
    }
    let shown = &answer["shownCommand"];
    if change == Change::Install
        && let (Some(command), Some(hash)) = (shown["command"].as_str(), shown["sha256"].as_str())
    {
        // The user must see all of what they accept.
        ensure!(
            command.len() <= 4000 && visible(command),
            "The marketplace wants to run a command that cannot be shown in full"
        );
        return Ok(Outcome::Command {
            command: command.into(),
            hash: hash.into(),
        });
    }
    bail!("{}", said(text(&answer, "message")))
}

/// In a folder nobody trusted, this starts no server on this computer.
pub(super) fn servers(info: &Installation) -> Result<Vec<Server>> {
    let cli = Cli::new(Provider::Claude, info)?;
    let bytes = process::output(cli.command().args(["mcp", "list"]), 120, 4 * 1024 * 1024)
        .context("Claude Code could not list its MCP servers")?;
    Ok(signed_out(&String::from_utf8_lossy(&bytes)))
}

/// Rows such as `plugin:notion:notion: https://… (HTTP) - ! Needs authentication`.
fn signed_out(report: &str) -> Vec<Server> {
    let row = |line: &str| {
        let (server, state) = line.trim().rsplit_once(" - ")?;
        let (name, _) = server.split_once(": ")?;
        state.ends_with("Needs authentication").then(|| Server {
            name: name.into(),
            plugin: name
                .strip_prefix("plugin:")
                .and_then(|rest| rest.split_once(':'))
                .map(|(plugin, _)| plugin.into()),
        })
    };
    report.lines().filter_map(row).collect()
}

/// `claude mcp login` works only in a terminal. A chat process offers the same sign-in, and
/// here it runs without hooks.
pub(super) fn sign_in(
    info: &Installation,
    server: &str,
    cancel: &AtomicBool,
    link: impl Fn(String),
) -> Result<()> {
    use std::sync::atomic::Ordering::Acquire;
    let cli = Cli::new(Provider::Claude, info)?;
    let mut pipe = Pipe::spawn(cli.command().args(STREAM).args([
        "--no-session-persistence",
        "--setting-sources",
        "user",
        "--settings",
        r#"{"disableAllHooks":true}"#,
    ]))?;
    let ask = |id: &str, request: Value| json!({"type":"control_request","request_id":id,"request":request});
    let status = || ask("status", json!({"subtype":"mcp_status"}));
    pipe.send_owned(ask("start", json!({"subtype":"initialize"})))?;
    let deadline = Some(Instant::now() + Duration::from_secs(600));
    let found_by = Instant::now() + Duration::from_secs(60);
    let mut asked = false;
    let mut failed = 0;
    loop {
        let message = pipe.next(deadline, || cancel.load(Acquire))?;
        let response = &message["response"];
        let refused = response["subtype"] == "error";
        match response["request_id"].as_str() {
            Some("start") => pipe.send_owned(status())?,
            Some("login") => {
                if refused {
                    bail!("{}", said(text(response, "error")))
                }
                let answer = &response["response"];
                if let Some(address) = answer["authUrl"].as_str() {
                    link(sign_in_page(Some(address))?);
                }
                pipe.send_owned(status())?;
            }
            Some("status") => {
                let state = response["response"]["mcpServers"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .find(|row| row["name"] == server)
                    .map(|row| text(row, "status"));
                match state {
                    Some("connected") => return Ok(()),
                    Some("needs-auth") if !asked => {
                        asked = true;
                        let login = json!({"subtype":"mcp_authenticate","serverName":server});
                        pipe.send_owned(ask("login", login))?;
                        continue;
                    }
                    Some("failed" | "disabled") => failed += 1,
                    _ => failed = 0,
                }
                ensure!(failed < 5, "The server did not answer");
                ensure!(
                    asked || Instant::now() < found_by,
                    "Claude Code did not find this server"
                );
                for _ in 0..10 {
                    ensure!(!cancel.load(Acquire), "Stopped");
                    std::thread::sleep(Duration::from_millis(100));
                }
                pipe.send_owned(status())?;
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod reading {
    use super::*;

    #[test]
    fn the_report_of_the_cli_becomes_parts_and_costs() {
        let report = "notes 1.0.0\n  Description: Short notes\n  Source: notes@notes\n\nComponent inventory\n  Skills (2)  write, read\n  Agents (0)\n  Hooks (1)  Stop  (harness-only — no model context cost)\n  MCP servers (1)  notes  (tool schemas resolved at runtime; not counted)\n\nPermissions\n  Hook Stop: /bin/stop --now\n\nProjected token cost\n  Always-on:   ~451 tok   added to every session\n\nPer-component (rounded)\n  component  always-on  on-invoke\n  write           ~110       ~900\n  read            < 20      ~2.9k\n\n  On-invoke cost is paid each time a skill or agent fires.\n  Token counts are estimates and may differ from actual usage.\n";
        let details = parts(report);
        assert_eq!(details.about, "Short notes");
        let kinds: Vec<_> = details
            .parts
            .iter()
            .map(|part| (part.kind.as_str(), part.count, part.names.join(" ")))
            .collect();
        assert_eq!(
            kinds,
            [
                ("Skills", 2, "write read".into()),
                ("Agents", 0, String::new()),
                ("Hooks", 1, "Stop".into()),
                ("MCP servers", 1, "notes".into()),
            ]
        );
        assert_eq!(details.permissions, ["Hook Stop: /bin/stop --now"]);
        let (always, uses) = details.cost.unwrap();
        assert_eq!(always, "~451 tokens");
        let expected = [("write", "~900"), ("read", "~2.9k")];
        assert_eq!(uses, expected.map(|(a, b)| (a.into(), b.into())));
        assert_eq!(parts("Something new"), Details::default());
    }

    #[test]
    fn only_servers_that_need_an_account_are_offered() {
        let report = "Checking MCP server health…\n\nclaude.ai Slack: https://mcp.slack.com/mcp - ! Needs authentication\nplugin:notion:api: https://mcp.notion.com/mcp (HTTP) - ! Needs authentication\nlocal: /bin/server --key private - ✔ Connected\n";
        let found = signed_out(report);
        assert_eq!(found.len(), 2);
        assert!(found[0].connector() && found[0].plugin.is_none());
        assert_eq!(found[1].name, "plugin:notion:api");
        assert_eq!(found[1].label(), "api");
        assert_eq!(found[1].plugin.as_deref(), Some("notion"));
    }
}
