//! A missing command completion does not prove a shell is still running.
//! Match unfinished items to Codex's own background terminals. Never adopt
//! an unrelated process from a resumed thread, or send an OS signal by PID.
use super::*;

const RECHECK: Duration = Duration::from_secs(10);

#[derive(Default)]
pub(super) struct Terminals {
    items: HashMap<String, CommandItem>,
    probe: Option<Probe>,
}

struct CommandItem {
    thread: String,
    turn: String,
    item: String,
    process: Option<String>,
    due: Option<Instant>,
    confirmed: bool,
    stopping: bool,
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
        self.items.values().any(|c| c.due.is_some())
    }

    pub fn started(&mut self, thread: &str, turn: &str, item: &Value) {
        let Some(id) = item["id"].as_str().filter(|s| !s.is_empty()) else {
            return;
        };
        // Input written to an existing terminal is a separate tool call.
        if item["source"] == "unifiedExecInteraction" {
            return;
        }
        self.items
            .entry(key(thread, turn, id))
            .or_insert_with(|| CommandItem {
                thread: thread.to_owned(),
                turn: turn.to_owned(),
                item: id.to_owned(),
                process: item["processId"].as_str().map(str::to_owned),
                due: None,
                confirmed: false,
                stopping: false,
            });
    }

    pub fn settled(&mut self, thread: &str, turn: &str) {
        for c in self
            .items
            .values_mut()
            .filter(|c| c.thread == thread && c.turn == turn)
        {
            c.due = Some(Instant::now());
        }
    }

    pub fn completed(&mut self, thread: &str, turn: &str, item: &Value, events: &Events) -> bool {
        let id = key(thread, turn, item["id"].as_str().unwrap_or(""));
        let Some(c) = self.items.remove(&id) else {
            return false;
        };
        if c.due.is_none() {
            return false;
        }
        let failed = item["status"] == "failed" && !c.stopping;
        let state = if c.stopping {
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
            failed,
            locations,
            text: format!("Background terminal {state}."),
            ..Default::default()
        }));
        true
    }

    pub fn tick(&mut self, pipe: &mut Pipe, sequence: &mut u64, events: &Events) -> Result<()> {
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
            if let (Some(id), Some(process)) = (item["itemId"].as_str(), item["processId"].as_str())
                && !process.is_empty()
            {
                probe.live.insert(id.into(), process.into());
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
            self.reconcile(probe, true, events);
        }
        Ok(true)
    }

    fn reconcile(&mut self, probe: Probe, valid: bool, events: &Events) {
        let mut unavailable = false;
        for id in probe.items {
            let Some(c) = self.items.get_mut(&id) else {
                continue;
            };
            let process = probe
                .live
                .get(&c.item)
                .filter(|pid| valid && c.process.as_ref().is_none_or(|old| old == *pid));
            if let Some(process) = process {
                if !c.confirmed {
                    c.confirmed = true;
                    c.process = Some(process.clone());
                    events.emit(Signal::Agent {
                        id: id.clone(),
                        description: format!("Background terminal · {process}"),
                        status: "running".into(),
                    });
                    events.emit(Signal::Target(Target {
                        id,
                        run: process.clone(),
                    }));
                }
                c.due = Some(Instant::now() + RECHECK);
            } else {
                unavailable |= !valid;
                if c.confirmed {
                    let state = if !valid {
                        "disconnected"
                    } else if c.stopping {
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
                text: "Codex could not confirm whether a background terminal is still running."
                    .into(),
                ..Default::default()
            }));
        }
    }

    pub fn stop_params(&self, target: &Target) -> Option<Value> {
        let c = self.items.get(&target.id)?;
        (c.confirmed && c.process.as_ref() == Some(&target.run))
            .then(|| json!({"threadId":c.thread,"processId":target.run}))
    }

    pub fn stopping(&mut self, target: &Target) {
        if let Some(c) = self.items.get_mut(&target.id)
            && c.process.as_ref() == Some(&target.run)
        {
            c.stopping = true;
            c.due = Some(Instant::now());
        }
    }
}
