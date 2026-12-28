//! The document toolbar adapts to narrow panes independently of the text view.
use super::*;

pub(super) struct Bar<'a> {
    pub doc: &'a Document,
    pub roots: &'a [PathBuf],
    pub markdown: bool,
    pub count: usize,
    pub marks: Option<&'a workspace::LineChanges>,
    pub status: Option<&'a str>,
    pub saving: bool,
    pub moving: bool,
}

#[derive(Default)]
pub(super) struct Actions {
    pub focus_edit: bool,
    pub paste_image: bool,
    pub save: bool,
    pub review: Option<PathBuf>,
    pub wrap: bool,
}

// The default follows the view and available space. An explicit
// toggle lasts for this document. Don't parse all pages of a large
// file unless the user asks for an outline.
fn outline_open(pages: &Pages, ui: &Ui, text: &str, width: f32) -> bool {
    pages.outline.unwrap_or_else(|| {
        width >= 640.
            && pages.view != View::Source
            && !pages.split
            && !pages.multiple()
            && markdown::has_outline(ui, text)
    })
}

pub(super) fn show_outline(ui: &Ui, pages: &Pages, text: &str) -> bool {
    outline_open(pages, ui, text, ui.available_width())
}

fn outline_toggle(ui: &mut Ui, pages: &mut Pages, text: &str, width: f32) {
    let mut visible = outline_open(pages, ui, text, width);
    if theme::toggle(ui, &mut visible, RichText::new("Outline").size(12.))
        .tip("Show document headings beside the page")
        .changed()
    {
        pages.outline = Some(visible);
        pages.table = None;
    }
}

fn modes(ui: &mut Ui, pages: &mut Pages, doc: &Document, width: f32, actions: &mut Actions) {
    let stacked = width < STACKED_BELOW;
    let wide = width >= SPLIT_AT;
    ui.horizontal(|ui| {
        let compact = ui.available_width() < 440.;
        ui.spacing_mut().item_spacing.x = if compact { 2. } else { 5. };
        ui.spacing_mut().button_padding = vec2(if compact { 4. } else { 10. }, 4.);
        if stacked {
            ui.set_max_width((ui.available_width() - 68.).max(1.));
        }
        if chrome::segments_with_hints(
            ui,
            &mut pages.view,
            &[
                (
                    View::Preview,
                    "Preview",
                    "Click text to edit it directly or follow a link".into(),
                ),
                (View::Write, "Write", "Edit formatted Markdown".into()),
                (View::Source, "Source", "Edit Markdown source".into()),
            ],
        ) {
            pages.table = None;
            actions.focus_edit = pages.view != View::Preview;
            if pages.view == View::Preview {
                pages.split = false;
            }
        }
        if !compact {
            ui.separator();
        }
        if !stacked {
            outline_toggle(ui, pages, doc.text(), width);
        }
        if wide
            && theme::toggle(ui, &mut pages.split, RichText::new("Split").size(12.))
                .tip("Show a synchronized preview beside the editor")
                .changed()
        {
            if pages.view == View::Preview {
                pages.view = View::Source;
            }
            pages.table = None;
            pages.sync = Default::default();
            actions.focus_edit = true;
        }
        if wide && pages.view != View::Preview && pages.table.is_none() {
            actions.paste_image = Icon::Media
                .button(ui, 24., false, "Paste image beside this file")
                .clicked();
        }
    });
}

fn breadcrumbs(ui: &mut Ui, doc: &Document, roots: &[PathBuf], saving: bool) {
    let path = rank::listed(roots, &doc.path);
    let parts = path.iter().map(|p| p.to_string_lossy()).collect::<Vec<_>>();
    // Leave room for actions before laying out path components. A
    // single wide filename may itself be longer than the pane.
    let reserve = if saving || doc.dirty() { 200. } else { 146. };
    let limit = (ui.available_width() - reserve).max(46.);
    let mut width = 0.;
    let mut visible = 0;
    for part in parts.iter().rev() {
        let text =
            ui.painter()
                .layout_no_wrap(part.to_string(), FontId::proportional(12.), colors().fg);
        let next = width + text.size().x + if visible == 0 { 18. } else { 16. };
        if next > limit && visible > 0 {
            break;
        }
        width = next;
        visible += 1;
    }
    let (mut slot, response) =
        ui.allocate_exact_size(vec2(width.min(limit), 24.), egui::Sense::hover());
    response.on_hover_text(doc.path.display().to_string());
    for (j, part) in parts.iter().rev().take(visible).rev().enumerate() {
        if j > 0 {
            Icon::Right.draw(
                ui.painter(),
                slot.left_center() + vec2(8., 0.),
                11.,
                colors().faint,
            );
            slot.min.x += 16.;
        }
        let last = j + 1 == visible;
        if last {
            Icon::File.draw(
                ui.painter(),
                slot.left_center() + vec2(7., 0.),
                14.,
                colors().muted,
            );
            slot.min.x += 18.;
        }
        let ink = if last { colors().fg } else { colors().muted };
        chrome::line(ui.painter(), slot, part, FontId::proportional(12.), ink);
        if !last {
            slot.min.x += ui
                .painter()
                .layout_no_wrap(part.to_string(), FontId::proportional(12.), ink)
                .size()
                .x;
        }
    }
}

pub(super) const SPLIT_AT: f32 = 410.;
const STACKED_BELOW: f32 = 320.;

impl Bar<'_> {
    pub(super) fn show(
        self,
        ui: &mut Ui,
        pages: &mut Pages,
        preference: &mut Option<bool>,
    ) -> Actions {
        let Self {
            doc,
            roots,
            markdown,
            count,
            marks,
            status,
            saving,
            moving,
        } = self;
        let width = ui.available_width();
        let wide = width >= SPLIT_AT;
        // The first manual choice takes precedence over later resizes.
        let mut actions = Actions {
            wrap: preference.unwrap_or(ui.available_width() < 440.),
            ..Default::default()
        };
        // Save and Saving… must fit even when the editor is squeezed between
        // other panes. Keep the same mode selector width before the first edit.
        let stacked = markdown && width < STACKED_BELOW;
        ui.horizontal_wrapped(|ui| {
            ui.set_min_height(32.);
            ui.spacing_mut().item_spacing.x = 5.;
            ui.add_space(4.);
            if markdown {
                modes(ui, pages, doc, width, &mut actions);
            } else {
                breadcrumbs(ui, doc, roots, saving);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_space(7.);
                if let Some(status) = status
                    && (!markdown || ui.available_width() > 137.)
                {
                    ui.label(
                        label(if status == "??" { "U" } else { status })
                            .color(if status == "??" {
                                colors().good
                            } else {
                                colors().warn
                            })
                            .monospace(),
                    );
                }
                let reserved = if saving || doc.dirty() { 124. } else { 60. };
                let fits = |ui: &Ui, text: &str, padding: f32| {
                    let font = FontId::proportional(11.5);
                    let text = ui
                        .painter()
                        .layout_no_wrap(text.into(), font, colors().muted);
                    ui.available_width() > reserved + text.size().x + padding
                };
                let lines = format!("{count} lines");
                if fits(ui, &lines, 0.) {
                    ui.label(label(lines).size(11.5));
                }
                let changed = marks.map(|m| format!("+{} −{}", m.added, m.removed));
                if let Some(text) = changed.filter(|text| fits(ui, text, 26.)) {
                    let name = format!("Review changes · {text}");
                    let button = Button::new(label(text).size(11.5)).frame_when_inactive(false);
                    if art::named(ui.add(button), &name).clicked() {
                        actions.review = Some(doc.path.clone());
                    }
                }
                if saving {
                    ui.label(label("Saving…"));
                    dots::show(ui, Sign::Work);
                } else if doc.dirty()
                    && ui
                        .add_enabled(!moving, primary("Save"))
                        .hint("S")
                        .tip(shortcut("S"))
                        .clicked()
                {
                    actions.save = true;
                }
                if (!markdown
                    || (!stacked && pages.view == View::Source && ui.available_width() > 55.))
                    && theme::toggle(ui, &mut actions.wrap, RichText::new("Wrap").size(11.5))
                        .changed()
                {
                    *preference = Some(actions.wrap);
                }
            });
        });
        if markdown {
            ui.painter().hline(
                ui.available_rect_before_wrap().x_range(),
                ui.cursor().top(),
                Stroke::new(1_f32, colors().edge),
            );
        }
        let show_paste = pages.view != View::Preview && pages.table.is_none();
        if markdown && !wide && (stacked || show_paste) {
            ui.horizontal_wrapped(|ui| {
                ui.add_space(6.);
                if stacked {
                    ui.spacing_mut().button_padding.x = 5.;
                    outline_toggle(ui, pages, doc.text(), width);
                }
                if show_paste {
                    actions.paste_image = ui.button("Paste image").clicked();
                }
                if stacked
                    && pages.view == View::Source
                    && theme::toggle(ui, &mut actions.wrap, RichText::new("Wrap").size(11.5))
                        .changed()
                {
                    *preference = Some(actions.wrap);
                }
                if pages.split && show_paste {
                    ui.label(label("Widen for split preview"));
                }
            });
        }

        actions
    }
}
