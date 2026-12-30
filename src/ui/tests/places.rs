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
    // Another chat has nothing to do with it.
    app.new_chat(&ctx, false);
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
    Ok(())
}

#[test]
fn a_mode_that_never_asks_moves_the_files_after_the_reply() -> Result<()> {
    let (_f, dir, mut app, ctx) = stand_in()?;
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

    // Never under a running agent, or before a message that waits.
    send(&mut app, &ctx, Provider::Claude, "stop")?;
    ask(&grant, &root.join("shop"));
    for _ in 0..5 {
        step(&mut app, &ctx);
    }
    assert!(!app.jobs.is_empty() && app.keeping.is_none());
    app.jobs[&0].stop();
    until(&mut app, &ctx, |app| app.jobs.is_empty());
    app.desk.session_mut().interrupted = false;
    step(&mut app, &ctx);
    wait_while(&mut app, &ctx, |app| app.keeping.is_some());
    assert_eq!(app.notice, "");
    assert_eq!(at(&app, 0), root.join("shop"));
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
    assert!(app.keeping.is_none() && from.exists());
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
    assert!(app.notice.contains("did not move"), "{}", app.notice);
    app.desk.session_mut().interrupted = false;
    step(&mut app, &ctx);
    assert!(app.keeping.is_none());
    Ok(())
}

/// The guidance goes with a message of the window, and only where the tool does.
#[test]
fn a_message_says_where_the_agent_works() -> Result<()> {
    let (f, _dir, mut app, ctx) = stand_in()?;
    // An organisation that allows no servers must not lose its chats.
    std::fs::write(f.root.join("no-servers"), "")?;
    send(&mut app, &ctx, Provider::Claude, "Hello")?;
    until(&mut app, &ctx, idle);
    let last = app.desk.session().history.last().unwrap();
    assert!(last.author == "Claude" && !last.failed, "{}", last.body);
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
