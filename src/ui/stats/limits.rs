//! Account limits, reset times and current pace.
use super::*;

impl App {
    pub(super) fn limits(&mut self, ui: &mut Ui, ctx: &Context) {
        let now = jiff::Timestamp::now().as_second();
        let provider = |ui: &mut Ui, p: Provider| {
            ui.horizontal(|ui| {
                provider_heading(ui, p);
                if p == Provider::Codex && self.stats.quota_busy {
                    dots::line(ui, Sign::Load, label("Checking…"));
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
                provider_frame().show(ui, |ui| {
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
}

fn limit_card(ui: &mut Ui, p: Provider, w: &Window, now: i64) {
    let countdown = w.countdown(now);
    let expired = countdown == Some(Countdown::Passed);
    let remaining = w.remaining().filter(|_| !expired);
    let resp = provider_frame()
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
    resp.tip(format!("Recorded {}", time_label(w.seen, "%-d %b %H:%M")));
}

/// Remaining share as a filled bar, the part that will refill hatched, a
/// tick where even spending would be and the reset countdown.
pub(super) fn limit_bar(ui: &mut Ui, p: Provider, w: &Window, remaining: Option<f64>, now: i64) {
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
