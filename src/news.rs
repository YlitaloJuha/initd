//! Optional release feeds. Never send a project name, file, chat, subscription
//! identifier or application preference to the feed hosts.
pub mod app_update;
use crate::{
    model::{Model, Provider},
    process,
};
use anyhow::{Context, Result, ensure};
use semver::Version;
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Item {
    pub provider: Provider,
    pub title: String,
    pub url: String,
    pub date: String,
    #[serde(default)]
    pub published: i64,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub desktop_mention: bool,
    pub pinned: bool,
    pub unread: bool,
    #[serde(default)]
    pub note: String,
}
fn names_desktop(text: &str) -> bool {
    let text = text.to_ascii_lowercase();
    ["desktop", "codex app", "chatgpt app"]
        .iter()
        .any(|name| text.contains(name))
}
impl Item {
    pub fn desktop(&self) -> bool {
        self.desktop_mention
            || names_desktop(&self.title)
            || self.url.contains("-desktop")
            || self.summary.to_ascii_lowercase().contains("desktop")
    }
}

#[derive(Default, Debug, Serialize, Deserialize)]
pub struct Channels {
    pub latest: String,
    #[serde(default)]
    pub stable: Option<String>,
    #[serde(default)]
    pub alpha: Option<String>,
}

impl Channels {
    fn parse(bytes: &[u8]) -> Result<Self> {
        let mut channels: Self = serde_json::from_slice(bytes)?;
        let valid = |v: &str| v.len() <= 64 && Version::parse(v).is_ok();
        ensure!(valid(&channels.latest), "Invalid release version");
        channels.alpha = channels.alpha.filter(|v| valid(v));
        channels.stable = channels.stable.filter(|v| valid(v));
        Ok(channels)
    }

    pub fn compare_installed(&self, installed: &str) -> Option<std::cmp::Ordering> {
        let local = installed
            .split_whitespace()
            .find_map(|s| Version::parse(s.trim_start_matches('v')).ok())?;
        Some(local.cmp_precedence(&Version::parse(&self.latest).ok()?))
    }

    pub fn newer(&self, installed: &str) -> bool {
        self.compare_installed(installed) == Some(std::cmp::Ordering::Less)
    }

    pub fn label(&self) -> String {
        let mut s = format!("Latest {}", self.latest);
        for (label, v) in [("Stable", &self.stable), ("Alpha", &self.alpha)] {
            if let Some(v) = v
                && v != &self.latest
            {
                s.push_str(&format!("   ·   {label} {v}"));
            }
        }
        s
    }
}

#[derive(Default, Serialize, Deserialize)]
struct Catalogue {
    version: String,
    models: Vec<Model>,
}

#[derive(Default, Serialize, Deserialize)]
pub struct News {
    #[serde(default)]
    pub app: app_update::AppUpdates,
    pub watch: bool,
    pub checked: i64,
    pub items: Vec<Item>,
    #[serde(default)]
    pub channels: [Channels; 2],
    #[serde(default)]
    catalogues: [Catalogue; 2],
    #[serde(default)]
    pub changes: Vec<String>,
}
impl News {
    pub fn shortlist(&self) -> String {
        self.items
            .iter()
            .filter(|item| item.pinned)
            .map(|item| {
                let mut s = format!(
                    "{} · {} · {}\n{}",
                    item.provider.name(),
                    item.date,
                    item.title,
                    item.url
                );
                if !item.note.trim().is_empty() {
                    s.push('\n');
                    s.push_str(item.note.trim());
                }
                s
            })
            .collect::<Vec<_>>()
            .join("\n\n")
    }

    // Installed capabilities can change independently of the desktop release
    // feed. A failed discovery must never erase the last working catalogue.
    pub fn record(&mut self, provider: Provider, version: &str, models: &[Model]) -> bool {
        let last = &mut self.catalogues[provider as usize];
        if models.is_empty() || (last.version == version && last.models == models) {
            return false;
        }
        if !last.models.is_empty() {
            let mut notes = Vec::new();
            if last.version != version {
                notes.push(format!("{} → {version}", last.version));
            }
            for m in models {
                if let Some(old) = last.models.iter().find(|old| old.id == m.id) {
                    if provider == Provider::Claude && old.name != m.name {
                        notes.push(format!("{} → {}", old.name, m.name));
                    }
                    let mut extra = m
                        .efforts
                        .iter()
                        .filter(|e| !old.efforts.contains(e))
                        .map(|e| crate::model::effort_name(e.as_str()))
                        .collect::<Vec<_>>();
                    if old.fast.is_none() && m.fast.is_some() {
                        extra.push("Fast".into());
                    }
                    if !old.auto && m.auto {
                        extra.push("Auto".into());
                    }
                    if !old.images && m.images {
                        extra.push("Image input".into());
                    }
                    if !extra.is_empty() {
                        notes.push(format!("{} added {}", m.name, extra.join(", ")));
                    }
                } else if !last.models.iter().any(|old| old.name == m.name) {
                    notes.push(format!("New model · {}", m.name));
                }
            }
            if !notes.is_empty() {
                self.changes.insert(
                    0,
                    format!("{}   ·   {}", provider.name(), notes.join("   ·   ")),
                );
                self.changes.truncate(12);
            }
        }
        last.version = version.to_owned();
        last.models = models.to_owned();
        true
    }

    pub fn merge(&mut self, newly: Vec<Item>) {
        for row in newly.into_iter().rev() {
            if let Some(item) = self
                .items
                .iter_mut()
                .find(|i| i.url == row.url && i.title == row.title)
            {
                // Refresh the excerpt without replacing a user's shortlist
                // note, pin or read state.
                item.desktop_mention = row.desktop_mention;
                item.summary = row.summary;
                item.date = row.date;
                item.published = row.published;
            } else {
                self.items.insert(0, row);
            }
        }
        self.items.sort_by_key(|i| std::cmp::Reverse(i.published));
        let mut counts = [0; 2];
        self.items.retain(|i| {
            counts[i.provider as usize] += 1;
            i.pinned || counts[i.provider as usize] <= 50
        });
    }
}
pub fn url(p: Provider) -> &'static str {
    match p {
        Provider::Claude => "https://claude.com/changelog/rss.xml",
        Provider::Codex => "https://developers.openai.com/codex/changelog/rss.xml",
    }
}

fn fetch_public<T>(
    url: &str,
    tag: &Path,
    conditional: bool,
    limit: usize,
    parse: impl FnOnce(&[u8]) -> Result<T>,
) -> Result<Option<T>> {
    let curl = process::locate("curl").context("Install curl to read release notes")?;
    let mut cmd = process::command(&curl);
    cmd.args([
        "-q",
        "--silent",
        "--show-error",
        "--fail",
        "--location",
        "--max-redirs",
        "3",
        "--proto",
        "=https",
        "--compressed",
        "--max-time",
        "25",
        "--max-filesize",
        &limit.to_string(),
    ]);
    if conditional && tag.is_file() {
        cmd.arg("--etag-compare").arg(tag);
    }
    let temp = tempfile::NamedTempFile::new_in(tag.parent().context("Missing cache")?)?;
    cmd.arg("--etag-save").arg(temp.path()).arg(url);
    let bytes = process::output(&mut cmd, 30, limit)?;
    if bytes.is_empty() && conditional {
        return Ok(None);
    }
    let result = parse(&bytes)?;
    temp.persist(tag)?;
    Ok(Some(result))
}

pub fn fetch(p: Provider, cache: &Path, conditional: bool) -> Result<Vec<Item>> {
    let tag = cache.join(format!("{}.etag", p.cli()));
    Ok(
        fetch_public(url(p), &tag, conditional, 8 * 1024 * 1024, |bytes| {
            parse(p, std::str::from_utf8(bytes)?)
        })?
        .unwrap_or_default(),
    )
}

pub fn versions(p: Provider, cache: &Path, conditional: bool) -> Result<Option<Channels>> {
    let tag = cache.join(format!("{}-versions.etag", p.cli()));
    let url = match p {
        Provider::Claude => {
            "https://registry.npmjs.org/-/package/@anthropic-ai%2fclaude-code/dist-tags"
        }
        Provider::Codex => "https://registry.npmjs.org/-/package/@openai%2fcodex/dist-tags",
    };
    fetch_public(url, &tag, conditional, 64 * 1024, Channels::parse)
}

fn field<'a>(item: &'a str, name: &str) -> Option<&'a str> {
    let s = item
        .split_once(&format!("<{name}>"))?
        .1
        .split_once(&format!("</{name}>"))?
        .0
        .trim();
    Some(
        s.strip_prefix("<![CDATA[")
            .and_then(|v| v.strip_suffix("]]>"))
            .unwrap_or(s),
    )
}
fn parse(p: Provider, feed: &str) -> Result<Vec<Item>> {
    let mut items = vec![];
    for part in feed.split("<item>").skip(1).take(50) {
        let Some((item, _)) = part.split_once("</item>") else {
            continue;
        };
        let (Some(title), Some(link)) = (field(item, "title"), field(item, "link")) else {
            continue;
        };
        let valid = match p {
            Provider::Claude => {
                link.starts_with("https://claude.com/")
                    || link.starts_with("https://www.anthropic.com/")
            }
            Provider::Codex => [
                "https://developers.openai.com/",
                "https://learn.chatgpt.com/",
                "https://openai.com/",
            ]
            .iter()
            .any(|u| link.starts_with(u)),
        };
        if !valid || link.len() > 2048 {
            continue;
        }
        let title = title
            .replace("&amp;", "&")
            .replace("&#39;", "'")
            .replace("&quot;", "\"")
            .replace("&lt;", "<")
            .replace("&gt;", ">");
        let published = field(item, "pubDate").and_then(|s| jiff::fmt::rfc2822::parse(s).ok());
        let date = published
            .as_ref()
            .map(|d| d.strftime("%d %b %Y").to_string())
            .unwrap_or_default();
        // Desktop feed entries often all have the same title. Only retain a
        // short plain-text excerpt. Never render remote markup or fetch its media.
        let body = field(item, "content:encoded").filter(|s| s.starts_with('#'));
        let desktop_mention = body.is_some_and(names_desktop);
        let summary = body
            .map(|s| {
                s.lines()
                    .filter(|l| !l.starts_with('#') && !l.starts_with("!["))
                    .flat_map(|l| l.trim_start_matches("- ").split_whitespace())
                    .take(36)
                    .collect::<Vec<_>>()
                    .join(" ")
                    .replace("**", "")
                    .replace("&amp;", "&")
                    .replace("&gt;", ">")
                    .chars()
                    .take(240)
                    .collect()
            })
            .unwrap_or_default();
        items.push(Item {
            published: published.map_or(0, |d| d.timestamp().as_second()),
            summary,
            desktop_mention,
            provider: p,
            title: title.chars().take(240).collect(),
            url: link.into(),
            date,
            unread: true,
            pinned: false,
            note: String::new(),
        });
    }
    ensure!(
        !items.is_empty(),
        "No recognised releases from {}",
        p.name()
    );
    Ok(items)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn registry_versions_use_semantic_precedence_and_no_implicit_downgrades() -> Result<()> {
        let tags =
            Channels::parse(br#"{"latest":"0.178.0","alpha":"0.180.0-alpha.2","ignore":"other"}"#)?;
        assert!(tags.newer("codex-cli 0.178.0-alpha.5"));
        assert!(tags.newer("codex-cli 0.99.4"));
        assert!(!tags.newer("codex-cli 0.179.0-alpha.1"));
        assert!(!tags.newer("codex-cli 0.178.0+build.2"));
        assert!(!tags.newer("unknown"));
        assert!(tags.label().contains("Alpha"));
        let tags = Channels::parse(br#"{"latest":"2.2.0","stable":"2.1.500"}"#)?;
        assert!(tags.newer("2.1.300 (Claude Code)"));
        assert!(tags.label().contains("Stable"));
        assert!(Channels::parse(br#"{"latest":"bad version"}"#).is_err());
        Ok(())
    }
    #[test]
    fn catalogue_changes_are_reported_only_after_a_real_probe() {
        let mut news = News::default();
        let mut model = Model {
            id: "one".into(),
            name: "Model".into(),
            ..Default::default()
        };
        assert!(news.record(Provider::Codex, "v1", &[model.clone()]));
        assert!(news.changes.is_empty());
        assert!(!news.record(Provider::Codex, "v2", &[]));
        model.efforts.push("xhigh".into());
        model.efforts.push("persistent".into());
        model.fast = Some("priority".into());
        assert!(news.record(Provider::Codex, "v2", &[model.clone()]));
        assert!(!news.record(Provider::Codex, "v2", &[model]));
        assert_eq!(
            news.changes,
            ["Codex   ·   v1 → v2   ·   Model added Extra high, Persistent, Fast"]
        );
    }
    #[test]
    fn only_models_with_a_new_name_are_announced_as_new() {
        let model = |id: &str, name: &str| Model {
            id: id.into(),
            name: name.into(),
            ..Default::default()
        };
        let mut news = News::default();
        let mut models = vec![model("large", "Large"), model("small", "Small")];
        news.record(Provider::Codex, "v1", &models);
        // The CLI can offer a known model under a second ID.
        models.push(model("large-latest", "Large"));
        assert!(news.record(Provider::Codex, "v1", &models));
        assert!(news.changes.is_empty());
        models.push(model("tiny", "Tiny"));
        news.record(Provider::Codex, "v1", &models);
        assert_eq!(news.changes, ["Codex   ·   New model · Tiny"]);
    }
    #[test]
    fn claude_alias_version_change_is_visible_even_with_the_same_cli() {
        let mut news = News::default();
        let mut model = Model {
            id: "opus".into(),
            name: "Opus 5.5".into(),
            ..Default::default()
        };
        assert!(news.record(Provider::Claude, "v1", &[model.clone()]));
        model.name = "Opus 5.6".into();
        assert!(news.record(Provider::Claude, "v1", &[model]));
        assert_eq!(news.changes, ["Claude   ·   Opus 5.5 → Opus 5.6"]);
    }
    #[test]
    fn desktop_filter_includes_mentions_past_the_excerpt() -> Result<()> {
        let feed = format!(
            "<rss><item><title>A release</title><link>https://developers.openai.com/codex/changelog/#update</link><content:encoded><![CDATA[# News\n{}\nAlso on desktop.]]></content:encoded></item></rss>",
            "Changes ".repeat(100)
        );
        let items = parse(Provider::Codex, &feed)?;
        assert!(!items[0].summary.contains("desktop"));
        assert!(items[0].desktop());
        Ok(())
    }
    #[test]
    fn duplicate_updates_keep_pins_and_read_state() {
        let feed = "<rss><item><title>A &amp; B</title><link>https://claude.com/changelog/x</link></item><item><title>bad</title><link>https://claude.com.example.com/x</link></item></rss>";
        let mut n = News::default();
        n.merge(parse(Provider::Claude, feed).unwrap());
        n.items[0].pinned = true;
        n.items[0].note = "Check CLI support".into();
        n.items[0].unread = false;
        n.merge(parse(Provider::Claude, feed).unwrap());
        assert_eq!(n.items.len(), 1);
        assert!(n.items[0].pinned && !n.items[0].unread);
        assert_eq!(n.items[0].title, "A & B");
        assert!(
            n.shortlist()
                .contains("https://claude.com/changelog/x\nCheck CLI support")
        );
        n.items[0].pinned = false;
        assert!(n.shortlist().is_empty());
    }
    #[test]
    fn older_releases_make_way_unless_they_are_on_the_shortlist() -> Result<()> {
        let release = |n: i64| {
            serde_json::from_value::<Item>(serde_json::json!({
                "provider":"Codex","title":n.to_string(),"url":format!("https://openai.com/{n}"),
                "date":"","published":n,"pinned":false,"unread":true
            }))
        };
        let mut news = News::default();
        news.merge((0..3).map(release).collect::<Result<_, _>>()?);
        news.items.last_mut().unwrap().pinned = true;
        news.merge((3..60).map(release).collect::<Result<_, _>>()?);
        let kept: Vec<_> = news.items.iter().map(|i| i.published).collect();
        assert_eq!(kept, (10..60).rev().chain([0]).collect::<Vec<_>>());
        Ok(())
    }
    #[cfg(unix)]
    #[test]
    fn a_tag_kept_from_an_earlier_run_does_not_hide_the_versions() -> Result<()> {
        use std::os::unix::fs::PermissionsExt;
        const CHILD: &str = "INITD_TEST_RELEASE_TAG";
        if std::env::var_os(CHILD).is_none() {
            let bin = tempfile::tempdir()?;
            let curl = bin.path().join("curl");
            // Like the registry, send nothing to a caller who already has this tag.
            std::fs::write(
                &curl,
                "#!/bin/sh\ncase \"$*\" in *--etag-compare*) ;; *) echo '{\"latest\":\"2.0.0\"}' ;; esac\n",
            )?;
            std::fs::set_permissions(&curl, std::fs::Permissions::from_mode(0o755))?;
            let run = std::process::Command::new(std::env::current_exe()?)
                .args([
                    "--exact",
                    "news::tests::a_tag_kept_from_an_earlier_run_does_not_hide_the_versions",
                ])
                .env(CHILD, "1")
                .env("PATH", bin.path())
                .output()?;
            let report = String::from_utf8_lossy(&run.stdout);
            assert!(report.contains(" 1 passed;"), "{report}");
            return Ok(());
        }
        let cache = tempfile::tempdir()?;
        for held in [false, false, true] {
            let sent = versions(Provider::Codex, cache.path(), held)?;
            assert_eq!(sent.map(|c| c.latest), (!held).then(|| "2.0.0".into()));
        }
        Ok(())
    }
    #[test]
    #[ignore = "Read pre-downloaded RSS samples in build/"]
    fn public_samples() -> Result<()> {
        for p in crate::model::BOTH {
            let feed = std::fs::read_to_string(format!("build/{}-notes.xml", p.cli()))?;
            let items = parse(p, &feed)?;
            assert!(items.len() >= 10);
            let tags = Channels::parse(&std::fs::read(format!("build/{}-tags.json", p.cli()))?)?;
            println!(
                "{} · {} recent releases · {}",
                p.name(),
                items.len(),
                tags.label()
            );
        }
        Ok(())
    }
}
