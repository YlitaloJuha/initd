use super::{
    background::{idle, send, stand_in, until},
    *,
};

const SIZE: [u32; 2] = [1100, 820];
const OFFER: &str = "Continue in a new conversation";

fn held(app: &App) -> bool {
    app.jobs.is_empty() && app.desk.sessions[0].paused
}

#[test]
fn a_lost_conversation_continues_in_a_reviewed_draft() -> Result<()> {
    let plain = "Test the boundary.";
    for (p, id, prompt) in [
        (Provider::Claude, "lost", plain),
        // Asked by name, so that initd first connects its chat tools.
        (Provider::Claude, "lost", "@Claude Test the boundary."),
        (Provider::Claude, "lost-stderr", plain),
        (Provider::Codex, "lost", plain),
        (Provider::Codex, "lost-archived", plain),
    ] {
        let (f, _dir, mut app, ctx) = stand_in()?;
        let picture = media::store(&app.store.media, image::RgbaImage::new(1, 1))?;
        let s = app.desk.session_mut();
        s.history.push(asked("You  ·  Claude", "Ship for free?"));
        s.history.push(Entry::output("Claude", "From €50."));
        s.threads = [Some(id), Some(id)].map(|id| model::Thread {
            id: id.map(String::from),
            ..Default::default()
        });
        s.freehand_threads = s.threads.clone();
        s.draft.images = vec![picture.clone()];
        send(&mut app, &ctx, p, prompt)?;
        send(&mut app, &ctx, p, "Later")?;
        until(&mut app, &ctx, held);

        // Known again after a restart, and nothing is forgotten until asked.
        let mut app = restart(app)?;
        app.setup.info = f.providers.clone();
        app.explorer.entry(0).or_default();
        let out = settled(&mut app, &ctx, SIZE, 20.);
        let said = "can no longer open this conversation. A different account can also cause this.";
        label_pos(&out, &format!("{} {said}", p.name()));
        let own = [("My own words", vec![]), ("", vec![picture.clone()])];
        for ((text, images), time) in own.into_iter().zip([21., 23.]) {
            let own = Draft {
                text: text.into(),
                images,
                ..Draft::default()
            };
            app.desk.session_mut().draft = own.clone();
            let out = settled(&mut app, &ctx, SIZE, time);
            let out = click(&mut app, &ctx, SIZE, label_pos(&out, OFFER));
            assert!(shows(&out, OFFER));
            let s = app.desk.session();
            assert_eq!(s.draft, own);
            assert_eq!(s.thread(p, false).id.as_deref(), Some(id));
        }

        // Nor while the prompt is tried again.
        let s = app.desk.session_mut();
        s.interrupted = true;
        s.draft = Draft::default();
        assert!(!shows(&settled(&mut app, &ctx, SIZE, 25.), OFFER));
        app.desk.session_mut().interrupted = false;
        let out = settled(&mut app, &ctx, SIZE, 26.);
        let out = click(&mut app, &ctx, SIZE, label_pos(&out, OFFER));
        assert!(!shows(&out, OFFER));
        let s = app.desk.session_mut();
        assert!(s.paused && s.queue.len() == 1 && !s.interrupted);
        assert_eq!(s.draft.text, format!("@{} {plain}", p.name()));
        assert_eq!(s.draft.images, [picture]);
        assert!(s.thread(p, false).id.is_none() && s.past_threads == [id]);
        assert_eq!(s.thread(model::other(p), false).id.as_deref(), Some(id));
        assert!(s.freehand_threads.iter().all(|t| t.id.is_some()));
        assert!(s.history.iter().all(|e| e.cleared_providers().is_none()));
        assert_eq!(s.history[2].body, prompt);

        // The new conversation starts with the chat so far and the prompt once.
        s.queue.clear();
        app.submit(&ctx, false)?;
        app.dispatch(&ctx);
        until(&mut app, &ctx, idle);
        let s = app.desk.session();
        let line = &s.history.last().unwrap();
        assert!(!line.failed && line.body.contains("From €50."), "{line:?}");
        assert_eq!(line.body.matches(plain).count(), 1);
        assert_ne!(s.thread(p, false).id.as_deref(), Some(id));
    }
    Ok(())
}

#[test]
fn documents_of_a_lost_prompt_can_be_converted_again() -> Result<()> {
    let (f, _dir, mut app, ctx) = stand_in()?;
    let files = ["report.pdf", "Q1 totals.docx"].map(|name| f.root.join(name));
    let s = app.desk.session_mut();
    s.threads[0].id = Some("lost".into());
    for (file, name) in files.iter().zip(["`report.pdf`", "@\"Q1 totals.docx\""]) {
        std::fs::write(file, "")?;
        s.draft.references.push((name.into(), file.clone()));
    }
    let prompt = "Is report.pdf right? Compare `report.pdf` with @\"Q1 totals.docx\".";
    s.draft.markdown = vec![(files[0].clone(), "Total 50".into())];
    send(&mut app, &ctx, Provider::Claude, prompt)?;
    until(&mut app, &ctx, held);
    let out = settled(&mut app, &ctx, SIZE, 20.);
    let out = click(&mut app, &ctx, SIZE, label_pos(&out, OFFER));
    label_pos(&out, "MarkItDown");
    assert_eq!(app.desk.session().draft.documents(), files);
    Ok(())
}

#[test]
fn files_with_similar_names_stay_apart_in_a_new_draft_another_checkout_and_the_prompt() -> Result<()>
{
    let (f, dir, mut app, ctx) = stand_in()?;
    let base = model::normalise(dir.path())?;
    let [shop, review] = ["other/shop", "linked/review"].map(|name| base.join(name));
    for folder in [&f.root.join("shop"), &shop, &review] {
        std::fs::create_dir_all(folder)?;
        for name in ["plan.csv", "report.pdf", "report.pdf[1].pdf"] {
            std::fs::write(folder.join(name), "")?;
        }
    }
    let old = vec![f.root.clone(), shop.clone()];
    let new = vec![f.root.clone(), review.clone()];
    let at = |file: &Path, folders: &[PathBuf]| model::at_reference(file, folders).unwrap();
    let files = [
        shop.join("plan.csv"),
        f.root.join("shop/plan.csv"),
        shop.join("report.pdf"),
        shop.join("report.pdf[1].pdf"),
    ];
    let code = model::code_path(&Path::new("shop").join("plan.csv").to_string_lossy());
    let names = |folders: &[PathBuf], files: &[PathBuf]| {
        [
            at(&files[0], folders),
            code.clone(),
            at(&files[2], folders),
            at(&files[3], folders),
        ]
    };
    let before = names(&old, &files);
    let s = app.desk.session_mut();
    s.folders = old.clone();
    s.threads[0].id = Some("lost".into());
    s.draft.references = before.iter().cloned().zip(files.clone()).collect();
    let prompt = format!("Compare {}.", before.join(" and "));
    send(&mut app, &ctx, Provider::Claude, &prompt)?;
    until(&mut app, &ctx, held);
    let out = settled(&mut app, &ctx, SIZE, 20.);
    click(&mut app, &ctx, SIZE, label_pos(&out, OFFER));
    let s = app.desk.session();
    assert_eq!(s.draft.documents(), files);

    let switched = trees::Outcome::Switched(s.id.clone(), old, new.clone());
    app.tree_result(&ctx, Ok(switched));
    let moved = files
        .clone()
        .map(|file| model::follow(&file, &shop, &review));
    let after = names(&new, &moved);
    let s = app.desk.session_mut();
    let text = format!("@Claude Compare {}.", after.join(" and "));
    assert_eq!(s.draft.text, text);
    assert_eq!(s.draft.documents(), moved);

    // Without the first and the third, only the other two are read and sent.
    s.draft.text = format!("Compare {} and {}.", after[1], after[3]);
    let left = [moved[1].clone(), moved[3].clone()];
    assert_eq!(s.draft.documents(), left);
    let read = |n: usize| (moved[n].clone(), format!("Text number {n}"));
    s.draft.markdown = (0..4).map(read).collect();
    s.paused = false;
    app.submit(&ctx, false)?;
    app.dispatch(&ctx);
    until(&mut app, &ctx, idle);
    let history = &app.desk.session().history;
    let [.., asked, reply] = &history[..] else {
        bail!("Nothing was sent")
    };
    assert_eq!(asked.files, left);
    for n in 0..4 {
        let sent = reply.body.contains(&format!("Text number {n}"));
        assert_eq!(sent, n % 2 == 1, "{n}\n{}", reply.body);
    }
    Ok(())
}

#[test]
fn other_failures_never_offer_to_replace_a_conversation() -> Result<()> {
    for (p, id, prompt) in [
        (Provider::Claude, "claude-thread", "api-failure"),
        (Provider::Claude, "original", "wrong-session"),
        (Provider::Codex, "codex-thread", "api-failure"),
        (Provider::Codex, "busy", "hello"),
        (Provider::Codex, "other", "hello"),
    ] {
        let (_f, _dir, mut app, ctx) = stand_in()?;
        // Not even when an earlier message met a lost conversation.
        let mut line = Entry::output(p.name(), model::lost_conversation(p));
        line.failed = true;
        let s = app.desk.session_mut();
        s.history.push(line);
        s.thread_mut(p, false).id = Some(id.into());
        send(&mut app, &ctx, p, prompt)?;
        until(&mut app, &ctx, held);
        let out = settled(&mut app, &ctx, SIZE, 20.);
        assert!(!shows(&out, OFFER), "{p:?} · {id}");
        assert_eq!(app.desk.session().thread(p, false).id.as_deref(), Some(id));
    }
    Ok(())
}

#[test]
fn a_lost_conversation_is_offered_only_in_its_own_mode() -> Result<()> {
    let (_f, _dir, mut app, ctx) = stand_in()?;
    let p = Provider::Claude;
    app.setup.info[0].models.push(model::Model {
        id: "sample".into(),
        ..Default::default()
    });
    app.desk.freehand_models[0].insert("sample".into());
    let s = app.desk.session_mut();
    s.order.profiles[0].model = "sample".into();
    s.threads[0].id = Some("ordinary".into());
    s.freehand_threads[0].id = Some("lost".into());
    s.history.push(asked("You  ·  Claude", "Not for FreeHand"));
    send(&mut app, &ctx, p, "Review")?;
    until(&mut app, &ctx, held);
    app.desk.freehand_models[0].clear();
    let out = settled(&mut app, &ctx, SIZE, 20.);
    assert!(!shows(&out, OFFER));
    app.desk.freehand_models[0].insert("sample".into());
    let out = settled(&mut app, &ctx, SIZE, 21.);
    click(&mut app, &ctx, SIZE, label_pos(&out, OFFER));
    let s = app.desk.session();
    assert!(s.freehand_threads[0].id.is_none());
    assert_eq!(s.threads[0].id.as_deref(), Some("ordinary"));
    assert_eq!(s.draft.group, Some((p, String::new())));
    Ok(())
}

// A large Claude chat whose last reply arrived `minutes` ago.
fn returned(app: &mut App, minutes: i64, tokens: u64) {
    let s = app.desk.session_mut();
    s.order.route = Route::Single(Provider::Claude);
    s.threads[0].id = Some("claude-thread".into());
    s.threads[0].usage.used = Some(tokens);
    s.history.push(asked("You  ·  Claude", "Ship for free?"));
    let mut reply = Entry::output("Claude", "From €50.");
    reply.sent = reply.sent.map(|at| at - 60 * minutes);
    s.history.push(reply);
}

const COMPACT: &str = "Compact first";

#[test]
fn a_large_cold_chat_offers_to_compact_and_waits_for_the_click() -> Result<()> {
    let (f, _dir, mut app, ctx) = stand_in()?;
    ctx.enable_accesskit();
    std::fs::write(f.root.join("compaction"), "success")?;
    returned(&mut app, 61, 240_000);
    let s = app.desk.session_mut();
    s.draft.text = "Add a test".into();
    // FreeHand has a conversation of its own.
    s.history.push(Entry::output("Claude", "Just now."));
    s.history.last_mut().unwrap().freehand = true;
    let out = settled(&mut app, &ctx, SIZE, 0.);
    label_pos(
        &out,
        "Your next message rereads 240K tokens. Idle for over an hour.",
    );
    click(&mut app, &ctx, SIZE, button_pos(&out, "Dismiss"));
    assert!(!shows(&settled(&mut app, &ctx, SIZE, 2.), COMPACT));

    // Another reply and another long break.
    returned(&mut app, 61, 240_000);
    let out = settled(&mut app, &ctx, SIZE, 4.);
    app.dispatch(&ctx);
    assert!(app.jobs.is_empty() && app.desk.session().queue.is_empty());
    click(&mut app, &ctx, SIZE, label_pos(&out, COMPACT));
    until(&mut app, &ctx, idle);
    let s = app.desk.session();
    assert_eq!(s.draft.text, "Add a test");
    let said = &s.history[s.history.len() - 2..];
    assert_eq!(said[0].body, "/compact");
    assert_eq!(said[1].body, "Context compacted. 240K → 9K tokens.");
    assert!(!shows(&settled(&mut app, &ctx, SIZE, 9.), COMPACT));
    Ok(())
}

#[test]
fn compacting_is_not_offered_for_recent_small_or_busy_chats() -> Result<()> {
    type Change = fn(&mut App, &Context);
    let cases: [(&str, i64, u64, Change); 10] = [
        ("recent", 59, 240_000, |_, _| {}),
        ("small", 61, 199_999, |_, _| {}),
        ("Codex", 61, 240_000, |app, _| {
            app.desk.session_mut().order.route = Route::Single(Provider::Codex);
        }),
        ("a later background reply", 61, 240_000, |app, _| {
            let later = Entry::output("Claude · Background", "Totals verified.");
            app.desk.session_mut().history.push(later);
        }),
        ("cleared", 61, 240_000, |app, _| {
            let s = app.desk.session_mut();
            s.clear_context(&s.order.clone());
        }),
        ("another mode", 61, 240_000, |app, _| {
            app.desk.freehand_models[0].insert(String::new());
            app.desk.session_mut().history[1].freehand = true;
        }),
        ("unfinished", 61, 240_000, |app, _| {
            app.desk.session_mut().interrupted = true;
        }),
        ("on hold", 61, 240_000, |app, _| {
            app.desk.session_mut().paused = true
        }),
        ("held prompt", 61, 240_000, |app, _| {
            let s = app.desk.session_mut();
            s.queue.push_back(Pending::plain(s.order.clone(), "Later"));
            s.staged = true;
        }),
        ("Codex at work", 61, 240_000, |app, ctx| {
            running(app, ctx, Provider::Codex, vec![], 5);
        }),
    ];
    for (name, minutes, tokens, change) in cases {
        let (_dir, mut app, ctx) = app()?;
        returned(&mut app, 61, 240_000);
        assert!(shows(&settled(&mut app, &ctx, SIZE, 0.), COMPACT));
        app.desk.session_mut().history.clear();
        returned(&mut app, minutes, tokens);
        change(&mut app, &ctx);
        assert!(
            !shows(&settled(&mut app, &ctx, SIZE, 1.), COMPACT),
            "{name}"
        );
    }
    Ok(())
}

pub(super) type Draw<'a> = &'a mut dyn FnMut(&mut App, &str, [u32; 2]) -> Result<()>;

// Rendered by `previews` with INITD_SHOTS=notices.
pub(super) fn shots(app: &mut App, root: &std::path::Path, draw: Draw) -> Result<()> {
    use crate::store::Scheme::{Dark, Light};
    for setup in &mut app.setup.info {
        setup.exe = root.join("preview-cli");
        setup.signed_in = true;
    }
    chat_transcript::example(app, root);
    let p = Provider::Claude;
    let s = app.desk.session_mut();
    s.order.route = Route::Single(p);
    s.threads[0].id = Some("old".into());
    s.history.push(asked(
        "You  ·  Claude",
        "Now show the same threshold at checkout.",
    ));
    let mut line = Entry::output("Claude", model::lost_conversation(p));
    line.failed = true;
    s.history.push(line);
    s.paused = true;
    for (name, scheme, size) in [
        ("notices-lost-dark", Dark, [1100, 720]),
        ("notices-lost-light", Light, [1100, 720]),
        ("notices-lost-small", Light, [790, 570]),
    ] {
        app.desk.appearance.scheme = scheme;
        draw(app, name, size)?;
    }
    let reply = app.desk.session().history.len() - 1;
    let media = app.store.media.clone();
    app.desk.session_mut().start_over(p, reply, &media);
    draw(app, "notices-lost-draft", [1100, 720])?;

    let s = app.desk.session_mut();
    s.draft = Draft::default();
    s.paused = false;
    s.history.truncate(4);
    s.history[3].sent = s.history[3].sent.map(|at| at - 4000);
    s.threads[0].id = Some("new".into());
    s.threads[0].usage.used = Some(243_600);
    for (name, scheme, size) in [
        ("notices-compact-dark", Dark, [1100, 720]),
        ("notices-compact-light", Light, [1100, 720]),
        ("notices-compact-small", Dark, [500, 570]),
    ] {
        app.desk.appearance.scheme = scheme;
        draw(app, name, size)?;
    }
    let s = app.desk.session_mut();
    s.history.push(asked("You  ·  Claude", "/compact"));
    s.history.push(Entry::output(
        "Claude",
        "Context compacted. 243.6K → 9K tokens.",
    ));
    s.history.push(asked("You  ·  Claude", "/compact"));
    let mut line = Entry::output(
        "Claude",
        "Context was not compacted. Not enough messages to compact.",
    );
    line.failed = true;
    s.history.push(line);
    draw(app, "notices-compacted", [1100, 720])?;

    let s = app.desk.session_mut();
    s.paused = false;
    s.history.truncate(3);
    let long = "Save a current task checkpoint before compaction. Write what is done, what is left and which files are open to notes/checkpoint.md, then ask for the next step so that nothing is lost when the context is s…";
    for line in [
        "MCP sign-in needed · claude.ai Google Drive, claude.ai Gmail. Run claude in a terminal and use /mcp.".into(),
        "MCP did not start · codex_apps · unexpected server response: HTTP 401. Run codex in a terminal and use /mcp.".into(),
        "MCP sign-in needed · linear. Run codex mcp login linear in a terminal.".into(),
        format!("Codex hook stopped the turn · {long}"),
    ] {
        s.note(line, false);
    }
    s.history.push(Entry::output(
        "Claude",
        "Shipping is now free on orders of **€50 or more**.",
    ));
    for (name, scheme, size) in [
        ("notices-servers-dark", Dark, [1100, 720]),
        ("notices-servers-light", Light, [1100, 720]),
        ("notices-servers-small", Light, [500, 700]),
    ] {
        app.desk.appearance.scheme = scheme;
        draw(app, name, size)?;
    }
    Ok(())
}
