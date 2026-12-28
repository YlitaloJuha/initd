mod code;

use super::art::named;
use super::chrome::tinted;
use super::*;
use crate::store::Desk;
use crate::usage::{
    self, Countdown, Pace, Window, history,
    prices::{self, Rate},
    summary::{
        self, Filter, Metric, Origin, Report, Segment, Sum, compact, cost_segments, percent,
        speed_segments, token_segments, usd,
    },
};
use eframe::egui::{
    Align, Align2, CornerRadius, FontId, Layout, Pos2, Rect, Response, Sense, Shape, pos2, vec2,
};

#[derive(Default, Copy, Clone, PartialEq, Eq)]
pub(super) enum Section {
    #[default]
    Tokens,
    Cost,
    Limits,
    Code,
    History,
}
#[derive(Default, Copy, Clone, PartialEq, Eq)]
enum Breakdown {
    #[default]
    Model,
    Day,
    Session,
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
    breakdown: Breakdown,
    sources: [Source; 2],
    quota_busy: bool,
    quota_error: String,
    windows: Vec<Window>,
    editing: Option<(Provider, String, Rate)>,
    cached: Option<((i64, usize, usize), Report)>,
    code: code::View,
}

impl View {
    pub fn show_code_usage(&mut self) {
        self.section = Section::Code;
        self.code = code::View::default();
    }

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
        let local = Local::now();
        let size = desk
            .sessions
            .iter()
            .map(|s| s.ledger.records.len())
            .sum::<usize>();
        let key = (local.timestamp().as_second() / 60, size, desk.active);
        if self
            .cached
            .as_ref()
            .is_none_or(|(k, r)| *k != key || r.filter != self.filter)
        {
            let end = summary::period_end(&local, self.filter.days);
            let mut r = Report::new(self.filter, &end);
            for (index, s) in desk.sessions.iter().enumerate() {
                if self.filter.current && desk.active != index {
                    continue;
                }
                for row in s.ledger.records.iter().rev() {
                    r.add(&desk.prices, row, Origin::Session(index));
                }
            }
            if !self.filter.current {
                for p in BOTH {
                    if let Some(data) = &self.sources[p as usize].imported {
                        for (row, &session) in data.rows.iter().zip(&data.sessions) {
                            r.add(&desk.prices, row, Origin::Imported(p, session));
                        }
                    }
                }
            }
            self.cached = Some((key, r));
        }
        &self.cached.as_ref().unwrap().1
    }
    fn metric(&self) -> Metric {
        if self.section == Section::Cost {
            Metric::Cost
        } else {
            Metric::Tokens
        }
    }
}

enum Action {
    Close,
    Refresh,
}

impl App {
    pub(super) fn usage(&mut self, ui: &mut Ui, ctx: &Context) {
        let view = &mut self.stats;
        // The rate editor is only on screen, and typed into, under Cost.
        if view.editing.is_none() || view.section != Section::Cost {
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
                    // Shift turns the 1 of most layouts into this key.
                    (Key::Exclamationmark, 1),
                    (Key::Num2, 7),
                    (Key::Num3, 30),
                    (Key::Num4, 90),
                ] {
                    if input.consume_key(egui::Modifiers::COMMAND | egui::Modifiers::SHIFT, key) {
                        if view.section == Section::Code {
                            view.code.days = days;
                        } else {
                            view.filter.days = i64::from(days);
                        }
                    }
                }
            });
        }
        match self.usage_header(ui) {
            Some(Action::Close) => self.dialog = Dialog::None,
            Some(Action::Refresh) => self.usage_refresh(ctx),
            None => {}
        }
        ui.separator();
        // Keep the header anchored and let each report remember its own scroll offset.
        ScrollArea::vertical()
            .id_salt(("usage report", self.stats.section as u8))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let full = ui.available_width();
                let width = full.min(960.);
                ui.horizontal_top(|ui| {
                    ui.add_space(((full - width) / 2.).max(0.));
                    ui.vertical(|ui| {
                        ui.set_width(width - 4.);
                        ui.add_space(14.);
                        self.usage_report(ui, ctx);
                        ui.add_space(18.);
                    });
                });
            });
    }

    fn codex_ready(&self) -> bool {
        !self.stats.quota_busy && self.setup.info[1].signed_in && !self.setup.updating[1]
    }

    /// The breadcrumb and filters on the left; period, view, refresh and
    /// close on the right, so switching views never moves them.
    fn usage_header(&mut self, ui: &mut Ui) -> Option<Action> {
        let mut action = None;
        let standard = matches!(self.stats.section, Section::Tokens | Section::Cost);
        let (refreshable, hint) = match self.stats.section {
            Section::Limits => (
                self.codex_ready(),
                if self.stats.quota_busy {
                    "Checking Codex limits…"
                } else {
                    "Refresh limits · asks the signed-in Codex CLI for a quota snapshot, no model turn"
                },
            ),
            Section::History => (false, "Refresh usage"),
            _ => (true, "Refresh usage"),
        };
        let periods = [
            (1, "Past 24h", shortcut("Shift+1")),
            (7, "7 days", shortcut("Shift+2")),
            (30, "30 days", shortcut("Shift+3")),
            (90, "90 days", shortcut("Shift+4")),
        ];
        let narrow = ui.available_width() < 1020.;
        let compact = ui.available_width() < 845.;
        let view = &mut self.stats;
        ui.horizontal(|ui| {
            ui.set_height(32.);
            ui.spacing_mut().item_spacing.x = 2.;
            ui.add(
                egui::Label::new(RichText::new("Usage").size(14.).color(colors().muted))
                    .selectable(false),
            );
            slash(ui);
            if view.section == Section::Code {
                view.code.source_menu(ui);
            } else {
                provider_menu(ui, &mut view.filter.provider);
            }
            if standard && !compact {
                slash(ui);
                scope_menu(ui, &mut view.filter);
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 6.;
                if Icon::Close.button(ui, 26., false, "Close").clicked() {
                    action = Some(Action::Close);
                }
                let refresh = ui
                    .add_enabled_ui(refreshable, |ui| Icon::Refresh.button(ui, 26., false, hint))
                    .inner;
                if refresh.clicked() {
                    action = Some(Action::Refresh);
                }
                chrome::segments_with_hints(
                    ui,
                    &mut view.section,
                    &[
                        (Section::Cost, "Cost", "Cost (C)".into()),
                        (Section::Tokens, "Tokens", "Tokens (T)".into()),
                        (Section::Limits, "Limits", "Limits (L)".into()),
                        (
                            Section::Code,
                            "Code index",
                            "Lifetime searches and agent tool calls".into(),
                        ),
                        (
                            Section::History,
                            "Local history",
                            "Include other CLI sessions on this computer".into(),
                        ),
                    ],
                );
                if matches!(view.section, Section::Tokens | Section::Cost) && !compact {
                    if narrow {
                        let current = periods
                            .iter()
                            .find(|p| p.0 == view.filter.days)
                            .map_or("7 days", |p| p.1);
                        ComboBox::from_id_salt("usage period")
                            .width(86.)
                            .selected_text(current)
                            .show_ui(ui, |ui| {
                                ui.spacing_mut().item_spacing.y = 0.;
                                ui.set_min_width(112.);
                                for (days, name, keys) in &periods {
                                    if chrome::menu_choice(ui, name, view.filter.days == *days)
                                        .on_hover_text(keys)
                                        .clicked()
                                    {
                                        view.filter.days = *days;
                                        ui.close();
                                    }
                                }
                            });
                    } else {
                        chrome::segments_with_hints(ui, &mut view.filter.days, &periods);
                    }
                }
            });
        });
        if compact && matches!(view.section, Section::Tokens | Section::Cost) {
            ui.horizontal(|ui| {
                scope_menu(ui, &mut view.filter);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    chrome::segments_with_hints(ui, &mut view.filter.days, &periods);
                });
            });
        }
        action
    }

    fn usage_refresh(&mut self, ctx: &Context) {
        if self.stats.section != Section::Limits {
            self.stats.cached = None;
            return;
        }
        if !self.codex_ready() {
            return;
        }
        self.stats.quota_busy = true;
        let exe = self.setup.info[1].exe.clone();
        self.background(ctx, move || {
            Message::Quota(provider::codex::limits(&exe).map_err(|e| format!("{e:#}")))
        });
    }

    fn usage_report(&mut self, ui: &mut Ui, ctx: &Context) {
        match self.stats.section {
            Section::Code => {
                let (data, error) = self.store.code_usage.snapshot();
                self.stats.code.show(ui, &data, error.as_deref());
                ctx.request_repaint_after(Duration::from_secs(2));
                return;
            }
            Section::Limits => return self.limits(ui, ctx),
            Section::History => return self.import_settings(ui, ctx),
            _ => {}
        }
        let metric = self.stats.metric();
        let mut breakdown = self.stats.breakdown;
        let report = self.stats.report(&self.desk);
        let item = overview(ui, report, metric, &mut breakdown, &self.desk);
        self.stats.breakdown = breakdown;
        if let Some((p, name)) = item {
            let rate = self.desk.prices[p as usize]
                .get(&name)
                .copied()
                .or_else(|| prices::reference(p, &name))
                .unwrap_or_default();
            self.stats.editing = Some((p, name, rate));
        }
        if metric == Metric::Cost {
            self.price_editor(ui, ctx);
        }
    }

    fn price_editor(&mut self, ui: &mut Ui, ctx: &Context) {
        if let Some((p, name, mut rate)) = self.stats.editing.clone() {
            ui.add_space(18.);
            card().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    let (icon, tint) = Icon::route(Route::Single(p));
                    let (r, _) = ui.allocate_exact_size(vec2(18., 18.), Sense::hover());
                    icon.draw(ui.painter(), r.center(), 15., tint);
                    ui.label(RichText::new(&name).size(14.).color(colors().fg));
                });
                ui.label(label("Custom USD per million tokens overrides reported amounts for this model. Use 0 for an unknown Fast multiplier."));
                ui.add_space(4.);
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
                        ui.add_space(6.);
                    }
                });
                self.stats.editing = Some((p, name.clone(), rate));
                ui.add_space(4.);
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
            });
        }
        ui.add_space(18.);
        ui.label(label("Estimated API value in USD. Subscription billing may differ. Reference rates from 16 Dec 2026 use standard short-context text pricing and short cache writes. Long contexts, regional adjustments and tool fees can differ. The CLI’s total takes precedence unless you set an override. Select a model to set its rate."));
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
        let now = jiff::Timestamp::now().as_second();
        let provider = |ui: &mut Ui, p: Provider| {
            ui.horizontal(|ui| {
                provider_heading(ui, p);
                if p == Provider::Codex && self.stats.quota_busy {
                    ui.label(label("Checking…"));
                }
            });
            ui.add_space(8.);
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
                limit_frame().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(label(if p == Provider::Claude {
                        "Waiting for a Claude rate limit event. You can also use /usage inside Claude Code."
                    } else if self.setup.info[1].signed_in {
                        "No quota snapshot yet. Use the refresh button to ask the Codex CLI."
                    } else {
                        "No quota snapshot. Sign in under Providers to refresh."
                    }));
                });
            }
            for (n, w) in windows.iter().enumerate() {
                if n > 0 {
                    ui.add_space(10.);
                }
                limit_card(ui, p, w, now);
            }
        };
        if let Some(p) = self.stats.filter.provider {
            provider(ui, p);
        } else if ui.available_width() >= 660. {
            ui.columns(2, |cols| {
                for (col, p) in cols.iter_mut().zip(BOTH) {
                    provider(col, p);
                }
            });
        } else {
            provider(ui, BOTH[0]);
            ui.add_space(18.);
            provider(ui, BOTH[1]);
        }
        ui.add_space(18.);
        ui.label(label("Latest account windows reported by each CLI on this computer. Snapshots can be stale, including after switching accounts. The mark on each bar shows where even spending would be."));
        ctx.request_repaint_after(Duration::from_secs(30));
    }

    fn import_settings(&mut self, ui: &mut Ui, ctx: &Context) {
        ui.label("The dashboard starts with initd’s own activity. You can add other local sessions for each provider.");
        inset().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.strong("One-time scan · Up to 90 days");
            ui.label("Local transcripts can contain prompts and replies. Only usage counters, timestamps, model names and speed are kept in memory.");
            ui.label(label("Each provider scan reads up to 20,000 files, 512 MiB and 250,000 records. Known initd sessions are excluded."));
            ui.label(label("Nothing is uploaded. Quit initd or choose Forget imported counts to clear the data."));
        });
        for p in BOTH {
            ui.add_space(14.);
            let src = &mut self.stats.sources[p as usize];
            let mut clear = false;
            let mut scan = None;
            let root = history::directory(p);
            limit_frame().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    provider_heading(ui, p);
                    if let Some(path) = &root
                        && !src.busy
                    {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui.button(format!("Allow one {} scan", p.name())).clicked() {
                                scan = Some(path.clone());
                            }
                        });
                    }
                });
                let Some(root) = root else {
                    ui.label("Cannot locate the history folder.");
                    return;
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
                    return;
                }
                if src.imported.is_some() {
                    clear = ui.button("Forget imported counts").clicked();
                }
            });
            if clear {
                src.imported = None;
                self.stats.cached = None;
            }
            if let Some(root) = scan {
                src.busy = true;
                src.error.clear();
                let ours = self
                    .desk
                    .sessions
                    .iter()
                    .flat_map(|s| {
                        [s.thread(p, false), s.thread(p, true)]
                            .into_iter()
                            .filter_map(|thread| thread.id.as_ref())
                            .chain(&s.past_threads)
                    })
                    .cloned()
                    .collect::<HashSet<_>>();
                self.background(ctx, move || {
                    Message::Imported(
                        p,
                        history::scan(p, &root, &ours, jiff::Timestamp::now().as_second())
                            .map_err(|e| format!("{e:#}")),
                    )
                });
            }
        }
    }
}

pub(super) fn number(n: u64) -> String {
    summary::grouped(&n.to_string())
}
fn plural(n: usize, one: &str) -> String {
    format!(
        "{} {one}{}",
        number(n as u64),
        if n == 1 { "" } else { "s" }
    )
}
fn time_label(t: i64, format: &str) -> String {
    crate::model::local_time(t)
        .map(|d| d.strftime(format).to_string())
        .unwrap_or_default()
}
fn figure(s: &Sum, metric: Metric) -> String {
    if s.unknown(metric) {
        match metric {
            Metric::Cost => "Unpriced".into(),
            Metric::Tokens => "—".into(),
        }
    } else {
        format(metric, s.amount(metric))
    }
}
fn format(metric: Metric, v: f64) -> String {
    match metric {
        Metric::Cost => usd(v),
        Metric::Tokens => compact(v),
    }
}
fn font(size: f32) -> FontId {
    FontId::proportional(size)
}
fn heading(ui: &mut Ui, text: &str) {
    ui.add(egui::Label::new(RichText::new(text).size(14.).color(colors().fg)).selectable(false));
}
fn provider_heading(ui: &mut Ui, p: Provider) {
    let (icon, tint) = Icon::route(Route::Single(p));
    let (r, _) = ui.allocate_exact_size(vec2(20., 20.), Sense::hover());
    icon.draw(ui.painter(), r.center(), 16., tint);
    let name = RichText::new(p.name()).size(14.).family(bold());
    ui.label(name.color(colors().fg));
}
fn slash(ui: &mut Ui) {
    ui.add_space(4.);
    ui.add(egui::Label::new(RichText::new("/").size(14.).color(colors().faint)).selectable(false));
    ui.add_space(4.);
}

/// A filter button and the menu it opens.
fn menu(
    ui: &mut Ui,
    icon: Option<(Icon, Color32)>,
    text: &str,
    hint: &str,
    width: f32,
    add: impl FnOnce(&mut Ui),
) {
    let button = named(tinted(ui, icon, text, colors().fg, true, font(14.)), hint);
    egui::Popup::menu(&button)
        .frame(chrome::menu_frame(ui.ctx()))
        .show(|ui| {
            ui.spacing_mut().item_spacing.y = 0.;
            ui.set_width(width);
            add(ui);
        });
}
fn choices<T: Copy + PartialEq>(ui: &mut Ui, current: &mut T, options: &[(T, &str)]) {
    for &(value, name) in options {
        if chrome::menu_choice(ui, name, *current == value).clicked() {
            *current = value;
            ui.close();
        }
    }
}

fn provider_menu(ui: &mut Ui, choice: &mut Option<Provider>) {
    let (text, icon) = match *choice {
        None => ("All providers", None),
        Some(p) => (p.name(), Some(Icon::route(Route::Single(p)))),
    };
    menu(ui, icon, text, "Choose providers", 150., |ui| {
        let options = [
            (None, "All providers"),
            (Some(Provider::Claude), "Claude"),
            (Some(Provider::Codex), "Codex"),
        ];
        choices(ui, choice, &options);
    });
}

fn scope_menu(ui: &mut Ui, f: &mut Filter) {
    let scope = if f.current {
        "Current session"
    } else {
        "All sessions"
    };
    let text = match f.fast {
        None => scope.to_owned(),
        Some(true) => format!("{scope} · Fast"),
        Some(false) => format!("{scope} · Standard"),
    };
    menu(ui, None, &text, "Choose sessions and speed", 170., |ui| {
        ui.label(label("Sessions"));
        let sessions = [(false, "All sessions"), (true, "Current session")];
        choices(ui, &mut f.current, &sessions);
        chrome::menu_separator(ui);
        ui.label(label("Speed"));
        let speeds = [
            (None, "Any speed"),
            (Some(false), "Standard"),
            (Some(true), "Fast"),
        ];
        choices(ui, &mut f.fast, &speeds);
    });
}

fn overview(
    ui: &mut Ui,
    r: &Report,
    metric: Metric,
    breakdown: &mut Breakdown,
    desk: &Desk,
) -> Option<(Provider, String)> {
    let width = ui.available_width();
    if width >= 620. {
        let left = (width * 0.34).clamp(220., 288.);
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(left);
                summary_column(ui, r, metric);
            });
            ui.add_space(30.);
            ui.vertical(|ui| chart_block(ui, r, metric));
        });
    } else {
        summary_column(ui, r, metric);
        ui.add_space(18.);
        chart_block(ui, r, metric);
    }
    if r.total.requests == 0 {
        ui.add_space(20.);
        ui.label("No activity in this window.");
        ui.label(label("Run a prompt in initd or choose Local history to include an existing account’s CLI records."));
        return None;
    }
    ui.add_space(26.);
    totals(ui, r, metric);
    let t = &r.total;
    let types = match metric {
        Metric::Tokens => token_segments(t.tokens),
        Metric::Cost => cost_segments(t.cost),
    };
    let speed = if metric == Metric::Cost {
        speed_segments(t.cost)
    } else {
        vec![]
    };
    if !types.is_empty() {
        ui.add_space(26.);
        let title = match metric {
            Metric::Tokens => "Tokens by type",
            Metric::Cost => "Cost by type",
        };
        let premium = format!("Premium {}", usd(t.cost.premium));
        if ui.available_width() >= 560. {
            ui.columns(2, |cols| {
                share_bar(&mut cols[0], title, &types, metric, None);
                if !speed.is_empty() {
                    share_bar(
                        &mut cols[1],
                        "Cost by speed",
                        &speed,
                        metric,
                        Some(&premium),
                    );
                }
            });
        } else {
            share_bar(ui, title, &types, metric, None);
            if !speed.is_empty() {
                ui.add_space(18.);
                share_bar(ui, "Cost by speed", &speed, metric, Some(&premium));
            }
        }
    }
    if metric == Metric::Cost && t.cost.missing > 0 {
        ui.add_space(12.);
        ui.colored_label(
            colors().warn,
            "Partial total · some records have no price. Select a model to set its rate.",
        );
    }
    if metric == Metric::Tokens && t.missing > 0 {
        ui.add_space(12.);
        let note = if t.missing == 1 {
            "1 model record lacks token counters and is excluded from totals.".into()
        } else {
            format!(
                "{} model records lack token counters and are excluded from totals.",
                t.missing
            )
        };
        ui.label(label(note));
    }
    ui.add_space(28.);
    let hourly = r.filter.days == 1;
    let sessions = !r.filter.current && !r.sessions.is_empty();
    if *breakdown == Breakdown::Session && !sessions {
        *breakdown = Breakdown::Model;
    }
    ui.horizontal(|ui| {
        heading(ui, "Breakdown");
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let options = [
                (Breakdown::Model, "Model"),
                (Breakdown::Day, if hourly { "Hour" } else { "Day" }),
                (Breakdown::Session, "Session"),
            ];
            chrome::segments(ui, breakdown, &options[..if sessions { 3 } else { 2 }]);
        });
    });
    ui.add_space(6.);
    match *breakdown {
        Breakdown::Model => model_table(ui, r, metric),
        Breakdown::Day => {
            day_table(ui, r, hourly);
            None
        }
        Breakdown::Session => {
            session_table(ui, r, metric, desk);
            None
        }
    }
}

fn summary_column(ui: &mut Ui, r: &Report, metric: Metric) {
    let t = &r.total;
    ui.add(
        egui::Label::new(
            RichText::new(figure(t, metric))
                .size(36.)
                .family(bold())
                .color(colors().fg),
        )
        .selectable(false),
    );
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.;
        let mut text = plural(r.session_count(), "session");
        if metric == Metric::Cost {
            text.push_str(" · API estimate");
        }
        ui.label(label(text));
        if metric == Metric::Cost && t.cost.missing > 0 {
            Icon::Info.button(
                ui,
                16.,
                false,
                &format!(
                    "The API estimate excludes {} of records, which have no price.",
                    percent(t.cost.unpriced_share())
                ),
            );
        }
    });
    ui.add_space(14.);
    for p in r.ranked_providers(metric) {
        provider_row(ui, r, p, metric);
        ui.add_space(10.);
    }
}

fn provider_row(ui: &mut Ui, r: &Report, p: Provider, metric: Metric) {
    let s = &r.providers[p as usize];
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 40.), Sense::hover());
    let pen = ui.painter();
    let y = rect.top() + 10.;
    pen.circle_filled(pos2(rect.left() + 4., y), 3.5, provider_ink(p));
    let (icon, tint) = Icon::route(Route::Single(p));
    icon.draw(pen, pos2(rect.left() + 19., y), 15., tint);
    let name = pen.text(
        pos2(rect.left() + 32., y),
        Align2::LEFT_CENTER,
        p.name(),
        font(14.),
        colors().fg,
    );
    pen.text(
        pos2(name.right() + 6., y + 1.),
        Align2::LEFT_CENTER,
        plural(r.sessions_for(p), "session"),
        font(11.),
        colors().faint,
    );
    pen.text(
        pos2(rect.right(), y),
        Align2::RIGHT_CENTER,
        figure(s, metric),
        font(14.),
        colors().fg,
    );
    let share = s.share(&r.total, metric).map_or("—".into(), percent);
    let detail = match metric {
        Metric::Cost => format!("{share} of cost · {} tokens", figure(s, Metric::Tokens)),
        Metric::Tokens => format!("{share} of tokens · {}", figure(s, Metric::Cost)),
    };
    pen.text(
        pos2(rect.left(), rect.top() + 30.),
        Align2::LEFT_CENTER,
        &detail,
        font(12.),
        colors().muted,
    );
    resp.widget_info(|| {
        egui::WidgetInfo::labeled(
            egui::WidgetType::Label,
            true,
            format!("{}: {}, {detail}", p.name(), figure(s, metric)),
        )
    });
}

fn chart_block(ui: &mut Ui, r: &Report, metric: Metric) {
    let hourly = r.filter.days == 1;
    heading(
        ui,
        match (hourly, metric) {
            (true, Metric::Tokens) => "Hourly processed tokens",
            (true, Metric::Cost) => "Hourly cost",
            (false, Metric::Tokens) => "Daily processed tokens",
            (false, Metric::Cost) => "Daily cost",
        },
    );
    ui.add_space(8.);
    chart(ui, r, metric);
}

fn period_label(start: i64, hourly: bool) -> String {
    time_label(start, if hourly { "%H:%M" } else { "%-d %b" })
}

/// Samples a monotone cubic through the points, so peaks stay smooth
/// without overshooting into negative values.
fn smooth(points: &[(f32, f32)]) -> Vec<Pos2> {
    let tangents = summary::monotone_tangents(points);
    let mut out = vec![];
    for (i, w) in points.windows(2).enumerate() {
        let ((x0, y0), (x1, y1)) = (w[0], w[1]);
        let dx = x1 - x0;
        let c1 = (x0 + dx / 3., y0 + tangents[i] * dx / 3.);
        let c2 = (x1 - dx / 3., y1 - tangents[i + 1] * dx / 3.);
        for k in 0..8 {
            let t = k as f32 / 8.;
            let u = 1. - t;
            let at = |a: f32, b: f32, c: f32, d: f32| {
                u * u * u * a + 3. * u * u * t * b + 3. * u * t * t * c + t * t * t * d
            };
            out.push(pos2(at(x0, c1.0, c2.0, x1), at(y0, c1.1, c2.1, y1)));
        }
    }
    if let Some(&(x, y)) = points.last() {
        out.push(pos2(x, y));
    }
    out
}

/// Only join adjacent measurements. A single measured point between gaps
/// is still meaningful, including a reported zero.
fn trace(pen: &egui::Painter, points: &[(f32, f32)], bottom: f32, ink: Color32) {
    match points {
        [] => return,
        &[(x, y)] => {
            pen.circle_filled(pos2(x, y), 2.5, ink);
            return;
        }
        _ => {}
    }
    let line = smooth(points);
    let mut mesh = egui::Mesh::default();
    let fill = ink.gamma_multiply(0.16);
    for (i, w) in line.windows(2).enumerate() {
        mesh.colored_vertex(w[0], fill);
        mesh.colored_vertex(w[1], fill);
        mesh.colored_vertex(pos2(w[1].x, bottom), fill);
        mesh.colored_vertex(pos2(w[0].x, bottom), fill);
        let j = (i * 4) as u32;
        mesh.add_triangle(j, j + 1, j + 2);
        mesh.add_triangle(j, j + 2, j + 3);
    }
    pen.add(mesh);
    pen.add(Shape::line(line, Stroke::new(1.6_f32, ink)));
}

fn chart(ui: &mut Ui, r: &Report, metric: Metric) {
    let providers = r.ranked_providers(metric);
    let peak = r
        .buckets
        .iter()
        .flat_map(|b| providers.iter().map(|p| b[*p as usize].amount(metric)))
        .fold(0., f64::max);
    let min_step = if metric == Metric::Cost { 0.01 } else { 1. };
    let (max, ticks) = summary::nice_scale(peak, 4, min_step);
    let (area, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 230.), Sense::hover());
    let pen = ui.painter_at(area);
    let plot = Rect::from_min_max(area.min + vec2(54., 6.), area.max - vec2(2., 22.));
    let y_of = |v: f64| {
        if max > 0. {
            plot.bottom() - (v / max) as f32 * plot.height()
        } else {
            plot.bottom()
        }
    };
    for &tick in &ticks {
        let y = y_of(tick);
        pen.hline(plot.x_range(), y, Stroke::new(1_f32, colors().edge));
        pen.text(
            pos2(plot.left() - 10., y),
            Align2::RIGHT_CENTER,
            if tick == 0. {
                "0".into()
            } else {
                format(metric, tick)
            },
            font(10.),
            colors().faint,
        );
    }
    let n = r.buckets.len();
    let step = plot.width() / (n.max(2) - 1) as f32;
    let x_of = |i: usize| plot.left() + step * i as f32;
    for &p in providers.iter().rev() {
        if r.providers[p as usize].unknown(metric) {
            continue;
        }
        let mut points = Vec::with_capacity(n);
        let ink = provider_ink(p);
        for (i, bucket) in r.buckets.iter().enumerate() {
            let sum = &bucket[p as usize];
            if sum.unknown(metric) {
                trace(&pen, &points, plot.bottom(), ink);
                points.clear();
            } else {
                points.push((x_of(i), y_of(sum.amount(metric))));
            }
        }
        trace(&pen, &points, plot.bottom(), ink);
    }
    let hourly = r.filter.days == 1;
    for (i, align) in [
        (0, Align2::LEFT_BOTTOM),
        (n / 2, Align2::CENTER_BOTTOM),
        (n - 1, Align2::RIGHT_BOTTOM),
    ] {
        let start = r.edges[i];
        pen.text(
            pos2(x_of(i), area.bottom()),
            align,
            period_label(start, hourly).to_uppercase(),
            font(10.),
            colors().faint,
        );
    }
    if let Some(pos) = resp.hover_pos() {
        let i = (((pos.x - plot.left()) / step).round().max(0.) as usize).min(n - 1);
        let x = x_of(i);
        pen.vline(x, plot.y_range(), Stroke::new(1_f32, colors().border));
        let start = r.edges[i];
        resp.on_hover_ui(|ui| {
            ui.label(if hourly {
                format!(
                    "{} {}–{}",
                    period_label(start, false),
                    period_label(start, true),
                    period_label(r.edges[i + 1], true)
                )
            } else {
                period_label(start, false)
            });
            for p in BOTH {
                let s = &r.buckets[i][p as usize];
                ui.horizontal(|ui| {
                    let (dot, _) = ui.allocate_exact_size(vec2(10., 10.), Sense::hover());
                    ui.painter()
                        .circle_filled(dot.center(), 3.5, provider_ink(p));
                    ui.label(format!("{}   {}", p.name(), figure(s, metric)));
                });
            }
        });
    }
}

fn totals(ui: &mut Ui, r: &Report, metric: Metric) {
    let t = &r.total;
    heading(ui, "Totals");
    ui.add_space(8.);
    let tokens = |n: u64| {
        if t.unknown(Metric::Tokens) {
            "—".into()
        } else {
            compact(n as f64)
        }
    };
    let output = if t.unknown(Metric::Tokens) {
        "No output token count reported".into()
    } else {
        format!("Includes {} reasoning tokens", number(t.tokens.reasoning))
    };
    let savings = if t.unknown(Metric::Tokens) || (t.tokens.read > 0 && t.cost.cache_estimates == 0)
    {
        "—".into()
    } else {
        usd(t.cost.cache_savings)
    };
    let figures = [
        ("Processed tokens", figure(t, Metric::Tokens), "Input, cache reads, cache writes and output".to_owned()),
        ("Cached input", tokens(t.tokens.read), "Input read from the cache".into()),
        ("Uncached input", tokens(t.tokens.input), "New input, excluding cache reads and writes".into()),
        ("Output", tokens(t.tokens.output), output),
        ("Cache savings", savings, "Cache reads billed at the input rate minus their cache rate, where a model rate is known".into()),
    ];
    metric_grid(ui, &figures);
    if metric == Metric::Tokens {
        let mean = if r.measured_ms > 0 {
            format!("{:.1}s", r.ms as f64 / 1000. / r.measured_ms as f64)
        } else {
            "—".into()
        };
        let activity = [
            (
                "initd turns",
                number(r.total.requests - r.imported),
                format!(
                    "{} Fast · {} FreeHand · {} failed",
                    number(r.fast),
                    number(r.freehand),
                    number(r.failures)
                ),
            ),
            (
                "Cache hit",
                t.hit_rate()
                    .map_or_else(|| "—".into(), |v| format!("{v:.1}%")),
                "Cache reads as a share of all input".into(),
            ),
            (
                "Mean turn",
                mean,
                "Excludes time spent waiting for an agent".into(),
            ),
            (
                "Background",
                number(r.background),
                "Provider follow-ups from background work, included in initd turns".into(),
            ),
            (
                "Imported",
                number(r.imported),
                "Records from Local history".into(),
            ),
        ];
        ui.add_space(14.);
        metric_grid(ui, &activity);
    }
}

fn metric_grid(ui: &mut Ui, items: &[(&str, String, String)]) {
    let columns = if ui.available_width() >= 560. { 5 } else { 3 };
    for chunk in items.chunks(columns) {
        ui.columns(columns, |cols| {
            for (col, (name, value, hint)) in cols.iter_mut().zip(chunk) {
                let resp = col
                    .vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 2.;
                        ui.label(label(*name));
                        ui.add(
                            egui::Label::new(RichText::new(value).size(16.).color(colors().fg))
                                .truncate(),
                        );
                    })
                    .response;
                resp.on_hover_text(hint);
            }
        });
    }
}

fn segment_ink(s: &Segment) -> Color32 {
    ink(match s.label {
        "Input" => 0.6,
        "Cache read" => 0.3,
        "Cache write" => 0.72,
        "Thinking" | "Other" => 0.44,
        "Standard" => 0.34,
        "Fast" => 0.66,
        _ => 0.92,
    })
}

/// A stacked bar with a legend that carries every figure.
fn share_bar(ui: &mut Ui, title: &str, parts: &[Segment], metric: Metric, aside: Option<&str>) {
    ui.horizontal(|ui| {
        heading(ui, title);
        if let Some(text) = aside {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(label(text));
            });
        }
    });
    ui.add_space(6.);
    let total = parts.iter().map(|s| s.value).sum::<f64>();
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 8.), Sense::hover());
    let gap = 2.;
    let floor = 4.;
    let room = rect.width() - gap * (parts.len().max(1) - 1) as f32 - floor * parts.len() as f32;
    let mut x = rect.left();
    let pen = ui.painter();
    for (i, s) in parts.iter().enumerate() {
        let w = floor + (s.value / total) as f32 * room.max(0.);
        let r = Rect::from_min_size(pos2(x, rect.top()), vec2(w, rect.height()));
        let round = |edge: bool| if edge { 4 } else { 1 };
        let corners = CornerRadius {
            nw: round(i == 0),
            sw: round(i == 0),
            ne: round(i + 1 == parts.len()),
            se: round(i + 1 == parts.len()),
        };
        pen.rect_filled(r, corners, segment_ink(s));
        if resp.hover_pos().is_some_and(|p| r.contains(p)) {
            let text = format!(
                "{} · {} · {}",
                s.label,
                format(metric, s.value),
                percent(s.value / total)
            );
            resp.clone().on_hover_text(text);
        }
        x += w + gap;
    }
    ui.add_space(8.);
    legend(ui, parts, metric);
}

/// Legend items wrap whole, never between a name and its figure.
fn legend(ui: &mut Ui, parts: &[Segment], metric: Metric) {
    let pen = ui.painter().clone();
    let items = parts
        .iter()
        .map(|s| {
            let name = pen.layout_no_wrap(s.label.to_owned(), font(12.), colors().muted);
            let value = pen.layout_no_wrap(format(metric, s.value), font(12.), colors().fg);
            (s, name, value)
        })
        .collect::<Vec<_>>();
    let width = ui.available_width();
    let (line, gap) = (20., 14.);
    let mut places = vec![];
    let (mut x, mut y) = (0., 0.);
    for (_, name, value) in &items {
        let w = 13. + name.size().x + 5. + value.size().x;
        if x > 0. && x + w > width {
            x = 0.;
            y += line;
        }
        places.push(vec2(x, y));
        x += w + gap;
    }
    let (rect, resp) = ui.allocate_exact_size(vec2(width, y + line), Sense::hover());
    for ((s, name, value), at) in items.into_iter().zip(places) {
        let top = rect.min + at;
        let mid = top.y + line / 2.;
        pen.rect_filled(
            Rect::from_center_size(pos2(top.x + 4., mid), vec2(8., 8.)),
            2.,
            segment_ink(s),
        );
        let name_x = top.x + 13.;
        let value_x = name_x + name.size().x + 5.;
        pen.galley(pos2(name_x, mid - name.size().y / 2.), name, colors().muted);
        pen.galley(pos2(value_x, mid - value.size().y / 2.), value, colors().fg);
    }
    resp.widget_info(|| {
        let text = parts
            .iter()
            .map(|s| format!("{} {}", s.label, format(metric, s.value)))
            .collect::<Vec<_>>()
            .join(", ");
        egui::WidgetInfo::labeled(egui::WidgetType::Label, true, text)
    });
}

/// Column headings and widths for a breakdown table, right-aligned figures last.
fn table_head(ui: &mut Ui, first: &str, figures: &[(&str, f32)], ranked: bool) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 28.), Sense::hover());
    let pen = ui.painter();
    let y = rect.center().y;
    if ranked {
        pen.text(
            pos2(rect.left() + 8., y),
            Align2::LEFT_CENTER,
            "#",
            font(12.),
            colors().muted,
        );
    }
    pen.text(
        pos2(rect.left() + if ranked { 30. } else { 8. }, y),
        Align2::LEFT_CENTER,
        first,
        font(12.),
        colors().muted,
    );
    let mut right = rect.right() - 8.;
    for (name, w) in figures.iter().rev() {
        pen.text(
            pos2(right, y),
            Align2::RIGHT_CENTER,
            *name,
            font(12.),
            colors().muted,
        );
        right -= w;
    }
    pen.hline(
        rect.x_range(),
        rect.bottom(),
        Stroke::new(1_f32, colors().border),
    );
}
fn figures_at(pen: &egui::Painter, rect: Rect, y: f32, cells: &[(String, Color32, f32)]) {
    let mut right = rect.right() - 8.;
    for (text, colour, w) in cells.iter().rev() {
        pen.text(
            pos2(right, y),
            Align2::RIGHT_CENTER,
            text,
            font(13.),
            *colour,
        );
        right -= w;
    }
}
fn table_row(ui: &mut Ui, height: f32, sense: Sense) -> (Rect, Response) {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), height), sense);
    if resp.hovered() || resp.has_focus() {
        ui.painter().rect_filled(rect, 4., colors().hover);
    }
    ui.painter().hline(
        rect.x_range(),
        rect.bottom(),
        Stroke::new(1_f32, colors().edge),
    );
    (rect, resp)
}
/// A row with its rank, and its name cut to the room before the figures.
fn ranked_row(
    ui: &mut Ui,
    sense: Sense,
    rank: usize,
    name: &str,
    indent: f32,
    room: f32,
) -> (Rect, Response) {
    let (rect, resp) = table_row(ui, 46., sense);
    let pen = ui.painter();
    let y = rect.top() + 19.;
    pen.text(
        pos2(rect.left() + 8., y),
        Align2::LEFT_CENTER,
        rank.to_string(),
        font(11.),
        colors().muted,
    );
    let galley = pen.layout_no_wrap(name.to_owned(), font(14.), colors().fg);
    let at = pos2(rect.left() + indent, y - galley.size().y / 2.);
    let clip = Rect::from_min_size(pos2(at.x, rect.top()), vec2(room.max(40.), rect.height()));
    pen.with_clip_rect(clip).galley(at, galley, colors().fg);
    (rect, resp)
}
/// A thin bar under a name, proportional to the largest row.
fn proportion(pen: &egui::Painter, at: Pos2, room: f32, value: f64, peak: f64, colour: Color32) {
    if value > 0. && peak > 0. {
        let w = ((value / peak) as f32 * room.min(192.)).max(8.);
        pen.rect_filled(Rect::from_min_size(at, vec2(w, 2.)), 1., colour);
    }
}

fn model_table(ui: &mut Ui, r: &Report, metric: Metric) -> Option<(Provider, String)> {
    let narrow = ui.available_width() < 520.;
    let mut columns = vec![("Cost", 96.), ("Share", 72.), ("Tokens", 80.)];
    if narrow {
        columns.remove(1);
    }
    table_head(ui, "Model", &columns, true);
    let rows = r.ranked_models(metric);
    let peak = rows.first().map_or(0., |(_, s)| s.amount(metric));
    let room = ui.available_width() - 46. - columns.iter().map(|c| c.1).sum::<f32>();
    let mut edit = None;
    for (i, ((p, model), s)) in rows.into_iter().enumerate() {
        let priceable = metric == Metric::Cost && !model.is_empty();
        let sense = if priceable {
            Sense::click()
        } else {
            Sense::hover()
        };
        let name = if model.is_empty() {
            "Unreported"
        } else {
            model.as_str()
        };
        let (rect, resp) = ranked_row(ui, sense, i + 1, name, 48., room);
        let pen = ui.painter();
        let y = rect.top() + 19.;
        let (icon, tint) = Icon::route(Route::Single(*p));
        icon.draw(pen, pos2(rect.left() + 37., y), 13., tint);
        proportion(
            pen,
            pos2(rect.left() + 30., rect.top() + 32.),
            room,
            s.amount(metric),
            peak,
            provider_ink(*p),
        );
        let share = s.share(&r.total, metric).map_or(String::new(), percent);
        let cost = if s.unpriced() {
            ("Unpriced".to_owned(), colors().muted)
        } else {
            (usd(s.cost.total()), colors().fg)
        };
        let mut cells = vec![
            (cost.0, cost.1, 96.),
            (share, colors().muted, 72.),
            (figure(s, Metric::Tokens), colors().muted, 80.),
        ];
        if narrow {
            cells.remove(1);
        }
        figures_at(pen, rect, y + 4., &cells);
        let hint = if priceable {
            format!("{name} · set a custom rate")
        } else if s.unknown(Metric::Tokens) {
            format!(
                "{name} · tokens unreported · {} records",
                number(s.requests)
            )
        } else {
            format!(
                "{name} · {} tokens · {} records",
                number(s.tokens.total()),
                number(s.requests)
            )
        };
        if named(resp, &hint).clicked() {
            edit = Some((*p, model.clone()));
        }
    }
    edit
}

fn day_table(ui: &mut Ui, r: &Report, hourly: bool) {
    let narrow = ui.available_width() < 520.;
    let active = if narrow {
        vec![]
    } else {
        r.ranked_providers(Metric::Tokens)
    };
    let mut columns = active.iter().map(|p| (p.name(), 96.)).collect::<Vec<_>>();
    columns.extend([("Total", 96.), ("Tokens", 80.)]);
    table_head(ui, if hourly { "Hour" } else { "Day" }, &columns, false);
    for period in r.periods() {
        let (rect, resp) = table_row(ui, 34., Sense::hover());
        let pen = ui.painter();
        let y = rect.center().y;
        let when = if hourly {
            format!(
                "{} {}",
                period_label(period.start, false),
                period_label(period.start, true)
            )
        } else {
            period_label(period.start, false)
        };
        pen.text(
            pos2(rect.left() + 8., y),
            Align2::LEFT_CENTER,
            &when,
            font(13.),
            colors().fg,
        );
        let mut cells = active
            .iter()
            .map(|p| {
                (
                    figure(&period.providers[*p as usize], Metric::Cost),
                    colors().muted,
                    96.,
                )
            })
            .collect::<Vec<_>>();
        cells.push((figure(&period.total, Metric::Cost), colors().fg, 96.));
        cells.push((figure(&period.total, Metric::Tokens), colors().muted, 80.));
        figures_at(pen, rect, y, &cells);
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, &when));
    }
}

fn session_table(ui: &mut Ui, r: &Report, metric: Metric, desk: &Desk) {
    let columns = [("Cost", 96.), ("Share", 72.), ("Tokens", 80.)];
    table_head(ui, "Session", &columns, true);
    let rows = r.ranked_sessions(metric);
    let peak = rows.first().map_or(0., |(_, s)| s.amount(metric));
    let room = ui.available_width() - 30. - columns.iter().map(|c| c.1).sum::<f32>();
    for (i, (index, s)) in rows.into_iter().enumerate() {
        let Some(session) = desk.sessions.get(index) else {
            continue;
        };
        let name = session.name();
        let (rect, resp) = ranked_row(ui, Sense::hover(), i + 1, name, 30., room);
        let pen = ui.painter();
        let y = rect.top() + 19.;
        proportion(
            pen,
            pos2(rect.left() + 30., rect.top() + 32.),
            room,
            s.amount(metric),
            peak,
            ink(0.55),
        );
        figures_at(
            pen,
            rect,
            y + 4.,
            &[
                (figure(s, Metric::Cost), colors().fg, 96.),
                (
                    s.share(&r.total, metric).map_or(String::new(), percent),
                    colors().muted,
                    72.,
                ),
                (figure(s, Metric::Tokens), colors().muted, 80.),
            ],
        );
        let folders = session
            .folders
            .iter()
            .map(|d| d.display().to_string())
            .collect::<Vec<_>>()
            .join("\n");
        named(
            resp,
            &format!("{name} · {} turns\n{folders}", number(s.requests)),
        );
    }
}

fn limit_frame() -> Frame {
    Frame::new()
        .inner_margin(16)
        .corner_radius(6)
        .stroke(Stroke::new(1_f32, colors().edge))
}

fn limit_card(ui: &mut Ui, p: Provider, w: &Window, now: i64) {
    let countdown = w.countdown(now);
    let expired = countdown == Some(Countdown::Passed);
    let remaining = w.remaining().filter(|_| !expired);
    let resp = limit_frame()
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let wide = ui.available_width() >= 460.;
            let summary = |ui: &mut Ui| {
                ui.spacing_mut().item_spacing.y = 2.;
                ui.label(RichText::new(w.title(p)).size(13.).color(colors().fg));
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.;
                    ui.label(
                        RichText::new(remaining.map_or("—".into(), |v| format!("{v:.0}%")))
                            .size(30.)
                            .family(bold())
                            .color(colors().fg),
                    );
                    if remaining.is_some() {
                        ui.label(RichText::new("left").size(13.).color(colors().muted));
                    }
                    if let Some(pace) = w.pace(now).filter(|_| !expired) {
                        let (icon, hint) = match pace {
                            Pace::Ahead => (
                                Icon::TrendUp,
                                "Ahead of pace: spending faster than the window elapses",
                            ),
                            Pace::On => (Icon::Gauge, "On pace with the window"),
                            Pace::Under => (
                                Icon::TrendDown,
                                "Under pace: headroom left for the rest of the window",
                            ),
                        };
                        let (r, resp) = ui.allocate_exact_size(vec2(16., 16.), Sense::hover());
                        icon.draw(ui.painter(), r.center(), 13., colors().muted);
                        named(resp, hint);
                    }
                });
                if expired {
                    ui.label(label("Reset time passed · waiting for a fresh reading"));
                } else if !w.state.is_empty() {
                    ui.label(label(&w.state));
                }
            };
            if wide {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width(176.);
                        summary(ui);
                    });
                    ui.add_space(20.);
                    limit_bar(ui, p, w, remaining, now);
                });
            } else {
                summary(ui);
                ui.add_space(8.);
                limit_bar(ui, p, w, remaining, now);
            }
        })
        .response;
    resp.on_hover_text(format!("Recorded {}", time_label(w.seen, "%-d %b %H:%M")));
}

/// Remaining share as a filled bar, the part that will refill hatched, a
/// tick where even spending would be and the reset countdown.
fn limit_bar(ui: &mut Ui, p: Provider, w: &Window, remaining: Option<f64>, now: i64) {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 32.), Sense::hover());
    let pen = ui.painter_at(rect);
    let colour = provider_ink(p);
    pen.rect_filled(rect, 6., colors().surface);
    let countdown = w.countdown(now);
    let mut spoken = vec![format!("{}:", w.title(p))];
    if let Some(left) = remaining {
        spoken.push(format!("{left:.0}% left"));
        let fill = Rect::from_min_size(
            rect.min,
            vec2(rect.width() * (left / 100.) as f32, rect.height()),
        );
        pen.rect_filled(fill, 6., colour.gamma_multiply(0.42));
        if left < 100. && matches!(countdown, Some(Countdown::In(_) | Countdown::Soon)) {
            let hatch =
                pen.with_clip_rect(Rect::from_min_max(pos2(fill.right(), rect.top()), rect.max));
            let stripe = Stroke::new(1_f32, colour.gamma_multiply(0.3));
            let mut x = fill.right() - rect.height();
            while x < rect.right() {
                hatch.line_segment(
                    [pos2(x, rect.bottom()), pos2(x + rect.height(), rect.top())],
                    stripe,
                );
                x += 6.;
            }
        }
        if let Some(mark) = w.pace_mark(now) {
            spoken.push(format!("{mark:.0}% of the window left"));
            let x = (rect.left() + rect.width() * (mark / 100.) as f32)
                .clamp(rect.left() + 3., rect.right() - 3.);
            pen.rect_filled(
                Rect::from_center_size(pos2(x, rect.center().y), vec2(6., rect.height())),
                0.,
                colors().bar,
            );
            pen.rect_filled(
                Rect::from_center_size(pos2(x, rect.center().y), vec2(2., rect.height() - 4.)),
                1.,
                colors().fg,
            );
        }
    }
    let chip = match countdown {
        Some(Countdown::In(s)) => Some(usage::duration(s)),
        Some(Countdown::Soon) => Some("<1m".into()),
        Some(Countdown::Passed) => Some("Reset due".into()),
        None => None,
    };
    if let Some(text) = chip {
        spoken.push(if countdown == Some(Countdown::Passed) {
            text.clone()
        } else {
            format!("resets in {text}")
        });
        let galley = pen.layout_no_wrap(text, font(11.), colors().fg);
        let size = vec2(galley.size().x + 26., 20.);
        let at = Rect::from_min_size(
            pos2(rect.right() - 6. - size.x, rect.center().y - size.y / 2.),
            size,
        );
        pen.rect_filled(at, 4., colors().bar.gamma_multiply(0.88));
        Icon::Refresh.draw(&pen, pos2(at.left() + 10., at.center().y), 10., colors().fg);
        pen.galley(
            pos2(at.left() + 18., at.center().y - galley.size().y / 2.),
            galley,
            colors().fg,
        );
    }
    resp.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::ProgressIndicator, true, spoken.join(" "))
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use anyhow::Result;
    use jiff::ToSpan;

    // The Usage dialog on its own, read back as the text it draws.
    struct Screen {
        app: App,
        ctx: Context,
        _dir: tempfile::TempDir,
    }
    impl Screen {
        fn open(section: Section, records: Vec<usage::Record>) -> Result<Self> {
            let dir = tempfile::tempdir()?;
            let (store, desk) = Store::open(dir.path().into())?;
            let mut app = App::new(store, desk);
            app.stats.section = section;
            app.desk.session_mut().ledger.records = records;
            let ctx = Context::default();
            configure(&ctx);
            Ok(Self {
                app,
                ctx,
                _dir: dir,
            })
        }
        fn frame(&mut self, events: Vec<egui::Event>) -> Vec<(String, Pos2)> {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1100., 1400.))),
                time: Some(self.ctx.input(|i| i.time) + 0.3),
                events,
                ..Default::default()
            };
            let out = self.ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| self.app.usage(ui, ctx));
            });
            out.shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    Shape::Text(t) => {
                        let at = t.galley.rect.translate(t.pos.to_vec2()).center();
                        Some((t.galley.text().to_owned(), at))
                    }
                    _ => None,
                })
                .collect()
        }
        // The second frame has the sizes measured in the first.
        fn texts(&mut self) -> Vec<String> {
            self.frame(vec![]);
            self.frame(vec![]).into_iter().map(|t| t.0).collect()
        }
        fn shows(&mut self, text: &str) -> bool {
            self.texts().iter().any(|t| t == text)
        }
        // The figure drawn under or beside a caption.
        fn figure(&mut self, caption: &str) -> String {
            let texts = self.texts();
            let i = texts.iter().rposition(|t| t == caption).expect(caption);
            texts[i + 1].clone()
        }
        fn press(&mut self, caption: &str) {
            self.frame(vec![]);
            let texts = self.frame(vec![]);
            let at = texts.iter().rfind(|t| t.0 == caption).expect(caption).1;
            for pressed in [true, false] {
                self.frame(vec![
                    egui::Event::PointerMoved(at),
                    egui::Event::PointerButton {
                        pos: at,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ]);
            }
        }
    }

    fn record(p: Provider, model: &str, input: Option<u64>) -> usage::Record {
        usage::Record {
            at: jiff::Timestamp::now().as_second() - 60,
            provider: p,
            fast: false,
            freehand: false,
            background: false,
            ms: 0,
            failed: false,
            charges: vec![usage::Charge {
                model: model.into(),
                tokens: input.map(|input| usage::Tokens {
                    input,
                    ..Default::default()
                }),
                usd: None,
            }],
        }
    }

    #[test]
    fn a_custom_rate_applies_once_saved_and_until_the_default_is_restored() -> Result<()> {
        const MODEL: &str = "gpt-6.3-astra";
        let row = record(Provider::Codex, MODEL, Some(1_100_000));
        let mut screen = Screen::open(Section::Cost, vec![row])?;
        assert!(screen.shows("$8.80"));
        let edit = |screen: &mut Screen, input, fast| {
            screen.press(MODEL);
            let rate = &mut screen.app.stats.editing.as_mut().unwrap().2;
            assert_eq!((rate.input, rate.fast), (8., 2.));
            (rate.input, rate.output, rate.fast) = (input, 0., fast);
        };
        // No price at all, or Fast below the standard price, is a slip.
        for (input, fast) in [(0., 2.), (3., 0.5)] {
            edit(&mut screen, input, fast);
            screen.press("Save rate");
            screen.press("Cancel");
        }
        edit(&mut screen, 3., 2.);
        screen.press("Cancel");
        assert!(screen.app.desk.prices[1].is_empty() && screen.app.save_at.is_none());
        edit(&mut screen, 3., 0.);
        screen.press("Save rate");
        assert!(screen.shows("$3.30") && !screen.shows("$8.80"));
        assert!(!screen.shows("Save rate"));
        assert!(screen.app.save_at.take().is_some());
        assert_eq!(screen.app.desk.prices[1][MODEL].input, 3.);
        screen.press(MODEL);
        assert_eq!(screen.app.stats.editing.as_ref().unwrap().2.input, 3.);
        screen.press("Use default");
        assert!(screen.shows("$8.80") && !screen.shows("$3.30"));
        assert!(screen.app.save_at.is_some() && screen.app.desk.prices[1].is_empty());
        Ok(())
    }

    #[test]
    fn usage_follows_the_session_filter_and_the_latest_scan() -> Result<()> {
        let row = |n| record(Provider::Claude, "sample", Some(n));
        let mut screen = Screen::open(Section::Tokens, vec![row(10)])?;
        screen.app.desk.new_session(false);
        screen.app.desk.session_mut().ledger.records = vec![row(20), row(20)];
        assert_eq!(screen.figure("Processed tokens"), "50");
        screen.app.stats.sources[0].busy = true;
        let mut found = history::Imported::default();
        found.rows = vec![row(100); 3];
        found.sessions = vec![0, 0, 1];
        screen.app.stats.finish_import(Provider::Claude, Ok(found));
        assert!(!screen.app.stats.sources[0].busy);
        assert_eq!(screen.figure("Processed tokens"), "350");
        assert_eq!(screen.figure("initd turns"), "3");
        assert_eq!(screen.figure("Imported"), "3");
        // Neither session includes the scan, nor the other's turns.
        screen.app.stats.filter.current = true;
        assert_eq!(screen.figure("Processed tokens"), "40");
        screen.app.desk.active = 0;
        assert_eq!(screen.figure("Processed tokens"), "10");
        screen.app.stats.filter.current = false;
        // A failed scan says so and leaves the last good one in place.
        let failed = Err("No local transcript directory".into());
        screen.app.stats.finish_import(Provider::Claude, failed);
        assert_eq!(screen.figure("Processed tokens"), "350");
        screen.app.stats.section = Section::History;
        assert!(screen.shows("No local transcript directory"));
        screen.press("Forget imported counts");
        screen.app.stats.section = Section::Tokens;
        assert_eq!(screen.figure("Processed tokens"), "50");
        Ok(())
    }

    #[test]
    fn a_missing_period_breaks_the_usage_line_but_a_measured_zero_still_draws() {
        let ctx = Context::default();
        configure(&ctx);
        for metric in [Metric::Tokens, Metric::Cost] {
            let end = summary::period_end(&Local::now(), 7);
            let mut r = Report::new(Filter::default(), &end);
            // Two pairs of points and an isolated zero. The other metric
            // has a value every day, including the two gaps in this one.
            let counts = [Some(1), Some(2), None, Some(0), None, Some(3), Some(4)];
            for (day, count) in counts.into_iter().enumerate() {
                let mut row = record(Provider::Codex, "sample", Some(1));
                row.at = r.edges[day] + 1;
                let charge = &mut row.charges[0];
                if metric == Metric::Cost {
                    charge.usd = count.map(f64::from);
                } else {
                    charge.usd = Some(1.);
                    charge.tokens = count.map(|n| usage::Tokens {
                        input: n as u64,
                        ..Default::default()
                    });
                }
                r.add(&Default::default(), &row, Origin::Session(0));
            }
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(900., 400.))),
                ..Default::default()
            };
            let out = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| chart(ui, &r, metric));
            });
            let mut lines = vec![];
            let mut dots = vec![];
            for shape in &out.shapes {
                match &shape.shape {
                    Shape::Path(p) => lines.push(p.points.as_slice()),
                    Shape::Circle(c) if c.fill == provider_ink(Provider::Codex) => {
                        dots.push(c.center)
                    }
                    _ => {}
                }
            }
            assert_eq!(lines.len(), 2);
            assert_eq!(dots.len(), 1);
            assert!(lines[0].last().unwrap().x < dots[0].x && dots[0].x < lines[1][0].x);
            assert!(lines.into_iter().flatten().all(|p| p.y < dots[0].y));
        }
    }

    #[test]
    fn missing_counters_are_distinct_from_zero_in_every_usage_view() -> Result<()> {
        for (count, tokens, cost, share) in [
            (None, "—", "Unpriced", "—"),
            (Some(0), "0", "$0.00", "0%"),
            (Some(42), "42", "$0.00", "100%"),
        ] {
            let mut row = record(Provider::Claude, "test-model", count);
            row.at = Local::now().start_of_day()?.timestamp().as_second() - 1;
            row.charges[0].usd = count.map(|_| 0.);
            let day = period_label(row.at, false);
            let mut screen = Screen::open(Section::Tokens, vec![row])?;
            screen.app.desk.session_mut().title = "Check measurements".into();
            for (section, headline, caption) in [
                (Section::Tokens, tokens, "1 session"),
                (Section::Cost, cost, "1 session · API estimate"),
            ] {
                screen.app.stats.section = section;
                let words = screen.texts();
                let at = words.iter().position(|w| w == caption).unwrap();
                assert_eq!(words[at - 1], headline);
                if section == Section::Tokens && count.is_none() {
                    assert!(words.iter().any(|w| w.starts_with("1 model record lacks ")));
                }
                let detail = if section == Section::Tokens {
                    format!("{share} of tokens · {cost}")
                } else {
                    let share = if count.is_some() { "0%" } else { "—" };
                    format!("{share} of cost · {tokens} tokens")
                };
                assert!(words.contains(&detail), "{detail}");
                assert_eq!(screen.figure("Processed tokens"), tokens);
                assert_eq!(screen.figure("Uncached input"), tokens);
                for caption in ["Cached input", "Output"] {
                    assert_eq!(
                        screen.figure(caption),
                        if count.is_some() { "0" } else { "—" }
                    );
                }
                assert_eq!(
                    screen.figure("Cache savings"),
                    if count.is_some() { "$0.00" } else { "—" }
                );
                for (breakdown, row) in [
                    (Breakdown::Model, "test-model"),
                    (Breakdown::Day, day.as_str()),
                    (Breakdown::Session, "Check measurements"),
                ] {
                    screen.app.stats.breakdown = breakdown;
                    let words = screen.texts();
                    let at = words.iter().rposition(|w| w == row).expect(row);
                    // The cells are painted from right to left, starting with tokens.
                    assert_eq!(words[at + 1], tokens, "{row}");
                    if section == Section::Tokens && breakdown != Breakdown::Day {
                        assert_eq!(words[at + 2], if count.is_none() { "" } else { share });
                    }
                }
            }
        }
        Ok(())
    }

    #[test]
    fn a_reported_price_does_not_imply_a_known_cache_rate() -> Result<()> {
        let mut row = record(Provider::Codex, "unlisted", Some(0));
        row.charges[0].tokens.as_mut().unwrap().read = 70;
        row.charges[0].usd = Some(0.25);
        let mut screen = Screen::open(Section::Cost, vec![row])?;
        assert!(screen.shows("$0.25"));
        assert_eq!(screen.figure("Cached input"), "70");
        assert_eq!(screen.figure("Cache savings"), "—");
        Ok(())
    }

    #[test]
    fn missing_prices_and_counters_are_not_shown_as_zero() -> Result<()> {
        let rows = vec![
            record(Provider::Claude, "", None),
            record(Provider::Codex, "gpt-next", Some(700)),
            record(Provider::Codex, "gpt-next", None),
        ];
        let mut screen = Screen::open(Section::Cost, rows)?;
        for (section, claude, codex, note) in [
            (Section::Cost, "Unpriced", "Unpriced", "Partial total"),
            (Section::Tokens, "—", "700", "2 model records lack"),
        ] {
            screen.app.stats.section = section;
            let texts = screen.texts();
            // The session count comes between a provider and its figure.
            let figure =
                |p: Provider| &texts[texts.iter().position(|t| t == p.name()).unwrap() + 2];
            assert_eq!(
                [Provider::Claude, Provider::Codex].map(figure),
                [claude, codex]
            );
            assert!(texts.iter().any(|t| t.starts_with(note)), "{note}");
        }
        // Only a named model can have a rate.
        screen.app.stats.section = Section::Cost;
        screen.press("Unreported");
        assert!(screen.app.stats.editing.is_none());
        Ok(())
    }

    #[test]
    fn limits_show_the_newest_reading_and_nothing_past_its_reset() -> Result<()> {
        let now = jiff::Timestamp::now().as_second();
        let window = |label: &str, used, seen, reset| Window {
            label: label.into(),
            used: Some(used),
            reset: Some(now + reset),
            seen: now + seen,
            ..Default::default()
        };
        let mut screen = Screen::open(Section::Limits, vec![])?;
        let desk = &mut screen.app.desk;
        desk.session_mut().ledger.limits[1] = vec![window("5 h", 20., -90, 3600)];
        desk.new_session(false);
        desk.session_mut().ledger.limits[1] = vec![window("5 h", 35., -30, 3600)];
        let weekly = window("Weekly", 90., -60, -10);
        screen.app.stats.quota_busy = true;
        assert!(screen.shows("Checking…"));
        screen.app.stats.finish_quota(Ok(vec![weekly]));
        for offline in [false, true] {
            assert!(!screen.shows("Checking…"));
            assert_eq!(screen.figure("5 h"), "65%");
            assert_eq!(screen.figure("Weekly"), "—");
            assert!(screen.shows("Reset time passed · waiting for a fresh reading"));
            assert_eq!(screen.shows("The CLI is offline"), offline);
            screen.app.stats.quota_busy = true;
            let failed = Err("The CLI is offline".into());
            screen.app.stats.finish_quota(failed);
        }
        // Signed out, there is no CLI to ask.
        let ctx = screen.ctx.clone();
        screen.app.usage_refresh(&ctx);
        assert!(!screen.app.stats.quota_busy);
        Ok(())
    }

    #[test]
    fn a_limit_past_its_reset_is_read_out_like_its_chip() {
        let ctx = Context::default();
        configure(&ctx);
        ctx.enable_accesskit();
        let w = Window {
            used: Some(40.),
            reset: Some(1000),
            ..Default::default()
        };
        let read_at = |now| {
            let out = ctx.run(Default::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    limit_bar(ui, Provider::Codex, &w, w.remaining(), now);
                });
            });
            let nodes = out.platform_output.accesskit_update.unwrap().nodes;
            let bar = nodes
                .iter()
                .find(|(_, n)| n.role() == egui::accesskit::Role::ProgressIndicator);
            bar.unwrap().1.label().unwrap().to_owned()
        };
        assert!(read_at(970).ends_with("60% left resets in <1m"));
        let passed = read_at(1060);
        assert!(passed.ends_with("60% left Reset due"), "{passed}");
    }

    #[test]
    fn a_clock_change_keeps_every_turn_on_its_own_day() -> anyhow::Result<()> {
        const CHILD: &str = "INITD_TEST_CLOCK_CHANGE";
        if std::env::var_os(CHILD).is_none() {
            // The clocks went forward, or back, ten days ago.
            let day = (Local::now() - 10.days()).day_of_year().min(365);
            let other = (day + 180) % 365 + 1;
            for (start, end) in [(day, other), (other, day)] {
                crate::test_support::check(
                    crate::test_support::this_test()?
                        .env(CHILD, "1")
                        .env("TZ", format!("EET-2EEST,J{start},J{end}")),
                )?;
            }
            return Ok(());
        }
        let mut desk = Desk::default();
        let mut expected = vec![];
        let mut offsets = std::collections::BTreeSet::new();
        for ago in 0..20 {
            let at = (Local::now().date() - ago.days())
                .at(0, 30, 0, 0)
                .to_zoned_datetime(jiff::tz::TimeZone::system())?;
            offsets.insert(at.offset().seconds());
            desk.session_mut().ledger.records.push(usage::Record {
                at: at.timestamp().as_second(),
                provider: Provider::Claude,
                fast: false,
                freehand: false,
                background: false,
                ms: 1,
                failed: false,
                charges: vec![],
            });
            expected.push((at.strftime("%-d %b").to_string(), 1));
        }
        assert_eq!(
            offsets,
            [2 * 3600, 3 * 3600].into(),
            "fixture must cross a clock change"
        );
        let mut view = View::default();
        view.filter.days = 30;
        let listed = view
            .report(&desk)
            .periods()
            .iter()
            .map(|p| (period_label(p.start, false), p.total.requests))
            .collect::<Vec<_>>();
        assert_eq!(listed, expected);
        Ok(())
    }
}
