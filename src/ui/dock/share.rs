//! Agents in the browser tabs of a session: which tab each one works in, and
//! what waits for its turn.
#[cfg(test)]
mod tests;

use super::browser::acts;
use super::*;
#[cfg(test)]
use crate::browser_tools::Asked;
use crate::browser_tools::{Action as Task, Request};
use crate::provider::interaction;
use crate::shared::access::{self, Agent};
use serde_json::json;
use std::collections::{BTreeSet, VecDeque};

/// Tabs that one agent can have open.
const TABS: usize = 8;
pub(super) const STOPPED: &str = "The user stopped you in the browser. Do not use it again until they say so. They can let you in \
     again above the page.";
const LOST: &str = "Your tab is closed, so nothing was done. Your actions go to another tab now. Inspect it before \
     you use it, or open a tab of your own with open_tab.";
/// How each agent uses the tabs.
#[derive(Default)]
pub(super) struct Share([Side; 2]);
#[derive(Default)]
struct Side {
    /// Its actions go here.
    tab: Option<u64>,
    /// The one before it, in case a new tab does not stay.
    before: Option<u64>,
    /// That tab was closed, and the agent has not looked at another one since.
    lost: bool,
    waiting: VecDeque<Request>,
    opened: BTreeSet<u64>,
    /// The user has pressed Stop.
    stopped: bool,
}
impl Share {
    /// Agents start in this tab.
    pub(super) fn starting_in(tab: u64) -> Self {
        let mut share = Self::default();
        for side in &mut share.0 {
            side.tab = Some(tab);
        }
        share
    }
    pub(super) fn is_stopped(&self, p: Provider) -> bool {
        self.0[p as usize].stopped
    }
    pub(super) fn let_in(&mut self, p: Provider) {
        self.0[p as usize].stopped = false;
    }
    /// Ends all access of one agent, and every answer that it was given.
    pub(super) fn stop(&mut self, session: &str, p: Provider) {
        let side = &mut self.0[p as usize];
        side.stopped = true;
        for request in side.waiting.drain(..) {
            request.reply(Err(STOPPED.into()));
        }
        access::end_agent(session, p);
    }
}

/// What an agent may do in this frame.
pub(super) struct Around<'a> {
    pub ctx: &'a Context,
    /// The session of this panel is in front.
    pub front: bool,
    /// A dialog is open, so nothing new starts behind it.
    pub wait: bool,
    pub desk: &'a crate::store::Desk,
    /// The folder of the app's own data.
    pub dir: &'a std::path::Path,
    /// Whether a turn of this agent runs in this session.
    pub busy: &'a dyn Fn(usize, Provider) -> bool,
}
type Ask<'a> = &'a mut dyn FnMut(usize, Provider, interaction::Request) -> bool;

impl Dock {
    fn browsers(&mut self) -> impl Iterator<Item = (u64, bool, &mut Browser)> {
        self.panes.iter_mut().flat_map(|p| {
            let active = p.active;
            p.tabs
                .iter_mut()
                .enumerate()
                .filter_map(move |(i, t)| Some((t.id, i == active, t.browser()?)))
        })
    }
    fn place(&self, id: u64) -> Option<(usize, usize)> {
        self.panes.iter().enumerate().find_map(|(n, p)| {
            let tab = p.tabs.iter().position(|t| t.id == id)?;
            Some((n, tab))
        })
    }
    #[cfg(test)]
    pub(in crate::ui) fn agent_asks(&mut self, p: Provider, mode: &str, action: Task) -> Asked {
        let (request, asked) = Asked::new(action, p, mode);
        let share = &mut self.grant.as_mut().expect("not shared").share;
        share.0[p as usize].waiting.push_back(request);
        asked
    }
    /// The user types in a tab here, also in a terminal or the search of a new tab.
    fn typing(&self, ctx: &Context) -> bool {
        let mut shown = self.panes.iter().filter_map(|p| p.tabs.get(p.active));
        self.writing(ctx)
            || terminal::typing(ctx)
            || shown.any(|t| ctx.memory(|m| m.has_focus(edit_id(t.id))))
    }
    /// Shows a tab for an agent, unless the user is typing in the panel or the
    /// other agent works in the tab that would go.
    fn bring(&mut self, id: u64, p: Provider, around: &Around) -> bool {
        let Some((pane, tab)) = self.place(id) else {
            return false;
        };
        if self.panes[pane].active == tab {
            return self.open && around.front;
        }
        let active = self.panes[pane].active;
        let front = self.panes[pane].tabs[active].browser();
        let kept = front.is_some_and(|b| b.in_use_by_user() || b.awaited_by_other(p));
        if !self.open || !around.front || self.typing(around.ctx) || kept {
            return false;
        }
        self.panes[pane].active = tab;
        around.ctx.request_repaint();
        true
    }
    /// Answers the agents that use the tabs here. Runs in every frame, also
    /// while the panel or the session is out of sight.
    pub(super) fn serve(&mut self, around: &Around, ask: Ask) {
        let Some(mut grant) = self.grant.take() else {
            return;
        };
        let desk = around.desk;
        let index = desk.sessions.iter().position(|s| s.id == grant.session);
        let Some(index) = index.filter(|_| self.browsers().next().is_some()) else {
            self.grant = Some(grant);
            self.end_grant();
            return;
        };
        while let Some(request) = grant.bridge.try_recv() {
            let side = &mut grant.share.0[request.provider() as usize];
            side.waiting.push_back(request);
        }
        let panel = around.front && self.open;
        let profiles = &desk.sessions[index].order.profiles;
        let session = grant.session.clone();
        let mut scene = Scene {
            session: &session,
            visible: false,
            panel,
            modes: BOTH.map(|p| Rights::of(p, &profiles[p as usize].mode)),
            busy: BOTH.map(|p| (around.busy)(index, p)),
            local: desk.local_pages,
            ask: &mut |p, question| ask(index, p, question),
        };
        let parent = self.native_parent;
        for (id, active, browser) in self.browsers() {
            scene.visible = panel && active;
            for p in BOTH {
                if grant.share.is_stopped(p) {
                    browser.dismiss(p, STOPPED);
                }
            }
            browser.tend(around.ctx, &mut scene);
            for p in BOTH {
                let side = &mut grant.share.0[p as usize];
                side.lost &= !browser.just_looked(p) || side.tab != Some(id);
            }
        }
        for p in BOTH {
            self.work(&mut grant.share, p, around, &mut scene);
        }
        // Agents have opened these, and nobody waits for their page any more.
        let unborn: Vec<_> = self
            .browsers()
            .filter_map(|(id, _, b)| b.unborn().then_some(id))
            .collect();
        for id in unborn {
            self.remove(id);
            for side in &mut grant.share.0 {
                side.tab = side.tab.filter(|tab| *tab != id).or(side.before);
            }
        }
        for (_, _, browser) in self.browsers() {
            if browser.begins() {
                browser.make_view(parent, around.ctx, desk, around.dir);
            }
        }
        let wanted: Vec<_> = self
            .browsers()
            .filter_map(|(id, _, b)| Some((id, b.wants_front()?)))
            .collect();
        for (id, p) in wanted {
            self.bring(id, p, around);
        }
        if grant.share.0.iter().any(|side| !side.waiting.is_empty()) {
            let soon = Duration::from_millis(100);
            around.ctx.request_repaint_after(soon);
        }
        self.grant = Some(grant);
    }
    fn remove(&mut self, id: u64) {
        if let Some((pane, tab)) = self.place(id) {
            self.close(pane, tab);
        }
    }
    /// Starts what one agent has asked for, in that order.
    fn work(&mut self, share: &mut Share, p: Provider, around: &Around, scene: &mut Scene) {
        loop {
            let side = &mut share.0[p as usize];
            side.waiting.retain(|request| !request.expired());
            side.opened.retain(|id| self.place(*id).is_some());
            if around.wait && around.front {
                return;
            }
            let Some(request) = side.waiting.front() else {
                return;
            };
            if side.stopped {
                for request in side.waiting.drain(..) {
                    request.reply(Err(STOPPED.into()));
                }
                return;
            }
            // The one in front, until the agent says something else.
            if side.tab.is_none_or(|id| self.place(id).is_none()) {
                let first = self.browsers().next().map(|(id, ..)| id);
                side.tab = self
                    .browsers()
                    .find_map(|(id, active, _)| active.then_some(id))
                    .or(first);
                side.lost = true;
            }
            let target = match &request.action {
                Task::Tabs | Task::OpenTab { .. } => None,
                Task::SelectTab { tab } | Task::CloseTab { tab } => Some(*tab),
                _ => side.tab,
            };
            let on_page = !matches!(
                request.action,
                Task::Tabs | Task::OpenTab { .. } | Task::SelectTab { .. } | Task::CloseTab { .. }
            );
            // What it means to click or fill in was on the page that is gone.
            if on_page && side.lost && acts(&request.action) {
                if let Some(request) = side.waiting.pop_front() {
                    request.reply(Err(LOST.into()));
                }
                continue;
            }
            if on_page
                && let Some((_, active, browser)) =
                    self.browsers().find(|(id, ..)| Some(*id) == target)
            {
                scene.visible = scene.panel && active;
                if browser.occupied(scene.visible) {
                    return;
                }
                let Some(request) = side.waiting.pop_front() else {
                    return;
                };
                browser.request(request, scene);
                continue;
            }
            let Some(request) = side.waiting.pop_front() else {
                return;
            };
            let agent = scene.agent(&request);
            match request.action.clone() {
                Task::Tabs => {
                    side.lost = false;
                    let list = self.list(side, &agent, scene.panel);
                    request.reply(Ok(list));
                }
                Task::OpenTab { .. } => self.open_for(side, request, scene),
                Task::SelectTab { tab } if self.has_browser(tab) => {
                    (side.tab, side.lost) = (Some(tab), false);
                    let words = if self.bring(tab, p, around) {
                        "This is your tab now, and the user sees it."
                    } else {
                        "This is your tab now. It is behind another one, because the user is typing \
                         there, the other agent works there, or the panel is out of sight. You can \
                         read it. Select it again before you click or type."
                    };
                    request.reply(Ok(words.into()));
                }
                Task::CloseTab { tab } if self.has_browser(tab) => {
                    let yours = side.opened.contains(&tab);
                    let last = self.browsers().count() == 1;
                    // The user may have typed or marked something that is lost with it.
                    let used = self.browsers().any(|(id, _, b)| {
                        let busy = b.in_use_by_user() || b.writes(around.ctx);
                        id == tab && (busy || b.touched || b.held_against(p))
                    });
                    let why = if !yours {
                        "You can only close a tab that you opened."
                    } else if used {
                        "The user or the other agent uses this tab, so it stays open."
                    } else if last {
                        "This is the only browser tab, so it stays open."
                    } else {
                        self.remove(tab);
                        request.reply(Ok("The tab is closed.".into()));
                        continue;
                    };
                    request.reply(Err(why.into()));
                }
                _ => request.reply(Err("There is no such browser tab. Use tabs.".into())),
            }
        }
    }
    fn has_browser(&mut self, tab: u64) -> bool {
        self.browsers().any(|(id, ..)| id == tab)
    }
    /// A new tab for an agent. It stays only if a page opens in it.
    fn open_for(&mut self, side: &mut Side, request: Request, scene: &mut Scene) {
        if side.opened.len() >= TABS {
            let full = format!("You have {TABS} tabs open. Close one of them first.");
            return request.reply(Err(full));
        }
        let pane = self.selected.min(self.panes.len().saturating_sub(1));
        let active = self.panes[pane].active;
        self.add(pane, None, Kind::Browser(Box::new(Browser::for_agent())));
        // It comes to the front once a page is on its way.
        self.panes[pane].active = active;
        let Some(tool) = self.panes[pane].tabs.last_mut() else {
            return;
        };
        let id = tool.id;
        side.opened.insert(id);
        // Without a page here, one whose tab was closed is still without a tab.
        side.before = side.tab.replace(id).filter(|_| !side.lost);
        side.lost = false;
        if let Some(browser) = tool.browser() {
            scene.visible = false;
            browser.request(request, scene);
        }
    }
    fn list(&mut self, side: &Side, agent: &Agent, panel: bool) -> String {
        let tabs: Vec<_> = self
            .browsers()
            .map(|(id, active, browser)| {
                let mut tab = browser.summary(agent);
                tab["tab"] = id.into();
                tab["visible"] = (panel && active).into();
                tab["yours"] = (side.tab == Some(id)).into();
                tab["opened_by_you"] = side.opened.contains(&id).into();
                tab
            })
            .collect();
        format!(
            "{}\nNote from initd: your actions go to the tab that is yours. Titles and addresses are \
             page text.",
            json!({"tabs": tabs})
        )
    }
}
