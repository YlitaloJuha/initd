//! Scenes chosen by a preview name or a dedicated environment variable.
use super::*;

pub(super) fn write(files: &Files<'_>) -> Result<()> {
    let filter = files.names;
    let (dir, mut app, ctx) = app()?;
    let mut draw = renderer(ctx.clone(), files);
    if filter.is_some_and(|s| s.starts_with("code-stats")) {
        app.dialog = Dialog::Stats;
        app.stats.show_code_usage();
        draw(&mut app, "code-stats-empty", [790, 570])?;
        app.store.code_usage.preview();
        draw(&mut app, "code-stats", [1220, 870])?;
        app.desk.appearance.scheme = crate::store::Scheme::Light;
        draw(&mut app, "code-stats-light", [1220, 870])?;
        return draw(&mut app, "code-stats-small", [790, 570]);
    }
    if filter.is_some_and(|v| v.starts_with("code-")) {
        let root = model::normalise(Path::new(env!("CARGO_MANIFEST_DIR")))?;
        app.desk.session_mut().folders = vec![root.clone()];
        let ex = app.explorer.get_mut(&0).unwrap();
        ex.docs.push(Document::open(
            root.join("src/store.rs"),
            std::slice::from_ref(&root),
        )?);
        ex.active = Some(0);
        app.explore_code(crate::intelligence::Mode::Callers, "start_autosave".into());
        draw(&mut app, "code-start", [790, 570])?;
        let service = crate::intelligence::Service::start(vec![root], ctx.clone())?;
        let deadline = Instant::now() + Duration::from_secs(45);
        while service.snapshot().0.is_none() {
            ensure!(Instant::now() < deadline, "index timeout");
            thread::sleep(Duration::from_millis(20));
        }
        app.explorer.get_mut(&0).unwrap().code.service = Some(service);
        draw(&mut app, "code-callers", [1120, 760])?;
        #[cfg(any(windows, target_os = "macos"))]
        {
            // Exercise the real read-only handler with local test requests.
            let service = app
                .explorer
                .get_mut(&0)
                .unwrap()
                .code
                .service
                .as_mut()
                .unwrap();
            service.share(true);
            for (provider, mode, symbol) in [
                (Provider::Claude, "definitions", "start_autosave"),
                (Provider::Codex, "callers", "open_palette"),
                (Provider::Claude, "impact", "save_due"),
                (Provider::Codex, "callers", "start_autosave"),
            ] {
                service.sharing.as_ref().unwrap().grant(provider)
                    .answer(serde_json::json!({"name":"explore_code", "arguments":{"mode":mode, "symbol":symbol}}))
                    .map_err(anyhow::Error::msg)?;
            }
            service.share(false);
            let size = [1120, 760];
            draw(&mut app, "code-activity", size)?;
        }
        app.explore_code(crate::intelligence::Mode::Definitions, "autosave".into());
        app.desk.appearance.scheme = crate::store::Scheme::Light;
        draw(&mut app, "code-symbols", [790, 570])?;
        let size = [790, 570];
        draw(&mut app, "code-activity-light", size)?;
        return Ok(());
    }
    if filter.is_some_and(|s| s.starts_with("turns")) {
        return turns::previews(&mut draw);
    }
    if filter.is_some_and(|s| s.starts_with("dialog-")) {
        return dialogs::previews(&mut draw);
    }
    #[cfg(any(windows, target_os = "macos"))]
    if filter.is_some_and(|s| s.starts_with("agent-")) {
        return agent_bar::previews(&mut draw, files);
    }
    if filter.is_some_and(|s| s.starts_with("dots")) {
        return running_signs::previews(&mut draw, files);
    }
    if filter.is_some_and(|s| s.starts_with("page-")) {
        return pages::pictures(files);
    }
    if filter == Some("learning") {
        app.dialog = Dialog::Learning;
        return draw(&mut app, "learning", [790, 570]);
    }
    if matches!(
        filter,
        Some("automation" | "saved-automations" | "automation-picker")
    ) {
        chat_transcript::collaboration(&mut app, Path::new("Projects"));
        app.desk.session_mut().draft.text =
            "Review yesterday’s changes in web and api. Flag any shipping rules that disagree."
                .into();
        app.schedule.selection.days = model::Repeat::WEEKDAYS;
        app.dialog = Dialog::Schedule;
        if filter == Some("saved-automations") {
            let mut first = schedule_for(app.desk.session(), &Local::now());
            first.task.draft = app.desk.session().draft.clone();
            first.repeat = model::Repeat::WeekdaysOnly(true);
            first.hour = 9;
            first.minute = 0;
            let mut second = first.clone();
            second.repeat = model::Repeat::WeekdaysOnly(false);
            second.enabled = false;
            second.hour = 16;
            second.task.order.route = Route::Single(Provider::Codex);
            second.task.draft.text =
                "Summarize open questions before tomorrow’s release review.".into();
            app.desk.schedules = vec![first, second];
            app.schedule.saved = true;
            return draw(&mut app, "saved-automations", [970, 690]);
        }
        if filter == Some("automation-picker") {
            app.schedule
                .selection
                .worktrees
                .push(app.desk.session().folders[0].clone());
            app.schedule.source = Some((
                app.desk.session().id.clone(),
                app.desk.session().folders.clone(),
            ));
            app.schedule.selection.folders = app.desk.session().folders.clone();
            return draw(&mut app, "automation-picker", [970, 690]);
        }
        return draw(&mut app, "automation", [970, 690]);
    }
    if filter.is_some_and(|v| v.starts_with("group-")) {
        use crate::store::Scheme;
        let root = model::normalise(dir.path())?.join("Storefront");
        std::fs::create_dir(&root)?;
        let file = root.join("checkout.ts");
        std::fs::write(
            &file,
            r#"const FREE_FROM = 5_000;
const DELIVERY = 499;

type Cart = {
  subtotal: number;
  discount: number;
};

export function shipping(cart: Cart) {
  const net = cart.subtotal - cart.discount;
  return net >= FREE_FROM ? 0 : DELIVERY;
}

export function total(cart: Cart) {
  return cart.subtotal
    - cart.discount
    + shipping(cart);
}
"#,
        )?;
        app.sidebar = false;
        for info in &mut app.setup.info {
            info.signed_in = true;
            info.exe = root.join("preview-cli");
        }
        let s = app.desk.session_mut();
        ctx.data_mut(|d| {
            d.insert_persisted(
                egui::Id::new("chat"),
                egui::containers::panel::PanelState {
                    rect: egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(685., 800.)),
                },
            )
        });
        s.title = "Cart".into();
        s.folders = vec![root];
        s.order.route = Route::Single(Provider::Claude);
        for (p, question, answer) in [
            (
                Provider::Claude,
                "@Claude Fix free shipping when a coupon drops the total below €50.",
                "Checkout checked the original subtotal. I changed `shipping` to use the **discounted subtotal**.",
            ),
            (
                Provider::Codex,
                "@Codex Verify the coupon case and the cutoff.",
                "A €55 cart with a €10 coupon now pays **€4.99** for shipping. All three checks pass.\n\n| After discounts | Shipping |\n|---|---|\n| €45.00 | €4.99 |\n| €49.99 | €4.99 |\n| €50.00 | Free |",
            ),
        ] {
            let ask = asked(format!("You · {}", p.name()), question);
            s.history.extend([ask, Entry::output(p.name(), answer)]);
        }
        s.draft.text = "@Claude Add these cases to the test suite.".into();
        let ex = app.explorer.get_mut(&0).unwrap();
        ex.workspace = workspace::scan(s.folders.clone());
        ex.docs.push(Document::open(file, &s.folders)?);
        ex.active = Some(0);
        for (name, scheme) in [("group-dark", Scheme::Dark), ("group-light", Scheme::Light)] {
            app.desk.appearance.scheme = scheme;
            draw(&mut app, name, [1240, 800])?;
        }
        return Ok(());
    }
    #[cfg(unix)]
    if filter.is_some_and(|v| v.starts_with("plugins")) {
        return plugins::pictures(&ctx, &mut draw);
    }
    if filter.is_some_and(|v| v.starts_with("settings-")) {
        return preferences::pictures(&ctx, &mut draw);
    }
    if filter.is_some_and(|v| v.starts_with("tabs-")) {
        use crate::store::Scheme;
        let titles = [
            "Free shipping after a coupon drops the total below the threshold",
            "Cart totals",
            "Refunds",
            "Release notes",
            "Tea catalogue",
            "Discount rules",
        ];
        app.desk.sessions.clear();
        for title in titles {
            let folders = vec![PathBuf::from("/Projects/storefront")];
            let mut s = model::Session::new(folders, Route::Single(Provider::Claude));
            s.title = title.into();
            s.history = vec![
                asked("You · Claude", format!("Check {title}.")),
                Entry::output("Claude", "Shipping now uses the discounted subtotal."),
            ];
            app.desk.sessions.push(s);
        }
        app.desk.open_tabs = (0..titles.len()).collect();
        questionnaire(&mut app, &ctx, Provider::Claude);
        app.desk.active = 1;
        running(&mut app, &ctx, Provider::Codex, working(), 12);
        app.desk.sessions[2].unread = Some(false);
        app.desk.sessions[2].background[0] = true;
        app.desk.sessions[3].unread = Some(true);
        let root = model::normalise(dir.path())?;
        std::fs::write(root.join("rules.md"), "Free from 50")?;
        let mut doc = Document::open(root.join("rules.md"), &[root])?;
        doc.edit(|s| s.push('.'));
        app.explorer.entry(4).or_default().docs.push(doc);
        app.desk.active = 5;
        app.tab = Tab::Sessions;
        app.sidebar = true;
        let schemes = [("dark", Scheme::Dark), ("light", Scheme::Light)];
        for (name, scheme) in schemes {
            app.desk.appearance.scheme = scheme;
            app.dialog = Dialog::None;
            draw(&mut app, &format!("tabs-{name}"), [1430, 640])?;
            draw(&mut app, &format!("tabs-narrow-{name}"), [790, 570])?;
            app.dialog = Dialog::Chat;
            draw(&mut app, &format!("tabs-setting-{name}"), [790, 900])?;
        }
        app.dialog = Dialog::None;
        for (name, scheme) in schemes {
            app.desk.appearance.scheme = scheme;
            draw(&mut app, &format!("tabs-hover-{name}"), [1430, 640])?;
        }
        let ex = app.explorer.remove(&4).unwrap();
        app.explorer.insert(5, ex).unwrap();
        app.explorer.get_mut(&5).unwrap().active = Some(0);
        app.closed = vec![(4, None)];
        app.desk.open_tabs.remove(4);
        for (name, scheme) in schemes {
            app.desk.appearance.scheme = scheme;
            draw(&mut app, &format!("shortcuts-tabs-{name}"), [1430, 640])?;
            draw(
                &mut app,
                &format!("shortcuts-tabs-narrow-{name}"),
                [790, 570],
            )?;
        }
        return Ok(());
    }
    if filter.is_some_and(|v| v.starts_with("reorder-")) {
        return reorder::shots(&ctx, &mut draw);
    }
    if filter.is_some_and(|v| v.starts_with("keys-")) {
        use crate::store::Scheme;
        let p = Provider::Claude;
        app.desk.session_mut().draft.text = "Then update the shipping guide.".into();
        for approval in [true, false] {
            for (name, scheme) in [("dark", Scheme::Dark), ("light", Scheme::Light)] {
                app.desk.appearance.scheme = scheme;
                for (kind, size) in [("", [1130, 740]), ("small-", [790, 570])] {
                    let what = if approval { "approval" } else { "question" };
                    let name = format!("keys-{what}-{kind}{name}");
                    questionnaire(&mut app, &ctx, p);
                    draw(&mut app, &format!("unfocused-{name}"), size)?;
                    let requests = &mut app.jobs.get_mut(&0).unwrap().sides[0].requests;
                    if approval {
                        let command = "cargo test --locked --manifest-path services/checkout/Cargo.toml --test cart_totals -- free_shipping_boundary mixed_currency_orders";
                        let ask = &mut requests[0];
                        ask.questions.clear();
                        ask.detail = format!("Bash\n{{\n  \"command\": \"{command}\"\n}}");
                        ask.action = "Allow once";
                        ask.covers = Some(format!("Bash({command}:*)"));
                    }
                    app.focus_request = true;
                    draw(&mut app, &name, size)?;
                    draw(&mut app, &format!("shortcuts-{name}"), size)?;
                }
            }
        }
        return Ok(());
    }
    if filter.is_some_and(|v| v.starts_with("slider-")) {
        return slider::shots(&ctx, &mut draw);
    }
    #[cfg(unix)]
    if filter.is_some_and(|v| v.starts_with("loose-")) {
        return loose::shots(&ctx, &mut draw);
    }
    if filter.is_some_and(|v| v.starts_with("tooltip-")) {
        return tooltips::shots(&ctx, &mut draw);
    }
    if filter.is_some_and(|v| v.starts_with("emoji-")) {
        return emoji::shots(&mut draw);
    }
    if filter.is_some_and(|v| v.starts_with("jump-")) {
        return jump::shots(&mut draw);
    }
    #[cfg(unix)]
    if filter.is_some_and(|v| v.starts_with("commits-")) {
        return commit_files::shots(&mut draw);
    }
    if filter.is_some_and(|v| v.starts_with("leaks-")) {
        return leaks::shots(&mut draw);
    }
    #[cfg(unix)]
    if filter.is_some_and(|v| v.starts_with("push-")) {
        return pushes::shots(&mut draw);
    }
    #[cfg(unix)]
    if filter.is_some_and(|v| v.starts_with("request-")) {
        return requests::shots(&mut draw);
    }
    #[cfg(unix)]
    if filter.is_some_and(|v| v.starts_with("comments-")) {
        return diff_comments::shots(&mut draw);
    }
    #[cfg(unix)]
    if filter.is_some_and(|v| v.starts_with("info-")) {
        return info::shots(&mut draw);
    }
    #[cfg(unix)]
    if filter.is_some_and(|v| v.starts_with("reply-")) {
        return reply_changes::shots(&mut draw);
    }
    #[cfg(target_os = "macos")]
    if filter.is_some_and(|v| v.starts_with("commands-")) {
        return project_commands::shots(&mut draw);
    }
    if filter.is_some_and(|v| v.starts_with("find-")) {
        use crate::store::Scheme::{Dark, Light};
        let root = model::normalise(dir.path())?.join("Storefront");
        std::fs::create_dir(&root)?;
        let row = "// Shipping rates by region. Anything heavier than a parcel goes through the freight desk first, and the freight desk quotes shipping per pallet.\nexport function shipping(cart: Cart, region: Region) {\n  const net = cart.subtotal - cart.discount;\n  return net >= FREE_FROM ? 0 : shippingRates[region];\n}\n\n";
        let guide = "# Shipping\n\nOrders over **€50** ship free. See the [rates](https://example.invalid/shipping/rates) before you quote a price.\n\n- Standard shipping takes three days\n- *Express* shipping takes one\n";
        app.sidebar = false;
        app.desk.session_mut().folders = vec![root.clone()];
        let ex = app.explorer.get_mut(&0).unwrap();
        for (name, text) in [
            ("checkout.ts", row.repeat(30)),
            ("Shipping.md", guide.to_owned()),
        ] {
            std::fs::write(root.join(name), text)?;
            let doc = Document::open(root.join(name), std::slice::from_ref(&root))?;
            ex.docs.push(doc);
        }
        for (name, scheme, file, size) in [
            ("find-long-line", Dark, 0, [1240, 800]),
            ("find-light", Light, 0, [1240, 800]),
            ("find-dark", Dark, 0, [1240, 800]),
            ("find-small", Dark, 0, [790, 570]),
            ("find-write", Light, 1, [1240, 800]),
        ] {
            app.desk.appearance.scheme = scheme;
            app.explorer.get_mut(&0).unwrap().active = Some(file);
            app.find_in_file();
            draw(&mut app, name, size)?;
        }
        return Ok(());
    }
    #[cfg(any(windows, target_os = "macos"))]
    if filter.is_some_and(|v| v.starts_with("search-")) {
        use crate::store::Scheme::{Dark, Light};
        search::shipping(&mut app, &model::normalise(dir.path())?.join("Storefront"))?;
        for (name, scheme, size) in [
            ("dark", Dark, [1240, 800]),
            ("light", Light, [1240, 800]),
            ("small", Dark, [790, 570]),
        ] {
            app.desk.appearance.scheme = scheme;
            app.open_palette();
            draw(&mut app, &format!("search-{name}"), size)?;
            app.dialog = Dialog::None;
            app.desk.session_mut().draft = Draft::default();
            app.focus_prompt = true;
            draw(&mut app, &format!("search-mention-{name}"), size)?;
            app.dock.launch(dock::Launch::New);
            draw(&mut app, &format!("search-panel-{name}"), size)?;
            app.dock = Default::default();
        }
        return Ok(());
    }
    if filter.is_some_and(|v| v.starts_with("text-")) {
        return find_text::shots(&mut app, dir.path(), &mut draw);
    }
    if filter.is_some_and(|v| v.starts_with("lines-")) {
        use crate::store::Scheme::{Dark, Light};
        let file = compose::scene(&mut app, dir.path())?;
        for (theme, scheme) in [("dark", Dark), ("light", Light)] {
            app.desk.appearance.scheme = scheme;
            for (size, [w, h]) in [("", [1240, 800]), ("-small", [790, 570])] {
                egui::Popup::close_all(&ctx);
                app.desk.session_mut().draft.text.clear();
                app.focus_prompt = true;
                draw(&mut app, &format!("recall-{theme}{size}"), [w, h])?;
                draw(&mut app, &format!("drop-{theme}{size}"), [w, h])?;
                app.explorer.get_mut(&0).unwrap().jump = Some(crate::locations::Location {
                    path: file.clone(),
                    line: 3,
                    column: 1,
                });
                app.desk.session_mut().draft.text = compose::QUOTE.into();
                draw(&mut app, &format!("lines-{theme}{size}"), [w, h])?;
            }
        }
        return Ok(());
    }
    #[cfg(unix)]
    if filter.is_some_and(|s| s.starts_with("notices")) {
        return provider_messages::shots(&mut app, dir.path(), &mut draw);
    }
    if filter == Some("collaboration") {
        chat_transcript::collaboration(&mut app, dir.path());
        return draw(&mut app, "collaboration", [790, 710]);
    }
    #[cfg(any(windows, target_os = "macos"))]
    if let Some(file) = std::env::var_os("INITD_ATTACHMENTS_PREVIEW") {
        let folder = model::normalise(dir.path())?.join("Inventory");
        std::fs::create_dir(&folder)?;
        let path = folder.join("Forecast.xlsx");
        std::fs::copy(file, &path)?;
        app.explorer.get_mut(&0).unwrap().workspace = workspace::scan(vec![folder.clone()]);
        for setup in &mut app.setup.info {
            setup.exe = dir.path().join("preview-cli");
            setup.signed_in = true;
        }
        let reader =
            crate::markitdown::Reader::find(&app.store.dir).context("MarkItDown required")?;
        let s = app.desk.session_mut();
        s.folders = vec![folder];
        s.draft.text = "Check how many raincoats to order using".into();
        s.draft.attach_document(&path, &s.folders)?;
        s.draft.markdown = reader.convert(&[path], &std::sync::atomic::AtomicBool::new(false))?;
        draw(&mut app, "markitdown", [790, 570])?;
        app.dialog = Dialog::PromptPreview;
        draw(&mut app, "markitdown-preview", [790, 570])?;
        app.dialog = Dialog::None;
        let s = app.desk.session_mut();
        s.folders = vec![dir.path().join("storefront")];
        s.draft = Draft::default();
        s.draft.text = "Why is the cart total off by two?".into();
        app.dock.failed_terminal();
        draw(&mut app, "terminal-failure", [940, 570])?;
        return Ok(());
    }
    if std::env::var_os("INITD_SKILLOPT_PREVIEW").is_some() {
        skillopt::example(&mut app, PathBuf::from("/Projects/tea-shop"));
        app.open_macro(Provider::Codex);
        draw(&mut app, "macro", [1100, 720])?;
        skillopt::open_sleep(&mut app);
        draw(&mut app, "sleep", [1100, 720])?;
        draw(&mut app, "sleep-small", [790, 570])?;
        skillopt::open_review(&mut app);
        draw(&mut app, "skillopt", [1100, 720])?;
        draw(&mut app, "skillopt-small", [790, 570])?;
        let folders = app.desk.session().folders.clone();
        let project = app.desk.skills.project_mut(&folders);
        project.learned_mut(Provider::Codex, "sample").accept();
        project.shared.accept();
        app.desk.session_mut().order.profiles[1].project_rules = folders;
        app.dialog = Dialog::PromptPreview;
        draw(&mut app, "applied-rules", [860, 590])?;
        return Ok(());
    }
    if std::env::var_os("INITD_STACK_PREVIEW").is_some() {
        chat_stacks::example(&mut app, &ctx, dir.path())?;
        draw(&mut app, "stacks", [1440, 900])?;
        draw(&mut app, "stacks-small", [790, 570])?;
        app.desk.appearance.scheme = crate::store::Scheme::Light;
        draw(&mut app, "stacks-light", [1440, 900])?;
        draw(&mut app, "stacks-retina", [2038, 1200])?;
        app.dialog = Dialog::Appearance;
        draw(&mut app, "appearance", [1240, 880])?;
        app.dialog = Dialog::Setup;
        provider_versions(&mut app);
        draw(&mut app, "defaults", [1240, 880])?;
        app.show_stack(&ctx, stacks::Kind::Files);
        draw(&mut app, "stacks-preview", [1240, 880])?;
        app.show_stack(&ctx, stacks::Kind::Agents);
        draw(&mut app, "stacks-agent", [1240, 880])?;
        return Ok(());
    }
    draw(&mut app, "welcome", [1100, 720])?;
    app.dialog = Dialog::About;
    draw(&mut app, "initd-updates", [1100, 720])?;
    app.dialog = Dialog::Connect(Provider::Claude);
    draw(&mut app, "provider-setup", [790, 570])?;
    app.dialog = Dialog::None;
    if std::env::var_os("INITD_CHAT_PREVIEW").is_some() {
        chat_transcript::example(&mut app, dir.path());
        let s = app.desk.session_mut();
        let p = Provider::Claude;
        s.order.route = Route::Single(p);
        s.history
            .push(asked("You · Claude", "Run the full cart test suite too."));
        let step = Signal::Step(StepUpdate {
            id: "cart".into(),
            doing: "Running cart tests".into(),
            done: "Ran cart tests".into(),
            detail: "cargo test cart".into(),
            ..Default::default()
        });
        running(&mut app, &ctx, p, vec![step], 12);
        draw(&mut app, "polish", [1130, 890])?;
        draw(&mut app, "polish-small", [790, 570])?;
        app.desk.appearance.scheme = crate::store::Scheme::Light;
        draw(&mut app, "polish-light", [1130, 890])?;
        app.desk.appearance.scheme = crate::store::Scheme::Dark;
        draw(&mut app, "polish-hover", [1130, 890])?;
        questionnaire(&mut app, &ctx, Provider::Claude);
        draw(&mut app, "questionnaire", [1360, 1000])?;
        draw(&mut app, "questionnaire-small", [790, 570])?;
        app.jobs.clear();
        app.desk.session_mut().history.clear();
        for _ in 0..6 {
            chat_transcript::example(&mut app, dir.path());
        }
        let history = &mut app.desk.session_mut().history;
        history[6].body = "What happens when a coupon brings an order below the threshold?".into();
        history[7].body = "Shipping uses the discounted subtotal. A €5 coupon on a €52 order brings the total below €50, so the €4.99 shipping charge applies.".into();
        draw(&mut app, "chapters-small", [790, 570])?;
        app.desk.appearance.scheme = crate::store::Scheme::Light;
        draw(&mut app, "chapters-light", [1130, 890])?;
        return Ok(());
    }
    if std::env::var_os("INITD_COMPOSER_PREVIEW").is_some() {
        let size = [1240, 800];
        app.sidebar = false;
        app.setup.info[0].models = ["Fable 5.2", "Sonnet", "Opus"]
            .map(|name| model::Model {
                id: name.to_lowercase(),
                name: name.into(),
                efforts: vec!["low".into(), "medium".into(), "high".into(), "max".into()],
                fast: Some("fast".into()),
                auto: true,
                ..Default::default()
            })
            .into();
        let profile = &mut app.desk.session_mut().order.profiles[0];
        profile.model = "fable 5.2".into();
        profile.effort = "high".into();
        app.desk.session_mut().history.push(Entry::output("Claude","You can keep reading while files arrive. Select a thumbnail to open the original, then return to the same line."));
        draw(&mut app, "composer", size)?;
        egui::Popup::open_id(&ctx, egui::Id::new("composer models"));
        draw(&mut app, "model-picker", size)?;
        egui::Popup::open_id(&ctx, egui::Id::new("composer permissions"));
        draw(&mut app, "permissions", size)?;
        egui::Popup::close_all(&ctx);
        app.focus_prompt = true;
        app.desk.session_mut().draft.text = "/".into();
        draw(&mut app, "completion", size)?;
        egui::Popup::close_all(&ctx);
        app.desk.freehand_models[0].insert("fable 5.2".into());
        let s = app.desk.session_mut();
        s.history.clear();
        s.title = "Free shipping threshold".into();
        s.draft.text =
            "Add tests for orders just below and exactly at the free shipping threshold.".into();
        egui::Popup::open_id(&ctx, egui::Id::new("composer models"));
        draw(&mut app, "freehand-picker", [1060, 730])?;
        draw(&mut app, "freehand-picker-small", [790, 570])?;
        draw(&mut app, "freehand-tooltip", [790, 570])?;
        egui::Popup::close_all(&ctx);
        let s = app.desk.session_mut();
        s.order.profiles[0].steering = "Use the existing test helpers.".into();
        app.dialog = Dialog::PromptPreview;
        draw(&mut app, "freehand-prompt", [1060, 730])?;
        draw(&mut app, "freehand-prompt-small", [790, 570])?;
        app.dialog = Dialog::None;
        return Ok(());
    }
    standard::write(dir, app, ctx, files, draw)
}
