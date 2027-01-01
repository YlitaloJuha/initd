//! One user-opened native preview follows the message as the chat scrolls.
use super::*;
use crate::ui::{
    dock::preview::Page,
    webview::{self, Event, WebView},
};
use egui::{Id, Rect, vec2};
use std::path::Path;

pub(in crate::ui) struct Inline {
    id: Id,
    view: Option<WebView>,
    _page: Page,
    /// The keyboard was elsewhere in initd in the last frame.
    #[cfg(test)]
    pub away: bool,
}
pub(in crate::ui) enum Source {
    Text(String),
    File(PathBuf),
}
pub(in crate::ui) enum Request {
    Close,
    Show(Option<Id>, Source),
}

fn selected() -> Id {
    Id::new("inline html preview")
}

pub(super) fn file(ui: &mut Ui, path: &Path, action: &mut Option<Action>) {
    if editor::kind(path) == "HTML" {
        controls(ui, &file_name(path), action, || {
            Source::File(path.to_owned())
        });
    }
}
pub(super) fn snippet(ui: &mut Ui, text: &str, action: &mut Option<Action>) -> bool {
    controls(ui, "HTML", action, || Source::Text(text.to_owned()))
}
fn controls(
    ui: &mut Ui,
    name: &str,
    action: &mut Option<Action>,
    source: impl Fn() -> Source,
) -> bool {
    let id = ui.next_auto_id().with(("preview", name));
    let open = ui.data(|d| d.get_temp::<Id>(selected())) == Some(id);
    ui.add_space(5.);
    ui.horizontal_wrapped(|ui| {
        if ui
            .button(if open {
                "Close preview"
            } else {
                "Preview here"
            })
            .clicked()
        {
            scroll::keep_place(ui);
            *action = Some(Action::Html(if open {
                Request::Close
            } else {
                Request::Show(Some(id), source())
            }));
        }
        if ui
            .button("Show as web page")
            .tip("Open in the built-in Browser")
            .clicked()
        {
            *action = Some(Action::Html(Request::Show(None, source())));
        }
        ui.label(label(chrome::short(name, 40)));
    });
    ui.add_space(5.);
    if open {
        let height = (ui.clip_rect().height() * 0.58).clamp(128., 390.);
        let (_, rect) = ui.allocate_space(vec2(ui.available_width(), height));
        ui.painter().rect_filled(rect, 7., colors().surface);
        let visible = rect.shrink(2.).intersect(ui.clip_rect());
        ui.data_mut(|d| d.insert_temp(id, Some(visible)));
    }
    open
}

impl App {
    pub(in crate::ui) fn close_inline_html(&mut self, ctx: &Context) {
        self.html = None;
        ctx.data_mut(|d| d.remove::<Id>(selected()));
    }
    pub(super) fn show_html(&mut self, ctx: &Context, request: Request) -> Result<()> {
        ctx.request_repaint();
        let Request::Show(id, source) = request else {
            self.close_inline_html(ctx);
            return Ok(());
        };
        let text = match source {
            Source::Text(text) => text,
            Source::File(path) => {
                let path = self.session_file(path)?;
                let doc = Document::open(path, &self.desk.session().folders)?;
                doc.text().to_owned()
            }
        };
        if let Some(id) = id {
            let page = Page::start(&text)?;
            let parent = self.dock.native_parent;
            let view = if parent != 0 {
                let view = WebView::new(
                    parent,
                    &self.store.dir.join(webview::PROFILE),
                    ctx.clone(),
                    self.desk.session_cookies,
                )?;
                view.navigate(&page.url);
                Some(view)
            } else {
                None
            };
            self.html = Some(Inline {
                id,
                view,
                _page: page,
                #[cfg(test)]
                away: false,
            });
            ctx.data_mut(|d| d.insert_temp(selected(), id));
        } else {
            self.dock.preview_html(&text)?;
        }
        Ok(())
    }

    pub(in crate::ui) fn finish_html(&mut self, ctx: &Context) {
        let blocked = self.hides_pages(ctx) || !self.notice.is_empty();
        let Some(inline) = &mut self.html else { return };
        let area = ctx.data_mut(|d| d.remove_temp::<Option<Rect>>(inline.id).flatten());
        let area = area.filter(|_| !blocked);
        if let Some(area) = area.filter(Rect::is_positive) {
            tooltip::keep_clear(ctx, area);
        }
        let away = ctx.memory(|m| m.focused().is_some());
        #[cfg(test)]
        {
            inline.away = away;
        }
        let Some(view) = &mut inline.view else { return };
        while let Some(event) = view.poll() {
            if let Event::Error(e) = event {
                self.notice = e;
            }
        }
        // An agent wrote this page. It takes no keyboard from the chat.
        if away {
            view.stay_away();
        }
        view.bounds(webview::pixels(ctx, area));
    }
}
