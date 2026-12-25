//! What the system's notifications say, one for each chat. The text is safe on
//! a locked screen: no prompt, reply, command, path or name of a secret.
use super::*;
use crate::store::{Appearance, Notify};

// The system shows as many notifications as it likes. It only rings once for
// chats that finish together.
const QUIET: Duration = Duration::from_secs(5);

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

pub(super) trait System {
    fn show(&self, notice: Notice);
    fn clear(&self, key: String);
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
}

#[derive(Default)]
pub(super) struct Notices {
    pub system: Option<Box<dyn System>>,
    unseen: HashMap<Target, Unseen>,
    rang: Option<Instant>,
}

impl Notices {
    pub fn none(&self) -> bool {
        self.unseen.is_empty()
    }

    /// Take in one piece of news. `flush` shows what became of it.
    pub fn add(&mut self, news: News, told: bool) {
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
    pub fn waits(&mut self, target: &Target, asks: impl Fn(Provider) -> Option<(Provider, Kind)>) {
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
    pub fn seen(&mut self, target: &Target) {
        if let Some(unseen) = self.unseen.remove(target)
            && unseen.shown
            && let Some(system) = &self.system
        {
            system.clear(target.key());
        }
    }

    /// Show what changed. `name` finds the name of a target.
    pub fn flush(&mut self, prefs: &Appearance, name: impl Fn(&Target) -> Option<String>) {
        for (target, unseen) in &mut self.unseen {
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
            let who = current.provider.name();
            system.show(Notice {
                key: target.key(),
                title: match current.kind {
                    Kind::Finished => format!("{who} finished"),
                    Kind::Failed => format!("{who} stopped with an error"),
                    Kind::Approval => format!("{who} needs your approval"),
                    Kind::Question => format!("{who} has a question"),
                },
                body: prefs
                    .notify_names
                    .then(|| name(target))
                    .flatten()
                    .unwrap_or_else(|| "Click to open the chat.".into()),
                banner,
                sound: ring,
            });
        }
    }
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
