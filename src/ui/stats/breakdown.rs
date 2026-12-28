//! Usage tables and the row layout shared with code index statistics.
use super::*;

/// Column headings and widths for a breakdown table, right-aligned figures last.
pub(super) fn table_head(ui: &mut Ui, first: &str, figures: &[(&str, f32)], ranked: bool) {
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
pub(super) fn figures_at(
    pen: &egui::Painter,
    rect: Rect,
    y: f32,
    cells: &[(String, Color32, f32)],
) {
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
pub(super) fn table_row(ui: &mut Ui, height: f32, sense: Sense) -> (Rect, Response) {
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
pub(super) fn proportion(
    pen: &egui::Painter,
    at: Pos2,
    room: f32,
    value: f64,
    peak: f64,
    colour: Color32,
) {
    if value > 0. && peak > 0. {
        let w = ((value / peak) as f32 * room.min(192.)).max(8.);
        pen.rect_filled(Rect::from_min_size(at, vec2(w, 2.)), 1., colour);
    }
}

pub(super) fn by_model(ui: &mut Ui, r: &Report, metric: Metric) -> Option<(Provider, String)> {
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

pub(super) fn by_day(ui: &mut Ui, r: &Report, hourly: bool) {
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

pub(super) fn by_session(ui: &mut Ui, r: &Report, metric: Metric, desk: &Desk) {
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
