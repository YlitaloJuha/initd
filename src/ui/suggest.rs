use super::*;
use egui::text_selection::text_cursor_state::byte_index_from_char_index;
use std::ops::Range;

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

fn reference(path: &Path, roots: &[PathBuf]) -> Option<String> {
    let (n, relative) = roots
        .iter()
        .enumerate()
        .find_map(|(i, r)| path.strip_prefix(r).ok().map(|p| (i, p)))?;
    let display = if n == 0 { relative } else { path }
        .to_string_lossy()
        .replace('\\', "/");
    if display.contains(['\n', '\r', '"']) {
        return None;
    }
    Some(
        if display.contains(char::is_whitespace)
            || model::addressed(&format!("@{display}")).is_some()
        {
            format!("@\"{display}\"")
        } else {
            format!("@{display}")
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
            let filter = path_query.trim_start_matches('"');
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
            let first = self.rows.len();
            for path in &ws.files {
                let Some(value) = reference(path, roots) else {
                    continue;
                };
                let name = value.to_lowercase();
                // A path typed in full leads, so Enter keeps it.
                let exact = name == q;
                if exact || self.rows.len() < 60 && name.contains(filter) {
                    let at = if exact { first } else { self.rows.len() };
                    self.rows.insert(
                        at,
                        Item {
                            value,
                            hint: "File".into(),
                            file: Some(path.clone()),
                        },
                    );
                }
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
                for name in ["/mcp", "/plugins", "/status", "/plan", "/logout", "/theme"] {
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
        if count == 0 && !matches!(t.query.as_str(), "@" | "$") {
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
                            if count == 0 {
                                let hint = if t.query == "@" {
                                    if s.folders.is_empty() {
                                        "Choose a project folder first"
                                    } else if ex.loading {
                                        "Indexing workspace files…"
                                    } else {
                                        "No indexed files in this project"
                                    }
                                } else if self.catalog.as_ref().is_some_and(|c| c.rx.is_some()) {
                                    "Checking Codex skills…"
                                } else {
                                    "No skills found. Check Codex in Providers."
                                };
                                ui.label(label(hint));
                            }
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
                                if art::named(response, &item.value)
                                    .on_hover_text(&item.value)
                                    .clicked()
                                {
                                    self.selected = n;
                                    accept = true;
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
    fn a_long_non_english_skill_can_opt_out_of_the_menu() -> Result<()> {
        let dir = tempfile::tempdir()?;
        // Pad by a byte at a time so a character straddles the header limit.
        for pad in 0..3 {
            let skill = dir
                .path()
                .join(format!(".claude/skills/initd-hidden-{pad}"));
            std::fs::create_dir_all(&skill)?;
            let text = format!(
                "---\nname: hidden\nuser-invocable: false\n---\n{}{}",
                "-".repeat(pad),
                "説明".repeat(2000)
            );
            std::fs::write(skill.join("SKILL.md"), text)?;
        }
        let mut names = claude_names(&[dir.path().to_owned()]);
        names.retain(|n| n.starts_with("initd-hidden"));
        assert!(names.is_empty(), "{names:?}");
        Ok(())
    }
}
