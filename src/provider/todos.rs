//! The list an agent keeps of its own work.
use crate::model::{Stage, Todo, short};
use serde_json::Value;
use std::collections::HashMap;

fn stage(status: &Value) -> Stage {
    match status.as_str() {
        Some("completed") => Stage::Done,
        Some("inProgress" | "in_progress") => Stage::Current,
        _ => Stage::Left,
    }
}

fn line(text: &Value) -> Option<String> {
    let words = text.as_str()?.split_whitespace().collect::<Vec<_>>();
    (!words.is_empty()).then(|| short(&words.join(" "), 200))
}

/// A whole list, as a Codex plan or Claude's TodoWrite holds it.
pub(super) fn snapshot(list: &Value, key: &str) -> Vec<Todo> {
    let list = list.as_array().into_iter().flatten();
    cut(list
        .filter_map(|v| Some((stage(&v["status"]), line(&v[key])?)))
        .collect())
}

// Every entry counts, but a very long list keeps only the first texts.
fn cut(mut list: Vec<Todo>) -> Vec<Todo> {
    for (stage, text) in list.iter_mut().skip(100) {
        if *stage != Stage::Current {
            text.clear();
        }
    }
    list
}

/// The list of one Claude process. TaskCreate and TaskUpdate name one entry.
#[derive(Default)]
pub(super) struct Todos {
    // Called, and not confirmed yet.
    calls: HashMap<String, (String, Value)>,
    list: Vec<(String, Todo)>,
    // An entry from before this process was changed, so the rest is not known.
    partial: bool,
}

impl Todos {
    pub fn called(&mut self, id: &str, name: &str, input: &Value) {
        if matches!(name, "TodoWrite" | "TaskCreate" | "TaskUpdate") {
            self.calls.insert(id.into(), (name.into(), input.clone()));
        }
    }

    pub fn answered(
        &mut self,
        id: &str,
        failed: bool,
        text: &str,
        result: &Value,
    ) -> Option<Vec<Todo>> {
        let (name, input) = self.calls.remove(id)?;
        if failed || result["success"] == false {
            return None;
        }
        match name.as_str() {
            "TodoWrite" => return Some(snapshot(&input["todos"], "content")),
            "TaskCreate" => {
                let number = text
                    .strip_prefix("Task #")
                    .and_then(|s| s.split(' ').next());
                let id = number.or_else(|| result["task"]["id"].as_str())?;
                let task = (Stage::Left, line(&input["subject"])?);
                self.list.push((id.into(), task));
            }
            _ => {
                let id = input["taskId"].as_str()?;
                let status = &input["status"];
                if let Some(i) = self.list.iter().position(|(known, _)| known == id) {
                    let task = &mut self.list[i].1;
                    if let Some(subject) = line(&input["subject"]) {
                        task.1 = subject;
                    }
                    if status == "deleted" {
                        self.list.remove(i);
                    } else if status.is_string() {
                        task.0 = stage(status);
                    }
                } else {
                    self.partial = true;
                }
            }
        }
        let list = self.list.iter().filter(|_| !self.partial);
        Some(cut(list.map(|(_, task)| task.clone()).collect()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::provider::{Events, Signal, claude, codex, interaction::Requests};
    use anyhow::Result;
    use serde_json::json;
    use std::{cell::RefCell, sync::atomic::AtomicBool};

    fn drawn(list: &[Todo]) -> String {
        let row = |(stage, text): &Todo| format!("{}{text}", ["-", ">", "+"][*stage as usize]);
        list.iter().map(row).collect::<Vec<_>>().join(" ")
    }

    // What each frame made of the list, if anything.
    fn follow(mut receive: impl FnMut(&Events) -> Result<()>) -> Result<Option<String>> {
        let seen = RefCell::new(None);
        let record = |signal| {
            if let Signal::Todos(list) = signal {
                seen.replace(Some(drawn(&list)));
            }
        };
        receive(&Events::new(&record, &AtomicBool::new(false)))?;
        Ok(seen.take())
    }

    #[test]
    fn claude_changes_the_list_only_by_calls_that_worked_for_the_main_agent() -> Result<()> {
        let mut stream = claude::Stream::default();
        let add = |subject: &str| json!({"subject":subject,"description":"More"});
        let set = |id: &str, status: &str| json!({"taskId":id,"status":status});
        let none = Value::Null;
        let made = |id: &str| json!({"task":{"id":id,"subject":"Any"}});
        for (n, (name, input, failed, said, result, expected)) in [
            ("TaskCreate", add("A"), false, "Task #7 created successfully: A", none.clone(), Some("-A")),
            ("TaskCreate", add("B\n b"), false, "", made("8"), Some("-A -B b")),
            ("TaskCreate", add("C"), true, "Task #9 failed", made("9"), None),
            ("TaskUpdate", set("7", "in_progress"), false, "", none.clone(), Some(">A -B b")),
            ("TaskUpdate", set("7", "completed"), true, "", none.clone(), None),
            ("TaskUpdate", set("7", "completed"), false, "", json!({"success":false}), None),
            ("TaskUpdate", json!({"taskId":"8","subject":"D"}), false, "", none.clone(), Some(">A -D")),
            ("TaskUpdate", set("7", "deleted"), false, "", none.clone(), Some("-D")),
            ("TaskUpdate", set("8", "completed"), false, "", none.clone(), Some("+D")),
            // From an earlier process. The numbers would be wrong from here on.
            ("TaskUpdate", set("2", "in_progress"), false, "", none.clone(), Some("")),
            ("TaskCreate", add("E"), false, "Task #10 created", none.clone(), Some("")),
            ("TodoWrite", json!({"todos":[{"content":"F","status":"completed","activeForm":"F"},
                {"content":"G","status":"in_progress"},{"content":" "},{"content":"H","status":"new"}]}),
                false, "", none.clone(), Some("+F >G -H")),
            ("TodoWrite", json!({"todos":[]}), false, "", none.clone(), Some("")),
            ("Bash", json!({"todos":[{"content":"I"}]}), false, "", none, None),
        ]
        .into_iter()
        .enumerate()
        {
            for parent in [json!("agent"), Value::Null] {
                let id = format!("{n}{parent}");
                let shown = follow(|events| {
                    let block = json!({"type":"tool_use","id":id,"name":name,"input":input});
                    let back = json!({"type":"tool_result","tool_use_id":id,"is_error":failed,"content":said});
                    for v in [
                        json!({"type":"assistant","parent_tool_use_id":parent,"message":{"content":[block]}}),
                        json!({"type":"user","parent_tool_use_id":parent,"tool_use_result":result,
                            "message":{"content":[back]}}),
                    ] {
                        stream.receive(&v, events)?;
                    }
                    Ok(())
                })?;
                let expected = expected.filter(|_| parent.is_null());
                assert_eq!(shown.as_deref(), expected, "{name} {input} {parent}");
            }
        }
        Ok(())
    }

    #[test]
    fn a_codex_plan_counts_for_its_own_turn_and_thread() -> Result<()> {
        let mut stream = codex::Stream::default();
        stream.root = "root".into();
        let mut queue = Requests::default();
        let mut send = |method: &str, thread: &str, turn: &str, more: Value| {
            let mut p = json!({"threadId":thread,"turnId":turn,"turn":{"id":turn},"thread":more,"plan":more});
            p["explanation"] = Value::Null;
            follow(|events| stream.receive(method, &p, events, &mut queue).map(|_| ()))
        };
        send("turn/started", "root", "t", Value::Null)?;
        send(
            "thread/started",
            "root",
            "t",
            json!({"id":"child","parentThreadId":"root"}),
        )?;
        send("turn/started", "child", "c", Value::Null)?;
        let plan = json!([{"step":"A","status":"completed"},{"step":"B","status":"inProgress"},
            {"step":"C","status":"pending"}]);
        for (thread, turn, expected) in [
            ("child", "c", None),
            ("root", "earlier", None),
            ("root", "t", Some("+A >B -C")),
        ] {
            let shown = send("turn/plan/updated", thread, turn, plan.clone())?;
            assert_eq!(shown.as_deref(), expected, "{thread} {turn}");
        }
        Ok(())
    }

    #[test]
    fn a_very_long_list_still_counts_right() {
        let list = (0..150).map(|n| {
            json!({"step":"word ".repeat(99) + &n.to_string(),
            "status":if n == 120 {"inProgress"} else {"pending"}})
        });
        let list = snapshot(&list.collect(), "step");
        assert_eq!(list.len(), 150);
        let named = |t: &&Todo| !t.1.is_empty();
        assert_eq!(list.iter().filter(named).count(), 101);
        assert!(list.iter().all(|t| t.1.chars().count() <= 200));
        assert!(named(&&list[120]));
    }
}
