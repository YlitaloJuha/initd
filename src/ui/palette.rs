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
    New,
    Prompt,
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
        let matches = |s: &str| q.is_empty() || s.to_lowercase().contains(&q);
        for (name, target) in [
            ("Message", Target::Prompt),
            ("New session", Target::New),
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
                "Code intelligence · Definitions, references, callers and impact",
                Target::Window(Dialog::Code),
            ),
            ("Automations", Target::Window(Dialog::Schedule)),
            ("Provider updates", Target::Window(Dialog::Updates)),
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
            ("Start side chat", Target::Side(dock::Launch::Chat)),
            #[cfg(any(windows, target_os = "macos"))]
            ("Open notes", Target::Side(dock::Launch::Notes)),
        ] {
            if matches(name) {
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
        let ws = &self.explorer[&self.desk.active].workspace;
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
        let edit = ui.add(
            TextEdit::singleline(&mut self.palette.query)
                .id(query)
                .desired_width(f32::INFINITY)
                .hint_text("Files, sessions and actions"),
        );
        art::field_name(&edit, "Search files, sessions and actions");
        if self.palette.focus || edit.changed() {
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
        ScrollArea::vertical().max_height(310.).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 1.;
            for (i, (caption, _)) in p.matches.iter().enumerate() {
                let item = ui.selectable_label(p.select == i, caption);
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
                Target::New => self.new_chat(ctx, false),
                Target::Prompt => {
                    self.hide_chat = false;
                    self.focus_prompt = true;
                }
            }
        }
    }
}
