//! Saved, local daily counts. No prompt or symbol text is read by this report.
use super::*;
use crate::intelligence::lifetime::{Counts, History, MODES, SOURCES};

#[derive(Default, Copy, Clone, PartialEq, Eq)]
enum Source {
    #[default]
    All,
    Agents,
    One(Option<Provider>),
}

fn name(p: Option<Provider>) -> &'static str {
    p.map_or("You", Provider::name)
}

fn color(p: Option<Provider>) -> Color32 {
    p.map_or(colors().accent, provider_ink)
}

impl Source {
    fn label(self) -> &'static str {
        match self {
            Self::All => "All activity",
            Self::Agents => "Agents only",
            Self::One(p) => name(p),
        }
    }

    fn includes(self, p: Option<Provider>) -> bool {
        match self {
            Self::All => true,
            Self::Agents => p.is_some(),
            Self::One(who) => p == who,
        }
    }
}

#[derive(Default)]
pub(super) struct View {
    pub days: i32,
    source: Source,
    by_day: bool,
}

struct Report {
    start: i32,
    end: i32,
    step: i32,
    buckets: Vec<[u64; 3]>,
    sources: [Counts; 3],
    total: Counts,
    daily: Vec<(i32, [u64; 3])>,
    builds: u64,
    updated: Option<i64>,
}

fn sum(values: [u64; 3]) -> u64 {
    values.into_iter().fold(0, u64::saturating_add)
}

impl Report {
    fn new(history: &History, today: i32, days: i32, source: Source) -> Self {
        let start = if days == 0 {
            history
                .days
                .keys()
                .next()
                .copied()
                .unwrap_or(today)
                .min(today)
        } else {
            today - days + 1
        };
        let end = if days == 0 {
            // Keep the all-time report complete when the local time zone changes.
            today.max(history.days.keys().next_back().copied().unwrap_or(today))
        } else {
            today
        };
        let span = i64::from(end) - i64::from(start) + 1;
        let step = (span + 59) / 60;
        let mut r = Self {
            start,
            end,
            step: step as i32,
            buckets: vec![[0; 3]; ((span + step - 1) / step) as usize],
            sources: Default::default(),
            total: Counts::default(),
            daily: Vec::new(),
            builds: 0,
            updated: None,
        };
        for (&date, day) in history.days.range(start..=end) {
            let i = ((i64::from(date) - i64::from(start)) / step) as usize;
            r.updated = r.updated.max(day.updated);
            r.builds = r.builds.saturating_add(day.builds);
            let mut values = [0; 3];
            for (j, p) in SOURCES.into_iter().enumerate() {
                if source.includes(p) {
                    let c = &day.sources[j];
                    r.sources[j].merge(c);
                    r.total.merge(c);
                    values[j] = c.total();
                    r.buckets[i][j] = r.buckets[i][j].saturating_add(values[j]);
                }
            }
            if sum(values) != 0 {
                r.daily.push((date, values));
            }
        }
        r
    }
}

// Keys are local civil day numbers, not elapsed 24-hour windows.
fn date(day: i32, format: &str) -> String {
    let epoch = model::schedule_day(jiff::civil::date(1970, 1, 1));
    jiff::Timestamp::from_second((i64::from(day) - i64::from(epoch)) * 86400)
        .map(|t| {
            jiff::tz::TimeZone::UTC
                .to_datetime(t)
                .strftime(format)
                .to_string()
        })
        .unwrap_or_default()
}

impl View {
    pub fn source_menu(&mut self, ui: &mut Ui) {
        let button = named(
            tinted(ui, None, self.source.label(), colors().fg, true, font(14.)),
            "Filter code usage",
        );
        egui::Popup::menu(&button)
            .frame(chrome::menu_frame(ui.ctx()))
            .show(|ui| {
                ui.spacing_mut().item_spacing.y = 0.;
                ui.set_width(142.);
                for s in [
                    Source::All,
                    Source::Agents,
                    Source::One(None),
                    Source::One(Some(Provider::Claude)),
                    Source::One(Some(Provider::Codex)),
                ] {
                    if chrome::menu_choice(ui, s.label(), self.source == s).clicked() {
                        self.source = s;
                        ui.close();
                    }
                }
            });
    }

    pub fn show(&mut self, ui: &mut Ui, data: &History, error: Option<&str>) {
        if let Some(message) = error {
            ui.colored_label(colors().warn, message);
        }
        ui.horizontal_wrapped(|ui| {
            ui.label(title("Code index usage"));
            ui.label(label("All sessions"));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                chrome::segments_with_hints(
                    ui,
                    &mut self.days,
                    &[
                        (1, "Today", shortcut("Shift+1")),
                        (7, "7 days", shortcut("Shift+2")),
                        (30, "30 days", shortcut("Shift+3")),
                        (90, "90 days", shortcut("Shift+4")),
                        (0, "All time", "Since tracking began on this device".into()),
                    ],
                );
            });
        });
        ui.add_space(16.);
        let today = model::schedule_day(Local::now().date());
        let r = Report::new(data, today, self.days, self.source);
        if ui.available_width() >= 615. {
            let left = (ui.available_width() * 0.30).clamp(210., 272.);
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(left);
                    overview(ui, &r, self.source);
                });
                ui.add_space(24.);
                ui.vertical(|ui| chart(ui, &r, self.source));
            });
        } else {
            overview(ui, &r, self.source);
            ui.add_space(12.);
            chart(ui, &r, self.source);
        }
        ui.add_space(14.);
        let t = &r.total;
        if t.total() == 0 {
            if data.days.is_empty() {
                ui.label("No lookups yet. Open Code index to index a session.");
            } else {
                ui.label("No lookups for this filter and period.");
            }
        } else {
            let agents = r.sources[1].total().saturating_add(r.sources[2].total());
            let mean = t.micros as f64 / t.total() as f64 / 1000.;
            metric_grid(
                ui,
                &[
                    (
                        "Agent calls",
                        number(agents),
                        "Valid explore_code requests, including unavailable responses".into(),
                    ),
                    (
                        "Matches",
                        number(t.matches),
                        "Matches found before shortening tool replies. Capped at 160 per lookup."
                            .into(),
                    ),
                    (
                        "No matches",
                        number(t.empty),
                        "Lookups that completed with no matching locations".into(),
                    ),
                    (
                        "Unavailable",
                        number(t.unavailable),
                        "Valid agent calls during indexing or refresh".into(),
                    ),
                    (
                        "Avg. lookup",
                        if mean < 0.01 {
                            "<0.01 ms".into()
                        } else {
                            format!("{mean:.2} ms")
                        },
                        "Local processing time per lookup, excluding the surrounding model turn"
                            .into(),
                    ),
                ],
            );
            ui.add_space(20.);
            ui.horizontal(|ui| {
                heading(ui, "Breakdown");
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    chrome::segments(
                        ui,
                        &mut self.by_day,
                        &[(false, "By operation"), (true, "By day")],
                    );
                });
            });
            breakdown(ui, &r, self.by_day, self.source);
        }
        ui.add_space(14.);
        let latest =
            |at: Option<i64>| at.map_or_else(|| "—".into(), |t| time_label(t, "%-d %b %Y, %H:%M"));
        ui.horizontal_wrapped(|ui| {
            ui.label(label(format!("Last used   {}", latest(r.total.last))));
            ui.label(label(format!(
                "  ·   Last index update   {}",
                latest(r.updated)
            )));
        });
        ui.label(label("Daily totals stay on this device. Tracking starts with this version. No symbol names or paths are saved here."));
    }
}

fn overview(ui: &mut Ui, r: &Report, source: Source) {
    let n = r.total.total();
    // Build events belong to the index itself, not to an individual caller.
    ui.columns(2, |cols| {
        let metrics = [
            ("Lookups", n, plural(r.daily.len(), "active day"), "Searches and agent calls matching the current filter."),
            ("Index updates", r.builds, "All callers".to_owned(), "New indexes and changed scans in this period, across all sessions. Routine checks are excluded."),
        ];
        for (col, (title, count, detail, hint)) in cols.iter_mut().zip(metrics) {
            col.spacing_mut().item_spacing.y = 2.;
            col.label(label(title)).on_hover_text(hint);
            let value = if count >= 100_000 {
                compact(count as f64)
            } else {
                number(count)
            };
            col.add(egui::Label::new(RichText::new(value).family(bold()).size(28.)).truncate())
                .on_hover_text(format!("{title} · {}", number(count)));
            col.label(label(detail));
        }
    });
    ui.add_space(10.);
    for (i, p) in SOURCES.into_iter().enumerate() {
        if !source.includes(p) {
            continue;
        }
        let count = r.sources[i].total();
        let pct = if n > 0 {
            format!("{:.1}%", count as f64 * 100. / n as f64)
        } else {
            "—".into()
        };
        let (icon, ink) = p.map_or((Icon::Search, colors().accent), |p| {
            Icon::route(Route::Single(p))
        });
        ui.horizontal(|ui| {
            let (_, rect) = ui.allocate_space(vec2(16., 16.));
            icon.draw(ui.painter(), rect.center(), 15., ink);
            ui.label(name(p));
            ui.label(label(pct));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(number(count));
            });
        });
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 4.), Sense::hover());
        ui.painter().rect_filled(r, 2., colors().edge);
        if count > 0 {
            let len = r.width() * (count as f64 / n as f64) as f32;
            ui.painter()
                .rect_filled(Rect::from_min_size(r.min, vec2(len, 4.)), 2., color(p));
        }
        ui.add_space(8.);
    }
}

fn chart(ui: &mut Ui, r: &Report, source: Source) {
    let caption = if r.step == 1 {
        "Daily lookups".into()
    } else {
        format!("Lookups per {} days", r.step)
    };
    ui.horizontal_wrapped(|ui| {
        heading(ui, &caption);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let last = date(r.end, "%-d %b %Y");
            ui.label(label(if r.start == r.end {
                last
            } else {
                format!("{} – {last}", date(r.start, "%-d %b %Y"))
            }));
        });
    });
    let peak = r.buckets.iter().copied().map(sum).max().unwrap_or_default();
    let (max, ticks) = summary::nice_scale(peak.max(1) as f64, 4, 1.);
    let (area, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 203.), Sense::hover());
    let plot = Rect::from_min_max(area.min + vec2(36., 10.), area.max - vec2(4., 23.));
    let pen = ui.painter_at(area);
    let y = |v: u64| plot.bottom() - plot.height() * (v as f64 / max) as f32;
    for tick in ticks {
        let at = y(tick as u64);
        pen.hline(plot.x_range(), at, Stroke::new(1_f32, colors().edge));
        pen.text(
            pos2(plot.left() - 7., at),
            Align2::RIGHT_CENTER,
            compact(tick),
            font(11.),
            colors().muted,
        );
    }
    let count = r.buckets.len();
    let step = plot.width() / count as f32;
    let width = (step * 0.72).clamp(2., 40.);
    let hovered = resp
        .hover_pos()
        .map(|pos| (((pos.x - plot.left()) / step) as usize).min(count - 1));
    for (i, values) in r.buckets.iter().enumerate() {
        let x = plot.left() + step * (i as f32 + 0.5);
        let mut total = 0_u64;
        for (n, p) in values.iter().zip(SOURCES) {
            if *n == 0 {
                continue;
            }
            let end = total.saturating_add(*n);
            let rect =
                Rect::from_min_max(pos2(x - width / 2., y(end)), pos2(x + width / 2., y(total)));
            let ink = if hovered.is_some_and(|j| i != j) {
                mix(color(p), colors().bar, 0.42)
            } else {
                color(p)
            };
            pen.rect_filled(rect, 1., ink);
            total = end;
        }
    }
    let fmt = if r.step >= 8 { "%b %Y" } else { "%-d %b" };
    if count == 1 {
        pen.text(
            pos2(plot.center().x, area.bottom()),
            Align2::CENTER_BOTTOM,
            date(r.end, fmt),
            font(11.),
            colors().muted,
        );
    } else {
        for (x, at, align) in [
            (plot.left(), r.start, Align2::LEFT_BOTTOM),
            (plot.right(), r.end, Align2::RIGHT_BOTTOM),
        ] {
            pen.text(
                pos2(x, area.bottom()),
                align,
                date(at, fmt),
                font(11.),
                colors().muted,
            );
        }
        if count > 4 {
            let mid = (i64::from(r.start) + (count / 2) as i64 * i64::from(r.step)) as i32;
            pen.text(
                pos2(plot.center().x, area.bottom()),
                Align2::CENTER_BOTTOM,
                date(mid, fmt),
                font(11.),
                colors().muted,
            );
        }
    }
    if let Some(i) = hovered {
        let start = (i64::from(r.start) + i as i64 * i64::from(r.step)) as i32;
        let end = start.saturating_add(r.step - 1).min(r.end);
        resp.on_hover_ui(|ui| {
            let mut period = date(start, "%-d %b %Y");
            if end != start {
                period += &format!(" – {}", date(end, "%-d %b %Y"));
            }
            ui.label(period);
            for (p, n) in SOURCES.into_iter().zip(r.buckets[i]) {
                if source.includes(p) {
                    ui.horizontal(|ui| {
                        let (_, dot) = ui.allocate_space(vec2(9., 9.));
                        ui.painter().circle_filled(dot.center(), 3.5, color(p));
                        ui.label(format!("{}   {}", name(p), number(n)));
                    });
                }
            }
        });
    }
}

fn breakdown(ui: &mut Ui, r: &Report, by_day: bool, source: Source) {
    let w = (ui.available_width() * 0.135).clamp(65., 120.);
    let columns = [("You", w), ("Claude", w), ("Codex", w), ("Total", w)];
    table_head(
        ui,
        if by_day { "Day" } else { "Operation" },
        &columns,
        false,
    );
    let row = |ui: &mut Ui, caption: &str, values: [u64; 3]| {
        let (rect, response) = table_row(ui, 34., Sense::hover());
        let p = ui.painter();
        let total = sum(values);
        p.text(
            rect.left_center() + vec2(8., -2.),
            Align2::LEFT_CENTER,
            caption,
            font(13.),
            colors().fg,
        );
        proportion(
            p,
            rect.left_bottom() + vec2(8., -6.),
            rect.width() - 4. * w - 20.,
            total as f64,
            r.total.total() as f64,
            colors().accent,
        );
        let mut cells = values
            .into_iter()
            .zip(SOURCES)
            .map(|(v, p)| {
                (
                    if source.includes(p) {
                        number(v)
                    } else {
                        "—".into()
                    },
                    colors().muted,
                    w,
                )
            })
            .collect::<Vec<_>>();
        cells.push((number(total), colors().fg, w));
        figures_at(p, rect, rect.center().y, &cells);
        response.on_hover_text(format!("{caption} · {} lookups", number(total)));
    };
    if by_day {
        ScrollArea::vertical()
            .id_salt("code usage days")
            .max_height(240.)
            .show_rows(ui, 34., r.daily.len(), |ui, range| {
                for n in range {
                    let (d, values) = r.daily[r.daily.len() - 1 - n];
                    row(ui, &date(d, "%-d %b %Y"), values);
                }
            });
    } else {
        for (i, mode) in MODES.into_iter().enumerate() {
            row(ui, mode.label(), r.sources.map(|c| c.modes[i]));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lifetime_date_labels_match_the_local_civil_day() {
        for (y, m, d) in [(1970, 1, 1), (2024, 2, 29), (2026, 12, 22), (2031, 3, 31)] {
            let civil = jiff::civil::date(y, m, d);
            assert_eq!(
                date(model::schedule_day(civil), "%Y-%m-%d"),
                civil.to_string()
            );
        }
    }

    #[test]
    fn lifetime_breakdowns_match_across_filters_and_bounded_chart_buckets() {
        let mut h = History::default();
        for day in [0, 100, 363, 399, 400] {
            let row = h.days.entry(day).or_default();
            row.sources[0].modes = [2, 0, 1, 0];
            row.sources[1].modes = [0, 3, 0, 1];
            row.sources[2].modes = [6, 0, 0, 2];
            row.sources[2].unavailable = 1;
            row.builds = 2;
        }
        let all = Report::new(&h, 400, 0, Source::All);
        assert_eq!(all.total.total(), 75);
        assert_eq!(all.daily.len(), 5);
        assert!(all.buckets.len() <= 60);
        assert_eq!(all.buckets.into_iter().map(sum).sum::<u64>(), 75);
        assert_eq!(all.builds, 10);
        let agents = Report::new(&h, 400, 7, Source::Agents);
        assert_eq!(agents.total.modes, [12, 6, 0, 6]);
        assert_eq!(agents.total.unavailable, 2);
        assert_eq!(agents.daily.len(), 2);
        assert_eq!(agents.builds, 4);
        assert_eq!(
            agents.builds,
            Report::new(&h, 400, 7, Source::One(None)).builds
        );
        assert_eq!(agents.buckets.len(), 7);
        assert_eq!(Report::new(&h, 400, 1, Source::One(None)).total.total(), 3);
        assert_eq!(
            Report::new(&h, 400, 90, Source::One(Some(Provider::Codex)))
                .total
                .total(),
            24
        );
        assert_eq!(
            Report::new(&History::default(), 400, 0, Source::All)
                .buckets
                .len(),
            1
        );
    }
}
