//! Totals, provider shares and the breakdown selector for tokens and cost.
use super::*;

pub(super) fn show(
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
            ui.vertical(|ui| trend::show(ui, r, metric));
        });
    } else {
        summary_column(ui, r, metric);
        ui.add_space(18.);
        trend::show(ui, r, metric);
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
        Breakdown::Model => breakdown::by_model(ui, r, metric),
        Breakdown::Day => {
            breakdown::by_day(ui, r, hourly);
            None
        }
        Breakdown::Session => {
            breakdown::by_session(ui, r, metric, desk);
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

pub(super) fn metric_grid(ui: &mut Ui, items: &[(&str, String, String)]) {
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
