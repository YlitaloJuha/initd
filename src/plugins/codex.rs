//! Codex answers through its app-server. Its catalogue is one line of more than 200 MB, mostly
//! keywords, so that line is read as a stream and only a few short fields stay.
use super::*;
use crate::{
    process::Pipe,
    provider::codex::{SERVER, init, query, request},
};
use serde_json::{Value, json};
use std::{
    io::{BufRead, Read},
    time::{Duration, Instant},
};

/// Far above today's size, and still an end for an answer that never stops.
const LARGEST: u64 = 2 * 1024 * 1024 * 1024;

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
    marketplaces: Vec<Market>,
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
    #[serde(default)]
    installed: bool,
    #[serde(default)]
    enabled: bool,
    version: Option<String>,
    local_version: Option<String>,
    install_policy: Option<String>,
    availability: Option<String>,
    disabled_reason: Option<String>,
    source: Option<Origin>,
    interface: Option<Interface>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Origin {
    r#type: String,
    path: Option<String>,
    url: Option<String>,
    sha: Option<String>,
    package: Option<String>,
}
#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Interface {
    display_name: Option<String>,
    short_description: Option<String>,
    developer_name: Option<String>,
    website_url: Option<String>,
}

fn plugins(list: Listing) -> Vec<Plugin> {
    let featured: HashMap<_, _> = list.featured_plugin_ids.iter().zip(0u32..).collect();
    let mut plugins = vec![];
    let mut place = featured.len() as u32;
    for market in list.marketplaces {
        for row in market.plugins {
            if !valid_id(&row.id) {
                continue;
            }
            let shown = row.interface.unwrap_or_default();
            let text = |value: Option<String>, max| clean(&value.unwrap_or_default(), max);
            place += 1;
            plugins.push(Plugin {
                title: text(shown.display_name, 80),
                about: text(shown.short_description, 300),
                publisher: text(shown.developer_name, 80),
                website: shown.website_url.and_then(|a| page(&a)).unwrap_or_default(),
                version: text(row.local_version.or(row.version), 40),
                source: row.source.map(origin).unwrap_or_default(),
                market: market.path.clone(),
                refused: refused(
                    row.install_policy.as_deref(),
                    row.availability.as_deref(),
                    row.disabled_reason.as_deref(),
                )
                .into(),
                place: featured.get(&row.id).copied().unwrap_or(place),
                state: row.installed.then_some(State {
                    enabled: row.enabled,
                    ..Default::default()
                }),
                id: row.id,
                ..Default::default()
            });
        }
    }
    plugins
}

fn origin(source: Origin) -> Source {
    match source.r#type.as_str() {
        "remote" => Source::Remote,
        "local" => Source::Folder(source.path.unwrap_or_default().into()),
        "git" => match source.url.as_deref().and_then(page) {
            Some(url) => Source::Git {
                url,
                path: clean(&source.path.unwrap_or_default(), 200),
                commit: clean(&source.sha.unwrap_or_default(), 64),
            },
            None => Source::Unknown,
        },
        "npm" => Source::Package(clean(&source.package.unwrap_or_default(), 200)),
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
    let mut plugins = plugins(list);
    plugins.retain(|plugin| plugin.state.is_some());
    Ok(plugins)
}

pub(super) fn installed(info: &Installation) -> Result<Vec<Plugin>> {
    let cli = Cli::new(Provider::Codex, info)?;
    installed_of(query(&cli.exe, 60, "plugin/installed", json!({}))?)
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
        &AtomicBool::new(false),
        |out| Some(frame(out)),
        |frame| match frame {
            Ok(Frame { error, .. }) if error["message"].is_string() => {
                answer = Some(Err(anyhow::anyhow!(said(
                    error["message"].as_str().unwrap_or_default()
                ))));
                false
            }
            Ok(frame) if frame.id == 2 => {
                answer = Some(Ok(plugins(frame.result.unwrap_or_default())));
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

/// Which plugin, as `plugin/read` and `plugin/install` ask for it.
fn named(plugin: &Plugin) -> Value {
    match &plugin.market {
        Some(path) => json!({"pluginName":plugin.name(),"marketplacePath":path}),
        None => json!({
            "pluginName":plugin.name(),"remoteMarketplaceName":plugin.marketplace()
        }),
    }
}

pub(super) fn details(info: &Installation, plugin: &Plugin) -> Result<Details> {
    let cli = Cli::new(Provider::Codex, info)?;
    let answer = query(&cli.exe, 60, "plugin/read", named(plugin))?;
    Ok(parts(&answer["plugin"]))
}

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
    let parts = [
        ("Skills", names("skills", &own)),
        ("Hooks", names("hooks", &event)),
        ("MCP servers", names("mcpServers", &plain)),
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
        ..Default::default()
    }
}

pub(super) fn change(info: &Installation, plugin: &Plugin, change: Change) -> Result<Outcome> {
    let cli = Cli::new(Provider::Codex, info)?;
    let mut apps = vec![];
    match change {
        Change::Install => {
            let answer = query(&cli.exe, 600, "plugin/install", named(plugin))?;
            let rows = answer["appsNeedingAuth"].as_array().into_iter().flatten();
            apps.extend(rows.filter_map(|app| {
                let name = clean(app["name"].as_str()?, 80);
                Some((name, page(app["installUrl"].as_str()?)?))
            }));
        }
        Change::Remove => {
            query(
                &cli.exe,
                120,
                "plugin/uninstall",
                json!({"pluginId":plugin.id}),
            )?;
        }
        Change::TurnOn | Change::TurnOff => {
            // Codex has no command for this. Its own app writes the same setting.
            let setting = json!({
                "keyPath":format!("plugins.\"{}\".enabled", plugin.id),
                "value":change == Change::TurnOn,
                "mergeStrategy":"upsert"
            });
            query(&cli.exe, 60, "config/value/write", setting)?;
        }
    }
    Ok(Outcome::Done {
        note: String::new(),
        apps,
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
    let rows: Vec<Value> =
        serde_json::from_slice(&bytes).context("Codex sent a list that initd cannot read")?;
    let waiting = |row: &&Value| row["auth_status"] == "not_logged_in" && row["enabled"] != false;
    Ok(rows
        .iter()
        .filter(waiting)
        .filter_map(|row| {
            Some(Server {
                name: row["name"].as_str()?.into(),
                plugin: None,
            })
        })
        .collect())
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
            "{{\"method\":\"skills/changed\",\"params\":{{}}}}\n{{\"id\":2,\"result\":{{\"featuredPluginIds\":[\"b@m\"],\"marketplaces\":[{{\"name\":\"m\",\"path\":null,\"plugins\":[{{\"id\":\"a@m\",\"interface\":null,\"keywords\":[{words}\"\\ud83d\"]}},{{\"id\":\"b@m\",\"installPolicy\":\"NOT_AVAILABLE\",\"disabledReason\":\"plan_not_eligible\",\"source\":{{\"type\":\"remote\"}},\"interface\":{{\"displayName\":\"B\\n\\u202e!\",\"websiteUrl\":\"javascript:x\"}}}},{{\"id\":\"--flag@m\"}}]}}]}}}}\n"
        );
        let mut out = std::io::BufReader::with_capacity(64, text.as_bytes());
        assert!(frame(&mut out).unwrap().id.is_null());
        let answer = frame(&mut out).unwrap();
        assert_eq!(answer.id, 2);
        let found = plugins(answer.result.unwrap());
        assert_eq!(found.len(), 2);
        assert_eq!((found[0].title(), found[0].place), ("a", 2));
        let b = &found[1];
        assert_eq!((b.title(), b.place, b.website.as_str()), ("B !", 0, ""));
        assert_eq!(b.refused, "Your plan does not include it.");
        assert_eq!(b.source, Source::Remote);
        assert!(frame(&mut out).is_err());
    }
}
