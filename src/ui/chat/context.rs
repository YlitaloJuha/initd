//! How full the conversation is and what to do about it. The ring in the message box opens it.
use super::*;
use egui::{Align2, Popup, Rect, Sense};

const WIDTH: f32 = 268.;

pub(in crate::ui) fn id() -> egui::Id {
    egui::Id::new("context use")
}

fn remaining(u: &model::Usage) -> Option<f32> {
    let used = u.used?;
    let limit = u.limit?;
    (limit > 0).then(|| limit.saturating_sub(used) as f32 / limit as f32)
}

/// Where the keyboard goes when this closes: the ring, if that is where it was. Asked once.
pub(in crate::ui) fn back(ctx: &Context) -> Option<egui::Id> {
    ctx.data_mut(|d| d.remove_temp::<Option<egui::Id>>(id()))
        .flatten()
}

/// The ring that fills with what is left. As large as the buttons beside it.
pub(super) fn button(ui: &mut Ui, u: &model::Usage) -> Rect {
    let expanded = Popup::is_id_open(ui.ctx(), id());
    let fraction = remaining(u);
    let show_label = fraction.is_some();
    let (r, resp) = ui.allocate_exact_size(
        vec2(if show_label { 88. } else { 30. }, 30.),
        Sense::click(),
    );
    choice_background(ui, r, &resp, expanded, Color32::TRANSPARENT);
    let center = r.left_center() + vec2(15., 0.);
    ui.painter().circle_stroke(
        center,
        6.5,
        Stroke::new(
            2_f32,
            if fraction.is_some() {
                colors().border
            } else {
                colors().faint
            },
        ),
    );
    if let Some(left) = fraction {
        let color = if left < 0.1 {
            colors().warn
        } else {
            colors().muted
        };
        if left > 0. {
            let arc = (0..=30)
                .map(|i| {
                    let a = std::f32::consts::TAU * (left * i as f32 / 30. - 0.25);
                    center + vec2(a.cos(), a.sin()) * 6.5
                })
                .collect();
            ui.painter()
                .add(egui::Shape::line(arc, Stroke::new(2_f32, color)));
        }
        if show_label {
            ui.painter().text(
                center + vec2(13., 0.),
                egui::Align2::LEFT_CENTER,
                format!("{:.0}% left", left * 100.),
                FontId::proportional(11.5),
                color,
            );
        }
    }
    let resp = art::named(resp, "Context use and compaction");
    if resp.clicked() {
        Popup::toggle_id(ui.ctx(), id());
        back(ui.ctx());
        if !expanded && resp.has_focus() {
            ui.data_mut(|d| d.insert_temp(id(), Some(resp.id)));
        }
    }
    r
}
fn counts(u: &model::Usage, display: fn(u64) -> String) -> String {
    format!(
        "{} / {} tokens",
        u.used.map_or_else(|| "—".into(), display),
        u.limit.map_or_else(|| "—".into(), display)
    )
}

fn parse_token_limit(text: &str) -> Option<f64> {
    let text = text.trim();
    let (value, scale) = if let Some(m) = text.strip_suffix(['M', 'm']) {
        (m, 1_000_000.)
    } else if let Some(k) = text.strip_suffix(['K', 'k']) {
        (k, 1_000.)
    } else {
        (text, 1.)
    };
    let n = value.trim().parse::<f64>().ok()? * scale;
    n.is_finite().then_some(n.round())
}

/// One line with a name at the left and something at the right.
fn row(ui: &mut Ui, right: impl FnOnce(&mut Ui)) -> Rect {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 26.), Sense::hover());
    let r = r.shrink2(vec2(8., 0.));
    let layout = egui::Layout::right_to_left(egui::Align::Center);
    right(&mut ui.new_child(egui::UiBuilder::new().max_rect(r).layout(layout)));
    r
}

/// Returns whether to compact the conversation now.
pub(super) fn panel(
    ui: &mut Ui,
    anchor: Rect,
    u: &model::Usage,
    has_thread: bool,
    profile: &mut model::Profile,
) -> bool {
    let ctx = ui.ctx().clone();
    let room = (ctx.content_rect().right() - anchor.left() - 20.).max(200.);
    let shown = Popup::new(id(), ctx.clone(), anchor, ui.layer_id())
        .open_memory(None)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .align(egui::emath::RectAlign::TOP_START)
        .align_alternatives(&[])
        .gap(6.)
        .frame(chrome::compact_frame(&ctx).inner_margin(egui::Margin::symmetric(4, 6)))
        .show(|ui| {
            ui.set_width(WIDTH.min(room));
            ui.spacing_mut().item_spacing = vec2(6., 0.);
            contents(ui, u, has_thread, profile)
        });
    let compact = shown.is_some_and(|shown| shown.inner);
    if compact {
        Popup::close_id(&ctx, id());
    }
    compact
}

fn contents(ui: &mut Ui, u: &model::Usage, has_thread: bool, profile: &mut model::Profile) -> bool {
    let c = colors();
    let left = remaining(u);
    let low = left.is_some_and(|left| left < 0.1);
    let title = row(ui, |ui| {
        if let Some(left) = left {
            let ink = if low { c.warn } else { c.fg };
            ui.label(label(format!("{:.0}% left", left * 100.)).color(ink));
        }
    });
    let small = FontId::proportional(12.);
    let center = Align2::LEFT_CENTER;
    let name = "Context";
    ui.painter()
        .text(title.left_center(), center, name, small.clone(), c.muted);
    if let Some(left) = left {
        let (_, bar) = ui.allocate_space(vec2(ui.available_width(), 10.));
        let bar = Rect::from_x_y_ranges(
            bar.x_range().shrink(8.),
            bar.center().y - 2.5..=bar.center().y + 2.5,
        );
        ui.painter()
            .rect_filled(bar, 2.5, motion::slider::empty(&c));
        let used = bar.with_max_x(bar.left() + (bar.width() * (1. - left)).max(5.));
        let ink = if low { c.warn } else { c.control };
        ui.painter().rect_filled(used, 2.5, ink);
    }
    let known = u.used.is_some() || u.limit.is_some();
    let text = if known {
        counts(u, token_count)
    } else {
        "Shown after the first message".into()
    };
    ui.horizontal(|ui| {
        ui.set_height(22.);
        ui.add_space(8.);
        let said = ui.label(label(text).size(12.));
        if known {
            said.tip(counts(u, stats::number));
        }
    });

    chrome::menu_separator(ui);
    let mut custom = profile.compact.is_some();
    ui.horizontal(|ui| {
        ui.add_space(8.);
        let width = ui.available_width() - 8.;
        ui.allocate_ui(vec2(width, 26.), |ui| {
            if preferences::setting_switch(ui, &mut custom, "Auto-compact limit").changed() {
                profile.compact = custom.then_some(100_000);
            }
        });
    });
    // The line stays without a limit too, so that nothing moves when it is set.
    let line = row(ui, |ui| match &mut profile.compact {
        Some(limit) => {
            let field = ui.add(
                egui::DragValue::new(limit)
                    .range(100_000..=10_000_000)
                    .speed(1000)
                    .custom_formatter(|n, _| format_token_limit(n))
                    .custom_parser(parse_token_limit),
            );
            art::field_name(&field, "Compact at");
            field.tip(format!("{} tokens", stats::number(*limit)));
        }
        None => drop(ui.label(label("Set by the provider").size(12.))),
    });
    let text = "Compact at";
    ui.painter()
        .text(line.left_center(), center, text, small, c.muted);

    chrome::menu_separator(ui);
    let hint = if has_thread {
        "Summarizes earlier messages to make room. Details can be lost."
    } else {
        "There is no conversation to compact yet."
    };
    ui.add_enabled_ui(has_thread, |ui| {
        chrome::menu_row(ui, Icon::TextQuote, "Compact now", None, false)
            .tip(hint)
            .on_disabled_hover_text(hint)
            .clicked()
    })
    .inner
}

#[test]
fn context_counts_use_k_and_m_and_keep_exact_values() {
    let usage = model::Usage {
        used: Some(29_070),
        limit: Some(1_000_000),
    };
    assert_eq!(counts(&usage, token_count), "29.1K / 1M tokens");
    assert_eq!(counts(&usage, stats::number), "29,070 / 1,000,000 tokens");
    assert_eq!(
        counts(&model::Usage::default(), token_count),
        "— / — tokens"
    );
    assert_eq!(token_count(999), "999");
    assert_eq!(token_count(1_000), "1K");
    assert_eq!(token_count(999_949), "999.9K");
    assert_eq!(token_count(999_950), "1M");
    assert_eq!(token_count(1_250_000), "1.25M");
    assert_eq!(format_token_limit(1_000_000.), "1M");
    assert_eq!(parse_token_limit("1.5m"), Some(1_500_000.));
    for n in [100_001., 999_999., 1_000_001., 10_000_000.] {
        assert_eq!(parse_token_limit(&format_token_limit(n)), Some(n));
    }
    assert_eq!(parse_token_limit("125.125K"), Some(125_125.));
    assert_eq!(parse_token_limit("200k"), Some(200_000.));
    assert_eq!(parse_token_limit("200000"), Some(200_000.));
    assert_eq!(parse_token_limit("K"), None);
}
