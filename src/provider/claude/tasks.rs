//! Claude identifies a tool call, a task and a particular run separately.
//! The last two can outlive the prompt and the same task can run again.
use super::*;
use crate::provider::runtime::Report;

#[derive(Default)]
struct Task {
    native_run: Option<String>,
    key: String,
    name: String,
    background: bool,
    explicit: bool,
    detached: bool,
    done: bool,
    notified: bool,
    report: Report,
}

impl Task {
    fn flush(&mut self, events: &Events) {
        if self.detached && self.done && !self.notified {
            self.notified = true;
            let mut report = std::mem::take(&mut self.report);
            report.name = self.name.clone();
            if !report.text.is_empty() || !report.files.is_empty() || !report.locations.is_empty() {
                events.emit(Signal::Report(report));
            }
        }
    }
}

pub(super) struct Owner<'a> {
    pub key: &'a str,
    pub title: &'a str,
    pub done: bool,
}

#[derive(Default)]
pub(super) struct Tasks {
    entries: HashMap<String, Task>,
    pub managed: bool,
    services: HashSet<String>,
    service_tools: HashSet<String>,
    retired: HashMap<String, HashSet<String>>,
    by_tool: HashMap<String, String>,
    hints: HashSet<String>,
    sequence: u64,
    pub wake_due: bool,
}

impl Tasks {
    pub fn live(&self) -> bool {
        self.entries.values().any(|t| t.background && !t.done)
    }

    pub fn detach(&mut self) {
        for t in self
            .entries
            .values_mut()
            .filter(|t| t.background && !t.done)
        {
            t.detached = true;
        }
    }

    pub fn current(&self, target: &Target) -> bool {
        self.entries
            .get(&target.id)
            .is_some_and(|t| t.background && !t.done && t.key == target.run)
    }

    pub fn request_owner<'a>(&'a self, v: &'a Value) -> Option<Owner<'a>> {
        let req = &v["request"];
        let id = req["agent_id"]
            .as_str()
            .or_else(|| req["task_id"].as_str())
            .filter(|id| self.entries.contains_key(*id))
            .or_else(|| self.owner(req["parent_tool_use_id"].as_str()?))
            .or_else(|| self.owner(v["parent_tool_use_id"].as_str()?))?;
        let task = self.entries.get(id)?;
        Some(Owner {
            key: &task.key,
            title: if task.name.is_empty() { id } else { &task.name },
            done: task.done,
        })
    }

    pub fn withdraw_finished(&self, events: &Events, requests: &mut Requests) {
        requests.withdraw_matching(events, |key, _| {
            !key.is_empty()
                && !self
                    .entries
                    .values()
                    .any(|task| !task.done && task.key == key)
        });
    }

    pub fn flush_reports(&mut self, events: &Events) {
        for task in self.entries.values_mut() {
            task.flush(events);
        }
    }

    pub fn owner(&self, tool: &str) -> Option<&str> {
        self.by_tool.get(tool).map(String::as_str)
    }

    pub fn attachment(&mut self, parent: &Value) -> Option<&mut Report> {
        let id = self.by_tool.get(parent.as_str()?)?;
        let task = self.entries.get_mut(id)?;
        (task.detached && !task.notified).then_some(&mut task.report)
    }

    pub fn service(&mut self, tool: &str) {
        if self.managed {
            self.service_tools.insert(tool.to_owned());
        }
    }

    pub fn hint(&mut self, tool: &str) {
        self.hints.insert(tool.into());
    }

    // Some releases expose the background ID first in the tool result.
    pub fn launched(
        &mut self,
        value: &Value,
        tool: &str,
        runs: &mut HashSet<String>,
        events: &Events,
    ) {
        let result = &value["tool_use_result"];
        let id = if result["status"] == "async_launched" {
            result["agentId"].as_str()
        } else {
            result["backgroundTaskId"].as_str()
        };
        if let Some(id) = id.filter(|id| !id.is_empty())
            && !self.by_tool.contains_key(tool)
        {
            self.event(
                &json!({"subtype":"task_started","task_id":id,"tool_use_id":tool,
                "is_backgrounded":true}),
                runs,
                events,
            );
        }
    }

    pub fn receive(&mut self, value: &Value, runs: &mut HashSet<String>, events: &Events) {
        if value["subtype"] == "background_tasks_changed" {
            let Some(list) = value["tasks"].as_array() else {
                return;
            };
            let mut ids = HashSet::new();
            for entry in list {
                if entry["ambient"] == true {
                    continue;
                }
                if let Some(id) = entry["task_id"].as_str().filter(|id| !id.is_empty()) {
                    ids.insert(id);
                    self.event(entry, runs, events);
                }
            }
            // This notification is a complete snapshot, including removals
            // for which an earlier per-task notification may have been lost.
            for (id, task) in &mut self.entries {
                if task.background && !task.done && !ids.contains(id.as_str()) {
                    task.done = true;
                    self.wake_due = true;
                    events.emit(Signal::Agent {
                        id: id.clone(),
                        description: task.name.clone(),
                        status: "finished".into(),
                    });
                }
            }
        } else {
            self.event(value, runs, events);
        }
    }

    fn event(&mut self, v: &Value, runs: &mut HashSet<String>, events: &Events) {
        let Some(id) = v["task_id"].as_str().filter(|id| !id.is_empty()) else {
            return;
        };
        if v["ambient"] == true {
            return;
        }
        let sub = v["subtype"].as_str().unwrap_or("snapshot");
        let starts = matches!(sub, "task_started" | "snapshot");
        // Only explicit service metadata or a known monitor launch exempts
        // a native task. Descriptions can contain arbitrary agent prose.
        if self.managed {
            if v["awaited"] == true {
                self.services.remove(id);
            } else if matches!(v["task_type"].as_str(), Some("monitor" | "dev_server"))
                || v["tool_use_id"]
                    .as_str()
                    .is_some_and(|tool| self.service_tools.contains(tool))
            {
                self.services.insert(id.into());
                events.emit(Signal::Activity(
                    "Native service · outside the review".into(),
                ));
                return;
            } else if self.services.contains(id) {
                if sub != "task_started" {
                    return;
                }
                self.services.remove(id);
            }
        }
        let native = v["run_id"].as_str().filter(|r| !r.is_empty());
        if native.is_some_and(|run| self.retired.get(id).is_some_and(|past| past.contains(run))) {
            return;
        }
        let task = self.entries.entry(id.into()).or_default();
        let other_run = native
            .zip(task.native_run.as_deref())
            .is_some_and(|(a, b)| a != b);
        if other_run && !starts {
            return;
        }
        if task.done && !starts && (task.notified || sub != "task_notification") {
            return;
        }
        if starts && task.done && native.is_some() && native == task.native_run.as_deref() {
            return;
        }
        if task.key.is_empty() || (starts && (task.done || other_run)) {
            if !task.key.is_empty() {
                task.done = true;
                task.flush(events);
                if let Some(run) = task.native_run.take() {
                    self.retired.entry(id.into()).or_default().insert(run);
                }
                self.by_tool.retain(|_, owner| owner != id);
            }
            self.sequence += 1;
            *task = Task {
                key: self.sequence.to_string(),
                ..Task::default()
            };
        }
        if let Some(run) = native {
            task.native_run = Some(run.to_owned());
        }
        let tool = v["tool_use_id"].as_str();
        let hinted = tool.is_some_and(|call| self.hints.remove(call));
        if let Some(call) = tool {
            self.by_tool.insert(call.into(), id.into());
            if runs.remove(call) && call != id {
                events.emit(Signal::AgentMoved(call.into(), id.into()));
            }
        }
        if let Some(name) = v["description"]
            .as_str()
            .or_else(|| v["patch"]["description"].as_str())
            && !name.is_empty()
            // Keep the task name stable while progress describes the current tool.
            && (sub != "task_progress" || task.name.is_empty())
        {
            task.name = name.chars().take(180).collect();
        }
        // Older versions omit the flag. Keep unclosed tasks, but do not
        // mistake a foreground shell that already finished for a pending wake.
        let explicit = sub == "snapshot"
            || hinted
            || v["is_backgrounded"] == true
            || v["patch"]["is_backgrounded"] == true;
        task.explicit |= explicit;
        if explicit || (starts && v["is_backgrounded"].is_null()) {
            task.background = true;
        }
        let state = v["status"]
            .as_str()
            .or_else(|| v["patch"]["status"].as_str())
            .unwrap_or(if sub == "task_notification" {
                "finished"
            } else {
                "running"
            });
        let status = match state {
            "killed" | "cancelled" => "stopped",
            "error" => "failed",
            other => other,
        };
        if sub == "task_notification" || !crate::model::agent_active(status) {
            task.done = true;
            task.report.failed |= status == "failed";
            if matches!(status, "failed" | "stopped") {
                task.report.text = format!("Background task {status}.");
            }
            if task.background && (task.detached || task.explicit) {
                self.wake_due = true;
            }
        }
        events.emit(Signal::Agent {
            id: id.into(),
            description: task.name.clone(),
            status: status.into(),
        });
        if task.background && !task.done {
            events.emit(Signal::Target(Target {
                id: id.into(),
                run: task.key.clone(),
            }));
        }
        if sub == "task_notification" {
            if let Some(text) = v["summary"].as_str().filter(|s| {
                !s.trim().is_empty()
                    && (task.report.text.is_empty() || s.trim() != task.name.trim())
            }) {
                task.report.text = text.into();
            }
            task.flush(events);
            task.notified = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn background_progress_preserves_the_agent_name_and_stop_report() {
        let cancelled = AtomicBool::new(false);
        let result = std::cell::RefCell::new(None);
        let record = |signal| {
            if let Signal::Report(report) = signal {
                result.replace(Some(report));
            }
        };
        let events = Events::new(&record, &cancelled);
        let mut tasks = Tasks::default();
        let mut runs = HashSet::new();
        tasks.receive(
            &json!({"subtype":"task_started","task_id":"a","description":"RED",
            "is_backgrounded":true}),
            &mut runs,
            &events,
        );
        tasks.detach();
        tasks.receive(
            &json!({"subtype":"task_progress","task_id":"a","description":"Running sh red.sh"}),
            &mut runs,
            &events,
        );
        let request = json!({"request":{"agent_id":"a"}});
        assert_eq!(tasks.request_owner(&request).unwrap().title, "RED");
        tasks.receive(
            &json!({"subtype":"task_updated","task_id":"a","patch":{"status":"killed"}}),
            &mut runs,
            &events,
        );
        tasks.receive(
            &json!({"subtype":"task_notification","task_id":"a","status":"stopped",
            "summary":"RED"}),
            &mut runs,
            &events,
        );
        let report = result.take().unwrap();
        assert_eq!(report.name, "RED");
        assert_eq!(report.text, "Background task stopped.");
    }

    #[test]
    fn old_background_run_cannot_reopen_or_cancel_its_replacement() {
        let cancelled = AtomicBool::new(false);
        let last = std::cell::RefCell::new(None);
        let record = |signal| {
            if let Signal::Target(target) = signal {
                last.replace(Some(target));
            }
        };
        let events = Events::new(&record, &cancelled);
        let mut tasks = Tasks::default();
        let mut runs = HashSet::new();
        let start = |id: &str| {
            json!({"subtype":"task_started","task_id":"same",
            "run_id":id,"tool_use_id":id,"is_backgrounded":true})
        };
        let late = json!({"subtype":"task_notification","task_id":"same","run_id":"old",
            "status":"completed"});
        tasks.receive(&start("old"), &mut runs, &events);
        let old = last.take().unwrap();
        tasks.detach();
        tasks.receive(&late, &mut runs, &events);
        assert!(!tasks.live());
        tasks.receive(&start("new"), &mut runs, &events);
        let current = last.take().unwrap();
        assert_ne!(old, current);
        tasks.receive(&late, &mut runs, &events);
        tasks.receive(&start("old"), &mut runs, &events);
        assert!(tasks.live() && tasks.current(&current) && !tasks.current(&old));
        assert!(tasks.owner("old").is_none());
        assert_eq!(tasks.owner("new"), Some("same"));
    }
}
