use super::*;

// A request id identifies the callback. An item id identifies the change
// underneath it. One command can ask several times with different ids.
pub(super) fn files(item: &Value) -> Vec<String> {
    item["changes"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|c| {
            let path = c["path"].as_str()?;
            let kind = &c["kind"];
            let action = kind["type"]
                .as_str()
                .or_else(|| kind.as_str())
                .unwrap_or("change");
            let target = kind["movePath"]
                .as_str()
                .map_or_else(String::new, |p| format!(" → {p}"));
            Some(format!("{action} {path}{target}"))
        })
        .collect()
}

fn info(params: &Value, fields: &[(&str, &str)]) -> String {
    fields
        .iter()
        .filter_map(|&(key, label)| {
            let value = &params[key];
            if value.is_null() {
                return None;
            }
            let text = if let Some(s) = value.as_str() {
                s.to_owned()
            } else {
                serde_json::to_string_pretty(value).ok()?
            };
            Some(format!("{label}\n{text}"))
        })
        .collect::<Vec<_>>()
        .join("\n\n")
}

impl Stream {
    pub(in crate::provider) fn respond(
        &self,
        t: &Turn,
        v: &Value,
        id: &str,
        events: &Events,
        queue: &mut Requests,
    ) -> Result<Option<Value>> {
        let params = &v["params"];
        let method = v["method"].as_str().unwrap_or("");
        let legacy = matches!(method, "execCommandApproval" | "applyPatchApproval");
        let target = params[if legacy { "conversationId" } else { "threadId" }]
            .as_str()
            .unwrap_or("");
        let turn = params["turnId"].as_str();
        let current = if id == target {
            self.turn.as_deref()
        } else {
            self.children
                .get(target)
                .and_then(|child| child.turn.as_deref())
        };
        let matching = !t.duet
            && !id.is_empty()
            && current.is_some()
            && (turn == current || (legacy && id == target && turn.is_none()));
        let can_approve = matching && policy(t).1 != "never";
        let mut detail = if id == target {
            String::new()
        } else {
            let path = self
                .children
                .get(target)
                .map(|child| child.name.as_str())
                .filter(|s| !s.is_empty())
                .unwrap_or(target);
            format!("Subagent · {path}\n\n")
        };
        let mut questions = vec![];
        let mut action = "Allow once";
        let mut allowed = can_approve;
        let encode: Box<dyn FnOnce(Reply) -> Value> = match method {
            "item/commandExecution/requestApproval" | "item/fileChange/requestApproval" => {
                if method == "item/fileChange/requestApproval" {
                    let files = params["itemId"]
                        .as_str()
                        .and_then(|key| self.changes.get(target)?.get(key));
                    detail.push_str("File changes\n");
                    detail.push_str(&files.filter(|paths| !paths.is_empty()).map_or_else(
                        || "No paths supplied by Codex".into(),
                        |paths| paths.join("\n"),
                    ));
                    detail.push_str("\n\n");
                    if params["grantRoot"].is_string() {
                        action = "Allow folder access";
                    }
                } else {
                    allowed &= params["command"]
                        .as_str()
                        .is_some_and(|s| !s.trim().is_empty())
                        || params["networkApprovalContext"].is_object()
                        || params["kind"].is_object();
                }
                detail.push_str(&info(
                    params,
                    &[
                        ("kind", "Action"),
                        ("command", "Command"),
                        ("cwd", "Folder"),
                        ("grantRoot", "Requested access for the session"),
                        ("networkApprovalContext", "Network access"),
                        ("additionalPermissions", "Additional permissions"),
                        ("reason", "Reason"),
                    ],
                ));
                Box::new(
                    |r| json!({"decision":if matches!(r, Reply::Approve) {"accept"} else {"decline"}}),
                )
            }
            "item/permissions/requestApproval" => {
                detail.push_str(&info(
                    params,
                    &[
                        ("permissions", "Extra permissions for this turn"),
                        ("reason", "Reason"),
                    ],
                ));
                let permissions = params["permissions"].clone();
                allowed &= permissions.is_object();
                action = "Allow for this turn";
                Box::new(
                    move |r| json!({"permissions": if matches!(r, Reply::Approve) {permissions} else {json!({})}, "scope":"turn"}),
                )
            }
            "item/tool/requestUserInput" => {
                let parsed = Question::parse(Provider::Codex, &params["questions"]);
                allowed = matching && parsed.is_some();
                questions = parsed.unwrap_or_default();
                action = "Send answers";
                Box::new(|r| {
                    let mut answers = json!({});
                    if let Reply::Answers(values) = r {
                        for (key, selected) in values {
                            answers[&key] = json!({"answers":selected});
                        }
                    }
                    json!({"answers":answers})
                })
            }
            "mcpServer/elicitation/request" => {
                // A plain confirmation has no fields. Give richer forms
                // and URL handoffs a native cancellation, never credentials.
                let schema = &params["requestedSchema"];
                allowed &= params["mode"] == "form"
                    && schema["type"] == "object"
                    && schema["properties"]
                        .as_object()
                        .is_some_and(|m| m.is_empty())
                    && (schema["required"].is_null() || schema["required"] == json!([]))
                    && params["message"]
                        .as_str()
                        .is_some_and(|s| !s.trim().is_empty());
                detail.push_str(&info(
                    params,
                    &[("serverName", "MCP server"), ("message", "Request")],
                ));
                Box::new(|r| {
                    if matches!(r, Reply::Approve) {
                        json!({"action":"accept","content":{}})
                    } else {
                        json!({"action":"cancel","content":null})
                    }
                })
            }
            "execCommandApproval" | "applyPatchApproval" => {
                detail.push_str(&info(
                    params,
                    &[
                        ("command", "Command"),
                        ("cwd", "Folder"),
                        ("fileChanges", "File changes"),
                        ("grantRoot", "Requested access for the session"),
                        ("reason", "Reason"),
                    ],
                ));
                if params["grantRoot"].is_string() {
                    action = "Allow folder access";
                }
                Box::new(
                    |r| json!({"decision":if matches!(r,Reply::Approve) {"approved"} else {"abort"}}),
                )
            }
            _ => {
                return Ok(Some(
                    json!({"id":v["id"],"error":{"code":-32601,"message":"Unsupported request"}}),
                ));
            }
        };
        let native_id = v["id"].clone();
        let wire = move |reply| json!({"id":native_id,"result":encode(reply)});
        if !allowed {
            return Ok(Some(wire(Reply::Decline)));
        }
        queue.ask(
            events,
            (target, &v["id"]),
            detail.trim().to_owned(),
            action,
            questions,
            wire,
        )?;
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unavailable_confirmation_interfaces_do_not_become_generic_approvals() -> Result<()> {
        let task = Turn {
            managed: None,
            provider: Provider::Codex,
            exe: PathBuf::new(),
            profile: Profile::new(Provider::Codex),
            folders: vec![],
            fast: None,
            resume: None,
            compact: false,
            duet: false,
            draft: Draft::default(),
        };
        let stream = Stream {
            root: "a".into(),
            turn: Some("t".into()),
            ..Default::default()
        };
        let cancel = AtomicBool::new(false);
        let events = Events::new(&|_| panic!("Unexpected approval"), &cancel);
        let mut queue = Requests::default();
        for (method, mut params, expected) in [
            (
                "mcpServer/elicitation/request",
                json!({"mode":"url","message":"Sign in"}),
                json!({"action":"cancel","content":null}),
            ),
            (
                "mcpServer/elicitation/request",
                json!({"mode":"form","message":"Pick","requestedSchema":{"type":"object","properties":{"port":{"type":"string"}}}}),
                json!({"action":"cancel","content":null}),
            ),
            (
                "item/tool/requestUserInput",
                json!({"questions":[{"id":"q","question":"Private","isSecret":true}]}),
                json!({"answers":{}}),
            ),
            (
                "item/permissions/requestApproval",
                json!({"permissions":null}),
                json!({"permissions":{},"scope":"turn"}),
            ),
            (
                "item/commandExecution/requestApproval",
                json!({}),
                json!({"decision":"decline"}),
            ),
        ] {
            params["threadId"] = json!("a");
            params["turnId"] = json!("t");
            let v = json!({"id":"callback","method":method,"params":params});
            let reply = stream.respond(&task, &v, &stream.root, &events, &mut queue)?;
            assert_eq!(
                reply,
                Some(json!({"id":"callback","result":expected})),
                "{method}"
            );
        }
        Ok(())
    }
}
