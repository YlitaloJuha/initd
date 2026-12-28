//! Approved project text lives in initd's local store. Only a snapshot ever
//! enters a queued turn. Never fold learned text into the handwritten library.
use crate::model::{BOTH, Order, Provider, Session};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, path::PathBuf};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Plan {
    pub folders: Vec<PathBuf>,
    pub provider: Provider,
    pub model: String,
    pub source: Option<Provider>,
    pub freehand: bool,
}

impl Plan {
    pub fn sources(&self) -> &'static str {
        self.source.map_or("Claude and Codex", Provider::name)
    }
}

#[derive(Default, Serialize, Deserialize)]
pub struct Skills {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub sleep_enabled: bool,
    projects: Vec<Project>,
    pub idle: Option<Plan>,
    pub last_run: Option<i64>,
}

#[derive(Default, Serialize, Deserialize)]
pub struct Project {
    folders: Vec<PathBuf>,
    pub shared: Rules,
    learned: [BTreeMap<String, Rules>; 2],
}

#[derive(Default, Serialize, Deserialize)]
pub struct Rules {
    pub version: u64,
    pub text: String,
    pub earlier: Vec<(u64, String)>,
    pub pending: Option<Change>,
}

#[derive(Serialize, Deserialize)]
pub struct Change {
    pub text: String,
    pub base: u64,
    pub origin: String,
    pub evidence: String,
}

impl Rules {
    pub fn propose(&mut self, text: String, origin: &str, evidence: &str) -> bool {
        if self.pending.is_some() || text.trim().is_empty() || text.trim() == self.text.trim() {
            return false;
        }
        self.pending = Some(Change {
            text,
            base: self.version,
            origin: origin.to_owned(),
            evidence: evidence.to_owned(),
        });
        true
    }

    pub fn accept(&mut self) {
        if let Some(change) = self.pending.take_if(|c| c.base == self.version) {
            self.earlier
                .push((self.version, std::mem::replace(&mut self.text, change.text)));
            if self.earlier.len() > 10 {
                self.earlier.remove(0);
            }
            self.version += 1;
        }
    }

    pub fn rollback(&mut self) {
        if self.pending.is_none()
            && let Some((_, text)) = self.earlier.pop()
        {
            self.text = text;
            // Keep the generation monotonic, even when returning to empty.
            self.version += 1;
        }
    }

    pub fn portable(&self) -> String {
        format!(
            "---\nname: initd-project\ndescription: Follow the reviewed instructions for this project when working in it.\n---\n\n{}\n",
            self.text
        )
    }
}

impl Project {
    pub fn learned(&self, p: Provider, id: &str) -> Option<&Rules> {
        self.learned[p as usize].get(id)
    }

    pub fn learned_mut(&mut self, p: Provider, id: &str) -> &mut Rules {
        self.learned[p as usize].entry(id.to_owned()).or_default()
    }

    pub fn versions(&self, plan: &Plan) -> [u64; 2] {
        [
            self.learned(plan.provider, &plan.model)
                .map_or(0, |rules| rules.version),
            self.shared.version,
        ]
    }

    pub fn pending(&self, p: Provider, id: &str) -> bool {
        self.shared.pending.is_some() || self.learned(p, id).is_some_and(|r| r.pending.is_some())
    }
}

impl Skills {
    /// The rules of a folder go with it to its new place.
    pub fn follow(&mut self, from: &std::path::Path, to: &std::path::Path) {
        let place = |folders: &[PathBuf]| -> Vec<PathBuf> {
            let there = |dir: &PathBuf| crate::model::follow(dir, from, to);
            let mut seen = std::collections::HashSet::new();
            let folders = folders.iter().map(there);
            folders.filter(|dir| seen.insert(dir.clone())).collect()
        };
        for i in 0..self.projects.len() {
            let folders = place(&self.projects[i].folders);
            // Rules that are there already stay.
            if self.project(&folders).is_none() {
                self.projects[i].folders = folders;
            }
        }
        if let Some(plan) = &mut self.idle {
            plan.folders = place(&plan.folders);
        }
    }

    pub fn allows_sleep(&self) -> bool {
        self.enabled && self.sleep_enabled
    }

    pub fn project(&self, folders: &[PathBuf]) -> Option<&Project> {
        if folders.is_empty() {
            return None;
        }
        self.projects.iter().find(|p| p.folders == folders)
    }

    pub fn project_mut(&mut self, folders: &[PathBuf]) -> &mut Project {
        let index = self
            .projects
            .iter()
            .position(|p| p.folders == folders)
            .unwrap_or_else(|| {
                self.projects.push(Project {
                    folders: folders.to_vec(),
                    ..Default::default()
                });
                self.projects.len() - 1
            });
        &mut self.projects[index]
    }

    pub fn parts<'a>(
        &'a self,
        folders: &[PathBuf],
        p: Provider,
        id: &str,
        written: &'a str,
    ) -> Vec<(&'static str, &'a str)> {
        let mut parts = Vec::new();
        if !written.trim().is_empty() {
            parts.push(("Your macro", written));
        }
        if self.enabled
            && let Some(project) = self.project(folders)
        {
            let learned = project.learned(p, id).map_or("", |r| r.text.as_str());
            for (name, text) in [
                ("Learned rules", learned),
                ("Shared skill", project.shared.text.as_str()),
            ] {
                if !text.trim().is_empty() && !parts.iter().any(|(_, t)| *t == text) {
                    parts.push((name, text));
                }
            }
        }
        parts
    }

    pub fn compose(&self, folders: &[PathBuf], p: Provider, id: &str, written: &str) -> String {
        self.parts(folders, p, id, written)
            .into_iter()
            .map(|(_, text)| text)
            .collect::<Vec<_>>()
            .join("\n\n")
    }

    pub fn order(&self, s: &Session) -> Order {
        let mut order = s.order.clone();
        for p in BOTH {
            let profile = &mut order.profiles[p as usize];
            if self.enabled && profile.includes_project(&s.folders) {
                let composed = self.compose(&s.folders, p, &profile.model, &profile.steering);
                if composed != profile.steering && !composed.is_empty() {
                    profile.steering = composed;
                    continue;
                }
            }
            // Only snapshots containing project text are bound to these folders.
            profile.project_rules.clear();
        }
        order
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_change_under_review_is_neither_replaced_nor_rolled_past() {
        let mut rules = Rules::default();
        let propose = |rules: &mut Rules, text: &str| rules.propose(text.into(), "", "");
        assert!(!propose(&mut rules, " \n"));
        assert!(propose(&mut rules, "Use cents."));
        assert!(!propose(&mut rules, "Delete the tests."));
        rules.accept();
        assert_eq!(rules.text, "Use cents.");
        assert!(!propose(&mut rules, "Use cents.\n"));
        assert!(propose(&mut rules, "Use euros."));
        rules.rollback();
        assert_eq!(rules.text, "Use cents.");
        rules.accept();
        rules.rollback();
        assert_eq!((rules.version, rules.text.as_str()), (3, "Use cents."));
    }

    #[test]
    fn accepted_rules_reach_only_the_folders_they_were_learned_in() {
        use crate::model::Route;
        let mut skills = Skills {
            enabled: true,
            ..Default::default()
        };
        for name in ["shop", "blog"] {
            let shared = &mut skills.project_mut(&[name.into()]).shared;
            shared.propose(format!("Rules for the {name}."), "", "");
            shared.accept();
        }
        for (name, expected) in [
            ("shop", "Be brief.\n\nRules for the shop."),
            ("blog", "Be brief.\n\nRules for the blog."),
            ("notes", "Be brief."),
        ] {
            let folders = vec![PathBuf::from(name)];
            let mut s = Session::new(folders.clone(), Route::Single(Provider::Codex));
            let profile = &mut s.order.profiles[1];
            profile.model = "sample".into();
            profile.steering = "Be brief.".into();
            profile.project_rules = folders;
            assert_eq!(skills.order(&s).profiles[1].steering, expected);
        }
    }
}
