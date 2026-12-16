use super::*;

#[derive(Clone)]
enum Target {
    File(PathBuf),
    Session(usize),
    Panel(Tab),
    Window(Dialog),
    New(bool),
    Folders,
    Prompt,
}

#[derive(Default)]
pub(super) struct Palette {
    query: String,
    select: usize,
    focus: bool,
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
            ("Open folders…", Target::Folders),
            ("New session", Target::New(false)),
            ("New session with same folders", Target::New(true)),
            ("Files", Target::Panel(Tab::Files)),
            ("Git changes", Target::Panel(Tab::Changes)),
            ("Sessions", Target::Panel(Tab::Sessions)),
            ("Working agents and subsessions", Target::Panel(Tab::Agents)),
            ("Input and output files", Target::Panel(Tab::Media)),
            (
                "Usage · Tokens, cost and limits",
                Target::Window(Dialog::Stats),
            ),
            ("Automations", Target::Window(Dialog::Schedule)),
            ("Provider updates", Target::Window(Dialog::Updates)),
            ("Providers", Target::Window(Dialog::Setup)),
            ("Clone from GitHub", Target::Window(Dialog::GitHub)),
            ("Commands", Target::Window(Dialog::Help)),
        ] {
            if matches(name)
                && !(matches!(target, Target::New(true)) && self.desk.session().folders.is_empty())
            {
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
        let edit = ui.add(
            TextEdit::singleline(&mut self.palette.query)
                .desired_width(f32::INFINITY)
                .hint_text("Files, sessions and actions"),
        );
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
                Target::File(path) => self.open_file(ctx, path),
                Target::Session(i) => self.activate(ctx, i),
                Target::Panel(t) => self.show_tab(ctx, t),
                Target::Window(d) => self.dialog = d,
                Target::New(same) => self.new_chat(ctx, same),
                Target::Folders => self.pick(ctx),
                Target::Prompt => {
                    self.hide_chat = false;
                    self.focus_prompt = true;
                }
            }
        }
    }
}
