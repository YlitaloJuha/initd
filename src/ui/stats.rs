use super::*;
use crate::store::Desk;
use crate::usage::{
    self, Window, history,
    prices::{self, Rate},
    summary::{Filter, Report, Sum},
};
use eframe::egui::{Align2, FontId, Rect, Sense, vec2};

#[derive(Default, Copy, Clone, PartialEq, Eq)]
pub(super) enum Section {
    #[default]
    Tokens,
    Cost,
    Limits,
    History,
}
#[derive(Default)]
struct Source {
    busy: bool,
    imported: Option<history::Imported>,
    error: String,
}
#[derive(Default)]
pub(super) struct View {
    pub section: Section,
    filter: Filter,
    sources: [Source; 2],
    quota_busy: bool,
    quota_error: String,
    windows: Vec<Window>,
    editing: Option<(Provider, String, Rate)>,
    cached: Option<(i64, usize, Report)>,
    cached_session: usize,
}

impl View {
    pub fn finish_import(&mut self, p: Provider, result: Reply<history::Imported>) {
        let s = &mut self.sources[p as usize];
        s.busy = false;
        match result {
            Ok(imported) => {
                s.imported = Some(imported);
                s.error.clear();
            }
            Err(e) => s.error = e,
        }
        self.cached = None;
    }
    pub fn finish_quota(&mut self, result: Reply<Vec<Window>>) {
        self.quota_busy = false;
        match result {
            Ok(windows) => {
                self.windows = windows;
                self.quota_error.clear();
            }
            Err(e) => self.quota_error = e,
        }
    }

    fn report(&mut self, desk: &Desk) -> &Report {
        let now = Local::now().timestamp();
        let size = desk
            .sessions
            .iter()
            .map(|s| s.ledger.records.len())
            .sum::<usize>();
        if self.cached_session != desk.active
            || self.cached.as_ref().is_none_or(|(minute, n, r)| {
                *minute != now / 60 || *n != size || r.filter != self.filter
            })
        {
            let mut r = Report::new(self.filter, now);
            for (index, s) in desk.sessions.iter().enumerate() {
                if self.filter.current && desk.active != index {
                    continue;
                }
                for row in s.ledger.records.iter().rev() {
                    r.session_row(&desk.prices, row, index);
                }
            }
            if !self.filter.current {
                for src in &self.sources {
                    if let Some(data) = &src.imported {
                        for row in &data.rows {
                            r.add(&desk.prices, row, true);
                        }
                    }
                }
            }
            self.cached = Some((now / 60, size, r));
            self.cached_session = desk.active;
        }
        &self.cached.as_ref().unwrap().2
    }
}
impl App {
    pub(super) fn usage(&mut self, ui: &mut Ui, ctx: &Context) {
        let view = &mut self.stats;
        if view.editing.is_none() {
            ctx.input_mut(|input| {
                for (key, section) in [
                    (Key::C, Section::Cost),
                    (Key::T, Section::Tokens),
                    (Key::L, Section::Limits),
                ] {
                    if input.consume_key(egui::Modifiers::NONE, key) {
                        view.section = section;
                    }
                }
                for (key, days) in [
                    (Key::Num1, 1),
                    (Key::Num2, 7),
                    (Key::Num3, 30),
                    (Key::Num4, 90),
                ] {
                    if input.consume_key(egui::Modifiers::COMMAND | egui::Modifiers::SHIFT, key) {
                        view.filter.days = days;
                    }
                }
            });
        }
        ui.horizontal_wrapped(|ui| {
            for (s, name) in [
                (Section::Tokens, "Tokens"),
                (Section::Cost, "Cost"),
                (Section::Limits, "Limits"),
                (Section::History, "Local history"),
            ] {
                ui.selectable_value(&mut view.section, s, name);
            }
            if matches!(view.section, Section::Tokens | Section::Cost) {
                ui.separator();
                for (days, name) in [(1, "24h"), (7, "7d"), (30, "30d"), (90, "90d")] {
                    ui.selectable_value(&mut view.filter.days, days, name);
                }
            }
        });
        ui.separator();
        // Keep the tabs anchored and let each report remember its own scroll offset.
        ScrollArea::both()
            .id_salt(("usage report", self.stats.section as u8))
            .auto_shrink([false, false])
            .show(ui, |ui| self.usage_report(ui, ctx));
    }

    fn usage_report(&mut self, ui: &mut Ui, ctx: &Context) {
        match self.stats.section {
            Section::Limits => {
                self.limits(ui, ctx);
                return;
            }
            Section::History => {
                self.import_settings(ui, ctx);
                return;
            }
            _ => {}
        }
        let view = &mut self.stats;
        let f = &mut view.filter;
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(&mut f.provider, None, "Both providers");
            for p in BOTH {
                ui.selectable_value(&mut f.provider, Some(p), p.name());
            }
            ui.separator();
            ui.checkbox(&mut f.current, "Current session");
            ComboBox::from_id_salt("usage speed")
                .width(98.)
                .selected_text(match f.fast {
                    None => "Any speed",
                    Some(true) => "Fast",
                    Some(false) => "Standard",
                })
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut f.fast, None, "Any speed");
                    ui.selectable_value(&mut f.fast, Some(false), "Standard");
                    ui.selectable_value(&mut f.fast, Some(true), "Fast");
                });
        });
        let cost = view.section == Section::Cost;
        if cost {
            ui.label(label("Estimated API value in USD. Subscription billing may differ. Models without a rate or a reported cost stay unpriced."));
        }
        ui.add_space(6.);
        let report = view.report(&self.desk);
        let item = overview(ui, report, cost);
        if !report.filter.current && !report.sessions.is_empty() {
            egui::CollapsingHeader::new("By session").show(ui, |ui| {
                let mut sessions = report.sessions.iter().collect::<Vec<_>>();
                sessions.sort_by(|a, b| amount(b.1, cost).total_cmp(&amount(a.1, cost)));
                for (&i, sum) in sessions {
                    let s = &self.desk.sessions[i];
                    ui.horizontal_wrapped(|ui| {
                        ui.label(s.name()).on_hover_text(
                            s.folders
                                .iter()
                                .map(|d| d.display().to_string())
                                .collect::<Vec<_>>()
                                .join("\n"),
                        );
                        ui.label(label(format!(
                            "{} turns    ·    {} tokens    ·    {}",
                            number(sum.requests),
                            value(sum, false),
                            value(sum, true)
                        )));
                    });
                }
            });
        }
        if let Some((p, name)) = item {
            let rate = self.desk.prices[p as usize]
                .get(&name)
                .copied()
                .or_else(|| prices::reference(p, &name))
                .unwrap_or_default();
            self.stats.editing = Some((p, name, rate));
        }
        if cost {
            self.price_editor(ui, ctx);
        }
    }

    fn price_editor(&mut self, ui: &mut Ui, ctx: &Context) {
        if let Some((p, name, mut rate)) = self.stats.editing.clone() {
            ui.separator();
            ui.label(title(format!("{} · {name}", p.name())));
            ui.label(label("Custom USD per million tokens overrides reported amounts for this model. Use 0 for an unknown Fast multiplier."));
            ui.horizontal_wrapped(|ui| {
                for (caption, value) in [
                    ("Input", &mut rate.input),
                    ("Output", &mut rate.output),
                    ("Read", &mut rate.read),
                    ("Write", &mut rate.write),
                    ("Fast ×", &mut rate.fast),
                ] {
                    ui.label(label(caption));
                    ui.add(
                        egui::DragValue::new(value)
                            .speed(0.01)
                            .range(0.0..=1_000_000.0)
                            .max_decimals(6),
                    );
                }
            });
            self.stats.editing = Some((p, name.clone(), rate));
            ui.horizontal_wrapped(|ui| {
                let store = ui
                    .add_enabled(
                        (rate.input > 0. || rate.output > 0.)
                            && (rate.fast == 0. || rate.fast >= 1.),
                        primary("Save rate"),
                    )
                    .clicked();
                let reset = ui.button("Use default").clicked();
                if store || reset {
                    if store {
                        self.desk.prices[p as usize].insert(name, rate);
                    } else {
                        self.desk.prices[p as usize].remove(&name);
                    }
                    self.stats.cached = None;
                    self.changed(ctx);
                }
                if store || reset || ui.button("Cancel").clicked() {
                    self.stats.editing = None;
                }
            });
        }
        ui.separator();
        ui.label(label("Reference rates from 16 Dec 2026 use standard short-context text pricing and short cache writes. Long contexts, regional adjustments and tool fees can differ. The CLI’s total takes precedence unless you set an override."));
        ui.horizontal_wrapped(|ui| {
            ui.hyperlink_to(
                "Claude pricing",
                "https://platform.claude.com/docs/en/about-claude/pricing",
            );
            ui.hyperlink_to(
                "OpenAI pricing",
                "https://developers.openai.com/api/docs/pricing/",
            );
        });
    }

    fn limits(&mut self, ui: &mut Ui, ctx: &Context) {
        let now = Local::now().timestamp();
        ui.label(label("Latest account windows reported by each CLI on this computer. Snapshots can be stale, including after switching accounts."));
        let mut refresh = false;
        for p in BOTH {
            ui.separator();
            ui.horizontal_wrapped(|ui| {
                ui.label(title(p.name()));
                if p == Provider::Codex {
                    let ready = !self.stats.quota_busy
                        && self.setup.info[1].signed_in
                        && !self.setup.updating[1];
                    refresh = ui
                        .add_enabled(
                            ready,
                            Button::new(if self.stats.quota_busy {
                                "Checking…"
                            } else {
                                "Refresh limits"
                            }),
                        )
                        .on_hover_text(
                            "Ask the signed-in Codex CLI for a quota snapshot. No model turn.",
                        )
                        .clicked();
                }
            });
            let mut windows = vec![];
            for s in &self.desk.sessions {
                usage::merge_windows(&mut windows, s.ledger.limits[p as usize].iter().cloned());
            }
            if p == Provider::Codex {
                usage::merge_windows(&mut windows, self.stats.windows.iter().cloned());
                if !self.stats.quota_error.is_empty() {
                    ui.colored_label(colors().warn, &self.stats.quota_error);
                }
            }
            if windows.is_empty() {
                ui.label(label(if p==Provider::Claude{"Waiting for a Claude rate limit event. You can also use /usage inside Claude Code."}else{"No quota snapshot. Sign in under Providers to refresh."}));
            }
            for w in &windows {
                limit_bar(ui, w, now);
            }
        }
        if refresh {
            self.stats.quota_busy = true;
            let exe = self.setup.info[1].exe.clone();
            self.background(ctx, move || {
                Message::Quota(provider::codex::limits(&exe).map_err(|e| format!("{e:#}")))
            });
        }
        ctx.request_repaint_after(Duration::from_secs(30));
    }

    fn import_settings(&mut self, ui: &mut Ui, ctx: &Context) {
        ui.label("The dashboard starts with initd’s own activity. You can add other local sessions for each provider.");
        ui.label(label("A one-time scan reads up to 90 days of local JSONL transcripts, which can contain prompts and replies. Only usage counters, timestamps, model names and speed are kept in memory. Nothing is uploaded. Known initd sessions are excluded."));
        for p in BOTH {
            let src = &mut self.stats.sources[p as usize];
            ui.separator();
            ui.label(title(p.name()));
            let Some(root) = history::directory(p) else {
                ui.label("Cannot locate the history folder.");
                continue;
            };
            for path in history::roots(p, &root) {
                ui.label(label(path.display().to_string()));
            }
            if p == Provider::Codex {
                ui.label(label("Includes compressed rollouts and archived sessions."));
            }
            if let Some(data) = &src.imported {
                ui.label(format!(
                    "{} files scanned · {} usage records · {} skipped",
                    data.scanned,
                    data.rows.len(),
                    data.skipped
                ));
                if data.limited {
                    ui.colored_label(
                        colors().warn,
                        "Partial scan · reached the local size or record limit",
                    );
                }
            }
            if !src.error.is_empty() {
                ui.colored_label(colors().warn, &src.error);
            }
            if src.busy {
                Flick::busy(ui);
                continue;
            }
            let mut clear = false;
            let mut scan = false;
            ui.horizontal_wrapped(|ui| {
                scan = ui.button(format!("Allow one {} scan", p.name())).clicked();
                if src.imported.is_some() {
                    clear = ui.button("Forget imported counts").clicked();
                }
            });
            if clear {
                src.imported = None;
                self.stats.cached = None;
            }
            if scan {
                src.busy = true;
                src.error.clear();
                let ours = self
                    .desk
                    .sessions
                    .iter()
                    .filter_map(|s| s.threads[p as usize].id.clone())
                    .collect::<HashSet<_>>();
                self.background(ctx, move || {
                    Message::Imported(
                        p,
                        history::scan(p, &root, &ours, Local::now().timestamp())
                            .map_err(|e| format!("{e:#}")),
                    )
                });
            }
        }
    }
}

pub(super) fn number(n: u64) -> String {
    let s = n.to_string();
    let mut formatted = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            formatted.push(',');
        }
        formatted.push(c);
    }
    formatted
}
fn count(n: u64) -> String {
    if n >= 1_000_000_000 {
        format!("{:.2}B", n as f64 / 1e9)
    } else if n >= 1_000_000 {
        format!("{:.2}M", n as f64 / 1e6)
    } else if n >= 10_000 {
        format!("{:.1}k", n as f64 / 1000.)
    } else {
        number(n)
    }
}
fn dollars(n: f64) -> String {
    if n > 0. && n < 0.01 {
        format!("$\u{2009}{n:.4}")
    } else {
        format!("$\u{2009}{n:.2}")
    }
}
fn value(s: &Sum, cost: bool) -> String {
    if cost && s.cost.priced > 0 {
        dollars(s.cost.total())
    } else if !cost && s.measured > 0 {
        count(s.tokens.total())
    } else {
        "—".into()
    }
}
fn hit(s: Sum) -> String {
    s.hit_rate()
        .map_or_else(|| "—".into(), |v| format!("{v:.1}%"))
}
fn time_label(t: i64, hour: bool) -> String {
    chrono::DateTime::from_timestamp(t, 0)
        .map(|d| {
            d.with_timezone(&Local)
                .format(if hour { "%H:%M" } else { "%d %b" })
                .to_string()
        })
        .unwrap_or_default()
}
fn limit_bar(ui: &mut Ui, w: &Window, now: i64) {
    ui.horizontal_wrapped(|ui| {
        ui.label(&w.label);
        if !w.state.is_empty() {
            ui.label(label(&w.state));
        }
        ui.label(label(format!(
            "Recorded {} {}",
            time_label(w.seen, false),
            time_label(w.seen, true)
        )));
    });
    let expired = w.reset.is_some_and(|r| r <= now);
    if expired {
        ui.label(label("Reset time passed · waiting for a fresh reading"));
        return;
    }
    if let Some(n) = w.used {
        let remaining = (100. - n).clamp(0., 100.);
        ui.horizontal(|ui| {
            let colour = if remaining < 15. {
                colors().warn
            } else {
                colors().blue
            };
            ui.colored_label(colour, format!("{remaining:.0}% remaining"));
            ui.add(
                egui::ProgressBar::new((remaining / 100.) as f32)
                    .fill(colour)
                    .desired_height(10.),
            );
        });
    }
    if let Some(r) = w.reset {
        let minutes = (r - now + 59) / 60;
        ui.label(label(format!(
            "Resets {} {} · {}h {}m left",
            time_label(r, false),
            time_label(r, true),
            minutes / 60,
            minutes % 60
        )));
    }
}

fn overview(ui: &mut Ui, r: &Report, cost: bool) -> Option<(Provider, String)> {
    let t = r.total;
    let summary = if cost {
        [
            ("Estimated value", value(&t, true)),
            ("CLI reported", dollars(t.cost.reported)),
            ("Fast premium", dollars(t.cost.premium)),
            ("Unpriced", number(t.cost.missing)),
        ]
    } else {
        [
            ("Tokens", value(&t, false)),
            (
                "Output",
                if t.measured > 0 {
                    count(t.tokens.output)
                } else {
                    "—".into()
                },
            ),
            ("Cache hit", hit(t)),
            ("initd turns", number(t.requests - r.imported)),
        ]
    };
    ui.columns(4, |cols| {
        for (i, (key, val)) in summary.iter().enumerate() {
            card().show(&mut cols[i], |ui| {
                ui.set_width(ui.available_width());
                ui.label(label(*key));
                ui.add(egui::Label::new(RichText::new(val).size(20.).strong()).truncate())
                    .on_hover_text(val);
            });
        }
    });
    if t.requests == 0 {
        ui.add_space(15.);
        ui.label("No activity in this selection.");
        ui.label(label("Run a prompt in initd or choose Local history to include an existing account’s CLI records."));
        return None;
    }
    if cost && t.cost.missing > 0 {
        ui.colored_label(colors().warn,"Partial total · some records have no price. Set a rate for models with reported tokens.");
    }
    if !cost && t.missing > 0 {
        ui.label(label(format!(
            "{} model records lack token counters and are excluded from totals.",
            t.missing
        )));
    }
    ui.horizontal_wrapped(|ui| {
        for p in BOTH {
            let summary = &r.providers[p as usize];
            if summary.requests > 0 {
                ui.colored_label(colour(p), format!("{}  {}", p.name(), value(summary, cost)));
            }
        }
        ui.label(label(format!(
            "{} Fast  ·  {} Duet sides  ·  {} background  ·  {} failed  ·  {} imported",
            number(r.fast),
            number(r.duet),
            number(r.background),
            number(r.failures),
            number(r.imported)
        )))
        .on_hover_text("Provider follow-ups from background work are included in initd turns");
        if r.measured_ms > 0 {
            ui.label(label(format!(
                "Mean turn {:.1}s",
                r.ms as f64 / 1000. / r.measured_ms as f64
            )));
        }
    });
    chart(ui, r, cost);
    ui.horizontal_wrapped(|ui| {
        if cost {
            for (category, n) in [
                ("Input", t.cost.input),
                ("Cache reads", t.cost.read),
                ("Cache writes", t.cost.write),
                ("Output", t.cost.output),
            ] {
                ui.label(label(format!("{category} {}", dollars(n))));
            }
            ui.label(label("CLI totals are unsplit."));
            if t.cost.cache_estimates>0{
                let delta=t.cost.cache_savings;
                let kind=if delta>=0.{"Estimated cache savings"}else{"Estimated cache overhead"};
                ui.label(label(format!("{kind} {}",dollars(delta.abs())))).on_hover_text("Compared with billing all cached reads and writes as new input, where a model rate is known.");
            }
        } else {
            for (category, n) in [
                ("Input", t.tokens.input),
                ("Cache reads", t.tokens.read),
                ("Cache writes", t.tokens.write),
                ("Output", t.tokens.output),
                ("Of which reasoning", t.tokens.reasoning),
            ] {
                ui.label(label(format!("{category} {}", number(n))));
            }
        }
    });
    ui.separator();
    ui.label(title("By model"));
    let mut edit = None;
    let mut rows = r.models.iter().collect::<Vec<_>>();
    rows.sort_by(|a, b| amount(b.1, cost).total_cmp(&amount(a.1, cost)));
    egui::Grid::new("breakdown")
        .num_columns(6)
        .spacing([16., 8.])
        .striped(true)
        .show(ui, |ui| {
            for column in ["Provider", "Model", "Tokens", "Cache hit", "Est. USD", ""] {
                ui.label(label(column));
            }
            ui.end_row();
            for ((p, model), s) in rows {
                ui.colored_label(colour(*p), p.name());
                let name = if model.is_empty() {
                    "Unreported"
                } else {
                    model.as_str()
                };
                ui.allocate_ui_with_layout(
                    vec2(180., 20.),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        ui.add(egui::Label::new(name).truncate())
                            .on_hover_text(name);
                    },
                );
                ui.label(value(s, false)).on_hover_text(format!(
                    "{} tokens · {} records",
                    number(s.tokens.total()),
                    s.requests
                ));
                ui.label(hit(*s));
                ui.label(value(s, true));
                if cost
                    && !model.is_empty()
                    && ui
                        .small_button(if s.cost.priced == 0 {
                            "Set price"
                        } else {
                            "Price"
                        })
                        .clicked()
                {
                    edit = Some((*p, model.clone()));
                }
                ui.end_row();
            }
        });
    edit
}
fn colour(p: Provider) -> Color32 {
    if p == Provider::Claude {
        colors().good
    } else {
        colors().blue
    }
}
fn amount(s: &Sum, cost: bool) -> f64 {
    if cost {
        s.cost.total()
    } else {
        s.tokens.total() as f64
    }
}
fn chart(ui: &mut Ui, report: &Report, cost: bool) {
    let max = report
        .buckets
        .iter()
        .map(|row| amount(&row[0], cost) + amount(&row[1], cost))
        .fold(0., f64::max);
    if max <= 0. {
        return;
    }
    let (area, response) = ui.allocate_exact_size(vec2(ui.available_width(), 138.), Sense::hover());
    let pen = ui.painter_at(area);
    let bounds = Rect::from_min_max(area.min + vec2(62., 8.), area.max - vec2(0., 22.));
    let step = bounds.width() / report.buckets.len() as f32;
    let width = (step * 0.77).min(62.);
    let font = FontId::proportional(11.);
    for n in 0..=3 {
        let y = bounds.bottom() - bounds.height() * (n as f32) / 3.;
        pen.hline(bounds.x_range(), y, Stroke::new(1_f32, colors().edge));
        let v = max * n as f64 / 3.;
        let text = if cost {
            dollars(v)
        } else {
            count(v.round() as u64)
        };
        pen.text(
            egui::pos2(bounds.left() - 8., y),
            Align2::RIGHT_CENTER,
            text,
            font.clone(),
            colors().muted,
        );
    }
    let hour = report.interval == 3600;
    for (i, row) in report.buckets.iter().enumerate() {
        let x = bounds.left() + step * (i as f32 + 0.5);
        let mut y = bounds.bottom();
        for p in BOTH {
            let h = (amount(&row[p as usize], cost) / max) as f32 * bounds.height();
            if h <= 0. {
                continue;
            }
            let rect = Rect::from_min_max(
                egui::pos2(x - width / 2., y - h),
                egui::pos2(x + width / 2., y),
            );
            pen.rect_filled(rect, 1., colour(p));
            y -= h;
        }
        let start = report.start + report.interval * i as i64;
        if (report.buckets.len() - i - 1).is_multiple_of(report.buckets.len().div_ceil(7)) {
            pen.text(
                egui::pos2(
                    x.clamp(area.left() + 20., area.right() - 20.),
                    area.bottom(),
                ),
                Align2::CENTER_BOTTOM,
                time_label(start + report.interval, hour),
                font.clone(),
                colors().muted,
            );
        }
        if response
            .hover_pos()
            .is_some_and(|p| (p.x - x).abs() <= step / 2.)
        {
            pen.vline(x, bounds.y_range(), Stroke::new(1_f32, colors().fg));
            response.clone().on_hover_ui(|ui| {
                ui.label(format!(
                    "{} {} – {} {}",
                    time_label(start, false),
                    time_label(start, true),
                    time_label(start + report.interval, false),
                    time_label(start + report.interval, true)
                ));
                for p in BOTH {
                    ui.label(format!("{}   {}", p.name(), value(&row[p as usize], cost)));
                }
            });
        }
    }
}
