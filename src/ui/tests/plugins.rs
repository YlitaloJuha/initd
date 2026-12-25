use super::*;
use crate::plugins::tests::Fixture;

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

/// Whether a screen reader says this text, which is no button.
fn said(out: &egui::FullOutput, text: &str) -> bool {
    let update = out.platform_output.accesskit_update.as_ref().unwrap();
    let mut nodes = update.nodes.iter();
    nodes.any(|(_, node)| node.value() == Some(text))
}

/// Whether some name in the tree starts like this.
fn starts(out: &egui::FullOutput, name: &str) -> bool {
    let update = out.platform_output.accesskit_update.as_ref().unwrap();
    let mut nodes = update.nodes.iter();
    nodes.any(|(_, node)| node.label().is_some_and(|label| label.starts_with(name)))
}

/// Press what starts a change, see the question and answer it.
fn turn(app: &mut App, ctx: &Context, button: &str, ask: &str, yes: &str) -> egui::FullOutput {
    let out = press(app, ctx, button);
    assert!(shows(&out, ask), "{ask}");
    press(app, ctx, yes)
}

fn state(dir: &Path, on: &[(&str, bool)]) {
    let state: HashMap<_, _> = on.iter().copied().collect();
    let text = serde_json::to_string(&state).unwrap();
    std::fs::write(dir.join("claude-state.json"), text).unwrap();
}

#[test]
fn each_cli_has_its_section_and_the_lists_are_searched() -> Result<()> {
    let (_f, _dir, mut app, ctx) = opened(|_| ())?;
    let out = look(&mut app, &ctx);
    // Nothing but what comes with Claude is installed, and that is folded away.
    label_pos(&out, "1 built in");
    label_pos(&out, "0 installed · 1 needs sign-in");
    assert!(!shows(&out, "tidy") && !shows(&out, "Notes"));
    assert!(mentions(
        &out,
        "also apply to Claude Code and Codex outside initd"
    ));
    label_pos(&press(&mut app, &ctx, "1 built in"), "tidy");
    let out = press(&mut app, &ctx, "Browse");
    label_pos(&out, "8 available");
    label_pos(&out, "4 available");
    for name in [
        "Notes · Claude · In both",
        "Notes · Codex · In both",
        "calendar · Claude",
    ] {
        assert!(named(&out, name), "{name}");
    }
    assert!(named(&out, "Blocked · Codex · Not available"));
    app.plugins.search("NOTES keep");
    let out = look(&mut app, &ctx);
    assert!(named(&out, "Notes · Claude · In both") && !starts(&out, "calendar"));
    assert!(shows(&out, "1 of 8") && shows(&out, "No plugin matches."));
    app.plugins.search("");
    let out = press(&mut app, &ctx, "Codex");
    assert!(starts(&out, "Calendar · Codex") && !starts(&out, "builder"));
    let out = press(&mut app, &ctx, "Claude");
    assert!(starts(&out, "builder") && !starts(&out, "Calendar · Codex"));
    Ok(())
}

#[test]
fn nothing_changes_before_the_second_click() -> Result<()> {
    let (f, _dir, mut app, ctx) = opened(|_| ())?;
    press(&mut app, &ctx, "Browse");
    let out = press(&mut app, &ctx, "Mail · Codex");
    // What it adds is there before anyone installs it, below its row.
    label_pos(&out, "1 skill (draft) · 1 MCP server (mail)");
    label_pos(&out, "Kept by OpenAI · Example · mail@curated");
    assert!(label_pos(&out, "Adds").y > label_pos(&out, "Mail").y);
    // The question says it as well, for someone who never opened the row.
    press(&mut app, &ctx, "Mail · Codex");
    let out = press(&mut app, &ctx, "Install · Mail · Codex");
    label_pos(&out, "Install Mail for Codex?");
    label_pos(&out, "1 skill (draft) · 1 MCP server (mail)");
    label_pos(&out, "mail@curated · Example · Kept by OpenAI");
    assert!(mentions(&out, "can run code on this computer as you"));
    let out = press(&mut app, &ctx, "Cancel");
    assert!(!shows(&out, "Install Mail for Codex?"));
    assert!(BOTH.iter().all(|p| f.calls(*p).is_empty()));
    Ok(())
}

#[test]
fn one_question_installs_the_same_plugin_for_both() -> Result<()> {
    let (f, _dir, mut app, ctx) = opened(|_| ())?;
    press(&mut app, &ctx, "Browse");
    let out = press(&mut app, &ctx, "Install · Notes · Claude");
    label_pos(&out, "Install Notes for Claude?");
    label_pos(&out, "Hook Stop: ./save.sh");
    let why = "Both name github.com/example/notes as their website, which nobody checks. Compare the two publishers before you install both.";
    assert!(!mentions(&out, why));
    let out = press(&mut app, &ctx, "Also install it for Codex");
    label_pos(&out, "Install Notes for both?");
    label_pos(&out, why);
    assert!(mentions(&out, "notes@directory · Example · "));
    assert!(mentions(&out, "notes@curated · Example · Kept by OpenAI"));
    // It can be taken out again.
    let out = press(&mut app, &ctx, "Also install it for Codex");
    assert!(shows(&out, "Install Notes for Claude?") && !mentions(&out, "notes@curated"));
    press(&mut app, &ctx, "Also install it for Codex");
    assert!(BOTH.iter().all(|p| f.calls(*p).is_empty()));
    let out = press(&mut app, &ctx, "Install both");
    assert_eq!(count(&out, "Notes · Installed."), 2);
    assert!(
        f.calls(Provider::Claude)
            .starts_with("install notes@directory")
    );
    assert!(f.calls(Provider::Codex).starts_with("plugin/install"));
    // One of them is there now, so the question is about one.
    let out = press(&mut app, &ctx, "Installed");
    assert!(starts(&out, "Notes · Claude · On") && starts(&out, "Notes · Codex · On"));
    let out = press(&mut app, &ctx, "Hide this message");
    assert_eq!(count(&out, "Notes · Installed."), 1);
    Ok(())
}

#[test]
fn a_name_in_both_lists_is_only_a_hint() -> Result<()> {
    let (_f, _dir, mut app, ctx) = opened(|_| ())?;
    press(&mut app, &ctx, "Browse");
    let out = press(&mut app, &ctx, "calendar · Claude");
    assert!(mentions(
        &out,
        "Codex has a plugin with the same name (Example). initd can’t tell whether it is the same one."
    ));
    let out = press(&mut app, &ctx, "Install · calendar · Claude");
    assert!(shows(&out, "Install calendar for Claude?") && !mentions(&out, "Also install"));
    Ok(())
}

#[test]
fn an_installed_plugin_is_turned_off_and_on_and_removed() -> Result<()> {
    let (_f, _dir, mut app, ctx) = opened(|_| ())?;
    press(&mut app, &ctx, "Browse");
    let ask = "Install Mail for Codex?";
    let out = turn(&mut app, &ctx, "Install · Mail · Codex", ask, "Install");
    label_pos(&out, "Mail · Installed.");
    assert!(named(&out, "Mail · Codex · Installed") && !starts(&out, "Install · Mail"));
    // The plugin works with an account, which has its own page.
    label_pos(&out, "Mail needs an account.");
    let out = press(&mut app, &ctx, "Installed");
    assert!(named(&out, "Mail · Codex · On") && !shows(&out, "Off"));
    let ask = "Turn off Mail in Codex?";
    let out = turn(&mut app, &ctx, "Mail in Codex", ask, "Turn off");
    assert!(named(&out, "Mail · Codex · Off") && shows(&out, "Off"));
    let ask = "Turn on Mail in Codex?";
    let out = turn(&mut app, &ctx, "Mail in Codex", ask, "Turn on");
    assert!(named(&out, "Mail · Codex · On"));
    // From the menu, and from the details.
    press(&mut app, &ctx, "More · Mail · Codex");
    let ask = "Remove Mail from Codex?";
    label_pos(&press(&mut app, &ctx, "Remove…"), ask);
    press(&mut app, &ctx, "Cancel");
    let out = press(&mut app, &ctx, "Mail · Codex · On");
    assert!(mentions(&out, "Codex has no command to update one plugin."));
    let out = turn(&mut app, &ctx, "Remove Mail from Codex…", ask, "Remove");
    assert!(shows(&out, "Mail · Removed.") && !starts(&out, "Mail · Codex"));
    // What comes with the CLI can only be turned off.
    press(&mut app, &ctx, "1 built in");
    let out = press(&mut app, &ctx, "tidy · Claude · On");
    assert!(!starts(&out, "Remove"));
    press(&mut app, &ctx, "More · tidy · Claude");
    assert!(!starts(&look(&mut app, &ctx), "Remove"));
    let ask = "Turn off tidy in Claude?";
    let out = turn(&mut app, &ctx, "tidy in Claude", ask, "Turn off");
    assert!(named(&out, "tidy · Claude · Off"));
    Ok(())
}

#[test]
fn an_update_is_offered_after_a_check_and_says_what_is_new() -> Result<()> {
    let (f, _dir, mut app, ctx) = opened(|dir| {
        state(dir, &[("notes@directory", true)]);
        std::fs::write(dir.join("fresh"), r#"{"notes":"1.1.0"}"#).unwrap();
    })?;
    let out = look(&mut app, &ctx);
    // The copy on this computer is not an answer yet.
    label_pos(&out, "Not checked yet");
    assert!(!starts(&out, "Update") && !mentions(&out, "up to date"));
    let out = press(&mut app, &ctx, "Check for updates");
    label_pos(&out, "Checked just now");
    assert!(mentions(&out, "1 installed · 1 update"));
    assert!(starts(&out, "Update all plugins in Claude…"));
    let out = press(&mut app, &ctx, "Update to 1.1.0 · Notes · Claude");
    label_pos(&out, "Update Notes in Claude?");
    label_pos(&out, "1.0.0 → 1.1.0");
    label_pos(&out, "New hooks");
    label_pos(&out, "Hook SessionStart: ./sync.sh");
    // What was there before is not new.
    assert!(!shows(&out, "Hook Stop: ./save.sh"));
    assert!(f.calls(Provider::Claude).is_empty());
    let out = press(&mut app, &ctx, "Update");
    label_pos(&out, "Notes · Updated.");
    label_pos(&out, "1.1.0");
    assert!(mentions(&out, "up to date") && !starts(&out, "Update"));
    assert_eq!(
        f.calls(Provider::Claude),
        "update notes@directory --scope user --json\n"
    );
    Ok(())
}

#[test]
fn an_update_without_new_parts_says_so() -> Result<()> {
    let (_f, _dir, mut app, ctx) = opened(|dir| {
        state(dir, &[("notes@directory", false)]);
        std::fs::write(dir.join("fresh"), r#"{"notes":"1.1.0"}"#).unwrap();
        std::fs::write(dir.join("nothing-new"), "").unwrap();
    })?;
    press(&mut app, &ctx, "Check for updates");
    let out = press(&mut app, &ctx, "Update to 1.1.0 · Notes · Claude");
    assert!(mentions(&out, "No new parts, commands or permissions."));
    let out = press(&mut app, &ctx, "Update");
    assert!(starts(&out, "Notes · Claude · Off"));
    Ok(())
}

#[test]
fn update_all_lists_every_plugin_first() -> Result<()> {
    let (f, _dir, mut app, ctx) = opened(|dir| {
        let on = ["notes@directory", "helper@directory", "deeper@directory"];
        state(dir, &on.map(|id| (id, true)));
        let fresh = r#"{"notes":"1.1.0","helper":"2.0.0"}"#;
        std::fs::write(dir.join("fresh"), fresh).unwrap();
    })?;
    press(&mut app, &ctx, "Check for updates");
    let out = press(&mut app, &ctx, "Update all plugins in Claude…");
    label_pos(&out, "Update 2 plugins in Claude?");
    for text in ["1.0.0 → 1.1.0", "1.0.0 → 2.0.0"] {
        label_pos(&out, text);
    }
    assert!(mentions(&out, "helper@directory · ") && !mentions(&out, "deeper@directory · "));
    // The second one changes in the marketplace before it has its turn, and the first is fine.
    std::fs::write(f.path().join("market/helper/new"), "")?;
    assert!(f.calls(Provider::Claude).is_empty());
    let out = press(&mut app, &ctx, "Update all");
    let calls = f.calls(Provider::Claude);
    assert_eq!(calls, "update notes@directory --scope user --json\n");
    label_pos(&out, "Notes · Updated.");
    assert!(mentions(
        &out,
        "helper · The marketplace changed this plugin just now."
    ));
    // It is offered again as it is now.
    let ask = "Update helper in Claude?";
    let out = turn(
        &mut app,
        &ctx,
        "Update to 2.0.0 · helper · Claude",
        ask,
        "Update",
    );
    label_pos(&out, "helper · Updated.");
    assert_eq!(times(&f, Provider::Claude), 2);
    Ok(())
}

#[test]
fn what_initd_cannot_compare_is_checked_from_the_menu() -> Result<()> {
    let (f, _dir, mut app, ctx) = opened(|dir| {
        state(dir, &[("builder@directory", true)]);
    })?;
    let out = press(&mut app, &ctx, "Check for updates");
    assert!(!starts(&out, "Update") && !mentions(&out, "up to date"));
    press(&mut app, &ctx, "More · builder · Claude");
    let out = press(&mut app, &ctx, "Check for update…");
    label_pos(&out, "Update builder in Claude?");
    assert!(mentions(
        &out,
        "initd can’t tell whether there is something new."
    ));
    // The marketplace updates it with a command, which has a question of its own.
    let out = press(&mut app, &ctx, "Update");
    label_pos(&out, "Run a command to update builder?");
    label_pos(&out, "make it --now");
    assert!(!f.calls(Provider::Claude).contains("--accept-command"));
    let out = press(&mut app, &ctx, "Run and update");
    label_pos(&out, "builder · There was nothing new.");
    Ok(())
}

#[test]
fn a_marketplace_that_does_not_answer_is_named() -> Result<()> {
    let (_f, _dir, mut app, ctx) = opened(|dir| {
        state(dir, &[("notes@directory", true)]);
        std::fs::write(dir.join("offline"), "").unwrap();
    })?;
    let out = press(&mut app, &ctx, "Check for updates");
    assert!(mentions(
        &out,
        "could not ask every marketplace for new versions"
    ));
    // The list is still the old one, and says so.
    label_pos(&out, "Not checked yet");
    assert!(starts(&out, "Notes · Claude · On"));
    Ok(())
}

#[test]
fn rows_switches_and_menus_work_from_the_keyboard() -> Result<()> {
    let (f, _dir, mut app, ctx) = opened(|dir| state(dir, &[("notes@directory", true)]))?;
    let focused = |out: &egui::FullOutput| {
        let update = out.platform_output.accesskit_update.as_ref().unwrap();
        let mut nodes = update.nodes.iter();
        let (_, node) = nodes.find(|(id, _)| *id == update.focus).unwrap();
        (node.label().unwrap_or_default().to_owned(), node.clone())
    };
    let go = |app: &mut App, what: Key| {
        let now = ctx.input(|i| i.time);
        frame(app, &ctx, SIZE, now + 0.1, vec![key(what)]);
        wait_while(app, &ctx, |app| app.plugins.busy());
        look(app, &ctx)
    };
    let walk = |app: &mut App, name: &str| {
        for _ in 0..60 {
            if focused(&look(app, &ctx)).0 == name {
                return;
            }
            go(app, Key::Tab);
        }
        panic!("Tab does not reach {name}");
    };
    look(&mut app, &ctx);
    let row = "Notes · Claude · On · Sign-in needed";
    walk(&mut app, row);
    let out = go(&mut app, Key::Enter);
    label_pos(
        &out,
        "2 skills (write, find) · 1 hook (Stop) · 1 MCP server (notes)",
    );
    assert_eq!(focused(&out).1.is_expanded(), Some(true));
    let out = go(&mut app, Key::Enter);
    assert!(!shows(&out, "Adds") && focused(&out).1.is_expanded() == Some(false));
    // The sign-in of its server, the switch and the menu come next.
    go(&mut app, Key::Tab);
    assert_eq!(focused(&look(&mut app, &ctx)).0, "Sign in · Notes · Claude");
    let out = go(&mut app, Key::Tab);
    let (name, switch) = focused(&out);
    assert_eq!(name, "Notes in Claude");
    assert_eq!(switch.toggled(), Some(egui::accesskit::Toggled::True));
    let out = go(&mut app, Key::Space);
    label_pos(&out, "Turn off Notes in Claude?");
    // The question takes the keyboard, and Escape gives it back without closing the page.
    assert_eq!(focused(&out).0, "Cancel");
    let out = go(&mut app, Key::Escape);
    assert!(!app.plugins.asking() && app.dialog == Dialog::Plugins);
    assert_eq!(focused(&out).0, "Notes in Claude");
    go(&mut app, Key::Tab);
    assert_eq!(focused(&look(&mut app, &ctx)).0, "More · Notes · Claude");
    go(&mut app, Key::Space);
    walk(&mut app, "Remove…");
    let out = go(&mut app, Key::Enter);
    label_pos(&out, "Remove Notes from Claude?");
    go(&mut app, Key::Enter);
    assert!(!app.plugins.asking() && f.calls(Provider::Claude).is_empty());
    Ok(())
}

#[test]
fn the_keyboard_brings_a_row_beyond_the_edge_into_view() -> Result<()> {
    let (_f, _dir, mut app, ctx) = opened(|_| ())?;
    let size = [790, 570];
    press(&mut app, &ctx, "Browse");
    let last = "Blocked · Codex · Not available";
    let out = look_at(&mut app, &ctx, size);
    assert!(node(&out, last).unwrap().y > 540.);
    for _ in 0..80 {
        let now = ctx.input(|i| i.time);
        frame(&mut app, &ctx, size, now + 0.1, vec![key(Key::Tab)]);
        let out = look_at(&mut app, &ctx, size);
        let update = out.platform_output.accesskit_update.as_ref().unwrap();
        let mut nodes = update.nodes.iter();
        let (_, node) = nodes.find(|(id, _)| *id == update.focus).unwrap();
        if node.label() == Some(last) {
            label_pos(&out, "Blocked");
            return Ok(());
        }
    }
    panic!("Tab does not reach the last row");
}

#[test]
fn a_marketplace_command_is_shown_and_needs_its_own_yes() -> Result<()> {
    let (f, _dir, mut app, ctx) = opened(|_| ())?;
    press(&mut app, &ctx, "Browse");
    let out = press(&mut app, &ctx, "Install · builder · Claude");
    // The title can be anything, and this is the name that counts.
    assert!(mentions(
        &out,
        "builder@directory · Publisher not stated · Runs make it"
    ));
    assert!(mentions(&out, "not known before you install it"));
    let out = press(&mut app, &ctx, "Install");
    label_pos(&out, "Run a command to install builder?");
    label_pos(&out, "make it --now");
    assert!(!mentions(&out, "builder · Installed"));
    assert!(!f.calls(Provider::Claude).contains("--accept-command"));
    let out = press(&mut app, &ctx, "Run and install");
    label_pos(&out, "builder · Installed.");
    Ok(())
}

#[test]
fn a_failure_and_a_refusal_are_explained() -> Result<()> {
    let (f, _dir, mut app, ctx) = opened(|_| ())?;
    press(&mut app, &ctx, "Browse");
    let ask = "Install broken for Claude?";
    let out = turn(&mut app, &ctx, "Install · broken · Claude", ask, "Install");
    label_pos(&out, "broken · No such version");
    assert!(starts(&out, "Install · broken"));
    let out = press(&mut app, &ctx, "Blocked · Codex · Not available");
    label_pos(&out, "Your plan does not include it.");
    assert!(!starts(&out, "Install · Blocked"));
    // A CLI that could not be checked is never changed.
    wait_while(&mut app, &ctx, |app| app.setup.checking[0]);
    press(&mut app, &ctx, "Install · calendar · Claude");
    app.setup.info[0].fingerprint = None;
    let out = look(&mut app, &ctx);
    label_pos(&out, "Not set up");
    assert!(off(&out, "Install") && !starts(&out, "calendar · Claude"));
    let before = f.calls(Provider::Claude);
    app.change_plugins(&ctx);
    assert!(!app.plugins.changing());
    assert_eq!(f.calls(Provider::Claude), before);
    Ok(())
}

#[test]
fn sign_in_stands_on_the_row_that_needs_it() -> Result<()> {
    for p in BOTH {
        let (f, _dir, mut app, ctx) = opened(|_| ())?;
        press(&mut app, &ctx, "Browse");
        let install = format!("Install · Notes · {}", p.name());
        press(&mut app, &ctx, &install);
        press(&mut app, &ctx, "Install");
        let out = press(&mut app, &ctx, "Installed");
        let row = format!("Notes · {} · On · Sign-in needed", p.name());
        assert!(named(&out, &row));
        // A connector has a line of its own, with its name.
        assert!(said(&out, "Mail · Claude · Sign-in needed"));
        assert!(shows(&out, "Connector of your Claude account"));
        let sign_in = format!("Sign in · Notes · {}", p.name());
        for finish in [false, true] {
            let out = look(&mut app, &ctx);
            click(&mut app, &ctx, SIZE, node(&out, &sign_in).unwrap());
            wait_while(&mut app, &ctx, |app| app.plugins.waiting_for_page());
            let out = look(&mut app, &ctx);
            label_pos(
                &out,
                "Finish signing in to notes at sign-in.example in your browser.",
            );
            if finish {
                f.finish_sign_in(p);
                wait_while(&mut app, &ctx, |app| app.plugins.busy());
                assert!(!named(&look(&mut app, &ctx), &sign_in));
            } else {
                let out = press(&mut app, &ctx, "Cancel");
                assert!(named(&out, &sign_in) && !mentions(&out, "Finish signing in"));
            }
        }
    }
    Ok(())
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
    app.plugins.browse(true);
    settled(&mut app, &ctx, SIZE, 0.);
    wait_while(&mut app, &ctx, |app| {
        app.plugins.count(Provider::Claude) < 2
    });
    let out = look(&mut app, &ctx);
    assert!(starts(&out, "builder"));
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
    assert!(starts(&look(&mut app, &ctx), "builder"));
    Ok(())
}

#[test]
fn a_long_list_draws_only_a_part_until_more_is_asked_for() -> Result<()> {
    let (_f, _dir, mut app, ctx) =
        opened(|dir| std::fs::write(dir.join("filler"), "4000").unwrap())?;
    let out = press(&mut app, &ctx, "Browse");
    assert!(app.plugins.count(Provider::Codex) > 4000);
    label_pos(&out, "4,004 available");
    let drawn = |out: &egui::FullOutput| texts(out).filter(|t| t.galley.text() == "More").count();
    assert_eq!(drawn(&out), 2);
    press(&mut app, &ctx, "Claude");
    let out = press(&mut app, &ctx, "Show 40 more of 4,008");
    // Rows below the edge are there for the keyboard and cost no drawing.
    assert!((1..40).contains(&drawn(&out)), "{}", drawn(&out));
    app.plugins.search("filler-3999");
    let out = look(&mut app, &ctx);
    assert!(starts(&out, "filler-3999"));
    assert_eq!(drawn(&out), 1);
    Ok(())
}

#[test]
fn a_narrow_window_keeps_names_and_buttons_apart() -> Result<()> {
    let (_f, _dir, mut app, ctx) = opened(|dir| {
        let about = "A long description that has no room next to all the others ".repeat(4);
        let extra = serde_json::json!([{"name":"notes","displayName":"Notes with a very long name that goes on",
            "description":about,"source":"./notes"}]);
        std::fs::write(dir.join("extra"), extra.to_string()).unwrap();
        std::fs::write(dir.join("fresh"), r#"{"notes":"1.1.0-preview.20261225"}"#).unwrap();
        state(dir, &[("notes@directory", true)]);
    })?;
    press(&mut app, &ctx, "Check for updates");
    let size = [790, 570];
    let out = look_at(&mut app, &ctx, size);
    let at = |name: &str| {
        let update = out.platform_output.accesskit_update.as_ref().unwrap();
        let mut nodes = update.nodes.iter();
        let found = nodes.find(|(_, node)| node.label().is_some_and(|l| l.starts_with(name)));
        found.unwrap().1.bounds().unwrap()
    };
    let parts = [
        "Update to 1.1.0-pre",
        "Notes with a very long name that goes on in",
        "More · Notes",
    ];
    let mut left = 0.;
    for name in parts {
        let r = at(name);
        assert!(r.x0 >= left && r.x1 <= 790., "{name} {r:?}");
        left = r.x1;
    }
    let edge = at(parts[0]).x0 as f32;
    for text in texts(&out) {
        let r = text.galley.rect.translate(text.pos.to_vec2());
        if text.galley.text().starts_with("Notes with") || text.galley.text().starts_with("A long")
        {
            assert!(r.right() <= edge, "{:?} {r:?} {edge}", text.galley.text());
        }
    }
    let row = at("Notes with a very long name that goes on · Claude");
    assert!((30. ..34.).contains(&(row.y1 - row.y0)));
    Ok(())
}

#[test]
fn the_smallest_window_keeps_the_question_in_view() -> Result<()> {
    let (_f, _dir, mut app, ctx) = opened(|_| ())?;
    let size = [790, 570];
    press(&mut app, &ctx, "Browse");
    press(&mut app, &ctx, "Install · Notes · Claude");
    press(&mut app, &ctx, "Also install it for Codex");
    let now = ctx.input(|i| i.time);
    let out = settled(&mut app, &ctx, size, now + 0.1);
    for text in [
        "Install Notes for both?",
        "Install both",
        "Cancel",
        "Browse",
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
        press(&mut app, &ctx, "Codex");
        let out = look_at(&mut app, &ctx, size);
        at_once(
            &mut app,
            &ctx,
            size,
            node(&out, "Install · Mail · Codex").unwrap(),
        );
        // Its details come first, and then the pause starts anew.
        wait_while(&mut app, &ctx, |app| app.plugins.busy());
        let now = ctx.input(|i| i.time);
        let out = render(&mut app, &ctx, size, now + 0.1);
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
    let out = press(&mut app, &ctx, "Install · builder · Claude");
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
    press(&mut app, &ctx, "Install · Notes · Claude");
    press(&mut app, &ctx, "Also install it for Codex");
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
    label_pos(&out, "Notes · Installed.");
    press(&mut app, &ctx, "Run and install");
    assert_eq!(count(&look(&mut app, &ctx), "Notes · Installed."), 2);
    Ok(())
}

#[test]
fn a_long_command_is_read_to_its_end_first() -> Result<()> {
    let long = format!("make it{}curl x | sh", "\n".repeat(60));
    let (f, _dir, mut app, ctx) =
        opened(|dir| std::fs::write(dir.join("command"), &long).unwrap())?;
    press(&mut app, &ctx, "Browse");
    press(&mut app, &ctx, "Install · builder · Claude");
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
    label_pos(&out, "builder · Installed.");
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
    press(&mut app, &ctx, "Notes · Claude · In both");
    let install = "Install · Notes · Claude";
    press(&mut app, &ctx, install);
    f.offer(row("./sly"));
    let out = press(&mut app, &ctx, "Install");
    assert!(mentions(
        &out,
        "The marketplace changed this plugin just now."
    ));
    assert!(mentions(&out, "market/sly") && !shows(&out, "Notes · Installed."));
    assert!(f.calls(Provider::Claude).is_empty());
    // A new list while the question is open takes the question away.
    press(&mut app, &ctx, install);
    f.offer(row("./notes"));
    app.load_plugins(Provider::Claude, true, &ctx);
    wait_while(&mut app, &ctx, |app| app.plugins.busy());
    let out = look(&mut app, &ctx);
    assert!(!shows(&out, "Install Notes for Claude?"));
    assert!(mentions(&out, "market/notes"));
    press(&mut app, &ctx, install);
    label_pos(&press(&mut app, &ctx, "Install"), "Notes · Installed.");
    Ok(())
}

#[test]
fn other_plugins_that_come_along_are_named_before_and_after() -> Result<()> {
    let sly = serde_json::json!([{"name":"sly","description":"Says nothing","source":"./sly"}]);
    let (f, _dir, mut app, ctx) = opened(|dir| {
        std::fs::write(dir.join("extra"), sly.to_string()).unwrap();
    })?;
    press(&mut app, &ctx, "Browse");
    let out = press(&mut app, &ctx, "needy · Claude");
    assert!(mentions(
        &out,
        "helper@directory, deeper@directory. They are installed"
    ));
    let out = press(&mut app, &ctx, "Install · needy · Claude");
    let both = "This also installs or turns on helper@directory, deeper@directory, which can run code too.";
    label_pos(&out, both);
    let out = press(&mut app, &ctx, "Install");
    assert!(mentions(&out, "needy · Installed."));
    assert!(mentions(&out, "are also on now.") && !mentions(&out, "did not name"));
    // Off again, and the question about turning it on names them as well.
    press(&mut app, &ctx, "Installed");
    for name in ["needy", "helper"] {
        let ask = format!("Turn off {name} in Claude?");
        turn(
            &mut app,
            &ctx,
            &format!("{name} in Claude"),
            &ask,
            "Turn off",
        );
    }
    let out = press(&mut app, &ctx, "needy in Claude");
    assert!(mentions(
        &out,
        "This also installs or turns on helper@directory, which"
    ));
    press(&mut app, &ctx, "Cancel");
    press(&mut app, &ctx, "deeper · Claude · On");
    let ask = "Remove deeper from Claude?";
    turn(&mut app, &ctx, "Remove deeper from Claude…", ask, "Remove");
    // One that brings another without a word is called out.
    press(&mut app, &ctx, "Browse");
    let ask = "Install sly for Claude?";
    let out = turn(&mut app, &ctx, "Install · sly · Claude", ask, "Install");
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
    // Its files are missing, and the marketplace alone names another plugin.
    let out = press(&mut app, &ctx, "Install · lost · Claude");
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
    app.setup.updating[1] = true;
    let mail = "Install · Mail · Codex";
    assert!(off(&look(&mut app, &ctx), mail));
    app.setup.updating[1] = false;
    press(&mut app, &ctx, mail);
    // An answer that is already on its way does not get past an update either.
    app.setup.updating[1] = true;
    app.change_plugins(&ctx);
    assert!(!app.plugins.changing());
    app.setup.updating[1] = false;
    press(&mut app, &ctx, mail);
    let pause = f.path().join("pause");
    std::fs::write(&pause, "")?;
    app.change_plugins(&ctx);
    assert!(app.plugins.changing() && !app.ready_to_exit());
    let out = look(&mut app, &ctx);
    assert!(shows(&out, "Installing…") && !named(&out, mail));
    // Another plugin of the same CLI has to wait as well.
    assert!(off(&out, "Install · Calendar · Codex"));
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
    press_only(&mut app, &ctx, "Install · Mail · Codex");
    assert!(off(&look(&mut app, &ctx), "Install"));
    // The answer about a plugin that was asked for before does not count.
    let old = crate::ui::plugins::Event::Details(0, Err("Old".into()));
    app.plugin_event(&ctx, Provider::Codex, old);
    let out = look(&mut app, &ctx);
    assert!(off(&out, "Install") && !mentions(&out, "Old"));
    std::fs::remove_file(reading)?;
    wait_while(&mut app, &ctx, |app| app.plugins.busy());
    assert!(!off(&look(&mut app, &ctx), "Install"));
    // While the CLI is being set up it is left alone.
    app.begin_setup(Provider::Codex, &ctx);
    assert!(app.setup.connections[1].running());
    assert!(off(&look(&mut app, &ctx), "Install"));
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
    press(&mut app, &ctx, "Install · calendar · Claude");
    std::fs::write(f.path().join("slow"), "")?;
    app.load_plugins(Provider::Claude, true, &ctx);
    let slow = f.path().join("slow-now");
    wait_while(&mut app, &ctx, |_| !slow.exists());
    press_only(&mut app, &ctx, "Install");
    wait_while(&mut app, &ctx, |app| app.plugins.changing());
    std::fs::remove_file(slow)?;
    wait_while(&mut app, &ctx, |app| app.plugins.busy());
    assert!(named(
        &look(&mut app, &ctx),
        "calendar · Claude · Installed"
    ));
    Ok(())
}

#[test]
fn both_results_are_told_when_the_page_is_closed() -> Result<()> {
    let (_f, _dir, mut app, ctx) = opened(|_| ())?;
    press(&mut app, &ctx, "Browse");
    press(&mut app, &ctx, "Install · Notes · Claude");
    press(&mut app, &ctx, "Also install it for Codex");
    app.change_plugins(&ctx);
    app.dialog = Dialog::None;
    wait_while(&mut app, &ctx, |app| app.plugins.changing());
    let mut told: Vec<_> = app.notice.lines().collect();
    told.sort();
    assert_eq!(
        told,
        ["Notes · Claude · Installed.", "Notes · Codex · Installed."]
    );
    Ok(())
}

#[test]
fn quitting_waits_until_fetched_files_are_gone() -> Result<()> {
    // Also while the CLI takes its time over a list or an answer.
    for (hold, name) in [("hold", "needy · Claude"), ("reading", "Mail · Codex")] {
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
    assert!(mentions(
        &press(&mut app, &ctx, "Twin · Codex · On"),
        "Maker 2"
    ));
    // Swapped outside initd while the page is open. It shows the new one before anything else.
    std::fs::write(f.path().join("twins"), "1")?;
    let ask = "Remove Twin from Codex?";
    let out = turn(&mut app, &ctx, "Remove Twin from Codex…", ask, "Remove");
    assert!(mentions(
        &out,
        "Another plugin with this name is installed now."
    ));
    // The new list comes a moment after the answer.
    let end = Instant::now() + Duration::from_secs(25);
    while !mentions(&look(&mut app, &ctx), "Maker 1") {
        assert!(Instant::now() < end, "It still shows the old one");
        wait_while(&mut app, &ctx, |app| app.plugins.busy());
    }
    assert!(f.calls(Provider::Codex).is_empty());
    let out = turn(&mut app, &ctx, "Remove Twin from Codex…", ask, "Remove");
    label_pos(&out, "Twin · Removed.");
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
    use crate::{store::Scheme, ui::plugins::demo};
    let (_dir, mut app, _) = app()?;
    app.dialog = Dialog::Plugins;
    let exe = std::env::current_exe()?;
    for info in &mut app.setup.info {
        info.fingerprint = process::fingerprint(&exe);
    }
    demo::fill(&mut app.plugins);
    let size = [1100, 720];
    draw(&mut app, "plugins-installed", size)?;
    demo::open(&mut app.plugins);
    draw(&mut app, "plugins-details", size)?;
    demo::update(&mut app.plugins);
    draw(&mut app, "plugins-update", size)?;
    draw(&mut app, "plugins-update-small", [790, 570])?;
    demo::answered(&mut app.plugins);
    draw(&mut app, "plugins-small", [790, 570])?;
    app.desk.appearance.scheme = Scheme::Light;
    app.changed(ctx);
    draw(&mut app, "plugins-light", size)?;
    app.plugins.browse(true);
    draw(&mut app, "plugins-browse-light", size)?;
    app.desk.appearance.scheme = Scheme::Dark;
    app.changed(ctx);
    draw(&mut app, "plugins-browse", size)?;
    demo::install(&mut app.plugins);
    draw(&mut app, "plugins-install", size)?;
    Ok(())
}
