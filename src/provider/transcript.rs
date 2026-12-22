//! A stream can restart midway through a message. Keep the final snapshot
//! authoritative without resending the whole answer on each token.
use super::{Events, Signal};
use std::collections::HashMap;

#[derive(Default)]
struct Part {
    text: String,
    done: bool,
}

#[derive(Default)]
pub(super) struct Transcript<const SUMMARY: bool = false> {
    parts: Vec<Part>,
    index: HashMap<String, usize>,
}

impl<const SUMMARY: bool> Transcript<SUMMARY> {
    pub fn is_empty(&self) -> bool {
        self.parts.is_empty()
    }

    fn position(&mut self, id: &str) -> usize {
        if let Some(i) = self.index.get(id) {
            return *i;
        }
        let i = self.parts.len();
        self.index.insert(id.into(), i);
        self.parts.push(Part::default());
        i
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

    // Silent retries can abandon a partial final answer without a retry event.
    pub fn reconcile(
        &mut self,
        candidates: &std::collections::HashSet<String>,
        reported: &std::collections::HashSet<&str>,
        events: &Events,
    ) {
        let latest = candidates
            .iter()
            .filter_map(|id| self.index.get(id))
            .copied()
            .filter(|&i| !self.parts[i].text.trim().is_empty())
            .max();
        let mut changed = false;
        for id in candidates {
            if let Some(&i) = self.index.get(id)
                && !self.parts[i].done
                && Some(i) != latest
                && !reported.contains(id.as_str())
            {
                changed |= !self.parts[i].text.is_empty();
                self.parts[i].text.clear();
            }
        }
        if changed {
            self.publish(events);
        }
    }

    pub fn retry(&mut self, events: &Events) {
        // A retry can reuse a previous item id or allocate a new one.
        // Retain completed commentary in either case.
        if self.parts.iter().any(|p| !p.done) {
            let mut indices = vec![None; self.parts.len()];
            let mut next = 0;
            for (i, p) in self.parts.iter().enumerate() {
                if p.done {
                    indices[i] = Some(next);
                    next += 1;
                }
            }
            self.index.retain(|_, i| {
                if let Some(n) = indices[*i] {
                    *i = n;
                    true
                } else {
                    false
                }
            });
            self.parts.retain(|p| p.done);
            self.publish(events);
        }
    }
}
