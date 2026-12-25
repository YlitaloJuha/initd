//! What the system's notifications say, one for each chat. The text is safe on
//! a locked screen: no prompt, reply, command, path or name of a secret.
use super::*;
use crate::store::{Appearance, Notify};
use std::sync::{
    Arc, OnceLock,
    atomic::{AtomicBool, Ordering},
};

#[cfg(target_os = "macos")]
#[path = "notices/macos.rs"]
mod native;
#[cfg(windows)]
#[path = "notices/win32.rs"]
mod native;

// The system shows as many notifications as it likes. It only rings once for
// chats that finish together.
const QUIET: Duration = Duration::from_secs(5);

// A minimized window needs a moment before it can come to the front.
const RAISE: Duration = Duration::from_secs(1);

// The user may change the system's settings beside those of initd.
const CHECK: Duration = Duration::from_secs(1);

// How long the end of initd may wait for the system to clear its list.
const QUIT: Duration = Duration::from_millis(500);

/// What a notification is about, and what a click on it opens.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) enum Target {
    Chat(String),
}

impl Target {
    /// The system stores this, so it never holds a path or a name.
    pub fn key(&self) -> String {
        match self {
            Self::Chat(id) => format!("chat-{id}"),
        }
    }

    fn from_key(key: &str) -> Option<Self> {
        Some(Self::Chat(key.strip_prefix("chat-")?.into()))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    Finished,
    Failed,
    Approval,
    Question,
}

impl Kind {
    fn asks(self) -> bool {
        matches!(self, Self::Approval | Self::Question)
    }
}

pub(super) struct News {
    pub target: Target,
    pub provider: Provider,
    pub kind: Kind,
}

/// One notification, ready for the system.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Notice {
    pub key: String,
    pub title: String,
    pub body: String,
    /// Without it the text changes in the list only.
    pub banner: bool,
    pub sound: bool,
}

/// What the system tells initd, on any of its threads. It is there before the
/// window, so a click that starts initd is not lost.
#[derive(Clone)]
pub(super) struct Reports {
    #[cfg_attr(not(any(windows, target_os = "macos")), allow(dead_code))]
    tx: Sender<String>,
    off: Arc<AtomicBool>,
    window: Arc<OnceLock<Context>>,
}

#[cfg_attr(not(any(windows, target_os = "macos")), allow(dead_code))]
impl Reports {
    pub fn click(&self, key: String) {
        let _ = self.tx.send(key);
        self.draw();
    }

    /// Whether the user or the system keeps all notifications of initd away.
    pub fn off(&self, off: bool) {
        if self.off.swap(off, Ordering::Relaxed) != off {
            self.draw();
        }
    }

    fn draw(&self) {
        if let Some(ctx) = self.window.get() {
            ctx.request_repaint();
        }
    }
}

/// The system's side. No call waits for the system, except the last one.
pub(super) trait System {
    /// This initd owns the profile. Clear what a crash left behind.
    fn start(&self);
    /// Ask for permission, once.
    fn ask(&self);
    fn show(&self, notice: Notice);
    fn clear(&self, key: String);
    /// Find out whether the system lets notifications through, and report it.
    fn check(&self);
    /// Open the page of the system's settings where the user can change that.
    fn settings(&self);
    /// Clear all and wait until that is done, but not longer than this.
    fn quit(&self, wait: Duration);
}

#[derive(Clone, Copy)]
struct Told {
    provider: Provider,
    kind: Kind,
    // Whether the settings let the user hear of it.
    told: bool,
}

// What the user has not seen yet of one target.
#[derive(Default)]
struct Unseen {
    ended: Option<Told>,
    waiting: Option<Told>,
    banner: bool,
    changed: bool,
    shown: bool,
    // Whether what is shown holds the name of the chat.
    named: bool,
}

pub(crate) struct Notices {
    pub(super) system: Option<Box<dyn System>>,
    pub(super) reports: Reports,
    clicked: Receiver<String>,
    /// Until when the window is asked to come to the front.
    raising: Option<Instant>,
    /// What a click wants to open once no dialog is in the way.
    wanted: Option<Target>,
    unseen: HashMap<Target, Unseen>,
    rang: Option<Instant>,
    checked: Option<Instant>,
    /// Whether the system may still have something of this run in its list.
    showed: bool,
}

impl Default for Notices {
    fn default() -> Self {
        let (tx, clicked) = mpsc::channel();
        Self {
            system: None,
            reports: Reports {
                tx,
                off: Default::default(),
                window: Default::default(),
            },
            clicked,
            raising: None,
            wanted: None,
            unseen: HashMap::new(),
            rang: None,
            checked: None,
            showed: false,
        }
    }
}

impl Notices {
    /// Take clicks from now on. Nothing is shown or cleared yet.
    pub(crate) fn listen() -> Self {
        #[allow(unused_mut)]
        let mut notices = Self::default();
        #[cfg(any(windows, target_os = "macos"))]
        {
            notices.system = native::system(notices.reports.clone());
        }
        notices
    }

    /// The window is there and this initd owns the profile. Another one that
    /// finds the profile in use never gets here.
    pub(crate) fn start(&self, ctx: &Context) {
        let _ = self.reports.window.set(ctx.clone());
        if let Some(system) = &self.system {
            system.start();
        }
    }

    pub(super) fn ask(&self) {
        if let Some(system) = &self.system {
            system.ask();
        }
    }

    pub(super) fn quit(&mut self) {
        if let Some(system) = &self.system
            && std::mem::take(&mut self.showed)
        {
            system.quit(QUIT);
        }
    }

    /// Say why the system shows nothing, if that is so.
    fn trouble(&mut self, ui: &mut Ui) {
        let Some(system) = &self.system else {
            ui.label(label("Only in the installed app."));
            return;
        };
        if self.checked.is_none_or(|t| t.elapsed() > CHECK) {
            self.checked = Some(Instant::now());
            system.check();
        }
        if !self.reports.off.load(Ordering::Relaxed) {
            return;
        }
        let system_name = if cfg!(target_os = "macos") {
            "macOS"
        } else {
            "Windows"
        };
        ui.horizontal_wrapped(|ui| {
            ui.label(label(format!("Blocked by {system_name}.")));
            if ui.button("Open system settings").clicked() {
                system.settings();
            }
        });
    }

    pub(super) fn none(&self) -> bool {
        self.unseen.is_empty()
    }

    /// Take in one piece of news. `flush` shows what became of it.
    pub(super) fn add(&mut self, news: News, told: bool) {
        let unseen = self.unseen.entry(news.target).or_default();
        unseen.changed = true;
        let new = Told {
            provider: news.provider,
            kind: news.kind,
            told,
        };
        if news.kind.asks() {
            unseen.waiting = Some(new);
            unseen.banner |= told;
            return;
        }
        // Agents may still report after a turn that failed. As on the tab, an
        // error stays one until the user has seen it.
        let failed = unseen.ended.filter(|e| e.kind == Kind::Failed);
        let kept = failed.filter(|_| news.kind == Kind::Finished);
        let known = kept.is_some_and(|e| e.told);
        unseen.ended = Some(Told {
            told: known || told,
            ..kept.unwrap_or(new)
        });
        // A request that waits is more urgent, and its text stays.
        let asks = unseen.waiting.is_some_and(|w| w.told);
        unseen.banner |= told && !known && !asks;
    }

    /// Whether what the notification asks is still open. `asks` finds the
    /// request of a provider that waits now.
    pub(super) fn waits(
        &mut self,
        target: &Target,
        asks: impl Fn(Provider) -> Option<(Provider, Kind)>,
    ) {
        let Some(unseen) = self.unseen.get_mut(target) else {
            return;
        };
        let Some(was) = unseen.waiting else { return };
        let now = asks(was.provider).or_else(|| asks(model::other(was.provider)));
        if now != Some((was.provider, was.kind)) {
            unseen.waiting = now.map(|(provider, kind)| Told {
                provider,
                kind,
                told: was.told,
            });
            unseen.changed = true;
        }
    }

    /// The user looks at it, so nothing about it is news any more.
    pub(super) fn seen(&mut self, target: &Target) {
        if let Some(unseen) = self.unseen.remove(target)
            && unseen.shown
            && let Some(system) = &self.system
        {
            system.clear(target.key());
        }
    }

    /// Show what changed. `name` finds the name of a target.
    pub(super) fn flush(&mut self, prefs: &Appearance, name: impl Fn(&Target) -> Option<String>) {
        for (target, unseen) in &mut self.unseen {
            // The settings also count for what is already there.
            for (news, choice) in [
                (&mut unseen.ended, prefs.notify_done),
                (&mut unseen.waiting, prefs.notify_asks),
            ] {
                if let Some(news) = news.as_mut().filter(|n| n.told)
                    && choice.unwrap_or_default() == Notify::Never
                {
                    news.told = false;
                    unseen.changed = true;
                }
            }
            unseen.changed |= unseen.shown && unseen.named && !prefs.notify_names;
            if !std::mem::take(&mut unseen.changed) {
                continue;
            }
            let banner = std::mem::take(&mut unseen.banner);
            let told = |t: &Told| t.told;
            let current = unseen.waiting.filter(told).or(unseen.ended.filter(told));
            let Some(system) = &self.system else { continue };
            let Some(current) = current else {
                if std::mem::take(&mut unseen.shown) {
                    system.clear(target.key());
                }
                continue;
            };
            let ring =
                banner && prefs.notify_sound && self.rang.is_none_or(|t| t.elapsed() > QUIET);
            if ring {
                self.rang = Some(Instant::now());
            }
            unseen.shown = true;
            self.showed = true;
            let who = current.provider.name();
            let name = prefs.notify_names.then(|| name(target)).flatten();
            unseen.named = name.is_some();
            system.show(Notice {
                key: target.key(),
                title: match current.kind {
                    Kind::Finished => format!("{who} finished"),
                    Kind::Failed => format!("{who} stopped with an error"),
                    Kind::Approval => format!("{who} needs your approval"),
                    Kind::Question => format!("{who} has a question"),
                },
                body: name.unwrap_or_else(|| "Click to open the chat.".into()),
                banner,
                sound: ring,
            });
        }
    }
}

impl App {
    /// Whether the user has initd in front of them. The window alone does not
    /// know. On Windows a page in the Browser takes the focus from it, and on
    /// macOS so does any other window of initd.
    pub(super) fn in_front(&self, ctx: &Context) -> bool {
        #[cfg(any(windows, target_os = "macos"))]
        if native::in_front(self.dock.native_parent) {
            return true;
        }
        ctx.input(|i| i.focused)
    }

    /// Open what the user clicked in a notification. The window comes to the
    /// front at once. A dialog keeps its place, and the chat opens after it.
    pub(super) fn follow_click(&mut self, ctx: &Context) {
        if let Some(key) = self.notices.clicked.try_iter().last() {
            self.notices.wanted = Target::from_key(&key);
            self.notices.raising = Some(Instant::now() + RAISE);
            #[cfg(target_os = "macos")]
            native::unhide();
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            // Also when initd is active, as its window may be on another desktop.
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            ctx.request_repaint();
        } else if let Some(end) = self.notices.raising {
            if self.in_front(ctx) || Instant::now() > end {
                self.notices.raising = None;
            } else {
                ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                ctx.request_repaint_after(Duration::from_millis(100));
            }
        }
        if self.covered() {
            return;
        }
        if let Some(Target::Chat(id)) = self.notices.wanted.take()
            && let Some(i) = self.desk.sessions.iter().position(|s| s.id == id)
        {
            self.activate(ctx, i);
        }
    }
}

/// The choices in Settings.
pub(super) fn settings(ui: &mut Ui, prefs: &mut Appearance, notices: &mut Notices) {
    ui.add_space(5.);
    ui.label(RichText::new("Notifications").family(bold()));
    notices.trouble(ui);
    let choices = [
        (Notify::Never, "Never"),
        (Notify::Away, "While I use another app"),
        (Notify::Others, "Also for other chats in initd"),
    ];
    for (name, value) in [
        ("When a chat finishes", &mut prefs.notify_done),
        ("When a chat needs you", &mut prefs.notify_asks),
    ] {
        let mut choice = value.unwrap_or_default();
        preferences::setting_list(ui, name, &mut choice, &choices);
        *value = Some(choice);
    }
    preferences::setting_switch(ui, &mut prefs.notify_names, "Show chat names")
        .on_hover_text("They can show on the locked screen.");
    preferences::setting_switch(ui, &mut prefs.notify_sound, "Play a sound");
}

/// Whether the settings let the user hear of anything.
pub(super) fn on(prefs: &Appearance) -> bool {
    [prefs.notify_done, prefs.notify_asks]
        .iter()
        .any(|choice| choice.unwrap_or_default() != Notify::Never)
}

/// Whether the settings let the user hear of news outside the chat in view.
pub(super) fn wanted(prefs: &Appearance, kind: Kind, in_front: bool) -> bool {
    let choice = if kind.asks() {
        prefs.notify_asks
    } else {
        prefs.notify_done
    };
    match choice.unwrap_or_default() {
        Notify::Never => false,
        Notify::Away => !in_front,
        Notify::Others => true,
    }
}

/// A chat's title on one short line, without its folder and with anything
/// spelled out that would not show.
pub(super) fn short(title: &str) -> Option<String> {
    let line = title.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut text: String = line.chars().take(60).collect();
    if text.len() < line.len() {
        text.push('…');
    }
    (!text.is_empty()).then(|| provider::interaction::visible(&text, &[]))
}
