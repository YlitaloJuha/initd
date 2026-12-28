//! Match background launches to notifications and subsequent reads in saved history.
use super::{author, output::read_line};
use crate::{
    model::{Entry, Provider, StepDetail},
    provider::consultation::{self, CODEX_OUTPUT},
};
use std::collections::HashMap;

// Claude reports a launch, a status notification and a later Read as
// separate steps, often in separate messages. Match only the exact task
// output path returned by Bash. Never open a path from tool output.
#[derive(Default)]
pub(in crate::ui::transcript) struct Background<'a> {
    commands: HashMap<*const StepDetail, &'a str>,
    resolved: HashMap<(&'a str, Option<&'a str>), bool>,
}

#[derive(Default)]
struct Launches<'a> {
    tasks: HashMap<&'a str, &'a StepDetail>,
    redirected: HashMap<&'a str, Option<&'a StepDetail>>,
    started: Vec<(&'a StepDetail, Option<&'a str>)>,
}

impl<'a> Launches<'a> {
    fn start(&mut self, detail: &'a StepDetail) {
        let task = task_output(&detail.output);
        if let Some((_, path)) = task {
            self.tasks.insert(path, detail);
        }
        self.started.push((detail, task.map(|(id, _)| id)));
    }

    fn read(&mut self, detail: &'a StepDetail) -> Option<&'a StepDetail> {
        if detail.output.trim().is_empty() && detail.output_file.is_none() {
            return None;
        }
        let path = detail.input.as_str();
        if let Some(&launch) = self.tasks.get(path) {
            if detail
                .output
                .lines()
                .any(|line| read_line(line).starts_with("OUT="))
            {
                // A wrapper printed the location. Only a later successful
                // Read of that file can supply a reply, even in a later turn.
                let path = redirected(&launch.input, &detail.output)?;
                self.redirected
                    .entry(path)
                    .and_modify(|previous| {
                        if previous.is_some_and(|p| !std::ptr::eq(p, launch)) {
                            *previous = None;
                        }
                    })
                    .or_insert(Some(launch));
                return None;
            }
            return Some(launch);
        }
        if detail.output_file.is_some() || detail.output.contains(r#""agent_message""#) {
            self.redirected.remove(path).flatten()
        } else {
            None
        }
    }
}

impl<'a> Background<'a> {
    pub(in crate::ui::transcript) fn collect(entries: &'a [Entry]) -> Self {
        let mut result = Self::default();
        let mut launches = Launches::default();
        for entry in entries {
            if entry.input || author(&entry.author) != Some(Provider::Claude) {
                continue;
            }
            let Some(work) = &entry.work else { continue };
            for ((failed, name), detail) in work.steps.iter().zip(&work.details) {
                if *failed {
                    continue;
                }
                if name.starts_with("Started Codex CLI ·") {
                    launches.start(detail);
                } else if name.starts_with("Read ")
                    && let Some(launch) = launches.read(detail)
                {
                    let command = launch.input.as_str();
                    result.commands.insert(std::ptr::from_ref(detail), command);
                    result.commands.insert(std::ptr::from_ref(launch), command);
                }
            }
        }
        // A task can be reused. For reports saved before task IDs, only
        // hide the notice if every launch of that command has a reply.
        for (detail, task) in launches.started {
            let seen = result.commands.contains_key(&std::ptr::from_ref(detail));
            for id in std::iter::once(None).chain(task.map(Some)) {
                let key = (detail.input.as_str(), id);
                *result.resolved.entry(key).or_insert(true) &= seen;
            }
        }
        result
    }

    pub(in crate::ui::transcript) fn answered(&self) -> usize {
        self.commands.len() + self.resolved.values().filter(|&&seen| seen).count()
    }

    pub(super) fn command(&self, detail: &StepDetail) -> Option<&'a str> {
        self.commands.get(&std::ptr::from_ref(detail)).copied()
    }

    pub(super) fn answered_report(&self, detail: &StepDetail) -> bool {
        let key = (detail.input.as_str(), detail.task_id.as_deref());
        detail.output.is_empty()
            && detail.output_file.is_none()
            && self.resolved.get(&key) == Some(&true)
    }

    pub(in crate::ui::transcript) fn body<'b>(&self, entry: &'b Entry) -> &'b str {
        if !entry.exchanges.is_empty() {
            let answer = entry
                .body
                .rsplit_once("\n\nWorkflow ")
                .filter(|(_, id)| id.len() == 36 && uuid::Uuid::try_parse(id).is_ok());
            return answer.map_or(&entry.body, |(answer, _)| answer);
        }
        if entry.author.starts_with("Claude · Codex CLI · ")
            && entry.work.as_ref().is_some_and(|w| {
                w.steps.iter().zip(&w.details).any(|((failed, title), d)| {
                    !failed && title == CODEX_OUTPUT && self.answered_report(d)
                })
            })
        {
            entry
                .body
                .strip_suffix(consultation::STATUS_ONLY)
                .unwrap_or(&entry.body)
        } else {
            &entry.body
        }
    }
}

fn redirected<'a>(command: &str, output: &'a str) -> Option<&'a str> {
    let target = consultation::codex_stdout(command)?.replace('\\', "/");
    // Keep every known directory. An absolute path must match exactly.
    // For "$dir/results/out.jsonl", require the whole suffix and one
    // unambiguous reported location. Do not expand variables or read files.
    let absolute = target.starts_with('/') || target.as_bytes().get(1) == Some(&b':');
    let suffix = if target.starts_with('$') {
        target.split_once('/')?.1
    } else {
        target.strip_prefix("./").unwrap_or(&target)
    };
    if suffix.is_empty() || suffix.ends_with('/') {
        return None;
    }
    let mut paths = output
        .lines()
        .filter_map(|line| read_line(line).strip_prefix("OUT="))
        .filter(|path| {
            let path = path.replace('\\', "/");
            path == target
                || (!absolute && path.strip_suffix(suffix).is_some_and(|p| p.ends_with('/')))
        });
    let first = paths.next()?;
    paths.all(|path| path == first).then_some(first)
}

#[test]
fn a_redirect_waits_for_the_actual_saved_reply_across_messages() {
    let command = "codex exec --json 'Review' > /tmp/review/answer.jsonl";
    let task = "/tmp/tasks/one.output";
    let path = "/tmp/review/answer.jsonl";
    let launch = format!(
        "Command running in background with ID: one. Output is being written to: {task}. You will be notified when it completes."
    );
    let step = |name: &str, input: &str, output: &str, failed| {
        let mut entry = Entry::output("Claude", "Report");
        entry.work = Some(crate::model::Work {
            steps: vec![(failed, name.into())],
            details: vec![StepDetail {
                input: input.into(),
                output: output.into(),
                ..Default::default()
            }],
            ..Default::default()
        });
        entry
    };
    let answer = r#"{"type":"item.completed","item":{"type":"agent_message","text":"ok"}}"#;
    let mut previous = vec![
        step("Started Codex CLI · Review", command, &launch, false),
        step("Read one.output", task, &format!("OUT={path}"), false),
        step(
            "Read answer.jsonl",
            "/tmp/other/answer.jsonl",
            answer,
            false,
        ),
        step("Read answer.jsonl", path, answer, true),
        step("Read answer.jsonl", path, "Starting", false),
    ];
    let legacy = StepDetail {
        input: command.into(),
        ..Default::default()
    };
    assert!(!Background::collect(&previous).answered_report(&legacy));

    previous.push(step("Read answer.jsonl", path, answer, false));
    let collected = Background::collect(&previous);
    assert!(collected.answered_report(&legacy));
    for (i, entry) in previous.iter().enumerate() {
        let detail = &entry.work.as_ref().unwrap().details[0];
        let linked = collected.command(detail);
        assert_eq!(linked, (i == 0 || i == 5).then_some(command));
    }

    // Older reports have only the command. Do not assign one reply to
    // two runs with identical commands, even when they reuse a task ID.
    previous.push(step("Started Codex CLI · Review", command, &launch, false));
    let collected = Background::collect(&previous);
    assert!(!collected.answered_report(&legacy));
    assert!(!collected.answered_report(&StepDetail {
        task_id: Some("one".into()),
        ..legacy
    }));
}

#[test]
fn redirected_task_reply_requires_matching_file() {
    let cmd = r#"codex exec --json 'test' > "$d/answer.jsonl" 2>&1"#;
    assert_eq!(
        redirected(cmd, "4\tOUT=/tmp/x/answer.jsonl"),
        Some("/tmp/x/answer.jsonl")
    );
    assert_eq!(redirected(cmd, "4\tOUT=/tmp/x/other.jsonl"), None);
    let other = "4\tOUT=/tmp/old/answer.jsonl";
    let exact = "4\tOUT=/tmp/review/answer.jsonl";
    let cmd = "codex exec - > /tmp/review/answer.jsonl";
    assert_eq!(redirected(cmd, other), None);
    assert_eq!(redirected(cmd, exact), Some("/tmp/review/answer.jsonl"));
    let cmd = r#"codex exec 'compare x > y' > "$dir/review/answer.jsonl""#;
    assert_eq!(redirected(cmd, exact), Some("/tmp/review/answer.jsonl"));
    assert_eq!(redirected(cmd, other), None);
    assert_eq!(
        redirected(cmd, &format!("{exact}\nOUT=/new/review/answer.jsonl")),
        None
    );
    let cmd = r#"codex exec "review the patch">"a dir/out.jsonl""#;
    assert_eq!(
        redirected(cmd, "OUT=/tmp/a dir/out.jsonl"),
        Some("/tmp/a dir/out.jsonl")
    );
    for cmd in [
        "codex exec 'review > /tmp/old/answer.jsonl only'",
        "codex exec 'review' 2> /tmp/old/answer.jsonl",
        "codex exec 'review'; cat > /tmp/old/answer.jsonl",
        "echo 'codex exec' > /tmp/old/answer.jsonl",
    ] {
        assert_eq!(redirected(cmd, other), None, "{cmd}");
    }
}

pub(super) fn task_output(launch: &str) -> Option<(&str, &str)> {
    let (id, output) = launch
        .strip_prefix("Command running in background with ID: ")?
        .split_once(". Output is being written to: ")?;
    let (path, _) = output.split_once(". You will be notified")?;
    (!id.is_empty() && path.rsplit(['/', '\\']).next()?.strip_suffix(".output")? == id)
        .then_some((id, path))
}

#[test]
fn ordinary_workflow_paragraphs_stay_in_replies_with_consultations() {
    let text = "I checked both options.\n\nWorkflow B has fewer steps.\nKeep it.";
    let mut entry = Entry::output("Claude", text);
    entry.exchanges.push(crate::model::Exchange {
        from: Provider::Claude,
        to: Provider::Codex,
        request: "Which one?".into(),
        reply: "B".into(),
    });
    let background = Background::default();
    assert_eq!(background.body(&entry), text);
    entry
        .body
        .push_str(&format!("\n\nWorkflow {}", uuid::Uuid::new_v4()));
    assert_eq!(background.body(&entry), text);
}
