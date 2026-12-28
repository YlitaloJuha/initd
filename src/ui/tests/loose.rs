//! Chats that start without a folder, and how their files get one.
use super::background::{idle, send, stand_in, until};
use super::*;
use crate::workspace::loose as scratch;

const SIZE: [u32; 2] = [1100, 720];

fn began(app: &mut App, ctx: &Context) -> Result<PathBuf> {
    app.desk.session_mut().folders.clear();
    send(app, ctx, Provider::Claude, "Plan a small shop")?;
    until(app, ctx, idle);
    let s = app.desk.session();
    assert_eq!(s.folders.len(), 1, "{}", app.notice);
    Ok(s.folders[0].clone())
}

fn answer(app: &App) -> &Entry {
    let mut said = app.desk.session().history.iter().rev();
    said.find(|e| e.author == "Claude").expect("an answer")
}

fn moved(app: &mut App, ctx: &Context) {
    wait_while(app, ctx, |app| app.keeping.is_some());
}

#[test]
fn a_chat_without_a_folder_starts_at_once_and_its_files_move_when_asked() -> Result<()> {
    let (f, dir, mut app, ctx) = stand_in()?;
    ctx.enable_accesskit();
    let temporary = began(&mut app, &ctx)?;
    assert!(scratch::is(&temporary) && temporary.starts_with(model::normalise(&app.store.dir)?));
    assert!(!answer(&app).failed, "{}", answer(&app).body);
    assert!(app.desk.session().threads[0].id.is_some());
    // It is the chat that has a name, not its folder.
    assert_eq!(
        session_tabs::tab_name(app.desk.session()),
        "Plan a small shop"
    );

    std::fs::create_dir_all(temporary.join("src"))?;
    std::fs::write(temporary.join("src/cart.rs"), "cart")?;
    app.refresh(&ctx, 0);
    wait_while(&mut app, &ctx, |app| app.explorer[&0].loading);
    let out = settled(&mut app, &ctx, SIZE, 1.);
    let files = app.explorer[&0].workspace.files.len();
    assert!(mentions(&out, "in a temporary folder"), "{files}");
    button_pos(&out, "Keep these files in a folder of your own");
    let later = button_pos(&out, "Later");
    let menu = click(&mut app, &ctx, SIZE, button_pos(&out, "Keep files…"));
    label_pos(&menu, "New folder…");
    label_pos(&menu, "Existing folder…");
    let out = click(&mut app, &ctx, SIZE, later);
    let out = match shows(&out, "Keep files…") {
        // The first click only closed the menu.
        true => click(&mut app, &ctx, SIZE, later),
        false => out,
    };
    assert!(!shows(&out, "Keep files…"));

    // Another chat on the same folder goes along.
    app.new_chat(&ctx, true);
    app.activate(&ctx, 0);
    let s = app.desk.session_mut();
    let file = temporary.join("src/cart.rs");
    s.draft.references = vec![("src/cart.rs".into(), file.clone())];
    let shop = model::normalise(dir.path())?.join("shop");
    app.keep_in(&ctx, shop.clone(), true)?;
    for i in [1, 0] {
        app.activate(&ctx, i);
        let error = send(&mut app, &ctx, Provider::Claude, "Go on").unwrap_err();
        assert!(error.to_string().contains("have moved"), "{error}");
        app.desk.session_mut().draft.text.clear();
    }
    moved(&mut app, &ctx);
    assert_eq!(app.notice, "");
    assert!(!temporary.exists());
    assert_eq!(std::fs::read_to_string(shop.join("src/cart.rs"))?, "cart");
    for s in &app.desk.sessions {
        assert_eq!(s.folders, std::slice::from_ref(&shop));
        assert!(!s.loose() && s.moved.as_ref() == Some(&temporary));
    }
    let s = app.desk.session();
    assert_eq!(s.draft.references[0].1, shop.join("src/cart.rs"));
    // A link in an earlier answer leads to the file where it is now.
    assert_eq!(app.session_file(file)?, shop.join("src/cart.rs"));

    // The new conversation learns what was said, and only once.
    assert!(s.threads[0].id.is_none());
    let order = app.desk.chat_order(s);
    let (to, text) = s.chat_draft(&order).group.expect("the recent text");
    assert!(to == Provider::Claude && text.contains("Plan a small shop"));
    let codex = app.desk.order_on(s, Route::Single(Provider::Codex));
    assert!(s.chat_draft(&codex).group.is_none(), "it was never asked");
    send(&mut app, &ctx, Provider::Claude, "Go on")?;
    until(&mut app, &ctx, idle);
    assert!(!answer(&app).failed, "{}", answer(&app).body);
    let s = app.desk.session();
    assert!(s.threads[0].id.is_some());
    assert!(s.chat_draft(&order).group.is_none());

    // All of it is still known after a restart.
    app.save_now();
    let app = restart(app)?;
    assert_eq!(app.desk.sessions[0].moved, Some(temporary));
    drop(f);
    Ok(())
}

#[test]
fn a_message_that_cannot_be_sent_leaves_no_folder_behind() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    app.desk.session_mut().draft.text = "Hello".into();
    assert!(app.submit(&ctx, false).is_err());
    let s = app.desk.session();
    assert!(s.folders.is_empty() && s.draft.text == "Hello");
    let left = std::fs::read_dir(app.store.dir.join("initd-scratch"))?;
    assert_eq!(left.count(), 0);
    Ok(())
}

#[test]
fn files_stay_in_the_temporary_folder_when_they_cannot_move() -> Result<()> {
    let (_f, dir, mut app, ctx) = stand_in()?;
    let temporary = began(&mut app, &ctx)?;
    std::fs::write(temporary.join("notes.md"), "Notes")?;
    let taken = model::normalise(dir.path())?.join("taken");
    std::fs::create_dir(&taken)?;
    std::fs::write(taken.join("notes.md"), "Mine")?;
    let error = app.keep_in(&ctx, taken.clone(), true).unwrap_err();
    assert!(error.to_string().contains("there already"), "{error}");
    app.keep_in(&ctx, taken.clone(), false)?;
    moved(&mut app, &ctx);
    assert!(app.notice.contains("Nothing was moved"), "{}", app.notice);
    assert_eq!(app.desk.session().folders, std::slice::from_ref(&temporary));
    assert_eq!(std::fs::read_to_string(taken.join("notes.md"))?, "Mine");

    // Not while an agent works there, also from another chat.
    app.new_chat(&ctx, true);
    running(&mut app, &ctx, Provider::Codex, vec![], 5);
    app.activate(&ctx, 0);
    let shop = dir.path().join("shop");
    assert!(app.keep_in(&ctx, shop.clone(), true).is_err());
    assert!(!shop.exists() && temporary.join("notes.md").is_file());
    Ok(())
}

/// What was said before the move is known after it, with the real CLIs.
#[test]
#[ignore = "Uses two real turns of the CLI in INITD_LIVE_CHAT and a signed-in subscription"]
fn signed_in_chat_goes_on_in_its_new_folder() -> Result<()> {
    let cli = std::env::var("INITD_LIVE_CHAT").context("Set INITD_LIVE_CHAT to opt in")?;
    let p = BOTH.into_iter().find(|p| p.cli() == cli);
    let p = p.context("No such CLI")?;
    let (dir, mut app, ctx) = app()?;
    live_chat::setup(&mut app, p)?;
    let code = uuid::Uuid::new_v4().simple().to_string()[..10].to_owned();
    let first = format!("Remember the code {code}. Reply only with OK. Do not use any tools.");
    send(&mut app, &ctx, p, &first)?;
    until(&mut app, &ctx, idle);
    let last = |app: &App| app.desk.session().history.last().unwrap().body.clone();
    println!("{} · {}", p.name(), last(&app));
    std::fs::write(app.desk.session().folders[0].join("notes.md"), "Notes")?;
    let shop = model::normalise(dir.path())?.join("shop");
    app.keep_in(&ctx, shop.clone(), true)?;
    moved(&mut app, &ctx);
    assert_eq!(app.desk.session().folders, std::slice::from_ref(&shop));
    let second = "Reply only with the code from my earlier message. Do not use any tools.";
    send(&mut app, &ctx, p, second)?;
    until(&mut app, &ctx, idle);
    println!("{} · {}", p.name(), last(&app));
    assert!(last(&app).contains(&code), "{}", last(&app));
    Ok(())
}

pub(super) fn shots(
    ctx: &Context,
    draw: &mut impl FnMut(&mut App, &str, [u32; 2]) -> Result<()>,
) -> Result<()> {
    let (_f, _dir, mut app, _) = stand_in()?;
    app.desk.session_mut().folders.clear();
    app.desk.session_mut().draft.text = "Plan a small shop".into();
    draw(&mut app, "loose-start", SIZE)?;
    let temporary = began(&mut app, ctx)?;
    for (name, text) in [
        ("cart.rs", "cart"),
        ("notes.md", "Notes"),
        ("shop.toml", ""),
    ] {
        std::fs::write(temporary.join(name), text)?;
    }
    app.desk.session_mut().history.pop();
    let text = "I made a small shop with a cart, its settings and some notes.";
    app.desk
        .session_mut()
        .history
        .push(Entry::output("Claude", text));
    app.refresh(ctx, 0);
    wait_while(&mut app, ctx, |app| app.explorer[&0].loading);
    draw(&mut app, "loose-files", SIZE)?;
    std::fs::write(temporary.join("total.rs"), "total")?;
    app.refresh(ctx, 0);
    wait_while(&mut app, ctx, |app| app.explorer[&0].loading);
    draw(&mut app, "loose-refresh", SIZE)
}
