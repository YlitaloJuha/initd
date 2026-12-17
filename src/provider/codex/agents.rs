//! Codex reports child work through both thread turns and parent tool items.
//! Keep their lifecycles independent when a parent settles first.
use super::*;

impl Stream {
    fn owns_child(&self, id: &str, parent_turn: Option<&str>) -> bool {
        self.children
            .get(id)
            .is_some_and(|a| a.parent_turn.as_deref() == parent_turn)
    }

    pub(super) fn agent(
        &mut self,
        events: &Events,
        queue: &mut Requests,
        id: &str,
        name: &str,
        status: &str,
    ) {
        if id.is_empty() || id == self.root {
            return;
        }
        let agent = self.children.entry(id.to_owned()).or_insert_with(|| Agent {
            parent_turn: self.turn.clone(),
            ..Agent::default()
        });
        if agent.settled {
            // listAgents snapshots and thread/closed can trail the last
            // result. Only a new native child turn can reopen it.
            return;
        }
        if !name.is_empty() {
            agent.name = name.chars().take(120).collect();
        }
        agent.detached |= self.listening;
        let mut status = match status {
            "shutdown" | "interrupted" => "stopped",
            "notFound" | "errored" => "failed",
            "pendingInit" => "starting",
            other => other,
        };
        if matches!(status, "failed" | "completed" | "stopped") {
            agent.settled = true;
            let mut report = agent.detached.then(|| {
                let mut report = std::mem::take(&mut agent.report);
                report.name = agent.name.clone();
                report.failed = status == "failed";
                if report.text.is_empty() {
                    report.text = if report.failed {
                        "Background agent failed."
                    } else if status == "completed" {
                        "Background agent completed."
                    } else {
                        "Background agent stopped."
                    }
                    .into();
                }
                report
            });
            if let Some(tid) = agent.turn.take() {
                if self.terminals.settled(id, &tid) && agent.interrupt.take().is_some() {
                    self.terminals.defer_stop(id, &tid, status, report.take());
                    status = "stopping";
                }
                agent.previous.insert(tid);
            }
            if let Some(report) = report {
                events.emit(Signal::Report(report));
            }
            agent.report = runtime::Report::default();
            self.done.retain(|(owner, _)| owner != id);
            queue.withdraw(events, id, None);
            self.running.retain(|(owner, _)| owner != id);
            self.changes.remove(id);
            queue.waiting_for_model(self.running.is_empty());
        }
        events.emit(Signal::Agent {
            id: id.into(),
            description: agent.name.clone(),
            status: status.into(),
        });
    }

    pub(super) fn register_child(&mut self, child: &Value, events: &Events, queue: &mut Requests) {
        let spawn = &child["source"]["subAgent"]["thread_spawn"];
        let parent = child["parentThreadId"]
            .as_str()
            .or_else(|| spawn["parent_thread_id"].as_str());
        if parent.is_some_and(|parent| parent == self.root || self.children.contains_key(parent))
            && let Some(sub) = child["id"].as_str()
        {
            self.agent(
                events,
                queue,
                sub,
                child["agentNickname"]
                    .as_str()
                    .or_else(|| spawn["agent_nickname"].as_str())
                    .unwrap_or(""),
                "started",
            );
        }
    }

    pub(super) fn start_child(
        &mut self,
        thread: &str,
        tid: &str,
        events: &Events,
        queue: &mut Requests,
    ) {
        if let Some(child) = self.children.get_mut(thread) {
            if child.previous.contains(tid) {
                return;
            }
            if child.turn.as_deref() != Some(tid) {
                self.terminals.restarted(thread);
                queue.withdraw(events, thread, None);
                if let Some(old) = child.turn.replace(tid.into()) {
                    child.previous.insert(old);
                }
                if !child.previous.is_empty() || child.settled {
                    child.parent_turn.clone_from(&self.turn);
                    child.detached = self.listening;
                }
                child.settled = false;
                child.interrupt = None;
                child.message = None;
                child.report = runtime::Report::default();
                self.changes.remove(thread);
                self.running.retain(|(owner, _)| owner != thread);
                self.done.retain(|(owner, _)| owner != thread);
                self.agent(events, queue, thread, "", "running");
                events.emit(Signal::Target(Target {
                    id: thread.into(),
                    run: tid.into(),
                }));
            }
        }
    }

    pub(super) fn finish_child(
        &mut self,
        thread: &str,
        p: &Value,
        turn_id: Option<&str>,
        events: &Events,
        queue: &mut Requests,
    ) -> Result<()> {
        if let Some(child) = self.children.get_mut(thread)
            && child.turn.is_none()
        {
            child.turn = turn_id.map(str::to_owned);
        }
        for item in p["turn"]["items"].as_array().into_iter().flatten() {
            self.receive(
                "item/completed",
                &json!({"threadId":thread,"turnId":turn_id,"item":item}),
                events,
                queue,
            )?;
        }
        if let Some(report) = self.attachment(thread)
            && let Some(message) = p["turn"]["error"]["message"].as_str()
        {
            report.text = process::failure_detail(message);
        }
        self.agent(
            events,
            queue,
            thread,
            "",
            p["turn"]["status"].as_str().unwrap_or("completed"),
        );
        Ok(())
    }

    pub(super) fn child_activity(
        &mut self,
        item: &Value,
        completed: bool,
        previous: Option<&str>,
        events: &Events,
        queue: &mut Requests,
    ) {
        match item["type"].as_str().unwrap_or_default() {
            "subAgentActivity" => {
                if let Some(sub) = item["agentThreadId"].as_str() {
                    let status = item["kind"].as_str().unwrap_or("running");
                    // In v2 the parent's item/started can announce
                    // completion *before* the child's final snapshot.
                    if !completed && matches!(status, "completed" | "interrupted") {
                        return;
                    }
                    if previous.is_some() && !self.owns_child(sub, previous) {
                        return;
                    }
                    self.agent(
                        events,
                        queue,
                        sub,
                        item["agentPath"].as_str().unwrap_or_default(),
                        status,
                    );
                }
            }
            "collabAgentToolCall" => {
                for sub in item["receiverThreadIds"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                {
                    if previous.is_some() && !self.owns_child(sub, previous) {
                        continue;
                    }
                    let status = item["agentsStates"][sub]["status"]
                        .as_str()
                        .unwrap_or("running");
                    if let Some(text) = item["agentsStates"][sub]["message"].as_str()
                        && let Some(child) = self.children.get_mut(sub)
                        && child.report.text.is_empty()
                    {
                        child.report.text = text.to_owned();
                    }
                    self.agent(
                        events,
                        queue,
                        sub,
                        item["prompt"]
                            .as_str()
                            .or_else(|| item["model"].as_str())
                            .unwrap_or_default(),
                        status,
                    );
                }
            }
            _ => {}
        }
    }
}
