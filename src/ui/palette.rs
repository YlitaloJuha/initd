use super::*;
use chrome::Found;
mod files;
use rank::{WORD, best, rank, shown, title};

const SEARCHING: &str = "Searching…";

#[derive(Clone)]
enum Target {
    #[cfg(any(windows, target_os = "macos"))]
    Side(dock::Launch),
    #[cfg(any(windows, target_os = "macos"))]
    Run(dock::Saved),
    File(PathBuf),
    Session(usize),
    /// A session and the number of a message in it.
    Message(usize, usize),
    Line(crate::locations::Location),
    Panel(Tab),
    Info,
    Stack(stacks::Kind),
    Window(Dialog),
    ProviderUpdates,
    New,
    Prompt,
    /// Find in the open file or in this chat, and whether the shortcut goes there.
    Find(bool),
    FindChat(bool),
    FindFiles,
    Travel {
        back: bool,
    },
}

impl Target {
    fn presentation(&self) -> (Icon, Option<&'static str>) {
        match self {
            Self::Prompt => (Icon::Chat, Some("L")),
            Self::Find(key) | Self::FindChat(key) => (Icon::Search, key.then_some("F")),
            Self::FindFiles => (Icon::Search, Some("Shift+F")),
            Self::Travel { back: true } => (Icon::Back, Some("Alt+←")),
            Self::Travel { back: false } => (Icon::Right, Some("Alt+→")),
            Self::New => (Icon::Add, Some("N")),
            Self::Panel(Tab::Files) => (Icon::Folder, Some("1")),
            Self::Panel(Tab::Changes) => (Icon::Branch, Some("2")),
            Self::Panel(Tab::Sessions) => (Icon::Sessions, Some("3")),
            Self::Panel(Tab::Agents) | Self::Stack(stacks::Kind::Agents) => (Icon::Sparkle, None),
            Self::Stack(stacks::Kind::Files) => (Icon::Media, None),
            Self::Info => (Icon::Details, None),
            Self::Window(Dialog::Code) => (Icon::CodeIndex, None),
            Self::Window(Dialog::Stats) => (Icon::Chart, Some("U")),
            Self::Window(Dialog::Schedule) => (Icon::Automation, None),
            Self::ProviderUpdates => (Icon::Refresh, None),
            Self::Window(Dialog::Setup) => (Icon::Package, None),
            Self::Window(Dialog::Plugins) => (Icon::Plug, None),
            Self::Window(Dialog::Help | Dialog::About) => (Icon::Info, None),
            #[cfg(any(windows, target_os = "macos"))]
            Self::Window(Dialog::ProjectCommands) | Self::Run(_) => (Icon::Terminal, None),
            Self::Window(_) => (Icon::Settings, None),
            Self::File(_) | Self::Line(_) => (Icon::File, None),
            Self::Session(_) => (Icon::Sessions, None),
            Self::Message(..) => (Icon::Chat, None),
            #[cfg(any(windows, target_os = "macos"))]
            Self::Side(kind) => match kind {
                dock::Launch::New => (Icon::Add, Some("T")),
                dock::Launch::Browser => (Icon::Globe, Some("6")),
                dock::Launch::Terminal => (Icon::Terminal, Some("5")),
                dock::Launch::Notes => (Icon::Notes, Some("7")),
            },
        }
    }
}

#[derive(Default)]
pub(super) struct Palette {
    query: String,
    select: usize,
    focus: bool,
    first_result: Option<egui::Id>,
    matches: Vec<(Found, Target)>,
    /// Sessions whose messages are still to be searched, the next one last. With each the number
    /// of messages left and of matches to list at most.
    messages: Vec<(usize, usize, usize)>,
    listed: usize,
    pub files: Option<files::Files>,
}
impl Palette {
    pub fn refresh(&mut self) {
        self.focus |= self.files.is_none();
    }
}

impl App {
    pub(super) fn open_palette(&mut self) {
        self.dialog = Dialog::Palette;
        self.palette = Palette {
            focus: true,
            ..Default::default()
        };
    }

    fn search(&self, query: &str) -> Vec<(Found, Target)> {
        let query = rank::query(query);
        let mut found = vec![];
        let ex = &self.explorer[&self.desk.active];
        let file = ex.active.is_some() && !self.hide_editor;
        #[cfg(any(windows, target_os = "macos"))]
        let file = self.dock.layout(false, file, self.hide_chat).1;
        for (name, target) in [
            ("Message", Target::Prompt),
            ("New session", Target::New),
            ("Find in file", Target::Find(file)),
            ("Find in this chat", Target::FindChat(!file)),
            ("Find in files · Text in the project", Target::FindFiles),
            ("Go back", Target::Travel { back: true }),
            ("Go forward", Target::Travel { back: false }),
            ("Files", Target::Panel(Tab::Files)),
            ("Git changes", Target::Panel(Tab::Changes)),
            ("Sessions", Target::Panel(Tab::Sessions)),
            ("Working agents and subsessions", Target::Panel(Tab::Agents)),
            (
                "Chat thumbnails · Images in the conversation",
                Target::Stack(stacks::Kind::Files),
            ),
            ("Chat agent list", Target::Stack(stacks::Kind::Agents)),
            (
                "Session info · Folders, branch, connectors, files and changes",
                Target::Info,
            ),
            (
                "Usage · Tokens, cost and limits",
                Target::Window(Dialog::Stats),
            ),
            (
                "Code index · Code intelligence, definitions, references, callers and impact",
                Target::Window(Dialog::Code),
            ),
            ("Automations", Target::Window(Dialog::Schedule)),
            ("Provider updates", Target::ProviderUpdates),
            ("Providers", Target::Window(Dialog::Setup)),
            (
                "Plugins · Claude and Codex plugins, MCP sign-in",
                Target::Window(Dialog::Plugins),
            ),
            (
                "Settings · Learning, project rules, SkillOpt and Sleep",
                Target::Window(Dialog::Learning),
            ),
            (
                "Settings · Appearance, themes, fonts and scale",
                Target::Window(Dialog::Appearance),
            ),
            (
                "Settings · Chat stacks, thumbnails, agent list, replies and saved output",
                Target::Window(Dialog::Chat),
            ),
            (
                "Settings · Notifications, sound and alerts",
                Target::Window(Dialog::Notifications),
            ),
            (
                "About initd · Version, GitHub and licenses",
                Target::Window(Dialog::About),
            ),
            ("Commands", Target::Window(Dialog::Help)),
            #[cfg(any(windows, target_os = "macos"))]
            ("New side tab", Target::Side(dock::Launch::New)),
            #[cfg(any(windows, target_os = "macos"))]
            ("Open browser", Target::Side(dock::Launch::Browser)),
            #[cfg(any(windows, target_os = "macos"))]
            ("Open terminal", Target::Side(dock::Launch::Terminal)),
            #[cfg(any(windows, target_os = "macos"))]
            ("Open notes", Target::Side(dock::Launch::Notes)),
            #[cfg(any(windows, target_os = "macos"))]
            (
                "Project commands · Save, edit or remove",
                Target::Window(Dialog::ProjectCommands),
            ),
        ] {
            let useful = match target {
                Target::Find(_) => ex.active.is_some(),
                Target::Travel { back: true } => !ex.trail.back.is_empty(),
                Target::Travel { back: false } => !ex.trail.forward.is_empty(),
                _ => true,
            };
            if useful && let Some(tier) = title(name, &query) {
                // An action leads once a word of its name is typed.
                found.push(((tier > WORD, tier, 0, 0), name.to_owned(), target));
            }
        }
        #[cfg(any(windows, target_os = "macos"))]
        for saved in self.project_commands() {
            let name = saved.caption();
            if let Some(tier) = title(&name, &query) {
                // A file of that name leads, so that Enter does not run something by surprise.
                found.push(((true, tier, 0, 0), name, Target::Run(saved)));
            }
        }
        // Equally close sessions keep the latest first, and precede files.
        let sessions = self.desk.sessions.iter().enumerate().rev();
        let sessions = sessions.filter_map(|(i, s)| Some((title(s.name(), &query)?, (i, s))));
        for (tier, (i, s)) in best(sessions, 15) {
            let name = format!("Session   /   {}", s.name());
            found.push(((true, tier, 1, 0), name, Target::Session(i)));
        }
        let ws = &ex.workspace;
        let files = ws.files.iter().filter_map(|path| {
            let name = shown(rank::listed(&ws.roots, path));
            Some((rank(&name, &query)?, (name, path)))
        });
        for ((tier, length), (name, path)) in best(files, 75) {
            let target = Target::File(path.clone());
            found.push(((true, tier, 2, length), name.into_owned(), target));
        }
        found.sort_by_key(|(rank, ..)| *rank);
        found.truncate(75);
        let row = |(_, name, target): (_, String, _)| (name.into(), target);
        found.into_iter().map(row).collect()
    }

    /// Where to look for a message: this chat first, then the one that was used last.
    fn chats(&self, query: &str) -> Vec<(usize, usize, usize)> {
        if query.chars().count() < 3 {
            return vec![];
        }
        let sessions = &self.desk.sessions;
        let sent = |i: usize| sessions[i].history.last().and_then(|entry| entry.sent);
        let mut order: Vec<_> = (0..sessions.len()).collect();
        order.sort_by_key(|&i| (i == self.desk.active, sent(i), i));
        let chat = |i: usize| (i, sessions[i].history.len(), 5);
        order.into_iter().map(chat).collect()
    }

    /// Goes on through the messages from the newest. Long chats take a while, so each frame only
    /// gives this a moment and typing stays smooth.
    fn search_messages(&mut self, ctx: &Context) {
        let until = Instant::now() + Duration::from_millis(4);
        let p = &mut self.palette;
        let query = p.query.trim();
        let lower = text::lower(query);
        while let Some((i, left, room)) = p.messages.last_mut() {
            if *left == 0 || *room == 0 {
                p.messages.pop();
                continue;
            }
            *left -= 1;
            let (i, n) = (*i, *left);
            let session = &self.desk.sessions[i];
            if let Some(entry) = session.history.get(n)
                && let Some(said) = transcript::said(entry)
                && text::contains(said, &lower)
                && let Some(hit) = text::matches(said, query).into_iter().next()
            {
                *room -= 1;
                let chat = match i == self.desk.active {
                    true => "This chat".into(),
                    false => chrome::short(session.name(), 20),
                };
                let who = if entry.input { "You" } else { &entry.author };
                let lead = format!("{chat} · {}", chrome::short(who, 20));
                let (text, hit) = text::around(said, hit, 16);
                let found = Found { lead, text, hit };
                p.matches.push((found, Target::Message(i, n)));
                p.listed += 1;
                if p.listed == 15 {
                    p.messages.clear();
                }
            }
            if Instant::now() >= until {
                ctx.request_repaint();
                return;
            }
        }
    }

    pub(super) fn palette(&mut self, ui: &mut Ui, ctx: &Context) {
        Frame::new()
            .inner_margin(egui::Margin {
                left: 8,
                right: 8,
                top: 0,
                bottom: 8,
            })
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                self.palette_contents(ui, ctx);
            });
    }

    fn palette_contents(&mut self, ui: &mut Ui, ctx: &Context) {
        // Bridge the scroll area's drag target so Tab moves between actual controls.
        let query = ui.make_persistent_id("palette query");
        let mut focus_first = false;
        // There were no rows in the last frame.
        let appeared = self.palette.first_result.is_none();
        if let Some(first) = self.palette.first_result.take()
            && ctx.input(|i| i.key_pressed(Key::Tab))
        {
            let reverse = ctx.input(|i| i.modifiers.shift);
            ctx.memory_mut(|m| {
                if reverse && m.has_focus(first) {
                    m.move_focus(egui::FocusDirection::None);
                    m.request_focus(query);
                } else if !reverse && m.has_focus(query) {
                    m.move_focus(egui::FocusDirection::None);
                    focus_first = true;
                }
            });
        }
        let c = colors();
        let files = self.palette.files.is_some();
        let hint = if files {
            "Find in files"
        } else {
            "Search files, sessions, messages and actions"
        };
        let opened = std::mem::take(&mut self.palette.focus);
        if opened && files {
            // The next letter replaces the last search.
            editor::select(ctx, query, 0..self.palette.query.chars().count());
        }
        // Fit whole rows, including at the smallest window and largest UI scale.
        let stride = chrome::MENU_ROW_HEIGHT + 1.;
        let rows = ((ctx.content_rect().height() - 145.) / stride)
            .floor()
            .clamp(1., if files { 14. } else { 9. });
        let field = Frame::new()
            .inner_margin(egui::Margin::symmetric(8, 6))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let (_, r) = ui.allocate_space(egui::vec2(17., 18.));
                    Icon::Search.draw(ui.painter(), r.center(), 15., c.muted);
                    ui.add(
                        TextEdit::singleline(&mut self.palette.query)
                            .id(query)
                            .frame(false)
                            .desired_width(f32::INFINITY)
                            .hint_text(hint),
                    )
                })
                .inner
            });
        let edit = field.inner;
        ui.painter().hline(
            field.response.rect.x_range(),
            field.response.rect.bottom(),
            Stroke::new(1_f32, c.edge),
        );
        ui.add_space(2.);
        art::field_name(&edit, hint);
        if opened {
            edit.request_focus();
        }
        let reset = edit.changed() || opened && !files;
        let empty = if files {
            // The window keeps its size while the lines come and go.
            ui.set_min_height(rows * stride - 1.);
            self.search_files(ctx, edit.changed())
        } else {
            if reset {
                self.palette.select = 0;
                let old = std::mem::take(&mut self.palette.matches);
                self.palette.matches = self.search(self.palette.query.trim());
                if edit.changed() {
                    self.palette.messages = self.chats(self.palette.query.trim());
                    self.palette.listed = 0;
                } else {
                    // Only the files are new. The messages found so far still hold.
                    let said = |(_, target): &(_, _)| matches!(target, Target::Message(..));
                    self.palette.matches.extend(old.into_iter().filter(said));
                }
            }
            self.search_messages(ctx);
            if self.palette.messages.is_empty() {
                "No matches"
            } else {
                SEARCHING
            }
        };
        let quiet = |ui: &mut Ui, text: &str| {
            let frame = Frame::new().inner_margin(egui::Margin::symmetric(8, 5));
            if !text.is_empty() {
                frame.show(ui, |ui| match text {
                    SEARCHING => dots::line(ui, Sign::Load, label(text)),
                    _ => {
                        ui.label(label(text));
                    }
                });
            }
        };
        let folders = &self.desk.session().folders;
        let p = &mut self.palette;
        let note = p.files.as_ref().map_or("", |files| &files.note);
        if p.matches.is_empty() {
            quiet(ui, empty);
            quiet(ui, note);
            if ctx.input(|i| i.key_pressed(Key::Enter)) {
                // Too early. The field would lose the focus.
                edit.request_focus();
            }
            return;
        }
        let (down, up, enter) = ctx.input(|i| {
            (
                i.key_pressed(Key::ArrowDown),
                i.key_pressed(Key::ArrowUp),
                i.key_pressed(Key::Enter),
            )
        });
        if down {
            p.select = (p.select + 1) % p.matches.len();
        }
        if up {
            p.select = (p.select + p.matches.len() - 1) % p.matches.len();
        }
        let mut chosen = enter.then_some(p.select);
        let rows = if note.is_empty() { rows } else { rows - 1. };
        let height = rows * stride - 1.;
        let mut results = ScrollArea::vertical().animated(false);
        if reset || appeared {
            results = results.vertical_scroll_offset(0.);
        }
        results
            .min_scrolled_height(height)
            .max_height(height)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 1.;
                let mut file = None;
                for (i, (found, target)) in p.matches.iter().enumerate() {
                    let mut above = None;
                    if let Target::Line(at) = target
                        && file.replace(&at.path) != Some(&at.path)
                    {
                        let name = shown(rank::listed(folders, &at.path));
                        above = Some(chrome::file_heading(ui, &at.path, &name));
                    }
                    let (icon, key) = target.presentation();
                    let icon = (!matches!(target, Target::Line(_))).then_some(icon);
                    let item = chrome::found_row(ui, icon, found, key, p.select == i);
                    if item.gained_focus() {
                        p.select = i;
                    }
                    if i == 0 {
                        p.first_result = Some(item.id);
                        if focus_first {
                            item.request_focus();
                            item.scroll_to_me(None);
                        }
                    }
                    if item.clicked() {
                        chosen = Some(i);
                    }
                    if (up || down) && p.select == i {
                        ui.scroll_to_rect(above.unwrap_or(item.rect).union(item.rect), None);
                    }
                }
            });
        quiet(ui, note);
        if let Some(i) = chosen {
            p.select = i;
            self.dialog = Dialog::None;
            match p.matches[i].1.clone() {
                #[cfg(any(windows, target_os = "macos"))]
                Target::Side(kind) => self.dock.launch(kind),
                #[cfg(any(windows, target_os = "macos"))]
                Target::Run(saved) => {
                    if self.stays() {
                        self.dock.run(ctx, saved)
                    }
                }
                #[cfg(any(windows, target_os = "macos"))]
                Target::Window(Dialog::ProjectCommands) => self.open_commands(ctx),
                Target::File(path) => self.open_file(ctx, path),
                Target::Session(i) => self.activate(ctx, i),
                Target::Message(i, n) => {
                    self.activate(ctx, i);
                    // This forgets where the other chat was to go.
                    self.sync_stacks();
                    self.stacks.jump = Some(n);
                    self.stacks.mark = Some((n, ctx.input(|i| i.time)));
                }
                Target::Line(at) => self.open_at(ctx, at.path.clone(), Some(at)),
                Target::Panel(t) => self.show_tab(ctx, t),
                Target::Stack(kind) => self.show_stack(ctx, kind),
                Target::Info => {
                    self.hide_chat = false;
                    self.info.reveal();
                }
                Target::Window(Dialog::Code) => {
                    self.explore_code(Default::default(), String::new())
                }
                Target::Window(d) => self.dialog = d,
                Target::ProviderUpdates => {
                    self.setup.jump_to_updates = true;
                    self.dialog = Dialog::Setup;
                }
                Target::New => self.open_session_setup(),
                Target::Find(_) => {
                    self.show_editor();
                    self.find_in_file();
                }
                Target::FindChat(_) => self.find_in_chat(),
                Target::FindFiles => self.find_in_files(),
                Target::Travel { back } => self.travel(ctx, back),
                Target::Prompt => {
                    self.hide_chat = false;
                    self.focus_prompt = true;
                }
            }
        }
    }
}
