//! Hourly and daily usage by provider.
use super::*;

pub(super) fn show(ui: &mut Ui, r: &Report, metric: Metric) {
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

pub(super) fn chart(ui: &mut Ui, r: &Report, metric: Metric) {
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
