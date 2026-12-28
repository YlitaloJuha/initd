//! Cross-provider exchanges are local disclosures, independent of the lead's
//! message and its Copy, Quote and Ask actions.
use super::*;
use crate::model::StepDetail;
use crate::{
    model::other,
    provider::consultation::{self, CODEX_OUTPUT, invocation},
};
use egui::{Align, FontId, Sense, vec2};

fn mark(ui: &Ui, p: Provider, at: egui::Pos2) {
    let (icon, ink) = Icon::route(Route::Single(p));
    icon.draw(ui.painter(), at, 17., ink);
}

fn disclosure(
    ui: &mut Ui,
    from: Provider,
    verb: &str,
    preview: &str,
    status: &str,
    body: impl FnOnce(&mut Ui),
) {
    let to = other(from);
    let id = ui.id().with("exchange");
    let open = ui.data(|d| d.get_temp::<bool>(id).unwrap_or_default());
    let c = colors();
    let title = format!("{} {verb} {}", from.name(), to.name());
    let width = ui.available_width();
    let (r, row) = ui.allocate_exact_size(vec2(width, 34.), Sense::click());
    row.widget_info(|| {
        egui::WidgetInfo::labeled(
            egui::WidgetType::Button,
            true,
            format!("{title}, {status}. Toggle transcript"),
        )
    });
    let paint = ui.painter_at(r);
    let hot = row.hovered() || row.has_focus();
    paint.rect_filled(r, 7., if hot { c.select } else { c.surface });
    paint.rect_stroke(
        r,
        7.,
        Stroke::new(1_f32, if hot { c.edge } else { c.border }),
        egui::StrokeKind::Inside,
    );
    let center = r.left_center();
    let mut x = 18.;
    let font = FontId::new(12.5, bold());
    for (p, name) in [(from, from.name()), (to, to.name())] {
        mark(ui, p, center + vec2(x, 0.));
        x += 13.;
        if width > 245. {
            let g = paint.layout_no_wrap(name.into(), font.clone(), c.fg);
            let w = g.size().x;
            paint.galley(center + vec2(x, -g.size().y / 2.), g, c.fg);
            x += w + 7.;
        }
        if p == from {
            if width > 245. {
                let g = paint.layout_no_wrap(verb.into(), FontId::proportional(12.5), c.muted);
                let w = g.size().x;
                paint.galley(center + vec2(x, -g.size().y / 2.), g, c.muted);
                x += w + 15.;
            } else {
                Icon::Right.draw(&paint, center + vec2(x + 2., 0.), 12., c.muted);
                x += 19.;
            }
        }
    }
    let end = r.right_center() - vec2(16., 0.);
    (if open { Icon::Down } else { Icon::Right }).draw(&paint, end, 14., c.muted);
    let status = if open { "Hide transcript" } else { status };
    let g = paint.layout_no_wrap(status.into(), FontId::proportional(12.), c.muted);
    let pos = end - vec2(12. + g.size().x, g.size().y / 2.);
    if pos.x > center.x + x {
        paint.galley(pos, g, c.muted);
        if !open && pos.x - center.x - x > 90. && !preview.is_empty() {
            let left = center.x + x + 7.;
            paint.vline(left, r.y_range().shrink(10.), Stroke::new(1_f32, c.edge));
            chrome::line(
                &paint,
                egui::Rect::from_min_max(
                    egui::pos2(left + 12., r.top()),
                    egui::pos2(pos.x - 14., r.bottom()),
                ),
                preview.lines().next().unwrap_or_default(),
                FontId::proportional(12.),
                c.muted,
            );
        }
    }
    if row
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(format!("{title} · {status}"))
        .clicked()
    {
        scroll::flip(ui, id, open);
    }
    if open {
        Frame::new()
            .inner_margin(egui::Margin::symmetric(12, 6))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                body(ui);
            });
    }
}

fn message(ui: &mut Ui, p: Provider, role: &str, text: &str, action: &mut Option<Action>) {
    ui.push_id(role, |ui| {
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(18., 22.), Sense::hover());
            mark(ui, p, r.center());
            ui.label(label(p.name()).family(bold()).color(colors().fg));
            ui.label(label(role));
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                if Icon::Copy
                    .button(ui, 22., false, &format!("Copy {role}"))
                    .clicked()
                {
                    ui.ctx().copy_text(text.to_owned());
                }
            });
        });
        ui.indent("message", |ui| {
            if role == "Reply"
                && let Some(summary) = report(text)
            {
                markdown::answer(ui, &summary, action, false, true);
                ui.collapsing("Original report", |ui| {
                    ui.add(
                        egui::Label::new(RichText::new(text).monospace())
                            .selectable(true)
                            .wrap(),
                    );
                });
            } else {
                markdown::answer(ui, text, action, false, true);
            }
        });
    });
}

fn direct(ui: &mut Ui, to: Provider, request: &str, reply: &str, action: &mut Option<Action>) {
    let name = format!("Ask {} directly", to.name());
    if chrome::tinted(ui,Some(Icon::route(Route::Single(to))),&name,colors().fg,false,FontId::proportional(12.5))
        .on_hover_text("Include this question and reply in a follow-up here. Nothing is sent until you send the message.").clicked(){
        *action=Some(Action::Direct(to,format!("{} · {request}\n\n{} · {reply}",other(to).name(),to.name())));
    }
}

fn exchange(ui: &mut Ui, from: Provider, request: &str, reply: &str, action: &mut Option<Action>) {
    disclosure(ui, from, "asked", request, "View transcript", |ui| {
        message(ui, from, "Request", request, action);
        ui.add_space(6.);
        message(ui, other(from), "Reply", reply, action);
        direct(ui, other(from), request, reply, action);
    });
}

fn cli(p: Provider, name: &str) -> bool {
    match p {
        Provider::Claude => {
            name.starts_with("Ran Codex CLI ·")
                || name.starts_with("Started Codex CLI ·")
                || name == CODEX_OUTPUT
                || name.starts_with("Running Codex CLI")
        }
        Provider::Codex => {
            name.starts_with("Ran Claude CLI ·") || name.starts_with("Running Claude CLI ·")
        }
    }
}

#[derive(Default)]
struct CommandPreview;
impl egui::cache::ComputerMut<(Provider, &str), Option<std::sync::Arc<str>>> for CommandPreview {
    fn compute(&mut self, (target, command): (Provider, &str)) -> Option<std::sync::Arc<str>> {
        invocation(target, command).map(Into::into)
    }
}

// Claude reports a launch, a status notification and a later Read as
// separate steps, often in separate messages. Match only the exact task
// output path returned by Bash. Never open a path from tool output.
#[derive(Default)]
pub(super) struct Background<'a> {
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
    pub(super) fn collect(entries: &'a [Entry]) -> Self {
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

    pub(super) fn answered(&self) -> usize {
        self.commands.len() + self.resolved.values().filter(|&&seen| seen).count()
    }

    fn answered_report(&self, detail: &StepDetail) -> bool {
        let key = (detail.input.as_str(), detail.task_id.as_deref());
        detail.output.is_empty()
            && detail.output_file.is_none()
            && self.resolved.get(&key) == Some(&true)
    }

    pub(super) fn body<'b>(&self, entry: &'b Entry) -> &'b str {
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

fn read_line(line: &str) -> &str {
    let line = line.trim_start();
    line.split_once(['\t', '→'])
        .filter(|(number, _)| number.parse::<usize>().is_ok())
        .map_or(line, |(_, s)| s.trim_start())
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
            details: vec![crate::model::StepDetail {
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
    let legacy = crate::model::StepDetail {
        input: command.into(),
        ..Default::default()
    };
    assert!(!Background::collect(&previous).answered_report(&legacy));

    previous.push(step("Read answer.jsonl", path, answer, false));
    let collected = Background::collect(&previous);
    assert!(collected.answered_report(&legacy));
    for (i, entry) in previous.iter().enumerate() {
        let detail = &entry.work.as_ref().unwrap().details[0];
        let linked = collected.commands.get(&std::ptr::from_ref(detail)).copied();
        assert_eq!(linked, (i == 0 || i == 5).then_some(command));
    }

    // Older reports have only the command. Do not assign one reply to
    // two runs with identical commands, even when they reuse a task ID.
    previous.push(step("Started Codex CLI · Review", command, &launch, false));
    let collected = Background::collect(&previous);
    assert!(!collected.answered_report(&legacy));
    assert!(!collected.answered_report(&crate::model::StepDetail {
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
    let line = r#"{"type":"item.completed","item":{"type":"agent_message","text":"yes"}}"#;
    assert_eq!(
        cli_reply(Provider::Codex, &format!("1\t{line}")).as_deref(),
        Some("yes")
    );
}

fn task_output(launch: &str) -> Option<(&str, &str)> {
    let (id, output) = launch
        .strip_prefix("Command running in background with ID: ")?
        .split_once(". Output is being written to: ")?;
    let (path, _) = output.split_once(". You will be notified")?;
    (!id.is_empty() && path.rsplit(['/', '\\']).next()?.strip_suffix(".output")? == id)
        .then_some((id, path))
}

pub(super) fn saved(
    ui: &mut Ui,
    entry: &Entry,
    dir: &std::path::Path,
    action: &mut Option<Action>,
    background: &Background,
) {
    for (n, e) in entry
        .exchanges
        .iter()
        .enumerate()
        .filter(|(_, e)| e.from != e.to)
    {
        ui.push_id(("exchange", n), |ui| {
            exchange(ui, e.from, &e.request, &e.reply, action)
        });
    }
    let Some(p) = author(&entry.author) else {
        return;
    };
    let Some(work) = &entry.work else { return };
    for (n, (failed, name)) in work.steps.iter().enumerate() {
        let detail = work.details.get(n);
        let input = detail.map_or("", |d| d.input.as_str());
        // The same command can run again, so match the launch itself.
        let linked = detail
            .and_then(|d| background.commands.get(&std::ptr::from_ref(d)))
            .copied();
        if (name.starts_with("Started Codex CLI ·") && linked.is_some())
            || (name == CODEX_OUTPUT
                && !failed
                && detail.is_some_and(|d| background.answered_report(d)))
        {
            continue;
        }
        let command = linked.unwrap_or(input);
        if !cli(p, name) && linked.is_none() && !name.starts_with("Ran ") {
            continue;
        }
        let request = ui.memory_mut(|m| {
            m.caches
                .cache::<egui::cache::FrameCache<Option<std::sync::Arc<str>>, CommandPreview>>()
                .get((other(p), command))
        });
        if !cli(p, name) && request.is_none() {
            continue;
        }
        let status = if detail.is_none() {
            "Details unavailable"
        } else if *failed {
            "Failed"
        } else if name.starts_with("Started ") {
            "Background"
        } else if detail.is_some_and(|d| !d.output.trim().is_empty() || d.output_file.is_some()) {
            "View output"
        } else {
            "No output"
        };
        ui.push_id(("cli", n), |ui| {
            disclosure(
                ui,
                p,
                "called",
                request
                    .as_deref()
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| name.split_once(" · ").map_or("", |(_, s)| s)),
                status,
                |ui| {
                    if let Some(d) = detail {
                        details::with_output(ui, d, dir, |ui, output| {
                            cli_body(ui, p, command, output, *failed, false, action)
                        });
                    } else {
                        ui.label(label("Command details were not saved."));
                    }
                },
            );
        });
    }
}

pub(super) fn has_cli(p: Provider, live: &crate::engine::Live) -> bool {
    live.steps.iter().any(|s| cli(p, s.title()))
}

pub(super) fn live(
    ui: &mut Ui,
    p: Provider,
    live: &crate::engine::Live,
    action: &mut Option<Action>,
) {
    for (n, s) in live
        .steps
        .iter()
        .enumerate()
        .filter(|(_, s)| cli(p, s.title()))
    {
        let status = if s.open() {
            "Running"
        } else if s.failed {
            "Failed"
        } else if s.output.is_empty() {
            "No output"
        } else {
            "View output"
        };
        ui.push_id(("cli", n), |ui| {
            disclosure(ui, p, "called", "", status, |ui| {
                cli_body(ui, p, &s.detail, &s.output, s.failed, s.open(), action)
            })
        });
    }
}

fn cli_body(
    ui: &mut Ui,
    p: Provider,
    input: &str,
    output: &str,
    failed: bool,
    running: bool,
    action: &mut Option<Action>,
) {
    let request = invocation(other(p), input).unwrap_or_default();
    if !request.is_empty() {
        message(ui, p, "Request", &request, action);
    }
    if !input.is_empty() {
        ui.collapsing("Command", |ui| {
            ui.add(
                egui::Label::new(RichText::new(input).monospace())
                    .selectable(true)
                    .wrap(),
            );
        });
    }
    if task_output(output).is_some() {
        ui.label(label(
            "Background command started. The reply appears when Claude reads the result.",
        ));
    } else if output.trim().is_empty() {
        ui.label(label(if running {
            "Waiting for CLI output…"
        } else {
            "No reply was captured for this command."
        }));
    } else if !failed
        && !running
        && let Some(reply) = cli_reply(other(p), output)
    {
        message(ui, other(p), "Reply", &reply, action);
        direct(ui, other(p), &request, &reply, action);
        ui.collapsing("Original CLI output", |ui| {
            details::result(ui, "", output, false, false)
        });
    } else if !failed && !running && output.len() <= 8192 && !output.starts_with('{') {
        message(ui, other(p), "CLI output", output, action);
    } else {
        ui.horizontal(|ui| {
            reply_author(
                ui,
                &format!("{} · CLI output", other(p).name()),
                colors().fg,
                false,
            )
        });
        details::result(ui, "", output, failed, running);
    }
}

// Only typed assistant text is a reply. Keep diagnostics and command
// results under their original CLI output label.
fn cli_reply(provider: Provider, output: &str) -> Option<String> {
    if output.len() > 512 * 1024 {
        return None;
    }
    let mut messages = vec![];
    let mut failed = false;
    for line in output.lines() {
        let line = read_line(line);
        if !line.starts_with('{') {
            continue;
        }
        let Ok(event) = serde_json::from_str::<serde_json::Value>(line) else {
            continue;
        };
        match provider {
            Provider::Codex if matches!(event["type"].as_str(), Some("turn.failed" | "error")) => {
                failed = true;
            }
            Provider::Codex if event["type"] == "turn.completed" => failed = false,
            Provider::Codex if event["type"] == "turn.started" && failed => {
                messages.clear();
                failed = false;
            }
            Provider::Claude if event["type"] == "result" && event["is_error"] == false => {
                return event["result"]
                    .as_str()
                    .filter(|s| !s.trim().is_empty())
                    .map(str::to_owned);
            }
            Provider::Codex
                if event["type"] == "item.completed"
                    && event["item"]["type"] == "agent_message" =>
            {
                if let Some(text) = event["item"]["text"]
                    .as_str()
                    .filter(|s| !s.trim().is_empty())
                {
                    messages.push(text.to_owned());
                }
            }
            _ => {}
        }
    }
    (!failed && !messages.is_empty()).then(|| messages.join("\n\n"))
}

fn report(text: &str) -> Option<String> {
    let value: serde_json::Value = serde_json::from_str(text).ok()?;
    let mut body = if let Some(verdict) = value["verdict"].as_str() {
        format!("**Verdict · {verdict}**\n\n{}", value["feedback"].as_str()?)
    } else {
        format!(
            "{}\n\n{}",
            value["outcome"].as_str()?,
            value["evidence"].as_str()?
        )
    };
    if let Some(items) = value["findings"].as_array() {
        for finding in items {
            body.push_str(&format!(
                "\n\n**{}**\n\n{}\n\n{}",
                finding["location"].as_str()?,
                finding["evidence"].as_str()?,
                finding["action"].as_str()?
            ));
        }
    }
    for (key, title) in [
        ("checks", "Checks"),
        ("uncertainties", "Uncertainties"),
        ("files", "Files"),
    ] {
        if let Some(items) = value[key].as_array().filter(|a| !a.is_empty()) {
            body.push_str(&format!("\n\n**{title}**\n"));
            for item in items {
                body.push_str(&format!("\n- {}", item.as_str()?));
            }
        }
    }
    Some(body)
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

#[test]
fn a_failed_codex_turn_does_not_promote_its_progress_to_a_reply() {
    let message =
        r#"{"type":"item.completed","item":{"type":"agent_message","text":"Checking now."}}"#;
    for ending in [
        r#"{"type":"turn.failed","error":{"message":"No result"}}"#,
        r#"{"type":"error","message":"Interrupted"}"#,
    ] {
        assert!(cli_reply(Provider::Codex, &format!("{message}\n{ending}")).is_none());
        let retry = format!(
            "{message}\n{ending}\n{}\n{}\n{}",
            r#"{"type":"turn.started"}"#,
            message.replace("Checking now.", "Done."),
            r#"{"type":"turn.completed"}"#
        );
        assert_eq!(cli_reply(Provider::Codex, &retry).as_deref(), Some("Done."));
    }
}

#[test]
fn cli_transcripts_exclude_tools_and_failed_results() {
    let events = r#"{"type":"item.completed","item":{"type":"command_execution","text":"not a reply"}}
{"type":"item.completed","item":{"type":"agent_message","text":"Reviewed"}}
{"type":"item.completed","item":{"type":"agent_message","text":"Looks good"}}"#;
    assert_eq!(
        cli_reply(Provider::Codex, events).as_deref(),
        Some("Reviewed\n\nLooks good")
    );
    assert_eq!(
        cli_reply(
            Provider::Claude,
            r#"{"type":"result","is_error":false,"result":"Confirmed"}"#
        )
        .as_deref(),
        Some("Confirmed")
    );
    assert!(
        cli_reply(
            Provider::Claude,
            r#"{"type":"result","is_error":true,"result":"error"}"#
        )
        .is_none()
    );
    assert!(cli_reply(Provider::Codex, "exit code 0").is_none());
}
