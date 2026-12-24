//! Find in this chat. The chat opens at the bottom, so the newest match comes first.
use super::*;
use crate::ui::find::Bar;

pub(in crate::ui) struct Find {
    bar: Bar,
    focus: bool,
    // The session and how many messages it had.
    searched: (usize, usize),
    // Messages that match, from the newest.
    hits: Vec<usize>,
    pub(super) current: Option<usize>,
}

impl Find {
    fn search(&mut self, session: usize, history: &[Entry]) {
        let query = self.bar.query.to_lowercase();
        let found = |n: &usize| said(&history[*n]).is_some_and(|text| contains(text, &query));
        self.hits = (0..history.len()).rev().filter(found).collect();
        self.searched = (session, history.len());
    }
}

/// Whether a message contains a query that is already in lower case.
pub(in crate::ui) fn contains(text: &str, query: &str) -> bool {
    !query.is_empty() && text.to_lowercase().contains(query)
}

impl App {
    pub(in crate::ui) fn find_in_chat(&mut self) {
        self.hide_chat = false;
        let find = self.chat_find.get_or_insert_with(|| Find {
            bar: Bar {
                up: true,
                ..Default::default()
            },
            focus: true,
            searched: (self.desk.active, 0),
            hits: vec![],
            current: None,
        });
        find.focus = true;
    }

    pub(in crate::ui) fn chat_find_bar(&mut self, ui: &mut Ui) {
        let Some(find) = &mut self.chat_find else {
            return;
        };
        let session = self.desk.active;
        let history = &self.desk.session().history;
        if find.searched.0 != session {
            find.current = None;
        }
        if find.searched != (session, history.len()) {
            find.search(session, history);
        }
        let id = egui::Id::new("find in chat");
        let focus = std::mem::take(&mut find.focus);
        if focus {
            editor::select(ui.ctx(), id, 0..find.bar.query.chars().count());
        }
        let at = |find: &Find| find.hits.iter().position(|n| Some(*n) == find.current);
        let found = (at(find), find.hits.len());
        let closed = ui
            .horizontal(|ui| {
                ui.set_height(32.);
                find.bar.show(ui, id, "Find in this chat", found, focus)
            })
            .inner;
        ui.add_space(4.);
        if closed {
            self.chat_find = None;
            self.focus_prompt = true;
            return;
        }
        let step = std::mem::take(&mut find.bar.step);
        if find.bar.edited {
            find.search(session, history);
            find.current = None;
        } else if step == 0 {
            return;
        }
        let count = find.hits.len() as i32;
        let next = match at(find) {
            Some(n) => n as i32 + step,
            None => step.min(0),
        };
        find.current = (count > 0).then(|| find.hits[next.rem_euclid(count) as usize]);
        self.stacks.jump = find.current.or(self.stacks.jump);
        ui.ctx().request_repaint();
    }
}
