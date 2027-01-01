//! Codex answers through its app-server. Its catalogue is one line of more than 200 MB, mostly
//! keywords, so that line is read as a stream and only a few short fields stay.
use super::*;
use crate::{
    process::Pipe,
    provider::codex::{SERVER, ask, init, request},
};
use serde_json::{Value, json};
use std::{
    io::{BufRead, Read},
    time::{Duration, Instant},
};

/// One question. An error keeps its reason, as `said` leaves out what is private.
fn query(
    cli: &Cli,
    seconds: u64,
    method: &str,
    params: Value,
    cancel: &AtomicBool,
) -> Result<Value> {
    ask(&cli.exe, seconds, method, params, cancel, said)
}

/// Far above today's size, and still an end for an answer that never stops.
const LARGEST: u64 = 2 * 1024 * 1024 * 1024;

/// Text that may hold half an emoji, which one author must not break the whole list with.
struct Text(String);
impl<'de> Deserialize<'de> for Text {
    fn deserialize<D: serde::Deserializer<'de>>(from: D) -> std::result::Result<Self, D::Error> {
        struct Any;
        impl serde::de::Visitor<'_> for Any {
            type Value = Text;
            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("text")
            }
            fn visit_str<E>(self, text: &str) -> std::result::Result<Text, E> {
                Ok(Text(text.into()))
            }
            fn visit_bytes<E>(self, bytes: &[u8]) -> std::result::Result<Text, E> {
                // The half takes three bytes, and each would become a mark of its own.
                let text = String::from_utf8_lossy(bytes);
                Ok(Text(text.replace("\u{fffd}\u{fffd}\u{fffd}", "\u{fffd}")))
            }
        }
        from.deserialize_bytes(Any)
    }
}

#[derive(Deserialize)]
struct Frame {
    #[serde(default)]
    id: Value,
    result: Option<Listing>,
    #[serde(default)]
    error: Value,
}
#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Listing {
    // The initialize reply does not have this field. A plugin reply must.
    marketplaces: Option<Vec<Market>>,
    marketplace_load_errors: Vec<serde::de::IgnoredAny>,
    featured_plugin_ids: Vec<String>,
}
#[derive(Deserialize)]
struct Market {
    path: Option<PathBuf>,
    #[serde(default)]
    plugins: Vec<Summary>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Summary {
    id: String,
    remote_plugin_id: Option<Text>,
    #[serde(default)]
    installed: bool,
    #[serde(default)]
    enabled: bool,
    version: Option<Text>,
    local_version: Option<Text>,
    install_policy: Option<Text>,
    availability: Option<Text>,
    disabled_reason: Option<Text>,
    source: Option<Origin>,
    interface: Option<Interface>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Origin {
    r#type: String,
    path: Option<Text>,
    url: Option<Text>,
    sha: Option<Text>,
    package: Option<Text>,
}
#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Interface {
    display_name: Option<Text>,
    short_description: Option<Text>,
    developer_name: Option<Text>,
    website_url: Option<Text>,
}

fn text(value: Option<Text>, max: usize) -> String {
    clean(&value.map(|text| text.0).unwrap_or_default(), max)
}

fn plugins(list: Listing) -> Result<Vec<Plugin>> {
    let markets = list
        .marketplaces
        .context("Codex did not return its plugin marketplaces")?;
    let featured: HashMap<_, _> = list.featured_plugin_ids.iter().zip(0u32..).collect();
    let mut plugins = vec![];
    let mut place = featured.len() as u32;
    let mut known = std::collections::HashSet::new();
    for market in markets {
        for row in market.plugins {
            // Codex lists a few of them twice.
            if !valid_id(&row.id) || !known.insert(row.id.clone()) {
                continue;
            }
            place += 1;
            let place = featured.get(&row.id).copied().unwrap_or(place);
            plugins.push(Plugin {
                market: market.path.clone(),
                place,
                ..entry(row)
            });
        }
    }
    // An empty list is normal with no marketplaces configured. A failed
    // lookup must not publish that answer over the last saved catalogue.
    ensure!(
        !plugins.is_empty() || list.marketplace_load_errors.is_empty(),
        "Codex could not load its plugin marketplaces"
    );
    Ok(plugins)
}

fn entry(row: Summary) -> Plugin {
    let shown = row.interface.unwrap_or_default();
    let word = |value: &Option<Text>| value.as_ref().map(|text| text.0.clone());
    Plugin {
        title: text(shown.display_name, 80),
        about: text(shown.short_description, 300),
        publisher: text(shown.developer_name, 80),
        website: shown
            .website_url
            .and_then(|a| page(&a.0))
            .unwrap_or_default(),
        version: text(row.local_version.or(row.version), 40),
        source: row.source.map(origin).unwrap_or_default(),
        refused: refused(
            word(&row.install_policy).as_deref(),
            word(&row.availability).as_deref(),
            word(&row.disabled_reason).as_deref(),
        )
        .into(),
        state: row.installed.then_some(State {
            enabled: row.enabled,
            ..Default::default()
        }),
        remote: word(&row.remote_plugin_id).filter(|id| valid_remote(id)),
        id: row.id,
        ..Default::default()
    }
}

/// Such as `plugin_asdk_app_1f` or `plugins~Plugin_1f`.
fn valid_remote(id: &str) -> bool {
    valid_name(&id.replacen('~', "_", 1))
}

fn origin(source: Origin) -> Source {
    let path = source.path.map(|path| path.0).unwrap_or_default();
    match source.r#type.as_str() {
        "remote" => Source::Remote,
        "local" => Source::Folder(path.into()),
        "git" => match source.url.and_then(|url| page(&url.0)) {
            Some(url) => Source::Git {
                url,
                path: clean(&path, 200),
                commit: text(source.sha, 64),
            },
            None => Source::Unknown,
        },
        "npm" => Source::Package(text(source.package, 200)),
        _ => Source::Unknown,
    }
}

fn refused(policy: Option<&str>, available: Option<&str>, reason: Option<&str>) -> &'static str {
    if policy != Some("NOT_AVAILABLE") && available != Some("DISABLED_BY_ADMIN") {
        return "";
    }
    match reason {
        Some("disabled_by_admin") => "Your organization turned it off.",
        Some("plan_not_eligible") => "Your plan does not include it.",
        Some("required_app_unavailable") => "An app that it needs is not available to you.",
        _ => "It is not available to you.",
    }
}

fn installed_of(list: Value) -> Result<Vec<Plugin>> {
    let list = serde_json::from_value(list).context("Codex sent a list that initd cannot read")?;
    let mut plugins = plugins(list)?;
    plugins.retain(|plugin| plugin.state.is_some());
    Ok(plugins)
}

pub(super) fn installed(info: &Installation) -> Result<Vec<Plugin>> {
    let cli = Cli::new(Provider::Codex, info)?;
    let list = query(&cli, 60, "plugin/installed", json!({}), &NEVER)?;
    installed_of(list)
}

pub(super) fn catalogue(info: &Installation) -> Result<Vec<Plugin>> {
    let cli = Cli::new(Provider::Codex, info)?;
    let questions = [
        init(),
        json!({"method":"initialized"}),
        request(2, "plugin/list", json!({})),
    ];
    let mut answer = None;
    process::ask(
        cli.command().args(SERVER),
        &questions,
        Instant::now() + Duration::from_secs(600),
        &NEVER,
        |out| Some(frame(out)),
        |frame| match frame {
            Ok(Frame { error, .. }) if error["message"].is_string() => {
                answer = Some(Err(anyhow::anyhow!(said(
                    error["message"].as_str().unwrap_or_default()
                ))));
                false
            }
            Ok(frame) if frame.id == 2 => {
                answer = Some(
                    frame
                        .result
                        .context("Codex did not return its plugin catalogue")
                        .and_then(plugins),
                );
                false
            }
            Ok(_) => true,
            Err(e) => {
                answer = Some(Err(e));
                false
            }
        },
    )?;
    let mut plugins = answer.context("Codex closed before it sent its plugins")??;
    // What is installed is asked for separately and more often.
    plugins.iter_mut().for_each(|plugin| plugin.state = None);
    Ok(plugins)
}

fn frame(out: &mut dyn BufRead) -> Result<Frame> {
    let mut json = serde_json::Deserializer::from_reader(out.take(LARGEST));
    Frame::deserialize(&mut json).map_err(|e| {
        anyhow::anyhow!(
            "Codex sent a list that initd cannot read ({:?})",
            e.classify()
        )
    })
}

/// Which plugin, as `plugin/read` and `plugin/install` ask for it. What they call a name is the
/// remote id where there is one. The service does not know every plugin by its name, and two can
/// share one.
fn named(plugin: &Plugin) -> Value {
    match &plugin.market {
        Some(path) => json!({"pluginName":plugin.name(),"marketplacePath":path}),
        None => json!({
            "pluginName":plugin.remote.as_deref().unwrap_or(plugin.name()),
            "remoteMarketplaceName":plugin.marketplace()
        }),
    }
}

pub(super) fn details(
    info: &Installation,
    plugin: &Plugin,
    cancel: &AtomicBool,
) -> Result<Details> {
    Ok(look(info, plugin, cancel)?.1)
}

pub(super) fn again(
    info: &Installation,
    review: &Review,
) -> Result<(Plugin, Vec<(String, String)>)> {
    let (now, details) = look(info, &review.plugin, &NEVER)?;
    // Without the details from before there is nothing to compare them with.
    let marks = if review.marks.is_empty() {
        vec![]
    } else {
        details.marks
    };
    Ok((now, marks))
}

fn look(info: &Installation, plugin: &Plugin, cancel: &AtomicBool) -> Result<(Plugin, Details)> {
    let cli = Cli::new(Provider::Codex, info)?;
    let answer = query(&cli, 60, "plugin/read", named(plugin), cancel)?;
    let summary = Summary::deserialize(&answer["plugin"]["summary"])
        .context("Codex sent details that initd cannot read")?;
    let now = Plugin {
        market: plugin.market.clone(),
        place: plugin.place,
        ..entry(summary)
    };
    ensure!(
        now.id == plugin.id && (plugin.remote.is_none() || now.remote == plugin.remote),
        "Codex answered for another plugin"
    );
    let mut details = parts(&answer["plugin"]);
    if plugin.state.is_none() {
        let mark = format!("{:?} {} {:?}", now.source, now.version, details.parts);
        details.marks.push((now.id.clone(), mark));
    }
    Ok((now, details))
}

const SERVERS: &str = "MCP servers";

fn parts(plugin: &Value) -> Details {
    let shown = &plugin["summary"]["interface"];
    let names = |key: &str, name: &dyn Fn(&Value) -> Option<String>| -> Vec<String> {
        let rows = plugin[key].as_array().into_iter().flatten();
        rows.filter_map(name).map(|n| clean(&n, 100)).collect()
    };
    let plain = |row: &Value| row.as_str().map(str::to_owned);
    let own = |row: &Value| {
        let name = row["name"].as_str()?;
        Some(name.rsplit(':').next().unwrap_or(name).to_owned())
    };
    let event = |row: &Value| {
        let mut name = row["eventName"].as_str()?.chars();
        Some(name.next()?.to_uppercase().chain(name).collect())
    };
    // Silence is not the same as nothing.
    let gaps = [
        ("skills", "Codex did not say which skills it adds."),
        ("hooks", "Codex did not say which hooks it adds."),
        ("mcpServers", "Codex did not say which MCP servers it adds."),
    ]
    .into_iter()
    .filter(|(key, _)| !plugin[key].is_array())
    .map(|(_, gap)| gap.into())
    .collect();
    let parts = [
        ("Skills", names("skills", &own)),
        ("Hooks", names("hooks", &event)),
        (SERVERS, names("mcpServers", &plain)),
        ("Apps", names("apps", &own)),
        ("Scheduled tasks", names("scheduledTasks", &own)),
    ]
    .map(|(kind, names)| Part {
        kind: kind.into(),
        count: names.len(),
        names,
    });
    let about = [&shown["longDescription"], &plugin["description"]]
        .into_iter()
        .find_map(Value::as_str)
        .unwrap_or_default();
    let links = [
        ("Website", "websiteUrl"),
        ("Privacy", "privacyPolicyUrl"),
        ("Terms", "termsOfServiceUrl"),
    ]
    .into_iter()
    .filter_map(|(name, key)| Some((name, page(shown[key].as_str()?)?)))
    .collect();
    Details {
        about: clean(about, 2000),
        parts: parts.into(),
        links,
        gaps,
        ..Default::default()
    }
}

pub(super) fn change(info: &Installation, plugin: &Plugin, change: Change) -> Result<Outcome> {
    let cli = Cli::new(Provider::Codex, info)?;
    let mut apps = vec![];
    match change {
        Change::Install => {
            let answer = query(&cli, 600, "plugin/install", named(plugin), &NEVER)?;
            let rows = answer["appsNeedingAuth"].as_array().into_iter().flatten();
            apps.extend(rows.filter_map(|app| {
                let name = clean(app["name"].as_str()?, 80);
                Some((name, page(app["installUrl"].as_str()?)?))
            }));
        }
        Change::Remove => {
            // By name it says that all went well and leaves a remote one where it was.
            let id = plugin.remote.as_ref().unwrap_or(&plugin.id);
            let which = json!({"pluginId":id});
            query(&cli, 120, "plugin/uninstall", which, &NEVER)?;
        }
        Change::Update => bail!("Codex has no command to update one plugin"),
        Change::TurnOn | Change::TurnOff => {
            // Codex has no command for this. Its own app writes the same setting.
            let setting = json!({
                "keyPath":format!("plugins.\"{}\".enabled", plugin.id),
                "value":change == Change::TurnOn,
                "mergeStrategy":"upsert"
            });
            query(&cli, 60, "config/value/write", setting, &NEVER)?;
        }
    }
    Ok(Outcome::Done {
        note: String::new(),
        apps,
        also: vec![],
    })
}

/// The command reads the settings and starts no server, unlike `mcpServerStatus/list`.
pub(super) fn servers(info: &Installation) -> Result<Vec<Server>> {
    let cli = Cli::new(Provider::Codex, info)?;
    let bytes = process::output(
        cli.command().args(["mcp", "list", "--json"]),
        120,
        4 * 1024 * 1024,
    )
    .context("Codex could not list its MCP servers")?;
    let rows: Vec<Value> = serde_json::from_slice(&process::whole_escapes(&bytes))
        .context("Codex sent a list that initd cannot read")?;
    let waiting = |row: &&Value| row["auth_status"] == "not_logged_in" && row["enabled"] != false;
    let names: Vec<_> = rows
        .iter()
        .filter(waiting)
        .filter_map(|row| row["name"].as_str())
        .collect();
    let here = if names.is_empty() {
        vec![]
    } else {
        installed(info).unwrap_or_default()
    };
    // The list does not say which plugin brings a server. One with the same name is likely, and
    // its details settle it.
    let brings = |name: &str| {
        let plugin = here.iter().find(|p| p.name().eq_ignore_ascii_case(name))?;
        let details = details(info, plugin, &NEVER).ok()?;
        let mut parts = details.parts.iter();
        let found = parts.any(|part| part.kind == SERVERS && part.names.iter().any(|n| n == name));
        found.then(|| plugin.name().to_owned())
    };
    let server = |name: &&str| Server {
        name: (*name).into(),
        plugin: brings(name),
    };
    Ok(names.iter().map(server).collect())
}

pub(super) fn sign_in(
    info: &Installation,
    server: &str,
    cancel: &AtomicBool,
    link: impl Fn(String),
) -> Result<()> {
    use std::sync::atomic::Ordering::Acquire;
    const SECONDS: u64 = 600;
    let cli = Cli::new(Provider::Codex, info)?;
    let mut pipe = Pipe::spawn(cli.command().args(SERVER))?;
    pipe.send_owned(init())?;
    let deadline = Some(Instant::now() + Duration::from_secs(SECONDS));
    loop {
        let message = pipe.next(deadline, || cancel.load(Acquire))?;
        if let Some(error) = message["error"]["message"].as_str() {
            bail!("{}", said(error))
        }
        if message["id"] == 1 {
            pipe.send_owned(json!({"method":"initialized"}))?;
            let login = json!({"name":server,"timeoutSecs":SECONDS});
            pipe.send_owned(request(2, "mcpServer/oauth/login", login))?;
        } else if message["id"] == 2 {
            link(sign_in_page(
                message["result"]["authorizationUrl"].as_str(),
            )?);
        } else if message["method"] == "mcpServer/oauthLogin/completed"
            && message["params"]["name"] == server
        {
            let end = &message["params"];
            ensure!(
                end["success"] == true,
                "{}",
                said(end["error"].as_str().unwrap_or_default())
            );
            return Ok(());
        }
    }
}

#[cfg(test)]
mod reading {
    use super::*;

    #[test]
    fn a_long_list_is_read_from_a_stream_with_missing_and_unknown_fields() {
        let words = "\"word\",".repeat(200_000);
        let text = format!(
            "{{\"method\":\"skills/changed\",\"params\":{{}}}}\n{{\"id\":2,\"result\":{{\"featuredPluginIds\":[\"b@m\"],\"marketplaces\":[{{\"name\":\"m\",\"path\":null,\"plugins\":[{{\"id\":\"a@m\",\"remotePluginId\":\"plugins~Plugin_1\",\"interface\":null,\"keywords\":[{words}\"\\ud83d\"]}},{{\"id\":\"b@m\",\"remotePluginId\":\"../b\",\"installPolicy\":\"NOT_AVAILABLE\",\"disabledReason\":\"plan_not_eligible\",\"source\":{{\"type\":\"remote\"}},\"interface\":{{\"displayName\":\"B\\n\\u202e!\\ud83d\",\"websiteUrl\":\"javascript:x\"}}}},{{\"id\":\"--flag@m\"}},{{\"id\":\"a@m\"}}]}}]}}}}\n"
        );
        let mut out = std::io::BufReader::with_capacity(64, text.as_bytes());
        assert!(frame(&mut out).unwrap().id.is_null());
        let answer = frame(&mut out).unwrap();
        assert_eq!(answer.id, 2);
        let found = plugins(answer.result.unwrap()).unwrap();
        assert_eq!(found.len(), 2);
        assert_eq!((found[0].title(), found[0].place), ("a", 2));
        assert_eq!(found[0].remote.as_deref(), Some("plugins~Plugin_1"));
        assert_eq!(found[1].remote, None);
        let b = &found[1];
        assert_eq!(
            (b.title(), b.place, b.website.as_str()),
            ("B !\u{fffd}", 0, "")
        );
        assert_eq!(b.refused, "Your plan does not include it.");
        assert_eq!(b.source, Source::Remote);
        assert!(frame(&mut out).is_err());
    }
}
