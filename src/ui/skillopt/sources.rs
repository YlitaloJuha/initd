//! Select completed foreground exchanges from initd's append-only chat logs.
use crate::{
    model::{BOTH, Entry, Provider},
    sleep::Turn,
    store::{Desk, skills::Plan},
};
use std::{cmp::Reverse, collections::BinaryHeap};

pub(crate) const LIMIT: usize = 12;
const MAX_BODY: usize = 16 * 1024;

pub(crate) struct Pair<'a> {
    /// Session UUID and the prompt's immutable position in its log.
    pub id: (String, usize),
    pub provider: Provider,
    pub user: &'a Entry,
    pub reply: &'a Entry,
}

impl Pair<'_> {
    pub fn turn(&self) -> Turn {
        Turn {
            provider: self.provider.cli().into(),
            model: self.user.model.clone(),
            user: self.user.body.clone(),
            assistant: self.reply.body.clone(),
        }
    }
}

fn completed(user: &Entry, reply: &Entry) -> Option<Provider> {
    // Only finish_turn records foreground work, including on text-only
    // replies. Workflow publications can have the same provider label.
    if !user.input
        || reply.input
        || user.failed
        || reply.failed
        || user.freehand != reply.freehand
        || reply.work.is_none()
        || user.body.len() > MAX_BODY
        || reply.body.len() > MAX_BODY
        || user.body.trim().is_empty()
        || user.body.trim_start().starts_with('/')
        || matches!(reply.body.trim(), "" | "Turn complete.")
    {
        return None;
    }
    let author = user.author.strip_prefix("You  ·  ")?;
    BOTH.into_iter()
        .find(|p| p.name() == author && p.name() == reply.author)
}

pub(crate) fn eligible<'a>(desk: &'a Desk, plan: &Plan) -> Vec<Pair<'a>> {
    newest(desk, plan, LIMIT)
}

pub(crate) fn newest<'a>(desk: &'a Desk, plan: &Plan, limit: usize) -> Vec<Pair<'a>> {
    if plan.folders.is_empty() {
        return vec![];
    }
    // Keep only indices until the newest exchanges across all matching
    // chats are known. Legacy undated replies sort behind dated replies.
    let mut newest = BinaryHeap::new();
    for (chat, session) in desk.sessions.iter().enumerate() {
        if session.folders != plan.folders {
            continue;
        }
        let mut allowed = BOTH.map(|p| plan.source.is_none_or(|src| src == p));
        for (row, entries) in session.history.windows(2).enumerate().rev() {
            let reply = &entries[1];
            if reply.freehand != plan.freehand {
                continue;
            }
            if let Some(providers) = reply.cleared_providers() {
                for &p in providers {
                    allowed[p as usize] = false;
                }
                if !allowed.contains(&true) {
                    break;
                }
            } else if let Some(p) = completed(&entries[0], reply)
                && allowed[p as usize]
            {
                newest.push(Reverse((reply.sent, chat, row, p)));
                if newest.len() > limit {
                    newest.pop();
                }
            }
        }
    }
    newest
        .into_sorted_vec()
        .into_iter()
        .map(|Reverse((_, chat, row, provider))| {
            let session = &desk.sessions[chat];
            Pair {
                id: (session.id.clone(), row),
                provider,
                user: &session.history[row],
                reply: &session.history[row + 1],
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Order, Provider::*, Route, Work};

    fn setup() -> (Desk, Plan) {
        let mut desk = Desk::default();
        desk.session_mut().folders = vec!["project".into(), "lib".into()];
        let plan = Plan {
            folders: desk.session().folders.clone(),
            provider: Codex,
            model: "target".into(),
            source: Some(Codex),
            freehand: false,
        };
        (desk, plan)
    }

    fn pair(p: Provider, sent: i64, freehand: bool) -> [Entry; 2] {
        let mut user = Entry::output(format!("You  ·  {}", p.name()), "Request");
        user.input = true;
        user.freehand = freehand;
        user.model = "original".into();
        user.macros.push((p, "macro".into()));
        user.files.push("attachment".into());
        let mut reply = Entry::output(p.name(), "Answer");
        reply.sent = Some(sent);
        reply.freehand = freehand;
        reply.work = Some(Work {
            summary: "private".into(),
            ..Default::default()
        });
        [user, reply]
    }

    #[test]
    fn clear_stops_only_its_chat_provider_and_mode() {
        let (mut desk, mut plan) = setup();
        let s = desk.session_mut();
        s.history.extend(pair(Codex, 1, false));
        s.history.extend(pair(Claude, 2, false));
        s.history.extend(pair(Codex, 3, true));
        s.clear_context(&Order::new(Route::Single(Codex)));
        assert!(eligible(&desk, &plan).is_empty());
        plan.source = None;
        let turns = eligible(&desk, &plan);
        assert_eq!(turns.len(), 1);
        assert_eq!(turns[0].id, (desk.session().id.clone(), 2));
        let turn = turns[0].turn();
        assert_eq!(turn.provider, "claude");
        assert_eq!(turn.model, "original");
        assert_eq!(turn.user, "Request");
        assert_eq!(turn.assistant, "Answer");
        plan.freehand = true;
        assert_eq!(eligible(&desk, &plan)[0].provider, Codex);
        plan.freehand = false;
        desk.session_mut().history.push(Entry::output(
            "initd",
            "Claude and Codex context cleared. The next prompt starts a new conversation.",
        ));
        desk.new_session(true);
        desk.session_mut().history.extend(pair(Claude, 1, false));
        assert_eq!(eligible(&desk, &plan).len(), 1);
    }

    #[test]
    fn incomplete_ambiguous_failed_and_oversize_turns_are_ineligible() {
        let (mut desk, plan) = setup();
        let history = &mut desk.session_mut().history;
        for case in 0..10 {
            let [mut user, mut reply] = pair(Codex, case, false);
            match case {
                0 => user.body = " /compact".into(),
                1 => reply.body = "Turn complete.".into(),
                2 => reply.failed = true,
                3 => reply.author = "Codex · Background".into(),
                4 => reply.work = None,
                5 => user.body = "é".repeat(MAX_BODY / 2 + 1),
                6 => reply.body = "x".repeat(MAX_BODY + 1),
                7 => user.author = "You  ·  Claude".into(),
                8 => user.freehand = true,
                _ => user.body.clear(),
            }
            history.extend([user, reply]);
        }
        let [user, reply] = pair(Codex, 11, false);
        history.extend([
            user.clone(),
            Entry::output("initd", "Interrupted"),
            reply,
            user,
        ]);
        assert!(eligible(&desk, &plan).is_empty());
    }

    #[test]
    fn newest_pairs_across_only_exact_project_roots() {
        let (mut desk, mut plan) = setup();
        for offset in 0..2 {
            if offset == 1 {
                desk.new_session(true);
            }
            for n in 0..LIMIT {
                let sent = (2 * n + offset) as i64;
                desk.session_mut().history.extend(pair(Codex, sent, false));
            }
        }
        desk.new_session(true);
        desk.session_mut().folders.reverse();
        desk.session_mut().history.extend(pair(Codex, 99, false));
        desk.new_session(false);
        desk.session_mut().history.extend(pair(Codex, 100, false));
        let newest = eligible(&desk, &plan);
        assert_eq!(newest.len(), LIMIT);
        for (n, pair) in newest.iter().enumerate() {
            assert_eq!(pair.reply.sent, Some((2 * LIMIT - 1 - n) as i64));
        }
        plan.folders.clear();
        assert!(eligible(&desk, &plan).is_empty());
    }
}
