//! Who uses a tab, and the bar that tells the user where an agent is.
use super::super::share::STOPPED;
use super::*;

/// How long an agent keeps a tab after its last action.
const HOLD: Duration = Duration::from_secs(60);
/// How long a page that opens can come from what an agent did last.
const SOON: Duration = Duration::from_secs(10);
pub(super) const TAKEN: &str = "The user has taken over this tab, so nothing was done. Wait until they give it back. You can \
     still read it.";

const UNKNOWN: &str = "You have not looked at the page in this tab yet, or it is another one since, so nothing was done. \
     Inspect it before you use it, or open a tab of your own with open_tab.";

/// An agent that uses a tab.
pub(in crate::ui::dock) struct Hold {
    pub provider: Provider,
    /// It has changed something, so the other agent may only read.
    pub acts: bool,
    pub at: Instant,
    /// What it did last, in the words of the bar.
    pub did: String,
}
impl Hold {
    /// The page picks its own words for a control.
    fn on(label: &str, done: &str, then: &str) -> String {
        let label = outgoing(label, 60);
        let label: Vec<_> = label.split_whitespace().collect();
        let label = interaction::visible(&label.join(" "), &[]);
        if label.is_empty() {
            done.to_owned()
        } else {
            format!("{done}{then} “{}”", chrome::short(&label, 40))
        }
    }
    pub(in crate::ui::dock) fn words(action: &Task, label: &str) -> String {
        let on = |done, then| Self::on(label, done, then);
        match action {
            Task::Inspect => "Read the page".into(),
            Task::Screenshot => "Took a picture".into(),
            Task::Navigate { .. } | Task::OpenTab { .. } => "Opened this page".into(),
            Task::Click { .. } => on("Clicked", ""),
            Task::Type { .. } => on("Typed", " in"),
            Task::Scroll { .. } => "Scrolled".into(),
            Task::AnswerDialog { .. } => "Answered a dialog".into(),
            Task::Tabs | Task::SelectTab { .. } | Task::CloseTab { .. } => String::new(),
        }
    }
    /// When it ends without another action, or `None` if it has ended.
    pub(in crate::ui::dock) fn left(&self) -> Option<Duration> {
        HOLD.checked_sub(self.at.elapsed())
    }
}

/// What an agent knows of the page in a tab. A selector says nothing about
/// another page, so it clicks, types and scrolls only on one that it knows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Knows {
    Nothing,
    /// It has sent the tab to a page that is not there yet.
    Next,
    /// It has looked at the page.
    Page,
    /// It has opened the page or used it since then, so what opens soon after
    /// is its own doing.
    Used(Instant),
    /// One of these two, but the user or the other agent has used the tab since. The
    /// next page comes from them.
    Until,
}
impl Knows {
    pub(super) fn on_another_page(self) -> Self {
        if self == Self::Until {
            Self::Nothing
        } else {
            self
        }
    }
    /// `same` is a page that loads itself again.
    pub(super) fn opened(self, same: bool) -> Self {
        match self {
            Self::Next => Self::Used(Instant::now()),
            // The page went there by itself.
            Self::Page if !same => Self::Nothing,
            Self::Used(at) if !same && at.elapsed() > SOON => Self::Nothing,
            _ => self,
        }
    }
    /// Nothing is on its way any more. The address can have failed, the user can
    /// have stayed, or it was a place in the page.
    pub(super) fn over(self) -> Self {
        if self == Self::Next {
            Self::Nothing
        } else {
            self
        }
    }
    pub(super) fn on_the_way(self) -> Self {
        match self {
            Self::Page | Self::Used(_) => self.used(),
            _ => Self::Next,
        }
    }
    fn used(self) -> Self {
        match self {
            Self::Page | Self::Used(_) => Self::Used(Instant::now()),
            _ => self,
        }
    }
    fn used_by_others(self) -> Self {
        match self {
            Self::Page | Self::Used(_) | Self::Until => Self::Until,
            Self::Next | Self::Nothing => Self::Nothing,
        }
    }
}

/// Whether an action changes something, and not only looks.
pub(in crate::ui::dock) fn acts(action: &Task) -> bool {
    !matches!(action, Task::Inspect | Task::Screenshot | Task::Tabs)
}

impl Browser {
    /// As if what agents did here last was some time ago.
    #[cfg(test)]
    pub(in crate::ui::dock) fn long_ago(&mut self) {
        for knows in &mut self.knows {
            if let Knows::Used(at) = knows {
                *at -= SOON * 2;
            }
        }
    }
    pub(in crate::ui::dock) fn for_agent() -> Self {
        Self {
            focus: false,
            fresh: true,
            ..Self::new(String::new())
        }
    }
    /// What an agent hears of a tab without any question.
    pub(in crate::ui::dock) fn summary(&self, agent: &Agent) -> Value {
        let mut tab = json!({});
        if self.held_against(agent.provider) {
            tab["used_by"] = "the other agent".into();
        }
        if self.paused {
            tab["used_by"] = "the user".into();
        }
        let page = self.on_show();
        if page.is_empty() {
            tab["empty"] = true.into();
            return tab;
        }
        if self.may_touch().is_err_and(|r| r != Refusal::Unknown) {
            tab["closed"] = true.into();
        } else if agent.decide(Need::Read, page, false) == Verdict::Allow {
            // Without the part that can carry data.
            let address = Url::parse(page).map(|mut url| {
                url.set_query(None);
                url.set_fragment(None);
                url.to_string()
            });
            tab["title"] = outgoing(&self.title, 256).into();
            tab["url"] = outgoing(&address.unwrap_or_default(), 4096).into();
            tab["loading"] = self.loading.into();
            let asks = self.blocking();
            tab["dialog"] = asks
                .is_some_and(|open| agent.may_follow(page, &open.dialog.from))
                .into();
        } else {
            tab["access"] = "The user is asked when you read it.".into();
        }
        tab
    }
    /// Whether the other agent works here.
    pub(in crate::ui::dock) fn held_against(&self, p: Provider) -> bool {
        self.hold
            .as_ref()
            .is_some_and(|h| h.acts && h.provider != p)
    }
    /// The other agent does something here, or asks the user whether it may.
    pub(in crate::ui::dock) fn awaited_by_other(&self, p: Provider) -> bool {
        let asks = self.asking.as_ref().map(|a| &a.request);
        let runs = self.running.as_ref().map(|r| &r.request);
        let others = |r: &Request| r.provider() != p && acts(&r.action);
        self.held_against(p) || asks.or(runs).is_some_and(others)
    }
    pub(in crate::ui::dock) fn held_by(&self) -> Option<Provider> {
        self.hold.as_ref().map(|h| h.provider)
    }
    /// Another action has to wait until this one is over.
    pub(in crate::ui::dock) fn occupied(&self, visible: bool) -> bool {
        // Browser settings cover the page.
        self.asking.is_some() || self.running.is_some() || visible && self.settings_open
    }
    /// Opened for an agent that has got no page for it.
    pub(in crate::ui::dock) fn unborn(&self) -> bool {
        self.fresh && self.asking.is_none() && self.running.is_none()
    }
    /// A page waits for the view of this tab.
    pub(in crate::ui::dock) fn begins(&self) -> bool {
        self.first.is_some() && self.view.is_none() && self.error.is_empty()
    }
    pub(in crate::ui::dock) fn wants_front(&mut self) -> Option<Provider> {
        self.comes.take()
    }
    /// The user is typing in the page or marks a part of it.
    pub(in crate::ui::dock) fn in_use_by_user(&self) -> bool {
        self.annotation.is_some()
            || self.capture.is_some()
            || self.view.as_ref().is_some_and(WebView::typing)
    }
    /// Why this agent may not act here now.
    pub(in crate::ui::dock) fn not_yours(&self, p: Provider) -> Option<String> {
        if self.paused {
            return Some(TAKEN.into());
        }
        let other = self.hold.as_ref().filter(|h| h.acts && h.provider != p)?;
        Some(format!(
            "{} is using this tab, so nothing was done. Open a tab of your own with open_tab. You can \
             still read this one.",
            other.provider.name()
        ))
    }
    /// The agent has seen the page as it is now.
    pub(super) fn learns(&mut self, p: Provider) {
        self.knows[p as usize] = Knows::Page;
        self.known_at.clone_from(&self.source);
        // The next page can be one of the user.
        if let Some(view) = &self.view {
            view.tell_use();
        }
    }
    /// Whether this agent has got the page, or what it asks, since the last call.
    pub(in crate::ui::dock) fn just_looked(&mut self, p: Provider) -> bool {
        std::mem::take(&mut self.looked[p as usize])
    }
    /// Why this agent may not use the page now.
    pub(super) fn not_known(&self, p: Provider) -> Option<String> {
        matches!(self.knows[p as usize], Knows::Nothing | Knows::Next).then(|| UNKNOWN.to_owned())
    }
    /// The user, or else this agent, does something here.
    pub(super) fn used_by(&mut self, agent: Option<Provider>) {
        for p in BOTH.into_iter().filter(|p| Some(*p) != agent) {
            self.knows[p as usize] = self.knows[p as usize].used_by_others();
        }
    }
    /// An agent does something here now.
    pub(in crate::ui::dock) fn takes(&mut self, p: Provider, action: &Task, label: &str) {
        if !acts(action) && self.held_against(p) {
            return;
        }
        if acts(action) {
            self.used_by(Some(p));
        }
        if acts(action) && !matches!(action, Task::Scroll { .. }) {
            self.knows[p as usize] = self.knows[p as usize].used();
        }
        let acted = self
            .hold
            .as_ref()
            .is_some_and(|h| h.acts && h.provider == p);
        self.holds(p, acts(action) || acted, Hold::words(action, label));
    }
    fn holds(&mut self, provider: Provider, acts: bool, did: String) {
        self.hold = Some(Hold {
            provider,
            acts,
            at: Instant::now(),
            did,
        });
        if let Some(view) = &self.view {
            view.tell_use();
        }
    }
    /// The hold ends with the turn, or some time after the last action. A tab
    /// that the user took stays theirs until they give it back.
    pub(in crate::ui::dock) fn keep_hold(&mut self, ctx: &Context, busy: [bool; 2]) {
        let Some(hold) = &self.hold else { return };
        let works = self.running.is_some() || self.asking.is_some();
        let over = !busy[hold.provider as usize];
        match hold.left() {
            None if !works && !self.paused => self.let_go(),
            _ if over && !works => self.let_go(),
            Some(left) if !self.paused => ctx.request_repaint_after(left),
            _ => {}
        }
    }
    pub(in crate::ui::dock) fn let_go(&mut self) {
        self.hold = None;
        self.paused = false;
        self.pointer = None;
    }
    /// Whether the pointer goes to the control first.
    pub(super) fn goes_there(&self, run: &Running) -> bool {
        #[cfg(test)]
        let can = self.points;
        #[cfg(not(test))]
        let can = native::CURSOR && self.view.is_some();
        let control = matches!(run.request.action, Task::Click { .. } | Task::Type { .. });
        can && control && !run.aimed && self.seen
    }
    /// The page said where the control is.
    pub(super) fn point(&mut self, ctx: &Context, data: &Value) {
        let Some(run) = &mut self.running else { return };
        run.step = Step::Glide;
        let p = run.agent.provider;
        let label = data["label"].as_str().unwrap_or_default();
        let label = label.split(" · ").next().unwrap_or_default();
        let did = Hold::on(label, "Pointing", " at");
        // The page says where, so it can be anything.
        let part = |n: usize| data["at"][n].as_f64().unwrap_or(0.5).clamp(0., 1.) as f32;
        let to = egui::pos2(part(0), part(1));
        self.holds(p, true, did);
        if self.pointer.as_ref().is_none_or(|(of, _)| *of != p) {
            self.pointer = Some((p, Glide::new()));
        }
        if let Some((_, glide)) = &mut self.pointer {
            glide.go(ctx, to);
        }
    }
    /// The pointer for this frame. Only the one that holds the tab has one.
    pub(super) fn points_at(&mut self, ctx: &Context) -> Option<native::Pointer> {
        let holder = self.held_by().filter(|_| !self.paused);
        let (p, glide) = self.pointer.as_mut().filter(|(p, _)| Some(*p) == holder)?;
        let (at, ring) = glide.show(ctx);
        let [r, g, b, _] = Icon::route(Route::Single(*p)).1.to_array();
        Some(native::Pointer {
            at: at.into(),
            ink: [r, g, b],
            name: p.name(),
            ring,
        })
    }
    /// The user works here now, and the agent waits.
    pub(in crate::ui::dock) fn take_over(&mut self) {
        self.touched = true;
        self.used_by(None);
        if self.hold.is_none() {
            return;
        }
        self.paused = true;
        self.pointer = None;
        self.refuse_all(TAKEN);
        self.lead_ends();
    }
    /// One agent gets nothing more here.
    pub(in crate::ui::dock) fn dismiss(&mut self, p: Provider, why: &str) {
        if let Some(asking) = self.asking.take_if(|a| a.agent.provider == p) {
            asking.request.reply(Err(why.into()));
        }
        if let Some(run) = self.running.take_if(|r| r.agent.provider == p) {
            self.keyboard_back();
            run.request.reply(Err(why.into()));
        }
        if self.held_by() == Some(p) {
            self.let_go();
            self.lead_ends();
        }
    }
    /// Which site this is, who uses it and what they did last. It has the same
    /// height whether an agent is there or not, so that the page stays where it is.
    pub(in crate::ui::dock) fn bar(&mut self, ui: &mut Ui, app: &mut App, grant: &mut Grant) {
        let c = colors();
        let wide = ui.available_width() >= 560.;
        let site = match site(self.on_show()) {
            site if site.is_empty() => "New tab".into(),
            site => site,
        };
        let asks = self.asking.as_ref().map(|a| a.agent.provider);
        let who = asks.or(self.held_by());
        let stopped = BOTH.into_iter().find(|p| grant.share.is_stopped(*p));
        let (words, ink) = match (who, &self.hold) {
            (Some(p), _) if asks.is_some() => {
                (format!("{} · Waiting for your answer", p.name()), c.warn)
            }
            (Some(p), Some(_)) if self.paused => {
                (format!("You took over · {} waits", p.name()), c.warn)
            }
            (Some(p), Some(hold)) => (
                format!("{} is using this tab · {}", p.name(), hold.did),
                c.fg,
            ),
            _ => match stopped {
                Some(p) => (format!("You stopped {} here", p.name()), c.muted),
                None => (
                    "Shared with the main chat · Questions appear there".into(),
                    c.muted,
                ),
            },
        };
        let mark = |ui: &mut Ui| {
            let (r, _) = ui.allocate_exact_size(vec2(18., 24.), Sense::hover());
            let (icon, ink) = match who {
                Some(p) => Icon::route(Route::Single(p)),
                None => (Icon::Globe, c.muted),
            };
            icon.draw(ui.painter(), r.center(), 14., ink);
        };
        let name = |ui: &mut Ui| {
            let font = FontId::new(14., bold());
            let shown = ending(ui, site.clone(), &font, ui.available_width());
            let text = RichText::new(shown).font(font);
            ui.add(egui::Label::new(text).extend()).tip(&site);
        };
        let says = |ui: &mut Ui| {
            let text = egui::Label::new(label(&words).color(ink)).truncate();
            ui.add(text.show_tooltip_when_elided(false)).tip(&words);
        };
        ui.horizontal(|ui| {
            ui.set_height(26.);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                self.bar_buttons(ui, app, grant, who, stopped);
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    mark(ui);
                    if wide {
                        // The site keeps its room next to a long text.
                        ui.scope(|ui| {
                            ui.set_max_width(ui.available_width() * 0.45);
                            name(ui);
                        });
                        says(ui);
                    } else {
                        name(ui);
                    }
                });
            });
        });
        if !wide {
            says(ui);
        }
    }
    fn bar_buttons(
        &mut self,
        ui: &mut Ui,
        app: &mut App,
        grant: &mut Grant,
        who: Option<Provider>,
        stopped: Option<Provider>,
    ) {
        let Some(p) = who else {
            if let Some(p) = stopped {
                let again = format!("Let {} in again", p.name());
                if ui.button(again).clicked() {
                    grant.share.let_in(p);
                }
            }
            return;
        };
        let hint = format!("End all access of {} in this session", p.name());
        if ui.button("Stop").tip(hint).clicked() {
            grant.share.stop(&grant.session, p);
            self.dismiss(p, STOPPED);
        }
        if self.asking.is_some() {
            if ui.button("Show question").clicked() {
                app.hide_chat = false;
                app.focus_request = true;
            }
        } else if self.paused {
            let hint = format!("{} can go on in this tab", p.name());
            if ui.button("Give back").tip(hint).clicked() {
                self.paused = false;
                if let Some(view) = &self.view {
                    view.tell_use();
                }
            }
        } else if ui
            .button("Take over")
            .tip("The agent waits until you give the tab back")
            .clicked()
        {
            self.take_over();
        }
    }
}
