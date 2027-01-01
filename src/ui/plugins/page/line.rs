//! Draw plugin rows with menus and server rows without them.
use super::*;

type Menu<'a> = dyn FnMut(&mut Ui, &Response) + 'a;

/// One of the few lines that open or show more.
pub(super) fn fold(ui: &mut Ui, text: &str, open: Option<bool>) -> bool {
    let c = colors();
    let first = first(ui);
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::click());
    if ui.is_rect_visible(r) {
        choice_background(ui, r, &resp, false, Color32::TRANSPARENT);
        if !first {
            ui.painter()
                .hline(r.x_range(), r.top(), Stroke::new(1_f32, c.edge));
        }
        let icon = if open == Some(true) || open.is_none() {
            Icon::Down
        } else {
            Icon::Right
        };
        icon.draw(ui.painter(), r.left_center() + vec2(15., 0.), 12., c.muted);
        let font = FontId::proportional(13.);
        chrome::line(
            ui.painter(),
            r.with_min_x(r.left() + 28.),
            text,
            font,
            c.muted,
        );
    }
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, resp.enabled(), text));
    if resp.gained_focus() {
        resp.scroll_to_me(None);
    }
    if let Some(open) = open {
        ui.ctx()
            .accesskit_node_builder(resp.id, |node| node.set_expanded(open));
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
}

/// One line of about 32 points: a dot, the name and the description, and on the right what the
/// plugin needs and a menu.
pub(super) fn draw(
    ui: &mut Ui,
    line: &Line,
    right: &Right,
    ready: bool,
    menu: Option<&mut Menu<'_>>,
) -> Option<(Hit, Response)> {
    let c = colors();
    let server = menu.is_none();
    let (sense, kind) = if server {
        (Sense::hover(), egui::WidgetType::Label)
    } else {
        (Sense::click(), egui::WidgetType::Button)
    };
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), sense);
    resp.widget_info(|| egui::WidgetInfo::labeled(kind, resp.enabled(), &line.said));
    // The keyboard also reaches rows beyond the edge.
    if resp.gained_focus() {
        resp.scroll_to_me(None);
    }
    if !ui.is_rect_visible(r) {
        return None;
    }
    if !server {
        choice_background(ui, r, &resp, false, Color32::TRANSPARENT);
    }
    let p = ui.painter().clone();
    if !line.first {
        p.hline(r.x_range(), r.top(), Stroke::new(1_f32, c.edge));
    }
    let mut area = r.with_max_x(r.right() - 8.);
    let slot = area.with_min_x(area.right() - 24.);
    if !server {
        area.max.x = slot.left() - 8.;
    }
    let (edge, mut hit) = controls(ui, area, line.name, line.place, right, ready);
    if let Some(menu) = menu {
        let hint = format!("More · {} · {}", line.name, line.place.name());
        let button = Icon::More.button(&mut within(ui, slot), 24., false, &hint);
        egui::Popup::menu(&button)
            .frame(chrome::menu_frame(ui.ctx()))
            .show(|ui| menu(ui, &button));
    }
    if let Some(dot) = line.dot {
        p.circle_filled(r.left_center() + vec2(14., 0.), 3.5, dot);
    }
    let left = r.left() + if line.dot.is_some() { 27. } else { 12. };
    let mut text = Rect::from_min_max(egui::pos2(left, r.top()), egui::pos2(edge, r.bottom()));
    let font = FontId::new(13., bold());
    let name = p.layout_no_wrap(line.name.to_owned(), font.clone(), c.fg);
    // A long name leaves some room for what the plugin is about.
    let width = name
        .size()
        .x
        .min((text.width() * 0.6).max(120.))
        .min(text.width());
    chrome::line(&p, text.with_max_x(left + width), line.name, font, c.fg);
    text.min.x += width + 10.;
    if text.width() > 40. {
        chrome::line(&p, text, line.about, FontId::proportional(13.), c.muted);
    }
    if !server && hit.is_none() && resp.clicked() {
        hit = Some((Hit::Row, resp.clone()));
    }
    if !server {
        resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    }
    hit
}

/// The status, the button and the switch at the right end of a line. Returns where they start.
pub(super) fn controls(
    ui: &mut Ui,
    r: Rect,
    name: &str,
    place: Provider,
    right: &Right,
    ready: bool,
) -> (f32, Option<(Hit, Response)>) {
    let c = colors();
    let p = ui.painter().clone();
    let small = FontId::proportional(12.);
    let word = |text: &str, ink| p.layout_no_wrap(text.to_owned(), small.clone(), ink);
    let mut edge = r.right();
    // From the right to know their places, and then from the left for the keyboard.
    let mut slot = |width: f32| {
        let slot = r.with_max_x(edge).with_min_x(edge - width);
        edge -= width + 8.;
        slot
    };
    if let Some(change) = right.change {
        let text = match change {
            Change::Install => "Installing…",
            Change::Remove => "Removing…",
            Change::TurnOn => "Turning on…",
            Change::TurnOff => "Turning off…",
            Change::Update => "Updating…",
        };
        let text = word(text, c.muted);
        let at = slot(text.size().x);
        p.galley(
            at.left_center() - vec2(0., text.size().y / 2.),
            text,
            c.muted,
        );
        let at = slot(dots::SIZE);
        dots::show(&mut within(ui, at), Sign::Work);
        return (edge, None);
    }
    let mut hit = None;
    let switch = right.switch.map(|on| (slot(30.), on));
    let button = right.button.as_ref().map(|(text, main)| {
        let mut font = egui::TextStyle::Button.resolve(ui.style());
        if *main {
            font.family = bold();
        }
        let width = p.layout_no_wrap(text.clone(), font, c.fg).size().x + 18.;
        (slot(width), text, *main)
    });
    if !right.status.is_empty() {
        let ink = if right.warn { c.warn } else { c.muted };
        let text = word(right.status, ink);
        let at = slot(text.size().x);
        p.galley(at.left_center() - vec2(0., text.size().y / 2.), text, ink);
    }
    if let Some((at, text, main)) = button {
        let mut child = within(ui, at);
        let button = if main {
            child.add_enabled(ready, primary(text))
        } else {
            child.add_enabled(ready, Button::new(text.as_str()))
        };
        let what = text.trim_end_matches('…');
        art::field_name(&button, &format!("{what} · {name} · {}", place.name()));
        if button.clicked() {
            hit = Some((Hit::Button, button));
        }
    }
    if let Some((at, (on, free))) = switch {
        let name = format!("{name} in {}", place.name());
        let switch = preferences::switch(&mut within(ui, at), on, free && ready, &name);
        if switch.clicked() {
            hit = Some((Hit::Switch, switch));
        }
    }
    (edge, hit)
}
