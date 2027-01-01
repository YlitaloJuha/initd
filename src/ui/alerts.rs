//! Tell someone who works in another app that a chat finished or needs them.
use super::{
    notices::{Kind, News, Target},
    *,
};

pub(super) struct Activity {
    working: bool,
    background: bool,
    // Whose turn it is, or whose agents work on after it.
    provider: Provider,
    asked: [Option<(u64, Kind)>; 2],
}

impl Activity {
    /// A request that waits for the user, the newest of each provider.
    fn asks(&self, p: Provider) -> Option<(Provider, Kind)> {
        self.asked[p as usize].map(|(_, kind)| (p, kind))
    }
}

impl App {
    /// What each chat is up to. The caller takes one just before `dispatch` and
    /// compares it after, so nothing the user did counts as news.
    pub(super) fn activity(&self) -> Vec<Activity> {
        let chat = |(i, s): (usize, &model::Session)| {
            // A stopping job is already over. Either the user pressed Stop, or it
            // follows a group chat partner whose failure is the news. Stopping one
            // of the two is the end of both.
            let stopped = self.session_jobs(i).any(|job| job.paired && job.stopping());
            let busy = |job: &Job| !(stopped || job.stopping());
            let turn = self.jobs.get(&i);
            let mut agents = BOTH
                .into_iter()
                .filter(|p| self.background_jobs.get(&(i, *p)).is_some_and(busy));
            let agents = agents.next();
            let order = s.queue.front().map_or(&s.order, |next| &next.order);
            Activity {
                working: turn.is_some_and(busy) || s.continues(),
                background: agents.is_some(),
                provider: turn
                    .map(|job| job.route.provider())
                    .or(agents)
                    .unwrap_or_else(|| order.primary()),
                // Request numbers only grow while a provider process lives.
                asked: BOTH.map(|p| {
                    self.session_jobs(i)
                        .filter_map(|job| job.sides[p as usize].requests.back())
                        .map(|request| {
                            let approval = request.questions.is_empty();
                            let kind = if approval {
                                Kind::Approval
                            } else {
                                Kind::Question
                            };
                            (request.id, kind)
                        })
                        .max_by_key(|(id, _)| *id)
                }),
            }
        };
        self.desk.sessions.iter().enumerate().map(chat).collect()
    }

    pub(super) fn alert(&mut self, ctx: &Context, before: &[Activity]) {
        let in_front = self.in_front(ctx);
        let mut alert = false;
        let mut working = false;
        for (i, (was, now)) in before.iter().zip(self.activity()).enumerate() {
            working |= now.working;
            let front = i == self.desk.active;
            let prefs = self.desk.appearance;
            let s = &mut self.desk.sessions[i];
            let in_view = front && in_front;
            // Background agents are over a little after their last report, or
            // without one. Only news since the last alert is worth another.
            let settled = was.background && !now.background && s.history.len() > s.told;
            let finished = !now.working && (was.working || settled);
            if finished || in_view {
                s.told = s.history.len();
            }
            // Agents may still report after a turn that failed.
            let failed = s.history.last().is_some_and(|e| e.failed);
            if front {
                s.unread = None;
            } else if finished {
                s.unread = Some(failed || s.unread == Some(true));
            }
            let mut news = vec![];
            if finished {
                let kind = if failed { Kind::Failed } else { Kind::Finished };
                news.push((was.provider, kind));
            }
            let id = |a: &Activity, p| a.asked[p as usize].map(|(id, _)| id);
            let asked = BOTH.into_iter().filter(|p| id(&now, *p) > id(was, *p));
            news.extend(asked.filter_map(|p| now.asks(p)));
            alert |= !news.is_empty();
            if news.is_empty() && self.notices.none() {
                continue;
            }
            let target = Target::Chat(s.id.clone());
            if in_view {
                self.notices.seen(&target);
                continue;
            }
            for (provider, kind) in news {
                let target = target.clone();
                let told = notices::wanted(&prefs, kind, in_front);
                let news = News {
                    target,
                    provider,
                    kind,
                };
                self.notices.add(news, told);
            }
            self.notices.waits(&target, |p| now.asks(p));
        }
        // The system asks for its permission when there is a reason to give it,
        // and someone to do so.
        if working && in_front && notices::on(&self.desk.appearance) {
            self.notices.ask();
        }
        let sessions = &self.desk.sessions;
        self.notices.flush(&self.desk.appearance, |target| {
            let Target::Chat(id) = target;
            let chat = sessions.iter().find(|s| s.id == *id)?;
            notices::short(&chat.title)
        });
        if alert && !in_front && self.desk.appearance.alerts {
            ctx.send_viewport_cmd(egui::ViewportCommand::RequestUserAttention(
                egui::UserAttentionType::Informational,
            ));
        }
    }
}
