use super::*;
use crate::plugins::{Change, tests::Fixture};

const SIZE: [u32; 2] = [1240, 900];

/// The page with stand-in CLIs, after both have sent their lists.
pub(super) fn opened(
    prepare: impl Fn(&Path),
) -> Result<(Fixture, tempfile::TempDir, App, Context)> {
    let f = Fixture::new()?;
    prepare(f.path());
    let (dir, mut app, ctx) = app()?;
    ctx.enable_accesskit();
    app.setup.info = f.providers.clone();
    // A change checks the CLI again, which must not find the installed one.
    app.setup.environment.fixture = Some(f.path().to_owned());
    app.dialog = Dialog::Plugins;
    settled(&mut app, &ctx, SIZE, 0.);
    wait_while(&mut app, &ctx, |app| app.plugins.busy());
    Ok((f, dir, app, ctx))
}

fn look(app: &mut App, ctx: &Context) -> egui::FullOutput {
    let now = ctx.input(|i| i.time);
    settled(app, ctx, SIZE, now + 0.1)
}

/// Press a button and wait until what it started is done.
fn press(app: &mut App, ctx: &Context, name: &str) -> egui::FullOutput {
    let out = look(app, ctx);
    let at = node(&out, name).unwrap_or_else(|| panic!("Missing {name}"));
    click(app, ctx, SIZE, at);
    wait_while(app, ctx, |app| app.plugins.busy());
    look(app, ctx)
}

fn node(out: &egui::FullOutput, name: &str) -> Option<egui::Pos2> {
    let update = out.platform_output.accesskit_update.as_ref().unwrap();
    let mut nodes = update.nodes.iter();
    let (_, node) =
        nodes.find(|(_, node)| node.label() == Some(name) && node.bounds().is_some())?;
    let r = node.bounds()?;
    Some(egui::pos2(
        (r.x0 + r.x1) as f32 / 2.,
        (r.y0 + r.y1) as f32 / 2.,
    ))
}

fn named(out: &egui::FullOutput, name: &str) -> bool {
    node(out, name).is_some()
}

fn turn(
    app: &mut App,
    ctx: &Context,
    change: Change,
    question: &str,
    yes: &str,
) -> egui::FullOutput {
    let button = match change {
        Change::Install => "Install…",
        Change::Remove => "Remove…",
        Change::TurnOn => "Turn on…",
        Change::TurnOff => "Turn off…",
    };
    let out = press(app, ctx, button);
    assert!(shows(&out, question), "{question}");
    press(app, ctx, yes)
}

#[test]
fn both_lists_are_searched_and_filtered() -> Result<()> {
    let (_f, _dir, mut app, ctx) = opened(|_| ())?;
    let out = look(&mut app, &ctx);
    // Nothing but what comes with Claude is installed.
    label_pos(&out, "tidy");
    assert!(!shows(&out, "Notes"));
    assert!(mentions(
        &out,
        "everywhere on this computer, not only in initd"
    ));
    assert!(mentions(&out, "may need a restart"));
    let out = press(&mut app, &ctx, "Browse");
    for name in ["Notes · In both", "calendar", "Calendar", "Mail", "builder"] {
        assert!(named(&out, name), "{name}");
    }
    app.plugins.search("NOTES keep");
    let out = look(&mut app, &ctx);
    assert!(named(&out, "Notes · In both") && !named(&out, "calendar"));
    app.plugins.search("nothing like this");
    label_pos(&look(&mut app, &ctx), "No plugin matches.");
    app.plugins.search("");
    let out = press(&mut app, &ctx, "Codex");
    assert!(named(&out, "Calendar") && !named(&out, "calendar") && !named(&out, "builder"));
    let out = press(&mut app, &ctx, "Claude");
    assert!(named(&out, "calendar") && !named(&out, "Calendar"));
    Ok(())
}

#[test]
fn nothing_changes_before_the_second_click() -> Result<()> {
    let (f, _dir, mut app, ctx) = opened(|_| ())?;
    press(&mut app, &ctx, "Browse");
    let out = press(&mut app, &ctx, "Mail");
    // What it adds is there before anyone installs it.
    label_pos(&out, "What it adds");
    label_pos(&out, "draft");
    label_pos(&out, "Kept by OpenAI");
    let out = press(&mut app, &ctx, "Install…");
    label_pos(&out, "Install Mail for Codex?");
    assert!(mentions(&out, "can run code on this computer as you"));
    let out = press(&mut app, &ctx, "Cancel");
    assert!(!shows(&out, "Install Mail for Codex?"));
    press(&mut app, &ctx, "Install…");
    press(&mut app, &ctx, "← All plugins");
    assert!(BOTH.iter().all(|p| f.calls(*p).is_empty()));
    Ok(())
}

#[test]
fn one_action_installs_the_same_plugin_for_both() -> Result<()> {
    let (f, _dir, mut app, ctx) = opened(|_| ())?;
    press(&mut app, &ctx, "Browse");
    let out = press(&mut app, &ctx, "Notes · In both");
    assert!(mentions(
        &out,
        "Both name github.com/example/notes as their source."
    ));
    label_pos(&out, "~120 tokens in every session, as an estimate");
    let out = press(&mut app, &ctx, "Install for both…");
    label_pos(&out, "Install Notes for both?");
    assert!(BOTH.iter().all(|p| f.calls(*p).is_empty()));
    let out = press(&mut app, &ctx, "Install both");
    assert_eq!(count(&out, "Installed · On"), 2);
    assert!(
        f.calls(Provider::Claude)
            .starts_with("install notes@directory")
    );
    assert!(f.calls(Provider::Codex).starts_with("plugin/install"));
    let out = press(&mut app, &ctx, "← All plugins");
    assert!(named(&out, "Notes · In both · Claude on · Codex on"));
    Ok(())
}

#[test]
fn a_name_in_both_lists_is_only_a_hint() -> Result<()> {
    let (_f, _dir, mut app, ctx) = opened(|_| ())?;
    press(&mut app, &ctx, "Browse");
    let out = press(&mut app, &ctx, "calendar");
    assert!(!shows(&out, "In both") && !shows(&out, "Install for both…"));
    assert!(mentions(
        &out,
        "initd can’t tell whether it is the same one"
    ));
    let out = press(&mut app, &ctx, "View");
    label_pos(&out, "Calendar");
    label_pos(&out, "Kept by OpenAI");
    Ok(())
}

#[test]
fn an_installed_plugin_is_turned_off_and_on_and_removed() -> Result<()> {
    let (_f, _dir, mut app, ctx) = opened(|_| ())?;
    press(&mut app, &ctx, "Browse");
    press(&mut app, &ctx, "Mail");
    let out = turn(
        &mut app,
        &ctx,
        Change::Install,
        "Install Mail for Codex?",
        "Install",
    );
    label_pos(&out, "Installed · On");
    // The plugin works with an account, which has its own page.
    label_pos(&out, "Mail needs an account.");
    let out = turn(
        &mut app,
        &ctx,
        Change::TurnOff,
        "Turn off Mail in Codex?",
        "Turn off",
    );
    label_pos(&out, "Installed · Off");
    let out = turn(
        &mut app,
        &ctx,
        Change::TurnOn,
        "Turn on Mail in Codex?",
        "Turn on",
    );
    label_pos(&out, "Installed · On");
    let out = turn(
        &mut app,
        &ctx,
        Change::Remove,
        "Remove Mail from Codex?",
        "Remove",
    );
    label_pos(&out, "Not installed");
    press(&mut app, &ctx, "← All plugins");
    press(&mut app, &ctx, "Installed");
    // What comes with the CLI can only be turned off.
    let out = press(&mut app, &ctx, "tidy · On");
    button_pos(&out, "Turn off…");
    assert!(!named(&out, "Remove…"));
    Ok(())
}

#[test]
fn a_marketplace_command_is_shown_and_needs_its_own_yes() -> Result<()> {
    let (f, _dir, mut app, ctx) = opened(|_| ())?;
    press(&mut app, &ctx, "Browse");
    press(&mut app, &ctx, "builder");
    let ask = "Install builder for Claude?";
    let out = turn(&mut app, &ctx, Change::Install, ask, "Install");
    label_pos(&out, "Run a command to install builder?");
    label_pos(&out, "make it --now");
    label_pos(&out, "Not installed");
    assert!(!f.calls(Provider::Claude).contains("--accept-command"));
    let out = press(&mut app, &ctx, "Run and install");
    label_pos(&out, "Installed · On");
    Ok(())
}

#[test]
fn a_failure_and_a_refusal_are_explained() -> Result<()> {
    let (f, _dir, mut app, ctx) = opened(|_| ())?;
    press(&mut app, &ctx, "Browse");
    press(&mut app, &ctx, "broken");
    let ask = "Install broken for Claude?";
    let out = turn(&mut app, &ctx, Change::Install, ask, "Install");
    label_pos(&out, "No such version");
    label_pos(&out, "Not installed");
    press(&mut app, &ctx, "← All plugins");
    let out = press(&mut app, &ctx, "Blocked");
    label_pos(&out, "Your plan does not include it.");
    assert!(!named(&out, "Install…"));
    // A CLI that could not be checked is never changed.
    press(&mut app, &ctx, "← All plugins");
    app.setup.info[0].fingerprint = None;
    let out = look(&mut app, &ctx);
    label_pos(&out, "Claude is not set up.");
    let before = f.calls(Provider::Claude);
    press(&mut app, &ctx, "calendar");
    let out = look(&mut app, &ctx);
    click(&mut app, &ctx, SIZE, button_pos(&out, "Install…"));
    assert!(!mentions(&look(&mut app, &ctx), "Install calendar for"));
    assert_eq!(f.calls(Provider::Claude), before);
    Ok(())
}

#[test]
fn a_server_that_needs_an_account_offers_sign_in() -> Result<()> {
    for p in BOTH {
        let (f, _dir, mut app, ctx) = opened(|_| ())?;
        press(&mut app, &ctx, "Browse");
        press(&mut app, &ctx, ["Claude", "Codex"][p as usize]);
        press(&mut app, &ctx, "Notes · In both");
        let out = look(&mut app, &ctx);
        // Two cards, each with its own button.
        press_nth(&mut app, &ctx, &out, "Install…", p as usize);
        let out = press(&mut app, &ctx, "Install");
        assert!(named(&out, "Sign in"));
        for finish in [false, true] {
            let out = look(&mut app, &ctx);
            click(&mut app, &ctx, SIZE, button_pos(&out, "Sign in"));
            wait_while(&mut app, &ctx, |app| app.plugins.waiting_for_page());
            let out = look(&mut app, &ctx);
            label_pos(
                &out,
                "Finish signing in to notes at sign-in.example in your browser.",
            );
            if finish {
                f.finish_sign_in(p);
                wait_while(&mut app, &ctx, |app| app.plugins.busy());
                assert!(!named(&look(&mut app, &ctx), "Sign in"));
            } else {
                let out = press(&mut app, &ctx, "Cancel");
                assert!(named(&out, "Sign in") && !mentions(&out, "Finish signing in"));
            }
        }
    }
    Ok(())
}

fn press_nth(app: &mut App, ctx: &Context, out: &egui::FullOutput, name: &str, n: usize) {
    let mut found: Vec<_> = texts(out)
        .filter(|text| text.galley.text() == name)
        .map(|text| text.galley.rect.translate(text.pos.to_vec2()).center())
        .collect();
    found.sort_by(|a, b| a.y.total_cmp(&b.y));
    click(app, ctx, SIZE, found[n]);
    look(app, ctx);
}

#[test]
fn the_saved_list_shows_while_a_new_one_is_on_its_way() -> Result<()> {
    let (f, _dir, app, _ctx) = opened(|_| ())?;
    let mut app = restart(app)?;
    let ctx = Context::default();
    configure(&ctx);
    ctx.enable_accesskit();
    app.setup.info = f.providers.clone();
    app.setup.environment.fixture = Some(f.path().to_owned());
    std::fs::write(f.path().join("hold"), "")?;
    app.dialog = Dialog::Plugins;
    app.plugins.browse();
    settled(&mut app, &ctx, SIZE, 0.);
    wait_while(&mut app, &ctx, |app| {
        app.plugins.count(Provider::Claude) < 2
    });
    let out = look(&mut app, &ctx);
    assert!(named(&out, "builder"));
    assert!(mentions(&out, "Looking for changes…"));
    std::fs::remove_file(f.path().join("hold"))?;
    wait_while(&mut app, &ctx, |app| app.plugins.busy());
    assert!(!mentions(&look(&mut app, &ctx), "Looking for changes…"));
    // The lists are large, so they go when the page closes.
    app.dialog = Dialog::About;
    look(&mut app, &ctx);
    assert!(BOTH.iter().all(|p| app.plugins.count(*p) == 0));
    app.dialog = Dialog::Plugins;
    look(&mut app, &ctx);
    wait_while(&mut app, &ctx, |app| app.plugins.busy());
    assert!(named(&look(&mut app, &ctx), "builder"));
    Ok(())
}

#[test]
fn a_long_list_draws_only_the_rows_in_view() -> Result<()> {
    let (_f, _dir, mut app, ctx) =
        opened(|dir| std::fs::write(dir.join("filler"), "4000").unwrap())?;
    let out = press(&mut app, &ctx, "Browse");
    assert!(app.plugins.count(Provider::Codex) > 4000);
    let drawn = |out: &egui::FullOutput| texts(out).filter(|t| t.galley.text() == "More").count();
    assert!((1..40).contains(&drawn(&out)), "{}", drawn(&out));
    app.plugins.search("filler-3999");
    let out = look(&mut app, &ctx);
    assert!(named(&out, "filler-3999"));
    assert_eq!(drawn(&out), 1);
    Ok(())
}

#[test]
fn the_smallest_window_keeps_the_question_in_view() -> Result<()> {
    let (_f, _dir, mut app, ctx) = opened(|_| ())?;
    let size = [790, 570];
    press(&mut app, &ctx, "Browse");
    press(&mut app, &ctx, "Notes · In both");
    press(&mut app, &ctx, "Install for both…");
    let now = ctx.input(|i| i.time);
    let out = settled(&mut app, &ctx, size, now + 0.1);
    for text in [
        "Install Notes for both?",
        "Install both",
        "Cancel",
        "← All plugins",
    ] {
        let at = label_pos(&out, text);
        assert!(at.x < 790. && at.y < 570., "{text} {at:?}");
    }
    Ok(())
}

/// What the page looks like in each state, for the previews.
pub(super) fn pictures(
    ctx: &Context,
    mut draw: impl FnMut(&mut App, &str, [u32; 2]) -> Result<()>,
) -> Result<()> {
    let (f, _dir, mut app, _) = opened(|_| ())?;
    draw(&mut app, "plugins-installed", [1100, 720])?;
    app.plugins.browse();
    draw(&mut app, "plugins-browse", [1100, 720])?;
    draw(&mut app, "plugins-browse-small", [790, 570])?;
    app.show_plugin([Some(0), Some(0)], ctx);
    wait_while(&mut app, ctx, |app| app.plugins.busy());
    draw(&mut app, "plugins-details", [1100, 720])?;
    app.plugins.ask_to_install();
    draw(&mut app, "plugins-question", [1100, 720])?;
    draw(&mut app, "plugins-question-small", [790, 570])?;
    app.change_plugin(ctx);
    wait_while(&mut app, ctx, |app| app.plugins.busy());
    draw(&mut app, "plugins-installed-both", [1100, 720])?;
    app.plugins.leave();
    draw(&mut app, "plugins-sign-in", [1100, 720])?;
    f.finish_sign_in(Provider::Claude);
    Ok(())
}
