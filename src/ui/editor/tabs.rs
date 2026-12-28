//! Open files, their overflow menu and actions for the active document.
use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Action {
    Close,
    Ask,
    Explore,
    #[cfg(any(windows, target_os = "macos"))]
    Preview,
}

struct Layout {
    first: usize,
    count: usize,
    overflow: bool,
    selected_width: f32,
    other_width: f32,
}

impl Layout {
    fn fit(active: usize, total: usize, available: f32, preferred: f32) -> Self {
        let overflow = preferred + 106. * total.saturating_sub(1) as f32 > available && total > 1;
        let budget = available - if overflow { 30. } else { 0. };
        let count = total.min(1 + ((budget - preferred) / 106.).max(0.) as usize);
        let first = active.saturating_sub(count / 2).min(total - count);
        let selected_width = preferred.min(budget);
        let other_width = (budget - selected_width) / count.saturating_sub(1).max(1) as f32;
        Self {
            first,
            count,
            overflow,
            selected_width,
            other_width,
        }
    }
}

fn file_action(ui: &mut Ui, icon: Icon, name: &str, hint: &str, compact: bool, width: f32) -> bool {
    let (r, resp) = ui.allocate_exact_size(
        vec2(if compact { 28. } else { width }, 26.),
        egui::Sense::click(),
    );
    let c = colors();
    let hot = resp.hovered() || resp.has_focus();
    choice_background(ui, r, &resp, false, c.bubble);
    icon.draw(
        ui.painter(),
        r.left_center() + vec2(14., 0.),
        16.,
        if hot { c.fg } else { c.muted },
    );
    if !compact {
        chrome::line(
            ui.painter(),
            r.with_min_x(r.left() + 27.).with_max_x(r.right() - 5.),
            name,
            FontId::proportional(12.5),
            c.fg,
        );
    }
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, resp.enabled(), name));
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(format!("{name} · {hint}"))
        .clicked()
}

pub(super) fn show(ui: &mut Ui, ex: &mut Explorer, session: usize, side: bool) -> Option<Action> {
    let mut action = None;
    let html = cfg!(any(windows, target_os = "macos"))
        && ex
            .active
            .and_then(|i| ex.docs.get(i))
            .is_some_and(|doc| kind(&doc.path) == "HTML");
    let supported = ex
        .active
        .and_then(|i| ex.docs.get(i))
        .is_some_and(|doc| crate::intelligence::supported(&doc.path));
    ui.spacing_mut().item_spacing.y = 0.;
    chrome::strip(ui, |ui| {
        let room = ui.available_width();
        let compact = room
            < if html {
                600.
            } else if supported {
                570.
            } else {
                420.
            };
        let actions = if compact { 28. } else { 106. }
            + if html {
                if compact { 32. } else { 162. }
            } else if !supported {
                0.
            } else if compact {
                32.
            } else {
                88.
            };
        let available = (room - actions - 16.).max(60.);
        let active = ex.active.unwrap_or_default();
        let total = ex.docs.len();
        // Always fit the selected tab, including its close target. Keep a
        // contiguous range of neighbours and offer every file in the menu.
        let caption = |d: &Document| {
            let name = file_name(&d.path);
            if d.dirty() {
                format!("• {name}")
            } else {
                name
            }
        };
        let preferred = ex.docs.get(active).map_or(0., |doc| {
            let text =
                ui.painter()
                    .layout_no_wrap(caption(doc), FontId::proportional(13.), colors().fg);
            (text.size().x + 61.).min(250.)
        });
        let layout = Layout::fit(active, total, available, preferred);
        let mut select = None;
        ui.add_space(4.);
        for (n, d) in ex
            .docs
            .iter()
            .enumerate()
            .skip(layout.first)
            .take(layout.count)
        {
            let name = caption(d);
            let selected = active == n;
            let id = ui.id().with(("doc tab", &d.path));
            let (tab, x) = chrome::tab(
                ui,
                id,
                Some(Icon::File),
                &name,
                selected,
                if selected {
                    layout.selected_width
                } else {
                    layout.other_width
                },
                selected.then_some("Close file"),
            );
            if tab.on_hover_text(d.path.display().to_string()).clicked() {
                select = Some(n);
            }
            // An open side panel keeps the key for its own tab.
            if x.is_some_and(|x| if side { x } else { x.hint("W") }.clicked()) {
                action = Some(Action::Close);
            }
        }
        if layout.overflow {
            let more = Icon::Down.button(ui, 28., false, "All open files");
            egui::Popup::menu(&more)
                .frame(chrome::menu_frame(ui.ctx()))
                .show(|ui| {
                    ui.set_width(280.);
                    ui.spacing_mut().item_spacing.y = 0.;
                    ScrollArea::vertical().max_height(340.).show(ui, |ui| {
                        for (n, d) in ex.docs.iter().enumerate() {
                            let name = caption(d);
                            if chrome::menu_row(ui, Icon::File, &name, None, n == active)
                                .on_hover_text(d.path.display().to_string())
                                .clicked()
                            {
                                select = Some(n);
                                ui.close();
                            }
                        }
                    });
                });
        }
        if let Some(n) = select {
            ex.leave(ui.ctx(), session, n, None);
            ex.active = Some(n);
            remember_file(&mut ex.recent_files, &ex.docs[n].path);
            ex.close_dirty = None;
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.add_space(6.);
            if file_action(
                ui,
                Icon::Chat,
                "Ask in Chat",
                "Insert the selected lines or this file in the draft",
                compact,
                106.,
            ) {
                action = Some(Action::Ask);
            }
            #[cfg(any(windows, target_os = "macos"))]
            if html {
                ui.add_space(4.);
                if file_action(
                    ui,
                    Icon::Globe,
                    "Show as web page",
                    "Preview current text in Browser with scripts and external resources disabled",
                    compact,
                    158.,
                ) {
                    action = Some(Action::Preview);
                }
            }
            if supported {
                ui.add_space(4.);
                if file_action(
                    ui,
                    Icon::CodeIndex,
                    "Explore",
                    "Explore the symbol at the cursor",
                    compact,
                    84.,
                ) {
                    action = Some(Action::Explore);
                }
            }
        });
    });
    action
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_active_file_fits_and_the_menu_covers_hidden_tabs() {
        for total in [1, 2, 4, 17] {
            for active in 0..total {
                for available in [60., 250., 356., 450., 800., 2000.] {
                    let layout = Layout::fit(active, total, available, 250.);
                    let end = layout.first + layout.count;
                    assert!((layout.first..end).contains(&active) && end <= total);
                    assert_eq!(layout.overflow, layout.count < total);
                    assert!(layout.selected_width > 0.);
                    if layout.count > 1 {
                        assert!(layout.other_width >= 106.);
                    }
                    let others = (layout.count - 1) as f32 * layout.other_width;
                    let menu = if layout.overflow { 30. } else { 0. };
                    assert!(layout.selected_width + others + menu <= available + 0.01);
                }
            }
        }
    }
}
