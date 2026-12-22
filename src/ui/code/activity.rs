use super::*;
use crate::intelligence::{Activity, HISTORY, Lookup};
use egui::{Align, FontId, Layout, vec2};

#[derive(Default, PartialEq, Copy, Clone)]
enum Scope {
    #[default]
    All,
    Agents,
    You,
}

#[derive(Default)]
pub(super) struct Panel {
    open: bool,
    scope: Scope,
}

fn time(at: i64) -> String {
    model::local_time(at).map_or_else(|| "—".into(), |t| t.strftime("%H:%M:%S").to_string())
}

fn age(at: Option<i64>) -> String {
    let Some(at) = at else { return "Never".into() };
    let seconds = jiff::Timestamp::now().as_second().saturating_sub(at);
    match seconds {
        ..=4 => "Just now".into(),
        5..=59 => format!("{seconds}s ago"),
        60..=3599 => format!("{}m ago", seconds / 60),
        3600..=86399 => format!("{}h ago", seconds / 3600),
        _ => format!("{}d ago", seconds / 86400),
    }
}

fn duration(d: Duration) -> String {
    match d.as_millis() {
        0 => "<1 ms".into(),
        n => format!("{n} ms"),
    }
}

fn who(provider: Option<Provider>) -> &'static str {
    provider.map_or("You", Provider::name)
}

fn mark(ui: &mut Ui, provider: Option<Provider>) {
    let (icon, ink) = provider.map_or((Icon::Search, colors().blue), |p| {
        Icon::route(Route::Single(p))
    });
    let (_, r) = ui.allocate_space(vec2(16., 16.));
    icon.draw(ui.painter(), r.center(), 15., ink);
}

impl Panel {
    /// Keep the status visible during searches. Agents can update the in-memory
    /// history from a worker, so refresh while this dialog is on screen.
    pub fn show(&mut self, ui: &mut Ui, usage: &Activity) -> bool {
        ui.ctx().request_repaint_after(Duration::from_secs(1));
        let agents = usage.calls.iter().sum::<usize>();
        if !self.open {
            let frame = Frame::new()
                .fill(colors().canvas)
                .corner_radius(8)
                .inner_margin(6);
            frame.show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    let check = age(usage.checked).to_lowercase();
                    let update = age(usage.updated).to_lowercase();
                    ui.label(label(format!("Checked {check}   ·   Updated {update}")));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if chrome::control(
                            ui,
                            Some(Icon::Chart),
                            "Index activity",
                            colors().blue,
                            false,
                            FontId::proportional(13.),
                        )
                        .clicked()
                        {
                            self.open = true;
                        }
                        let searches = if usage.searches == 1 {
                            "search"
                        } else {
                            "searches"
                        };
                        let calls = if agents == 1 {
                            "agent call"
                        } else {
                            "agent calls"
                        };
                        ui.label(label(format!(
                            "{} {searches}   ·   {agents} {calls}",
                            usage.searches
                        )));
                    });
                });
            });
        }
        if !self.open {
            return false;
        }
        ui.add_space(6.);
        ui.horizontal(|ui| {
            ui.label(title("Index activity"));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.add(primary("Back to search")).clicked() {
                    self.open = false;
                }
            });
        });
        ui.add_space(5.);
        let last = usage.recent.front();
        card().fill(colors().canvas).show(ui, |ui| {
            ui.columns(3, |cols| {
                for (col, (key, at, detail)) in cols.iter_mut().zip([
                    (
                        "Last checked",
                        usage.checked,
                        format!(
                            "{} · {} files reused",
                            duration(usage.scan_time),
                            usage.reused
                        ),
                    ),
                    (
                        "Last updated",
                        usage.updated,
                        usage.updated.map(time).unwrap_or_default(),
                    ),
                    (
                        "Last used",
                        last.map(|e| e.at.as_second()),
                        last.map_or_else(
                            || "No lookups yet".to_owned(),
                            |e| format!("{} · {}", who(e.agent), e.mode.label()),
                        ),
                    ),
                ]) {
                    col.label(label(key));
                    let value = col.label(title(age(at)));
                    if let Some(at) = at {
                        value.on_hover_text(time(at));
                    }
                    col.add(egui::Label::new(label(&detail)).truncate())
                        .on_hover_text(detail);
                }
            });
        });
        ui.add_space(4.);
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("This session").family(bold()));
            for p in BOTH {
                ui.add_space(6.);
                mark(ui, Some(p));
                ui.label(format!("{}  {}", p.name(), usage.calls[p as usize]));
            }
            ui.add_space(6.);
            mark(ui, None);
            ui.label(format!("You  {}", usage.searches));
        });
        ui.horizontal_wrapped(|ui| {
            for (scope, name, n) in [
                (Scope::All, "All", agents + usage.searches),
                (Scope::Agents, "Agents", agents),
                (Scope::You, "You", usage.searches),
            ] {
                ui.selectable_value(&mut self.scope, scope, format!("{name} · {n}"));
            }
            ui.label(label(format!(
                "Last {HISTORY} lookups in this tab   ·   Local time"
            )));
        });
        ui.separator();
        let mut visible = usage
            .recent
            .iter()
            .filter(|e| match self.scope {
                Scope::All => true,
                Scope::Agents => e.agent.is_some(),
                Scope::You => e.agent.is_none(),
            })
            .peekable();
        if visible.peek().is_none() {
            ui.label(label(match self.scope {
                Scope::Agents => "No recent explore_code calls from Claude or Codex.",
                Scope::You => "No recent searches.",
                Scope::All => "Search for a symbol or share with an agent to see activity here.",
            }));
        }
        ScrollArea::vertical()
            .id_salt(("index activity", self.scope as u8))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for event in visible {
                    event_row(ui, event);
                }
            });
        true
    }
}

fn event_row(ui: &mut Ui, event: &Lookup) {
    let c = colors();
    let width = ui.available_width();
    let (mut r, response) = ui.allocate_exact_size(vec2(width, 36.), egui::Sense::hover());
    let (icon, ink) = event
        .agent
        .map_or((Icon::Search, c.blue), |p| Icon::route(Route::Single(p)));
    let p = ui.painter();
    p.hline(r.x_range(), r.bottom(), Stroke::new(1_f32, c.edge));
    icon.draw(p, r.left_center() + vec2(10., 0.), 15., ink);
    let at = time(event.at.as_second());
    let elapsed = duration(event.elapsed);
    let source = if event.agent.is_some() {
        "explore_code"
    } else {
        "Local search"
    };
    let hint = format!(
        "{} · {source} · {} · {} · {} · {elapsed} · {at}",
        who(event.agent),
        event.mode.label(),
        event.symbol,
        event.outcome
    );
    response.on_hover_text(hint);
    r.min.x += 25.;
    let center = r.center().y;
    let right = |x: f32, text: &str, color| {
        p.text(
            egui::pos2(x, center),
            egui::Align2::RIGHT_CENTER,
            text,
            FontId::proportional(12.),
            color,
        )
        .left()
            - 12.
    };
    r.max.x = right(r.right(), &at, c.muted);
    r.max.x = right(r.right(), &elapsed, c.muted);
    r.max.x = right(r.right(), &event.outcome, c.fg);
    for (text, w, color) in [
        (who(event.agent), 66., c.fg),
        (event.mode.label(), 86., c.blue),
    ] {
        chrome::line(p, r, text, FontId::proportional(13.), color);
        r.min.x += w;
    }
    if width > 640. {
        chrome::line(p, r, source, FontId::monospace(11.5), c.muted);
        r.min.x += 105.;
    }
    chrome::line(p, r, &event.symbol, FontId::monospace(12.), c.fg);
}
