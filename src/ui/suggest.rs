use super::*;
use egui::text_selection::text_cursor_state::byte_index_from_char_index;
use std::{borrow::Cow, ops::Range};

const COMMON: &[(&str, &str)] = &[
    ("/clear", "Clear provider context"),
    ("/clean", "Clear provider context"),
    ("/new", "New session"),
    ("/same", "New with same folders"),
    ("/sessions", "Open sessions"),
    ("/usage", "View usage"),
    ("/usage-limits", "Account limits"),
    ("/help", "All commands"),
    ("/settings", "Appearance and providers"),
    ("/exit", "Close tab"),
    ("/reset", "Clear context"),
    ("/resume", "Sessions"),
    ("/config", "Providers"),
    ("/login", "Providers"),
    ("/plugins", "Manage plugins"),
    ("/stats", "View usage"),
    ("/quit", "Close tab"),
    ("/model", "Choose a model"),
    ("/effort", "Reasoning effort"),
    ("/fast", "Fast mode"),
    ("/context", "Context usage"),
    ("/compact", "Compact context"),
    ("/permissions", "Choose access"),
    ("/skills", "Browse skills"),
];

#[derive(Default)]
pub(super) struct Suggestions {
    token: Option<Token>,
    rows: Vec<Item>,
    selected: usize,
    dismissed: bool,
    navigated: bool,
    catalog: Option<Catalog>,
    file_generation: Option<(u64, usize)>,
}

struct Catalog {
    route: Route,
    roots: Vec<PathBuf>,
    version: String,
    started: Instant,
    names: Vec<String>,
    rx: Option<Receiver<Vec<String>>>,
}

#[derive(Clone, PartialEq, Eq)]
struct Token {
    range: Range<usize>,
    query: String,
    route: Route,
    session: egui::Id,
}
struct Item {
    value: String,
    hint: String,
    file: Option<PathBuf>,
}

fn token(text: &str, cursor: usize, route: Route, session: egui::Id) -> Option<Token> {
    // egui gives character indices. String::replace_range uses UTF-8 bytes.
    let end = byte_index_from_char_index(text, cursor);
    let prefix = &text[..end];
    let start = prefix
        .rfind(char::is_whitespace)
        .map_or(0, |i| i + prefix[i..].chars().next().unwrap().len_utf8());
    let query = &text[start..end];
    let sigil = query.chars().next()?;
    match sigil {
        '/' if text[..start].trim().is_empty() && !query[1..].contains('/') => {}
        '@' => {}
        '$' if route == Route::Single(Provider::Codex)
            && !query[1..].starts_with(|c: char| c.is_ascii_digit()) => {}
        _ => return None,
    }
    let stop = text[end..]
        .find(char::is_whitespace)
        .map_or(text.len(), |i| end + i);
    Some(Token {
        range: start..stop,
        query: query.into(),
        route,
        session,
    })
}

fn claude_names(roots: &[PathBuf]) -> Vec<String> {
    let mut names = vec![];
    let config = std::env::var_os("CLAUDE_CONFIG_DIR")
        .map(PathBuf::from)
        .or_else(|| directories::BaseDirs::new().map(|d| d.home_dir().join(".claude")));
    for dir in roots.iter().map(|r| r.join(".claude")).chain(config) {
        for entry in std::fs::read_dir(dir.join("skills"))
            .into_iter()
            .flatten()
            .flatten()
            .take(512)
        {
            let path = entry.path().join("SKILL.md");
            if path.is_file() {
                // A skill can opt out of the user-facing slash menu.
                use std::io::Read;
                let mut header = vec![];
                if let Ok(f) = std::fs::File::open(path) {
                    let _ = f.take(8192).read_to_end(&mut header);
                }
                // The limit can fall inside a character.
                let header = String::from_utf8_lossy(&header);
                if header.starts_with("---")
                    && header
                        .lines()
                        .skip(1)
                        .take_while(|l| l.trim() != "---")
                        .any(|l| {
                            l.split_once(':').is_some_and(|(k, v)| {
                                k.trim() == "user-invocable" && v.trim() == "false"
                            })
                        })
                {
                    continue;
                }
                names.push(entry.file_name().to_string_lossy().to_string());
            }
        }
        let commands = dir.join("commands");
        for e in walkdir::WalkDir::new(&commands)
            .max_depth(5)
            .into_iter()
            .take(512)
            .flatten()
        {
            if e.file_type().is_file()
                && e.path().extension().is_some_and(|s| s == "md")
                && let Ok(name) = e.path().strip_prefix(&commands)
            {
                names.push(
                    name.with_extension("")
                        .to_string_lossy()
                        .replace(['\\', '/'], ":"),
                );
            }
        }
    }
    names
}

fn display<'a>(path: &'a Path, roots: &[PathBuf]) -> Option<Cow<'a, str>> {
    let (n, relative) = roots
        .iter()
        .enumerate()
        .find_map(|(i, r)| path.strip_prefix(r).ok().map(|p| (i, p)))?;
    let display = rank::shown(if n == 0 { relative } else { path });
    (!display.contains(['\n', '\r', '"'])).then_some(display)
}

fn reference(path: &Path, roots: &[PathBuf]) -> Option<String> {
    let display = display(path, roots)?;
    let word = format!("@{display}");
    Some(
        if display.contains(char::is_whitespace)
            || display.contains('`')
            || model::addressed(&word).is_some()
            || BOTH
                .into_iter()
                .any(|p| crate::coordination::mentions(&word, p))
        {
            format!("@\"{display}\"")
        } else {
            word
        },
    )
}

impl Suggestions {
    fn catalog(
        &mut self,
        ctx: &Context,
        route: Route,
        roots: &[PathBuf],
        info: &Installation,
    ) -> bool {
        let fresh = self.catalog.as_ref().is_some_and(|c| {
            c.route == route
                && c.roots == roots
                && c.version == info.version
                && c.started.elapsed() < Duration::from_secs(60)
        });
        if !fresh {
            let (tx, rx) = mpsc::channel();
            let folders = roots.to_vec();
            let provider = info.clone();
            let repaint = ctx.clone();
            thread::spawn(move || {
                let names = match route {
                    Route::Single(Provider::Claude) => claude_names(&folders),
                    Route::Single(Provider::Codex) => {
                        let dir = folders.first().cloned().or_else(|| {
                            directories::BaseDirs::new().map(|d| d.home_dir().to_owned())
                        });
                        dir.and_then(|d| provider::codex::skills(&provider, &d).ok())
                            .unwrap_or_default()
                    }
                };
                let _ = tx.send(names);
                repaint.request_repaint();
            });
            self.catalog = Some(Catalog {
                route,
                roots: roots.to_vec(),
                version: info.version.clone(),
                started: Instant::now(),
                names: info.commands.clone(),
                rx: Some(rx),
            });
        }
        let c = self.catalog.as_mut().unwrap();
        if let Some(rx) = &c.rx
            && let Ok(names) = rx.try_recv()
        {
            c.rx = None;
            c.names.extend(names);
            c.names.sort();
            c.names.dedup();
            return true;
        }
        !fresh
    }

    fn fill(&mut self, t: &Token, ws: &Workspace, roots: &[PathBuf]) {
        self.rows.clear();
        let q = t.query.to_lowercase();
        if let Some(path_query) = q.strip_prefix('@') {
            if !path_query.starts_with('"') {
                for p in BOTH {
                    let value = format!("@{}", p.name());
                    if value.to_lowercase().starts_with(&q) {
                        self.rows.push(Item {
                            value,
                            hint: "Ask in this chat".into(),
                            file: None,
                        });
                    }
                }
            }
            let query = rank::query(path_query.trim_matches('"'));
            let files = ws.files.iter().filter_map(|path| {
                let name = display(path, roots)?;
                Some((rank::rank(&name, &query)?, path))
            });
            for (_, path) in rank::best(files, 60 - self.rows.len()) {
                self.rows.extend(reference(path, roots).map(|value| Item {
                    value,
                    hint: "File".into(),
                    file: Some(path.clone()),
                }));
            }
        } else {
            let mut add = |value: &str, hint: &str| {
                if value.to_lowercase().starts_with(&q)
                    && !self.rows.iter().any(|r| r.value == value)
                {
                    self.rows.push(Item {
                        value: value.into(),
                        hint: hint.into(),
                        file: None,
                    });
                }
            };
            if q.starts_with('/') {
                for &(value, hint) in COMMON {
                    add(value, hint)
                }
                if t.route == Route::Single(Provider::Codex) {
                    add("/mention", "Reference a file");
                }
                for name in ["/mcp", "/status", "/plan", "/logout", "/theme"] {
                    add(name, "Terminal")
                }
            }
            if let Some(c) = &self.catalog
                && c.route == t.route
            {
                for name in &c.names {
                    let name = name.trim_start_matches('/');
                    if !name.is_empty()
                        && name
                            .chars()
                            .all(|c| c.is_alphanumeric() || "-.:_".contains(c))
                    {
                        if q.starts_with('$') {
                            add(&format!("${name}"), "Codex skill")
                        } else if t.route == Route::Single(Provider::Claude) {
                            let cmd = format!("/{name}");
                            let hint =
                                if matches!(model::command(&cmd, t.route), Command::Terminal(_)) {
                                    "Terminal"
                                } else {
                                    "Claude"
                                };
                            add(&cmd, hint)
                        }
                    }
                }
            }
        }
        self.selected = 0;
        self.navigated = false;
    }

    pub fn complete(
        &mut self,
        ui: &mut Ui,
        id: egui::Id,
        s: &mut model::Session,
        ex: &Explorer,
        info: &[Installation; 2],
    ) -> bool {
        let ctx = ui.ctx().clone();
        let Some(mut state) = TextEdit::load_state(&ctx, id) else {
            return false;
        };
        let Some(cursor) = state.cursor.char_range().filter(|r| r.is_empty()) else {
            return false;
        };
        let route = s.order.route;
        let draft = &mut s.draft;
        let Some(t) = token(&draft.text, cursor.primary.index, route, id) else {
            self.token = None;
            return false;
        };
        let changed = self.token.as_ref() != Some(&t);
        if changed {
            self.dismissed = false;
        }
        if self.dismissed {
            return false;
        }
        let catalog = match (route, t.query.as_bytes()[0]) {
            (Route::Single(p @ Provider::Claude), b'/')
            | (Route::Single(p @ Provider::Codex), b'$') => {
                self.catalog(&ctx, route, &s.folders, &info[p as usize])
            }
            _ => false,
        };
        if changed
            || catalog
            || (t.query.starts_with('@')
                && self.rows.iter().all(|r| r.file.is_none())
                && !ex.workspace.files.is_empty()
                && !ex.loading
                && self.file_generation != Some((ex.generation, ex.workspace.files.len())))
        {
            self.fill(&t, &ex.workspace, &s.folders);
            self.file_generation = Some((ex.generation, ex.workspace.files.len()));
            self.token = Some(t.clone());
        }
        let count = self.rows.len();
        if count == 0 && t.query != "$" {
            return false;
        }
        let mut accept = false;
        let mut moved = false;
        ctx.input_mut(|input| {
            if input.consume_key(egui::Modifiers::NONE, Key::Escape) {
                self.dismissed = true;
                return;
            }
            if count == 0 {
                return;
            }
            for (key, step) in [(Key::ArrowDown, 1), (Key::ArrowUp, count - 1)] {
                if input.consume_key(egui::Modifiers::NONE, key) {
                    self.selected = (self.selected + step) % count;
                    self.navigated = true;
                    moved = true;
                }
            }
            accept = input.consume_key(egui::Modifiers::NONE, Key::Tab)
                || ((self.navigated
                    || (t.query.len() > 1 && self.rows[self.selected].value != t.query))
                    && !input.modifiers.shift
                    && input.consume_key(egui::Modifiers::NONE, Key::Enter));
        });
        if self.dismissed {
            // egui drops focus on Escape before the popup sees the key.
            ctx.memory_mut(|m| m.request_focus(id));
            return false;
        }
        let anchor = ui.cursor().min - egui::vec2(0., 6.);
        let width = ui.available_width().clamp(245., 466.);
        egui::Area::new(id.with("completions"))
            .order(egui::Order::Foreground)
            .movable(false)
            .pivot(egui::Align2::LEFT_BOTTOM)
            .fixed_pos(anchor)
            .show(&ctx, |ui| {
                chrome::menu_frame(&ctx).show(ui, |ui| {
                    ui.set_width(width - 10.);
                    ui.spacing_mut().item_spacing.y = 0.;
                    let rows = ((anchor.y - 70.) / chrome::MENU_ROW_HEIGHT)
                        .floor()
                        .clamp(2., 7.);
                    ScrollArea::vertical()
                        .id_salt(id)
                        .max_height(rows * chrome::MENU_ROW_HEIGHT)
                        .show(ui, |ui| {
                            for (n, item) in self.rows.iter().enumerate() {
                                let (r, response) = ui.allocate_exact_size(
                                    egui::vec2(ui.available_width(), chrome::MENU_ROW_HEIGHT),
                                    egui::Sense::click(),
                                );
                                let active = n == self.selected;
                                if active && moved {
                                    response.scroll_to_me(None);
                                }
                                if !ui.is_rect_visible(r) {
                                    continue;
                                }
                                choice_background(ui, r, &response, active, Color32::TRANSPARENT);
                                let c = colors();
                                let p = ui.painter();
                                let line = r.shrink2(egui::vec2(8., 0.));
                                let font = egui::FontId::proportional(11.5);
                                let width = p
                                    .layout_no_wrap(item.hint.clone(), font.clone(), c.muted)
                                    .size()
                                    .x
                                    .min(line.width() * 0.44);
                                let hint = line.with_min_x(line.right() - width);
                                chrome::line(p, hint, &item.hint, font, c.muted);
                                chrome::line(
                                    p,
                                    line.with_max_x(hint.left() - 10.),
                                    &item.value,
                                    egui::FontId::proportional(14.),
                                    c.fg,
                                );
                                if art::named(response, &item.value).clicked() {
                                    self.selected = n;
                                    accept = true;
                                }
                            }
                            let files = self.rows.iter().any(|r| r.file.is_some());
                            let (sign, hint) = if t.query == "@" && !files {
                                if s.folders.is_empty() {
                                    (None, "Choose a project folder first")
                                } else if ex.loading {
                                    (Some(Sign::Load), "Indexing workspace files…")
                                } else {
                                    (None, "No indexed files in this project")
                                }
                            } else if count > 0 {
                                return;
                            } else if self.catalog.as_ref().is_some_and(|c| c.rx.is_some()) {
                                (Some(Sign::Load), "Checking Codex skills…")
                            } else {
                                (None, "No skills found. Check Codex in Providers.")
                            };
                            match sign {
                                Some(sign) => dots::line(ui, sign, label(hint)),
                                None => {
                                    ui.label(label(hint));
                                }
                            }
                        });
                });
            });
        if accept {
            let item = &self.rows[self.selected];
            let mut insertion = item.value.clone();
            if let Some(path) = &item.file {
                let pair = (insertion.clone(), path.clone());
                if !draft.references.contains(&pair) {
                    draft.references.push(pair);
                }
            }
            if draft.text[t.range.end..].is_empty() {
                insertion.push(' ');
            }
            let index = draft.text[..t.range.start].chars().count() + insertion.chars().count();
            draft.text.replace_range(t.range, &insertion);
            state
                .cursor
                .set_char_range(Some(egui::text::CCursorRange::one(
                    egui::text::CCursor::new(index),
                )));
            state.store(&ctx, id);
            ctx.memory_mut(|m| m.request_focus(id));
            self.token = None;
            return true;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_expand_provider_tokens_at_word_boundaries() {
        let id = egui::Id::new("cursor");
        let claude = Route::Single(Provider::Claude);
        let codex = Route::Single(Provider::Codex);
        for text in ["a@b", "use /tmp", "/usr/bin", "cost $5"] {
            assert!(token(text, text.chars().count(), codex, id).is_none());
        }
        assert!(token("$skill", 6, claude, id).is_none());
        assert!(token("$skill", 6, codex, id).is_some());
        assert!(token("/rev", 4, claude, id).is_some());
        let mut text = "Hi 🦊 @somefile here".to_string();
        let t = token(&text, 8, codex, id).unwrap();
        text.replace_range(t.range, "@src/test.rs");
        assert_eq!(text, "Hi 🦊 @src/test.rs here");
    }
    #[test]
    fn file_mentions_are_scoped_and_quoted() {
        let roots = vec![PathBuf::from("src")];
        assert_eq!(
            reference(Path::new("src/new file.rs"), &roots).as_deref(),
            Some("@\"new file.rs\"")
        );
        assert!(reference(Path::new("elsewhere/file.rs"), &roots).is_none());
    }

    #[test]
    fn a_suggested_path_cannot_invite_another_account() {
        let roots = vec![PathBuf::from("src")];
        for name in [
            "notes @Codex draft.md",
            "read ` @Codex ` here.txt",
            "Codex!",
            "Codex,",
            "Codex",
        ] {
            let path = reference(&roots[0].join(name), &roots).unwrap();
            assert!(model::addressed(&path).is_none(), "{path}");
            let ask = |text| crate::coordination::invited(text, Provider::Claude);
            assert_eq!(ask(&path), None, "{path}");
            assert_eq!(
                ask(&format!("Read {path} with @Codex.")),
                Some(Provider::Codex),
                "{path}"
            );
        }
    }
    #[test]
    fn a_long_non_english_skill_can_opt_out_of_the_menu() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let claude = dir.path().join(".claude");
        // Pad by a byte at a time so a character straddles the header limit.
        for (name, invocable) in [
            ("hidden-0", false),
            ("hidden-1", false),
            ("hidden-2", false),
            ("shown", true),
        ] {
            let skill = claude.join(format!("skills/initd-test-{name}"));
            std::fs::create_dir_all(&skill)?;
            let pad = name.split('-').nth(1).map_or(0, |n| n.parse().unwrap());
            let text = format!(
                "---\nname: sample\nuser-invocable: {invocable}\n---\n{}{}",
                "-".repeat(pad),
                "説明".repeat(2000)
            );
            std::fs::write(skill.join("SKILL.md"), text)?;
        }
        std::fs::create_dir_all(claude.join("commands/initd-test"))?;
        std::fs::write(claude.join("commands/initd-test/clean.md"), "Clean up.")?;
        // The scan also covers this machine's own skills.
        let mut names = claude_names(&[dir.path().to_owned()]);
        names.retain(|n| n.starts_with("initd-test"));
        assert_eq!(names, ["initd-test-shown", "initd-test:clean"]);
        Ok(())
    }

    // Press a key, if any, with the caret at the end of the draft. Returns the
    // text then on screen and whether the draft changed.
    fn menu(
        menu: &mut Suggestions,
        ctx: &Context,
        s: &mut model::Session,
        ex: &Explorer,
        key: Option<Key>,
    ) -> (Vec<String>, bool) {
        let id = egui::Id::new("menu draft");
        let press = key.map(|key| egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        });
        let (mut texts, mut changed) = (vec![], false);
        // A menu that opens is measured first and drawn on the next frame.
        for events in [press.into_iter().collect(), vec![]] {
            let mut state = TextEdit::load_state(ctx, id).unwrap_or_default();
            let end = egui::text::CCursor::new(s.draft.text.chars().count());
            let caret = egui::text::CCursorRange::one(end);
            state.cursor.set_char_range(Some(caret));
            state.store(ctx, id);
            let input = egui::RawInput {
                events,
                ..Default::default()
            };
            let out = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    ui.add_space(500.);
                    changed |= menu.complete(ui, id, s, ex, &Default::default());
                });
            });
            let shown = out.shapes.iter().filter_map(|s| match &s.shape {
                egui::Shape::Text(t) => Some(t.galley.text().to_owned()),
                _ => None,
            });
            texts = shown.collect();
        }
        (texts, changed)
    }
    // A scan of skills that ends when the test says so.
    fn scanning(s: &model::Session, names: &[&str]) -> (Suggestions, Sender<Vec<String>>) {
        let (tx, rx) = mpsc::channel();
        let catalog = Catalog {
            route: s.order.route,
            roots: s.folders.clone(),
            version: String::new(),
            started: Instant::now(),
            names: names.iter().map(|&name| name.into()).collect(),
            rx: Some(rx),
        };
        let menu = Suggestions {
            catalog: Some(catalog),
            ..Default::default()
        };
        (menu, tx)
    }
    #[test]
    fn found_skills_join_the_open_menu_and_a_shorter_one_starts_at_its_first_row() {
        let ctx = Context::default();
        configure(&ctx);
        let ex = Explorer::default();
        let route = Route::Single(Provider::Claude);
        let mut s = model::Session::new(vec![], route);
        let (mut list, found) = scanning(&s, &["review"]);
        s.draft.text = "/re".into();
        let (rows, _) = menu(&mut list, &ctx, &mut s, &ex, None);
        assert!(rows.contains(&"/review".into()) && !rows.contains(&"/release".into()));
        found
            .send(vec!["release".into(), "review".into(), "two words".into()])
            .unwrap();
        let (rows, changed) = menu(&mut list, &ctx, &mut s, &ex, None);
        let rows: Vec<_> = rows.iter().filter(|t| t.starts_with('/')).collect();
        assert_eq!(rows, ["/reset", "/resume", "/release", "/review"]);
        assert!(!changed && s.draft.text == "/re");
        // Up from the first row is the last, which a longer word leaves behind.
        menu(&mut list, &ctx, &mut s, &ex, Some(Key::ArrowUp));
        s.draft.text = "/rel".into();
        let (_, changed) = menu(&mut list, &ctx, &mut s, &ex, Some(Key::Enter));
        assert!(changed);
        assert_eq!(s.draft.text, "/release ");
    }
    #[test]
    fn files_indexed_while_typing_appear_and_a_dismissed_menu_returns_for_a_new_word() {
        let ctx = Context::default();
        configure(&ctx);
        let mut s = model::Session::new(vec!["project".into()], Route::Single(Provider::Codex));
        let mut list = Suggestions::default();
        let mut ex = Explorer {
            loading: true,
            ..Default::default()
        };
        s.draft.text = "Read @no".into();
        let shown = |rows: &[String]| rows.iter().any(|t| t == "@notes.md");
        assert!(!shown(&menu(&mut list, &ctx, &mut s, &ex, None).0));
        ex.loading = false;
        ex.workspace.files = vec!["project/notes.md".into()];
        assert!(shown(&menu(&mut list, &ctx, &mut s, &ex, None).0));
        menu(&mut list, &ctx, &mut s, &ex, Some(Key::Escape));
        assert!(!shown(&menu(&mut list, &ctx, &mut s, &ex, None).0));
        s.draft.text = "Read ".into();
        menu(&mut list, &ctx, &mut s, &ex, None);
        s.draft.text = "Read @no".into();
        assert!(shown(&menu(&mut list, &ctx, &mut s, &ex, None).0));
    }
    #[test]
    fn at_lists_providers_then_the_closest_files_and_keeps_a_path_typed_in_full() {
        let ctx = Context::default();
        configure(&ctx);
        let route = Route::Single(Provider::Codex);
        let mut s = model::Session::new(vec!["/shop".into(), "/web".into()], route);
        let mut ex = Explorer::default();
        let files = (0..80).map(|n| format!("/shop/clients/{n}.csv"));
        let last = [
            "/web/cl.rs",
            "/shop/src/cl.rs",
            "/shop/cl.rs",
            "/shop/a \"b\" cl",
        ];
        let files = files.chain(last.map(String::from));
        ex.workspace.files = files.map(PathBuf::from).collect();
        let mut list = Suggestions::default();
        s.draft.text = "@cl".into();
        let (rows, _) = menu(&mut list, &ctx, &mut s, &ex, None);
        let rows: Vec<_> = rows.iter().filter(|t| t.starts_with('@')).collect();
        let best = [
            "@Claude",
            "@cl.rs",
            "@src/cl.rs",
            "@/web/cl.rs",
            "@clients/0.csv",
        ];
        assert_eq!(rows[..5], best);
        // Enter then sends the prompt instead of replacing what it names.
        for path in ["@cl.rs", "@src/cl.rs", "@/web/cl.rs"] {
            s.draft.text = path.into();
            let (rows, _) = menu(&mut list, &ctx, &mut s, &ex, None);
            assert_eq!(rows.iter().find(|t| t.starts_with('@')).unwrap(), path);
            assert!(!menu(&mut list, &ctx, &mut s, &ex, Some(Key::Enter)).1);
        }
    }
    #[test]
    fn an_empty_skill_list_says_whether_codex_is_still_looking() {
        let ctx = Context::default();
        configure(&ctx);
        let ex = Explorer::default();
        let mut s = model::Session::new(vec![], Route::Single(Provider::Codex));
        s.draft.text = "$".into();
        let missing = "No skills found. Check Codex in Providers.";
        for (names, hint) in [(vec![], missing), (vec!["review".into()], "$review")] {
            let (mut list, found) = scanning(&s, &[]);
            let (rows, _) = menu(&mut list, &ctx, &mut s, &ex, None);
            assert_eq!(rows, ["Checking Codex skills…"]);
            found.send(names).unwrap();
            let (rows, _) = menu(&mut list, &ctx, &mut s, &ex, None);
            assert!(rows.contains(&hint.into()), "{rows:?}");
            assert_eq!(rows.contains(&missing.into()), hint == missing);
        }
    }

    #[test]
    fn a_bare_at_sign_says_why_no_files_are_listed() {
        let ctx = Context::default();
        configure(&ctx);
        let mut s = model::Session::new(vec![], Route::Single(Provider::Codex));
        s.draft.text = "@".into();
        let mut ex = Explorer::default();
        for (folders, loading, hint) in [
            (vec![], false, "Choose a project folder first"),
            (vec!["/shop".into()], true, "Indexing workspace files…"),
            (
                vec!["/shop".into()],
                false,
                "No indexed files in this project",
            ),
        ] {
            (s.folders, ex.loading) = (folders, loading);
            let (rows, _) = menu(&mut Suggestions::default(), &ctx, &mut s, &ex, None);
            assert_eq!(rows.last().map(String::as_str), Some(hint), "{rows:?}");
        }
        ex.workspace.files = vec!["/shop/cart.rs".into()];
        let (rows, _) = menu(&mut Suggestions::default(), &ctx, &mut s, &ex, None);
        assert!(rows.contains(&"@cart.rs".into()), "{rows:?}");
        assert!(!rows.iter().any(|r| r.contains("No indexed")), "{rows:?}");
    }
}
