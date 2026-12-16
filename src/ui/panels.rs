use super::*;

impl App {
    pub(super) fn frame(&mut self, ctx: &Context) {
        let keys = self.dialog == Dialog::None && self.paint.editor.is_none();
        if keys && ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::U)) {
            self.dialog = Dialog::Stats;
        }
        if keys && ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::N)) {
            self.new_chat(ctx, false)
        }
        if keys && ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::B)) {
            self.toggle_workspace(ctx);
        }
        if keys && ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::O)) {
            self.pick(ctx);
        }
        if keys && ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::L)) {
            self.focus_prompt = true;
        }
        if keys && ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::K)) {
            self.open_palette();
        }
        if keys && ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::Num1)) {
            self.show_tab(ctx, Tab::Files);
        }
        if self.focus_prompt {
            self.hide_chat = false;
        }
        self.toolbar(ctx);
        self.status(ctx);
        if !self.notice.is_empty() {
            egui::TopBottomPanel::bottom("notice")
                .frame(Frame::new().fill(BAR).inner_margin(8))
                .show(ctx, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        if ui.small_button("Dismiss").clicked() {
                            self.notice.clear();
                        }
                        ui.colored_label(WARN, self.notice.chars().take(500).collect::<String>());
                    });
                });
        }
        let idx = self.desk.active;
        let focus = self
            .jobs
            .get(&idx)
            .is_some_and(|j| j.focus_review && (j.review.is_some() || j.applying));
        let editor = self.explorer[&idx].active.is_some() && !self.hide_editor && !focus;
        let wide = ctx.content_rect().width() >= 1060.;
        let sidebar = self.sidebar && !focus && (!editor || wide || self.hide_chat);
        self.tools(ctx, sidebar, editor);
        if sidebar {
            let max_sidebar = if editor && !self.hide_chat {
                (ctx.available_rect().width() - 670.).clamp(210., 410.)
            } else {
                (ctx.available_rect().width() - 390.).clamp(205., 410.)
            };
            egui::SidePanel::left("explorer")
                .width_range(205.0..=max_sidebar)
                .default_width(264.)
                .frame(
                    Frame::new()
                        .fill(CANVAS)
                        .inner_margin(egui::Margin::symmetric(5, 0)),
                )
                .show(ctx, |ui| self.sidebar(ui, ctx));
        }
        if editor {
            if !self.hide_chat {
                let room = ctx.available_rect().width();
                let width = (room * 0.405).clamp(345., 530.);
                egui::SidePanel::right("chat")
                    .width_range(335.0..=(room - 290.).max(335.))
                    .default_width(width)
                    .frame(Frame::new().fill(CANVAS))
                    .show(ctx, |ui| self.chat(ui, ctx));
            }
            egui::CentralPanel::default()
                .frame(Frame::new().fill(CANVAS))
                .show(ctx, |ui| self.editor(ui, keys));
        } else {
            egui::CentralPanel::default()
                .frame(Frame::new().fill(CANVAS))
                .show(ctx, |ui| self.chat(ui, ctx));
        }
    }
    fn toggle_workspace(&mut self, ctx: &Context) {
        if let Some(job) = self.jobs.get_mut(&self.desk.active)
            && job.focus_review
            && job.review.is_some()
        {
            job.focus_review = false;
            self.sidebar = true;
            return;
        }
        if ctx.content_rect().width() < 1060.
            && self.explorer[&self.desk.active].active.is_some()
            && !self.hide_editor
            && !self.hide_chat
        {
            self.hide_editor = true;
            self.sidebar = true;
        } else {
            self.sidebar = !self.sidebar;
        }
    }
    pub(super) fn pick(&mut self, ctx: &Context) {
        if let Some(paths) = rfd::FileDialog::new()
            .set_title("Choose working folders")
            .pick_folders()
        {
            self.add_folders(paths, ctx);
        }
    }
    fn sidebar(&mut self, ui: &mut Ui, ctx: &Context) {
        let index = self.desk.active;
        let heading = match self.tab {
            Tab::Sessions => "Sessions".to_owned(),
            Tab::Files => self
                .desk
                .session()
                .folders
                .first()
                .map_or_else(|| "Files".into(), |d| file_name(d)),
            Tab::Changes => "Git changes".to_owned(),
            Tab::Agents => "Agents".to_owned(),
            Tab::Media => "Files and media".to_owned(),
        };
        ui.spacing_mut().item_spacing.y = 0.;
        ui.horizontal(|ui| {
            ui.set_height(25.);
            ui.add_space(3.);
            ui.label(
                RichText::new(chrome::short(&heading, 17).to_uppercase())
                    .family(bold())
                    .size(11.),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 1.;
                if matches!(self.tab, Tab::Files | Tab::Changes) {
                    if Icon::Refresh
                        .button(ui, 22., false, "Refresh folders and changes")
                        .clicked()
                    {
                        self.refresh(ctx, index);
                    }
                    if Icon::Add.button(ui, 22., false, "Choose folders").clicked() {
                        self.pick(ctx);
                    }
                    if Icon::Globe
                        .button(ui, 22., false, "Clone from GitHub")
                        .clicked()
                    {
                        self.dialog = Dialog::GitHub;
                    }
                } else if self.tab == Tab::Sessions
                    && Icon::Add.button(ui, 22., false, "New session").clicked()
                {
                    self.new_chat(ctx, false);
                }
            });
        });
        ui.spacing_mut().item_spacing.y = if matches!(self.tab, Tab::Files | Tab::Changes) {
            0.
        } else {
            4.
        };
        let mut open = None;
        let mut switch = None;
        let mut list = vec![];
        ScrollArea::vertical()
            .id_salt(("side", index, self.tab as u8))
            .auto_shrink([false, false])
            .show(ui, |ui| match self.tab {
                Tab::Sessions => {
                    for (i, s) in self.desk.sessions.iter().enumerate().rev() {
                        let selected = i == index;
                        let status = if let Some(job) = self.jobs.get(&i) {
                            if job.review.is_some() {
                                "Review"
                            } else if job.sides.iter().any(|side| !side.requests.is_empty()) {
                                "Needs you"
                            } else {
                                "Working"
                            }
                        } else if s.paused {
                            "Paused"
                        } else {
                            s.order.route.name()
                        };
                        let name = s
                            .folders
                            .first()
                            .map(|d| file_name(d))
                            .unwrap_or_else(|| "Choose folders".into());
                        let suffix = if s.folders.len() > 1 {
                            format!(" +{}", s.folders.len() - 1)
                        } else {
                            String::new()
                        };
                        let title = s.name();
                        let text = egui::WidgetText::from(RichText::new(title).color(FG).strong());
                        let mut clicked = false;
                        let response = Frame::new()
                            .inner_margin(6)
                            .fill(if selected {
                                SELECT
                            } else {
                                Color32::TRANSPARENT
                            })
                            .corner_radius(7)
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                clicked = ui
                                    .add(egui::Button::new(text).frame(false).truncate())
                                    .clicked();
                                ui.add(
                                    egui::Label::new(label(format!(
                                        "{name}{suffix}   ·   {status}"
                                    )))
                                    .truncate(),
                                );
                            })
                            .response
                            .interact(egui::Sense::click());
                        if response.clicked() || clicked {
                            switch = Some(i);
                        }
                        response.context_menu(|ui| {
                            if ui.button("New session with same folders").clicked() {
                                switch = Some(i);
                                ui.data_mut(|d| d.insert_temp(egui::Id::new("same"), true));
                                ui.close();
                            }
                        });
                    }
                }
                Tab::Files | Tab::Changes => {
                    let state = self.explorer.get_mut(&index).unwrap();
                    if state.loading {
                        ui.label(label("Reading folders…"));
                    }
                    let ws = &state.workspace;
                    if ws.truncated {
                        ui.colored_label(WARN, "Partial scan. Open a smaller folder to see more.");
                    }
                    let roots = ws.tabs();
                    if roots.is_empty() {
                        ui.label(label("Choose a folder or clone a repository."));
                        return;
                    }
                    if self.tab == Tab::Changes && ws.repos.is_empty() {
                        ui.label(label("No Git repositories found."));
                        return;
                    }
                    if self.tab == Tab::Changes
                        && !ws
                            .repos
                            .iter()
                            .any(|r| Some(&r.root) == roots.get(state.repo))
                    {
                        state.repo = roots
                            .iter()
                            .position(|d| *d == ws.repos[0].root)
                            .unwrap_or(0);
                    }
                    if roots.len() > 1 {
                        ui.horizontal_wrapped(|ui| {
                            for (i, dir) in roots.iter().enumerate() {
                                let repo = ws.repos.iter().find(|r| r.root == *dir);
                                if self.tab == Tab::Changes && repo.is_none() {
                                    continue;
                                }
                                let mut name = file_name(dir);
                                if roots
                                    .iter()
                                    .any(|d| d != dir && d.file_name() == dir.file_name())
                                    && let Some(parent) = dir.parent()
                                {
                                    name = format!("{}/{}", file_name(parent), name);
                                }
                                if let Some(r) = repo
                                    && r.changes.count > 0
                                {
                                    name.push_str(&format!("  {}", r.changes.count))
                                }
                                let button = chrome::control(
                                    ui,
                                    Some(Icon::Folder),
                                    &chrome::short(&name, 21),
                                    if state.repo == i { FG } else { MUTED },
                                    false,
                                    egui::FontId::proportional(12.5),
                                )
                                .on_hover_text(dir.display().to_string());
                                if button.clicked() {
                                    state.repo = i;
                                }
                                if state.repo == i {
                                    let r = button.rect;
                                    ui.painter().hline(
                                        r.x_range(),
                                        r.bottom(),
                                        Stroke::new(1_f32, ACCENT),
                                    );
                                }
                            }
                        });
                        ui.separator();
                    }
                    let Some(dir) = roots.get(state.repo) else {
                        state.repo = 0;
                        return;
                    };
                    let selected = state
                        .active
                        .and_then(|i| state.docs.get(i))
                        .map(|d| d.path.as_path());
                    let mut tree = Tree {
                        ws,
                        selected,
                        open: &mut open,
                        list: &mut list,
                    };
                    if self.tab == Tab::Files {
                        tree.folder(ui, dir, 0);
                    } else if let Some(repo) = ws.repos.iter().find(|r| r.root == *dir) {
                        if let Some(msg) = &repo.error {
                            ui.colored_label(WARN, msg);
                        } else if repo.changes.count == 0 {
                            ui.label(label("Working tree clean"));
                        } else {
                            ui.push_id(("git", dir), |ui| {
                                tree.changed(ui, &repo.changes, dir, dir, 0)
                            });
                        }
                    }
                }
                Tab::Agents => {
                    if self.jobs.is_empty() {
                        ui.label(label("No active agents."));
                    }
                    for (i, j) in &self.jobs {
                        if row(ui, self.desk.sessions[*i].name(), *i == index).clicked() {
                            switch = Some(*i);
                        }
                        for p in j.route.providers() {
                            let side = &j.sides[*p as usize];
                            ui.colored_label(
                                if !side.requests.is_empty() {
                                    WARN
                                } else {
                                    BLUE
                                },
                                p.name(),
                            );
                            ui.label(label(if !side.requests.is_empty() {
                                "Waiting for you"
                            } else {
                                &side.activity
                            }));
                            for (id, (name, status)) in &side.agents {
                                ui.indent(id, |ui| {
                                    ui.label(if name.is_empty() { id } else { name })
                                        .on_hover_text(id);
                                    ui.label(label(status));
                                });
                            }
                        }
                        ui.separator();
                    }
                    let recent = &self.desk.session().subsessions;
                    if !recent.is_empty() {
                        ui.label(label("RECENT SUBSESSIONS"));
                        for child in recent {
                            ui.label(if child.description.is_empty() {
                                &child.id
                            } else {
                                &child.description
                            })
                            .on_hover_text(&child.id);
                            ui.label(label(format!(
                                "{} · Last seen {}",
                                child.provider.name(),
                                child.status
                            )));
                            ui.separator();
                        }
                    }
                }
                Tab::Media => {
                    let s = self.desk.session();
                    for input in [true, false] {
                        let files = s
                            .history
                            .iter()
                            .filter(|e| e.input == input)
                            .rev()
                            .flat_map(|e| &e.files)
                            .collect::<Vec<_>>();
                        let heading = if input { "Input" } else { "Output" };
                        egui::CollapsingHeader::new(format!("{heading}   {}", files.len()))
                            .default_open(true)
                            .show(ui, |ui| {
                                if files.is_empty() {
                                    ui.label(label("No files yet."));
                                }
                                for path in files {
                                    let name = file_name(path);
                                    let display = if path.starts_with(&self.store.media) {
                                        format!(
                                            "Image · {}",
                                            name.chars().take(8).collect::<String>()
                                        )
                                    } else {
                                        name
                                    };
                                    if ui
                                        .button(display)
                                        .on_hover_text(path.display().to_string())
                                        .clicked()
                                    {
                                        open = Some(path.clone());
                                    }
                                }
                            });
                    }
                }
            });
        if let Some(i) = switch {
            self.activate(ctx, i);
            if ui.data_mut(|d| d.remove_temp::<bool>(egui::Id::new("same"))) == Some(true) {
                self.new_chat(ctx, true);
            }
        }
        if let Some(p) = open {
            self.open_file(ctx, p);
        }
        for dir in list {
            let generation = self.explorer[&index].generation;
            if self
                .explorer
                .get_mut(&index)
                .unwrap()
                .pending
                .insert(dir.clone())
            {
                self.background(ctx, move || {
                    Message::Listed(
                        index,
                        generation,
                        dir.clone(),
                        workspace::list(&dir).map_err(|e| e.to_string()),
                    )
                });
            }
        }
    }

    pub(super) fn open_file(&mut self, ctx: &Context, path: PathBuf) {
        self.open_at(ctx, path, None);
    }
    pub(super) fn open_at(
        &mut self,
        ctx: &Context,
        mut path: PathBuf,
        jump: Option<crate::locations::Location>,
    ) {
        let i = self.desk.active;
        let roots = self.desk.session().folders.clone();
        if path.is_relative()
            && let Some(base) = roots.first()
        {
            path = base.join(path);
        }
        if !path.starts_with(&self.store.media) && !roots.iter().any(|d| path.starts_with(d)) {
            self.notice = "Outside the session folders.".into();
            return;
        }
        if paint::is_image(&path) {
            if let Ok(p) = model::normalise(&path)
                && (p.starts_with(&self.store.media) || roots.iter().any(|r| p.starts_with(r)))
            {
                self.preview(ctx, p, None);
            } else {
                self.notice = "Image is outside the session folders.".into();
            }
            return;
        }
        self.background(ctx, move || {
            Message::Loaded(
                i,
                Document::open(path, &roots).map_err(|e| format!("{e:#}")),
                jump,
            )
        });
    }
}
fn more_rows(ui: &mut Ui, key: egui::Id, shown: usize, total: usize) {
    if shown < total
        && ui
            .small_button(format!("Show more · {} left", total - shown))
            .clicked()
    {
        ui.data_mut(|d| d.insert_temp(key, shown + 250));
    }
}
// Both repository views share the same row geometry, keyboard focus,
// disclosure controls and status colours.

struct Tree<'a> {
    ws: &'a Workspace,
    selected: Option<&'a Path>,
    open: &'a mut Option<PathBuf>,
    list: &'a mut Vec<PathBuf>,
}
impl Tree<'_> {
    fn folder(&mut self, ui: &mut Ui, dir: &Path, depth: usize) {
        let Some(nodes) = self.ws.children.get(dir) else {
            self.list.push(dir.to_owned());
            ui.label(label("Loading…"));
            return;
        };
        if nodes.is_empty() {
            ui.label(label("Empty folder"));
        }
        let key = ui.make_persistent_id(("files", dir));
        let shown = ui.data(|d| d.get_temp::<usize>(key)).unwrap_or(250);
        for node in nodes.iter().take(shown) {
            let path = &node.path;
            let repo = self.ws.repo_for(path);
            let state = repo.and_then(|r| r.changes.status(path.strip_prefix(&r.root).ok()?));
            if let Some(guide) = self.item(ui, path, depth, node.folder, false, state) {
                let top = ui.cursor().min.y;
                self.folder(ui, path, depth + 1);
                ui.painter()
                    .vline(guide, top..=ui.cursor().min.y, Stroke::new(1_f32, BORDER));
            }
        }
        more_rows(ui, key, shown, nodes.len());
    }

    fn changed(
        &mut self,
        ui: &mut Ui,
        changes: &workspace::ChangeTree,
        root: &Path,
        dir: &Path,
        depth: usize,
    ) {
        let key = ui.make_persistent_id(("git entries", dir));
        let shown = ui.data(|d| d.get_temp::<usize>(key)).unwrap_or(250);
        for (name, child) in changes.dirs.iter().take(shown) {
            let path = dir.join(name);
            if let Some(guide) = self.item(
                ui,
                &path,
                depth,
                true,
                changes.count <= 100,
                Some(&child.count.to_string()),
            ) {
                let top = ui.cursor().min.y;
                self.changed(ui, child, root, &path, depth + 1);
                ui.painter()
                    .vline(guide, top..=ui.cursor().min.y, Stroke::new(1_f32, BORDER));
            }
        }
        for (name, status) in changes
            .files
            .iter()
            .take(shown.saturating_sub(changes.dirs.len()))
        {
            self.item(ui, &root.join(name), depth, false, false, Some(status));
        }
        more_rows(ui, key, shown, changes.files.len() + changes.dirs.len());
    }

    /// The x coordinate of the indent guide is returned for open folders.
    fn item(
        &mut self,
        ui: &mut Ui,
        path: &Path,
        depth: usize,
        folder: bool,
        default_open: bool,
        state: Option<&str>,
    ) -> Option<f32> {
        use egui::{Align2, FontId, StrokeKind, vec2};
        let x = (depth.min(12) * 12) as f32;
        let name = file_name(path);
        let id = ui.make_persistent_id(("open", path));
        let mut expanded = folder
            && ui.data(|d| d.get_temp::<bool>(id)).unwrap_or_else(|| {
                default_open || self.selected.is_some_and(|p| p.starts_with(path))
            });
        let active = self.selected == Some(path);
        let deleted = matches!(state, Some("D" | "DD" | "MD" | "AD"));
        let (r, resp) =
            ui.allocate_exact_size(vec2(ui.available_width(), 22.), egui::Sense::click());
        if ui.is_rect_visible(r) {
            let p = ui.painter();
            if active || resp.hovered() || resp.has_focus() {
                p.rect_filled(r, 6., if active { SELECT } else { HOVER });
                if active || resp.has_focus() {
                    p.rect_stroke(r, 6., Stroke::new(1_f32, ACCENT), StrokeKind::Inside);
                }
            }
            let base = r.left_center() + vec2(x, 0.);
            let repo = self.ws.repo_for(path);

            let ink = match state {
                _ if folder => FG,
                _ if deleted => RED,
                Some("??" | "A") => GOOD,

                Some("•") | None => FG,
                _ => WARN,
            };
            if folder {
                (if expanded { Icon::Down } else { Icon::Right }).draw(
                    p,
                    base + vec2(8., 0.),
                    12.,
                    MUTED,
                );
                Icon::Folder.draw(p, base + vec2(23., 0.), 15., MUTED);
            } else {
                art::file_icon(p, base + vec2(23., 0.), path);
            }
            let caption =
                if let Some(repo) = repo.filter(|r| r.root == *path && !r.branch.is_empty()) {
                    format!("{name}  ·  {}", repo.branch)
                } else {
                    name.clone()
                };
            let mut clip = r;
            clip.max.x -= if state.is_some() { 22. } else { 3. };
            p.with_clip_rect(clip.intersect(ui.clip_rect())).text(
                base + vec2(36., 0.),
                Align2::LEFT_CENTER,
                caption,
                FontId::proportional(13.5),
                ink,
            );
            if let Some(state) = state {
                if state == "•" {
                    p.circle_filled(r.right_center() - vec2(10., 0.), 2.7, WARN);
                } else {
                    p.text(
                        r.right_center() - vec2(7., 0.),
                        Align2::RIGHT_CENTER,
                        if state == "??" { "U" } else { state },
                        FontId::monospace(11.),
                        ink,
                    );
                }
            }
        }
        let hint = if deleted {
            format!("Deleted · {}", path.display())
        } else {
            path.display().to_string()
        };
        if art::named(resp, &hint).clicked() {
            if folder {
                expanded = !expanded;
                ui.data_mut(|d| d.insert_temp(id, expanded));
            } else if !deleted {
                *self.open = Some(path.to_path_buf());
            }
        }
        (expanded && depth < 40).then_some(r.left() + x + 8.)
    }
}
