//! The boxes and lines of the settings and of the pages over them. A line is 32 points high, with a
//! name, a few words in grey and at most a control or two on the right.
use super::*;
use egui::{Align, FontId, Layout, Rect, Response, Sense, UiBuilder, WidgetInfo, WidgetType, vec2};

pub(super) const ROW: f32 = 32.;
/// Between the edge of a box and what is in it.
pub(super) const PAD: f32 = 12.;

pub(super) fn boxed<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    let c = colors();
    let width = ui.available_width();
    Frame::new()
        .corner_radius(8)
        .fill(c.bar)
        .stroke(Stroke::new(1_f32, c.edge))
        .show(ui, |ui| {
            ui.set_width(width - 2.);
            ui.spacing_mut().item_spacing.y = 0.;
            add(ui)
        })
        .inner
}

/// Whether nothing stands above in the box, which has an edge of its own.
pub(super) fn first(ui: &Ui) -> bool {
    ui.min_rect().height() < 1.
}

pub(super) fn divide(ui: &Ui, r: Rect, first: bool) {
    if !first {
        ui.painter()
            .hline(r.x_range(), r.top(), Stroke::new(1_f32, colors().edge));
    }
}

/// What belongs to one of many, with the line above it.
pub(super) fn part<R>(ui: &mut Ui, id: impl std::hash::Hash, add: impl FnOnce(&mut Ui) -> R) -> R {
    let first = first(ui);
    let part = ui.push_id(id, add);
    divide(ui, part.response.rect, first);
    part.inner
}

/// The name of a line, for controls that bring a label of their own.
pub(super) fn name(text: &str) -> RichText {
    RichText::new(text).size(13.).family(bold())
}

/// A line for a control that has its name with it.
pub(super) fn plain<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    let first = first(ui);
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::hover());
    divide(ui, r, first);
    add(&mut within(ui, r.shrink2(vec2(PAD, 0.))))
}

pub(super) fn within(ui: &mut Ui, slot: Rect) -> Ui {
    ui.new_child(
        UiBuilder::new()
            .max_rect(slot)
            .layout(Layout::left_to_right(Align::Center)),
    )
}

/// What the user gets by selecting a line.
#[derive(Clone, Copy)]
pub(super) enum End<'a> {
    Page,
    /// Whether its list is open.
    List(bool),
    Web(&'a str),
    Again,
}

#[derive(Default)]
pub(super) struct Line<'a> {
    name: &'a str,
    about: &'a str,
    warn: bool,
    icon: Option<(Icon, Color32)>,
    dot: Option<Color32>,
    busy: Option<Sign>,
}

pub(super) fn line(name: &str) -> Line<'_> {
    Line {
        name,
        ..Default::default()
    }
}

impl<'a> Line<'a> {
    pub fn about(mut self, about: &'a str) -> Self {
        self.about = about;
        self
    }

    /// The words are about something that needs the user.
    pub fn warn(mut self, warn: bool) -> Self {
        self.warn = warn;
        self
    }

    pub fn icon(mut self, icon: Icon, ink: Color32) -> Self {
        self.icon = Some((icon, ink));
        self
    }

    pub fn dot(mut self, ink: Color32) -> Self {
        self.dot = Some(ink);
        self
    }

    /// What runs. It takes the place of the dot or of the sign to do it again.
    pub fn busy(mut self, busy: Option<Sign>) -> Self {
        self.busy = busy;
        self
    }

    fn said(&self) -> String {
        match self.about {
            "" => self.name.to_owned(),
            about => format!("{} · {about}", self.name),
        }
    }

    fn draw(&self, ui: &Ui, r: Rect, edge: f32) {
        let c = colors();
        let p = ui.painter();
        let mut text = r.with_min_x(r.left() + PAD).with_max_x(edge);
        if let Some((icon, ink)) = self.icon {
            icon.draw(p, r.left_center() + vec2(20., 0.), 15., ink);
            text.min.x = r.left() + 35.;
        }
        if let Some(dot) = self.dot {
            let at = egui::pos2(text.left() + 4., r.center().y);
            if let Some(sign) = self.busy {
                dots::late(p, ui.id().with(self.name), at, dots::SMALL, sign);
            } else {
                p.circle_filled(at, 3.5, dot);
            }
            text.min.x += 15.;
        }
        let font = FontId::new(13., bold());
        let name = p.layout_no_wrap(self.name.to_owned(), font.clone(), c.fg);
        let mut width = name.size().x;
        if !self.about.is_empty() {
            width = width.min((text.width() * 0.7).max(120.));
        }
        let ink = if ui.is_enabled() { c.fg } else { c.faint };
        let left = text.with_max_x(text.right().min(text.left() + width));
        chrome::line(p, left, self.name, font, ink);
        text.min.x += width + 10.;
        if text.width() > 24. && !self.about.is_empty() {
            let ink = if self.warn { c.warn } else { c.muted };
            chrome::line(p, text, self.about, FontId::proportional(13.), ink);
        }
    }

    fn place(&self, ui: &mut Ui, sense: Sense, kind: WidgetType) -> (Rect, Response) {
        let first = first(ui);
        let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), sense);
        resp.widget_info(|| WidgetInfo::labeled(kind, resp.enabled(), self.said()));
        // The keyboard also reaches lines beyond the edge.
        if resp.gained_focus() {
            resp.scroll_to_me(None);
        }
        if sense.senses_click() {
            choice_background(ui, r, &resp, false, Color32::TRANSPARENT);
        }
        divide(ui, r, first);
        (r, resp)
    }

    /// A line that only shows something, with its controls from the right.
    pub fn show<R>(&self, ui: &mut Ui, controls: impl FnOnce(&mut Ui) -> R) -> (Response, R) {
        let (r, resp) = self.place(ui, Sense::hover(), WidgetType::Label);
        let (edge, inner) = right(ui, r.with_max_x(r.right() - PAD), controls);
        self.draw(ui, r, edge);
        (resp, inner)
    }

    /// A line that opens something, and what stands before its end.
    pub fn open<R>(
        &self,
        ui: &mut Ui,
        end: End,
        controls: impl FnOnce(&mut Ui) -> R,
    ) -> (Response, R) {
        let kind = match end {
            End::Web(_) => WidgetType::Link,
            _ => WidgetType::Button,
        };
        let (r, resp) = self.place(ui, Sense::click(), kind);
        if let End::List(open) = end {
            ui.ctx()
                .accesskit_node_builder(resp.id, |node| node.set_expanded(open));
        }
        let icon = match end {
            End::Page | End::List(false) => Icon::Right,
            End::List(true) => Icon::Down,
            End::Web(_) => Icon::Globe,
            End::Again => Icon::Refresh,
        };
        let at = r.right_center() - vec2(17., 0.);
        match (end, self.busy) {
            (End::Again, Some(sign)) => dots::late(ui.painter(), resp.id, at, dots::SIZE, sign),
            _ => icon.draw(ui.painter(), at, 13., colors().muted),
        }
        let (edge, inner) = right(ui, r.with_max_x(r.right() - 34.), controls);
        self.draw(ui, r, edge);
        let mut resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
        if let End::Web(page) = end {
            resp = resp.on_hover_text(page);
            // The second click of a double-click was for what stood here before.
            if resp.clicked() && !repeated(ui) {
                ui.ctx().open_url(egui::OpenUrl::new_tab(page));
            }
        }
        (resp, inner)
    }

    /// A line that is a switch from end to end.
    pub fn switch(&self, ui: &mut Ui, on: &mut bool) -> Response {
        let (r, mut resp) = self.place(ui, Sense::click(), WidgetType::Checkbox);
        if resp.clicked() {
            *on = !*on;
            resp.mark_changed();
        }
        let enabled = resp.enabled();
        resp.widget_info(|| WidgetInfo::selected(WidgetType::Checkbox, enabled, *on, self.said()));
        let rail = Rect::from_center_size(r.right_center() - vec2(PAD + 15., 0.), vec2(30., 18.));
        preferences::draw_switch(ui, rail, &resp, *on, enabled);
        self.draw(ui, r, rail.left() - 8.);
        if enabled {
            resp.on_hover_cursor(egui::CursorIcon::PointingHand)
        } else {
            resp
        }
    }
}

/// Draw the controls from the right edge. Returns where the text has to end.
fn right<R>(ui: &mut Ui, slot: Rect, add: impl FnOnce(&mut Ui) -> R) -> (f32, R) {
    let mut child = ui.new_child(
        UiBuilder::new()
            .max_rect(slot)
            .layout(Layout::right_to_left(Align::Center)),
    );
    child.spacing_mut().item_spacing.x = 8.;
    let inner = add(&mut child);
    let used = child.min_rect();
    let edge = if used.width() > 0.5 {
        used.left() - 8.
    } else {
        slot.right()
    };
    (edge, inner)
}

/// What belongs to a line, below it.
pub(super) fn contents(ui: &mut Ui, lines: &[String], left: f32, code: bool) {
    let margin = egui::Margin {
        left: left as i8,
        right: 14,
        top: 0,
        bottom: 10,
    };
    Frame::new().inner_margin(margin).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 3.;
        for line in lines {
            let mut text = RichText::new(line).size(12.).color(colors().muted);
            if code {
                text = text.monospace();
            }
            caret::wrapped(ui, text);
        }
    });
}

/// What the keyboard was on, for someone who uses it.
pub(super) fn from_key(ui: &Ui, resp: &Response) -> Option<egui::Id> {
    let keys = [Key::Enter, Key::Space];
    // A screen reader clicks without a pointer as well.
    let pointer =
        ui.input(|i| i.pointer.any_click() && !keys.iter().any(|key| i.key_pressed(*key)));
    (!pointer).then_some(resp.id)
}

pub(super) fn ago(seconds: i64) -> String {
    match seconds {
        ..60 => "just now".into(),
        60..3600 => format!("{} min ago", seconds / 60),
        3600..86400 => format!("{} h ago", seconds / 3600),
        _ => format!("{} ago", model::count((seconds / 86400) as usize, "day")),
    }
}
