//! Claude Code answers with JSON, except for the details and the state of its MCP servers.
use super::*;
use crate::{process::Pipe, provider::claude::STREAM};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    sync::atomic::Ordering::Acquire,
    time::{Duration, Instant},
};

const LIST: usize = 64 * 1024 * 1024;

fn text<'a>(value: &'a Value, key: &str) -> &'a str {
    value[key].as_str().unwrap_or_default()
}

fn list(cli: &Cli, args: &[&str], seconds: u64, cancel: &AtomicBool) -> Result<Value> {
    let none = std::process::Stdio::null();
    let bytes = process::read_output(cli.command().args(args), seconds, LIST, none, cancel)
        .context("Claude Code could not list its plugins. An older version may need an update")?;
    read(&bytes).context("Claude Code sent a list that initd cannot read")
}

/// A version in short. One that was cut still differs from another with the same start.
fn version(text: &str) -> String {
    let (short, whole) = (clean(text, 40), clean(text, usize::MAX));
    if short == whole {
        return short;
    }
    let hash = format!("{:x}", Sha256::digest(whole));
    format!("{short} ({})", &hash[..8])
}

/// JSON from many authors. Half an emoji in one description must not cost the whole list.
fn read(bytes: &[u8]) -> serde_json::Result<Value> {
    serde_json::from_slice(&process::whole_escapes(bytes))
}

pub(super) fn installed(info: &Installation, cancel: &AtomicBool) -> Result<Vec<Plugin>> {
    let cli = Cli::new(Provider::Claude, info)?;
    let found = list(&cli, &["plugin", "list", "--json"], 60, cancel)?;
    let installed = found
        .as_array()
        .context("Claude Code did not return the list of installed plugins")?;
    Ok(rows(installed))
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
        // The version of the folder counts where the plugin is read from there.
        let own = match text(row, "folderVersion") {
            "" => text(row, "version"),
            own => own,
        };
        let plugin = Plugin {
            id: id.into(),
            title: clean(text(row, "displayName"), 80),
            about: clean(text(row, "summary"), 600),
            live: row["readFromFolder"].is_string(),
            version: version(if own == "unknown" { "" } else { own }),
            state: Some(State {
                enabled: row["enabled"].as_bool().unwrap_or_default(),
                builtin: id.ends_with("@builtin"),
                fixed,
            }),
            folder: row["installPath"].as_str().map(PathBuf::from),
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
    offered(&Cli::new(Provider::Claude, info)?, &NEVER)
}

/// Each session of Claude Code does this by itself for some marketplaces. The plugins stay as
/// they are.
pub(super) fn refresh(info: &Installation) -> Result<()> {
    let cli = Cli::new(Provider::Claude, info)?;
    let args = ["plugin", "marketplace", "update"];
    process::output(cli.command().args(args), 300, 1024 * 1024)
        .context("Claude Code could not ask every marketplace for new versions")?;
    Ok(())
}

fn offered(cli: &Cli, cancel: &AtomicBool) -> Result<Vec<Plugin>> {
    let all = ["plugin", "list", "--json", "--available"];
    let found = list(cli, &all, 240, cancel)?;
    let entries = found["available"]
        .as_array()
        .context("Claude Code did not return its plugin catalogue")?;
    // The marketplaces on this computer know more about their plugins than the list.
    let markets = list(
        cli,
        &["plugin", "marketplace", "list", "--json"],
        60,
        cancel,
    )
    .ok()
    .map(|markets| manifests(&markets))
    .unwrap_or_default();
    Ok(available(entries, &markets))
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
        let mut manifest = read(&source::small(&file, LIST)?).ok()?;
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

fn available(found: &[Value], markets: &[Market]) -> Vec<Plugin> {
    let folder = |market: &str| {
        let market = markets.iter().find(|m| m.name == market)?;
        Some(market.folder.as_path())
    };
    let mut plugins: Vec<Plugin> = vec![];
    let mut uses: Vec<u64> = vec![];
    let mut known: HashMap<String, usize> = HashMap::new();
    for row in found {
        let id = text(row, "pluginId");
        if !valid_id(id) || known.contains_key(id) {
            continue;
        }
        known.insert(id.into(), plugins.len());
        uses.push(row["installCount"].as_u64().unwrap_or_default());
        plugins.push(Plugin {
            id: id.into(),
            about: clean(text(row, "description"), 600),
            version: version(text(row, "version")),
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
            plugin.along = along(row, &market.name);
            plugin.inline = inline(row);
            if plugin.version.is_empty() {
                plugin.version = version(text(row, "version"));
            }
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

/// The plugins that a marketplace entry or a `plugin.json` names. Claude Code installs both kinds.
fn along(row: &Value, market: &str) -> Along {
    let mut unread = vec![];
    let mut read = |key: &str| ids(&row[key], market, &mut unread);
    let (needs, options) = (read("dependencies"), read("optionalDependencies"));
    Along {
        needs,
        options,
        unread,
    }
}

/// The ids in a list such as `["a", "b@market", "c@^1.0", "d@market@^2", {"name": "e"}]`.
fn ids(value: &Value, market: &str, unread: &mut Vec<String>) -> Vec<String> {
    let mut ids: Vec<String> = vec![];
    let rows = match value {
        Value::Null => &[],
        Value::Array(rows) => rows.as_slice(),
        other => std::slice::from_ref(other),
    };
    for row in rows {
        let name = match value {
            Value::Array(_) => row.as_str().or(row["name"].as_str()).unwrap_or_default(),
            _ => "",
        };
        // The version starts with this mark, and any other end is a marketplace.
        let name = name.split_once("@^").map_or(name, |(name, _)| name);
        let id = if name.contains('@') {
            name.to_owned()
        } else {
            format!("{name}@{}", row["marketplace"].as_str().unwrap_or(market))
        };
        if !valid_id(&id) {
            // One is enough to be careful, and there can be thousands.
            if unread.len() < 3 {
                unread.push(clean(&row.to_string(), 80));
            }
        } else if !ids.contains(&id) {
            ids.push(id);
        }
    }
    ids
}

fn source(value: &Value, market: Option<&Path>) -> Source {
    if let Some(path) = value.as_str() {
        return match (market, source::within(path)) {
            (Some(folder), Ok(path)) => Source::Folder(folder.join(path)),
            _ => Source::Unknown,
        };
    }
    let kind = text(value, "source");
    let path = text(value, "path");
    if source::within(path).is_err() {
        return Source::Unknown;
    }
    let git = |url: String| Source::Git {
        url,
        path: path.into(),
        commit: clean(text(value, "sha"), 64),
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

/// Characters of a line that a plugin runs.
const MOST_SHOWN: usize = 400;

/// More than any plugin names today. Each one can take a download.
const MOST_NEEDED: usize = 12;

/// The same question that Claude Code asks itself for an update: is it another version? It takes
/// the one in `plugin.json`, then the one of the marketplace, then the commit.
pub(super) fn offers(
    installed: &[Plugin],
    offered: &[Plugin],
    known: &HashMap<String, Offer>,
    cancel: &AtomicBool,
) -> Result<HashMap<String, Offer>> {
    let files = source::Files::new()?;
    let mut found = HashMap::new();
    for plugin in installed {
        let state = plugin.state.as_ref();
        if plugin.live || state.is_none_or(|state| state.builtin || state.fixed.is_some()) {
            continue;
        }
        let Some(entry) = offered.iter().find(|other| other.id == plugin.id) else {
            continue;
        };
        let old = known.get(&plugin.id).filter(|old| {
            // A folder can change under the same name, and a commit cannot.
            let same = matches!(&entry.source, Source::Git { commit, .. } if !commit.is_empty());
            same && old.from == plugin.version
                && old.plugin.source == entry.source
                && old.plugin.along == entry.along
                && old.plugin.inline == entry.inline
                && old.new != Some(New::Unknown)
        });
        let offer = match old {
            Some(old) => old.clone(),
            None => {
                let new = newer(plugin, entry, &files, cancel);
                let version = match &new {
                    Some(New::Version(version)) => version.clone(),
                    _ => String::new(),
                };
                Offer {
                    from: plugin.version.clone(),
                    new,
                    plugin: Plugin {
                        version,
                        state: None,
                        folder: None,
                        ..entry.clone()
                    },
                }
            }
        };
        ensure!(!cancel.load(Acquire), "Cancelled");
        found.insert(plugin.id.clone(), offer);
    }
    Ok(found)
}

pub(super) fn newer(
    plugin: &Plugin,
    entry: &Plugin,
    files: &source::Files,
    cancel: &AtomicBool,
) -> Option<New> {
    if let Source::Git { commit, .. } = &entry.source
        && plugin.version.len() >= 12
        && commit.starts_with(&plugin.version)
    {
        return None;
    }
    let mut gaps = vec![];
    let dir = files_of(entry, files, &mut gaps, cancel)
        .ok()
        .filter(|dir| dir.is_dir());
    let (Some(dir), Some(folder)) = (dir, &plugin.folder) else {
        return Some(New::Unknown);
    };
    let own = match (manifest(&dir), dir.join(MANIFEST).symlink_metadata()) {
        (Some(manifest), _) => version(text(&manifest, "version")),
        (None, Ok(_)) => return Some(New::Unknown),
        (None, Err(_)) => String::new(),
    };
    match if own.is_empty() { &entry.version } else { &own } {
        // Without the files of a submodule nobody can tell.
        version if version.is_empty() && !gaps.is_empty() => Some(New::Unknown),
        version if version.is_empty() => match source::same(folder, &dir) {
            Some(same) => (!same).then_some(New::Files),
            None => Some(New::Unknown),
        },
        version => (*version != plugin.version).then(|| New::Version(version.clone())),
    }
}

pub(super) fn news(
    info: &Installation,
    installed: &Plugin,
    offered: &Plugin,
    cancel: &AtomicBool,
) -> Result<Details> {
    let mut new = look(info, offered, true, &source::Files::new()?, cancel)?;
    if !new.note.is_empty() {
        return Ok(new);
    }
    let old = match details(info, installed, cancel) {
        Ok(old) if old.note.is_empty() => old,
        _ => {
            let gap = "The installed version could not be read, so everything is listed.";
            new.gaps.push(gap.into());
            Details::default()
        }
    };
    let mut news = vec![];
    for part in &new.parts {
        let before = old.parts.iter().find(|other| other.kind == part.kind);
        let had = |name: &&String| before.is_some_and(|other| other.names.contains(name));
        let names: Vec<_> = part
            .names
            .iter()
            .filter(|name| !had(name))
            .cloned()
            .collect();
        if !names.is_empty() {
            news.push((format!("New {}", lower(&part.kind)), names.join(", ")));
        } else if before.map_or(0, |other| other.count) < part.count && part.names.is_empty() {
            news.push((part.kind.clone(), format!("{} in all", part.count)));
        }
    }
    let added = new.lines.iter().filter(|line| !old.lines.contains(line));
    news.extend(added.map(|line| (super::does(line).into(), apart(line, &old.lines))));
    // The report names the servers only, and the same name can start something else.
    let named = |details: &Details, name: &String| {
        details.parts.iter().any(|part| part.names.contains(name))
    };
    for (name, set) in &new.servers {
        let before = old.servers.iter().filter(|(other, _)| other == name);
        let before: Vec<_> = before.map(|(_, set)| set).collect();
        if before.contains(&set) {
            continue;
        }
        if before.is_empty() {
            // It is among the new parts, or nobody knows what it was.
            if !named(&new, name) || named(&old, name) {
                let line = Some(starts(set)).filter(|line| !line.is_empty());
                let line = line.unwrap_or_else(|| set.to_string());
                news.push((
                    "Server".into(),
                    format!("{name}: {}", clean(&line, MOST_SHOWN)),
                ));
            }
            continue;
        }
        let line = starts(set);
        let line = if line.is_empty() || before.iter().any(|old| starts(old) == line) {
            apart(
                &set.to_string(),
                &before.iter().map(|old| old.to_string()).collect::<Vec<_>>(),
            )
        } else {
            apart(
                &line,
                &before.iter().map(|old| starts(old)).collect::<Vec<_>>(),
            )
        };
        news.push(("Changed server".into(), format!("{name}: {line}")));
    }
    new.news = Some(news);
    Ok(new)
}

/// What a server runs, or its address.
fn starts(set: &Value) -> String {
    let first = set["command"].as_str().or(set["url"].as_str());
    let args = set["args"].as_array().into_iter().flatten();
    let args = args.map(|arg| arg.as_str().map_or_else(|| arg.to_string(), str::to_owned));
    let words: Vec<_> = first.map(str::to_owned).into_iter().chain(args).collect();
    words.join(" ")
}

/// A new line in short. If an old one looks the same in short, it shows the place where they part.
fn apart(line: &str, old: &[String]) -> String {
    let short = clean(line, MOST_SHOWN);
    let Some(old) = old.iter().find(|old| clean(old, MOST_SHOWN) == short) else {
        return short;
    };
    let same = line.chars().zip(old.chars()).take_while(|(a, b)| a == b);
    let rest: String = line.chars().skip(same.count().saturating_sub(40)).collect();
    let start: String = line.chars().take(60).collect();
    format!("{} … {}", clean(&start, 60), clean(&rest, MOST_SHOWN - 60))
}

/// Servers by name, from a list, a file of the plugin or the settings themselves.
fn add_servers(
    value: &Value,
    key: &str,
    folder: Option<&Path>,
    found: &mut Vec<(String, Value)>,
) -> Option<()> {
    match value {
        Value::Null => {}
        Value::Array(all) => {
            for value in all {
                add_servers(value, key, folder, found)?;
            }
        }
        // A file of the plugin. One that names another file is not followed.
        Value::String(path) => {
            let file = folder?.join(source::within(path).ok()?);
            add_servers(
                &read(&source::small(&file, 1024 * 1024)?).ok()?,
                key,
                None,
                found,
            )?;
        }
        Value::Object(map) => {
            let map = map.get(key).map_or(Some(map), Value::as_object)?;
            let servers = map
                .iter()
                .map(|(name, set)| (clean(name, 100), set.clone()));
            found.extend(servers);
        }
        _ => return None,
    }
    Some(())
}

/// The servers that a plugin sets up, from the places where Claude Code looks.
fn servers_in(folder: &Path, gaps: &mut Vec<String>) -> Vec<(String, Value)> {
    let manifest = manifest(folder).unwrap_or_default();
    let mut found = vec![];
    let mut whole = true;
    for (file, key) in [(".mcp.json", "mcpServers"), (".lsp.json", "lspServers")] {
        if folder.join(file).symlink_metadata().is_ok() {
            whole &= add_servers(&file.into(), key, Some(folder), &mut found).is_some();
        }
        whole &= add_servers(&manifest[key], key, Some(folder), &mut found).is_some();
    }
    if !whole {
        gaps.push("The settings of its servers could not all be read.".into());
    }
    found
}

/// What a marketplace can set for a plugin, and what to call it.
const INLINE: [(&str, &str); 8] = [
    ("mcpServers", "MCP servers"),
    ("lspServers", "LSP servers"),
    ("hooks", "hooks"),
    ("commands", "commands"),
    ("agents", "agents"),
    ("skills", "skills"),
    ("outputStyles", "output styles"),
    ("experimental", "other parts"),
];

fn inline(row: &Value) -> serde_json::Map<String, Value> {
    let none = |value: &Value| match value {
        Value::Null => true,
        Value::Array(all) => all.is_empty(),
        Value::Object(all) => all.is_empty(),
        _ => false,
    };
    let sets = INLINE.iter().filter(|(key, _)| !none(&row[key]));
    sets.map(|(key, _)| ((*key).into(), row[key].clone()))
        .collect()
}

/// Claude Code reads what the marketplace sets only once the plugin is installed. For an installed
/// one it takes what the marketplace says now, so there is nothing older to compare it with.
fn from_market(plugin: &Plugin, folder: Option<&Path>, again: bool, details: &mut Details) {
    let sets = INLINE
        .iter()
        .filter(|(key, _)| plugin.inline.contains_key(*key));
    let names: Vec<_> = sets.map(|(_, name)| *name).collect();
    if names.is_empty() {
        return;
    }
    details.gaps.push(format!(
        "Its marketplace also sets {} for it, which {}.",
        names.join(", "),
        if again {
            "could not be compared"
        } else {
            "may not be listed here"
        }
    ));
    for key in ["mcpServers", "lspServers"] {
        if let Some(value) = plugin.inline.get(key) {
            // What cannot be read is in the gap already.
            _ = add_servers(value, key, folder, &mut details.servers);
        }
    }
}

/// `Skills` inside a line, and `MCP servers` as it is.
fn lower(kind: &str) -> String {
    let mut all = kind.chars();
    match (all.next(), all.clone().next()) {
        (Some(first), Some(next)) if next.is_lowercase() => {
            first.to_lowercase().chain(all).collect()
        }
        _ => kind.into(),
    }
}

pub(super) fn details(
    info: &Installation,
    plugin: &Plugin,
    cancel: &AtomicBool,
) -> Result<Details> {
    let files = source::Files::new()?;
    look(info, plugin, plugin.state.is_some(), &files, cancel)
}

/// `again` if the plugin is there already. Then Claude Code brings only what it cannot do without.
pub(super) fn look(
    info: &Installation,
    plugin: &Plugin,
    again: bool,
    files: &source::Files,
    cancel: &AtomicBool,
) -> Result<Details> {
    let cli = Cli::new(Provider::Claude, info)?;
    let mut cmd = cli.command();
    let (mut marks, mut gaps) = (vec![], vec![]);
    let folder;
    if plugin.state.is_some() {
        folder = plugin.folder.clone();
        cmd.args(["plugin", "details", &plugin.id]);
    } else {
        let note = match &plugin.source {
            Source::Git { .. } | Source::Folder(_) => "",
            Source::Command(_) => "Its parts are known only after its command has installed it.",
            _ => "Its parts are known only after the installation.",
        };
        marks.push((plugin.id.clone(), mark(plugin)?));
        if !note.is_empty() {
            return Ok(Details {
                note: note.into(),
                needs: if again {
                    plugin.along.needs.clone()
                } else {
                    plugin.along.all().cloned().collect()
                },
                gaps: plugin.along.gaps(plugin.name()).collect(),
                marks,
                ..Default::default()
            });
        }
        let dir = files_of(plugin, files, &mut gaps, cancel)?;
        let name = manifest(&dir)
            .and_then(|manifest| manifest["name"].as_str().map(str::to_owned))
            .filter(|name| valid_name(name))
            .unwrap_or_else(|| plugin.name().into());
        cmd.arg("--plugin-dir").arg(&dir);
        cmd.args(["plugin", "details", &name]);
        folder = Some(dir);
    }
    let bytes = process::read_output(
        &mut cmd,
        60,
        1024 * 1024,
        std::process::Stdio::null(),
        cancel,
    )
    .context("Claude Code could not list what the plugin adds")?;
    let mut details = parts(&String::from_utf8_lossy(&bytes));
    details.marks = marks;
    details.gaps.extend(gaps);
    if let Some(folder) = &folder {
        details.servers = servers_in(folder, &mut details.gaps);
    }
    from_market(plugin, folder.as_deref(), again, &mut details);
    let wanted = named(plugin, folder.as_deref(), again, &mut details.gaps);
    if !wanted.is_empty() {
        needed(&cli, info, plugin, wanted, files, cancel, &mut details)?;
    }
    Ok(details)
}

/// What a plugin names itself and what its marketplace names for it.
fn named(
    plugin: &Plugin,
    folder: Option<&Path>,
    again: bool,
    gaps: &mut Vec<String>,
) -> Vec<String> {
    let mut along = plugin.along.clone();
    // Claude Code looks into the root only if the usual place is empty.
    let there = |name: &&str| folder.is_some_and(|f| f.join(name).symlink_metadata().is_ok());
    if let (Some(folder), Some(name)) = (folder, [MANIFEST, IN_ROOT].into_iter().find(there)) {
        let usual = name == MANIFEST;
        if usual {
            // Then only this file counts for what the plugin can do without.
            along.options.clear();
        }
        let file = source::small(&folder.join(name), 1024 * 1024);
        match file.and_then(|bytes| read(&bytes).ok()) {
            Some(mut manifest) => {
                if !usual {
                    // From the root it takes only what the plugin needs.
                    manifest = json!({"dependencies": manifest["dependencies"]});
                }
                let own = self::along(&manifest, plugin.marketplace());
                along.needs.extend(own.needs);
                along.options.extend(own.options);
                along.unread.extend(own.unread);
            }
            None => along.unread.push(name.into()),
        }
    }
    gaps.extend(along.gaps(plugin.name()));
    if again {
        // Turning it on again or updating it does not bring back what the user removed.
        along.options.clear();
    }
    along.all().cloned().collect()
}

/// Follow what a plugin brings along, as Claude Code installs and turns on all of it.
/// Its own report does not say so.
fn needed(
    cli: &Cli,
    info: &Installation,
    plugin: &Plugin,
    wanted: Vec<String>,
    files: &source::Files,
    cancel: &AtomicBool,
    details: &mut Details,
) -> Result<()> {
    let here = installed(info, cancel)?;
    let offered = offered(cli, cancel)?;
    let mut wanted: std::collections::VecDeque<_> = wanted.into();
    while let Some(id) = wanted.pop_front() {
        if id == plugin.id || details.needs.contains(&id) {
            continue;
        }
        if details.needs.len() == MOST_NEEDED {
            details
                .gaps
                .push("It brings more plugins than listed here.".into());
            break;
        }
        details.needs.push(id.clone());
        let entry = offered.iter().find(|other| other.id == id);
        let there = here.iter().find(|other| other.id == id);
        let (folder, entry) = match (there, entry) {
            (Some(there), entry) => {
                let along = entry.map(|entry| entry.along.clone()).unwrap_or_default();
                let known = Plugin {
                    along,
                    ..there.clone()
                };
                (there.folder.clone().context("not known"), known)
            }
            (None, Some(entry)) => {
                details.marks.push((id.clone(), mark(entry)?));
                (
                    files_of(entry, files, &mut details.gaps, cancel),
                    entry.clone(),
                )
            }
            (None, None) => {
                details
                    .gaps
                    .push(format!("It needs {id}, which is not in your marketplaces."));
                continue;
            }
        };
        ensure!(!cancel.load(Acquire), "Cancelled");
        if folder.is_err() {
            details
                .gaps
                .push(format!("What {id} brings could not be read."));
        }
        let again = entry.state.is_some();
        wanted.extend(named(
            &entry,
            folder.ok().as_deref(),
            again,
            &mut details.gaps,
        ));
    }
    Ok(())
}

/// The files of a plugin that is not installed.
pub(super) fn files_of(
    plugin: &Plugin,
    files: &source::Files,
    gaps: &mut Vec<String>,
    cancel: &AtomicBool,
) -> Result<PathBuf> {
    match &plugin.source {
        Source::Folder(path) => Ok(path.clone()),
        Source::Git { url, path, commit } => {
            let dir = files.fetch(plugin.name(), (url, path, commit), cancel)?;
            // Git leaves the folder of a submodule empty, and makes no other one that is.
            if source::submodule(&dir) {
                let name = plugin.name();
                gaps.push(format!("initd did not look into a submodule of {name}."));
            }
            Ok(dir)
        }
        _ => bail!("Its files cannot be read before you install it"),
    }
}

/// What the marketplace offers under this name now. A commit says it all, and a folder can change
/// under the same name.
fn mark(plugin: &Plugin) -> Result<String> {
    let files = match &plugin.source {
        Source::Folder(path) if path.is_dir() => source::digest(path)?,
        _ => None,
    };
    let Plugin {
        source,
        along,
        inline,
        ..
    } = plugin;
    Ok(format!("{source:?} {along:?} {inline:?} {files:?}"))
}

pub(super) fn again(
    info: &Installation,
    review: &Review,
) -> Result<(Plugin, Vec<(String, String)>)> {
    let offered = catalogue(info)?;
    let find = |id: &str| {
        let plugin = offered.iter().find(|plugin| plugin.id == id);
        plugin.with_context(|| format!("The marketplace no longer offers {id}"))
    };
    let marks = review.marks.iter();
    let marks = marks.map(|(id, _)| Ok((id.clone(), mark(find(id)?)?)));
    Ok((
        find(&review.plugin.id)?.clone(),
        marks.collect::<Result<_>>()?,
    ))
}

const MANIFEST: &str = ".claude-plugin/plugin.json";
const IN_ROOT: &str = "plugin.json";

fn manifest(dir: &Path) -> Option<Value> {
    read(&source::small(&dir.join(MANIFEST), 1024 * 1024)?).ok()
}

/// Read the report that `claude plugin details` prints for people.
fn parts(report: &str) -> Details {
    let mut details = Details::default();
    let mut heading = "";
    let mut always = String::new();
    let mut uses = vec![];
    let mut permissions = false;
    let mut odd = false;
    for line in report.lines() {
        let inner = line.trim();
        if inner.is_empty() {
            continue;
        }
        if !line.starts_with(' ') {
            heading = inner;
            permissions |= heading == "Permissions";
            continue;
        }
        if let Some(about) = inner.strip_prefix("Description: ") {
            details.about = clean(about, 2000);
        } else if heading == "Component inventory" {
            match part(inner) {
                Some(part) => details.parts.push(part),
                None => odd = true,
            }
        } else if heading == "Permissions" && inner != "Nothing pre-approved" {
            details.permissions.push(clean(inner, MOST_SHOWN));
            details.lines.push(inner.into());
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
    if details.parts.is_empty() {
        details.note =
            "What it adds is not known. initd cannot read the answer of this Claude Code.".into();
    } else if odd {
        details
            .gaps
            .push("Part of what it adds could not be read.".into());
    }
    if !permissions && details.note.is_empty() {
        details
            .gaps
            .push("Claude Code did not say what it runs or may use.".into());
    }
    if !always.is_empty() {
        details.cost = Some((clean(&always.replace(" tok", " tokens"), 40), uses));
    }
    details
}

/// A row such as `Hooks (1)  Stop  (harness-only)`.
fn part(row: &str) -> Option<Part> {
    let (kind, rest) = row.split_once(" (")?;
    let (count, names) = rest.split_once(')')?;
    // A remark follows the names after two spaces.
    let names = names.trim_start().split("  (").next().unwrap_or_default();
    Some(Part {
        kind: clean(kind, 40),
        count: count.parse().ok()?,
        names: names
            .split(", ")
            .filter(|name| !name.is_empty())
            .map(|name| clean(name, 100))
            .collect(),
    })
}

pub(super) fn change(
    info: &Installation,
    plugin: &Plugin,
    change: Change,
    accept: Option<&str>,
) -> Result<Outcome> {
    let cli = Cli::new(Provider::Claude, info)?;
    let mut cmd = cli.command();
    let fetches = matches!(change, Change::Install | Change::Update);
    cmd.arg("plugin")
        .arg(match change {
            Change::Install => "install",
            Change::Remove => "uninstall",
            Change::TurnOn => "enable",
            Change::TurnOff => "disable",
            Change::Update => "update",
        })
        .args([&plugin.id, "--scope", "user", "--json"]);
    if let Some(hash) = accept {
        ensure!(
            fetches && hash.chars().all(|c| c.is_ascii_hexdigit()),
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
        let mut note = if unset > 0 {
            format!(
                "It has {} to fill in first. Run claude plugin configure {} in a terminal.",
                crate::model::count(unset as usize, "setting"),
                plugin.id
            )
        } else {
            String::new()
        };
        if answer["updateOutcome"] == "up_to_date" {
            note = "Nothing new.".into();
        }
        // Such as `1 auto-installed dependency no longer needed: a. Run …`
        let left = text(&answer, "message").split_once("no longer needed: ");
        if let Some((names, _)) = left.and_then(|(_, rest)| rest.split_once(". ")) {
            note = format!("Still installed: {}.", clean(names, 400));
        }
        return Ok(Outcome::Done {
            note,
            apps: vec![],
            also: vec![],
        });
    }
    let shown = &answer["shownCommand"];
    if fetches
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
        assert!(details.gaps.is_empty() && details.note.is_empty());
    }

    #[test]
    fn what_the_report_leaves_out_is_not_passed_off_as_nothing() {
        for strange in ["Something new", "", "Component inventory\n  Skills: 2\n"] {
            assert!(parts(strange).note.contains("not known"), "{strange}");
        }
        let silent = parts("Component inventory\n  Hooks (1)  Stop\n");
        assert!(silent.gaps[0].contains("did not say what it runs"));
        let odd = parts(
            "Component inventory\n  Skills (0)\n  Daemons: all\n\nPermissions\n  Nothing pre-approved\n",
        );
        assert_eq!(odd.gaps, ["Part of what it adds could not be read."]);
    }

    #[test]
    fn half_an_emoji_does_not_cost_the_list() {
        let list = read(br#"[{"id":"a@m","summary":"x \ud83d y"},{"id":"b@m"}]"#).unwrap();
        assert_eq!(rows(list.as_array().unwrap()).len(), 2);
    }

    #[test]
    fn a_source_cannot_write_its_own_line() {
        let row = |path: &str| json!({"source":"git-subdir","url":"https://github.com/a/b","path":path,"sha":"0"});
        assert!(matches!(
            source(&row("plugins/a"), None),
            Source::Git { .. }
        ));
        let fake = "a\n\nVerified by Anthropic";
        assert_eq!(source(&row(fake), None), Source::Unknown);
        assert_eq!(source(&json!(fake), Some(Path::new("/m"))), Source::Unknown);
    }

    #[test]
    fn needed_plugins_are_found_in_every_form() {
        let found = along(
            &json!({
                "dependencies": ["a", "b@other", {"name":"c","version":"^1"},
                    {"name":"d","marketplace":"o"}, "e@^1.0.0", "f@other@^1.0.0 || ^2", "a"],
                "optionalDependencies": ["g@^3"]
            }),
            "m",
        );
        let needs = ["a@m", "b@other", "c@m", "d@o", "e@m", "f@other"];
        assert_eq!(found.needs, needs);
        assert_eq!(found.options, ["g@m"]);
        assert!(found.unread.is_empty());
        // Silence about the rest would look like there is nothing.
        for odd in [
            json!(["a", "x@~1"]),
            json!(["a", "--x"]),
            json!(["a", 3]),
            json!(["a", {"plugin":"x"}]),
            json!(["a", ["x"]]),
            json!(["a", ""]),
        ] {
            for key in ["dependencies", "optionalDependencies"] {
                let found = along(&json!({ key: odd }), "m");
                assert!(found.all().eq(["a@m"]) && found.unread.len() == 1, "{odd}");
            }
        }
        for odd in [json!("a"), json!({"a":"^1"}), json!(3)] {
            let found = along(&json!({"dependencies": odd}), "m");
            assert!(found.all().next().is_none() && found.unread.len() == 1);
        }
        let many = along(&json!({"dependencies": vec![3; 1000]}), "m");
        assert_eq!(many.unread.len(), 3);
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
