use super::*;

#[derive(Clone)]
enum Target {
    #[cfg(any(windows, target_os = "macos"))]
    Side(dock::Launch),
    File(PathBuf),
    Session(usize),
    Panel(Tab),
    Stack(stacks::Kind),
    Window(Dialog),
    ProviderUpdates,
    New,
    Prompt,
    Find,
}

impl Target {
    fn presentation(&self) -> (Icon, Option<&'static str>) {
        match self {
            Self::Prompt => (Icon::Chat, Some("L")),
            Self::Find => (Icon::Search, Some("F")),
            Self::New => (Icon::Add, Some("N")),
            Self::Panel(Tab::Files) => (Icon::Folder, Some("1")),
            Self::Panel(Tab::Changes) => (Icon::Branch, Some("2")),
            Self::Panel(Tab::Sessions) => (Icon::Sessions, Some("3")),
            Self::Panel(Tab::Agents) | Self::Stack(stacks::Kind::Agents) => (Icon::Sparkle, None),
            Self::Stack(stacks::Kind::Files) => (Icon::Media, None),
            Self::Window(Dialog::Code) => (Icon::CodeIndex, None),
            Self::Window(Dialog::Stats) => (Icon::Chart, Some("U")),
            Self::Window(Dialog::Schedule) => (Icon::Automation, None),
            Self::ProviderUpdates => (Icon::Refresh, None),
            Self::Window(Dialog::Setup) => (Icon::Package, None),
            Self::Window(Dialog::Help | Dialog::About) => (Icon::Info, None),
            Self::Window(_) => (Icon::Settings, None),
            Self::File(_) => (Icon::File, None),
            Self::Session(_) => (Icon::Sessions, None),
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
    matches: Vec<(String, Target)>,
}
impl Palette {
    pub fn refresh(&mut self) {
        self.focus = true;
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

    fn search(&self, query: &str) -> Vec<(String, Target)> {
        let q = query.to_lowercase();
        let mut results = vec![];
        let ex = &self.explorer[&self.desk.active];
        let matches = |s: &str| q.is_empty() || s.to_lowercase().contains(&q);
        for (name, target) in [
            ("Message", Target::Prompt),
            ("New session", Target::New),
            ("Find in file", Target::Find),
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
                "Settings · Learning, SkillOpt and Sleep",
                Target::Window(Dialog::Learning),
            ),
            (
                "Settings · Appearance, fonts and chat stacks",
                Target::Window(Dialog::Appearance),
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
        ] {
            if matches(name) && (ex.active.is_some() || !matches!(target, Target::Find)) {
                results.push((name.to_owned(), target));
            }
        }
        for (i, s) in self
            .desk
            .sessions
            .iter()
            .enumerate()
            .rev()
            .filter(|(_, s)| matches(s.name()))
            .take(15)
        {
            results.push((format!("Session   /   {}", s.name()), Target::Session(i)));
        }
        let ws = &ex.workspace;
        for path in &ws.files {
            let display = ws
                .roots
                .iter()
                .filter(|r| path.starts_with(r))
                .find_map(|r| r.parent().and_then(|p| path.strip_prefix(p).ok()))
                .unwrap_or(path)
                .to_string_lossy();
            if matches(&display) {
                results.push((display.into_owned(), Target::File(path.clone())));
                if results.len() >= 75 {
                    break;
                }
            }
        }
        results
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
                            .hint_text("Search files, sessions and actions"),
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
        art::field_name(&edit, "Search files, sessions and actions");
        let reset = self.palette.focus || edit.changed();
        if reset {
            edit.request_focus();
            self.palette.focus = false;
            self.palette.select = 0;
            self.palette.matches = self.search(self.palette.query.trim());
        }
        let p = &mut self.palette;
        if p.matches.is_empty() {
            ui.label(label("No matches"));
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
        // Fit whole rows, including at the smallest window and largest UI scale.
        let stride = chrome::MENU_ROW_HEIGHT + 1.;
        let rows = ((ctx.content_rect().height() - 145.) / stride)
            .floor()
            .clamp(1., 9.);
        let height = rows * stride - 1.;
        let mut results = ScrollArea::vertical();
        if reset {
            results = results.vertical_scroll_offset(0.);
        }
        results
            .min_scrolled_height(height)
            .max_height(height)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 1.;
                for (i, (caption, target)) in p.matches.iter().enumerate() {
                    let (icon, key) = target.presentation();
                    let item = chrome::menu_row(ui, icon, caption, key, p.select == i);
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
                        item.scroll_to_me(None);
                    }
                }
            });
        if let Some(i) = chosen {
            self.dialog = Dialog::None;
            match p.matches[i].1.clone() {
                #[cfg(any(windows, target_os = "macos"))]
                Target::Side(kind) => self.dock.launch(kind),
                Target::File(path) => self.open_file(ctx, path),
                Target::Session(i) => self.activate(ctx, i),
                Target::Panel(t) => self.show_tab(ctx, t),
                Target::Stack(kind) => self.show_stack(ctx, kind),
                Target::Window(Dialog::Code) => {
                    self.explore_code(Default::default(), String::new())
                }
                Target::Window(d) => self.dialog = d,
                Target::ProviderUpdates => {
                    self.setup.jump_to_updates = true;
                    self.dialog = Dialog::Setup;
                }
                Target::New => self.open_session_setup(),
                Target::Find => {
                    self.show_editor();
                    self.find_in_file();
                }
                Target::Prompt => {
                    self.hide_chat = false;
                    self.focus_prompt = true;
                }
            }
        }
    }
}
