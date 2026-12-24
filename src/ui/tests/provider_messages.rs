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
        app.desk.session_mut().draft.text = "My own words".into();
        let out = settled(&mut app, &ctx, SIZE, 21.);
        let out = click(&mut app, &ctx, SIZE, label_pos(&out, OFFER));
        assert!(shows(&out, OFFER));
        let s = app.desk.session_mut();
        assert_eq!(s.draft.text, "My own words");
        assert_eq!(s.thread(p, false).id.as_deref(), Some(id));

        s.draft.text.clear();
        let out = settled(&mut app, &ctx, SIZE, 23.);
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
fn other_failures_never_offer_to_replace_a_conversation() -> Result<()> {
    for (p, id, prompt) in [
        (Provider::Claude, "claude-thread", "api-failure"),
        (Provider::Claude, "original", "wrong-session"),
        (Provider::Codex, "codex-thread", "api-failure"),
        (Provider::Codex, "busy", "hello"),
        (Provider::Codex, "other", "hello"),
    ] {
        let (_f, _dir, mut app, ctx) = stand_in()?;
        app.desk.session_mut().thread_mut(p, false).id = Some(id.into());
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

type Draw<'a> = &'a mut dyn FnMut(&mut App, &str, [u32; 2]) -> Result<()>;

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
    draw(app, "notices-lost-draft", [1100, 720])
}
