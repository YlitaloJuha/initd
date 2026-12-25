use super::*;
use egui::{StrokeKind, pos2};

pub(super) const TOOLS: [(Key, &str, Icon, Launch); 3] = [
    (Key::Num5, "Terminal", Icon::Terminal, Launch::Terminal),
    (Key::Num6, "Browser", Icon::Globe, Launch::Browser),
    (Key::Num7, "Notes", Icon::Notes, Launch::Notes),
];

const ROW_HEIGHT: f32 = 44.;
const HEADING: f32 = 51.;

enum Hit {
    Command(Saved),
    File(String, PathBuf),
    Browser(String),
}

pub(super) struct Launcher {
    query: String,
    focus: bool,
    selected: usize,
    hits: Vec<Hit>,
    // The text and the state of the file list that the hits belong to.
    searched: Option<(String, u64, bool)>,
}

impl Launcher {
    pub(super) fn new() -> Self {
        Self {
            query: String::new(),
            focus: true,
            selected: 0,
            hits: vec![],
            searched: None,
        }
    }

    pub(super) fn show(
        &mut self,
        ui: &mut Ui,
        id: u64,
        app: &mut App,
        active_pane: bool,
    ) -> Option<Action> {
        let area = ui.available_rect_before_wrap();
        let width = (area.width() - if area.width() < 350. { 12. } else { 26. }).min(520.);
        let compact = area.height() < 250.;
        let was_empty = self.query.trim().is_empty();
        // Commands come first and recent files get the rows that are left.
        let mut room = area.height() - 179.;
        let mut saved = Vec::new();
        let listed = was_empty && room > HEADING && !app.desk.session().folders.is_empty();
        if listed {
            saved = app.project_commands();
            room -= HEADING;
        }
        let total = saved.len();
        saved.truncate((room / ROW_HEIGHT) as usize);
        room -= ROW_HEIGHT * saved.len() as f32;
        let limit = ((room - HEADING) / ROW_HEIGHT) as usize;
        let mut recent = Vec::new();
        if was_empty
            && limit > 0
            && let Some(ex) = app.explorer.get(&app.desk.active)
        {
            let roots = &app.desk.session().folders;
            for path in &ex.recent_files {
                if let Some((root, rel)) = roots
                    .iter()
                    .find_map(|r| path.strip_prefix(r).ok().map(|p| (r, p)))
                {
                    let mut name = rank::shown(rel).into_owned();
                    if roots.len() > 1 {
                        name = format!("{}/{name}", file_name(root));
                    }
                    recent.push(Hit::File(name, path.clone()));
                    if recent.len() == limit {
                        break;
                    }
                }
            }
        }
        let height = if !was_empty {
            // Search field, gap, frame and up to three complete suggestions.
            43. + 8. + 12. + ROW_HEIGHT * 3.
        } else if compact {
            92.
        } else {
            let part = |shown: bool, rows: usize| {
                f32::from(u8::from(shown)) * HEADING + rows as f32 * ROW_HEIGHT
            };
            165. + part(listed, saved.len()) + part(!recent.is_empty(), recent.len())
        };
        let top = area.top() + ((area.height() - height) * 0.45).max(0.);
        let mut bounds = Rect::from_center_size(area.center(), vec2(width, area.height()));
        bounds.min.y = top;
        let mut layer = ui.new_child(egui::UiBuilder::new().max_rect(bounds));
        layer.spacing_mut().item_spacing.y = 0.;
        let ui = &mut layer;
        if !compact && was_empty {
            Flick::Tail.draw(ui.painter(), pos2(area.center().x, top + 28.), 56.);
            ui.add_space(73.);
        }
        let edit = self.search_field(ui, id, app);
        let empty = self.query.trim().is_empty();
        if was_empty != empty {
            ui.ctx().request_discard("New tab launcher changed layout");
        }
        let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        if !empty {
            return self.results(ui, app, &edit, enter);
        }
        if enter {
            return Some(Action::Replace(Launch::Browser, String::new()));
        }
        ui.add_space(14.);
        let mut action = tools(ui, active_pane);
        if listed {
            ui.add_space(24.);
            ui.horizontal(|ui| {
                ui.set_height(26.);
                let some = saved.len() < total;
                let heading = if some {
                    format!("Commands   {} of {total}", saved.len())
                } else {
                    "Commands".into()
                };
                ui.label(label(heading));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let (icon, hint) = if total == 0 {
                        (Icon::Add, "Save a command for this project")
                    } else {
                        (Icon::Pencil, "Edit commands")
                    };
                    if icon.button(ui, 26., false, hint).clicked() {
                        app.open_commands(ui.ctx());
                    }
                });
            });
            ui.add_space(1.);
            for saved in saved {
                let hit = Hit::Command(saved);
                if hit.row(ui, false).clicked()
                    && let Hit::Command(saved) = hit
                {
                    action = Some(Action::Run(saved));
                }
            }
        }
        if action.is_some() || recent.is_empty() {
            return action;
        }
        ui.add_space(29.);
        ui.label(label("Recent files"));
        ui.add_space(6.);
        for hit in recent {
            if hit.row(ui, false).clicked()
                && let Hit::File(_, path) = hit
            {
                app.open_file(ui.ctx(), path);
                return Some(Action::Hide);
            }
        }
        None
    }

    fn search_field(&mut self, ui: &mut Ui, id: u64, app: &mut App) -> egui::Response {
        let c = colors();
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 43.), Sense::hover());
        ui.painter().rect_filled(r, 8., c.bar);
        let mut field = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(r.shrink2(vec2(9., 0.)))
                .layout(Layout::left_to_right(Align::Center)),
        );
        field.spacing_mut().item_spacing.x = 6.;
        let (_, icon) = field.allocate_space(vec2(23., 20.));
        let hint = "Search files or enter a URL";
        let edit = field.add(
            TextEdit::singleline(&mut self.query)
                .id(edit_id(id))
                .frame(false)
                .font(FontId::proportional(13.))
                .min_size(vec2(0., 39.))
                .vertical_align(Align::Center)
                .desired_width(field.available_width() - 34.)
                .hint_text(hint),
        );
        art::field_name(&edit, hint);
        let escape =
            (edit.has_focus() || edit.lost_focus()) && ui.input(|i| i.key_pressed(Key::Escape));
        if self.query.is_empty() {
            if Icon::More
                .button(&mut field, 28., false, "Search all files and actions")
                .clicked()
            {
                app.open_palette();
            }
        } else if escape
            || Icon::Close
                .button(&mut field, 28., false, "Clear search")
                .clicked()
        {
            self.query.clear();
            self.focus = true;
        }
        if edit.changed() {
            self.selected = 0;
        }
        if self.focus {
            edit.request_focus();
            self.focus = false;
        }
        let focused = edit.has_focus();
        Icon::Search.draw(
            ui.painter(),
            icon.center(),
            17.,
            if focused { c.accent } else { c.muted },
        );
        ui.painter().rect_stroke(
            r,
            8.,
            Stroke::new(1_f32, if focused { c.accent } else { c.edge }),
            StrokeKind::Inside,
        );
        edit
    }

    fn results(
        &mut self,
        ui: &mut Ui,
        app: &mut App,
        edit: &egui::Response,
        enter: bool,
    ) -> Option<Action> {
        let ex = &app.explorer[&app.desk.active];
        let search = (self.query.trim().to_owned(), ex.generation, ex.loading);
        if self.searched.as_ref() != Some(&search) {
            let query = rank::query(&search.0);
            let ws = &ex.workspace;
            let files = ws.files.iter().filter_map(|path| {
                let relative = ws.roots.iter().find_map(|r| path.strip_prefix(r).ok())?;
                let name = rank::shown(relative);
                Some((rank::rank(&name, &query)?, (name, path)))
            });
            self.hits = rank::best(files, 8)
                .into_iter()
                .map(|(_, (name, path))| Hit::File(name.into_owned(), path.clone()))
                .collect();
            if let Ok(url) = browser::url(&search.0) {
                let first = search.0.contains("://");
                let at = if first { 0 } else { self.hits.len() };
                self.hits.insert(at, Hit::Browser(url));
            }
            self.searched = Some(search);
        }
        if self.hits.is_empty() {
            ui.add_space(8.);
            ui.label(label("No matching files. Enter an HTTP or HTTPS address."));
            if enter {
                edit.request_focus();
            }
            return None;
        }
        let count = self.hits.len();
        self.selected = self.selected.min(count - 1);
        let focused = edit.has_focus();
        let (down, up) = ui.input(|i| {
            (
                focused && i.key_pressed(Key::ArrowDown),
                focused && i.key_pressed(Key::ArrowUp),
            )
        });
        if down {
            self.selected = (self.selected + 1) % count;
        } else if up {
            self.selected = (self.selected + count - 1) % count;
        }
        let mut chosen = enter.then_some(self.selected);
        let c = colors();
        ui.add_space(8.);
        Frame::new()
            .fill(c.bar)
            .stroke(Stroke::new(1_f32, c.edge))
            .corner_radius(8)
            .inner_margin(5)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.;
                let rows = (ui.available_height() / ROW_HEIGHT).floor().clamp(1., 5.);
                ScrollArea::vertical()
                    .min_scrolled_height(ROW_HEIGHT)
                    .max_height(rows * ROW_HEIGHT)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        for (i, hit) in self.hits.iter().enumerate() {
                            let row = hit.row(ui, self.selected == i);
                            if row.clicked() {
                                chosen = Some(i);
                            }
                            if self.selected == i && (up || down || edit.changed()) {
                                row.scroll_to_me(None);
                            }
                        }
                    });
            });
        let chosen = chosen?;
        self.searched = None;
        match self.hits.swap_remove(chosen) {
            Hit::File(_, path) => {
                self.query.clear();
                app.open_file(ui.ctx(), path);
                Some(Action::Hide)
            }
            Hit::Browser(url) => Some(Action::Replace(Launch::Browser, url)),
            Hit::Command(saved) => Some(Action::Run(saved)),
        }
    }
}

impl Hit {
    fn row(&self, ui: &mut Ui, selected: bool) -> egui::Response {
        let (name, detail, icon) = match self {
            Self::Command(saved) => (&*saved.job.title, &*saved.detail, Icon::Terminal),
            Self::File(path, _) => {
                let (folder, name) = path.rsplit_once('/').unwrap_or(("Project root", path));
                (name, folder, Icon::File)
            }
            Self::Browser(url) => (url.as_str(), "Open in Browser", Icon::Globe),
        };
        let (r, response) =
            ui.allocate_exact_size(vec2(ui.available_width(), ROW_HEIGHT), Sense::click());
        let c = colors();
        let p = ui.painter();
        let hot = selected || response.has_focus() || response.hovered();
        choice_background(ui, r, &response, selected, Color32::TRANSPARENT);
        let ink = c.fg;
        icon.draw(
            p,
            r.left_center() + vec2(16., 0.),
            16.,
            if hot { c.fg } else { c.muted },
        );
        let mut line = r;
        line.min.x += 33.;
        line.max.x -= 31.;
        if hot {
            Icon::Enter.draw(p, r.right_center() - vec2(16., 0.), 14., ink);
        }
        chrome::line(
            p,
            line.translate(vec2(0., -8.)),
            name,
            FontId::proportional(13.),
            ink,
        );
        chrome::line(
            p,
            line.translate(vec2(0., 8.)),
            detail,
            FontId::proportional(11.5),
            c.muted,
        );
        art::named(response, &format!("{name} · {detail}"))
    }
}

fn tools(ui: &mut Ui, active: bool) -> Option<Action> {
    let c = colors();
    let narrow = ui.available_width() < 350.;
    let gap = if narrow { 5. } else { 7. };
    let padding = if narrow { 10. } else { 14. };
    let buttons = TOOLS.map(|(key, name, icon, what)| {
        let text = ui
            .painter()
            .layout_no_wrap(name.into(), FontId::proportional(12.5), c.fg);
        let width = padding * 2. + 16. + gap + text.size().x;
        (key, name, icon, what, text, width)
    });
    let total = buttons.iter().map(|(.., width)| width).sum::<f32>() + gap * 2.;
    let mut action = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        ui.add_space(((ui.available_width() - total) * 0.5).max(0.));
        for (key, name, icon, what, text, width) in buttons {
            let (r, response) = ui.allocate_exact_size(vec2(width, 35.), Sense::click());
            let hot = response.hovered() || response.has_focus();
            let ink = c.fg;
            let p = ui.painter();
            choice_background(ui, r, &response, false, c.bar);
            icon.draw(
                p,
                r.left_center() + vec2(padding + 8., 0.),
                16.,
                if hot { ink } else { c.muted },
            );
            let origin = r.left_center() + vec2(padding + 16. + gap, -text.size().y * 0.5);
            p.galley_with_override_text_color(origin, text, ink);
            if active && hints::workspace(ui.ctx()) {
                hints::badge(ui.ctx(), r.center_bottom() + vec2(0., 14.), key.name());
            }
            if art::named(response, name)
                .on_hover_text(shortcut(key.name()))
                .clicked()
            {
                action = Some(Action::Replace(what, String::new()));
            }
        }
    });
    action
}

pub(super) fn notes(ui: &mut Ui, id: u64, text: &mut String, app: &mut App) {
    let c = colors();

    let height = (ui.available_height() - 34. - ui.spacing().item_spacing.y - 14.).max(1.);
    Frame::new()
        .fill(c.bar)
        .corner_radius(6)
        .stroke(Stroke::new(1_f32, c.edge))
        .inner_margin(egui::Margin::symmetric(1, 6))
        .show(ui, |ui| {
            ui.set_height(height);
            let size = ui.available_size();
            ScrollArea::vertical()
                .id_salt(("note", id))
                .auto_shrink([false, false])
                .show_viewport(ui, |ui, viewport| {
                    use egui::emath::GuiRounding;
                    let step = 26_f32.round_to_pixels(ui.painter().pixels_per_point());
                    let pad = egui::Margin::symmetric(16, 5);
                    let font = FontId::proportional(14.);
                    // Let the paper move with the text. Align the rules to the
                    // same device-pixel pitch as the wrapped rows.
                    let origin = ui.cursor().min;
                    let text_height = ui.fonts_mut(|f| f.row_height(&font));
                    let first = pad.topf() + (step + text_height) * 0.5;
                    let mut y = first + ((viewport.top() - first) / step).ceil().max(0.) * step;
                    while y <= viewport.bottom() {
                        ui.painter().hline(
                            origin.x..=origin.x + ui.available_width(),
                            origin.y + y,
                            Stroke::new(1_f32, c.edge),
                        );
                        y += step;
                    }
                    let mut layout = |ui: &Ui, buf: &dyn egui::TextBuffer, width: f32| {
                        let mut job = egui::text::LayoutJob::simple(
                            buf.as_str().to_owned(),
                            font.clone(),
                            c.fg,
                            width,
                        );
                        job.sections[0].format.line_height = Some(step);
                        ui.fonts_mut(|f| f.layout_job(job))
                    };
                    caret::whole_characters(ui, edit_id(id), text);
                    let edit = ui.add(
                        TextEdit::multiline(text)
                            .id(edit_id(id))
                            .font(font.clone())
                            .hint_text(RichText::new("Write a note…").line_height(Some(step)))
                            .margin(pad)
                            .layouter(&mut layout)
                            .frame(false)
                            .desired_width(f32::INFINITY)
                            .desired_rows(1)
                            .min_size(vec2(0., size.y)),
                    );
                    art::field_name(&edit, "Temporary note");
                });
        });
    ui.horizontal(|ui| {
        ui.set_height(34.);
        ui.add_space(5.);
        let (_, clock) = ui.allocate_space(vec2(16., 16.));
        Icon::Clock.draw(ui.painter(), clock.center(), 15., c.muted);
        ui.label(label("Temporary note"))
            .on_hover_text("Notes are discarded when you close the tab or quit initd.");
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.add_space(3.);
            ui.add_enabled_ui(!text.trim().is_empty(), |ui| {
                let add = chrome::tinted(
                    ui,
                    Some((Icon::Chat, c.muted)),
                    "Add to chat",
                    c.fg,
                    false,
                    FontId::proportional(12.),
                );
                if add
                    .on_hover_text("Append the note to your draft without sending")
                    .clicked()
                {
                    app.add_to_draft(ui.ctx(), text);
                }
                let copy = if ui.available_width() >= 100. {
                    chrome::tinted(
                        ui,
                        Some((Icon::Copy, c.muted)),
                        "Copy note",
                        c.muted,
                        false,
                        FontId::proportional(12.),
                    )
                } else {
                    Icon::Copy.button(ui, 26., false, "Copy note")
                };
                if copy.clicked() {
                    ui.ctx().copy_text(text.clone());
                }
            });
        });
    });
}
