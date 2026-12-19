//! Local, session-scoped orchestration. Only the desktop mutates this journal.
//! Provider threads own their pipes, never the chat queue or the desk.
pub(crate) mod commands;
mod copy;
mod evidence;
pub(crate) mod harness;
mod runner;
#[cfg(test)]
pub(crate) mod tests;

use crate::{
    model::{self, BOTH, Profile, Provider, Session},
    provider::{Installation, Signal},
};
use anyhow::{Context, Result, bail, ensure};
use commands::{Access, Assignment, Role};
use evidence::{Packet, Verdict};
pub use runner::Controller;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};

fn uid() -> String {
    uuid::Uuid::new_v4().to_string()
}
pub fn now() -> i64 {
    chrono::Utc::now().timestamp()
}
pub fn other(p: Provider) -> Provider {
    BOTH[1 - p as usize]
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum Policy {
    Delegate,
    Review,
    Council,
    Collaborate,
    Swarm,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Plan {
    pub policy: Policy,
    pub lead: Provider,
    pub target: Provider,
    pub paths: Vec<String>,
    pub brief: String,
    pub constraints: String,
    pub criteria: String,
    pub turns: usize,
    pub minutes: i64,
    pub rounds: usize,
    pub workers: usize,
    pub depth: usize,
    pub reserve_usd: f64,
    pub budget_usd: f64,
    pub copies: bool,
}
impl Default for Plan {
    fn default() -> Self {
        Self {
            policy: Policy::Review,
            lead: Provider::Claude,
            target: Provider::Codex,
            paths: vec![],
            brief: "Inspect the saved change for regressions and missing boundary cases.".into(),
            criteria: "Verify the change, report checks and remaining uncertainty.".into(),
            constraints: String::new(),
            turns: 7,
            minutes: 30,
            rounds: 2,
            workers: 2,
            depth: 1,
            reserve_usd: 1.,
            budget_usd: 7.,
            copies: false,
        }
    }
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum State {
    Queued,
    Running,
    Waiting,
    Blocked,
    Completed,
    Failed,
    Stopping,
    Cancelled,
    Interrupted,
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum DeliveryState {
    Pending,
    Claimed,
    Acknowledged,
    Discarded,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Delivery {
    pub task: String,
    pub attempt: String,
    pub result: String,
    pub recipient: String,
    pub state: DeliveryState,
    claim: Option<String>,
    pub evidence: String,
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Task {
    pub id: String,
    pub attempt: String,
    pub parent: Option<String>,
    pub owner: Provider,
    pub recipient: String,
    pub role: Role,
    pub access: Access,
    pub brief: String,
    pub paths: Vec<String>,
    pub acceptance: Vec<String>,
    pub depends_on: Vec<String>,
    pub workspace: Vec<PathBuf>,
    pub state: State,
    pub reason: String,
    pub thread: Option<String>,
    pub run: String,
    pub native: BTreeMap<String, (String, String)>,
    pub files: BTreeSet<PathBuf>,
    pub foreground: bool,
    pub approvals: usize,
    pub reply: String,
    pub submitted: Option<String>,
    pub revision: Option<String>,
    pub started: i64,
    pub ended: i64,
    pub launches: usize,
    pub received: bool,
    pub depth: usize,
    pub instructions: String,
    pub tokens: u64,
    pub follow_up: String,
    #[serde(default)]
    last_usd: f64,
    #[serde(skip)]
    waiting_on_tool: bool,
}
impl Task {
    fn new(assignment: Assignment, parent: Option<&Task>, folders: &[PathBuf]) -> Self {
        Self {
            id: uid(),
            attempt: uid(),
            parent: parent.map(|t| t.id.clone()),
            owner: assignment.target,
            recipient: parent.map_or_else(|| "user".into(), |t| t.id.clone()),
            role: assignment.role,
            access: assignment.access,
            brief: assignment.brief,
            paths: assignment.paths,
            acceptance: assignment.acceptance,
            depends_on: assignment.depends_on,
            workspace: folders.to_vec(),
            state: State::Queued,
            reason: String::new(),
            thread: None,
            run: String::new(),
            native: Default::default(),
            files: Default::default(),
            foreground: false,
            approvals: 0,
            reply: String::new(),
            submitted: None,
            revision: None,
            started: 0,
            ended: 0,
            launches: 0,
            received: false,
            depth: parent.map_or(0, |t| t.depth + 1),
            instructions: String::new(),
            tokens: 0,
            follow_up: String::new(),
            last_usd: 0.,
            waiting_on_tool: false,
        }
    }
    pub fn active(&self) -> bool {
        matches!(self.state, State::Running | State::Stopping)
    }
    pub fn review(&self) -> bool {
        self.role == Role::Review
    }
    fn uses_worker_slot(&self) -> bool {
        self.active() && !self.waiting_on_tool
    }
    fn settled(&self) -> bool {
        self.approvals == 0
            && self
                .native
                .values()
                .all(|(_, s)| matches!(s.as_str(), "completed" | "succeeded"))
    }
}
#[derive(Clone, Serialize, Deserialize)]
struct Receipt {
    command: Value,
    task: String,
}
#[derive(Clone, Serialize, Deserialize)]
struct Capacity {
    slots: usize,
    until: i64,
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Flow {
    version: u32,
    pub id: String,
    pub session: String,
    pub objective: String,
    pub plan: Plan,
    pub profiles: [Profile; 2],
    pub tasks: Vec<Task>,
    pub deliveries: Vec<Delivery>,
    receipts: BTreeMap<String, Receipt>,
    pub started: i64,
    pub turns: usize,
    pub spent: f64,
    pub estimated: f64,
    pub paused: String,
    pub handoffs: Vec<(Provider, Provider, String)>,
    pub stopped: bool,
    pub published: bool,
    capacity: [Capacity; 2],
    pub history: BTreeMap<String, String>,
    pub latest_review: Option<usize>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
struct Ticket {
    flow: String,
    index: usize,
    id: String,
    attempt: String,
    run: String,
    provider: Provider,
}
impl Flow {
    #[cfg(test)]
    pub fn new(s: &Session, plan: Plan) -> Result<Self> {
        Self::with_profiles(s, plan, s.order.profiles.clone())
    }

    pub fn with_profiles(s: &Session, plan: Plan, mut profiles: [Profile; 2]) -> Result<Self> {
        ensure!(
            !s.draft.text.trim().is_empty()
                && !s.draft.text.trim_start().starts_with('/')
                && s.draft.images.is_empty()
                && s.draft.markdown.is_empty(),
            "Use a plain text request. Send commands and attachments in ordinary chat."
        );
        ensure!(
            !s.folders.is_empty() && s.folders == model::folders(&s.folders)?,
            "Check working folders"
        );
        ensure!(
            !plan.paths.is_empty() && plan.paths.len() <= 32,
            "List 1–32 saved files"
        );
        ensure!(
            !plan.brief.trim().is_empty() && !plan.criteria.trim().is_empty(),
            "Add an assignment and acceptance criteria"
        );
        ensure!(
            plan.turns >= 3
                && plan.minutes > 0
                && plan.rounds > 0
                && plan.workers > 0
                && plan.depth > 0
                && plan.reserve_usd > 0.
                && plan.budget_usd >= plan.reserve_usd,
            "Check workflow limits"
        );
        let minimum = if matches!(plan.policy, Policy::Swarm | Policy::Collaborate) {
            4
        } else {
            3
        };
        ensure!(
            plan.turns >= minimum && plan.budget_usd + 1e-8 >= minimum as f64 * plan.reserve_usd,
            "Allow at least {minimum} launches for the selected workers and lead response"
        );
        for value in [
            &s.draft.text,
            &plan.brief,
            &plan.constraints,
            &plan.criteria,
        ] {
            evidence::safe(value)?;
            ensure!(
                value.len() <= 16000,
                "Narrow the request to fit the transfer"
            );
        }
        for p in BOTH {
            let profile = &mut profiles[p as usize];
            if p == plan.lead {
                evidence::safe(&profile.steering)?;
            } else {
                profile.project_rules.clear();
                profile.steering.clear();
            }
            ensure!(
                profile.safe_default(p) && profile.mode != "auto",
                "Choose a supported, bounded permission mode for {}",
                p.name()
            );
        }
        let root = Task::new(
            Assignment::seed(
                &plan,
                plan.lead,
                Role::General,
                Access::Workspace,
                s.draft.text.clone(),
            ),
            None,
            &s.folders,
        );
        let mut f = Self {
            version: 1,
            id: uid(),
            session: s.id.clone(),
            objective: s.draft.text.clone(),
            profiles,
            started: now(),
            turns: 0,
            spent: 0.,
            estimated: 0.,
            paused: String::new(),
            stopped: false,
            published: false,
            handoffs: vec![],
            capacity: BOTH.map(|_| Capacity {
                slots: plan.workers,
                until: 0,
            }),
            history: Default::default(),
            tasks: vec![root],
            deliveries: vec![],
            receipts: Default::default(),
            latest_review: None,
            plan,
        };
        let p = &f.plan;
        let role = match p.policy {
            Policy::Council | Policy::Review => Role::Review,
            Policy::Delegate if p.copies => Role::Implementation,
            _ => Role::Research,
        };
        let mut seeds = vec![(p.target, role, p.brief.clone())];
        if matches!(p.policy, Policy::Collaborate | Policy::Swarm) {
            seeds = vec![
                (
                    p.lead,
                    Role::Design,
                    "Analyze the implementation and propose the smallest safe change.".into(),
                ),
                (other(p.lead), Role::Test, p.brief.clone()),
            ];
        }
        for (target, role, brief) in seeds {
            let access = if role == Role::Implementation {
                Access::Copy
            } else {
                Access::ReadOnly
            };
            let a = Assignment::seed(&f.plan, target, role, access, brief);
            f.insert(0, a)?;
        }
        Ok(f)
    }
    pub fn check(&self, info: &[Installation; 2]) -> Result<()> {
        for p in BOTH {
            let i = &info[p as usize];
            ensure!(
                i.signed_in
                    && i.fingerprint.is_some()
                    && crate::process::fingerprint(&i.exe) == i.fingerprint,
                "Check {} installation and sign-in under Providers",
                p.name()
            );
            self.profiles[p as usize].check(p, &i.models, false)?;
        }
        Ok(())
    }
    fn current(&self, t: &Ticket) -> Result<()> {
        ensure!(
            self.id == t.flow
                && self.tasks.get(t.index).is_some_and(|job| job.id == t.id
                    && job.owner == t.provider
                    && job.attempt == t.attempt
                    && job.run == t.run
                    && job.state == State::Running),
            "Expired workflow grant"
        );
        Ok(())
    }
    fn children(&self, i: usize) -> impl Iterator<Item = &Task> {
        self.tasks
            .iter()
            .filter(move |t| t.parent.as_ref() == Some(&self.tasks[i].id))
    }
    fn available(&self, i: usize) -> bool {
        let task = &self.tasks[i];
        if task.state == State::Waiting {
            return self.children(i).all(|c| c.state == State::Completed)
                && self
                    .deliveries
                    .iter()
                    .any(|d| d.recipient == task.id && d.state == DeliveryState::Pending);
        }
        if task.state != State::Queued {
            return false;
        }
        if i == 0 {
            return true;
        }
        if task.depends_on.iter().any(|id| {
            !self
                .tasks
                .iter()
                .any(|d| &d.id == id && d.state == State::Completed)
        }) {
            return false;
        }
        // A writer's foreground reply is not a barrier. The native pipe must have
        // drained, and any required copy must have been accepted by the user.
        if task.review()
            && self.tasks.iter().any(|d| {
                d.access != Access::ReadOnly
                    && (d.active()
                        || d.state == State::Queued
                        || d.state == State::Blocked
                        || d.state == State::Interrupted
                        || d.state == State::Failed
                        || d.state == State::Cancelled)
            })
        {
            return false;
        }
        true
    }
    fn limit(&self, at: i64) -> Option<&'static str> {
        if self.turns >= self.plan.turns {
            Some("Turn limit reached")
        } else if at - self.started >= self.plan.minutes * 60 {
            Some("Time limit reached")
        } else if self.estimated.max(self.spent) + self.plan.reserve_usd
            > self.plan.budget_usd + 1e-8
        {
            Some("Estimated spend limit reached")
        } else {
            None
        }
    }
    fn next(&self, at: i64) -> Option<usize> {
        if self.stopped || !self.paused.is_empty() || self.limit(at).is_some() {
            return None;
        }
        let workers = self
            .tasks
            .iter()
            .skip(1)
            .filter(|t| t.uses_worker_slot())
            .count();
        (0..self.tasks.len()).find(|&i| {
            let p = self.tasks[i].owner;
            let cap = &self.capacity[p as usize];
            self.available(i)
                && cap.until <= at
                && (i == 0
                    || workers < self.plan.workers
                        && self
                            .tasks
                            .iter()
                            .skip(1)
                            .filter(|t| t.uses_worker_slot() && t.owner == p)
                            .count()
                            < cap.slots)
        })
    }
    fn dispatch(&mut self, i: usize, at: i64) -> Result<Ticket> {
        ensure!(self.next(at) == Some(i), "Task is blocked");
        let t = &mut self.tasks[i];
        t.state = State::Running;
        t.waiting_on_tool = false;
        t.run = uid();
        t.started = at;
        t.ended = 0;
        t.foreground = false;
        t.received = false;
        t.submitted = None;
        t.launches += 1;
        t.native.clear();
        t.reason = "Connecting".into();
        self.turns += 1;
        self.estimated += self.plan.reserve_usd;
        for d in &mut self.deliveries {
            if d.recipient == t.id && d.state == DeliveryState::Pending {
                d.state = DeliveryState::Claimed;
                d.claim = Some(t.run.clone());
            }
        }
        Ok(Ticket {
            index: i,
            flow: self.id.clone(),
            id: t.id.clone(),
            provider: t.owner,
            run: t.run.clone(),
            attempt: t.attempt.clone(),
        })
    }
    fn ack(&mut self, ticket: &Ticket, only: Option<&str>) -> Result<()> {
        self.current(ticket)?;
        self.tasks[ticket.index].received = true;
        for d in &mut self.deliveries {
            if d.recipient == ticket.id
                && d.claim.as_ref() == Some(&ticket.run)
                && d.state == DeliveryState::Claimed
                && only.is_none_or(|id| id == d.result)
            {
                d.state = DeliveryState::Acknowledged;
            }
        }
        Ok(())
    }
    fn observe(&mut self, key: &Ticket, event: &Signal) -> Result<()> {
        self.current(key)?;
        let t = &mut self.tasks[key.index];
        match event {
            Signal::Detached(None) => {
                t.foreground = true;
                t.reason = "Foreground replied · waiting for native work".into();
            }
            Signal::Detached(Some(e)) | Signal::Wake(Some(e)) | Signal::Rejected(e) => bail!("{e}"),
            Signal::Thread(id) => {
                t.thread = Some(id.clone());
                if key.provider == Provider::Codex {
                    self.ack(key, None)?;
                }
            }
            Signal::Agent {
                id,
                description,
                status,
            } => {
                t.native
                    .insert(id.clone(), (description.clone(), status.clone()));
            }
            Signal::AgentMoved(old, new) => {
                if let Some(row) = t.native.remove(old) {
                    t.native.insert(new.clone(), row);
                }
            }
            Signal::Ask(_) => t.approvals += 1,
            Signal::File(path) => {
                t.files.insert(path.clone());
            }
            Signal::Report(r) => {
                ensure!(!r.failed, "Native worker failed · {}", r.name);
                t.files.extend(r.files.clone());
            }
            Signal::Step(s) => {
                t.reason = if s.result.is_none() {
                    s.doing.clone()
                } else {
                    s.done.clone()
                }
            }
            Signal::Activity(s) | Signal::Notice(s) => t.reason = s.clone(),
            Signal::ClaudeUsage(r) => {
                if let Some(usd) = r.usd {
                    let delta = if r.restored {
                        (usd - t.last_usd).max(0.)
                    } else {
                        usd
                    };
                    t.last_usd = usd;
                    self.spent += delta;
                }
            }
            Signal::Usage(u) => t.tokens = u.used.unwrap_or(t.tokens),
            Signal::CodexUsage { last: Some(v), .. } => t.tokens = v.total(),
            Signal::Limits(w) if w.iter().any(|x| x.used.is_some_and(|u| u >= 100.)) => {
                self.pressure(key.provider, now())
            }
            _ => {}
        }
        Ok(())
    }
    fn pressure(&mut self, p: Provider, at: i64) {
        let cap = &mut self.capacity[p as usize];
        cap.slots = (cap.slots / 2).max(1);
        cap.until = at + 30;
    }
    fn packet(&self, i: usize) -> Result<Packet> {
        Packet::capture(&self.tasks[i].workspace, &self.tasks[i].paths)
    }
    fn settle(&mut self, key: &Ticket, reply: &str, packet: Option<&Packet>) -> Result<()> {
        self.current(key)?;
        let i = key.index;
        ensure!(
            self.tasks[i].settled(),
            "Native worker failed, stopped or has unknown completion"
        );
        self.ack(key, None)?;
        let waiting = self.children(i).any(|c| c.state != State::Completed)
            || self
                .deliveries
                .iter()
                .any(|d| d.recipient == key.id && d.state == DeliveryState::Pending);
        let answer = if i == 0 && !reply.trim().is_empty() {
            reply.to_owned()
        } else {
            self.tasks[i]
                .submitted
                .clone()
                .unwrap_or_else(|| reply.to_owned())
        };
        ensure!(
            (waiting || !answer.trim().is_empty()) && answer.len() <= 65536,
            "Missing or oversized final reply"
        );
        evidence::safe(&answer)?;
        let cap = &mut self.capacity[key.provider as usize];
        if now() >= cap.until {
            cap.slots = (cap.slots + 1).min(self.plan.workers);
        }
        let t = &mut self.tasks[i];
        t.ended = now();
        t.foreground = true;
        t.reply = answer.clone();
        t.reason.clear();
        t.follow_up.clear();
        if let Some(packet) = packet {
            t.revision = Some(packet.revision.clone());
        }
        if waiting {
            self.tasks[i].state = State::Waiting;
            self.tasks[i].reason = "Waiting for required assignments and delivery".into();
            return Ok(());
        }
        if i == 0 {
            if let Some(index) = self.latest_review {
                let review = &self.tasks[index];
                let revision = review
                    .revision
                    .as_deref()
                    .context("Review revision missing")?;
                let fresh = packet.is_some_and(|p| p.revision == revision);
                let verdict = Verdict::parse(&review.reply, revision)?;
                if !fresh || self.plan.policy == Policy::Council && verdict.verdict != "agree" {
                    self.tasks[0].state = State::Waiting;
                    if self.tasks.iter().filter(|t| t.review()).count() >= self.plan.rounds {
                        self.tasks[0].state = State::Blocked;
                        self.paused =
                            "Review limit reached. Inspect findings and revision changes.".into();
                    } else {
                        let a = Assignment::seed(
                            &self.plan,
                            self.plan.target,
                            Role::Review,
                            Access::ReadOnly,
                            self.plan.brief.clone(),
                        );
                        self.insert(0, a)?;
                    }
                    return Ok(());
                }
            }
            self.tasks[i].state = State::Completed;
            return Ok(());
        }
        if self.tasks[i].review() {
            let revision = self.tasks[i]
                .revision
                .as_deref()
                .context("Missing frozen revision")?;
            let verdict = Verdict::parse(&answer, revision)?;
            self.latest_review = Some(i);
            if verdict.verdict == "insufficient" {
                self.paused =
                    "Insufficient evidence. Supply the missing evidence before resuming.".into();
            }
        }
        let t = &mut self.tasks[i];
        t.state = State::Completed;
        self.deliveries.push(Delivery {
            task: t.id.clone(),
            attempt: t.attempt.clone(),
            result: uid(),
            recipient: t.recipient.clone(),
            state: DeliveryState::Pending,
            claim: None,
            evidence: answer,
        });
        Ok(())
    }
    fn cancel(&mut self, i: usize) {
        let mut ids = BTreeSet::from([self.tasks[i].id.clone()]);
        loop {
            let size = ids.len();
            for t in &self.tasks {
                if t.parent.as_ref().is_some_and(|p| ids.contains(p))
                    || t.depends_on.iter().any(|p| ids.contains(p))
                {
                    ids.insert(t.id.clone());
                }
            }
            if ids.len() == size {
                break;
            }
        }
        if i == 0 {
            self.stopped = true;
        }
        for t in &mut self.tasks {
            if ids.contains(&t.id) {
                t.state = if t.active() {
                    State::Stopping
                } else {
                    State::Cancelled
                };
                t.reason = "Stop requested · saved edits remain".into();
            }
        }
        for d in &mut self.deliveries {
            if (ids.contains(&d.task) || ids.contains(&d.recipient))
                && d.state != DeliveryState::Acknowledged
            {
                d.state = DeliveryState::Discarded;
            }
        }
    }
    fn save(&self, path: &Path) -> Result<()> {
        let dir = path.parent().context("Missing journal directory")?;
        fs::create_dir_all(dir)?;
        let mut file = tempfile::NamedTempFile::new_in(dir)?;
        serde_json::to_writer(&mut file, self)?;
        file.as_file().sync_all()?;
        file.persist(path)?;
        #[cfg(unix)]
        fs::File::open(dir)?.sync_all()?;
        Ok(())
    }
}

impl Flow {
    pub fn preview(&self) -> Result<String> {
        let packet = self.packet(0)?;
        Ok(format!(
            "Approved evidence · {}\n{}",
            packet.revision, packet.text
        ))
    }
    pub fn preview_transfer(
        &self,
        s: &Session,
        include: bool,
    ) -> Result<(String, BTreeMap<String, String>)> {
        let unresolved = self
            .tasks
            .iter()
            .skip(1)
            .filter(|t| t.state != State::Completed)
            .map(|t| {
                json!({
                    "task":t.id,"state":t.state,"role":t.role,"owner":t.owner,
                    "assignment":t.brief,"acceptance":t.acceptance,"paths":t.paths
                })
            })
            .collect::<Vec<_>>();
        let mut summary=json!({
            "objective":self.objective,"current_request":self.tasks[0].brief,
            "constraints":self.plan.constraints,"acceptance":self.plan.criteria,
            "files":self.plan.paths,"unresolved":unresolved,
            "latest_decision":self.tasks[0].reply,"reported_changes":self.tasks[0].files,
            "pending_results":self.deliveries.iter().filter(|d|d.state==DeliveryState::Pending).map(|d|&d.result).collect::<Vec<_>>()
        }).to_string();
        ensure!(
            summary.len() <= 24000,
            "Essential context exceeds 24 KB. Narrow the transfer."
        );
        let mut history = BTreeMap::new();
        let mut omitted = 0;
        if include {
            for (n, item) in s
                .history
                .iter()
                .enumerate()
                .rev()
                .take_while(|(_, e)| e.cleared_providers().is_none())
            {
                let reference = format!("entry-{n}");
                let text =
                    json!({"author":item.author,"body":item.body,"files":item.files}).to_string();
                if history.len() >= 24 || text.len() > 16000 || evidence::safe(&text).is_err() {
                    omitted += 1;
                    continue;
                }
                if summary.len() + text.len() < 27000 {
                    summary.push_str(&format!("\n{reference} {text}"));
                } else {
                    summary.push_str(&format!(
                        "\n{reference} · retrieve via initd_status history_ref"
                    ));
                    omitted += 1;
                }
                history.insert(reference, text);
            }
        } else {
            omitted = s.history.len();
        }
        summary.push_str(&format!("\n{omitted} history items omitted from this preview. Earlier contexts, images and unsent drafts excluded."));
        evidence::safe(&summary)?;
        Ok((summary, history))
    }
}
