//! A folder that an agent found for the files of a chat, from its call to the move.
use super::background::{idle, send, stand_in, until};
use super::*;
use crate::app_tools::Grant;
use serde_json::json;

const SIZE: [u32; 2] = [1100, 720];

/// A chat in a temporary folder with one file, and what its agent may ask for.
fn chat(app: &mut App, ctx: &Context) -> Result<(PathBuf, Grant)> {
    app.desk.session_mut().folders.clear();
    send(app, ctx, Provider::Claude, "Plan a small shop")?;
    until(app, ctx, idle);
    let s = app.desk.session();
    let from = s.folders[0].clone();
    std::fs::write(from.join("notes.md"), "Notes")?;
    let grant = Grant {
        offers: app.places.asked.clone(),
        chat: s.id.clone(),
        who: Provider::Claude,
        folders: s.folders.clone(),
        at_once: false,
    };
    app.refresh(ctx, 0);
    wait_while(app, ctx, |app| app.explorer[&0].loading);
    Ok((from, grant))
}

fn ask(grant: &Grant, to: &Path) -> String {
    let call = json!({"name":"keep_files","arguments":{"folder":to}});
    grant.answer(&call).unwrap()
}

fn step(app: &mut App, ctx: &Context) {
    app.dispatch(ctx);
    app.suggested_places(ctx);
}

fn at(app: &App, i: usize) -> &Path {
    &app.desk.sessions[i].folders[0]
}

#[test]
fn a_place_from_an_agent_waits_for_one_press() -> Result<()> {
    let (_f, dir, mut app, ctx) = stand_in()?;
    ctx.enable_accesskit();
    let (from, grant) = chat(&mut app, &ctx)?;
    let shop = model::normalise(dir.path())?.join("shop");
    ask(&grant, &shop);
    step(&mut app, &ctx);
    // Another chat has nothing to do with it, also when it has no folder of its own.
    app.new_chat(&ctx, false);
    assert!(app.begin_loose()?);
    let out = settled(&mut app, &ctx, SIZE, 1.);
    assert!(!shows(&out, "Keep in shop"));
    app.activate(&ctx, 0);
    for n in 0..5 {
        step(&mut app, &ctx);
        render(&mut app, &ctx, SIZE, 2. + f64::from(n));
    }
    assert!(app.keeping.is_none() && from.exists() && !shop.exists());

    let out = settled(&mut app, &ctx, SIZE, 10.);
    assert!(mentions(&out, "Claude suggests "));
    assert!(!shows(&out, "Keep files…"), "one row is enough");
    // Put away, until the agent finds another place.
    let out = click(&mut app, &ctx, SIZE, button_pos(&out, "Later"));
    assert!(!shows(&out, "Keep in shop"));
    step(&mut app, &ctx);
    assert!(!shows(&settled(&mut app, &ctx, SIZE, 20.), "Keep in shop"));
    ask(&grant, &shop);
    step(&mut app, &ctx);
    let out = settled(&mut app, &ctx, SIZE, 30.);
    click(&mut app, &ctx, SIZE, button_pos(&out, "Keep in shop"));
    wait_while(&mut app, &ctx, |app| app.keeping.is_some());
    assert_eq!(app.notice, "");
    assert_eq!(at(&app, 0), shop);
    assert_eq!(std::fs::read_to_string(shop.join("notes.md"))?, "Notes");
    assert!(!from.exists());
    wait_while(&mut app, &ctx, |app| app.explorer[&0].loading);
    assert_eq!(app.explorer[&0].workspace.files, [shop.join("notes.md")]);
    step(&mut app, &ctx);
    let out = settled(&mut app, &ctx, SIZE, 40.);
    assert!(!mentions(&out, "suggests") && !shows(&out, "Keep in shop"));
    assert!(app.places.is_empty());
    Ok(())
}

#[test]
fn a_mode_that_never_asks_moves_the_files_after_the_reply() -> Result<()> {
    let (_f, dir, mut app, ctx) = stand_in()?;
    ctx.enable_accesskit();
    let (from, mut grant) = chat(&mut app, &ctx)?;
    let root = model::normalise(dir.path())?;
    grant.at_once = true;
    let claude = Provider::Claude as usize;
    // It was made stricter while the agent worked.
    ask(&grant, &root.join("first"));
    step(&mut app, &ctx);
    assert!(app.keeping.is_none());
    app.desk.session_mut().order.profiles[claude].mode = "bypassPermissions".into();
    step(&mut app, &ctx);
    assert!(app.keeping.is_none(), "a person has the last word then");

    // Never under a running agent, and not after Stop.
    send(&mut app, &ctx, Provider::Claude, "stop")?;
    let shop = root.join("shop");
    ask(&grant, &shop);
    for _ in 0..5 {
        step(&mut app, &ctx);
    }
    assert!(!app.jobs.is_empty() && app.keeping.is_none());
    app.jobs[&0].stop();
    until(&mut app, &ctx, |app| app.jobs.is_empty());
    for _ in 0..3 {
        step(&mut app, &ctx);
    }
    assert!(app.keeping.is_none() && !shop.exists() && app.notice.is_empty());
    let out = settled(&mut app, &ctx, SIZE, 1.);
    assert!(shows(&out, "Keep in shop"));
    // A message that waits may say no. The agent cannot take its offer back.
    app.desk.session_mut().paused = false;
    let waiting = model::Pending::plain(app.desk.session().order.clone(), "Leave them here");
    app.desk.session_mut().queue.push_back(waiting.clone());
    ask(&grant, &shop);
    step(&mut app, &ctx);
    until(&mut app, &ctx, idle);
    for _ in 0..3 {
        step(&mut app, &ctx);
    }
    assert!(app.keeping.is_none() && !shop.exists());

    // Nor behind something open, or while another chat in the folder still has work.
    app.desk.new_session(true);
    app.desk.active = 0;
    app.desk.sessions[1].queue.push_back(waiting);
    app.desk.sessions[1].paused = true;
    ask(&grant, &shop);
    step(&mut app, &ctx);
    assert!(app.notice.is_empty(), "it waits without a word");
    // Not hours later either, when that chat is done.
    let queue = std::mem::take(&mut app.desk.sessions[1].queue);
    step(&mut app, &ctx);
    assert!(app.keeping.is_none());
    app.desk.sessions[1].queue = queue;
    let out = settled(&mut app, &ctx, SIZE, 2.);
    let out = click(&mut app, &ctx, SIZE, button_pos(&out, "Keep in shop"));
    let why = "works in this folder too. Finish active work";
    assert!(app.notice.contains(why), "{}", app.notice);
    // × means that they stay, also once the other chat is done.
    click(&mut app, &ctx, SIZE, button_pos(&out, "Later"));
    step(&mut app, &ctx);
    app.desk.sessions[1].queue.clear();
    step(&mut app, &ctx);
    assert!(app.keeping.is_none());
    ask(&grant, &shop);
    app.desk.sessions[1].suggestion = Some((Provider::Claude, Default::default()));
    app.dialog = Dialog::Setup;
    step(&mut app, &ctx);
    assert!(app.keeping.is_none());
    app.dialog = Dialog::None;
    // The chat is out of the way, and it stays there.
    app.hide_chat = true;
    app.focus_prompt = false;
    if let Some(id) = ctx.memory(|m| m.focused()) {
        ctx.memory_mut(|m| m.surrender_focus(id));
    }
    step(&mut app, &ctx);
    assert!(app.keeping.is_some() && app.desk.sessions[1].suggestion.is_none());
    wait_while(&mut app, &ctx, |app| app.keeping.is_some());
    assert!(app.hide_chat && !app.focus_prompt);
    assert_eq!(at(&app, 1), shop);
    assert_eq!(app.notice, "");
    assert_eq!(at(&app, 0), shop);
    assert!(!from.exists() && !root.join("first").exists());
    let s = app.desk.session();
    assert!(
        !s.order.profiles[claude].unrestricted(),
        "back to Ask first"
    );
    Ok(())
}

#[test]
fn what_holds_a_move_up_is_named_and_a_lost_race_says_so() -> Result<()> {
    let (_f, dir, mut app, ctx) = stand_in()?;
    ctx.enable_accesskit();
    let (from, mut grant) = chat(&mut app, &ctx)?;
    let shop = model::normalise(dir.path())?.join("shop");
    ask(&grant, &shop);
    step(&mut app, &ctx);
    app.desk.session_mut().interrupted = true;
    let out = settled(&mut app, &ctx, SIZE, 1.);
    assert!(mentions(&out, "Finish active work"));
    click(&mut app, &ctx, SIZE, button_pos(&out, "Keep in shop"));
    assert!(app.keeping.is_none() && from.exists() && app.notice.is_empty());
    app.desk.session_mut().interrupted = false;

    // Someone else took the name meanwhile.
    std::fs::create_dir(&shop)?;
    std::fs::write(shop.join("notes.md"), "Mine")?;
    let out = settled(&mut app, &ctx, SIZE, 10.);
    click(&mut app, &ctx, SIZE, button_pos(&out, "Keep in shop"));
    wait_while(&mut app, &ctx, |app| app.keeping.is_some());
    assert!(app.notice.contains("notes.md"), "{}", app.notice);
    assert_eq!(at(&app, 0), from);
    assert_eq!(std::fs::read_to_string(shop.join("notes.md"))?, "Mine");
    assert_eq!(std::fs::read_to_string(from.join("notes.md"))?, "Notes");

    // Once in a mode that never asks, and then the person decides.
    std::fs::remove_file(shop.join("notes.md"))?;
    grant.at_once = true;
    app.desk.session_mut().order.profiles[0].mode = "bypassPermissions".into();
    ask(&grant, &shop);
    app.desk.session_mut().interrupted = true;
    app.notice.clear();
    step(&mut app, &ctx);
    let why = "The files of this chat did not move. Finish active work";
    assert!(app.notice.starts_with(why), "{}", app.notice);
    app.desk.session_mut().interrupted = false;
    step(&mut app, &ctx);
    assert!(app.keeping.is_none());

    // Over another chat the notice says which one it is about.
    app.new_chat(&ctx, false);
    app.desk.sessions[0].interrupted = true;
    ask(&grant, &shop);
    step(&mut app, &ctx);
    let why = "The files of “Plan a small shop” did not move. Finish active work";
    assert!(app.notice.starts_with(why), "{}", app.notice);
    app.desk.sessions[0].interrupted = false;
    app.notice = "About this one".into();
    std::fs::write(shop.join("notes.md"), "Mine")?;
    ask_anyway(&grant, &shop);
    step(&mut app, &ctx);
    assert!(app.keeping.is_some() && app.notice == "About this one");
    wait_while(&mut app, &ctx, |app| app.keeping.is_some());
    let why = "The files of “Plan a small shop” did not move. notes.md";
    assert!(app.notice.starts_with(why), "{}", app.notice);
    Ok(())
}

/// An offer from before someone took the names in that folder.
fn ask_anyway(grant: &Grant, to: &Path) {
    let aside = to.with_extension("aside");
    std::fs::rename(to, &aside).unwrap();
    ask(grant, to);
    std::fs::rename(&aside, to).unwrap();
}

#[test]
fn background_work_holds_the_move_up_and_the_row_says_so() -> Result<()> {
    let (_f, dir, mut app, ctx) = stand_in()?;
    ctx.enable_accesskit();
    let (from, mut grant) = chat(&mut app, &ctx)?;
    let claude = Provider::Claude;
    grant.at_once = true;
    app.desk.session_mut().order.profiles[0].mode = "bypassPermissions".into();
    send(&mut app, &ctx, claude, "bg-server")?;
    let shop = model::normalise(dir.path())?.join("shop");
    ask(&grant, &shop);
    step(&mut app, &ctx);
    let out = settled(&mut app, &ctx, SIZE, 1.);
    assert!(app.jobs.is_empty() || !shows(&out, "Keep in shop"));
    until(&mut app, &ctx, |app| {
        app.jobs.is_empty() && !app.background_jobs.is_empty()
    });
    step(&mut app, &ctx);
    let out = settled(&mut app, &ctx, SIZE, 10.);
    assert!(shows(&out, "Keep in shop") && mentions(&out, "Finish active work"));
    app.background_jobs[&(0, claude)].stop();
    until(&mut app, &ctx, idle);
    // Also where nothing asks, because this may be days later.
    for _ in 0..3 {
        step(&mut app, &ctx);
    }
    assert!(app.keeping.is_none() && from.exists());
    app.notice.clear();
    let out = settled(&mut app, &ctx, SIZE, 20.);
    assert!(!mentions(&out, "Finish active work"));
    click(&mut app, &ctx, SIZE, button_pos(&out, "Keep in shop"));
    wait_while(&mut app, &ctx, |app| app.keeping.is_some());
    assert!(!from.exists() && at(&app, 0) == shop, "{}", app.notice);
    // This was a press, so the next message can follow. The field may have it already.
    assert!(app.focus_prompt || ctx.memory(|m| m.focused()).is_some());
    Ok(())
}

/// Something that ran in the background and is done by the end of the reply holds nothing up.
/// Claude only stays a moment longer to hear about it.
#[test]
fn work_that_ended_during_the_reply_does_not_ask() -> Result<()> {
    let (_f, dir, mut app, ctx) = stand_in()?;
    let (_, mut grant) = chat(&mut app, &ctx)?;
    grant.at_once = true;
    app.desk.session_mut().order.profiles[0].mode = "bypassPermissions".into();
    send(&mut app, &ctx, Provider::Claude, "bg-early")?;
    let shop = model::normalise(dir.path())?.join("shop");
    ask(&grant, &shop);
    until(&mut app, &ctx, |app| app.jobs.is_empty());
    step(&mut app, &ctx);
    let end = Instant::now() + Duration::from_secs(60);
    while app.keeping.is_none() && Instant::now() < end {
        step(&mut app, &ctx);
        thread::sleep(Duration::from_millis(5));
    }
    wait_while(&mut app, &ctx, |app| app.keeping.is_some());
    assert_eq!((at(&app, 0), app.notice.as_str()), (&*shop, ""));
    Ok(())
}

/// What the person says later may be that the files stay.
#[test]
fn a_correction_or_a_new_message_takes_the_automatic_move_back() -> Result<()> {
    let (_f, dir, mut app, ctx) = stand_in()?;
    let (from, mut grant) = chat(&mut app, &ctx)?;
    grant.at_once = true;
    let claude = Provider::Claude;
    app.desk.session_mut().order.profiles[0].mode = "bypassPermissions".into();
    let shop = model::normalise(dir.path())?.join("shop");
    // The agent finds the place before the correction, or while that is on its way.
    for before in [true, false] {
        send(&mut app, &ctx, claude, "steer-read")?;
        if before {
            ask(&grant, &shop);
            step(&mut app, &ctx);
        }
        // The only correction that the stand-in reads.
        app.desk.session_mut().draft.text = "Use dry run".into();
        until(&mut app, &ctx, |app| {
            let job = app.jobs.get(&0);
            job.is_some_and(|job| job.steer_input(app.desk.session(), None).is_ok())
        });
        app.steer_now()?;
        if !before {
            ask(&grant, &shop);
        }
        until(&mut app, &ctx, idle);
        for _ in 0..3 {
            step(&mut app, &ctx);
        }
        assert!(!app.desk.session().paused && !app.places.is_empty());
        assert!(app.keeping.is_none() && from.exists(), "{before}");
    }

    // The same for a message that is sent while something open holds the move back.
    ask(&grant, &shop);
    app.dialog = Dialog::Setup;
    step(&mut app, &ctx);
    send(&mut app, &ctx, claude, "Leave them here")?;
    app.dialog = Dialog::None;
    until(&mut app, &ctx, idle);
    for _ in 0..3 {
        step(&mut app, &ctx);
    }
    assert!(app.keeping.is_none() && from.exists() && !shop.exists());

    // And for what is not sent yet. Enter does nothing while the agent works.
    ask(&grant, &shop);
    app.desk.session_mut().draft.text = "No, leave".into();
    step(&mut app, &ctx);
    app.desk.session_mut().draft = Default::default();
    step(&mut app, &ctx);
    assert!(app.keeping.is_none());

    // Or for another folder, which is chosen too early.
    send(&mut app, &ctx, claude, "stop")?;
    let other = shop.with_file_name("other");
    ask(&grant, &shop);
    step(&mut app, &ctx);
    app.keep_chosen(&ctx, Some(other.clone()), true);
    let why = "Finish active work";
    assert!(app.notice.starts_with(why), "{}", app.notice);
    app.jobs[&0].stop();
    until(&mut app, &ctx, idle);
    app.desk.session_mut().paused = false;
    app.notice.clear();
    for _ in 0..3 {
        step(&mut app, &ctx);
    }
    assert!(app.keeping.is_none() && !shop.exists() && !other.exists());

    // The agent has read all that and finds the place again.
    ask(&grant, &shop);
    step(&mut app, &ctx);
    wait_while(&mut app, &ctx, |app| app.keeping.is_some());
    assert_eq!((at(&app, 0), app.notice.as_str()), (&*shop, ""));
    Ok(())
}

/// So may an answer to a question of the agent.
#[test]
fn an_answer_takes_the_automatic_move_back() -> Result<()> {
    let (_f, dir, mut app, ctx) = stand_in()?;
    ctx.enable_accesskit();
    let (from, mut grant) = chat(&mut app, &ctx)?;
    grant.at_once = true;
    app.desk.session_mut().order.profiles[0].mode = "bypassPermissions".into();
    let shop = model::normalise(dir.path())?.join("shop");
    send(&mut app, &ctx, Provider::Claude, "question")?;
    ask(&grant, &shop);
    step(&mut app, &ctx);
    until(&mut app, &ctx, |app| {
        app.jobs.get(&0).is_some_and(Job::waiting_on_user)
    });
    settled(&mut app, &ctx, SIZE, 1.);
    let mut out = settled(&mut app, &ctx, SIZE, 2.);
    for button in ["Src", "Tests", "Send answers"] {
        out = click(&mut app, &ctx, SIZE, label_pos(&out, button));
    }
    until(&mut app, &ctx, idle);
    for _ in 0..3 {
        step(&mut app, &ctx);
    }
    assert!(!app.desk.session().paused && !app.places.is_empty());
    assert!(app.keeping.is_none() && from.exists() && !shop.exists());
    Ok(())
}

/// The person read a path. The files go there or nowhere.
#[cfg(unix)]
#[test]
fn a_place_that_became_a_link_is_not_taken() -> Result<()> {
    let (_f, dir, mut app, ctx) = stand_in()?;
    ctx.enable_accesskit();
    let (from, grant) = chat(&mut app, &ctx)?;
    let root = model::normalise(dir.path())?;
    let (shop, other) = (root.join("shop"), root.join("other"));
    ask(&grant, &shop);
    step(&mut app, &ctx);
    std::fs::create_dir(&other)?;
    std::os::unix::fs::symlink(&other, &shop)?;
    let out = settled(&mut app, &ctx, SIZE, 1.);
    click(&mut app, &ctx, SIZE, button_pos(&out, "Keep in shop"));
    assert!(app.keeping.is_none() && from.exists());
    assert_eq!(
        app.notice,
        "shop is a link now. Choose the folder yourself."
    );
    assert_eq!(other.read_dir()?.count(), 0);
    Ok(())
}

#[test]
fn a_chat_works_where_no_servers_are_allowed() -> Result<()> {
    let (f, _dir, mut app, ctx) = stand_in()?;
    // An organisation that allows no servers must not lose its chats.
    std::fs::write(f.root.join("no-servers"), "")?;
    send(&mut app, &ctx, Provider::Claude, "Hello")?;
    until(&mut app, &ctx, idle);
    let last = app.desk.session().history.last().unwrap();
    assert!(last.author == "Claude" && !last.failed, "{}", last.body);
    Ok(())
}

/// Every message waits for the tools first, and that must not hide why Claude gave up.
#[test]
fn a_conversation_that_does_not_open_says_why() -> Result<()> {
    let (_f, _dir, mut app, ctx) = stand_in()?;
    app.desk.session_mut().threads[0].id = Some("broken".into());
    send(&mut app, &ctx, Provider::Claude, "Hello")?;
    until(&mut app, &ctx, |app| app.jobs.is_empty());
    let last = app.desk.session().history.last().unwrap();
    let why = "Failed to resume session: broken";
    assert!(last.failed && last.body.contains(why), "{}", last.body);
    Ok(())
}

/// A real agent looks something up, finds the tool for the files and does not claim too much.
#[test]
#[ignore = "Uses two real turns of the CLI in INITD_LIVE_CHAT and a signed-in subscription"]
fn signed_in_agent_knows_initd_and_finds_a_place() -> Result<()> {
    let cli = std::env::var("INITD_LIVE_CHAT").context("Set INITD_LIVE_CHAT to opt in")?;
    std::env::var("INITD_TEST_MCP_EXE").context("Set INITD_TEST_MCP_EXE to an initd program")?;
    let p = BOTH.into_iter().find(|p| p.cli() == cli);
    let p = p.context("No such CLI")?;
    let (dir, mut app, ctx) = app()?;
    ctx.enable_accesskit();
    live_chat::setup(&mut app, p)?;
    let last = |app: &App| app.desk.session().history.last().unwrap().body.clone();
    let ask = "How do I give this chat its own Git worktree in this app? Answer in one sentence with the exact name of the menu entry.";
    send(&mut app, &ctx, p, ask)?;
    until(&mut app, &ctx, idle);
    println!("{} · {}", p.name(), last(&app));
    assert!(last(&app).contains("Switch to worktree"), "{}", last(&app));

    let from = app.desk.session().folders[0].clone();
    std::fs::write(from.join("notes.md"), "Notes")?;
    let shop = model::normalise(dir.path())?.join("shop");
    let ask = format!("Put this project into {}, please.", shop.display());
    send(&mut app, &ctx, p, &ask)?;
    until(&mut app, &ctx, idle);
    println!("{} · {}", p.name(), last(&app));
    assert!(from.join("notes.md").exists() && !shop.exists());
    step(&mut app, &ctx);
    app.refresh(&ctx, 0);
    wait_while(&mut app, &ctx, |app| app.explorer[&0].loading);
    let out = settled(&mut app, &ctx, SIZE, 1.);
    click(&mut app, &ctx, SIZE, button_pos(&out, "Keep in shop"));
    wait_while(&mut app, &ctx, |app| app.keeping.is_some());
    assert_eq!((at(&app, 0), app.notice.as_str()), (&*shop, ""));
    assert_eq!(std::fs::read_to_string(shop.join("notes.md"))?, "Notes");
    Ok(())
}

pub(super) fn shots(
    ctx: &Context,
    draw: &mut impl FnMut(&mut App, &str, [u32; 2]) -> Result<()>,
) -> Result<()> {
    let (_f, _dir, mut app, _) = stand_in()?;
    let (_, grant) = chat(&mut app, ctx)?;
    app.desk.session_mut().history.pop();
    let text = "The shop has a cart, its settings and some notes. It fits well in `~/shop`. Press **Keep in shop** below, and the files and this chat go there.";
    let reply = Entry::output("Claude", text);
    app.desk.session_mut().history.push(reply);
    let home = std::env::home_dir().context("No home folder")?;
    let to = home.join("shop");
    ask(&grant, &to);
    app.suggested_places(ctx);
    draw(&mut app, "loose-place", SIZE)?;
    draw(&mut app, "loose-place-small", [680, 480])?;
    app.desk.session_mut().interrupted = true;
    draw(&mut app, "loose-place-held", SIZE)
}
