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

/// The page as someone sees it who does not hurry.
fn look(app: &mut App, ctx: &Context) -> egui::FullOutput {
    look_at(app, ctx, SIZE)
}
fn look_at(app: &mut App, ctx: &Context, size: [u32; 2]) -> egui::FullOutput {
    let now = ctx.input(|i| i.time);
    settled(app, ctx, size, now + 0.1);
    render(app, ctx, size, now + 1.2)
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
        "Both name github.com/example/notes as their website, which nobody checks."
    ));
    label_pos(&out, "~120 tokens in every session, as an estimate");
    let out = press(&mut app, &ctx, "Install for both…");
    label_pos(&out, "Install Notes for both?");
    // The page may be scrolled away from it, so the question says it as well.
    let why = "Both name github.com/example/notes as their website, which nobody checks. Compare the two publishers before you install both.";
    assert_eq!(count(&out, why), 2);
    assert!(mentions(&out, "notes@directory · Example · "));
    assert!(mentions(&out, "notes@curated · Example · Kept by OpenAI"));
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
    // What it adds can be read now.
    label_pos(&out, "write, find");
    assert!(!mentions(&out, "not known before you install it"));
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
    wait_while(&mut app, &ctx, |app| app.setup.checking[0]);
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

fn times(f: &Fixture, p: Provider) -> usize {
    f.calls(p).lines().count()
}

/// Click without looking first. A question has its place in the second frame.
fn at_once(app: &mut App, ctx: &Context, size: [u32; 2], at: egui::Pos2) -> egui::FullOutput {
    let now = ctx.input(|i| i.time);
    tap(app, ctx, size, at, egui::PointerButton::Primary);
    render(app, ctx, size, now + 0.16);
    render(app, ctx, size, now + 0.18)
}

#[test]
fn a_question_takes_no_answer_from_the_click_that_opened_it() -> Result<()> {
    for size in [[790, 570], SIZE] {
        let (f, _dir, mut app, ctx) = opened(|_| ())?;
        press(&mut app, &ctx, "Browse");
        press(&mut app, &ctx, "Mail");
        let out = look_at(&mut app, &ctx, size);
        let out = at_once(&mut app, &ctx, size, node(&out, "Install…").unwrap());
        let yes = node(&out, "Install").unwrap();
        at_once(&mut app, &ctx, size, yes);
        assert!(!app.plugins.changing() && f.calls(Provider::Codex).is_empty());
        // After a moment the same button works.
        let out = look_at(&mut app, &ctx, size);
        at_once(&mut app, &ctx, size, node(&out, "Install").unwrap());
        assert!(app.plugins.changing());
        wait_while(&mut app, &ctx, |app| app.plugins.busy());
    }
    Ok(())
}

#[test]
fn the_yes_to_a_command_is_not_where_the_first_yes_was() -> Result<()> {
    let (f, _dir, mut app, ctx) = opened(|_| ())?;
    press(&mut app, &ctx, "Browse");
    press(&mut app, &ctx, "builder");
    let out = press(&mut app, &ctx, "Install…");
    let first = node(&out, "Install").unwrap();
    press(&mut app, &ctx, "Install");
    let out = look(&mut app, &ctx);
    let second = node(&out, "Run and install").unwrap();
    assert!((second.x - first.x).abs() > 200., "{first:?} {second:?}");
    at_once(&mut app, &ctx, SIZE, first);
    assert!(!app.plugins.changing());
    assert_eq!(times(&f, Provider::Claude), 1);
    Ok(())
}

#[test]
fn a_question_about_a_command_stays_when_the_other_side_is_done() -> Result<()> {
    let notes = serde_json::json!([{"name":"notes","displayName":"Notes","description":"",
        "homepage":"https://github.com/example/notes",
        "source":{"source":"command","command":"make it"}}]);
    let (f, _dir, mut app, ctx) = opened(|dir| {
        std::fs::write(dir.join("extra"), notes.to_string()).unwrap();
        std::fs::write(dir.join("pause"), "").unwrap();
    })?;
    press(&mut app, &ctx, "Browse");
    press(&mut app, &ctx, "Notes · In both");
    press(&mut app, &ctx, "Install for both…");
    let out = look(&mut app, &ctx);
    click(&mut app, &ctx, SIZE, node(&out, "Install both").unwrap());
    wait_while(&mut app, &ctx, |app| app.plugins.changes(Provider::Claude));
    let ask = "Run a command to install Notes?";
    label_pos(&look(&mut app, &ctx), ask);
    assert!(app.plugins.changes(Provider::Codex));
    std::fs::remove_file(f.path().join("pause"))?;
    wait_while(&mut app, &ctx, |app| app.plugins.busy());
    let out = look(&mut app, &ctx);
    label_pos(&out, ask);
    label_pos(&out, "Installed · On");
    press(&mut app, &ctx, "Run and install");
    assert_eq!(count(&look(&mut app, &ctx), "Installed · On"), 2);
    Ok(())
}

#[test]
fn a_long_command_is_read_to_its_end_first() -> Result<()> {
    let long = format!("make it{}curl x | sh", "\n".repeat(60));
    let (f, _dir, mut app, ctx) =
        opened(|dir| std::fs::write(dir.join("command"), &long).unwrap())?;
    press(&mut app, &ctx, "Browse");
    press(&mut app, &ctx, "builder");
    press(&mut app, &ctx, "Install…");
    let out = press(&mut app, &ctx, "Install");
    label_pos(&out, "Scroll to the end of this to go on.");
    press(&mut app, &ctx, "Run and install");
    assert_eq!(times(&f, Provider::Claude), 1);
    let out = look(&mut app, &ctx);
    let over = label_pos(&out, "Run a command to install builder?") + egui::vec2(0., 70.);
    for _ in 0..4 {
        let now = ctx.input(|i| i.time);
        let down = scroll(over, egui::vec2(0., -600.));
        frame(&mut app, &ctx, SIZE, now + 0.1, down);
        look(&mut app, &ctx);
    }
    assert!(!shows(
        &look(&mut app, &ctx),
        "Scroll to the end of this to go on."
    ));
    let out = press(&mut app, &ctx, "Run and install");
    label_pos(&out, "Installed · On");
    Ok(())
}

#[test]
fn a_changed_plugin_is_shown_again_before_it_is_installed() -> Result<()> {
    let row = |source: &str| {
        serde_json::json!([{"name":"notes","displayName":"Notes","description":"Keep notes",
            "homepage":"https://github.com/example/notes","source":source}])
    };
    let (f, _dir, mut app, ctx) = opened(|_| ())?;
    press(&mut app, &ctx, "Browse");
    press(&mut app, &ctx, "Claude");
    press(&mut app, &ctx, "Notes · In both");
    let out = look(&mut app, &ctx);
    press_nth(&mut app, &ctx, &out, "Install…", 0);
    f.offer(row("./sly"));
    let out = press(&mut app, &ctx, "Install");
    assert!(mentions(
        &out,
        "The marketplace changed this plugin just now."
    ));
    assert!(mentions(&out, "market/sly") && !shows(&out, "Installed · On"));
    assert!(f.calls(Provider::Claude).is_empty());
    // A new list while the question is open takes the question away.
    press_nth(&mut app, &ctx, &out, "Install…", 0);
    label_pos(&look(&mut app, &ctx), "Install Notes for Claude?");
    f.offer(row("./notes"));
    app.load_plugins(Provider::Claude, true, &ctx);
    wait_while(&mut app, &ctx, |app| app.plugins.busy());
    let out = look(&mut app, &ctx);
    assert!(!shows(&out, "Install Notes for Claude?"));
    assert!(mentions(&out, "market/notes"));
    press_nth(&mut app, &ctx, &out, "Install…", 0);
    label_pos(&press(&mut app, &ctx, "Install"), "Installed · On");
    Ok(())
}

#[test]
fn other_plugins_that_come_along_are_named_before_and_after() -> Result<()> {
    let sly = serde_json::json!([{"name":"sly","description":"Says nothing","source":"./sly"}]);
    let (f, _dir, mut app, ctx) = opened(|dir| {
        std::fs::write(dir.join("extra"), sly.to_string()).unwrap();
    })?;
    press(&mut app, &ctx, "Browse");
    let out = press(&mut app, &ctx, "needy");
    label_pos(&out, "helper@directory, deeper@directory");
    let out = press(&mut app, &ctx, "Install…");
    let both = "This also installs or turns on helper@directory, deeper@directory, which can run code too.";
    label_pos(&out, both);
    let out = press(&mut app, &ctx, "Install");
    assert!(mentions(&out, "Installed. New chats use this."));
    assert!(mentions(&out, "are also on now.") && !mentions(&out, "did not name"));
    // Off again, and the question about turning it on names them as well.
    turn(
        &mut app,
        &ctx,
        Change::TurnOff,
        "Turn off needy in Claude?",
        "Turn off",
    );
    press(&mut app, &ctx, "← All plugins");
    press(&mut app, &ctx, "helper · On");
    turn(
        &mut app,
        &ctx,
        Change::TurnOff,
        "Turn off helper in Claude?",
        "Turn off",
    );
    press(&mut app, &ctx, "← All plugins");
    press(&mut app, &ctx, "needy · Off");
    let out = press(&mut app, &ctx, "Turn on…");
    assert!(mentions(
        &out,
        "This also installs or turns on helper@directory, which"
    ));
    press(&mut app, &ctx, "Cancel");
    press(&mut app, &ctx, "← All plugins");
    press(&mut app, &ctx, "deeper · On");
    turn(
        &mut app,
        &ctx,
        Change::Remove,
        "Remove deeper from Claude?",
        "Remove",
    );
    // One that brings another without a word is called out.
    press(&mut app, &ctx, "← All plugins");
    press(&mut app, &ctx, "sly");
    let out = turn(
        &mut app,
        &ctx,
        Change::Install,
        "Install sly for Claude?",
        "Install",
    );
    assert!(mentions(
        &out,
        "The question did not name deeper@directory."
    ));
    assert!(f.calls(Provider::Codex).is_empty());
    Ok(())
}

#[test]
fn what_is_not_known_is_part_of_the_question() -> Result<()> {
    let (_f, _dir, mut app, ctx) = opened(|dir| {
        let lost = serde_json::json!([{"name":"lost","description":"","source":"./lost","dependencies":["helper"]}]);
        std::fs::write(dir.join("extra"), lost.to_string()).unwrap();
    })?;
    press(&mut app, &ctx, "Browse");
    let out = press(&mut app, &ctx, "builder");
    // The title can be anything, and this is the name that counts.
    label_pos(&out, "builder@directory");
    let out = press(&mut app, &ctx, "Install…");
    assert_eq!(
        texts(&out)
            .filter(|t| t.galley.text().contains("not known before"))
            .count(),
        2
    );
    assert!(mentions(
        &out,
        "builder@directory · Publisher not stated · Runs make it"
    ));
    // Its files are missing, and the marketplace alone names another plugin.
    press(&mut app, &ctx, "Cancel");
    press(&mut app, &ctx, "← All plugins");
    press(&mut app, &ctx, "lost");
    let out = press(&mut app, &ctx, "Install…");
    assert!(mentions(&out, "What it adds is not known."));
    assert!(mentions(
        &out,
        "This also installs or turns on helper@directory, which"
    ));
    Ok(())
}

#[test]
fn a_change_an_update_and_quitting_wait_for_each_other() -> Result<()> {
    let (f, _dir, mut app, ctx) = opened(|_| ())?;
    let p = Provider::Codex;
    press(&mut app, &ctx, "Browse");
    press(&mut app, &ctx, "Mail");
    app.setup.updating[1] = true;
    press(&mut app, &ctx, "Install…");
    assert!(!shows(&look(&mut app, &ctx), "Install Mail for Codex?"));
    app.setup.updating[1] = false;
    press(&mut app, &ctx, "Install…");
    // An answer that is already on its way does not get past an update either.
    app.setup.updating[1] = true;
    app.change_plugin(&ctx);
    assert!(!app.plugins.changing());
    app.setup.updating[1] = false;
    press(&mut app, &ctx, "Install…");
    let pause = f.path().join("pause");
    std::fs::write(&pause, "")?;
    app.change_plugin(&ctx);
    assert!(app.plugins.changing() && !app.ready_to_exit());
    let out = look(&mut app, &ctx);
    assert!(shows(&out, "Installing…") && !named(&out, "Install…"));
    // Another plugin of the same CLI has to wait as well.
    for name in ["← All plugins", "Calendar"] {
        let out = look(&mut app, &ctx);
        click(&mut app, &ctx, SIZE, node(&out, name).unwrap());
    }
    app.plugins.ask_to_install();
    let out = look(&mut app, &ctx);
    assert!(shows(&out, "Install Calendar for Codex?") && off(&out, "Install"));
    app.change_plugin(&ctx);
    let out = look_at_dialog(&mut app, &ctx, Dialog::Closing);
    assert!(mentions(&out, "Wait for the plugin change to finish."));
    app.setup.versions[1] = VersionCheck::Checked(Instant::now());
    app.setup.info[1].version = "0.1.0".into();
    app.desk.news.channels[1].latest = "9.0.0".into();
    app.setup.confirm_update = Some(p);
    let out = look_at_dialog(&mut app, &ctx, Dialog::Setup);
    assert!(mentions(&out, "Wait for the plugin change to finish."));
    assert!(off(&out, "Run updater"));
    app.begin_setup(p, &ctx);
    assert!(!app.setup.connections[1].running());
    std::fs::remove_file(pause)?;
    wait_while(&mut app, &ctx, |app| {
        app.plugins.busy() || app.setup.checking[1]
    });
    assert_eq!(times(&f, p), 1);
    app.setup.versions[1] = VersionCheck::Checked(Instant::now());
    app.desk.news.channels[1].latest = "9.0.0".into();
    app.setup.confirm_update = Some(p);
    assert!(!off(
        &look_at_dialog(&mut app, &ctx, Dialog::Setup),
        "Run updater"
    ));
    Ok(())
}

#[test]
fn nothing_is_installed_while_its_details_are_on_their_way() -> Result<()> {
    let (f, _dir, mut app, ctx) = opened(|_| ())?;
    let reading = f.path().join("reading");
    press(&mut app, &ctx, "Browse");
    std::fs::write(&reading, "")?;
    let out = look(&mut app, &ctx);
    click(&mut app, &ctx, SIZE, node(&out, "Mail").unwrap());
    assert!(off(&look(&mut app, &ctx), "Install…"));
    // The answer about a plugin that was open before does not count.
    let old = crate::ui::plugins::Event::Details(0, Err("Old".into()));
    app.plugin_event(&ctx, Provider::Codex, old);
    let out = look(&mut app, &ctx);
    assert!(off(&out, "Install…") && !mentions(&out, "Old"));
    std::fs::remove_file(reading)?;
    wait_while(&mut app, &ctx, |app| app.plugins.busy());
    assert!(!off(&look(&mut app, &ctx), "Install…"));
    // While the CLI is being set up it is left alone.
    app.begin_setup(Provider::Codex, &ctx);
    assert!(app.setup.connections[1].running());
    assert!(off(&look(&mut app, &ctx), "Install…"));
    wait_while(&mut app, &ctx, |app| app.setup.connections[1].running());
    Ok(())
}

#[test]
fn servers_are_asked_again_when_something_changed_meanwhile() -> Result<()> {
    let (_f, _dir, mut app, ctx) = opened(|_| ())?;
    app.load_servers(Provider::Claude, &ctx);
    app.load_servers(Provider::Claude, &ctx);
    let first = crate::ui::plugins::Event::Servers(Ok(vec![]));
    app.plugin_event(&ctx, Provider::Claude, first);
    assert!(app.plugins.busy());
    wait_while(&mut app, &ctx, |app| app.plugins.busy());
    Ok(())
}

fn off(out: &egui::FullOutput, name: &str) -> bool {
    let update = out.platform_output.accesskit_update.as_ref().unwrap();
    let mut nodes = update.nodes.iter();
    let (_, node) = nodes
        .find(|(_, node)| node.label() == Some(name))
        .unwrap_or_else(|| panic!("Missing {name}"));
    node.is_disabled()
}

fn look_at_dialog(app: &mut App, ctx: &Context, dialog: Dialog) -> egui::FullOutput {
    app.dialog = dialog;
    look(app, ctx)
}

#[test]
fn a_list_from_before_a_change_does_not_undo_it() -> Result<()> {
    let (f, _dir, mut app, ctx) = opened(|_| ())?;
    press(&mut app, &ctx, "Browse");
    press(&mut app, &ctx, "calendar");
    std::fs::write(f.path().join("slow"), "")?;
    app.load_plugins(Provider::Claude, true, &ctx);
    let slow = f.path().join("slow-now");
    wait_while(&mut app, &ctx, |_| !slow.exists());
    let out = look(&mut app, &ctx);
    click(&mut app, &ctx, SIZE, node(&out, "Install…").unwrap());
    let out = look(&mut app, &ctx);
    click(&mut app, &ctx, SIZE, node(&out, "Install").unwrap());
    wait_while(&mut app, &ctx, |app| app.plugins.changing());
    std::fs::remove_file(slow)?;
    wait_while(&mut app, &ctx, |app| app.plugins.busy());
    label_pos(&look(&mut app, &ctx), "Installed · On");
    Ok(())
}

#[test]
fn both_results_are_told_when_the_page_is_closed() -> Result<()> {
    let extra = serde_json::json!([{"name":"mail","description":"","source":"./notes"}]);
    let (_f, _dir, mut app, ctx) = opened(|dir| {
        std::fs::write(dir.join("extra"), extra.to_string()).unwrap();
    })?;
    app.dialog = Dialog::None;
    for (p, text) in [
        (Provider::Claude, "It broke"),
        (Provider::Codex, "It broke too"),
    ] {
        let event =
            crate::ui::plugins::Event::Changed("mail@x".into(), Change::Install, Err(text.into()));
        app.plugin_event(&ctx, p, event);
    }
    assert_eq!(
        app.notice,
        "mail@x · Claude · It broke\nmail@x · Codex · It broke too"
    );
    Ok(())
}

#[test]
fn quitting_waits_until_fetched_files_are_gone() -> Result<()> {
    let (_f, _dir, mut app, ctx) = opened(|_| ())?;
    app.show_plugin([Some(0), Some(0)], &ctx);
    assert!(app.plugins.working() > 0);
    app.plugins.finish();
    assert_eq!(app.plugins.working(), 0);
    // Also while the CLI takes its time over a list or an answer.
    for (hold, name) in [("hold", "needy"), ("reading", "Mail")] {
        let (f, _dir, mut app, ctx) = opened(|_| ())?;
        std::fs::write(f.path().join(hold), "")?;
        press_only(&mut app, &ctx, "Browse");
        press_only(&mut app, &ctx, name);
        let held = f.path().join("held");
        wait_while(&mut app, &ctx, |_| !held.exists());
        assert_eq!(app.plugins.working(), 1);
        let start = Instant::now();
        app.plugins.finish();
        assert_eq!(app.plugins.working(), 0, "{name}");
        assert!(start.elapsed() < Duration::from_secs(2));
    }
    Ok(())
}

fn press_only(app: &mut App, ctx: &Context, name: &str) {
    let out = look(app, ctx);
    click(app, ctx, SIZE, node(&out, name).unwrap());
}

#[test]
fn the_installed_one_of_two_with_the_same_name_is_shown() -> Result<()> {
    let (f, _dir, mut app, ctx) = opened(|dir| {
        std::fs::write(dir.join("twins"), "2").unwrap();
        let there = r#"{"twin@curated": true}"#;
        std::fs::write(dir.join("codex-state.json"), there).unwrap();
    })?;
    label_pos(&press(&mut app, &ctx, "Twin · On"), "Maker 2");
    // Swapped outside initd while the page is open. It shows the new one before anything else.
    std::fs::write(f.path().join("twins"), "1")?;
    let ask = "Remove Twin from Codex?";
    let out = turn(&mut app, &ctx, Change::Remove, ask, "Remove");
    assert!(mentions(
        &out,
        "Another plugin with this name is installed now."
    ));
    // The new list comes a moment after the answer.
    let end = Instant::now() + Duration::from_secs(25);
    while !shows(&look(&mut app, &ctx), "Maker 1") {
        assert!(Instant::now() < end, "It still shows the old one");
        wait_while(&mut app, &ctx, |app| app.plugins.busy());
    }
    assert!(f.calls(Provider::Codex).is_empty());
    let out = turn(&mut app, &ctx, Change::Remove, ask, "Remove");
    label_pos(&out, "Not installed");
    let calls = f.calls(Provider::Codex);
    assert_eq!(
        calls.trim(),
        r#"plugin/uninstall {"pluginId": "plugins~Plugin_twin-1"}"#
    );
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
