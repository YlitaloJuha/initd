//! One mark per prompt. The rail stays still while the transcript scrolls.
use super::*;
use egui::{FontId, Rect, Sense, pos2, vec2};

const STEP: f32 = 10.;

pub(super) struct Rail {
    rect: Rect,
    height: f32,
}

impl Rail {
    pub(super) fn new(ui: &Ui, left: f32, count: usize) -> Option<Self> {
        let clip = ui.clip_rect();
        let width = (left - clip.left()).min(38.);
        if count < 2 || width < 8. || clip.height() < 64. {
            return None;
        }
        let height = count as f32 * STEP;
        let rect = Rect::from_center_size(
            pos2(left - width * 0.5, clip.center().y),
            vec2(width, height.min(clip.height() - 24.)),
        );
        Some(Self { rect, height })
    }

    pub(super) fn takes_wheel(&self, ui: &Ui) -> bool {
        self.height > self.rect.height() && ui.rect_contains_pointer(self.rect)
    }

    pub(super) fn show(
        &self,
        viewport: &mut Ui,
        prompts: &[usize],
        history: &[Entry],
        job: Option<&Job>,
        first: Option<usize>,
    ) -> Option<usize> {
        let active = prompts
            .partition_point(|&row| row <= first.unwrap_or(history.len()))
            .saturating_sub(1);
        let mut rail = viewport.new_child(
            egui::UiBuilder::new()
                .id_salt("chapters")
                .max_rect(self.rect),
        );
        rail.set_clip_rect(self.rect);
        let mut hot = None;
        let mut jump = None;
        ScrollArea::vertical()
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
            .animated(false)
            .auto_shrink([false, false])
            .show_viewport(&mut rail, |ui, view| {
                ui.set_height(self.height);
                let slot = |i: usize| {
                    Rect::from_min_size(
                        pos2(
                            self.rect.left(),
                            self.rect.top() + i as f32 * STEP - view.top(),
                        ),
                        vec2(self.rect.width(), STEP),
                    )
                };
                // Long conversations scroll independently under the pointer.
                if self.height > self.rect.height() && !self.takes_wheel(viewport) {
                    ui.scroll_to_rect(slot(active), None);
                }
                let start = (view.top() / STEP).floor() as usize;
                let end = prompts.len().min((view.bottom() / STEP).ceil() as usize);
                for (i, &row) in prompts.iter().enumerate().take(end).skip(start) {
                    let response = ui
                        .interact(slot(i), ui.id().with(i), Sense::click())
                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                    response.widget_info(|| {
                        egui::WidgetInfo::labeled(
                            egui::WidgetType::Button,
                            response.enabled(),
                            format!("Jump to chapter {}", i + 1),
                        )
                    });
                    if response.hovered() || response.has_focus() {
                        hot = Some((i, slot(i).center().y));
                    }
                    if response.clicked() {
                        jump = Some(row);
                        response.surrender_focus();
                    }
                }
                let c = colors();
                let inset = (self.rect.width() * 0.15).min(5.);
                let full = (self.rect.width() - 2. * inset).min(26.);
                let idle = (full * 0.6).min(9.);
                for i in start..end {
                    let distance = hot.map_or(usize::MAX, |(h, _)| h.abs_diff(i));
                    let extension = match distance {
                        0 => 1.,
                        1 => 0.5,
                        2 => 0.15,
                        _ => 0.,
                    };
                    let ink = if i == active {
                        c.accent
                    } else if distance == 0 {
                        mix(c.canvas, c.muted, 0.68)
                    } else {
                        mix(c.canvas, c.muted, 0.25)
                    };
                    let width = egui::lerp(idle..=full, extension);
                    let origin = slot(i).left_center() + vec2(inset, -1.);
                    ui.painter()
                        .rect_filled(Rect::from_min_size(origin, vec2(width, 2.)), 1., ink);
                }
            });
        if let Some((i, y)) = hot {
            let end = prompts.get(i + 1).copied().unwrap_or(history.len());
            let turn = &history[prompts[i]..end];
            let live = job.filter(|_| i + 1 == prompts.len());
            preview(
                viewport,
                pos2(self.rect.right() + 4., y),
                turn,
                live,
                i + 1,
                prompts.len(),
            );
        }
        jump
    }
}

fn excerpt(turn: &[Entry], live: Option<&Job>) -> String {
    use pulldown_cmark::{Event, Parser, Tag, TagEnd};
    let reply = turn[1..]
        .iter()
        .find(|e| e.author != "initd" && !e.author.ends_with("· Background") && !e.body.is_empty())
        .map(|e| e.body.as_str())
        .or_else(|| {
            let job = live?;
            let answer = &job.sides[job.route.provider() as usize].answer;
            (!answer.is_empty()).then_some(answer.as_str())
        });
    let Some(reply) = reply else {
        return if live.is_some() {
            "Working…".into()
        } else {
            String::new()
        };
    };
    // Keep the work bounded even for a long streaming answer or a code dump.
    let sample: String = reply.chars().take(1024).collect();
    let mut plain = String::new();
    let mut code = String::new();
    let mut in_code = false;
    for event in Parser::new(&sample) {
        match event {
            Event::Start(Tag::CodeBlock(_)) => in_code = true,
            Event::End(TagEnd::CodeBlock) => in_code = false,
            Event::Text(s) if in_code => code.push_str(&s),
            Event::Text(s) | Event::Code(s) => plain.push_str(&s),
            Event::SoftBreak
            | Event::HardBreak
            | Event::End(TagEnd::Paragraph | TagEnd::Heading(_) | TagEnd::Item) => plain.push(' '),
            _ => {}
        }
    }
    let plain = if plain.trim().is_empty() { code } else { plain };
    plain.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn preview(
    ui: &Ui,
    at: egui::Pos2,
    turn: &[Entry],
    live: Option<&Job>,
    number: usize,
    total: usize,
) {
    let bounds = ui.clip_rect().shrink(6.);
    let width = (bounds.right() - at.x).min(350.);
    if width < 100. {
        return;
    }
    let prompt = &turn[0];
    let title: String = prompt.body.chars().take(256).collect();
    let title = if title.trim().is_empty() {
        prompt
            .files
            .first()
            .map(|p| file_name(p))
            .unwrap_or_else(|| "Attachment".into())
    } else {
        title.split_whitespace().collect::<Vec<_>>().join(" ")
    };
    let p = ui.painter();
    let c = colors();
    let body = excerpt(turn, live);
    let header = if bounds.height() >= 66. { 19. } else { 0. };
    let rows = ((bounds.height() - 52. - header) / 21.)
        .floor()
        .clamp(0., 3.) as usize;
    let text = if !body.is_empty() && rows > 0 {
        let mut layout =
            egui::text::LayoutJob::simple(body, FontId::proportional(15.), c.muted, width - 28.);
        layout.wrap.max_rows = rows;
        layout.sections[0].format.line_height = Some(21.);
        Some(p.layout_job(layout))
    } else {
        None
    };
    let height = 46. + header + text.as_ref().map_or(0., |t| t.size().y + 6.);
    let top = (at.y - height * 0.5)
        .min(bounds.bottom() - height)
        .max(bounds.top());
    let rect = Rect::from_min_size(pos2(at.x, top), vec2(width, height));
    let shadow = egui::epaint::Shadow {
        offset: [0, 4],
        blur: 14,
        spread: 0,
        color: Color32::from_black_alpha(58),
    };
    p.add(shadow.as_shape(rect, 8));
    p.rect(
        rect,
        8.,
        c.bar,
        Stroke::new(1_f32, c.edge),
        egui::StrokeKind::Inside,
    );
    let mut inner = rect.shrink(14.);
    if header > 0. {
        chrome::line(
            p,
            inner.with_max_y(inner.top() + 15.),
            &format!("Turn {number} of {total}"),
            FontId::new(12., bold()),
            c.accent,
        );
        inner.min.y += header;
    }
    chrome::line(
        p,
        inner.with_max_y(inner.top() + 18.),
        &title,
        FontId::new(15., bold()),
        c.fg,
    );
    if let Some(text) = text {
        p.galley(inner.min + vec2(0., 24.), text, c.muted);
    }
}
