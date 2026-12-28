//! A stream can restart midway through a message. Keep the final snapshot
//! authoritative without resending the whole answer on each token.
use super::{Events, Signal};
use std::collections::{HashMap, HashSet};

#[derive(Default)]
struct Part {
    id: String,
    text: String,
    done: bool,
}

#[derive(Default)]
pub(super) struct Transcript<const SUMMARY: bool = false> {
    parts: Vec<Part>,
}

impl Transcript {
    // A plan that Claude asked about is not its answer. If the last
    // assistant frame was lost, the result can still finish its text.
    pub fn result(&mut self, value: &str, events: &Events) {
        if value.trim().is_empty() {
            return;
        }
        let mut replies = self
            .parts
            .iter()
            .rev()
            .filter(|p| !p.id.starts_with("plan:"));
        let Some(last) = replies.next() else {
            return self.complete("result", value, events);
        };
        let blank = last.text.trim().is_empty() && replies.all(|p| p.text.trim().is_empty());
        if blank || (!last.done && value.starts_with(&last.text)) {
            let id = last.id.clone();
            self.confirm(&id, value, events);
        }
    }

    // A turn snapshot can fill or correct even a completed item. Ordinary
    // duplicate completion events and late deltas still leave it alone.
    pub fn confirm(&mut self, id: &str, value: &str, events: &Events) {
        let i = self.position(id);
        if !self.parts[i].done {
            self.complete(id, value, events);
        } else if self.parts[i].text != value {
            self.parts[i].text = value.to_owned();
            self.publish(events);
        }
    }
}

impl<const SUMMARY: bool> Transcript<SUMMARY> {
    fn position(&mut self, id: &str) -> usize {
        if let Some(i) = self.parts.iter().rposition(|p| p.id == id) {
            return i;
        }
        self.parts.push(Part {
            id: id.into(),
            ..Part::default()
        });
        self.parts.len() - 1
    }

    fn publish(&self, events: &Events) {
        let mut body = String::new();
        for part in &self.parts {
            if !part.text.is_empty() {
                if !body.is_empty() {
                    body.push_str("\n\n");
                }
                body.push_str(&part.text);
            }
        }
        events.emit(if SUMMARY {
            Signal::SummaryReplace(body)
        } else {
            Signal::Replace(body)
        });
    }

    pub fn delta(&mut self, id: &str, value: &str, events: &Events) {
        if value.is_empty() {
            return;
        }
        let i = self.position(id);
        let part = &mut self.parts[i];
        if part.done {
            return;
        }
        let first = part.text.is_empty();
        part.text.push_str(value);
        if i + 1 == self.parts.len() {
            let prefix = if first && self.parts[..i].iter().any(|p| !p.text.is_empty()) {
                "\n\n"
            } else {
                ""
            };
            let delta = format!("{prefix}{value}");
            events.emit(if SUMMARY {
                Signal::SummaryDelta(delta)
            } else {
                Signal::Delta(delta)
            });
        } else {
            self.publish(events);
        }
    }

    pub fn complete(&mut self, id: &str, value: &str, events: &Events) {
        let i = self.position(id);
        let part = &self.parts[i];
        if part.done {
            return;
        }
        if let Some(extra) = value.strip_prefix(&part.text) {
            self.delta(id, extra, events);
        } else if !value.is_empty() {
            self.parts[i].text = value.to_owned();
            self.publish(events);
        }
        self.parts[i].done = true;
    }

    // Claude's finished blocks name their message, not their "message:index"
    // part. They arrive in order, and an empty one never streamed a part.
    pub fn streamed(&self, message: &str, block: &str) -> Option<String> {
        self.parts
            .iter()
            .filter(|p| !p.done && !block.is_empty())
            .find(|p| p.id.rsplit_once(':').is_some_and(|(m, _)| m == message))
            .map(|p| p.id.clone())
    }

    // Silent retries can abandon a partial final answer without a retry event.
    pub fn reconcile(
        &mut self,
        candidates: &HashSet<String>,
        reported: &HashMap<&str, usize>,
        events: &Events,
    ) {
        // A later stream can have been abandoned. Keep its partial text
        // only if the turn did not supply a confirmed answer.
        let answer = |p: &Part| candidates.contains(&p.id) && !p.text.trim().is_empty();
        let confirmed = self
            .parts
            .iter()
            .any(|p| p.done && reported.contains_key(p.id.as_str()) && answer(p));
        let latest = self.parts.iter().rposition(answer).filter(|_| !confirmed);
        let mut changed = false;
        for (i, part) in self.parts.iter_mut().enumerate() {
            if candidates.contains(&part.id)
                && !part.done
                && Some(i) != latest
                && !reported.contains_key(part.id.as_str())
            {
                changed |= !part.text.is_empty();
                part.text.clear();
            }
        }
        // A streamed answer can arrive before earlier commentary which is
        // present only in the snapshot. Keep unlisted messages in place.
        let mut slots: Vec<_> = self
            .parts
            .iter_mut()
            .filter(|p| reported.contains_key(p.id.as_str()))
            .collect();
        if !slots.iter().map(|p| reported[p.id.as_str()]).is_sorted() {
            let mut ordered: Vec<_> = slots.iter_mut().map(|p| std::mem::take(*p)).collect();
            ordered.sort_unstable_by_key(|p| reported[p.id.as_str()]);
            for (slot, part) in slots.into_iter().zip(ordered) {
                *slot = part;
            }
            changed = true;
        }
        if changed {
            self.publish(events);
        }
    }

    pub fn retry(&mut self, events: &Events) {
        // A retry can reuse a previous item id or allocate a new one.
        // Retain completed commentary in either case.
        if self.parts.iter().any(|p| !p.done) {
            self.parts.retain(|p| p.done);
            self.publish(events);
        }
    }
}
