//! Tell someone who works in another app that a chat finished or needs them.
use super::*;

pub(super) struct Activity {
    working: bool,
    background: bool,
    asked: [Option<u64>; 2],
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
            Activity {
                working: self.jobs.get(&i).is_some_and(busy)
                    || !(s.queue.is_empty() || s.paused || s.staged || s.interrupted),
                background: BOTH
                    .iter()
                    .any(|p| self.background_jobs.get(&(i, *p)).is_some_and(busy)),
                // Request numbers only grow while a provider process lives.
                asked: BOTH.map(|p| {
                    self.session_jobs(i)
                        .filter_map(|job| job.sides[p as usize].requests.back())
                        .map(|request| request.id)
                        .max()
                }),
            }
        };
        self.desk.sessions.iter().enumerate().map(chat).collect()
    }

    pub(super) fn alert(&mut self, ctx: &Context, before: &[Activity]) {
        let focused = ctx.input(|i| i.focused);
        let mut alert = false;
        for (i, (was, now)) in before.iter().zip(self.activity()).enumerate() {
            let front = i == self.desk.active;
            let s = &mut self.desk.sessions[i];
            // Background agents are over a little after their last report, or
            // without one. Only news since the last alert is worth another.
            let settled = was.background && !now.background && s.history.len() > s.told;
            let finished = !now.working && (was.working || settled);
            if finished || (front && focused) {
                s.told = s.history.len();
            }
            if front {
                s.unread = None;
            } else if finished {
                // Agents may still report after a turn that failed.
                let failed = s.history.last().is_some_and(|e| e.failed);
                s.unread = Some(failed || s.unread == Some(true));
            }
            alert |= finished || (0..2).any(|p| now.asked[p] > was.asked[p]);
        }
        if alert && !focused && self.desk.appearance.alerts {
            ctx.send_viewport_cmd(egui::ViewportCommand::RequestUserAttention(
                egui::UserAttentionType::Informational,
            ));
        }
    }
}
