use super::{
    background::{idle, send, stand_in, until},
    *,
};

const SIZE: [u32; 2] = [790, 570];

fn alerts(out: &egui::FullOutput) -> usize {
    let alert = egui::ViewportCommand::RequestUserAttention(egui::UserAttentionType::Informational);
    let commands = &out.viewport_output[&egui::ViewportId::ROOT].commands;
    commands.iter().filter(|c| **c == alert).count()
}

// Frames while the user works in another app, until `done`. Returns how often
// the Dock or taskbar was asked to call them back.
pub(super) fn away(app: &mut App, ctx: &Context, done: impl Fn(&App) -> bool) -> usize {
    watch(app, ctx, false, done)
}

pub(super) fn watch(
    app: &mut App,
    ctx: &Context,
    focused: bool,
    done: impl Fn(&App) -> bool,
) -> usize {
    let end = Instant::now() + Duration::from_secs(120);
    let mut count = 0;
    let mut spare = 5;
    while spare > 0 {
        assert!(
            Instant::now() < end,
            "Stalled: {:?}",
            app.desk.sessions[0].history
        );
        let input = egui::RawInput {
            focused,
            ..Default::default()
        };
        count += alerts(&ctx.run(input, |ctx| app.render(ctx)));
        thread::sleep(Duration::from_millis(5));
        // The frames after it must stay quiet too.
        spare -= usize::from(done(app));
    }
    count
}

// What a screen reader says for the tab of the first session.
fn tab(app: &mut App, ctx: &Context) -> String {
    let name = session_tabs::tab_name(&app.desk.sessions[0]);
    let time = ctx.input(|i| i.time);
    let out = settled(app, ctx, SIZE, time + 0.1);
    let tree = out.platform_output.accesskit_update.unwrap();
    let mut labels = tree.nodes.iter().filter_map(|(_, node)| node.label());
    let label = labels.find(|label| label.starts_with(&name)).unwrap();
    label[name.len()..].to_owned()
}

#[test]
fn a_finished_queue_alerts_once_and_its_tab_is_unread_until_opened() -> Result<()> {
    for p in BOTH {
        let (_f, _dir, mut app, ctx) = stand_in()?;
        ctx.enable_accesskit();
        for text in ["First", "Second", "Third"] {
            send(&mut app, &ctx, p, text)?;
        }
        app.new_chat(&ctx, true);
        assert_eq!(tab(&mut app, &ctx), " · Working");
        assert_eq!(away(&mut app, &ctx, idle), 1);
        assert_eq!(app.desk.sessions[0].history.last().unwrap().body, "Third");
        assert_eq!(tab(&mut app, &ctx), " · Finished, unread");
        app.show_tab(&ctx, Tab::Sessions);
        let out = settled(&mut app, &ctx, SIZE, 20.);
        click(&mut app, &ctx, SIZE, label_pos(&out, "Unread"));
        assert_eq!(app.desk.active, 0);
        assert_eq!(tab(&mut app, &ctx), "");
        app.activate(&ctx, 1);
        assert_eq!(tab(&mut app, &ctx), "");
    }
    Ok(())
}

#[test]
fn every_request_alerts_once_and_marks_the_tab_until_answered() -> Result<()> {
    for p in BOTH {
        let (_f, _dir, mut app, ctx) = stand_in()?;
        ctx.enable_accesskit();
        send(&mut app, &ctx, p, "permission")?;
        app.new_chat(&ctx, true);
        let asked = |a: &App| a.session_jobs(0).any(Job::waiting_on_user);
        assert_eq!(away(&mut app, &ctx, asked), 1);
        assert_eq!(tab(&mut app, &ctx), " · Needs you");
        // Leaving again without an answer is no reason to repeat it.
        assert_eq!(away(&mut app, &ctx, asked), 0);
        app.activate(&ctx, 0);
        settled(&mut app, &ctx, SIZE, 20.);
        let out = settled(&mut app, &ctx, SIZE, 20.5);
        assert_eq!(tab(&mut app, &ctx), " · Needs you");
        // Away before the reply ends, however fast that is.
        let deny = label_pos(&out, "Deny");
        tap(&mut app, &ctx, SIZE, deny, egui::PointerButton::Primary);
        app.activate(&ctx, 1);
        assert_eq!(away(&mut app, &ctx, idle), 1);
        assert_eq!(tab(&mut app, &ctx), " · Finished, unread");
    }
    Ok(())
}

#[test]
fn stop_is_quiet_but_failures_are_not() -> Result<()> {
    for p in BOTH {
        let (_f, _dir, mut app, ctx) = stand_in()?;
        ctx.enable_accesskit();
        send(&mut app, &ctx, p, "native-stop")?;
        send(&mut app, &ctx, p, "Later")?;
        let out = settled(&mut app, &ctx, SIZE, 0.);
        let stop = format!("Stop {} and its agents in this session", p.name());
        click(&mut app, &ctx, SIZE, button_pos(&out, &stop));
        app.new_chat(&ctx, true);
        let held = |a: &App| a.jobs.is_empty() && a.desk.sessions[0].paused;
        assert_eq!(away(&mut app, &ctx, held), 0);
        assert_eq!(tab(&mut app, &ctx), "");

        // The queue stays put after an error, so nobody else will say so.
        let s = &mut app.desk.sessions[0];
        s.queue[0].draft.text = "api-failure".into();
        s.push(Pending::plain(s.order.clone(), "Never sent"))?;
        s.paused = false;
        assert_eq!(away(&mut app, &ctx, held), 1);
        assert_eq!(app.desk.sessions[0].queue.len(), 1);
        assert_eq!(tab(&mut app, &ctx), " · Failed, unread");
    }
    // The app itself stops Codex when the Claude it was working with fails.
    let (_f, _dir, mut app, ctx) = stand_in()?;
    ctx.enable_accesskit();
    app.setup.info[0].fingerprint.as_mut().unwrap().len += 1;
    send(&mut app, &ctx, Provider::Codex, "native-stop with @Claude")?;
    app.new_chat(&ctx, true);
    assert_eq!(away(&mut app, &ctx, idle), 1);
    assert_eq!(tab(&mut app, &ctx), " · Failed, unread");

    // Agents and the closing dialog stop one of the two, which ends the other.
    for p in BOTH {
        let (f, _dir, mut app, ctx) = stand_in()?;
        ctx.enable_accesskit();
        send(&mut app, &ctx, Provider::Codex, "native-stop with @Claude")?;
        std::fs::write(f.root.join("join"), "")?;
        until(&mut app, &ctx, |a| {
            let s = a.desk.session();
            BOTH.iter().all(|p| s.thread(*p, false).id.is_some())
        });
        // Codex has the turn and Claude is its guest.
        app.jobs
            .get(&0)
            .filter(|j| j.route.provider() == p)
            .unwrap_or_else(|| &app.background_jobs[&(0, p)])
            .stop();
        app.new_chat(&ctx, true);
        assert_eq!(away(&mut app, &ctx, idle), 0, "{p:?}");
        assert_eq!(tab(&mut app, &ctx), "");
    }

    // An automation can fail in the very frame that starts it.
    let (_f, _dir, mut app, ctx) = stand_in()?;
    ctx.enable_accesskit();
    app.new_chat(&ctx, true);
    settled(&mut app, &ctx, SIZE, 0.);
    app.setup.info[0].signed_in = false;
    let task = schedule_for(&app.desk.sessions[0], &Local::now());
    app.desk.schedules.push(task);
    app.tick = 0;
    assert_eq!(away(&mut app, &ctx, |a| a.desk.sessions[0].paused), 1);
    assert_eq!(tab(&mut app, &ctx), " · Failed, unread");
    Ok(())
}

#[test]
fn background_agents_alert_when_the_last_one_is_done() -> Result<()> {
    for p in BOTH {
        let (_f, _dir, mut app, ctx) = stand_in()?;
        ctx.enable_accesskit();
        send(&mut app, &ctx, p, "bg-siblings")?;
        app.new_chat(&ctx, true);
        let replied = |a: &App| {
            a.background_jobs
                .get(&(0, p))
                .is_some_and(|j| j.sides[p as usize].targets.len() == 2)
        };
        assert_eq!(away(&mut app, &ctx, replied), 1);
        assert_eq!(tab(&mut app, &ctx), " · Finished, unread · Background work");
        let job = &app.background_jobs[&(0, p)];
        job.stop_agent(&job.sides[p as usize].targets["sibling"])?;
        // The other one goes on for a while, so this report is not the end.
        assert_eq!(away(&mut app, &ctx, idle), 1);
        assert_eq!(tab(&mut app, &ctx), " · Finished, unread");
    }
    // What agents still do or ask does not hide how the turn itself ended.
    for p in BOTH {
        let (_f, _dir, mut app, ctx) = stand_in()?;
        ctx.enable_accesskit();
        send(&mut app, &ctx, p, "bg-parent-failed")?;
        app.new_chat(&ctx, true);
        assert_eq!(away(&mut app, &ctx, idle), 2);
        assert!(!app.desk.sessions[0].history.last().unwrap().failed);
        assert_eq!(tab(&mut app, &ctx), " · Failed, unread");

        let (_f, _dir, mut app, ctx) = stand_in()?;
        ctx.enable_accesskit();
        send(&mut app, &ctx, p, "bg-ask")?;
        app.new_chat(&ctx, true);
        let asked = |a: &App| a.session_jobs(0).any(Job::waiting_on_user);
        assert_eq!(away(&mut app, &ctx, asked), 2);
        let states = " · Needs you · Finished, unread · Background work";
        assert_eq!(tab(&mut app, &ctx), states);
    }
    // This one ends a moment after the reply with nothing to add to it.
    let (_f, _dir, mut app, ctx) = stand_in()?;
    send(&mut app, &ctx, Provider::Codex, "bg-terminal-stale")?;
    app.new_chat(&ctx, true);
    assert_eq!(away(&mut app, &ctx, idle), 1);
    Ok(())
}

#[test]
fn alerts_stay_out_of_the_way() -> Result<()> {
    let (_f, _dir, mut app, ctx) = stand_in()?;
    ctx.enable_accesskit();
    let p = Provider::Claude;
    // Someone who is looking at the chat needs neither.
    send(&mut app, &ctx, p, "Seen")?;
    assert_eq!(watch(&mut app, &ctx, true, idle), 0);
    assert_eq!(tab(&mut app, &ctx), "");
    // Nor does someone who read an agent's report just before leaving.
    send(&mut app, &ctx, p, "bg-standby")?;
    let told = |a: &App| a.desk.sessions[0].history.last().unwrap().body == "Nothing to add.";
    assert_eq!(watch(&mut app, &ctx, true, told), 0);
    assert_eq!(app.background_jobs.len(), 1);
    assert_eq!(away(&mut app, &ctx, idle), 0);
    // Missing the same report is worth one, although its chat is in front.
    send(&mut app, &ctx, p, "bg-standby")?;
    assert_eq!(away(&mut app, &ctx, idle), 2);
    // The switch only quiets the Dock or taskbar.
    app.desk.appearance.alerts = false;
    send(&mut app, &ctx, p, "Unseen")?;
    app.new_chat(&ctx, true);
    assert_eq!(away(&mut app, &ctx, idle), 0);
    assert_eq!(tab(&mut app, &ctx), " · Finished, unread");
    // A start only finds work that was left behind, however it ended.
    app.desk.appearance.alerts = true;
    app.desk.sessions[0].interrupted = true;
    let mut app = restart(app)?;
    assert!(app.desk.sessions[0].paused);
    assert_eq!(away(&mut app, &ctx, |_| true), 0);
    assert_eq!(tab(&mut app, &ctx), "");
    Ok(())
}
