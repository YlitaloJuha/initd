//! The model that new chats start with, chosen for each provider.
use super::*;

const SIZE: [u32; 2] = [1240, 800];

fn offer(app: &mut App, p: Provider, names: &[&str]) {
    let info = &mut app.setup.info[p as usize];
    info.exe = "/absent/cli".into();
    info.signed_in = true;
    info.models = names
        .iter()
        .map(|name| model::Model {
            id: name.to_lowercase(),
            name: (*name).into(),
            efforts: ["low", "medium", "high"].map(String::from).into(),
            fast: Some("fast".into()),
            ..Default::default()
        })
        .collect();
}

fn pick(app: &mut App, p: Provider, model: &str, effort: &str) {
    let profile = &mut app.desk.session_mut().order.profiles[p as usize];
    profile.model = model.into();
    profile.effort = effort.into();
}

#[test]
fn a_new_chat_and_a_mention_in_it_start_with_the_chosen_default() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    ctx.enable_accesskit();
    offer(&mut app, Provider::Claude, &["Opus", "Sonnet"]);
    offer(&mut app, Provider::Codex, &["Astra", "Nova"]);
    pick(&mut app, Provider::Claude, "opus", "high");
    pick(&mut app, Provider::Codex, "astra", "low");
    app.desk.session_mut().order.profiles[1].mode = "danger-full-access".into();
    egui::Popup::open_id(&ctx, egui::Id::new("composer models"));
    let out = settled(&mut app, &ctx, SIZE, 0.);
    label_pos(&out, "New chats copy this one");
    app.save_at = None;
    let out = click(&mut app, &ctx, SIZE, label_pos(&out, "Set as default"));
    label_pos(&out, "Default for new chats");
    assert!(app.save_at.is_some(), "it is saved");
    // Each provider has its own.
    assert!(app.desk.defaults[1].is_none());
    let out = click(&mut app, &ctx, SIZE, button_pos(&out, "Codex models"));
    click(&mut app, &ctx, SIZE, label_pos(&out, "Set as default"));
    // The rest of a chat is not part of it, least of all full access.
    let default = app.desk.defaults[1].clone().unwrap();
    assert_eq!(
        default,
        model::Profile {
            model: "astra".into(),
            effort: "low".into(),
            ..model::Profile::new(Provider::Codex)
        }
    );
    // Another choice in this chat changes nothing for the next one.
    pick(&mut app, Provider::Claude, "sonnet", "low");
    pick(&mut app, Provider::Codex, "nova", "high");
    app.desk.session_mut().order.profiles[0].fast = true;
    let out = settled(&mut app, &ctx, SIZE, 5.);
    label_pos(&out, "Set as default");
    label_pos(&out, "Now Astra · Low");
    egui::Popup::close_all(&ctx);
    let mut desk = saved(app)?;
    desk.new_session(false);
    let s = desk.session_mut();
    s.draft.text = "@Codex Check this".into();
    let (to, _) = model::addressed(&s.draft.text).unwrap();
    let order = desk.order_on(desk.session(), Route::Single(to));
    let choice = |i: usize| (&*order.profiles[i].model, &*order.profiles[i].effort);
    assert_eq!((choice(0), choice(1)), (("opus", "high"), ("astra", "low")));
    assert!(!order.profiles[0].fast);
    assert_eq!(order.profiles[1].mode, "untrusted");
    Ok(())
}

#[test]
fn a_default_is_cleared_with_the_same_button_and_a_lost_model_is_named() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    offer(&mut app, Provider::Claude, &["Opus", "Sonnet"]);
    pick(&mut app, Provider::Claude, "opus", "high");
    app.desk.session_mut().order.profiles[0].fast = true;
    egui::Popup::open_id(&ctx, egui::Id::new("composer models"));
    let mut out = settled(&mut app, &ctx, SIZE, 0.);
    label_pos(&out, "New chats leave out Fast");
    for set in [true, false, true] {
        let name = if set {
            "Set as default"
        } else {
            "Default for new chats"
        };
        out = click(&mut app, &ctx, SIZE, label_pos(&out, name));
        assert_eq!(app.desk.defaults[0].is_some(), set);
    }
    // Fast is part of the choice, so without it this is another one.
    app.desk.session_mut().order.profiles[0].fast = false;
    let out = settled(&mut app, &ctx, SIZE, 8.);
    label_pos(&out, "Now Opus · High · Fast");
    // Without a list yet, nobody can say that the model is gone.
    let models = std::mem::take(&mut app.setup.info[0].models);
    let out = settled(&mut app, &ctx, SIZE, 10.);
    label_pos(&out, "Now opus · High · Fast");
    app.setup.info[0].models = models[1..].to_vec();
    let out = settled(&mut app, &ctx, SIZE, 12.);
    label_pos(&out, "Gone: opus · High · Fast");
    // The model may stay while its level or Fast goes. New chats could not send then.
    app.desk.session_mut().order.profiles[0].fast = true;
    for (gone, time) in [("level", 12.5), ("fast", 13.)] {
        app.setup.info[0].models = models.clone();
        let model = &mut app.setup.info[0].models[0];
        match gone {
            "level" => model.efforts.retain(|level| level != "high"),
            _ => model.fast = None,
        }
        let out = settled(&mut app, &ctx, SIZE, time);
        label_pos(&out, "Default for new chats");
        assert!(mentions(&out, "Gone: Opus"), "{gone}");
    }
    app.setup.info[0].models = models;
    app.desk.session_mut().order.profiles[0].fast = false;
    // The smallest window has the button too, above the reasoning it belongs to.
    let out = settled(&mut app, &ctx, [790, 570], 14.);
    let (title, button) = (
        label_pos(&out, "Reasoning"),
        label_pos(&out, "Set as default"),
    );
    assert!(button.y > title.y + 100. && button.x > title.x - 40.);
    Ok(())
}
