//! Codex reports items during a turn and can repeat them in its final
//! snapshot. Route each update to its thread and apply side effects once.
use super::*;

pub(super) struct Frame<'a> {
    pub id: &'a str,
    pub item: &'a Value,
    pub thread: &'a str,
    pub turn_id: Option<&'a str>,
    pub completed: bool,
    pub late_status: bool,
}

impl Stream {
    pub(super) fn receive_item(&mut self, frame: Frame<'_>, events: &Events, queue: &mut Requests) {
        let Frame {
            id,
            item,
            thread,
            turn_id,
            completed,
            ..
        } = frame;
        let root = self.root == thread;
        let active = if root {
            self.turn.as_deref()
        } else {
            self.children[thread].turn.as_deref()
        };
        if root
            && item["type"] == "userMessage"
            && turn_id == active
            && let Some(id) = item["clientId"].as_str()
        {
            events.emit(Signal::SteerReceipt {
                id: id.into(),
                read: true,
            });
        }
        if root && item["type"] == "agentMessage" && !id.is_empty() {
            if item["delivery"] == "async" || item["phase"] == "commentary" {
                self.drafts.remove(id);
            } else if item["phase"] == "final_answer" || item["phase"].is_null() {
                self.drafts.insert(id.into());
            }
        }
        let key = (thread.to_owned(), id.to_owned());
        if self.done.contains(&key) {
            return;
        }
        if root && !completed {
            self.stopped = None;
        }
        if item["type"] == "commandExecution"
            && (!completed || item["status"] == "inProgress")
            && let Some(tid) = turn_id.or(active)
        {
            self.terminals.started(thread, tid, item);
        }
        if completed {
            self.running.remove(&key);
            self.done.insert(key);
            if let Some(changes) = self.changes.get_mut(thread) {
                changes.remove(id);
            }
        } else if matches!(
            item["type"].as_str(),
            Some(
                "commandExecution"
                    | "mcpToolCall"
                    | "collabAgentToolCall"
                    | "dynamicToolCall"
                    | "sleep"
            )
        ) {
            self.running.insert(key);
        }
        queue.waiting_for_model(self.running.is_empty());
        if root && let Some(update) = step(id, item, completed) {
            events.emit(Signal::Step(update));
        }
        self.display_item(frame, events, queue);
    }

    fn display_item(&mut self, frame: Frame<'_>, events: &Events, queue: &mut Requests) {
        let Frame {
            id,
            item,
            thread,
            turn_id,
            completed,
            late_status,
        } = frame;
        let root = self.root == thread;
        match item["type"].as_str().unwrap_or("") {
            "agentMessage" if !root && completed => {
                if let Some(text) = item["text"].as_str().filter(|s| !s.trim().is_empty())
                    && let Some(child) = self.children.get_mut(thread)
                {
                    child.report.text = text.to_owned();
                }
            }
            "reasoning" if root && completed => {
                // Only the public summary. The adjacent content array
                // and reasoning/textDelta are not display summaries.
                for (index, part) in list(&item["summary"]).enumerate() {
                    if let Some(text) = part.as_str() {
                        self.summaries
                            .complete(&format!("{id}:{index}"), text, events);
                    }
                }
            }
            "agentMessage" | "plan" if root && completed => {
                self.transcript
                    .complete(id, item["text"].as_str().unwrap_or(""), events);
                if item["delivery"] == "async" {
                    for q in list(&item["questions"]).take(16) {
                        if let Ok(q) = serde_json::from_value::<crate::model::FollowUp>(q.clone())
                            && !q.title.trim().is_empty()
                        {
                            events.emit(Signal::FollowUp(q));
                        }
                    }
                }
            }
            // Older versions send thread/compacted instead.
            "contextCompaction" if root && completed => self.compacted(events),
            "contextCompaction" if root => {
                events.emit(Signal::Activity("Compacting context".into()));
            }
            "subAgentActivity" | "collabAgentToolCall" => {
                self.child_activity(
                    item,
                    completed,
                    turn_id.filter(|_| late_status),
                    events,
                    queue,
                );
            }
            "fileChange" if completed && item["status"] == "completed" => {
                for change in list(&item["changes"]) {
                    let moved = &change["kind"]["move_path"];
                    self.file(thread, moved.as_str().or(change["path"].as_str()), events);
                }
            }
            "imageGeneration" if completed => {
                self.file(thread, item["savedPath"].as_str(), events);
            }
            "commandExecution" if completed => {
                if let Some(output) = item["aggregatedOutput"].as_str() {
                    let cwd = item["cwd"].as_str().map(Path::new);
                    let found = locations::find(output, cwd);
                    events.locations(self.attachment(thread), found);
                }
            }
            "commandExecution" | "webSearch" | "mcpToolCall" | "fileChange" if !completed => {
                if item["type"] == "fileChange" {
                    self.changes
                        .entry(thread.into())
                        .or_default()
                        .insert(id.into(), requests::files(item));
                }
                let description = match item["type"].as_str() {
                    Some("fileChange") => "Editing files",
                    Some("webSearch") => "Searching the web",
                    Some("mcpToolCall") => item["tool"].as_str().unwrap_or("Running a tool"),
                    _ => item["command"].as_str().unwrap_or("Running a command"),
                };
                events.emit(Signal::Activity(description.chars().take(160).collect()))
            }
            _ => {}
        }
    }

    pub(super) fn finish_turn(
        &mut self,
        thread: &str,
        turn_id: &str,
        t: &Value,
        events: &Events,
        queue: &mut Requests,
    ) -> Result<()> {
        events.flush();
        if let Some(why) = self.stopped.take() {
            events.emit(Signal::Notice(format!("Codex hook stopped the turn{why}")));
        }
        let mut reported = HashMap::new();
        for (index, item) in list(&t["items"]).enumerate() {
            if let Some(id) = item["id"].as_str() {
                reported.insert(id, index);
            }
            // Some servers deliver items only when the turn ends.
            if t["status"] == "completed"
                && !item["id"]
                    .as_str()
                    .is_some_and(|id| self.done.contains(&(thread.to_owned(), id.to_owned())))
            {
                self.receive(
                    "item/completed",
                    &json!({"threadId":thread,"turnId":turn_id,"item":item}),
                    events,
                    queue,
                )?;
            }
            if item["type"] == "agentMessage"
                && item["phase"] != "commentary"
                && item["delivery"] != "async"
                && let (Some(key), Some(text)) = (item["id"].as_str(), item["text"].as_str())
                && !text.trim().is_empty()
            {
                self.drafts.insert(key.into());
                self.transcript.confirm(key, text, events);
            }
        }
        self.transcript.reconcile(&self.drafts, &reported, events);
        if t["error"]["codexErrorInfo"] == "usageLimitExceeded" {
            events.emit(Signal::LimitReached);
        }
        ensure!(
            t["status"] == "completed",
            "{}",
            error_detail(&t["error"])
                .as_deref()
                .or(self.failure.as_deref())
                .unwrap_or("Codex stopped before completing the turn")
        );
        self.terminals.settled(thread, turn_id);
        events.flush();
        Ok(())
    }
}
