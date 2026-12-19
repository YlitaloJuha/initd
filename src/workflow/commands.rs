use super::*;

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    Implementation,
    Research,
    Review,
    Design,
    Test,
    General,
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum Access {
    #[default]
    ReadOnly,
    Copy,
    Workspace,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Assignment {
    request_key: String,
    #[serde(deserialize_with = "target")]
    pub target: Provider,
    pub role: Role,
    pub brief: String,
    #[serde(default)]
    pub depends_on: Vec<String>,
    pub paths: Vec<String>,
    #[serde(default)]
    pub access: Access,
    #[serde(default)]
    mode: Option<String>,
    pub acceptance: Vec<String>,
    #[serde(default)]
    model: Option<String>,
}
fn target<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Provider, D::Error> {
    match String::deserialize(d)?.as_str() {
        "claude" => Ok(Provider::Claude),
        "codex" => Ok(Provider::Codex),
        _ => Err(serde::de::Error::custom("Target unavailable")),
    }
}
impl Assignment {
    pub(super) fn seed(
        p: &Plan,
        target: Provider,
        role: Role,
        access: Access,
        brief: String,
    ) -> Self {
        Self {
            request_key: uid(),
            target,
            role,
            brief,
            access,
            depends_on: vec![],
            paths: p.paths.clone(),
            mode: None,
            model: None,
            acceptance: vec![p.criteria.clone()],
        }
    }
}
impl Flow {
    pub(super) fn insert(&mut self, parent: usize, a: Assignment) -> Result<usize> {
        let owner = &self.tasks[parent];
        ensure!(
            !self.stopped
                && owner.depth < self.plan.depth
                && !owner.review()
                && owner.access != Access::Copy
                && (owner.access != Access::ReadOnly || a.access == Access::ReadOnly),
            "Delegation not granted"
        );
        ensure!(
            !a.request_key.trim().is_empty()
                && !a.brief.trim().is_empty()
                && !a.acceptance.is_empty()
                && a.acceptance.iter().all(|v| !v.trim().is_empty()),
            "Supply a key, brief and acceptance criteria"
        );
        ensure!(
            a.mode
                .as_deref()
                .is_none_or(|m| matches!(m, "async" | "wait")),
            "Unsupported delivery mode"
        );
        ensure!(
            a.model
                .as_ref()
                .is_none_or(|m| m == &self.profiles[a.target as usize].model),
            "Requested model is outside the grant"
        );
        ensure!(
            a.access == Access::ReadOnly
                || a.access == Access::Copy
                    && self.plan.copies
                    && a.role != Role::Review
                    && !matches!(
                        self.profiles[owner.owner as usize].mode.as_str(),
                        "read-only" | "plan"
                    )
                    && !matches!(
                        self.profiles[a.target as usize].mode.as_str(),
                        "read-only" | "plan"
                    ),
            "Access exceeds grant"
        );
        ensure!(
            !a.paths.is_empty() && a.paths.iter().all(|path| owner.paths.contains(path)),
            "Use only approved file paths"
        );
        // Edges only point to earlier siblings. This also excludes the waiting
        // parent and every ancestor, without trusting caller-supplied parent IDs.
        ensure!(
            a.depends_on.iter().all(|id| self
                .children(parent)
                .any(|c| &c.id == id && (!c.review() || a.access == Access::ReadOnly))),
            "Unknown or cyclic dependency"
        );
        ensure!(
            self.tasks.len() < self.plan.turns && self.limit(now()).is_none(),
            "Launch budget exhausted"
        );
        if a.role == Role::Review {
            ensure!(
                parent == 0
                    && a.paths == self.plan.paths
                    && self.tasks.iter().filter(|c| c.review()).count() < self.plan.rounds
                    && !self
                        .tasks
                        .iter()
                        .any(|c| c.review() && c.state != State::Completed),
                "A current full-scope review is already scheduled or the limit was reached"
            );
        }
        evidence::safe(&a.brief)?;
        let mut t = Task::new(a, Some(owner), &owner.workspace);
        if t.review() {
            t.reason = "Waiting for writers and approvals".into();
        }
        self.tasks.push(t);
        Ok(self.tasks.len() - 1)
    }
    fn child_index(&self, key: &Ticket, id: &str) -> Result<usize> {
        self.tasks
            .iter()
            .position(|t| t.parent.as_ref() == Some(&key.id) && t.id == id)
            .context("No such managed child under this grant")
    }
    fn details(&self, i: usize) -> Value {
        let t = &self.tasks[i];
        json!({
            "task_id": t.id,
            "provider": t.owner.cli(),
            "model": self.profiles[t.owner as usize].model,
            "access": t.access, "state": t.state, "blocker": t.reason,
            "approvals": t.approvals, "revision": t.revision,
            "result": (t.state==State::Completed).then_some(&t.reply),
            "next": if t.review() {
                "End this turn so writers can settle. Review will wake you."
            } else {
                "Continue independent work or end your turn. The result will wake you."
            }
        })
    }

    fn capabilities(&self, caller: &Task) -> Value {
        let providers=BOTH.map(|p|{
            let profile=&self.profiles[p as usize];
            json!({
                "target":p.cli(),"model":profile.model,"effort":profile.effort,
                "fast":profile.fast,"permission":profile.mode,
                "native":if p==Provider::Claude{"Agent, stop_task when reported"}else{"native child, turn/interrupt when reported"},
                "available_after":self.capacity[p as usize].until
            })
        });
        json!({
            "providers":providers, "copy":self.plan.copies&&caller.access==Access::Workspace,
            "access":caller.access,"granted_paths":caller.paths,
            "remaining_depth":self.plan.depth-caller.depth,
            "remaining_turns":self.plan.turns-self.turns,
            "remaining_seconds":self.started+self.plan.minutes*60-now(),
            "remaining_estimated_usd":self.plan.budget_usd-self.estimated.max(self.spent),
            "remaining_reviews":self.plan.rounds-self.tasks.iter().filter(|c|c.review()).count()
        })
    }
    pub(super) fn command(&mut self, key: &Ticket, params: &Value) -> Result<Value> {
        self.current(key)?;
        let name = params["name"].as_str().context("Missing operation")?;
        let args = params.get("arguments").cloned().unwrap_or(json!({}));
        let fields = args.as_object().context("Expected arguments")?;
        let schema = tools()["tools"]
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["name"] == name)
            .context("Unknown tool")?["inputSchema"]
            .clone();
        ensure!(
            fields.keys().all(|f| schema["properties"].get(f).is_some()),
            "Unsupported setting or identity"
        );
        for key in schema["required"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
        {
            ensure!(fields.contains_key(key), "Required field {key} is missing");
        }
        let get = |k: &str| {
            args[k]
                .as_str()
                .filter(|v| !v.trim().is_empty())
                .with_context(|| format!("Missing {k}"))
        };
        let child = || self.child_index(key, get("task_id")?);
        let caller = &self.tasks[key.index];
        match name {
            "initd_capabilities" => Ok(self.capabilities(caller)),
            "initd_status" | "initd_wait" => {
                if args.get("history_ref").is_some() {
                    ensure!(key.index == 0, "History unavailable");
                    return Ok(
                        json!({"quoted":self.history.get(get("history_ref")?).context("Outside transfer")?}),
                    );
                }
                if name == "initd_wait" {
                    ensure!(
                        args.get("timeout_ms")
                            .is_none_or(|v| v.as_u64().is_some_and(|n| n <= 5000)),
                        "Wait up to 5000 ms"
                    );
                    ensure!(
                        matches!(get("condition")?, "settled" | "result" | "user_input"),
                        "Unknown condition"
                    );
                }
                if args.get("task_id").is_some() {
                    return Ok(self.details(child()?));
                }
                Ok(
                    json!({"tasks":self.tasks.iter().enumerate().filter(|(_,t)|t.parent.as_ref()==Some(&key.id)).map(|(i,_)|self.details(i)).collect::<Vec<_>>(),"native":caller.native}),
                )
            }
            "initd_delegate" | "initd_send" => {
                if name == "initd_send" && caller.native.contains_key(get("task_id")?) {
                    return Ok(
                        json!({"native_parent":key.id,"provider":key.provider.cli(),"next":"Use this provider's native controls"}),
                    );
                }
                let receipt = format!("{}:{}", key.id, get("request_key")?);
                if let Some(old) = self.receipts.get(&receipt) {
                    ensure!(
                        old.command == *params,
                        "Request key already used with different input"
                    );
                    return Ok(self.details(self.child_index(key, &old.task)?));
                }
                evidence::safe(&args.to_string())?;
                let i = if name == "initd_delegate" {
                    self.insert(key.index, serde_json::from_value(args.clone())?)?
                } else {
                    let i = child()?;
                    ensure!(
                        !self
                            .tasks
                            .iter()
                            .any(|t| t.depends_on.contains(&self.tasks[i].id)),
                        "A dependent already uses this result"
                    );
                    let job = &mut self.tasks[i];
                    ensure!(
                        !job.review() && job.state == State::Completed,
                        "A review needs a new assignment. Other workers must settle before follow-up."
                    );
                    ensure!(self.turns < self.plan.turns, "Turn limit reached");
                    job.follow_up = get("brief")?.to_owned();
                    job.attempt = uid();
                    job.state = State::Queued;
                    i
                };
                self.receipts.insert(
                    receipt,
                    Receipt {
                        command: params.clone(),
                        task: self.tasks[i].id.clone(),
                    },
                );
                Ok(self.details(i))
            }
            "initd_cancel" => {
                let i = child()?;
                self.cancel(i);
                Ok(
                    json!({"task":self.details(i),"still_running":self.tasks.iter().filter(|t|t.state==State::Stopping).map(|t|&t.id).collect::<Vec<_>>()}),
                )
            }
            "initd_complete" => {
                ensure!(
                    self.children(key.index)
                        .all(|c| c.state == State::Completed)
                        && caller.settled()
                        && !self
                            .deliveries
                            .iter()
                            .any(|d| d.recipient == key.id && d.state == DeliveryState::Pending),
                    "Outstanding dependencies or approvals"
                );
                for field in ["checks", "files", "uncertainties"] {
                    ensure!(
                        args[field]
                            .as_array()
                            .is_some_and(|a| a.iter().all(Value::is_string)),
                        "Missing {field}"
                    );
                }
                ensure!(
                    args["files"].as_array().unwrap().iter().all(|v| v
                        .as_str()
                        .is_some_and(|file| caller.paths.iter().any(|allowed| allowed == file))),
                    "Reported file outside your grant"
                );
                get("outcome")?;
                get("evidence")?;
                evidence::safe(&args.to_string())?;
                self.tasks[key.index].submitted = Some(args.to_string());
                Ok(json!({"next":"End the turn. initd checks settlement and the saved revision."}))
            }
            _ => bail!("Unknown operation"),
        }
    }
}

pub(crate) fn tools() -> Value {
    let s = json!({"type":"string","minLength":1});
    let list = json!({"type":"array","items":s});
    let tool = |name: &str, description: &str, properties: Value, required: &[&str]| json!({"name":name,"description":description,"inputSchema":{"type":"object","properties":properties,"required":required,"additionalProperties":false}});
    json!({"tools":[
        tool("initd_capabilities",
            "Check granted paths, access, provider profiles and remaining budgets before delegating.",
            json!({}),
            &[]),
        tool("initd_delegate",
            "Schedule one child within granted paths. Copy paths exactly from granted_paths, including any folder number. Use a fresh request_key for new work. Access defaults to read_only. Use copy only when authorized. Dependencies must be earlier siblings. Reviews require the full scope and wait for writers.",
            json!({"request_key":s,"target":{"enum":["claude","codex"]},"role":{"enum":["implementation","research","review","design","test","general"]},"brief":s,"depends_on":list,"paths":list,"mode":{"enum":["async","wait"]},"access":{"enum":["read_only","copy"]},"model":s,"acceptance":list}),
            &["request_key","target","role","brief","paths","acceptance"]),
        tool("initd_status",
            "List your children or inspect one task_id. The lead can also read a history_ref from a transfer. Reading status does not acknowledge delivery.",
            json!({"task_id":s,"history_ref":s}),
            &[]),
        tool("initd_send",
            "Send a correction to a completed child with no dependents. Use a fresh request_key for each new brief. Reviews require a new assignment. Use native controls for native agents.",
            json!({"task_id":s,"brief":s,"request_key":s}),
            &["task_id","brief","request_key"]),
        tool("initd_wait",
            "Wait up to 5 seconds for a child. An approval request can end the wait early. Check timed_out and approvals. The report arrives asynchronously.",
            json!({"task_id":s,"condition":{"enum":["settled","result","user_input"]},"timeout_ms":{"type":"integer","minimum":0,"maximum":5000}}),
            &["task_id","condition"]),
        tool("initd_complete",
            "Submit evidence once dependencies, approvals and pending deliveries are resolved. Report only granted files. End your turn after submission.",
            json!({"files":list,"checks":list,"outcome":s,"evidence":s,"uncertainties":list}),
            &["files","checks","outcome","evidence","uncertainties"]),
        tool("initd_cancel",
            "Request cancellation of a child, its descendants and dependents. Check still_running for pending stops. Saved edits remain.",
            json!({"task_id":s}),
            &["task_id"])
    ]})
}
