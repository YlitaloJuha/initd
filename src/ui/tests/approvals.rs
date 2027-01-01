//! Which click is for a request in the chat that has only just come.
use super::*;
use egui::{Event, FullOutput, Pos2};
use provider::interaction::{Choice, Question, Request};

const SIZE: [u32; 2] = [790, 570];
const CLAUDE: Provider = Provider::Claude;
const CODEX: Provider = Provider::Codex;

fn approval(id: u64) -> Request {
    let mut ask = Request::questionnaire(vec![]);
    (ask.id, ask.action) = (id, "Allow once");
    ask
}

/// It needs a higher composer, which is then drawn twice in its first frame.
fn higher(id: u64) -> Request {
    let mut ask = approval(id);
    ask.note = Some("One more line.\nAnd another.".into());
    ask
}

fn question(id: u64) -> Request {
    let options = ["Red", "Blue"].map(|label| Choice {
        label: label.into(),
        description: String::new(),
        selected: false,
    });
    let mut ask = Request::questionnaire(vec![Question {
        key: "colour".into(),
        text: "Which colour?".into(),
        options: options.into(),
        multiple: false,
        freeform: false,
        other: String::new(),
    }]);
    ask.id = id;
    ask
}

fn after(app: &mut App, ctx: &Context, seconds: f64, events: Vec<Event>) -> FullOutput {
    frame(app, ctx, SIZE, ctx.input(|i| i.time) + seconds, events)
}
fn mouse(at: Pos2, pressed: bool) -> Vec<Event> {
    vec![Event::PointerMoved(at), primary(at, pressed)]
}

/// A screen reader presses the lowest button of that name.
fn reader(out: &FullOutput, name: &str) -> Event {
    use egui::accesskit::{Action, ActionRequest};
    let tree = out.platform_output.accesskit_update.as_ref().unwrap();
    let mut nodes: Vec<_> = tree.nodes.iter().collect();
    nodes.retain(|(_, node)| node.label() == Some(name));
    nodes.sort_by(|a, b| {
        a.1.bounds()
            .unwrap()
            .y0
            .total_cmp(&b.1.bounds().unwrap().y0)
    });
    Event::AccessKitActionRequest(ActionRequest {
        action: Action::Click,
        target: nodes.last().unwrap().0,
        data: None,
    })
}

/// A chat in which Claude, and Codex in the background, have asked a while ago.
fn asked(claude: Vec<Request>, codex: Vec<Request>) -> Result<(tempfile::TempDir, App, Context)> {
    let (dir, mut app, ctx) = app()?;
    running(
        &mut app,
        &ctx,
        CODEX,
        codex.into_iter().map(Signal::Ask).collect(),
        0,
    );
    let job = app.jobs.remove(&0).unwrap();
    app.background_jobs.insert((0, CODEX), job);
    running(
        &mut app,
        &ctx,
        CLAUDE,
        claude.into_iter().map(Signal::Ask).collect(),
        0,
    );
    settled(&mut app, &ctx, SIZE, 1.);
    settled(&mut app, &ctx, SIZE, 2.);
    Ok((dir, app, ctx))
}

fn requests(app: &mut App, p: Provider) -> &mut std::collections::VecDeque<Request> {
    let job = match p {
        Provider::Claude => app.jobs.get_mut(&0),
        Provider::Codex => app.background_jobs.get_mut(&(0, CODEX)),
    };
    &mut job.unwrap().sides[p as usize].requests
}

fn open_file(dir: &tempfile::TempDir, app: &mut App) -> Result<()> {
    let root = model::normalise(dir.path())?;
    let path = root.join("example.rs");
    std::fs::write(&path, "fn main() {}\n")?;
    app.desk.session_mut().folders = vec![root.clone()];
    let ex = app.explorer.get_mut(&0).unwrap();
    ex.docs.push(Document::open(path, &[root])?);
    ex.active = Some(0);
    Ok(())
}

/// The agent takes its request back, and the next one is on the screen.
fn next_one(app: &mut App, ctx: &Context, p: Provider) -> FullOutput {
    requests(app, p).pop_front();
    let out = after(app, ctx, 0.01, vec![]);
    let wait = out.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
    assert_eq!(
        wait,
        Duration::ZERO,
        "a late frame would take the first click"
    );
    out
}

/// The button goes down before anybody has read the request, whenever it goes up again.
#[test]
fn a_press_too_early_never_answers_a_request() -> Result<()> {
    type Make = fn(u64) -> Request;
    for (n, next, press, release, key) in [
        // For longer than the pause, but not for what egui calls a long press.
        (0, approval as Make, 0.1, 0.5, ""),
        (1, approval, 0.35, 0.1, ""),
        // The frame that shows it takes a second, and the press waits for its end.
        (2, approval, 1., 0.01, ""),
        (3, higher, 1., 0.01, ""),
        (4, higher, 1., 0., ""),
        // Somebody types in the message box meanwhile.
        (5, approval, 0.1, 0.1, "after the press"),
        (6, approval, 1., 0.01, "before it"),
        (7, approval, 1., 0., "before it"),
    ] {
        let (_dir, mut app, ctx) = asked(vec![approval(1), next(2)], vec![])?;
        let button = label_pos(&next_one(&mut app, &ctx, CLAUDE), "Allow once");
        if press < 1. {
            after(&mut app, &ctx, 0.01, vec![]);
        }
        let typed = |when| {
            if key == when {
                stroke(Key::Space)
            } else {
                vec![]
            }
        };
        let down = [typed("before it"), mouse(button, true)].concat();
        let up = [typed("after the press"), mouse(button, false)].concat();
        if release == 0. {
            after(&mut app, &ctx, press, [down, up].concat());
        } else {
            after(&mut app, &ctx, press, down);
            after(&mut app, &ctx, release, up);
        }
        after(&mut app, &ctx, 0.01, vec![]);
        assert_eq!(
            requests(&mut app, CLAUDE).len(),
            1,
            "{n}: nobody has read it"
        );
        // The next one is a click like any other.
        let out = after(&mut app, &ctx, 0.5, vec![]);
        click(&mut app, &ctx, SIZE, label_pos(&out, "Allow once"));
        assert!(requests(&mut app, CLAUDE).is_empty(), "{n}");
    }
    Ok(())
}

/// In a slow frame the pointer can be on the next button already when the click is heard.
#[test]
fn a_click_on_deny_never_allows_what_the_pointer_reaches_after_it() -> Result<()> {
    use provider::interaction::Reply;
    let (space, enter) = (|| stroke(Key::Space), || stroke(Key::Enter));
    for (n, (key, together, then)) in [
        (space(), false, vec![]),
        (space(), true, vec![]),
        (vec![], true, vec![]),
        // In the message box.
        (enter(), true, vec![]),
        (space(), true, enter()),
    ]
    .into_iter()
    .enumerate()
    {
        let (request, answer) = Request::from_initd("cargo test".into(), "note".into(), false);
        let (_dir, mut app, ctx) = asked(vec![request], vec![])?;
        app.focus_prompt = n > 2;
        after(&mut app, &ctx, 0.5, vec![]);
        let out = after(&mut app, &ctx, 0.5, vec![]);
        let (deny, allow) = (label_pos(&out, "Deny"), label_pos(&out, "Allow once"));
        let click = [key, mouse(deny, true), vec![primary(deny, false)]].concat();
        if together {
            after(&mut app, &ctx, 0.5, [click, hover(allow)].concat());
        } else {
            after(&mut app, &ctx, 0.3, click);
            after(&mut app, &ctx, 0.2, hover(allow));
        }
        after(&mut app, &ctx, 0.01, then);
        for _ in 0..3 {
            after(&mut app, &ctx, 0.01, vec![]);
        }
        assert!(matches!(answer.answer(), Ok(Some(Reply::Decline))), "{n}");
    }
    Ok(())
}

/// egui gives a press between two buttons to the nearest one.
#[test]
fn a_press_at_the_edge_of_deny_never_allows_as_the_pointer_goes_on() -> Result<()> {
    use provider::interaction::Reply;
    for (inside, by) in [(0.5, 4.), (0.5, 5.9), (1.9, 5.), (1.9, 5.9)] {
        let (request, answer) = Request::from_initd("cargo test".into(), "note".into(), false);
        let (_dir, mut app, ctx) = asked(vec![request], vec![])?;
        ctx.enable_accesskit();
        let out = after(&mut app, &ctx, 0.5, vec![]);
        let tree = out.platform_output.accesskit_update.unwrap();
        let mut nodes = tree.nodes.iter().map(|(_, node)| node);
        let deny = nodes.find(|node| node.label() == Some("Deny")).unwrap();
        let deny = deny.bounds().unwrap();
        let at = egui::pos2(deny.x1 as f32 - inside, (deny.y0 + deny.y1) as f32 / 2.);
        let to = at + egui::vec2(by, 0.);
        after(&mut app, &ctx, 0.016, hover(at));
        let press = [vec![primary(at, true)], hover(to)].concat();
        after(&mut app, &ctx, 0.016, press);
        after(&mut app, &ctx, 0.016, vec![primary(to, false)]);
        for _ in 0..3 {
            after(&mut app, &ctx, 0.016, vec![]);
        }
        let answer = answer.answer();
        assert!(matches!(answer, Ok(Some(Reply::Decline))), "{inside} {by}");
    }
    Ok(())
}

/// egui takes nothing for a click that is longer than most of a second.
#[test]
fn a_shaky_click_answers_in_slow_frames_too() -> Result<()> {
    use provider::interaction::Reply;
    for name in ["Deny", "Allow once"] {
        let (request, answer) = Request::from_initd("cargo test".into(), "note".into(), false);
        let (_dir, mut app, ctx) = asked(vec![request], vec![])?;
        let at = label_pos(&after(&mut app, &ctx, 0.5, vec![]), name);
        let to = at + egui::vec2(4., 3.);
        let click = [mouse(at, true), mouse(to, false)].concat();
        after(&mut app, &ctx, 0.9, click);
        after(&mut app, &ctx, 0.9, vec![]);
        let refused = matches!(answer.answer(), Ok(Some(Reply::Decline)));
        assert_eq!(refused, name == "Deny");
        assert!(requests(&mut app, CLAUDE).is_empty());
    }
    Ok(())
}

/// The frame that brings the keyboard to a request is the first one that shows it, and is slow.
#[test]
fn no_key_from_before_a_request_was_seen_allows_it() -> Result<()> {
    let (_dir, mut app, ctx) = asked(vec![approval(1), approval(2)], vec![])?;
    app.focus_request = true;
    next_one(&mut app, &ctx, CLAUDE);
    let keys = [stroke(Key::Tab), stroke(Key::Enter)].concat();
    after(&mut app, &ctx, 0.6, keys);
    after(&mut app, &ctx, 0.01, vec![]);
    assert_eq!(requests(&mut app, CLAUDE).len(), 1);
    after(&mut app, &ctx, 0.01, stroke(Key::Enter));
    assert!(requests(&mut app, CLAUDE).is_empty());
    Ok(())
}

/// What was typed before the press has a frame of its own, and the pause is over after that.
#[test]
fn a_press_that_waits_is_as_early_as_it_came() -> Result<()> {
    for (wait, left) in [(0.33, 1), (0.45, 0)] {
        let (_dir, mut app, ctx) = asked(vec![approval(1), approval(2)], vec![])?;
        let button = label_pos(&next_one(&mut app, &ctx, CLAUDE), "Allow once");
        after(&mut app, &ctx, 0.02, vec![]);
        let press = [stroke(Key::Space), mouse(button, true)].concat();
        after(&mut app, &ctx, wait, press);
        after(&mut app, &ctx, 0.1, mouse(button, false));
        after(&mut app, &ctx, 0.01, vec![]);
        assert_eq!(requests(&mut app, CLAUDE).len(), left, "{wait}");
    }
    Ok(())
}

#[test]
fn an_option_is_not_chosen_by_a_click_that_came_too_early() -> Result<()> {
    let (_dir, mut app, ctx) = asked(vec![approval(1), question(2)], vec![])?;
    let blue = label_pos(&next_one(&mut app, &ctx, CLAUDE), "Blue");
    let mut chosen = vec![];
    for wait in [0.01, 0.5] {
        after(&mut app, &ctx, wait, vec![]);
        click(&mut app, &ctx, SIZE, blue);
        chosen.push(requests(&mut app, CLAUDE)[0].questions[0].options[1].selected);
    }
    assert_eq!(chosen, [false, true]);
    Ok(())
}

/// Codex's request stands below the one of Claude, which stays.
#[test]
fn the_request_of_the_other_agent_waits_too() -> Result<()> {
    let (_dir, mut app, ctx) = asked(vec![approval(1)], vec![approval(2), approval(3)])?;
    let button = label_pos(&next_one(&mut app, &ctx, CODEX), "Allow once");
    for (wait, left) in [(0.01, 1), (0.5, 0)] {
        after(&mut app, &ctx, wait, vec![]);
        click(&mut app, &ctx, SIZE, button);
        assert_eq!(requests(&mut app, CODEX).len(), left);
    }
    assert_eq!(requests(&mut app, CLAUDE).len(), 1);
    Ok(())
}

/// The button is still down on Codex's request when the one of Claude above it changes.
#[test]
fn a_press_is_as_early_as_before_when_the_other_agent_goes_on() -> Result<()> {
    for (wait, left) in [(0.1, 1), (0.5, 0)] {
        let claude = vec![approval(1), approval(2)];
        let (_dir, mut app, ctx) = asked(claude, vec![approval(3), approval(4)])?;
        let button = label_pos(&next_one(&mut app, &ctx, CODEX), "Allow once");
        after(&mut app, &ctx, 0.01, vec![]);
        after(&mut app, &ctx, wait, mouse(button, true));
        next_one(&mut app, &ctx, CLAUDE);
        after(&mut app, &ctx, 0.01, vec![]);
        after(&mut app, &ctx, 0.5, mouse(button, false));
        assert_eq!(requests(&mut app, CODEX).len(), left, "{wait}");
        assert_eq!(requests(&mut app, CLAUDE).len(), 1);
    }
    Ok(())
}

/// The keys are faster than anybody can read. A refusal counts at once.
#[test]
fn a_key_allows_a_new_request_after_a_moment() -> Result<()> {
    for (tab, wait, left) in [(true, 0.01, 1), (true, 0.4, 0), (false, 0.01, 0)] {
        let (_dir, mut app, ctx) = asked(vec![approval(1), approval(2)], vec![])?;
        next_one(&mut app, &ctx, CLAUDE);
        app.focus_request = true;
        let on = if tab { stroke(Key::Tab) } else { vec![] };
        for events in [vec![], vec![], on, vec![]] {
            after(&mut app, &ctx, 0.01, events);
        }
        assert_eq!(requests(&mut app, CLAUDE).len(), 1);
        after(&mut app, &ctx, wait, stroke(Key::Enter));
        assert_eq!(requests(&mut app, CLAUDE).len(), left, "{tab} {wait}");
        // The keyboard is still on the button.
        after(&mut app, &ctx, 0.4, stroke(Key::Enter));
        assert!(requests(&mut app, CLAUDE).is_empty(), "{tab} {wait}");
    }
    Ok(())
}

#[test]
fn no_button_that_allows_is_faster_than_another() -> Result<()> {
    for tabs in 1..=3 {
        let mut next = approval(2);
        (next.covers, next.session) = (Some("Bash(cargo test:*)".into()), true);
        let (_dir, mut app, ctx) = asked(vec![approval(1), next], vec![])?;
        next_one(&mut app, &ctx, CLAUDE);
        app.focus_request = true;
        after(&mut app, &ctx, 0.01, vec![]);
        for _ in 0..tabs {
            after(&mut app, &ctx, 0.01, stroke(Key::Tab));
        }
        for (wait, left) in [(0.01, 1), (0.4, 0)] {
            after(&mut app, &ctx, wait, stroke(Key::Enter));
            assert_eq!(requests(&mut app, CLAUDE).len(), left, "{tabs} {wait}");
        }
    }
    Ok(())
}

/// The keyboard comes from below, where the last button of a request is one that allows.
#[test]
fn an_enter_right_after_shift_tab_does_not_allow_a_request() -> Result<()> {
    let (_dir, mut app, ctx) = asked(vec![approval(1)], vec![])?;
    app.focus_prompt = true;
    after(&mut app, &ctx, 0.5, vec![]);
    let back = [true, false].map(|down| key_with(Key::Tab, down, egui::Modifiers::SHIFT));
    for events in [back.to_vec(), back.to_vec(), stroke(Key::Enter)] {
        assert_eq!(app.asking, None);
        after(&mut app, &ctx, 0.1, events);
    }
    assert_eq!(app.asking, Some((0, CLAUDE, 1)));
    assert_eq!(requests(&mut app, CLAUDE).len(), 1);
    Ok(())
}

/// Neither a question with its answer chosen nor a plan is read any faster.
#[test]
fn whatever_an_agent_asks_waits_until_it_can_be_read() -> Result<()> {
    for n in 0..3 {
        let mut codex = vec![];
        let mut next = approval(2);
        match n {
            0 => {
                next = question(2);
                next.questions[0].options[0].selected = true;
                next.action = "Allow once";
            }
            1 => next.plan = Some("Delete the old totals.".into()),
            // Both agents ask at the same time, and the lower one is pressed.
            _ => codex = vec![approval(3), approval(4)],
        }
        let (_dir, mut app, ctx) = asked(vec![approval(1), next], codex)?;
        ctx.enable_accesskit();
        requests(&mut app, CODEX).pop_front();
        let out = next_one(&mut app, &ctx, CLAUDE);
        let left = |app: &mut App| BOTH.map(|p| requests(app, p).len()).iter().sum::<usize>();
        let before = left(&mut app);
        for (wait, answered) in [(0.01, 0), (0.4, 1)] {
            after(&mut app, &ctx, wait, vec![reader(&out, "Allow once")]);
            assert_eq!(before - left(&mut app), answered, "{n} {wait}");
        }
    }
    Ok(())
}

#[test]
fn a_refusal_with_a_reason_does_not_wait() -> Result<()> {
    let mut next = approval(2);
    next.reason = Some("Not there".into());
    let (_dir, mut app, ctx) = asked(vec![approval(1), next], vec![])?;
    next_one(&mut app, &ctx, CLAUDE);
    app.focus_request = true;
    for events in [vec![], stroke(Key::Tab), stroke(Key::Enter)] {
        assert_eq!(requests(&mut app, CLAUDE).len(), 1);
        after(&mut app, &ctx, 0.05, events);
    }
    assert!(requests(&mut app, CLAUDE).is_empty());
    Ok(())
}

#[test]
fn tab_goes_from_a_request_to_what_is_next() -> Result<()> {
    let (_dir, mut app, ctx) = asked(vec![approval(1)], vec![])?;
    app.focus_request = true;
    for _ in 0..3 {
        after(&mut app, &ctx, 0.1, stroke(Key::Tab));
    }
    after(&mut app, &ctx, 0.1, vec![]);
    assert_eq!(app.asking, None);
    let prompt = egui::Id::new(("prompt", 0_usize));
    let focused = ctx.memory(|m| m.focused());
    assert!(focused.is_some_and(|id| id != prompt), "{focused:?}");
    Ok(())
}

/// It came a moment before a file filled the window.
#[test]
fn a_key_does_not_allow_a_request_that_was_out_of_sight() -> Result<()> {
    let (dir, mut app, ctx) = asked(vec![approval(1), approval(2)], vec![])?;
    open_file(&dir, &mut app)?;
    next_one(&mut app, &ctx, CLAUDE);
    app.hide_chat = true;
    after(&mut app, &ctx, 0.5, vec![]);
    (app.hide_chat, app.focus_request) = (false, true);
    for events in [vec![], stroke(Key::Tab)] {
        after(&mut app, &ctx, 0.01, events);
    }
    for (wait, left) in [(0.01, 1), (0.4, 0)] {
        after(&mut app, &ctx, wait, stroke(Key::Enter));
        assert_eq!(requests(&mut app, CLAUDE).len(), left);
    }
    Ok(())
}

/// Claude's request comes down to where the one of Codex stood.
#[test]
fn a_click_waits_when_the_request_below_goes() -> Result<()> {
    let (_dir, mut app, ctx) = asked(vec![approval(1)], vec![approval(2)])?;
    let codex = label_pos(&after(&mut app, &ctx, 0.5, vec![]), "Allow once");
    let claude = label_pos(&next_one(&mut app, &ctx, CODEX), "Allow once");
    assert!(claude.distance(codex) < 12., "{claude} {codex}");
    for (wait, left) in [(0.01, 1), (0.5, 0)] {
        after(&mut app, &ctx, wait, vec![]);
        click(&mut app, &ctx, SIZE, claude);
        assert_eq!(requests(&mut app, CLAUDE).len(), left);
    }
    Ok(())
}

/// It moves when Claude's request above it goes or changes, but it has been read, and neither a
/// key nor a screen reader can mean another one.
#[test]
fn only_a_click_waits_when_the_other_agent_goes_on() -> Result<()> {
    for (n, claude) in [1..2, 1..3, 1..2, 1..3].into_iter().enumerate() {
        let claude = claude.map(approval).collect();
        let (_dir, mut app, ctx) = asked(claude, vec![approval(3), approval(4)])?;
        ctx.enable_accesskit();
        app.focus_request = true;
        for _ in 0..4 {
            after(&mut app, &ctx, 0.2, stroke(Key::Tab));
        }
        assert_eq!(app.asking, Some((0, CODEX, 3)), "the keyboard is on it");
        let left = requests(&mut app, CLAUDE).len() - 1;
        let out = next_one(&mut app, &ctx, CLAUDE);
        let answer = match n {
            0 | 1 => stroke(Key::Enter),
            _ => vec![reader(&out, "Allow once")],
        };
        after(&mut app, &ctx, 0.01, answer);
        let now = BOTH.map(|p| requests(&mut app, p).len());
        assert_eq!(now, [left, 1], "{n}");
    }
    Ok(())
}

#[test]
fn a_screen_reader_answers_after_a_moment_also_when_a_click_was_lost() -> Result<()> {
    let (_dir, mut app, ctx) = asked(vec![approval(1), approval(2)], vec![])?;
    ctx.enable_accesskit();
    let out = next_one(&mut app, &ctx, CLAUDE);
    let press = || vec![reader(&out, "Allow once")];
    after(&mut app, &ctx, 0.01, vec![]);
    after(&mut app, &ctx, 0.01, press());
    let at = label_pos(&out, "Allow once");
    after(&mut app, &ctx, 0.01, mouse(at, true));
    after(&mut app, &ctx, 0.01, mouse(at, false));
    assert_eq!(requests(&mut app, CLAUDE).len(), 1);
    after(&mut app, &ctx, 0.5, press());
    assert!(requests(&mut app, CLAUDE).is_empty());
    // It may refuse at once.
    requests(&mut app, CLAUDE).extend([approval(5), approval(6)]);
    let out = next_one(&mut app, &ctx, CLAUDE);
    after(&mut app, &ctx, 0.01, vec![reader(&out, "Deny")]);
    assert!(requests(&mut app, CLAUDE).is_empty());
    Ok(())
}

/// A double-click that begins as the request comes is for something else, also when its last
/// click comes after the pause. Somebody who goes on clicking means the request.
#[test]
fn clicks_that_follow_fast_answer_a_new_request_after_a_second() -> Result<()> {
    for first in [0.05, 0.2, 0.35] {
        let (_dir, mut app, ctx) = asked(vec![approval(1), approval(2)], vec![])?;
        let button = label_pos(&next_one(&mut app, &ctx, CLAUDE), "Allow once");
        let came = ctx.input(|i| i.time);
        let mut wait = first;
        while !requests(&mut app, CLAUDE).is_empty() {
            after(&mut app, &ctx, wait, mouse(button, true));
            after(&mut app, &ctx, 0.05, mouse(button, false));
            wait = 0.15;
        }
        let passed = ctx.input(|i| i.time) - came;
        assert!((1. ..1.3).contains(&passed), "{first}: {passed}");
    }
    Ok(())
}

/// The third click comes after the pause, but the first was for the request before.
#[test]
fn a_triple_click_allows_one_request() -> Result<()> {
    let (_dir, mut app, ctx) = asked(vec![approval(1), approval(2)], vec![])?;
    let out = after(&mut app, &ctx, 0.5, vec![]);
    let button = label_pos(&out, "Allow once");
    let mut left = vec![];
    // The hand of somebody who goes on clicking means the second one too.
    for _ in 0..7 {
        after(&mut app, &ctx, 0.23, mouse(button, true));
        after(&mut app, &ctx, 0.05, mouse(button, false));
        after(&mut app, &ctx, 0.01, vec![]);
        left.push(requests(&mut app, CLAUDE).len());
    }
    assert_eq!(left, [1, 1, 1, 1, 0, 0, 0]);
    Ok(())
}

#[test]
fn a_reason_goes_on_when_the_other_agent_asks_above_it() -> Result<()> {
    let mut mine = approval(2);
    mine.reason = Some(String::new());
    let (_dir, mut app, ctx) = asked(vec![], vec![mine])?;
    let out = after(&mut app, &ctx, 0.5, vec![]);
    let field = label_pos(&out, "Tell Codex what to change");
    click(&mut app, &ctx, SIZE, field);
    after(&mut app, &ctx, 0.05, typed("Use the "));
    requests(&mut app, CLAUDE).push_back(approval(1));
    for text in ["test ", "folder"] {
        after(&mut app, &ctx, 0.05, typed(text));
    }
    let reason = requests(&mut app, CODEX)[0].reason.as_deref();
    assert_eq!(reason, Some("Use the test folder"));
    // Nor does it wait until the new request has been read.
    after(&mut app, &ctx, 0.05, stroke(Key::Enter));
    let left = BOTH.map(|p| requests(&mut app, p).len());
    assert_eq!(left, [1, 0]);
    Ok(())
}

/// The first click closes what stands in front of the request.
#[test]
fn a_double_click_on_a_dialog_or_a_command_does_not_allow_what_is_behind_it() -> Result<()> {
    for command in [false, true] {
        let (_dir, mut app, ctx) = asked(vec![approval(1)], vec![])?;
        let next = |app: &mut App, wait: f64, events| {
            frame(app, &ctx, [1240, 800], ctx.input(|i| i.time) + wait, events)
        };
        app.focus_prompt = command;
        next(&mut app, 0.5, vec![]);
        if command {
            next(&mut app, 0.1, typed("/"));
        } else {
            app.dialog = Dialog::Closing;
        }
        next(&mut app, 0.5, vec![]);
        let button = label_pos(&next(&mut app, 0.5, vec![]), "Allow once");
        let mut left = vec![];
        // The last one is for the request, after a pause or as somebody goes on clicking.
        let clicks = match command {
            false => vec![(0.1, 0.), (0.15, 0.), (0.15, 5.), (0.5, 0.)],
            true => vec![(0.15, 0.); 6],
        };
        let last = clicks.len() - 1;
        for (wait, x) in clicks {
            let open = app.dialog != Dialog::None || app.desk.session().draft.text == "/";
            assert_eq!(open, left.is_empty(), "{command}");
            let at = button + egui::vec2(x, 0.);
            next(&mut app, wait, mouse(at, true));
            next(&mut app, 0.05, mouse(at, false));
            next(&mut app, 0.01, vec![]);
            left.push(requests(&mut app, CLAUDE).len());
        }
        assert_eq!(left.iter().position(|n| *n == 0), Some(last), "{command}");
    }
    Ok(())
}

/// Nobody double-clicks two places that are far from each other.
#[test]
fn a_click_soon_after_one_elsewhere_answers_a_request() -> Result<()> {
    let (_dir, mut app, ctx) = asked(vec![approval(1)], vec![])?;
    let button = label_pos(&after(&mut app, &ctx, 0.5, vec![]), "Allow once");
    for at in [egui::pos2(button.x, 200.), button] {
        assert_eq!(requests(&mut app, CLAUDE).len(), 1);
        after(&mut app, &ctx, 0.1, mouse(at, true));
        after(&mut app, &ctx, 0.05, mouse(at, false));
    }
    assert!(requests(&mut app, CLAUDE).is_empty());
    Ok(())
}

/// A file fills the window, and the first click on a search result brings the chat back.
#[test]
fn a_double_click_on_a_result_does_not_allow_a_request_that_was_out_of_sight() -> Result<()> {
    let (dir, mut app, ctx) = asked(vec![approval(1)], vec![])?;
    open_file(&dir, &mut app)?;
    let texts = (0..12).map(|n| Entry::output("Claude", format!("Needle {n}")));
    app.desk.session_mut().history.extend(texts);
    for _ in 0..3 {
        after(&mut app, &ctx, 0.5, vec![]);
    }
    let button = label_pos(&after(&mut app, &ctx, 0.5, vec![]), "Allow once");
    app.hide_chat = true;
    app.open_palette();
    app.dialog = Dialog::Palette;
    after(&mut app, &ctx, 0.5, vec![]);
    after(&mut app, &ctx, 0.1, typed("Needle"));
    after(&mut app, &ctx, 0.5, vec![]);
    let out = after(&mut app, &ctx, 0.5, vec![]);
    assert!(!shows(&out, "Allow once"));
    for (wait, left) in [(0.1, 1), (0.15, 1), (0.5, 0)] {
        after(&mut app, &ctx, wait, mouse(button, true));
        after(&mut app, &ctx, 0.05, mouse(button, false));
        after(&mut app, &ctx, 0.01, vec![]);
        assert!(app.dialog == Dialog::None && !app.hide_chat);
        assert_eq!(requests(&mut app, CLAUDE).len(), left, "{wait}");
    }
    Ok(())
}
