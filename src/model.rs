use anyhow::{Result, bail, ensure};
use chrono::{DateTime, Datelike, Local, Timelike};
use serde::{Deserialize, Serialize};
use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Provider {
    Claude,
    Codex,
}
pub const BOTH: [Provider; 2] = [Provider::Claude, Provider::Codex];

impl Provider {
    pub fn name(self) -> &'static str {
        match self {
            Self::Claude => "Claude",
            Self::Codex => "Codex",
        }
    }
    pub fn cli(self) -> &'static str {
        match self {
            Self::Claude => "claude",
            Self::Codex => "codex",
        }
    }
    pub fn modes(self) -> &'static [(&'static str, &'static str)] {
        match self {
            Self::Claude => &[
                ("manual", "Ask first"),
                ("plan", "Plan"),
                ("acceptEdits", "Accept edits"),
                ("dontAsk", "Deny prompts"),
                ("auto", "Auto"),
                ("bypassPermissions", "Bypass permissions"),
            ],
            Self::Codex => &[
                ("untrusted", "Ask first"),
                ("on-request", "Workspace"),
                ("read-only", "Read only"),
                ("never", "Workspace · deny prompts"),
                ("danger-full-access", "Full access"),
            ],
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Model {
    pub id: String,
    pub name: String,
    pub efforts: Vec<String>,
    #[serde(default)]
    pub default_effort: Option<String>,
    pub fast: Option<String>,
    pub auto: bool,
    pub images: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Profile {
    pub model: String,
    pub effort: String,
    pub fast: bool,
    pub mode: String,
    pub compact: Option<u64>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub steering: String,
}

impl Profile {
    pub fn new(p: Provider) -> Self {
        Self {
            model: String::new(),
            effort: String::new(),
            fast: false,
            mode: p.modes()[0].0.into(),
            compact: None,
            steering: String::new(),
        }
    }
    pub fn unrestricted(&self) -> bool {
        matches!(
            self.mode.as_str(),
            "danger-full-access" | "bypassPermissions"
        )
    }
    pub fn check(&self, p: Provider, models: &[Model], images: bool) -> Result<Option<String>> {
        ensure!(
            self.steering.is_empty()
                || (!self.model.is_empty()
                    && self.model != "default"
                    && !self.steering.trim_start().starts_with('/')
                    && self.steering.chars().count() <= 4000),
            "Choose an explicit model and a text macro of at most 4,000 characters"
        );
        ensure!(
            p.modes().iter().any(|(m, _)| *m == self.mode),
            "Unknown {} permission mode",
            p.name()
        );
        if let Some(tokens) = self.compact {
            ensure!(tokens >= 100_000, "Use a limit of at least 100,000 tokens");
        }
        if self.model.is_empty() {
            ensure!(
                !self.fast && self.effort.is_empty() && self.mode != "auto",
                "Choose a model for these options"
            );
            return Ok(None);
        }
        let Some(m) = models.iter().find(|m| m.id == self.model) else {
            bail!("Refresh {} models or choose CLI default", p.name())
        };
        ensure!(
            self.effort.is_empty() || m.efforts.contains(&self.effort),
            "Effort unavailable for {}",
            m.name
        );
        ensure!(
            self.mode != "auto" || m.auto,
            "Auto unavailable for {}",
            m.name
        );
        ensure!(!images || m.images, "{} does not accept images", m.name);
        if self.fast {
            ensure!(m.fast.is_some(), "Fast unavailable for {}", m.name);
            return Ok(m.fast.clone());
        }
        Ok(None)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Draft {
    pub text: String,
    pub images: Vec<PathBuf>,
    #[serde(default)]
    pub(crate) references: Vec<(String, PathBuf)>,
}

impl Draft {
    // Visible, editable references. The CLI sees exactly the text the user
    // approves, with no hidden file contents or routing instructions.
    pub fn mention(&mut self, path: &Path, roots: &[PathBuf]) -> Result<()> {
        let path = normalise(path)?;
        let Some((index, dir)) = roots.iter().enumerate().find(|(_, d)| path.starts_with(d)) else {
            bail!("Choose a file inside the working folders")
        };
        let relative = path.strip_prefix(dir)?;
        let display = if index == 0 {
            relative.to_owned()
        } else {
            PathBuf::from(dir.file_name().unwrap()).join(relative)
        };
        let reference = format!("\x60{}\x60", display.display());
        if !self.text.is_empty() && !self.text.ends_with(char::is_whitespace) {
            self.text.push(' ');
        }
        self.text.push_str(&reference);
        self.text.push(' ');
        self.references.push((reference, path));
        Ok(())
    }

    pub fn inputs(&self) -> Vec<PathBuf> {
        let mut files = self.images.clone();
        for (reference, path) in &self.references {
            if self.text.contains(reference) && !files.contains(path) {
                files.push(path.clone());
            }
        }
        files
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Route {
    Single(Provider),
    Duet,
}

impl Route {
    pub fn providers(self) -> &'static [Provider] {
        match self {
            Self::Single(Provider::Claude) => &[Provider::Claude],
            Self::Single(Provider::Codex) => &[Provider::Codex],
            Self::Duet => &BOTH,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::Single(p) => p.name(),
            Self::Duet => "Duet",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Order {
    pub route: Route,
    pub profiles: [Profile; 2],
    pub compact: bool,
}
impl Order {
    pub fn new(route: Route) -> Self {
        Self {
            route,
            profiles: BOTH.map(Profile::new),
            compact: false,
        }
    }

    fn compatible(&self, other: &Self) -> bool {
        self.route == other.route
            && !self.compact
            && !other.compact
            && self.route.providers().iter().all(|p| {
                let i = *p as usize;
                self.profiles[i] == other.profiles[i]
            })
    }

    pub fn describe(&self) -> String {
        self.route
            .providers()
            .iter()
            .map(|&p| {
                let profile = &self.profiles[p as usize];
                let name = if profile.model.is_empty() {
                    "CLI default"
                } else {
                    &profile.model
                };
                let mode = if self.route == Route::Duet {
                    "Duet copy"
                } else {
                    p.modes()
                        .iter()
                        .find(|m| m.0 == profile.mode)
                        .map_or("Unknown", |m| m.1)
                };
                let mut s = format!("{} · {name} · {mode}", p.name());
                if !profile.effort.is_empty() {
                    s.push_str(&format!(" · {}", profile.effort));
                }
                if profile.fast {
                    s.push_str(" · Fast");
                }
                if !profile.steering.is_empty() && !self.compact {
                    s.push_str(" · Macro on");
                }
                s
            })
            .collect::<Vec<_>>()
            .join("\n")
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pending {
    pub order: Order,
    pub draft: Draft,
}
impl Pending {
    fn steering(&self, p: Provider) -> &str {
        if self.order.compact || self.draft.text.trim_start().starts_with('/') {
            return "";
        }
        &self.order.profiles[p as usize].steering
    }

    pub fn macros(&self) -> Vec<(Provider, String)> {
        self.order
            .route
            .providers()
            .iter()
            .filter_map(|&p| {
                let text = self.steering(p);
                (!text.is_empty()).then(|| (p, text.to_owned()))
            })
            .collect()
    }

    // Apply the user's exact, opt-in prefix once after queue batching. Never
    // inject a system/developer instruction or modify a provider command.
    pub fn for_provider(&self, p: Provider) -> Draft {
        let mut draft = self.draft.clone();
        let text = self.steering(p);
        if !text.is_empty() {
            draft.text = if draft.text.is_empty() {
                text.to_owned()
            } else {
                format!("{text}\n\n{}", draft.text)
            };
        }
        draft
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Usage {
    pub used: Option<u64>,
    pub limit: Option<u64>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Thread {
    pub id: Option<String>,
    pub usage: Usage,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FollowUp {
    pub title: String,
    #[serde(default, deserialize_with = "follow_up_options")]
    pub options: Vec<String>,
}

fn follow_up_options<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<String>, D::Error> {
    Ok(Option::<Vec<String>>::deserialize(d)?.unwrap_or_default())
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Entry {
    pub author: String,
    pub body: String,
    pub files: Vec<PathBuf>,
    pub input: bool,
    pub failed: bool,
    #[serde(default)]
    pub locations: Vec<crate::locations::Location>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub macros: Vec<(Provider, String)>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub questions: Vec<FollowUp>,
}
impl Entry {
    pub fn output(author: impl Into<String>, body: impl Into<String>) -> Self {
        let body = body.into();
        Self {
            author: author.into(),
            locations: crate::locations::find(&body, None),
            body,
            files: vec![],
            input: false,
            failed: false,
            macros: vec![],
            questions: vec![],
        }
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Subsession {
    pub provider: Provider,
    pub id: String,
    pub description: String,
    pub status: String,
}
pub fn agent_active(status: &str) -> bool {
    !matches!(
        status,
        "completed"
            | "stopped"
            | "failed"
            | "finished"
            | "cancelled"
            | "killed"
            | "interrupted"
            | "disconnected"
    )
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Session {
    pub id: String,
    #[serde(default)]
    pub ledger: crate::usage::Ledger,
    pub folders: Vec<PathBuf>,
    pub title: String,
    pub draft: Draft,
    pub order: Order,
    pub threads: [Thread; 2],
    // Historic entries are immutable after a successful checkpoint. Store
    // appends them separately so editing a draft does not rewrite a transcript.
    #[serde(default, skip_serializing)]
    pub history: Vec<Entry>,
    pub queue: VecDeque<Pending>,
    pub together: bool,
    pub paused: bool,
    pub interrupted: bool,
    /// Recovery markers only. A CLI process is owned by this app instance.
    #[serde(default)]
    pub background: [bool; 2],
    #[serde(default)]
    pub subsessions: VecDeque<Subsession>,
}

impl Session {
    pub fn new(folders: Vec<PathBuf>, route: Route) -> Self {
        Self {
            id: uuid::Uuid::new_v4().to_string(),
            ledger: Default::default(),
            folders,
            title: String::new(),
            draft: Draft::default(),
            order: Order::new(route),
            threads: Default::default(),
            history: vec![],
            queue: VecDeque::new(),
            together: false,
            paused: false,
            interrupted: false,
            background: [false; 2],
            subsessions: VecDeque::new(),
        }
    }

    pub fn name(&self) -> &str {
        if self.title.is_empty() {
            "New session"
        } else {
            &self.title
        }
    }

    pub fn push(&mut self, p: Pending) -> Result<()> {
        ensure!(!self.folders.is_empty(), "Choose a working folder first");
        ensure!(
            p.order.compact || !p.draft.text.trim().is_empty() || !p.draft.images.is_empty(),
            "Enter a prompt"
        );
        ensure!(self.queue.len() < 100, "Queue full");
        if self.title.is_empty() {
            self.title = p
                .draft
                .text
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
                .chars()
                .take(42)
                .collect();
        }
        self.queue.push_back(p);
        Ok(())
    }

    // Only batch adjacent compatible requests. Never silently change who receives a draft,
    // its permission level, or the boundary around a compact command.
    pub fn take_turn(&mut self) -> Option<Pending> {
        if self.paused || self.interrupted {
            return None;
        }
        let mut next = self.queue.pop_front()?;
        if self.together && !next.order.compact && !next.draft.text.trim_start().starts_with('/') {
            while self.queue.front().is_some_and(|p| {
                p.order.compatible(&next.order)
                    && !p.draft.text.trim_start().starts_with('/')
                    && p.draft.images.len() + next.draft.images.len() <= 8
            }) {
                let more = self.queue.pop_front().unwrap();
                if !next.draft.text.is_empty() && !more.draft.text.is_empty() {
                    next.draft.text.push_str("\n\n");
                }
                next.draft.text.push_str(&more.draft.text);
                next.draft.images.extend(more.draft.images);
                next.draft.references.extend(more.draft.references);
            }
        }
        self.interrupted = true;
        Some(next)
    }
    pub fn finish(&mut self, ok: bool) {
        self.interrupted = false;
        if !ok {
            self.paused = true;
        }
    }
    pub fn note(&mut self, text: impl Into<String>, failed: bool) {
        let mut line = Entry::output("initd", text);
        line.failed = failed;
        self.history.push(line)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    Prompt,
    Compact,
    New,
    Same,
    Providers,
    Stats,
    Limits,
    Sessions,
    Help,
    Terminal(String),
    Unsupported,
}

pub fn command(text: &str, route: Route) -> Command {
    let first = text
        .split_whitespace()
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    if !first.starts_with('/') || first[1..].contains('/') {
        return Command::Prompt;
    }
    match first.as_str() {
        "/compact" if text.trim() == first && route != Route::Duet => Command::Compact,
        "/new" => Command::New,
        "/same" => Command::Same,
        "/sessions" | "/resume" => Command::Sessions,
        "/settings" | "/config" | "/login" => Command::Providers,
        "/help" | "/" => Command::Help,
        "/usage" | "/stats" => Command::Stats,
        "/usage-limits" => Command::Limits,
        "/plugin" | "/plugins" | "/skills" | "/mcp" | "/theme" | "/keys" | "/statusline"
        | "/permissions" | "/model" | "/effort" | "/fast" | "/persistent" | "/agents"
        | "/context" | "/status" | "/plan" | "/compact" | "/hooks" | "/quit" | "/exit"
        | "/logout" | "/clear" | "/doctor" | "/ide" | "/vim" | "/terminal-setup" | "/rewind" => {
            Command::Terminal(first)
        }
        _ if route == Route::Single(Provider::Claude) => Command::Prompt,
        _ => Command::Unsupported,
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Schedule {
    pub session: String,
    pub task: Pending,
    pub hour: u32,
    pub minute: u32,
    pub weekdays: bool,
    pub enabled: bool,
    pub last_day: Option<i32>,
    pub status: String,
}
impl Schedule {
    pub fn due(&self, now: DateTime<Local>) -> bool {
        self.enabled
            && now.hour() == self.hour
            && now.minute() == self.minute
            && self.last_day != Some(now.num_days_from_ce())
            && (!self.weekdays || now.weekday().number_from_monday() <= 5)
    }
}

pub fn folders(paths: &[PathBuf]) -> Result<Vec<PathBuf>> {
    let mut result: Vec<PathBuf> = Vec::new();
    for path in paths {
        let dir = normalise(path)?;
        ensure!(
            dir.is_dir() && dir.parent().is_some(),
            "Choose a project folder"
        );
        ensure!(
            !result
                .iter()
                .any(|d| d.starts_with(&dir) || dir.starts_with(d)),
            "Choose distinct folders without overlap"
        );
        result.push(dir);
    }
    ensure!(!result.is_empty(), "Choose a working folder first");
    Ok(result)
}

pub fn normalise(path: &Path) -> Result<PathBuf> {
    let p = path.canonicalize()?;
    // The Windows CLI and Git accept normal drive/UNC paths.
    #[cfg(windows)]
    if let Some(s) = p.to_str().and_then(|s| s.strip_prefix(r"\\?\")) {
        if let Some(share) = s.strip_prefix(r"UNC\") {
            return Ok(format!(r"\\{share}").into());
        }
        return Ok(s.into());
    }
    Ok(p)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn session() -> Session {
        Session::new(vec!["dir".into()], Route::Single(Provider::Codex))
    }
    fn enqueue(s: &mut Session, t: &str) {
        s.push(Pending {
            order: s.order.clone(),
            draft: Draft {
                text: t.into(),
                ..Draft::default()
            },
        })
        .unwrap();
    }
    #[test]
    fn sequential_never_steers_or_skips_failures() {
        let mut s = session();
        enqueue(&mut s, "one");
        assert_eq!(s.take_turn().unwrap().draft.text, "one");
        enqueue(&mut s, "two");
        enqueue(&mut s, "three");
        assert!(s.take_turn().is_none());
        s.finish(false);
        assert!(s.take_turn().is_none());
        s.paused = false;
        assert_eq!(s.take_turn().unwrap().draft.text, "two");
        assert_eq!(s.queue.len(), 1);
    }
    #[test]
    fn queue_all_is_literal_and_respects_the_destination() {
        let mut s = session();
        s.together = true;
        enqueue(&mut s, "  one");
        enqueue(&mut s, "two\n");
        s.order.route = Route::Duet;
        enqueue(&mut s, "three");
        assert_eq!(s.take_turn().unwrap().draft.text, "  one\n\ntwo\n");
        s.finish(true);
        assert_eq!(s.take_turn().unwrap().draft.text, "three");
    }
    #[test]
    fn batches_keep_active_model_and_compaction_boundaries() {
        let mut s = session();
        s.together = true;
        enqueue(&mut s, "one");
        s.order.profiles[0].model = "other provider".into();
        enqueue(&mut s, "two");
        s.order.profiles[1].mode = "read-only".into();
        enqueue(&mut s, "three");
        s.order.compact = true;
        enqueue(&mut s, "/compact");
        s.order.compact = false;
        enqueue(&mut s, "four");
        for expected in ["one\n\ntwo", "three", "/compact", "four"] {
            assert_eq!(s.take_turn().unwrap().draft.text, expected);
            s.finish(true);
        }
        assert!(s.queue.is_empty());
    }
    #[test]
    fn tui_never_becomes_a_prompt() {
        for route in [
            Route::Duet,
            Route::Single(Provider::Codex),
            Route::Single(Provider::Claude),
        ] {
            for cmd in ["/plugin", "/plugins", " /PLUGINS list", "/persistent"] {
                assert!(matches!(command(cmd, route), Command::Terminal(_)))
            }
            assert_eq!(command("explain /plugins", route), Command::Prompt);
            assert_eq!(command("/home/me/a.rs", route), Command::Prompt);
        }
    }
    #[test]
    fn daily_at_most_once_in_local_time() {
        use chrono::TimeZone;
        let s = session();
        let now = Local.with_ymd_and_hms(2026, 12, 16, 9, 0, 30).unwrap();
        let mut clock = Schedule {
            session: s.id,
            task: Pending {
                order: s.order,
                draft: Draft::default(),
            },
            hour: 9,
            minute: 0,
            weekdays: true,
            enabled: true,
            last_day: None,
            status: String::new(),
        };
        assert!(clock.due(now));
        clock.last_day = Some(now.num_days_from_ce());
        assert!(!clock.due(now));
        assert!(!clock.due(now + chrono::Duration::days(3)));
        assert!(clock.due(now + chrono::Duration::days(1)));
    }
}
