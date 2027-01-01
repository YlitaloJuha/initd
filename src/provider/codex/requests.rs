use super::*;

// A request id identifies the callback. An item id identifies the change
// underneath it. One command can ask several times with different ids.
pub(super) fn files(item: &Value) -> Vec<String> {
    list(&item["changes"])
        .filter_map(|c| {
            let path = c["path"].as_str()?;
            let kind = &c["kind"];
            let action = kind["type"]
                .as_str()
                .or_else(|| kind.as_str())
                .unwrap_or("change");
            let target = kind["move_path"]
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
        let current = if self.root == target {
            self.turn.as_deref()
        } else {
            self.children
                .get(target)
                .and_then(|child| child.turn.as_deref())
        };
        let matching = !self.root.is_empty()
            && current.is_some()
            && (turn == current || (legacy && self.root == target && turn.is_none()));
        let can_approve = matching && policy(t).1 != "never";
        let mut detail = if self.root == target {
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
        let mut covers = None;
        let mut allowed = can_approve;
        let encode: Box<dyn FnOnce(Reply) -> Value> = match method {
            "item/commandExecution/requestApproval" | "item/fileChange/requestApproval" => {
                if method == "item/fileChange/requestApproval" {
                    let files = params["itemId"]
                        .as_str()
                        .and_then(|key| self.changes.get(target)?.get(key))
                        .filter(|paths| !paths.is_empty());
                    detail.push_str("File changes\n");
                    detail.push_str(&files.map_or_else(
                        || "No paths supplied by Codex".into(),
                        |paths| paths.join("\n"),
                    ));
                    detail.push_str("\n\n");
                    if params["grantRoot"].is_string() {
                        action = "Allow folder access";
                    }
                    if let Some(files) = files
                        && params["grantRoot"].is_null()
                    {
                        // Each entry starts with an action such as "update".
                        let paths = files.iter().filter_map(|s| Some(s.split_once(' ')?.1));
                        let paths = paths.collect::<Vec<_>>().join(", ");
                        covers = Some(format!("later changes to {paths}"));
                    }
                } else {
                    let command = params["command"].as_str().filter(|s| !s.trim().is_empty());
                    allowed &= command.is_some()
                        || params["networkApprovalContext"].is_object()
                        || params["kind"].is_object();
                    // Input to a running terminal or extra access is more than
                    // the command shown here.
                    if let Some(command) = command
                        && (params["kind"].is_null() || params["kind"] == "command")
                        && [
                            "approvalId",
                            "networkApprovalContext",
                            "additionalPermissions",
                        ]
                        .iter()
                        .all(|key| params[key].is_null())
                    {
                        covers = Some(format!("the exact command {command}"));
                    }
                }
                let offered = &params["availableDecisions"];
                covers = covers.filter(|text| {
                    interaction::readable(text)
                        && (offered.is_null() || list(offered).any(|d| d == "acceptForSession"))
                });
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
                Box::new(|r| {
                    json!({"decision":match r {
                        Reply::Approve => "accept",
                        Reply::ApproveRun => "acceptForSession",
                        _ => "decline",
                    }})
                })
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
            interaction::Request {
                action,
                covers,
                questions,
                ..interaction::Request::approval(detail.trim().to_owned())
            },
            wire,
        )?;
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_run_grant_covers_only_a_plain_command_or_listed_files() -> Result<()> {
        let task = crate::provider::tests::sample_turn(Provider::Codex);
        let paths = |path: &str| {
            HashMap::from([
                (
                    "edit".to_owned(),
                    vec![path.to_owned(), "add tax.rs → vat.rs".to_owned()],
                ),
                ("empty".to_owned(), vec![]),
            ])
        };
        let mut stream = Stream {
            root: "a".into(),
            turn: Some("t".into()),
            ..Default::default()
        };
        stream
            .changes
            .insert("a".into(), paths("update C:\\shop\\cart.rs"));
        let covers = |stream: &Stream, method: &str, more: Value| -> Result<Option<String>> {
            let seen = std::cell::RefCell::new(None);
            let record = |s| {
                if let Signal::Ask(asked) = s {
                    seen.replace(Some(asked.covers));
                }
            };
            let cancel = AtomicBool::new(false);
            let events = Events::new(&record, &cancel);
            let mut params =
                json!({"threadId":"a","turnId":"t","itemId":"edit","command":"cargo test"});
            for (key, value) in more.as_object().unwrap() {
                params[key] = value.clone();
            }
            let frame =
                json!({"id":1,"method":format!("item/{method}/requestApproval"),"params":params});
            stream.respond(&task, &frame, &events, &mut Requests::default())?;
            seen.take().context("Never asked")
        };
        let listed =
            json!({"kind":"command","availableDecisions":["accept","acceptForSession","cancel"]});
        for offered in [json!({}), listed] {
            assert_eq!(
                covers(&stream, "commandExecution", offered)?.as_deref(),
                Some("the exact command cargo test")
            );
        }
        for special in [
            json!({"availableDecisions":["accept",{"acceptWithExecpolicyAmendment":{}},"cancel"]}),
            json!({"kind":"writeStdin"}),
            json!({"approvalId":"nested"}),
            json!({"networkApprovalContext":{"host":"example.com","protocol":"https"}}),
            json!({"additionalPermissions":{"network":{"enabled":true}}}),
            json!({"command":"cargo test\u{1b}[8m; rm -rf src"}),
        ] {
            let found = covers(&stream, "commandExecution", special.clone())?;
            assert_eq!(found, None, "{special}");
        }
        assert_eq!(
            covers(&stream, "fileChange", json!({}))?.as_deref(),
            Some("later changes to C:\\shop\\cart.rs, tax.rs → vat.rs")
        );
        for special in [
            json!({"grantRoot":"/"}),
            json!({"itemId":"unknown"}),
            json!({"itemId":"empty"}),
        ] {
            let found = covers(&stream, "fileChange", special.clone())?;
            assert_eq!(found, None, "{special}");
        }
        stream
            .changes
            .insert("a".into(), paths("update a\u{200b}.rs"));
        assert_eq!(covers(&stream, "fileChange", json!({}))?, None);
        Ok(())
    }

    fn running() -> Stream {
        Stream {
            root: "a".into(),
            turn: Some("t".into()),
            ..Default::default()
        }
    }

    #[test]
    fn unavailable_confirmation_interfaces_do_not_become_generic_approvals() -> Result<()> {
        let mut task = crate::provider::tests::sample_turn(Provider::Codex);
        let stream = running();
        let cancel = AtomicBool::new(false);
        let events = Events::new(&|_| panic!("Unexpected approval"), &cancel);
        let mut queue = Requests::default();
        let confirm = |field: &str, value: Value| {
            let mut params = json!({"mode":"form","message":"Go on?",
                "requestedSchema":{"type":"object","properties":{}}});
            *params.pointer_mut(field).unwrap() = value;
            (
                "mcpServer/elicitation/request",
                params,
                json!({"action":"cancel","content":null}),
            )
        };
        for (method, mut params, expected) in [
            confirm("/mode", json!("url")),
            confirm("/message", json!(" ")),
            confirm("/message", Value::Null),
            confirm("/requestedSchema", json!({"type":"object"})),
            confirm(
                "/requestedSchema",
                json!({"type":"object","properties":{},"required":["port"]}),
            ),
            confirm(
                "/requestedSchema/properties",
                json!({"port":{"type":"string"}}),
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
            let reply = stream.respond(&task, &v, &events, &mut queue)?;
            assert_eq!(
                reply,
                Some(json!({"id":"callback","result":expected})),
                "{params}"
            );
        }
        // These modes promise that nothing is asked.
        for mode in ["never", "read-only", "danger-full-access"] {
            task.profile.mode = mode.into();
            let v = json!({"id":1,"method":"item/commandExecution/requestApproval",
                "params":{"threadId":"a","turnId":"t","command":"make"}});
            let reply = stream.respond(&task, &v, &events, &mut queue)?;
            assert_eq!(reply.unwrap()["result"]["decision"], "decline", "{mode}");
        }
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn approvals_name_everything_they_allow_and_return_the_choice() -> Result<()> {
        let task = crate::provider::tests::sample_turn(Provider::Codex);
        let shown = std::cell::RefCell::new(None);
        let show = |signal| {
            if let Signal::Ask(request) = signal {
                shown.replace(Some(request));
            }
        };
        let cancel = AtomicBool::new(false);
        let events = Events::new(&show, &cancel);
        let mut queue = Requests::default();
        let mut stream = running();
        stream.receive(
            "item/started",
            &json!({"threadId":"a","turnId":"t","item":{"id":"edit","type":"fileChange",
                "changes":[{"path":"a.txt","kind":{"type":"update"}}]}}),
            &events,
            &mut queue,
        )?;
        // Echoes what Codex would read.
        let mut pipe = Pipe::spawn(&mut process::command(Path::new("/bin/cat")))?;
        let decisions = |yes: &str, no: &str| (json!({"decision":yes}), json!({"decision":no}));
        for (method, params, action, detail, (yes, no)) in [
            (
                "item/commandExecution/requestApproval",
                json!({"command":"make","cwd":"/w","additionalPermissions":{"network":true},
                    "networkApprovalContext":{"host":"example.com"},"reason":"Build"}),
                "Allow once",
                "Command\nmake\n\nFolder\n/w\n\nNetwork access\n{\n  \"host\": \"example.com\"\n}\n\n\
                Additional permissions\n{\n  \"network\": true\n}\n\nReason\nBuild",
                decisions("accept", "decline"),
            ),
            (
                "item/commandExecution/requestApproval",
                json!({"networkApprovalContext":{"host":"example.com"}}),
                "Allow once",
                "Network access\n{\n  \"host\": \"example.com\"\n}",
                decisions("accept", "decline"),
            ),
            (
                "item/fileChange/requestApproval",
                json!({"itemId":"edit","grantRoot":"/w"}),
                "Allow folder access",
                "File changes\nupdate a.txt\n\nRequested access for the session\n/w",
                decisions("accept", "decline"),
            ),
            (
                "applyPatchApproval",
                json!({"conversationId":"a","turnId":null,"fileChanges":"a.txt","grantRoot":"/w"}),
                "Allow folder access",
                "File changes\na.txt\n\nRequested access for the session\n/w",
                decisions("approved", "abort"),
            ),
            (
                "item/permissions/requestApproval",
                json!({"permissions":{"network":true}}),
                "Allow for this turn",
                "Extra permissions for this turn\n{\n  \"network\": true\n}",
                (
                    json!({"permissions":{"network":true},"scope":"turn"}),
                    json!({"permissions":{},"scope":"turn"}),
                ),
            ),
            (
                "mcpServer/elicitation/request",
                json!({"mode":"form","serverName":"shop","message":"Go on?",
                    "requestedSchema":{"type":"object","properties":{},"required":[]}}),
                "Allow once",
                "MCP server\nshop\n\nRequest\nGo on?",
                (
                    json!({"action":"accept","content":{}}),
                    json!({"action":"cancel","content":null}),
                ),
            ),
        ] {
            let mut v = json!({"id":"callback","method":method,"params":params});
            if params.get("turnId").is_none() {
                v["params"]["threadId"] = json!("a");
                v["params"]["turnId"] = json!("t");
            }
            // A request that goes away unanswered is not an approval.
            for (reply, expected) in [
                (Some(Reply::Approve), &yes),
                (Some(Reply::Decline), &no),
                (None, &no),
            ] {
                assert!(stream.respond(&task, &v, &events, &mut queue)?.is_none());
                let request = shown.take().unwrap();
                assert_eq!((request.action, request.detail.as_str()), (action, detail));
                match reply {
                    Some(reply) => request.respond(reply),
                    None => drop(request),
                }
                let sent = loop {
                    if let Some(v) = queue.poll(&mut pipe, &events)? {
                        break v;
                    }
                };
                assert_eq!(sent, json!({"id":"callback","result":expected}), "{method}");
            }
        }
        Ok(())
    }

    #[test]
    fn a_request_that_cannot_be_shown_ends_the_turn_instead_of_hanging_it() {
        let task = crate::provider::tests::sample_turn(Provider::Codex);
        let cancel = AtomicBool::new(false);
        let events = Events::new(&|_| {}, &cancel);
        let mut queue = Requests::default();
        let mut ask = |id: Value| {
            let v = json!({"id":id,"method":"item/commandExecution/requestApproval",
                "params":{"threadId":"a","turnId":"t","command":"make"}});
            running().respond(&task, &v, &events, &mut queue)
        };
        for id in [json!(" "), json!({}), json!(1.5)] {
            assert!(ask(id).is_err());
        }
        for id in -16..16 {
            assert!(ask(json!(id)).unwrap().is_none(), "{id}");
        }
        assert!(ask(json!(16)).is_err());
    }
}
