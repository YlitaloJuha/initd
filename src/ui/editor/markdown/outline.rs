use super::*;
use std::sync::Arc;

struct Heading {
    offset: usize,
    level: usize,
    title: String,
}

#[derive(Default)]
struct Outline;

impl egui::cache::ComputerMut<&str, Arc<Vec<Heading>>> for Outline {
    fn compute(&mut self, text: &str) -> Arc<Vec<Heading>> {
        let mut headings = Vec::new();
        let mut current = None;
        for (event, range) in Parser::new_ext(text, options()).into_offset_iter() {
            match event {
                Event::Start(Tag::Heading { level, .. }) => {
                    current = Some(Heading {
                        offset: range.start,
                        level: level as usize,
                        title: String::new(),
                    });
                }
                Event::End(TagEnd::Heading(_)) => {
                    if let Some(heading) = current.take() {
                        headings.push(heading);
                    }
                }
                Event::Text(s) | Event::Code(s) => {
                    if let Some(heading) = &mut current {
                        heading.title.push_str(&s);
                    }
                }
                Event::SoftBreak | Event::HardBreak => {
                    if let Some(heading) = &mut current {
                        heading.title.push(' ');
                    }
                }
                _ => {}
            }
        }
        Arc::new(headings)
    }
}

fn headings(ui: &Ui, source: &str) -> Arc<Vec<Heading>> {
    ui.memory_mut(|m| {
        m.caches
            .cache::<egui::cache::FrameCache<Arc<Vec<Heading>>, Outline>>()
            .get(source)
    })
}

pub(in crate::ui::editor) fn has_outline(ui: &Ui, source: &str) -> bool {
    headings(ui, source).len() > 1
}

// A separate scroll area keeps the outline pinned while the document moves.
pub(in crate::ui::editor) fn outline(
    ui: &mut Ui,
    id: impl std::hash::Hash,
    source: &str,
) -> (Option<Ui>, Option<usize>) {
    let headings = headings(ui, source);
    let (_, bounds) = ui.allocate_space(ui.available_size());
    let width = (bounds.width() * 0.24)
        .clamp(148., 230.)
        .min(bounds.width() * 0.40);
    let x = bounds.left() + width;
    let nav = bounds.with_max_x(x);
    ui.painter().rect_filled(nav, 0., colors().bar);
    ui.painter()
        .vline(x, bounds.y_range(), Stroke::new(1_f32, colors().edge));
    let mut pane = |rect: egui::Rect| {
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect));
        child.set_clip_rect(rect.intersect(ui.clip_rect()));
        child
    };
    let document = Some(pane(bounds.with_min_x(x + 1.)));
    let ui = &mut pane(nav.shrink2(vec2(6., 10.)));
    ui.label(label("On this page").family(bold()));
    ui.add_space(6.);
    // Source offsets disambiguate repeated headings, including across pages.
    let mut jump = None;
    if headings.is_empty() {
        ui.label(label("No headings in this file"));
    } else {
        ScrollArea::vertical()
            .id_salt(("outline", id))
            .auto_shrink([false, true])
            .show_rows(ui, 26., headings.len(), |ui, rows| {
                for h in &headings[rows] {
                    let title = if h.title.is_empty() {
                        "Untitled"
                    } else {
                        &h.title
                    };
                    let (r, response) = ui
                        .allocate_exact_size(vec2(ui.available_width(), 26.), egui::Sense::click());
                    choice_background(ui, r, &response, false, Color32::TRANSPARENT);
                    let mut line = r.shrink2(vec2(7., 0.));
                    line.min.x += ((h.level - 1) as f32 * 10.).min(width * 0.2);
                    if width > 155. {
                        chrome::line(
                            ui.painter(),
                            line,
                            &format!("H{}", h.level),
                            FontId::proportional(11.),
                            colors().muted,
                        );
                        line.min.x += 24.;
                    }
                    chrome::line(
                        ui.painter(),
                        line,
                        title,
                        FontId::proportional(13.),
                        colors().fg,
                    );
                    if art::named(response, title).clicked() {
                        jump = Some(h.offset);
                    }
                }
            });
    }
    (document, jump)
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::cache::ComputerMut;
    #[test]
    fn headings_have_document_offsets_and_ignore_code() {
        let text = format!(
            "# **Résumé**\n\n```\n# hidden\n```\n\n{}\n## Résumé\n\nSee `code`\n---\n",
            "語\n".repeat(20000)
        );
        let h = Outline.compute(&text);
        assert_eq!(h.len(), 3);
        assert_eq!(h[0].title, "Résumé");
        assert_eq!(h[1].level, 2);
        assert_eq!(h[2].title, "See code");
        let mut pages = Pages::default();
        pages.prepare(&text);
        let cursor = pages.select_byte(&text, h[1].offset);
        assert!(pages.index > 0);
        assert_eq!(
            text[pages.range()]
                .chars()
                .skip(cursor)
                .take(9)
                .collect::<String>(),
            "## Résumé"
        );
    }
}
