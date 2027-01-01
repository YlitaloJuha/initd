mod breakdown;
mod code;
mod limits;
mod overview;
mod trend;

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
                                        .tip(keys)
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
        let item = overview::show(ui, report, metric, &mut breakdown, &self.desk);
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
            provider_frame().show(ui, |ui| {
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
                    dots::named(ui, Sign::Load, "Reading the usage");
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

fn period_label(start: i64, hourly: bool) -> String {
    time_label(start, if hourly { "%H:%M" } else { "%-d %b" })
}

fn provider_frame() -> Frame {
    Frame::new()
        .inner_margin(16)
        .corner_radius(6)
        .stroke(Stroke::new(1_f32, colors().edge))
}

#[cfg(test)]
mod tests;
