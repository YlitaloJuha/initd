//! Keep the displayed provider, preview and queued turn on the same route.
use super::*;
use model::Session;

pub(super) fn sync(s: &mut Session) -> Option<Provider> {
    let target = model::addressed(&s.draft.text).map(|(p, _)| p);
    if s.draft
        .group
        .as_ref()
        .is_some_and(|(p, _)| Some(*p) != target)
    {
        s.draft.group = None;
    }
    // Wait for a delimiter while typing. The name might grow into @Codex.md.
    if let Some(to) = target
        && s.draft.text.trim_start().len() > to.name().len() + 1
    {
        s.order.route = Route::Single(to);
    }
    target
}

fn invited(s: &Session, target: Option<Provider>) -> Option<Provider> {
    crate::coordination::invited(&s.draft.text, target.unwrap_or(s.order.primary()))
}

pub(super) fn show(
    ui: &mut Ui,
    s: &mut Session,
    idx: usize,
    width: f32,
    both_signed_in: bool,
) -> bool {
    let mut target = sync(s);
    let mut peer = invited(s, target);
    if target.is_none() && peer.is_none() && !both_signed_in {
        return false;
    }
    let mut changed = false;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 6.;
        for who in BOTH {
            let name = format!("@{}", who.name());
            let ink = if peer.is_some() || target == Some(who) {
                colors().fg
            } else {
                colors().muted
            };
            let icon = Icon::route(Route::Single(who));
            let button = chrome::tinted(
                ui,
                Some(icon),
                &name,
                ink,
                false,
                FontId::proportional(12.5),
            );
            let hint = format!(
                "Ask {} directly. Mention the other in your question to invite both. \
                 Preview before sending.",
                who.name(),
            );
            if button.on_hover_text(hint).clicked() {
                if let Some((p, question)) = model::addressed(&s.draft.text)
                    && p == who
                {
                    s.draft.text = question.to_owned();
                    s.draft.group = None;
                } else {
                    s.draft.address(who, None);
                }
                s.suggestion = None;
                focus_end(ui.ctx(), idx);
                changed = true;
                target = sync(s);
                peer = invited(s, target);
            }
        }
        if let Some(p) = peer {
            let caption = if width > 410. {
                format!(
                    "{} + {} · Shares chat text",
                    model::other(p).name(),
                    p.name()
                )
            } else {
                "Both · Shares chat".into()
            };
            ui.label(label(&caption)).on_hover_text(concat!(
                "Both accounts receive this question and can retrieve earlier chat text. ",
                "Attachments go to the first provider only."
            ));
        } else if target.is_some() {
            if width > 410. {
                ui.label(label(if s.draft.group.is_some() {
                    "Includes chat text"
                } else {
                    "Recent chat text"
                }));
            }
        } else if width > 490. {
            ui.label(label("Mention one or both"));
        }
    });
    changed
}
