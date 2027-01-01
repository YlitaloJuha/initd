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
    codex_cli: Option<String>,
    command: bool,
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
            if report.step.is_some()
                || !report.text.is_empty()
                || !report.files.is_empty()
                || !report.locations.is_empty()
            {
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
    retired: HashMap<String, HashSet<String>>,
    by_tool: HashMap<String, String>,
    hints: HashMap<String, Option<String>>,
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
        let id = ["agent_id", "task_id"]
            .into_iter()
            .filter_map(|field| req[field].as_str())
            .find(|id| self.entries.contains_key(*id))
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

    pub fn attachment(&mut self, frame: &Value) -> Option<&mut Report> {
        let parent = frame["parent_tool_use_id"].as_str()?;
        let task = if let Some(id) = self.by_tool.get(parent) {
            self.entries.get_mut(id)?
        } else {
            // A resumed agent can still name the original launch call.
            // Only use a description when it identifies a single live task.
            let name = frame["task_description"]
                .as_str()
                .filter(|s| !s.is_empty())?;
            let mut candidates = self
                .entries
                .values_mut()
                .filter(|t| t.background && !t.done && t.name == name);
            let first = candidates.next()?;
            if candidates.next().is_some() {
                return None;
            }
            first
        };
        (task.detached && !task.notified).then_some(&mut task.report)
    }

    pub fn hint(&mut self, tool: &str, name: &str, input: &Value) {
        let command = codex_command(name, input)
            .then(|| input["command"].as_str().unwrap_or_default().to_owned());
        self.hints.insert(tool.into(), command);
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
        let (id, kind) = if result["status"] == "async_launched" {
            (result["agentId"].as_str(), "local_agent")
        } else {
            (result["backgroundTaskId"].as_str(), "local_bash")
        };
        if let Some(id) = id.filter(|id| !id.is_empty())
            && !self.by_tool.contains_key(tool)
        {
            self.event(
                &json!({"subtype":"task_started","task_id":id,"tool_use_id":tool,
                "task_type":kind,"is_backgrounded":true}),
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
        if let Some(kind) = v["task_type"].as_str() {
            task.command = kind == "local_bash";
        }
        let tool = v["tool_use_id"].as_str();
        let hint = tool.and_then(|call| self.hints.remove(call));
        let hinted = hint.is_some();
        if let Some(cmd) = hint.flatten() {
            task.codex_cli = Some(cmd);
        }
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
        if task.codex_cli.is_some() && !task.name.starts_with("Codex CLI · ") {
            task.name = format!("Codex CLI · {}", task.name);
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
                // Claude starts the Codex CLI through its shell.
                command: task.command && task.codex_cli.is_none(),
            }));
        }
        if sub == "task_notification" {
            if let Some(text) = v["summary"].as_str().filter(|s| {
                !s.trim().is_empty()
                    && (task.report.text.is_empty() || s.trim() != task.name.trim())
            }) {
                task.report.text = text.into();
            }
            if let Some(command) = &task.codex_cli {
                let output = v["output"]
                    .as_str()
                    .or_else(|| v["stdout"].as_str())
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or_default();
                task.report.step = Some(Box::new(StepUpdate {
                    id: id.into(),
                    doing: "Running Codex CLI".into(),
                    done: consultation::CODEX_OUTPUT.into(),
                    detail: command.clone(),
                    result: Some((task.report.failed, output.into())),
                    ..Default::default()
                }));
                if output.is_empty() && matches!(status, "completed" | "finished") {
                    task.report.text.push_str(consultation::STATUS_ONLY);
                }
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
    fn a_resumed_result_needs_an_unambiguous_owner() {
        let cancel = AtomicBool::new(false);
        let events = Events::new(&|_| {}, &cancel);
        let mut tasks = Tasks::default();
        let mut runs = HashSet::new();
        let resumed = json!({"parent_tool_use_id":"previous","task_description":"Review"});
        for id in ["first", "second"] {
            tasks.receive(
                &json!({"subtype":"task_started","task_id":id,"tool_use_id":id,
                    "description":"Review","is_backgrounded":true}),
                &mut runs,
                &events,
            );
            tasks.detach();
            if id == "first" {
                assert!(tasks.attachment(&resumed).is_some());
            }
        }
        assert!(tasks.attachment(&resumed).is_none());
        let direct = json!({"parent_tool_use_id":"second","task_description":"Review"});
        tasks
            .attachment(&direct)
            .unwrap()
            .files
            .push("two.rs".into());
        assert!(tasks.entries["first"].report.files.is_empty());
        assert_eq!(
            tasks.entries["second"].report.files,
            [PathBuf::from("two.rs")]
        );
    }

    #[test]
    fn codex_shell_exit_and_returned_output_are_distinct() {
        let cancelled = AtomicBool::new(false);
        // Claude can leave out the summary. The reply then arrives alone.
        for (output, summary) in [(None, "Exit code 0"), (Some("response from CLI"), "")] {
            let result = std::cell::RefCell::new(None);
            let record = |signal| {
                if let Signal::Report(report) = signal {
                    result.replace(Some(report));
                }
            };
            let events = Events::new(&record, &cancelled);
            let mut tasks = Tasks::default();
            let mut runs = HashSet::new();
            assert!(!codex_command(
                "Bash",
                &json!({"command":"echo codex exec"})
            ));
            let command = json!({"command":"cd project && codex exec -o answer.md -","run_in_background":true});
            assert!(
                step("x", "Bash", &command)
                    .done
                    .starts_with("Started Codex CLI")
            );
            tasks.hint("x", "Bash", &command);
            tasks.receive(&json!({"subtype":"task_started","task_id":"a","tool_use_id":"x","description":"Review","is_backgrounded":true}),&mut runs,&events);
            tasks.detach();
            tasks.receive(&json!({"subtype":"task_notification","task_id":"a","status":"completed","summary":summary, "output":output}),&mut runs,&events);
            let report = result.take().unwrap();
            assert_eq!(report.name, "Codex CLI · Review");
            assert_eq!(report.step.as_ref().unwrap().id, "a");
            assert_eq!(
                report.step.as_ref().unwrap().detail,
                command["command"].as_str().unwrap()
            );
            assert_eq!(
                report.text.contains("No Codex transcript"),
                output.is_none()
            );
            assert_eq!(
                report
                    .step
                    .as_ref()
                    .and_then(|s| s.result.as_ref())
                    .map(|r| r.1.as_str())
                    .filter(|s| !s.is_empty()),
                output
            );
        }
    }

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
        assert!(last.borrow().is_none(), "offers to stop a finished run");
        tasks.receive(&start("new"), &mut runs, &events);
        let current = last.take().unwrap();
        assert_ne!(old, current);
        tasks.receive(&late, &mut runs, &events);
        tasks.receive(&start("old"), &mut runs, &events);
        assert!(tasks.live() && tasks.current(&current) && !tasks.current(&old));
        assert!(tasks.owner("old").is_none());
        assert_eq!(tasks.owner("new"), Some("same"));
    }

    #[test]
    fn a_task_first_named_by_its_tool_result_stays_live_and_reports() {
        let cancelled = AtomicBool::new(false);
        for launch in [
            json!({"status":"async_launched","agentId":"a"}),
            json!({"backgroundTaskId":"a"}),
        ] {
            let reports = std::cell::RefCell::new(vec![]);
            let record = |signal| {
                if let Signal::Report(report) = signal {
                    reports.borrow_mut().push(report);
                }
            };
            let events = Events::new(&record, &cancelled);
            let mut stream = Stream::default();
            let output = |call: &str, text: &str| {
                json!({"type":"user","message":{"content":[{"type":"tool_result",
                    "tool_use_id":call,"content":text}]}})
            };
            let mut started = output("launch", "Started");
            started["tool_use_result"] = launch;
            stream.receive(&started, &events).unwrap();
            assert!(stream.tasks.live());
            stream.tasks.detach();
            let mut found = output("search", "src/cart.ts:12");
            found["parent_tool_use_id"] = json!("launch");
            stream.receive(&found, &events).unwrap();
            let ended = json!({"type":"system","subtype":"task_notification","task_id":"a",
                "status":"completed"});
            stream.receive(&ended, &events).unwrap();
            assert!(!stream.tasks.live());
            // It said nothing. The place it found is still worth a report.
            assert_eq!(reports.take()[0].locations[0].line, 12);
        }
    }

    #[test]
    fn a_shell_is_a_command_unless_it_runs_codex() {
        let cancelled = AtomicBool::new(false);
        let agent = json!({"status":"async_launched","agentId":"a"});
        let shell = json!({"backgroundTaskId":"a"});
        for (launch, input, command) in [
            (&agent, "", false),
            (&shell, "npm run dev", true),
            (&shell, "codex exec 'Review the cart'", false),
        ] {
            let last = std::cell::RefCell::new(None);
            let record = |signal| {
                if let Signal::Target(target) = signal {
                    last.replace(Some(target));
                }
            };
            let events = Events::new(&record, &cancelled);
            let mut tasks = Tasks::default();
            tasks.hint("call", "Bash", &json!({"command":input}));
            let result = json!({"tool_use_result":launch});
            tasks.launched(&result, "call", &mut HashSet::new(), &events);
            assert_eq!(last.take().unwrap().command, command, "{input}");
        }
    }

    #[test]
    fn a_resumed_agent_keeps_its_own_file_changes() {
        let cancelled = AtomicBool::new(false);
        // The agent may have been launched in this process or an earlier one.
        for launched_here in [true, false] {
            let answer = std::cell::RefCell::new(vec![]);
            let reports = std::cell::RefCell::new(vec![]);
            let record = |signal| match signal {
                Signal::File(path) => answer.borrow_mut().push(path),
                Signal::Report(report) => reports.borrow_mut().push(report),
                _ => {}
            };
            let events = Events::new(&record, &cancelled);
            let mut stream = Stream::default();
            let task = |sub: &str, call: &str| {
                json!({"type":"system","subtype":sub,"task_id":"a","tool_use_id":call,
                "description":"Audit math.ts","is_backgrounded":true})
            };
            if launched_here {
                for sub in ["task_started", "task_notification"] {
                    stream.receive(&task(sub, "launch"), &events).unwrap();
                }
            }
            // SendMessage starts the next run. The agent's own frames still
            // name the call that launched it.
            stream
                .receive(&task("task_started", "message"), &events)
                .unwrap();
            stream.tasks.detach();
            for frame in [
                json!({"type":"assistant","parent_tool_use_id":"launch",
                    "task_description":"Audit math.ts","message":{"content":[{"type":"tool_use",
                    "id":"edit","name":"Edit","input":{"file_path":"math.ts"}}]}}),
                json!({"type":"user","parent_tool_use_id":"launch",
                    "task_description":"Audit math.ts","message":{"content":[{"type":"tool_result",
                    "tool_use_id":"edit","content":"Updated"}]}}),
                task("task_notification", "message"),
            ] {
                stream.receive(&frame, &events).unwrap();
            }
            assert!(answer.take().is_empty(), "credited to the user's answer");
            assert_eq!(reports.take()[0].files, [PathBuf::from("math.ts")]);
        }
    }
}
