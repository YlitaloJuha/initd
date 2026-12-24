//! Cross-provider exchanges are local disclosures, independent of the lead's
//! message and its Copy, Quote and Ask actions.
use super::*;
use crate::{model::other, provider::consultation::invocation};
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
        scroll::keep_place(ui);
        ui.data_mut(|d| d.insert_temp(id, !open));
        ui.ctx().request_repaint();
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
                || name == "Codex CLI output"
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
    commands: HashMap<*const crate::model::StepDetail, &'a str>,
    resolved: std::collections::HashSet<&'a str>,
}

impl<'a> Background<'a> {
    pub(super) fn collect(entries: &'a [Entry]) -> Self {
        let mut result = Self::default();
        let mut launches = HashMap::new();
        for entry in entries {
            if entry.input || entry.author.split('·').next().map(str::trim) != Some("Claude") {
                continue;
            }
            let Some(work) = &entry.work else { continue };
            for (i, ((failed, name), detail)) in work.steps.iter().zip(&work.details).enumerate() {
                if *failed {
                    continue;
                }
                if name.starts_with("Started Codex CLI ·")
                    && let Some(path) = task_output(&detail.output)
                {
                    launches.insert(path, detail);
                } else if name.starts_with("Read ")
                    && (!detail.output.is_empty() || detail.output_file.is_some())
                    && let Some(&launch) = launches.get(detail.input.as_str())
                {
                    let command = launch.input.as_str();
                    // A wrapper may print the location of redirected JSONL.
                    // Require both the reported path and a subsequent recorded Read.
                    let reply = redirected(command, &detail.output)
                        .and_then(|path| {
                            work.steps.iter().zip(&work.details).skip(i + 1).find_map(
                                |((failed, title), d)| {
                                    (!*failed
                                        && title.starts_with("Read ")
                                        && d.input == path
                                        && (d.output_file.is_some()
                                            || d.output.contains(r#""agent_message""#)))
                                    .then_some(d)
                                },
                            )
                        })
                        .unwrap_or(detail);
                    result.commands.insert(std::ptr::from_ref(reply), command);
                    result.commands.insert(std::ptr::from_ref(launch), command);
                    result.resolved.insert(command);
                }
            }
        }
        result
    }

    pub(super) fn body<'b>(&self, entry: &'b Entry) -> &'b str {
        if entry.author.starts_with("Claude · Codex CLI · ")
            && entry.work.as_ref().is_some_and(|w| {
                w.details
                    .iter()
                    .any(|d| self.resolved.contains(d.input.as_str()))
            })
        {
            entry.body.strip_suffix("\n\nClaude reported the command status only. No Codex transcript was returned to initd.").unwrap_or(&entry.body)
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
    let (_, redirect) = command.split_once('>')?;
    let target = redirect
        .split_whitespace()
        .next()?
        .trim_matches(['"', '\'']);
    let file = target.rsplit(['/', '\\']).next()?;
    output
        .lines()
        .filter_map(|line| read_line(line).strip_prefix("OUT="))
        .find(|path| !file.is_empty() && path.rsplit(['/', '\\']).next() == Some(file))
}

#[test]
fn redirected_task_reply_requires_matching_file() {
    let cmd = r#"codex exec --json 'test' > "$d/answer.jsonl" 2>&1"#;
    assert_eq!(
        redirected(cmd, "4\tOUT=/tmp/x/answer.jsonl"),
        Some("/tmp/x/answer.jsonl")
    );
    assert_eq!(redirected(cmd, "4\tOUT=/tmp/x/other.jsonl"), None);
    assert_eq!(cli_reply(Provider::Codex,"1\t{\"type\":\"item.completed\",\"item\":{\"type\":\"agent_message\",\"text\":\"yes\"}}").as_deref(),Some("yes"));
}

fn task_output(launch: &str) -> Option<&str> {
    let (id, output) = launch
        .strip_prefix("Command running in background with ID: ")?
        .split_once(". Output is being written to: ")?;
    let (path, _) = output.split_once(". You will be notified")?;
    (path.rsplit(['/', '\\']).next()?.strip_suffix(".output")? == id).then_some(path)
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
    let Some(p) = BOTH
        .into_iter()
        .find(|p| entry.author.split('·').next().unwrap_or_default().trim() == p.name())
    else {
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
            || (name == "Codex CLI output"
                && background.resolved.contains(input)
                && detail.is_some_and(|d| d.output.is_empty() && d.output_file.is_none()))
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
    if let Some(request) = invocation(other(p), input).filter(|s| !s.is_empty()) {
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
        direct(
            ui,
            other(p),
            invocation(other(p), input).as_deref().unwrap_or_default(),
            &reply,
            action,
        );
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
    for line in output.lines() {
        let line = read_line(line);
        if !line.starts_with('{') {
            continue;
        }
        let Ok(event) = serde_json::from_str::<serde_json::Value>(line) else {
            continue;
        };
        match provider {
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
    (!messages.is_empty()).then(|| messages.join("\n\n"))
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
