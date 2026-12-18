//! A missing command completion does not prove a shell is still running.
//! Match unfinished items to Codex's own background terminals. Never adopt
//! an unrelated process from a resumed thread, or send an OS signal by PID.
use super::*;

const RECHECK: Duration = Duration::from_secs(10);
const STOP_TIMEOUT: Duration = Duration::from_secs(3);

#[derive(Default)]
pub(super) struct Terminals {
    items: HashMap<String, CommandItem>,
    probe: Option<Probe>,
    interrupted: Vec<Interrupted>,
    terminating: HashMap<u64, String>,
}

// turn/interrupt can finish a child while its command is still executing.
// Hold the child's result until every command from that run has gone away.
struct Interrupted {
    thread: String,
    turn: String,
    report: Option<runtime::Report>,
    status: Option<String>,
    error: Option<&'static str>,
}

impl Interrupted {
    fn owns(&self, c: &CommandItem) -> bool {
        !c.visible && self.thread == c.thread && self.turn == c.turn
    }
}

enum Stop {
    Idle,
    Sent(u64, Instant),
    Rejected,
}

struct CommandItem {
    thread: String,
    turn: String,
    item: String,
    process: Option<String>,
    due: Option<Instant>,
    visible: bool,
    stop: Stop,
}

struct Probe {
    id: u64,
    thread: String,
    started: Instant,
    pages: u32,
    items: Vec<String>,
    live: HashMap<String, String>,
}

impl Probe {
    fn request(&mut self, sequence: &mut u64, cursor: Option<&str>, pipe: &mut Pipe) -> Result<()> {
        *sequence += 1;
        self.id = *sequence;
        self.pages += 1;
        let mut params = json!({"threadId": self.thread});
        if let Some(cursor) = cursor {
            params["cursor"] = json!(cursor);
        }
        pipe.send_owned(
            json!({"id":self.id,"method":"thread/backgroundTerminals/list","params":params}),
        )
    }
}

fn key(thread: &str, turn: &str, item: &str) -> String {
    format!("terminal/{thread}/{turn}/{item}")
}

impl Terminals {
    pub fn live(&self) -> bool {
        !self.interrupted.is_empty() || self.items.values().any(|c| c.due.is_some())
    }

    pub fn started(&mut self, thread: &str, turn: &str, item: &Value) {
        let Some(id) = item["id"].as_str().filter(|s| !s.is_empty()) else {
            return;
        };
        // Input written to an existing terminal is a separate tool call.
        if item["source"] == "unifiedExecInteraction" {
            return;
        }
        let command = self
            .items
            .entry(key(thread, turn, id))
            .or_insert_with(|| CommandItem {
                thread: thread.to_owned(),
                turn: turn.to_owned(),
                item: id.to_owned(),
                process: None,
                due: None,
                visible: false,
                stop: Stop::Idle,
            });
        if command.process.is_none() {
            command.process = item["processId"]
                .as_str()
                .filter(|s| !s.is_empty())
                .map(str::to_owned);
        }
    }

    pub fn settled(&mut self, thread: &str, turn: &str) -> bool {
        let mut unfinished = false;
        for c in self
            .items
            .values_mut()
            .filter(|c| c.thread == thread && c.turn == turn)
        {
            c.due = Some(Instant::now());
            unfinished = true;
        }
        unfinished
    }

    pub fn defer_stop(
        &mut self,
        thread: &str,
        turn: &str,
        status: &str,
        report: Option<runtime::Report>,
    ) {
        self.interrupted.push(Interrupted {
            thread: thread.to_owned(),
            turn: turn.to_owned(),
            report,
            status: Some(status.into()),
            error: None,
        });
    }

    pub fn restarted(&mut self, thread: &str) {
        // The old turn can still publish its report, but the row and its
        // Stop button now belong to the replacement turn.
        for stop in self.interrupted.iter_mut().filter(|s| s.thread == thread) {
            stop.status = None;
        }
    }

    fn finish_interrupts(&mut self, events: &Events) {
        self.interrupted.retain_mut(|stop| {
            if self.items.values().any(|c| stop.owns(c)) {
                return true;
            }
            if let Some(message) = stop.error {
                let report = stop.report.get_or_insert_default();
                report.failed = true;
                report.text = message.into();
            }
            if let Some(report) = stop.report.take() {
                events.emit(Signal::Report(report));
            }
            if let Some(status) = stop.status.take() {
                events.emit(Signal::Agent {
                    id: stop.thread.clone(),
                    description: String::new(),
                    status: if stop.error.is_some() {
                        "failed".into()
                    } else {
                        status
                    },
                });
            }
            false
        });
    }

    pub fn completed(&mut self, thread: &str, turn: &str, item: &Value, events: &Events) -> bool {
        let id = key(thread, turn, item["id"].as_str().unwrap_or(""));
        let Some(c) = self.items.remove(&id) else {
            return false;
        };
        if c.due.is_none() {
            return false;
        }
        if self.interrupted.iter().any(|stop| stop.owns(&c)) {
            return true;
        }
        let stopping = matches!(c.stop, Stop::Sent(..));
        let failed = item["status"] == "failed" && !stopping;
        let state = if stopping {
            "stopped"
        } else if failed {
            "failed"
        } else {
            "completed"
        };
        events.emit(Signal::Agent {
            id,
            description: "Background terminal".into(),
            status: state.into(),
        });
        let locations = crate::locations::find(
            item["aggregatedOutput"].as_str().unwrap_or_default(),
            item["cwd"].as_str().map(Path::new),
        );
        events.emit(Signal::Report(runtime::Report {
            name: "Background terminal".into(),
            step: super::step(&c.item, item, true).map(Box::new),
            failed,
            locations,
            text: format!("Background terminal {state}."),
            ..Default::default()
        }));
        true
    }

    pub fn tick(&mut self, pipe: &mut Pipe, sequence: &mut u64, events: &Events) -> Result<()> {
        self.finish_interrupts(events);
        if self
            .probe
            .as_ref()
            .is_some_and(|p| p.started.elapsed() >= RECHECK)
        {
            let probe = self.probe.take().unwrap();
            self.reconcile(probe, false, events);
        }
        if self.probe.is_some() {
            return Ok(());
        }
        let now = Instant::now();
        let Some(item) = self
            .items
            .values()
            .find(|c| c.due.is_some_and(|t| t <= now))
        else {
            return Ok(());
        };
        let mut probe = Probe {
            id: 0,
            thread: item.thread.clone(),
            started: now,
            pages: 0,
            items: self
                .items
                .iter()
                .filter(|(_, c)| c.thread == item.thread && c.due.is_some())
                .map(|(id, _)| id.clone())
                .collect(),
            live: HashMap::new(),
        };
        probe.request(sequence, None, pipe)?;
        self.probe = Some(probe);
        Ok(())
    }

    pub fn response(
        &mut self,
        v: &Value,
        pipe: &mut Pipe,
        sequence: &mut u64,
        events: &Events,
    ) -> Result<bool> {
        if let Some(id) = v["id"].as_u64()
            && let Some(key) = self.terminating.remove(&id)
        {
            // A command can exit before the acknowledgement. A late reply
            // must never settle or reject a subsequent retry.
            if let Some(c) = self.items.get_mut(&key)
                && matches!(c.stop, Stop::Sent(sent, _) if sent == id)
            {
                if !v["error"].is_null() {
                    c.stop = Stop::Rejected;
                }
                c.due = Some(Instant::now());
            }
            return Ok(true);
        }
        if !self.probe.as_ref().is_some_and(|p| v["id"] == p.id) {
            return Ok(false);
        }
        let mut probe = self.probe.take().unwrap();
        let page = &v["result"];
        let Some(items) = page["data"].as_array() else {
            self.reconcile(probe, false, events);
            return Ok(true);
        };
        for item in items {
            let id = item["itemId"].as_str().filter(|s| !s.is_empty());
            let process = item["processId"].as_str().filter(|s| !s.is_empty());
            let Some((id, process)) = id.zip(process) else {
                self.reconcile(probe, false, events);
                return Ok(true);
            };
            if let Some(other) = probe.live.insert(id.into(), process.into())
                && other != process
            {
                self.reconcile(probe, false, events);
                return Ok(true);
            }
        }
        if let Some(cursor) = page["nextCursor"].as_str().filter(|s| !s.is_empty()) {
            if probe.pages < 32 {
                probe.request(sequence, Some(cursor), pipe)?;
                self.probe = Some(probe);
            } else {
                self.reconcile(probe, false, events);
            }
        } else {
            for target in self.reconcile(probe, true, events) {
                self.terminate(target, pipe, sequence)?;
            }
        }
        Ok(true)
    }

    fn reconcile(&mut self, probe: Probe, valid: bool, events: &Events) -> Vec<Target> {
        const UNKNOWN: &str =
            "Codex could not confirm whether a background terminal is still running.";
        const STILL_RUNNING: &str =
            "A Codex command is still running. You can try stopping its terminal in Agents.";
        let mut unavailable = false;
        let mut terminate = Vec::new();
        for id in probe.items {
            let Some(c) = self.items.get_mut(&id) else {
                continue;
            };
            let owner = self.interrupted.iter_mut().find(|stop| stop.owns(c));
            let process = probe
                .live
                .get(&c.item)
                .filter(|pid| valid && c.process.as_ref().is_none_or(|old| old == *pid));
            if let Some(process) = process {
                let target = Target {
                    id,
                    run: process.clone(),
                };
                c.process = Some(process.clone());
                match c.stop {
                    Stop::Idle if owner.is_some() => {
                        terminate.push(target);
                        continue;
                    }
                    Stop::Sent(_, at) if at.elapsed() < STOP_TIMEOUT => {
                        c.due = Some(Instant::now() + Duration::from_millis(200));
                        continue;
                    }
                    Stop::Idle if c.visible => {
                        c.due = Some(Instant::now() + RECHECK);
                        continue;
                    }
                    Stop::Idle => {}
                    Stop::Rejected | Stop::Sent(..) => {
                        if let Some(owner) = owner {
                            owner.error = Some(STILL_RUNNING);
                        } else {
                            events.emit(Signal::Notice(STILL_RUNNING.into()));
                        }
                        c.stop = Stop::Idle;
                    }
                }
                // Failed child cleanup leaves the surviving terminal available
                // for a separate, explicitly targeted retry.
                c.visible = true;
                events.emit(Signal::Agent {
                    id: target.id.clone(),
                    description: format!("Background terminal · {process}"),
                    status: "running".into(),
                });
                events.emit(Signal::Target(target));
                c.due = Some(Instant::now() + RECHECK);
            } else {
                if !valid {
                    if let Some(owner) = owner {
                        owner.error = Some(UNKNOWN);
                    } else {
                        unavailable = true;
                    }
                }
                if c.visible {
                    let state = if !valid {
                        "disconnected"
                    } else if matches!(c.stop, Stop::Sent(..)) {
                        "stopped"
                    } else {
                        "finished"
                    };
                    events.emit(Signal::Agent {
                        id: id.clone(),
                        description: String::new(),
                        status: state.into(),
                    });
                }
                self.items.remove(&id);
            }
        }
        if unavailable {
            events.emit(Signal::Report(runtime::Report {
                failed: true,
                text: UNKNOWN.into(),
                ..Default::default()
            }));
        }
        terminate
    }

    pub fn stop(&mut self, target: Target, pipe: &mut Pipe, sequence: &mut u64) -> Result<()> {
        if self.items.get(&target.id).is_some_and(|c| c.visible) {
            self.terminate(target, pipe, sequence)?;
        }
        Ok(())
    }

    fn terminate(&mut self, target: Target, pipe: &mut Pipe, sequence: &mut u64) -> Result<()> {
        let Some(c) = self.items.get_mut(&target.id) else {
            return Ok(());
        };
        if !matches!(c.stop, Stop::Idle) || c.process.as_ref() != Some(&target.run) {
            return Ok(());
        }
        *sequence += 1;
        pipe.send_owned(
            json!({"id":*sequence, "method":"thread/backgroundTerminals/terminate",
            "params":{"threadId":c.thread,"processId":target.run}}),
        )?;
        let now = Instant::now();
        c.stop = Stop::Sent(*sequence, now);
        c.due = Some(now + STOP_TIMEOUT);
        self.terminating.insert(*sequence, target.id);
        Ok(())
    }
}
