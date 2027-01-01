//! Claude reports tool calls in assistant messages and their results in user
//! messages. Only the top-level response contributes text to the main reply.
use super::*;

impl Stream {
    pub(super) fn assistant(&mut self, v: &Value, top: bool, events: &Events) {
        let msg = &v["message"];
        if let Some(uuid) = v["uuid"].as_str()
            && !self.frames.insert(uuid.to_owned())
        {
            return;
        }
        if top {
            self.auth_failed = v["error"] == "authentication_failed";
        }
        if v["error"].is_string() {
            // The matching result carries the terminal status. Do not
            // store a raw API error as part of the assistant answer.
            return;
        }
        if top && let Some(model) = msg["model"].as_str().filter(|s| !s.starts_with('<')) {
            self.model = model.into();
            events.emit(Signal::Model(self.model.clone()));
        }
        let usage = &msg["usage"];
        if let (Some(id), Some(tokens)) = (
            msg["id"].as_str(),
            Tokens::from_usage(Provider::Claude, usage),
        ) {
            self.calls.insert(
                id.into(),
                Charge {
                    model: msg["model"].as_str().unwrap_or(&self.model).into(),
                    tokens: Some(tokens),
                    usd: None,
                },
            );
        }
        let used = [
            "input_tokens",
            "cache_read_input_tokens",
            "cache_creation_input_tokens",
            "output_tokens",
        ]
        .iter()
        .filter_map(|k| usage[k].as_u64())
        .fold(0, u64::saturating_add);
        // Claude Code's own messages carry zeros instead of a measurement.
        if top && used > 0 {
            self.usage.used = Some(used);
            events.emit(Signal::Usage(self.usage.clone()));
        }
        for part in list(&msg["content"]) {
            match part["type"].as_str() {
                Some("thinking") if top => {
                    let id = msg["id"].as_str().unwrap_or("");
                    let text = part["thinking"].as_str().unwrap_or("");
                    let key = self.summaries.streamed(id, text).unwrap_or_else(|| {
                        self.serial += 1;
                        format!("summary:{}", self.serial)
                    });
                    self.summaries.complete(&key, text, events);
                }
                Some("text") if top => {
                    let id = msg["id"].as_str().unwrap_or("");
                    let text = part["text"].as_str().unwrap_or("");
                    if let Some(key) = self.transcript.streamed(id, text) {
                        self.transcript.complete(&key, text, events);
                    } else {
                        self.notice(text, events);
                    }
                }
                Some("tool_use") => self.tool_started(part, top, events),
                _ => {}
            }
        }
    }

    fn tool_started(&mut self, part: &Value, top: bool, events: &Events) {
        let name = part["name"].as_str().unwrap_or("Tool");
        events.emit(Signal::Activity(name.into()));
        let Some(id) = part["id"].as_str() else {
            return;
        };
        let input = &part["input"];
        if top {
            self.running.insert(id.to_owned());
            self.todos.called(id, name, input);
            events.emit(Signal::Step(step(id, name, input)));
        }
        if name == "Monitor" || input["run_in_background"] == true {
            self.tasks.hint(id, name, input);
        }
        if matches!(name, "Write" | "Edit" | "MultiEdit" | "NotebookEdit")
            && let Some(path) = input["file_path"]
                .as_str()
                .or_else(|| input["notebook_path"].as_str())
        {
            self.tools.insert(id.into(), path.into());
        }
        if matches!(name, "Agent" | "Task") && self.tasks.owner(id).is_none() {
            self.runs.insert(id.into());
            events.emit(Signal::Agent {
                id: id.into(),
                description: input["description"].as_str().unwrap_or(name).into(),
                status: "running".into(),
            });
        }
    }

    pub(super) fn tool_results(&mut self, v: &Value, top: bool, events: &Events) {
        for block in list(&v["message"]["content"]) {
            if block["type"] != "tool_result" {
                continue;
            }
            if let Some(id) = block["tool_use_id"].as_str() {
                let error = block["is_error"] == true;
                if top {
                    self.running.remove(id);
                    let output = tool_text(&block["content"]);
                    let result = &v["tool_use_result"];
                    if let Some(list) = self.todos.answered(id, error, &output, result) {
                        events.emit(Signal::Todos(list));
                    }
                    events.emit(Signal::Step(StepUpdate {
                        id: id.into(),
                        result: Some((error, output)),
                        ..Default::default()
                    }));
                }
                if let Some(file) = self.tools.remove(id)
                    && !error
                {
                    if let Some(report) = self.tasks.attachment(v) {
                        if report.files.len() < 500 && !report.files.contains(&file) {
                            report.files.push(file);
                        }
                    } else {
                        events.emit(Signal::File(file));
                    }
                }
                self.tasks.launched(v, id, &mut self.runs, events);
                if self.runs.remove(id) && self.tasks.owner(id).is_none() {
                    events.emit(Signal::Agent {
                        id: id.into(),
                        description: String::new(),
                        status: if error { "failed" } else { "completed" }.into(),
                    });
                }
            }
            if let Some(output) = block["content"].as_str() {
                let found = locations::find(output, None);
                events.locations(self.tasks.attachment(v), found);
            }
        }
    }

    pub(super) fn result(&mut self, v: &Value, events: &Events) -> Result<()> {
        let totals = v["modelUsage"]
            .as_object()
            .into_iter()
            .flatten()
            .map(|(model, values)| Charge {
                model: model.clone(),
                tokens: Tokens::from_usage(Provider::Claude, values),
                usd: values["costUSD"].as_f64().filter(|x| *x >= 0.),
            })
            .collect::<Vec<_>>();
        let restored = self.same_process
            || self.resume.is_some()
                && semver::Version::parse(&self.version)
                    .is_ok_and(|ver| ver >= semver::Version::new(2, 1, 280));
        let mut turn = Tokens::from_usage(Provider::Claude, &v["usage"]);
        if turn.is_none() && !self.calls.is_empty() {
            let mut sum = Tokens::default();
            for t in self.calls.values().filter_map(|c| c.tokens) {
                sum.add(t);
            }
            turn = Some(sum);
        }
        let models = &v["modelUsage"];
        let name = self.model.trim_end_matches("[1m]").trim_end_matches("[1M]");
        self.usage.limit = models[&self.model]["contextWindow"]
            .as_u64()
            .or_else(|| models[name]["contextWindow"].as_u64())
            .or_else(|| {
                if totals.len() == 1 {
                    models[&totals[0].model]["contextWindow"].as_u64()
                } else {
                    None
                }
            })
            .filter(|n| *n > 0);
        events.emit(Signal::ClaudeUsage(crate::usage::ClaudeReport {
            restored,
            totals,
            turn,
            usd: v["total_cost_usd"].as_f64().filter(|n| *n >= 0.),
        }));
        if self.usage.used.is_some() {
            events.emit(Signal::Usage(self.usage.clone()));
        }
        if self.auth_failed
            && v["api_error_status"].is_null()
            && (v["terminal_reason"] == "api_error" || v["is_error"] == true)
        {
            expired_login(events)?;
        }
        check_result(v, events)?;
        if let Some(error) = self.compact_error.take() {
            bail!(error);
        }
        self.transcript
            .result(v["result"].as_str().unwrap_or(""), events);
        Ok(())
    }
}
