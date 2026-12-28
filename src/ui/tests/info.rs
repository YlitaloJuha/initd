//! The session info above the message box.
use super::commit_files::{now, place, press};
use super::commits::{SIZE, changes, wait_for};
use super::provider_messages::Draw;
use super::*;
use crate::model::{Connector, Link};
use crate::workspace::fixture_git;
use std::fs;

const OPEN: &str = "Session info";

fn list(all: &[(&str, Link)]) -> Option<Vec<Connector>> {
    Some(
        all.iter()
            .map(|(name, link)| ((*name).into(), *link))
            .collect(),
    )
}

/// A chat that has changed files in its project and knows the connectors of both providers.
fn shop() -> Result<(tempfile::TempDir, PathBuf, App, Context)> {
    let (dir, shop, mut app, ctx) = changes()?;
    app.sidebar = false;
    for info in &mut app.setup.info {
        info.signed_in = true;
    }
    app.dispatch(&ctx);
    fixture_git(&shop, &["switch", "-qc", "free-shipping"])?;
    fs::write(shop.join(".env"), "SHOP_KEY=example\n")?;
    fs::create_dir_all(shop.join(".git/info"))?;
    fs::write(shop.join(".git/info/exclude"), ".env\n")?;
    app.explorer.get_mut(&0).unwrap().workspace = workspace::scan(vec![shop.clone()]);
    let s = app.desk.session_mut();
    s.title = "Free shipping".into();
    let mut reply = |ask: &str, author: &str, text: &str, files: &[&str]| {
        s.history.push(asked(format!("You  ·  {author}"), ask));
        let mut entry = Entry::output(author, text);
        entry.files = files.iter().map(|file| shop.join(file)).collect();
        s.history.push(entry);
    };
    reply(
        "Note the prices and where the key goes.",
        "Codex",
        "The prices are in a list now, and the key has its place.",
        &["price list.txt", ".env", "README.md"],
    );
    reply(
        "Make shipping free from €50.",
        "Claude",
        "Orders of **€50 or more** now ship for free. The rate for zone 3 went up as agreed.",
        &[
            "src/checkout.ts",
            "src/cart.ts",
            "src/shipping/rates/international-express.ts",
            "tests/cart.test.ts",
        ],
    );
    s.connectors = [
        list(&[
            ("claude.ai Google Drive", Link::Connected),
            ("github", Link::Connected),
            ("docs", Link::Connected),
        ]),
        list(&[("github", Link::Connected), ("linear", Link::Connected)]),
    ];
    ctx.enable_accesskit();
    Ok((dir, shop, app, ctx))
}

/// Rendered by `previews` with INITD_SHOTS=info-….
pub(super) fn shots(draw: Draw) -> Result<()> {
    use crate::store::Scheme::{Dark, Light};
    let more = [("sentry", Link::Connected), ("notion", Link::Connected)];
    const WIDE: [u32; 2] = [1100, 760];
    for (name, scheme, size) in [
        ("closed", Dark, WIDE),
        ("waiting", Dark, WIDE),
        ("dark", Dark, WIDE),
        ("light", Light, WIDE),
        ("first", Dark, WIDE),
        ("signin", Dark, WIDE),
        ("narrow", Dark, [560, 560]),
        ("folders", Light, WIDE),
    ] {
        let (_dir, shop, mut app, _) = self::shop()?;
        app.desk.appearance.scheme = scheme;
        let s = app.desk.session_mut();
        s.connectors[1]
            .as_mut()
            .unwrap()
            .extend(list(&more).unwrap());
        match name {
            "first" => {
                s.history.clear();
                s.connectors = [None, None];
            }
            "waiting" => s.connectors[1] = None,
            "signin" => {
                s.connectors[0] = list(&[
                    ("claude.ai Google Drive", Link::SignIn),
                    ("github", Link::Connected),
                    ("docs", Link::Connected),
                ]);
                s.connectors[1] = list(&[("github", Link::Connected), ("linear", Link::Failed)]);
                s.connectors[1]
                    .as_mut()
                    .unwrap()
                    .extend(list(&more).unwrap());
            }
            "closed" => {
                // Without the mentions another row is beside the button.
                app.setup.info[1].signed_in = false;
                s.draft.text = "Round the rate for zone 3 to whole cents. ".repeat(8);
            }
            "folders" => {
                let tree = shop.with_file_name("storefront-express");
                let path = tree.to_string_lossy().into_owned();
                fixture_git(&shop, &["worktree", "add", "-qb", "express-rates", &path])?;
                fs::write(tree.join("src/checkout.ts"), "export const shipping = 0;\n")?;
                let folders = model::folders(&[shop, tree])?;
                s.folders = folders.clone();
                app.explorer.get_mut(&0).unwrap().workspace = workspace::scan(folders);
            }
            _ => {}
        }
        app.info.show = name != "closed";
        draw(&mut app, &format!("info-{name}"), size)?;
    }
    Ok(())
}

/// Everything a screen reader finds, with where it is.
fn named(out: &egui::FullOutput) -> Vec<(String, egui::accesskit::Rect)> {
    let tree = out.platform_output.accesskit_update.as_ref().unwrap();
    let nodes = tree.nodes.iter().map(|(_, node)| node);
    // A text has its words as the value, a control as the label.
    let nodes = nodes.filter_map(|n| Some((n.label().or(n.value())?.to_owned(), n.bounds()?)));
    nodes.collect()
}

fn has(out: &egui::FullOutput, name: &str) -> bool {
    named(out).iter().any(|(label, _)| label == name)
}

fn open(app: &mut App, ctx: &Context) -> egui::FullOutput {
    press(app, ctx, SIZE, OPEN);
    // The lines come with everything else that is read in the background.
    wait_for(app, ctx, "+6");
    now(app, ctx, SIZE)
}

/// The top edge of the message box.
fn edge(out: &egui::FullOutput) -> f32 {
    let button = named(out).into_iter().find(|(name, _)| name == OPEN);
    button.unwrap().1.y0 as f32 - 10.
}

fn is_open(out: &egui::FullOutput) -> bool {
    shows(out, "Changes") && shows(out, "Manage")
}

fn focused(out: &egui::FullOutput) -> Option<String> {
    let tree = out.platform_output.accesskit_update.as_ref().unwrap();
    let node = tree.nodes.iter().find(|(id, _)| *id == tree.focus);
    node.and_then(|(_, n)| n.label().map(str::to_owned))
}

fn hit(app: &mut App, ctx: &Context, event: egui::Event) -> egui::FullOutput {
    let t = ctx.input(|i| i.time);
    frame(app, ctx, SIZE, t + 0.1, vec![event]);
    now(app, ctx, SIZE)
}

#[test]
fn it_opens_above_the_message_box_and_closes_without_moving_anything() -> Result<()> {
    let (_dir, _shop, mut app, ctx) = shop()?;
    let hint = "Ask anything. @ files, / skills and commands";
    let answer = "The prices are in a list now, and the key has its place.";
    let before = now(&mut app, &ctx, SIZE);
    let places = |out: &egui::FullOutput| [label_pos(out, hint), label_pos(out, answer)];
    let out = open(&mut app, &ctx);
    assert!(is_open(&out));
    assert_eq!(places(&out), places(&before));
    let top = edge(&out);
    for text in ["storefront", "Connectors", "README.md", "+6"] {
        assert!(label_pos(&out, text).y < top, "{text}");
    }
    let commit = named(&out).into_iter().find(|(name, _)| name == "Commit…");
    assert!(commit.unwrap().1.y1 < f64::from(top));

    // A screen reader hears the lines as well.
    assert!(has(&out, "Changes · +6 −8"));

    // The button, a click elsewhere and Escape close it.
    assert!(!is_open(&press(&mut app, &ctx, SIZE, OPEN)));
    let t = ctx.input(|i| i.time);
    frame(&mut app, &ctx, SIZE, t + 0.1, typed("Many "));
    assert!(is_open(&open(&mut app, &ctx)));
    let elsewhere = label_pos(&before, answer);
    click(&mut app, &ctx, SIZE, elsewhere);
    assert!(!is_open(&now(&mut app, &ctx, SIZE)));
    assert!(is_open(&open(&mut app, &ctx)));
    assert!(!is_open(&hit(&mut app, &ctx, key(Key::Escape))));
    // The message box is ready to write in again.
    let t = ctx.input(|i| i.time);
    frame(&mut app, &ctx, SIZE, t + 0.1, typed("Thanks"));
    assert_eq!(app.desk.session().draft.text, "Many Thanks");
    Ok(())
}

#[test]
fn it_works_with_the_keyboard_alone() -> Result<()> {
    let (_dir, shop, mut app, ctx) = shop()?;
    now(&mut app, &ctx, SIZE);
    // As a screen reader gives the button the focus.
    let out = now(&mut app, &ctx, SIZE);
    let tree = out.platform_output.accesskit_update.as_ref().unwrap();
    let button = tree.nodes.iter().find(|(_, n)| n.label() == Some(OPEN));
    let request = egui::accesskit::ActionRequest {
        action: egui::accesskit::Action::Focus,
        target: button.unwrap().0,
        data: None,
    };
    hit(&mut app, &ctx, egui::Event::AccessKitActionRequest(request));
    assert_eq!(focused(&now(&mut app, &ctx, SIZE)).as_deref(), Some(OPEN));
    hit(&mut app, &ctx, key(Key::Enter));
    let out = wait_for(&mut app, &ctx, "+6");
    let folder = format!("Show {} in Files", shop.display());
    assert_eq!(focused(&out), Some(folder));
    let out = hit(&mut app, &ctx, key(Key::Escape));
    assert!(!is_open(&out));
    assert_eq!(focused(&out).as_deref(), Some(OPEN));
    Ok(())
}

#[test]
fn folders_open_and_paths_and_branches_are_copied() -> Result<()> {
    let (_dir, shop, mut app, ctx) = shop()?;
    let out = open(&mut app, &ctx);
    let at = named(&out);
    let middle = |name: &str| {
        let r = at.iter().find(|(label, _)| label.starts_with(name));
        let r = r.unwrap_or_else(|| panic!("no {name}")).1;
        egui::pos2((r.x0 + r.x1) as f32 / 2., (r.y0 + r.y1) as f32 / 2.)
    };
    let path = shop.to_string_lossy();
    for (name, text) in [
        ("Copy branch name free-shipping", "free-shipping"),
        ("Copy path", &*path),
    ] {
        let at = middle(name);
        let out = tap(&mut app, &ctx, SIZE, at, egui::PointerButton::Primary);
        assert_eq!(copied(&out), Some(text));
    }
    // It stays open after copying.
    let folder = middle(&format!("Show {path}"));
    assert!(is_open(&now(&mut app, &ctx, SIZE)));
    click(&mut app, &ctx, SIZE, folder);
    assert!(app.sidebar && app.tab == Tab::Files);
    assert!(!is_open(&now(&mut app, &ctx, SIZE)));
    Ok(())
}

#[test]
fn connectors_show_whose_they_are_and_what_they_need() -> Result<()> {
    let (_dir, _shop, mut app, ctx) = shop()?;
    app.desk.session_mut().connectors = [None, None];
    let out = open(&mut app, &ctx);
    // The chat has replies, but no conversation to go on with.
    label_pos(&out, "Shown after the first message");
    app.desk.session_mut().threads[0].id = Some("thread".into());
    label_pos(&now(&mut app, &ctx, SIZE), "Shown after the next message");

    let s = app.desk.session_mut();
    s.connectors[0] = list(&[
        ("github", Link::Connected),
        ("plugin:notes:notes", Link::Connected),
        ("plugin:notes:search", Link::Off),
        ("claude.ai drive", Link::SignIn),
    ]);
    // Codex has not answered in this chat yet.
    let out = now(&mut app, &ctx, SIZE);
    assert!(has(&out, "Codex · Shown after the first message"));
    let s = app.desk.session_mut();
    s.connectors[1] = list(&[("github", Link::Failed), ("notes", Link::Connected)]);
    let out = now(&mut app, &ctx, SIZE);
    assert!(!mentions(&out, "Shown after"));
    let rows = |out: &egui::FullOutput| -> Vec<String> {
        let mut rows = named(out);
        rows.retain(|(name, _)| name.contains(" · C"));
        rows.sort_by(|a, b| a.1.y0.total_cmp(&b.1.y0));
        rows.into_iter().map(|(name, _)| name).collect()
    };
    // Those with a problem come first, and the rest waits behind a click.
    let few = rows(&out);
    let out = press(&mut app, &ctx, SIZE, "Show more, connectors");
    assert_eq!(few, rows(&out)[..3]);
    assert_eq!(
        rows(&out),
        [
            "drive · Claude · Sign-in needed. Open Plugins",
            "github · Codex · Failed to start. Run codex in a terminal and use /mcp",
            "github · Claude · Connected",
            "notes · Claude and Codex · Connected",
            "notes · search · Claude · Turned off",
        ]
    );
    // Plugins only has the sign-in, so what failed does not lead there.
    let failed = named(&out).into_iter().find(|(name, _)| *name == few[1]);
    let r = failed.unwrap().1;
    let at = egui::pos2(r.x0 as f32 + 60., (r.y0 + r.y1) as f32 / 2.);
    click(&mut app, &ctx, SIZE, at);
    assert!(app.dialog == Dialog::None && is_open(&now(&mut app, &ctx, SIZE)));
    press(&mut app, &ctx, SIZE, &few[0]);
    assert!(app.dialog == Dialog::Plugins);
    app.dialog = Dialog::None;
    open(&mut app, &ctx);
    press(&mut app, &ctx, SIZE, "Manage");
    assert!(app.dialog == Dialog::Plugins);
    app.dialog = Dialog::None;

    // Both answered and have none, so there is nothing to say.
    app.desk.session_mut().connectors = [Some(vec![]), Some(vec![])];
    press(&mut app, &ctx, SIZE, OPEN);
    let out = wait_for(&mut app, &ctx, "+6");
    assert!(!shows(&out, "Connectors") && !shows(&out, "Manage"));
    Ok(())
}

#[test]
fn files_open_in_initd_but_never_those_with_keys() -> Result<()> {
    let (_dir, shop, mut app, ctx) = shop()?;
    fs::create_dir(shop.join("notes"))?;
    let extra = ["a.md", "b.md", "notes/a.md"].map(|name| shop.join(name));
    for file in &extra {
        fs::write(file, "Tea\n")?;
    }
    let mut entry = Entry::output("Codex", "Three notes.");
    entry.files = extra.to_vec();
    app.desk.session_mut().history.push(entry);
    press(&mut app, &ctx, SIZE, OPEN);
    let out = wait_for(&mut app, &ctx, "Show more");
    // Neither the one that was deleted nor those of earlier replies are among the first.
    for (name, shown) in [
        ("a.md", true),
        ("cart.test.ts", false),
        ("README.md", false),
    ] {
        assert_eq!(shows(&out, name), shown, "{name}");
    }
    // Only files with the same name say where they are.
    assert!(shows(&out, "a.mdnotes") && shows(&out, "checkout.ts"));
    let out = press(&mut app, &ctx, SIZE, "Show more, files");
    assert!(!mentions(&out, "cart.test.ts"));
    label_pos(&out, "README.md");
    assert!(has(&out, ".env. Usually holds keys or passwords"));
    let keys = label_pos(&out, ".env");
    click(&mut app, &ctx, SIZE, keys);
    let out = now(&mut app, &ctx, SIZE);
    assert!(app.explorer[&0].docs.is_empty() && is_open(&out));
    press(
        &mut app,
        &ctx,
        SIZE,
        &shop.join("README.md").to_string_lossy(),
    );
    wait_while(&mut app, &ctx, |app| app.explorer[&0].docs.is_empty());
    assert_eq!(app.explorer[&0].docs[0].path, shop.join("README.md"));
    assert!(!is_open(&now(&mut app, &ctx, SIZE)));
    Ok(())
}

#[test]
fn changes_lead_to_review_and_commit() -> Result<()> {
    let (_dir, shop, mut app, ctx) = shop()?;
    // The first change in the list, and one that must not come up by itself.
    fs::write(shop.join(".git/info/exclude"), "")?;
    app.refresh(&ctx, 0);
    wait_while(&mut app, &ctx, |app| app.explorer[&0].loading);
    press(&mut app, &ctx, SIZE, OPEN);
    wait_for(&mut app, &ctx, "+7");
    press(&mut app, &ctx, SIZE, "Review");
    assert!(app.dialog == Dialog::Review);
    let out = now(&mut app, &ctx, SIZE);
    assert!(!mentions(&out, "SHOP_KEY"));
    app.dialog = Dialog::None;
    press(&mut app, &ctx, SIZE, OPEN);
    wait_for(&mut app, &ctx, "+7");
    press(&mut app, &ctx, SIZE, "Commit…");
    assert!(app.dialog == Dialog::Review);
    let t = ctx.input(|i| i.time);
    frame(&mut app, &ctx, SIZE, t + 0.1, typed("Ship for free"));
    label_pos(&now(&mut app, &ctx, SIZE), "Ship for free");
    app.dialog = Dialog::None;

    // With nothing but a file that holds keys, the list of changes opens.
    fixture_git(&shop, &["checkout", "-q", "."])?;
    fs::remove_file(shop.join("price list.txt"))?;
    app.refresh(&ctx, 0);
    wait_while(&mut app, &ctx, |app| app.explorer[&0].loading);
    press(&mut app, &ctx, SIZE, OPEN);
    wait_for(&mut app, &ctx, "+1");
    press(&mut app, &ctx, SIZE, "Review");
    assert!(app.dialog == Dialog::None && app.tab == Tab::Changes && app.sidebar);
    Ok(())
}

#[test]
fn it_reads_only_while_it_is_open_and_keeps_the_last_result() -> Result<()> {
    let (_dir, shop, mut app, ctx) = shop()?;
    for _ in 0..3 {
        now(&mut app, &ctx, SIZE);
    }
    assert!(app.info.idle());
    open(&mut app, &ctx);
    // Another program writes. What was read stays until the next look has ended.
    fs::write(shop.join("TODO"), "Tea\nMilk\n")?;
    label_pos(&now(&mut app, &ctx, SIZE), "+6");
    app.info.hurry();
    label_pos(&now(&mut app, &ctx, SIZE), "+6");
    wait_for(&mut app, &ctx, "+8");
    press(&mut app, &ctx, SIZE, OPEN);
    app.info.hurry();
    fs::write(shop.join("TODO"), "Tea\n")?;
    for _ in 0..3 {
        now(&mut app, &ctx, SIZE);
    }
    assert!(!app.info.looking());
    press(&mut app, &ctx, SIZE, OPEN);
    wait_for(&mut app, &ctx, "+7");
    Ok(())
}

#[test]
fn it_leaves_room_for_requests_and_notices_and_belongs_to_one_chat() -> Result<()> {
    let (_dir, _shop, mut app, ctx) = shop()?;
    open(&mut app, &ctx);
    questionnaire(&mut app, &ctx, Provider::Codex);
    let out = now(&mut app, &ctx, SIZE);
    assert!(app.session_jobs(0).any(Job::waiting_on_user));
    assert!(!is_open(&out), "a request closes it");
    press(&mut app, &ctx, SIZE, OPEN);
    now(&mut app, &ctx, SIZE);
    let out = now(&mut app, &ctx, SIZE);
    let top = edge(&out);
    assert!(label_pos(&out, "storefront").y < top);
    app.jobs.clear();
    // A notice stands in the same place, and it is the shorter of the two.
    app.notice = "Images are still saving.".into();
    now(&mut app, &ctx, SIZE);
    let out = now(&mut app, &ctx, SIZE);
    let mut all = named(&out).into_iter();
    let commit = all.find(|(name, _)| name == "Commit…").unwrap().1;
    assert!((commit.y1 as f32) < label_pos(&out, &app.notice).y);
    app.desk.new_session(true);
    app.activate(&ctx, 1);
    let out = now(&mut app, &ctx, SIZE);
    assert!(!is_open(&out) && !shows(&out, "Files from this chat"));
    Ok(())
}

#[test]
fn a_small_window_scrolls_it_and_names_stay_on_one_line() -> Result<()> {
    let (_dir, _shop, mut app, ctx) = shop()?;
    let small = [420, 480];
    now(&mut app, &ctx, small);
    app.info.show = true;
    now(&mut app, &ctx, small);
    let end = Instant::now() + Duration::from_secs(120);
    let out = loop {
        now(&mut app, &ctx, small);
        if app.info.ready() {
            break now(&mut app, &ctx, small);
        }
        assert!(Instant::now() < end);
    };
    let top = edge(&out);
    let folder = label_pos(&out, "storefront");
    assert!(folder.y > 0. && folder.y < top);
    for (name, r) in named(&out) {
        if name.contains("Claude · Connected") {
            assert!(r.x0 >= 0. && r.x1 <= 420., "{name} {r:?}");
        }
    }
    let t = ctx.input(|i| i.time);
    let down = scroll(folder, egui::vec2(0., -2000.));
    frame(&mut app, &ctx, small, t + 0.1, down);
    for i in 0..30 {
        render(&mut app, &ctx, small, t + 0.2 + f64::from(i) * 0.05);
    }
    let out = now(&mut app, &ctx, small);
    assert!(has(&out, "Commit…"));
    assert!(place(&mut app, &ctx, small, "Commit…").y < top);
    Ok(())
}

#[test]
fn the_command_palette_opens_it_with_the_keyboard_on_the_first_row() -> Result<()> {
    let (_dir, shop, mut app, ctx) = shop()?;
    now(&mut app, &ctx, SIZE);
    app.open_palette();
    now(&mut app, &ctx, SIZE);
    let t = ctx.input(|i| i.time);
    frame(&mut app, &ctx, SIZE, t + 0.1, typed("Session info"));
    now(&mut app, &ctx, SIZE);
    hit(&mut app, &ctx, key(Key::Enter));
    let out = wait_for(&mut app, &ctx, "+6");
    let folder = format!("Show {} in Files", shop.display());
    assert_eq!(focused(&out), Some(folder));
    Ok(())
}

#[test]
fn a_sign_in_or_sign_out_forgets_the_connectors_of_that_provider() -> Result<()> {
    let (_dir, _shop, mut app, ctx) = shop()?;
    app.desk.session_mut().threads[0].id = Some("thread".into());
    let hidden = |app: &App| app.desk.session().connectors.clone().map(|l| l.is_none());
    let known = app.desk.session().connectors.clone();
    open(&mut app, &ctx);
    assert_eq!(hidden(&app), [false, false]);
    for signed_in in [false, true] {
        app.desk.session_mut().connectors = known.clone();
        app.setup.info[0].signed_in = signed_in;
        now(&mut app, &ctx, SIZE);
        assert_eq!(hidden(&app), [true, false]);
        let out = now(&mut app, &ctx, SIZE);
        assert!(has(&out, "Claude · Shown after the next message"));
        assert!(!mentions(&out, "Google Drive"));
    }
    // The same after signing in to one server, but not when that failed.
    app.desk.session_mut().connectors = known;
    for (result, cleared) in [(Err("No answer".to_owned()), false), (Ok(()), true)] {
        let server = crate::plugins::Server {
            name: "github".into(),
            plugin: None,
        };
        let stop = app.plugins.begin_sign_in(Provider::Codex, server).unwrap();
        let event = crate::ui::plugins::Event::SignedIn(stop, result);
        app.tx.send(Message::Plugins(Provider::Codex, event))?;
        app.messages(&ctx);
        assert_eq!(hidden(&app), [false, cleared]);
    }
    Ok(())
}

#[test]
fn a_question_stays_in_sight_in_a_low_window() -> Result<()> {
    let (_dir, _shop, mut app, ctx) = shop()?;
    for size in [[790, 570], [900, 640]] {
        app.jobs.clear();
        questionnaire(&mut app, &ctx, Provider::Codex);
        now(&mut app, &ctx, size);
        app.info.show = true;
        for _ in 0..4 {
            now(&mut app, &ctx, size);
        }
        let out = now(&mut app, &ctx, size);
        let info = ctx.memory(|m| m.area_rect(egui::Id::new("session info")));
        let info = info.unwrap();
        assert!(info.height() > 40. && label_pos(&out, "storefront").y > 0.);
        let question = texts(&out).find(|t| t.galley.text().starts_with("Which delivery"));
        assert!(
            info.bottom() <= question.unwrap().pos.y,
            "{size:?} {info:?}"
        );
    }
    Ok(())
}

#[test]
fn a_folder_that_is_gone_has_no_branch_and_nothing_to_commit() -> Result<()> {
    let (_dir, shop, mut app, ctx) = shop()?;
    open(&mut app, &ctx);
    let generation = app.explorer[&0].generation;
    fs::rename(&shop, shop.with_file_name("moved"))?;
    app.info.hurry();
    now(&mut app, &ctx, SIZE);
    wait_while(&mut app, &ctx, |app| app.info.looking());
    let out = now(&mut app, &ctx, SIZE);
    assert!(!has(&out, "Copy branch name free-shipping"));
    assert!(!shows(&out, "Changes") && !shows(&out, "Review") && shows(&out, "Manage"));
    // The project is scanned again, once.
    wait_while(&mut app, &ctx, |app| app.explorer[&0].loading);
    assert!(app.explorer[&0].workspace.repos.is_empty());
    for _ in 0..3 {
        app.info.hurry();
        now(&mut app, &ctx, SIZE);
        wait_while(&mut app, &ctx, |app| app.info.looking());
    }
    assert_eq!(app.explorer[&0].generation, generation + 1);
    Ok(())
}

#[test]
fn review_and_commit_open_the_repository_they_stand_under() -> Result<()> {
    const TALL: [u32; 2] = [1100, 1700];
    let (_dir, shop, mut app, ctx) = shop()?;
    let lib = shop.with_file_name("lib");
    fs::create_dir(&lib)?;
    fixture_git(&lib, &["init", "-q", "-b", "main"])?;
    fs::write(lib.join("a.txt"), "1\n")?;
    let tree = shop.with_file_name("tree");
    let path = tree.to_string_lossy().into_owned();
    fixture_git(&shop, &["worktree", "add", "-qb", "express", &path])?;
    fs::write(tree.join("b.txt"), "2\n")?;
    let folders = model::folders(&[shop.clone(), tree.clone(), lib.clone()])?;
    app.desk.session_mut().folders = folders.clone();
    app.explorer.get_mut(&0).unwrap().workspace = workspace::scan(folders);
    for root in [&shop, &tree, &lib] {
        for what in ["Review", "Commit"] {
            press(&mut app, &ctx, TALL, OPEN);
            wait_while(&mut app, &ctx, |app| !app.info.ready());
            let name = format!("{what} in {}", file_name(root));
            press(&mut app, &ctx, TALL, &name);
            assert!(app.dialog == Dialog::Review, "{name}");
            assert_eq!(&app.review.as_ref().unwrap().root, root, "{name}");
            app.dialog = Dialog::None;
            now(&mut app, &ctx, TALL);
        }
    }
    Ok(())
}
