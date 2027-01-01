//! The running turn and its expandable activity line.
use super::*;

/// A turn left waiting for background agents stays in the agent list.
pub(in crate::ui) fn turn_line(job: &Job) -> Option<Provider> {
    let p = job.route.provider();
    (!job.sides[p as usize].finished && !job.background()).then_some(p)
}

fn activity_id(idx: usize) -> egui::Id {
    egui::Id::new(("turn activity", idx))
}

pub(in crate::ui) fn activity_expanded(ctx: &Context, idx: usize) -> bool {
    ctx.data(|d| d.get_temp(activity_id(idx)).unwrap_or(true))
}

pub(in crate::ui) fn reset_activity(ctx: &Context, idx: usize) {
    ctx.data_mut(|d| d.remove::<bool>(activity_id(idx)));
}

// One compact control immediately above Stop. Keep elapsed time and errors
// visible even when the current step is too long to fit the chat.
pub(super) fn turn_status(
    ui: &mut Ui,
    idx: usize,
    job: &Job,
    route: Route,
    prefs: crate::store::Appearance,
) {
    let p = job.route.provider();
    let live = &job.sides[p as usize];
    let waiting = !live.requests.is_empty();
    let (pulse, stalled) = if waiting {
        Default::default()
    } else {
        super::transcript::pulse(job, live)
    };
    let peer = format!("Waiting for {}", model::other(p).name());
    let status = if job.stopping() {
        "Stopping…"
    } else if waiting {
        "Waiting for you"
    } else if job.waiting_on_peer() {
        &peer
    } else if stalled {
        "No recent activity"
    } else if let Some(step) = live.steps.iter().rfind(|s| s.open()) {
        step.title()
    } else if live.activity.is_empty() {
        "Preparing…"
    } else {
        live.activity.as_str()
    };
    let working = !waiting && !stalled && !job.stopping();
    // What holds the turn up, such as "Claude is retrying", comes before the list.
    let held = ["Waiting", "Compacting", p.name()];
    let held = !working || held.iter().any(|s| status.starts_with(s));
    let todo = super::transcript::todos::progress(&live.todos).filter(|_| !held);
    let doing = todo.as_deref().unwrap_or(status);
    // A queued turn can run on a different provider from the next draft.
    let text = if route != job.route && !doing.starts_with(p.name()) {
        format!("{} · {doing}", p.name())
    } else {
        doing.to_owned()
    };
    let size = f32::from(prefs.chat_size);
    let ink = if waiting || stalled {
        colors().warn
    } else {
        colors().fg
    };
    let font = FontId::proportional(size);
    let meta = FontId::proportional(12.);
    let failures = live.steps.iter().filter(|s| s.failed).count();
    let elapsed = if stalled && let Some(last) = live.heard {
        model::span(last.elapsed().as_secs())
    } else {
        model::span(job.elapsed().as_secs())
    };
    let time = ui
        .painter()
        .layout_no_wrap(elapsed, meta.clone(), colors().muted);
    let error = (failures != 0).then(|| {
        ui.painter()
            .layout_no_wrap(format!("{failures} failed"), meta, colors().red)
    });
    let toggle = !waiting && !(live.steps.is_empty() && live.todos.is_empty());
    let expanded = activity_expanded(ui.ctx(), idx);
    let icon = if expanded { Icon::Down } else { Icon::Right };
    let trailing = time.size().x
        + 9.
        + error.as_ref().map_or(0., |e| e.size().x + 8.)
        + if toggle { 20. } else { 6. };
    let width = ui
        .painter()
        .layout_no_wrap(text.clone(), font.clone(), ink)
        .size()
        .x;
    // Keep space for the live step list on short windows.
    let typing =
        ui.ctx().content_rect().height() >= 620. && ui.available_width() >= trailing + 160.;
    let sign = working.then(|| Sign::of(job)).flatten();
    let place = if typing { 56. } else { size + 13. };
    // The place of the sign stays, so that the words do not move when it goes.
    let inset = place + dots::SIZE + 7.;
    let height = if typing { 48. } else { (size + 12.).max(28.) };
    let width = (inset + width.ceil() + trailing).min(ui.available_width());
    let sense = if toggle {
        egui::Sense::click()
    } else {
        egui::Sense::hover()
    };
    let (row, response) = ui.allocate_exact_size(vec2(width, height), sense);
    let paint = ui.painter();
    if toggle {
        choice_background(ui, row, &response, false, Color32::TRANSPARENT);
    }
    if typing {
        let rect = egui::Rect::from_center_size(row.left_center() + vec2(26., 0.), vec2(48., 48.));
        let pose = if working {
            mascot::Pose::Code
        } else {
            mascot::Pose::Idle
        };
        pose.still(ui, rect);
    } else {
        let flick = if waiting || stalled {
            Flick::Waiting
        } else {
            Flick::Working
        };
        flick.draw(paint, row.left_center() + vec2(5. + size * 0.5, 0.), 16.);
    }
    // Flick sits still beside the dots. One sign that moves is enough.
    let at = row.left_center() + vec2(place + dots::SIZE * 0.5, 0.);
    if let Some(sign) = sign {
        dots::paint(paint, at, dots::SIZE, sign);
    } else {
        let ink = if waiting || stalled {
            colors().warn
        } else {
            colors().good
        };
        paint.circle_filled(at, size * 0.22, ink);
    }
    let mut line = row;
    line.min.x += inset;
    line.max.x -= trailing;
    chrome::line(paint, line, &text, font, ink);
    let mut at = line.right_center() + vec2(9., 0.);
    paint.galley(
        at - vec2(0., time.size().y * 0.5),
        time.clone(),
        colors().muted,
    );
    at.x += time.size().x + 8.;
    if let Some(error) = error {
        paint.galley(at - vec2(0., error.size().y * 0.5), error, colors().red);
    }
    let hint = format!("{} · {status}\n{pulse}", p.name());
    if toggle {
        icon.draw(
            paint,
            row.right_center() - vec2(9., 0.),
            12.,
            colors().muted,
        );
        let verb = if expanded { "Hide" } else { "Show" };
        let count = if live.steps.is_empty() {
            "task list".into()
        } else {
            model::count(live.steps.len(), "step")
        };
        if art::named(response, &format!("{verb} {count}\n{}", hint.trim_end())).clicked() {
            ui.data_mut(|d| d.insert_temp(activity_id(idx), !expanded));
            ui.ctx().request_repaint();
        }
    } else {
        response.on_hover_text(hint.trim_end());
    }
    ui.ctx().request_repaint_after(Duration::from_secs(1));
}

// An explicit insertion (Reply, Ask or a file reference) should leave the
// next keystroke after the inserted text. Ordinary tab switches preserve the
// user's cursor and selection instead.
