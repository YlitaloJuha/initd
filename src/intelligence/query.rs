use super::*;
use serde::Deserialize;
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Mode {
    #[default]
    Definitions,
    References,
    Callers,
    Impact,
}

impl Mode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Definitions => "Definitions",
            Self::References => "References",
            Self::Callers => "Callers",
            Self::Impact => "Impact",
        }
    }
}

pub(crate) struct Hit {
    pub path: PathBuf,
    pub location: String,
    pub line: usize,
    pub name: Arc<str>,
    pub detail: String,
    pub test: bool,
    pub indirect: bool,
}

#[derive(Default)]
pub(crate) struct Results {
    pub hits: Vec<Hit>,
    pub ambiguous: bool,
    pub limited: bool,
    pub seeds: usize,
    pub partial: bool,
}

impl Results {
    pub fn report(&self, mode: Mode, subject: &str) -> String {
        use std::fmt::Write;
        let mut text = format!(
            "{} · {}\nSaved code, matched by name. Verify against source.",
            mode.label(),
            subject
        );
        if self.ambiguous {
            text.push_str(" Multiple declarations share a name.");
        }
        if self.partial {
            text.push_str(" Index incomplete.");
        }
        if self.hits.is_empty() {
            text.push_str(" No matches found.");
        }
        for (i, hit) in self.hits.iter().enumerate() {
            if i >= 32 || text.len() + hit.location.len() + hit.detail.len() > 7500 {
                text.push_str("\nMore results omitted.");
                return text;
            }
            let _ = write!(
                text,
                "\n- {} · {}{}",
                hit.location,
                hit.detail,
                if hit.test { " · test" } else { "" }
            );
        }
        if self.limited {
            text.push_str("\nResults limited.");
        }
        text
    }
}

const LIMIT: usize = 160;

impl Index {
    fn locations(&self, name: &str) -> impl Iterator<Item = (&Source, &Item)> {
        self.by_name
            .get(name)
            .into_iter()
            .flatten()
            .map(|&(file, n)| {
                let f = &self.files[file];
                (f, &f.parsed.items[n])
            })
    }

    fn ambiguous(&self, name: &str) -> bool {
        self.locations(name)
            .filter(|(_, i)| matches!(i.role, Role::Definition(_)))
            .nth(1)
            .is_some()
    }

    fn hit(&self, file: &Source, item: &Item, indirect: bool) -> Hit {
        let path = file.path.strip_prefix(&self.folders[file.folder]).unwrap();
        let prefix = if self.folders.len() > 1 {
            format!("{}/", file.folder + 1)
        } else {
            String::new()
        };
        let relative = path
            .iter()
            .map(|p| p.to_string_lossy())
            .collect::<Vec<_>>()
            .join("/");
        let location = format!(
            "{prefix}{}:{}",
            relative.replace(char::is_control, " "),
            item.line
        );
        let owner = item.owner.as_deref().unwrap_or("Top level");
        let detail = match item.role {
            Role::Definition(kind) => format!("{}  ·  {kind}", item.name),
            Role::Reference => format!("{owner}  →  {}", item.name),
            Role::Call if indirect => format!("{owner}  →  {}  ·  indirect", item.name),
            Role::Call => format!("{owner}  →  {}", item.name),
        };
        Hit {
            path: file.path.clone(),
            location,
            line: item.line,
            name: item.name.clone(),
            detail,
            test: item.test,
            indirect,
        }
    }

    pub fn query(
        &self,
        mode: Mode,
        name: &str,
        file: Option<&Path>,
        changes: Option<&crate::workspace::LineChanges>,
    ) -> Results {
        let mut out = Results {
            partial: self.partial != 0 || self.limited,
            ..Results::default()
        };
        let name = name.trim();
        let mut seeds = BTreeSet::new();
        if let Some(path) = file {
            if let Some(src) = self.files.iter().find(|f| f.path == path) {
                for item in &src.parsed.items {
                    if !matches!(item.role, Role::Definition(_)) {
                        continue;
                    }
                    if let Some(lines) = changes
                        && !lines.intersects(item.line, item.end)
                    {
                        continue;
                    }
                    if seeds.len() == LIMIT {
                        out.limited = true;
                        break;
                    }
                    seeds.insert(&*item.name);
                }
            }
        } else if mode == Mode::Definitions {
            // Search declaration names only. Prefer exact names, then prefixes.
            let needle = name.to_lowercase();
            let mut matches = Vec::new();
            for (file, src) in self.files.iter().enumerate() {
                for (i, item) in src.parsed.items.iter().enumerate() {
                    if !matches!(item.role, Role::Definition(_)) {
                        continue;
                    }
                    let lower = item.name.to_lowercase();
                    let Some(offset) = lower.find(&needle) else {
                        continue;
                    };
                    matches.push((lower != needle, item.test, offset != 0, file, i));
                }
            }
            out.limited = matches.len() > LIMIT;
            matches.sort_unstable();
            for (_, _, _, f, i) in matches.into_iter().take(LIMIT) {
                let src = &self.files[f];
                out.hits.push(self.hit(src, &src.parsed.items[i], false));
            }
            out.ambiguous = self.ambiguous(name);
            return out;
        } else if valid_name(name) {
            seeds.insert(name);
        }
        out.seeds = seeds.len();
        let mut seen = BTreeSet::new();
        let mut next = BTreeSet::new();
        for indirect in [false, true] {
            let names = if indirect {
                std::mem::take(&mut next)
            } else {
                seeds.clone()
            };
            for target in names {
                out.ambiguous |= self.ambiguous(target);
                // A type, constant or module can affect code without ever
                // being called. Follow its uses, then the enclosing callers.
                let uses = mode == Mode::References
                    || (mode == Mode::Impact
                        && !indirect
                        && self.locations(target).any(
                            |(_, item)| matches!(item.role, Role::Definition(k) if k != "function"),
                        ));
                for (src, item) in self.locations(target) {
                    if matches!(item.role, Role::Definition(_))
                        || (item.role != Role::Call && !uses)
                    {
                        continue;
                    }
                    if !seen.insert((&src.path, item.line, &item.name)) {
                        continue;
                    }
                    if out.hits.len() == LIMIT {
                        out.limited = true;
                        break;
                    }
                    out.hits.push(self.hit(src, item, indirect));
                    if mode == Mode::Impact
                        && !indirect
                        && !item.test
                        && let Some(owner) = item.owner.as_deref()
                        && !seeds.contains(owner)
                    {
                        if self.ambiguous(owner) {
                            out.ambiguous = true;
                        } else {
                            next.insert(owner);
                        }
                    }
                }
                if out.limited && out.hits.len() == LIMIT {
                    break;
                }
            }
            if next.is_empty() {
                break;
            }
            if out.hits.len() == LIMIT {
                out.limited = true;
                break;
            }
        }
        out.hits.sort_by_key(|h| (h.indirect, h.test));
        out
    }
}
