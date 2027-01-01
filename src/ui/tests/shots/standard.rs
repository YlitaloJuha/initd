//! Default set of desktop previews, sharing one simulated session.
use super::*;

pub(super) fn write(
    dir: tempfile::TempDir,
    mut app: App,
    ctx: Context,
    files: &Files<'_>,
    mut draw: impl FnMut(&mut App, &str, [u32; 2]) -> Result<()>,
) -> Result<()> {
    #[cfg(any(windows, target_os = "macos"))]
    {
        app.dock.launch(dock::Launch::New);
        draw(&mut app, "side-panel", [1430, 790])?;
        draw(&mut app, "shortcuts", [1430, 790])?;
        draw(&mut app, "shortcuts-small", [790, 570])?;
        draw(&mut app, "side-panel-small", [790, 570])?;
        app.dock.launch(dock::Launch::Browser);
        draw(&mut app, "browser-tab", [1100, 720])?;
        app.dock = dock::Dock::default();
        app.dock
            .loaded_browser("https://www.example.org/cart?code=demo#total");
        // A pane of the default width for this window, not the last one.
        ctx.data_mut(|d| d.remove::<egui::panel::PanelState>(egui::Id::new("workbench")));
        draw(&mut app, "browser-page", [1500, 720])?;
        draw(&mut app, "browser-page-small", [790, 570])?;
        app.desk.appearance.scheme = crate::store::Scheme::Light;
        draw(&mut app, "browser-page-light", [1500, 720])?;
        app.desk.appearance.scheme = crate::store::Scheme::Dark;
        app.dock = dock::Dock::default();
    }
    provider_versions(&mut app);
    app.dialog = Dialog::Setup;
    draw(&mut app, "providers", [790, 570])?;
    app.setup.info = Default::default();
    app.setup.versions = Default::default();
    app.desk.news.channels = Default::default();
    for (name, dialog) in [
        ("commands", Dialog::Help),
        ("palette", Dialog::Palette),
        ("github", Dialog::GitHub),
    ] {
        app.dialog = dialog;
        if app.dialog == Dialog::Palette {
            app.open_palette();
        }
        draw(&mut app, name, [790, 570])?;
    }
    app.dialog = Dialog::None;
    let root = dir.path().join("workspace");
    std::fs::create_dir_all(root.join("api/src"))?;
    std::fs::create_dir_all(root.join("web"))?;
    for sub in [
        "config",
        "docs",
        "scripts",
        "src/routes",
        "src/store",
        "tests",
    ] {
        std::fs::create_dir_all(root.join("api").join(sub))?;
    }
    for f in [
        "src/auth.rs",
        "src/cart.rs",
        "src/lib.rs",
        "src/router.rs",
        ".gitignore",
        "README.md",
        "Cargo.lock",
        "docs/setup.md",
        "tests/cart.rs",
    ] {
        std::fs::write(root.join("api").join(f), "")?;
    }
    std::fs::write(
        root.join("api/src/main.rs"),
        "use cart::{Cart, Currency};\n\nfn main() {\n    let mut cart = Cart::new(Currency::Eur);\n    cart.add(\"Earl Grey\", 2, 490);\n    cart.add(\"Sencha\", 1, 850);\n\n    // Prices are in cents.\n    let total = cart.total();\n    println!(\"Total: {total}\");\n}\n",
    )?;
    std::fs::write(root.join("api/Cargo.toml"), "[package]")?;
    let dirs = model::folders(&[root.join("api"), root.join("web")])?;
    for d in &dirs {
        process::output(
            process::command(&process::locate("git").unwrap())
                .args(["init", "-q", "-b", "feat/cart-totals"])
                .arg(d),
            10,
            4096,
        )?;
    }
    app.tab = Tab::Files;
    for setup in &mut app.setup.info {
        setup.exe = dir.path().join("preview-cli");
        setup.signed_in = true;
    }
    let s = app.desk.session_mut();
    s.folders = dirs.clone();
    s.order.route = Route::Single(Provider::Codex);
    s.threads[1].usage = model::Usage {
        used: Some(42_000),
        limit: Some(200_000),
    };
    let mut work = workspace::scan(dirs.clone());
    work.children
        .insert(dirs[0].join("src"), workspace::list(&dirs[0].join("src"))?);
    let ex = app.explorer.get_mut(&0).unwrap();
    ex.workspace = work;
    ex.docs
        .push(Document::open(root.join("api/src/main.rs"), &dirs)?);
    ex.active = Some(0);
    s.title.clear();
    draw(&mut app, "workspace", [1360, 830])?;
    let usage = std::mem::replace(
        &mut app.desk.session_mut().threads[1].usage,
        model::Usage {
            used: Some(29_070),
            limit: Some(1_000_000),
        },
    );
    egui::Popup::open_id(&ctx, chat::context_id());
    draw(&mut app, "context-tokens", [1360, 830])?;
    egui::Popup::close_all(&ctx);
    app.desk.session_mut().threads[1].usage = usage;
    let s = app.desk.session_mut();
    s.title = "Review the cart changes".into();
    s.history.push(Entry {
        exchanges: vec![],
        author: "You  ·  Codex".into(),
        model: String::new(),
        freehand: false,
        body: "How is the total calculated?".into(),
        work: None,
        files: vec![],
        failed: false,
        input: true,
        locations: vec![],
        macros: vec![],
        questions: vec![],
        sent: None,
        changes: None,
    });
    s.history.push(Entry::output("Codex","The cart stores prices in cents. Two tins of Earl Grey at €4.90 and one tin of Sencha at €8.50 come to €18.30."));
    s.order.profiles[1].model = "gpt-6.3-astra".into();
    s.order.profiles[1].effort = "high".into();
    app.setup.info[1].models.push(model::Model {
        id: "gpt-6.3-astra".into(),
        name: "GPT-6.3".into(),
        efforts: vec!["high".into()],
        fast: Some("priority".into()),
        ..Default::default()
    });
    draw(&mut app, "editor", [1300, 800])?;
    app.tab = Tab::Changes;
    draw(&mut app, "git", [1160, 730])?;
    repository_previews(&root, &app, &ctx, files.names, &mut draw)?;
    app.tab = Tab::Files;
    draw(&mut app, "narrow", [800, 580])?;
    {
        // A whole exchange: a picture, prompts, replies, initd's remark and waiting prompts.
        let (_temp, mut chat, _) = self::app()?;
        chat.setup.info = app.setup.info.clone();
        let mut shot = image::RgbaImage::from_pixel(320, 200, image::Rgba([23, 23, 23, 255]));
        for (x, y, pixel) in shot.enumerate_pixels_mut() {
            if (x / 40 + y / 40) % 2 == 0 {
                *pixel = image::Rgba([52, 107, 241, 255]);
            }
        }
        let picture = media::store(&chat.store.media, shot)?;
        loaded(&mut chat, &ctx, &picture, false)?;
        let s = chat.desk.session_mut();
        s.folders = dirs.clone();
        s.title = "Cart totals".into();
        s.history = app.desk.session().history.clone();
        s.history[0].files.push(picture);
        s.note(
            "Codex context cleared. The next prompt starts a new conversation.",
            false,
        );
        s.history.push(asked(
            "You  ·  Claude",
            "Now add free shipping for orders of €50 or more.\nKeep the totals in cents and cover the boundary in the cart tests.",
        ));
        s.history.push(Entry::output(
            "Claude",
            "Orders of €50 or more now ship free.\n\n```rust\nconst FREE_SHIPPING_FROM: u32 = 5_000;\n```\n\nThe boundary test covers €49.99 and €50.00.",
        ));
        s.paused = true;
        for text in [
            "Run the cart tests again and show me anything that still fails.",
            "/clear",
            "Then update the README example\nwith the new shipping rule.",
        ] {
            s.queue.push_back(Pending::plain(s.order.clone(), text));
        }
        draw(&mut chat, "conversation", [1300, 960])?;
        draw(&mut chat, "conversation-small", [790, 570])?;

        // A turn in progress under a reply that kept its steps.
        let s = chat.desk.session_mut();
        s.queue.clear();
        s.paused = false;
        s.history.last_mut().unwrap().work = Some(model::Work {
            secs: 37,
            steps: vec![
                (false, "Read cart.rs".into()),
                (false, "Edited cart.rs".into()),
                (false, "Ran the cart tests".into()),
            ],
            ..Default::default()
        });
        s.history.push(asked(
            "You  ·  Claude",
            "Cover the boundary in the cart tests.",
        ));
        let p = Provider::Claude;
        running(&mut chat, &ctx, p, working(), 72);
        let job = chat.jobs.get_mut(&chat.desk.active).unwrap();
        job.sides[p as usize].steps[2].shown = true;
        draw(&mut chat, "activity", [1300, 960])?;
        draw(&mut chat, "activity-small", [790, 570])?;
        let s = chat.desk.session_mut();
        for (text, images, peer) in [
            (
                "Run the cart tests again and show me anything that still fails.",
                0,
                false,
            ),
            (
                "Match the summary to these screens and keep the spacing of the old one.",
                2,
                false,
            ),
            (
                "Agree on how refunds round, then write it down in the README.",
                0,
                true,
            ),
            ("/clear", 0, false),
        ] {
            let mut next = Pending::plain(s.order.clone(), text);
            next.draft.images = vec!["screen.png".into(); images];
            next.draft.peer = peer.then(|| (Provider::Codex, Default::default()));
            s.queue.push_back(next);
        }
        draw(&mut chat, "queue", [1300, 960])?;
        draw(&mut chat, "queue-small", [790, 570])?;
        chat.desk.appearance.scheme = crate::store::Scheme::Light;
        draw(&mut chat, "queue-light", [1300, 960])?;
        chat.desk.appearance.scheme = crate::store::Scheme::Dark;
        chat.desk.session_mut().queue.clear();
        let mut ask = provider::interaction::Request::questionnaire(vec![]);
        let bash = |command: &str| format!("Bash\n{{\n  \"command\": \"{command}\"\n}}");
        ask.detail = bash("cargo test --locked cart");
        ask.action = "Allow once";
        ask.covers = Some("Bash(cargo test:*)".into());
        let live = &mut chat.jobs.get_mut(&chat.desk.active).unwrap().sides[p as usize];
        live.requests.push_back(ask);
        draw(&mut chat, "run-grant", [1300, 960])?;
        chat.desk.appearance.scheme = crate::store::Scheme::Light;
        draw(&mut chat, "run-grant-light", [1300, 960])?;
        let long = "cargo test --locked --manifest-path services/checkout/Cargo.toml --features gift-cards,free-shipping --test cart_totals -- --nocapture free_shipping_boundary discount_rounding mixed_currency_orders refunds";
        let live = &mut chat.jobs.get_mut(&chat.desk.active).unwrap().sides[p as usize];
        live.requests[0].detail = bash(long);
        live.requests[0].covers = Some(format!("Bash({long}:*)"));
        draw(&mut chat, "run-grant-light-small", [790, 570])?;
        chat.desk.appearance.scheme = crate::store::Scheme::Dark;
        draw(&mut chat, "run-grant-small", [790, 570])?;
        chat.jobs.clear();
    }
    #[cfg(unix)]
    {
        use crate::engine::tests::{Fixture, wait_for};
        use crate::provider::interaction::Reply;
        let f = Fixture::new()?;
        for (p, prompt, name, size) in [
            (Provider::Claude, "question", "questions", [790, 570]),
            (Provider::Codex, "approvals", "approval", [1220, 760]),
        ] {
            let i = p as usize;
            let s = app.desk.session_mut();
            let previous = s.order.route;
            s.order.route = Route::Single(p);
            let mut j = f.launch(s, s.order.route, prompt, &ctx)?;
            let count = if p == Provider::Claude { 1 } else { 2 };
            assert!(!wait_for(&mut j, s, &ctx, |j| j.sides[i].requests.len() == count)?);
            if p == Provider::Claude {
                j.sides[i].requests[0].questions[0].select(0);
                j.sides[i].requests[0].questions[0].select(1);
            }
            app.jobs.insert(0, j);
            draw(&mut app, name, size)?;
            let mut j = app.jobs.remove(&0).unwrap();
            for q in j.sides[i].requests.drain(..) {
                let response = if q.detail.contains("second.txt") {
                    Reply::Decline
                } else {
                    q.answer().unwrap()
                };
                q.respond(response);
            }
            let s = app.desk.session_mut();
            assert!(wait_for(&mut j, s, &ctx, |_| false)?);
            assert!(!s.history.pop().unwrap().failed);
            s.threads[i] = Default::default();
            s.order.route = previous;
            s.ledger = Default::default();
            s.subsessions.clear();
        }
    }
    app.desk.session_mut().draft.text = "Simplify the folder picker.".into();
    app.dialog = Dialog::Schedule;
    draw(&mut app, "automations", [860, 630])?;
    app.dialog = Dialog::None;
    app.open_macro(Provider::Codex);
    app.macro_form = MacroForm {
        text: "Keep each change small and explain any trade-offs.".into(),
        enabled: true,
    };
    draw(&mut app, "macro", [1100, 720])?;
    let now = jiff::Timestamp::now().as_second();
    for day in 0..7 {
        for p in BOTH {
            for n in 0..(2 + (day * 23 + p as i64 * 5) % 9) {
                app.desk
                    .session_mut()
                    .ledger
                    .records
                    .push(crate::usage::Record {
                        provider: p,
                        at: now - day * 86400 - 3600,
                        ms: 6000 + n as u64 * 1800,
                        freehand: false,
                        background: n == 4,
                        failed: false,
                        fast: n == 3,
                        charges: vec![crate::usage::Charge {
                            model: match (p, n % 3) {
                                (Provider::Claude, 0) => "claude-opus-5-5",
                                (Provider::Claude, _) => "claude-sonnet-5-5",
                                (Provider::Codex, _) => "gpt-6.3-astra",
                            }
                            .into(),
                            tokens: Some(crate::usage::Tokens {
                                input: 12750,
                                read: 31000 * (1 + (day as u64 * 7 + n as u64) % 5),
                                write: if p == Provider::Claude { 1800 } else { 0 },
                                output: 3960,
                                reasoning: 300,
                            }),
                            usd: if p == Provider::Claude {
                                Some(0.067)
                            } else {
                                None
                            },
                        }],
                    });
            }
        }
    }
    app.dialog = Dialog::Stats;
    draw(&mut app, "usage", [1180, 800])?;
    draw(&mut app, "usage-small", [790, 570])?;
    app.stats.section = stats::Section::Cost;
    draw(&mut app, "cost", [920, 765])?;
    draw(&mut app, "cost-large", [1440, 1000])?;
    app.stats.section = stats::Section::Limits;
    for p in BOTH {
        let window = |label: &str, used: f64, minutes: i64, reset: i64| crate::usage::Window {
            label: label.into(),
            used: Some(used),
            reset: Some(now + reset),
            seen: now,
            state: "".into(),
            minutes: Some(minutes),
            spent: false,
        };
        app.desk.session_mut().ledger.limits[p as usize] = vec![
            window("5 h", 21. + p as usize as f64 * 30., 300, 6350),
            window("Weekly", 70. - p as usize as f64 * 55., 10080, 61_000),
        ];
    }
    draw(&mut app, "limits", [800, 580])?;
    draw(&mut app, "limits-large", [1440, 1000])?;
    app.dialog = Dialog::None;
    app.desk.session_mut().draft.text.clear();
    app.hide_editor = true;
    app.dialog = Dialog::Terminal("/mcp".into());
    draw(&mut app, "terminal", [920, 635])?;
    #[cfg(unix)]
    if files
        .names
        .is_none_or(|names| names.split(',').any(|name| name.starts_with("plugins-")))
    {
        plugins::pictures(&ctx, &mut draw)?;
    }
    pages::pictures(files)?;
    app.desk.news.items.push(news::Item {
        provider: Provider::Codex,
        title: "Example desktop release".into(),
        url: "https://developers.openai.com/codex/changelog/".into(),
        date: "16 Dec".into(),
        published: 0,
        summary: "".into(),
        desktop_mention: true,
        pinned: true,
        unread: false,
        note: "Check whether this is available from the CLI.".into(),
    });
    app.desk.news.channels[0] = news::Channels {
        latest: "2.1.0".into(),
        ..Default::default()
    };
    app.desk.news.channels[1] = news::Channels {
        latest: "0.170.0".into(),
        ..Default::default()
    };
    app.setup.jump_to_updates = true;
    app.dialog = Dialog::Setup;
    draw(&mut app, "updates", [1100, 720])?;
    app.dialog = Dialog::None;
    let path = media::store(
        &app.store.media,
        media::load(Path::new("build/narrow.png"))?,
    )?;
    app.desk.session_mut().draft.images.push(path.clone());
    app.preview(&ctx, path.clone(), Some(0));
    loaded(&mut app, &ctx, &path, true)?;
    draw(&mut app, "image-preview", [790, 570])?;
    app.paint.editor.as_mut().unwrap().editing = true;
    draw(&mut app, "annotate", [1100, 720])?;
    draw(&mut app, "annotate-small", [790, 570])?;
    app.paint.editor = None;
    loaded(&mut app, &ctx, &path, false)?;
    draw(&mut app, "attachment", [1100, 720])?;
    // Render the optional multi-repository fixture without modifying it.
    if let Some(path) = std::env::var_os("INITD_PREVIEW_FIXTURE") {
        let fixture = PathBuf::from(path);
        let dirs = model::folders(&[fixture.join("demo"), fixture.join("plc-line")])?;
        let (_temp, mut demo, _) = self::app()?;
        demo.tab = Tab::Files;
        demo.desk.session_mut().folders = dirs.clone();
        for info in &mut demo.setup.info {
            info.signed_in = true;
        }
        let ex = demo.explorer.get_mut(&0).unwrap();
        ex.workspace = workspace::scan(dirs.clone());
        let src = dirs[0].join("src");
        ex.workspace
            .children
            .insert(src.clone(), workspace::list(&src)?);
        let cart = src.join("cart.ts");
        let changes = workspace::line_changes(&dirs[0], &cart)?;
        assert_eq!((changes.added, changes.removed), (1, 0));
        assert_eq!(changes.at(4), Some(workspace::Mark::Added));
        ex.git_lines.insert(cart.clone(), changes);
        ex.docs.push(Document::open(cart, &dirs)?);
        ex.active = Some(0);
        draw(&mut demo, "demo", [1360, 830])?;
    }
    #[cfg(unix)]
    {
        use crate::engine::tests::{Fixture, wait_for};
        let fixture = Fixture::new()?;
        let (_dir, mut live, _) = self::app()?;
        live.setup.info = fixture.providers.clone();
        let p = Provider::Codex;
        let session = live.desk.session_mut();
        session.title = "Review the cart".into();
        session.folders = vec![fixture.root.clone()];
        session.order.route = Route::Single(p);
        let mut job = fixture.launch(session, session.order.route, "bg-shell-stop", &ctx)?;
        assert!(wait_for(&mut job, session, &ctx, |_| false)?);
        let prompt = asked(
            "You  ·  Codex",
            "Check the cart totals in the background. Let me know when the review is complete.",
        );
        session.history.insert(0, prompt);
        live.background_jobs.insert((0, p), job);
        live.tab = Tab::Agents;
        live.sidebar = true;
        draw(&mut live, "agents", [1100, 690])?;
        draw(&mut live, "agents-narrow", [790, 570])?;
        let job = &live.background_jobs[&(0, p)];
        job.stop_agent(&job.sides[p as usize].targets["sibling"])?;
        background::until(&mut live, &ctx, |app| {
            app.background_jobs[&(0, p)].sides[p as usize].agents["sibling"].1 == "stopping"
        });
        draw(&mut live, "agents-stopping", [790, 570])?;
        std::fs::write(fixture.root.join("gone"), "")?;
        background::until(&mut live, &ctx, |app| app.background_jobs.is_empty());
        draw(&mut live, "background-result", [790, 570])?;
    }
    Ok(())
}

fn repository_previews(
    root: &Path,
    source: &App,
    ctx: &Context,
    filter: Option<&str>,
    mut draw: impl FnMut(&mut App, &str, [u32; 2]) -> Result<()>,
) -> Result<()> {
    if let Some(names) = filter
        && !names.split(',').any(|name| {
            matches!(
                name,
                "commit-tree" | "commit-details" | "session-tabs" | "review"
            ) || name.starts_with("review-")
        })
    {
        return Ok(());
    }
    let (_temp, mut demo, _) = app()?;
    let shop = root.join("storefront");
    commits::fixture(&shop)?;
    std::fs::write(
        shop.join("README.md"),
        "# Tea shop\n\nThe cart stores **whole cents** and applies discounts before shipping.\n\n## Checkout\n\n1. Sum the price of each item times its quantity.\n2. Subtract the discount, down to a minimum of zero.\n3. Add shipping for orders below €50.\n\n## Example order\n\n| Tea | Quantity | Unit price |\n| --- | ---: | ---: |\n| Earl Grey | 2 | €4.90 |\n| Sencha | 1 | €8.50 |\n\n> The subtotal is **€18.30** before discounts.\n\n## Run the tests\n\n```sh\nnpm test\n```\n",
    )?;
    let projects = model::folders(&[shop.clone(), root.join("api"), root.join("web")])?;
    demo.desk.session_mut().folders = vec![projects[2].clone()];
    demo.desk.session_mut().title = "Landing page".into();
    demo.desk.new_session(false);
    demo.desk.show_session(1);
    let s = demo.desk.session_mut();
    s.folders = projects.clone();
    s.title = "Cart totals".into();
    s.history = source.desk.session().history.clone();
    s.history[0].files.push(shop.join("src/cart.ts"));
    for (i, request) in ["Review cart rounding", "Check discount coverage"]
        .into_iter()
        .enumerate()
    {
        s.subsessions.push_back(model::Subsession {
            provider: Provider::Codex,
            id: format!("preview-{i}"),
            description: request.into(),
            status: "completed".into(),
        });
    }
    let ex = demo.explorer.entry(1).or_default();
    ex.workspace = workspace::scan(projects.clone());
    ex.docs
        .push(Document::open(shop.join("README.md"), &projects)?);
    ex.active = Some(0);
    demo.tab = Tab::Changes;
    draw(&mut demo, "commit-tree", [1440, 862])?;
    let head = workspace::history::log(&shop, false, 1)?.commits.remove(0);
    demo.commit = Some(history::Inspection::new(ctx, shop, head));
    demo.dialog = Dialog::Commit;
    draw(&mut demo, "commit-details", [1250, 800])?;
    demo.dialog = Dialog::None;
    demo.tab = Tab::Sessions;
    draw(&mut demo, "session-tabs", [1360, 790])?;
    let shop = projects[0].clone();
    commits::edits(&shop)?;
    demo.tab = Tab::Changes;
    let ex = demo.explorer.get_mut(&1).unwrap();
    ex.workspace = workspace::scan(projects.clone());
    let cart = shop.join("src/cart.ts");
    ex.docs.push(Document::open(cart.clone(), &projects)?);
    ex.active = Some(1);
    draw(&mut demo, "review-count", [1440, 862])?;
    demo.review_file(&cart);
    draw(&mut demo, "review", [1250, 800])?;
    let ex = demo.explorer.get_mut(&1).unwrap();
    ex.docs[1].edit(|text| text.push_str("// Not saved yet\n"));
    draw(&mut demo, "review-small", [790, 570])?;
    demo.desk.appearance.scheme = crate::store::Scheme::Light;
    demo.review_file(&cart);
    draw(&mut demo, "review-light", [1250, 800])?;
    demo.review_file(&shop.join("src/shipping/rates/international-express.ts"));
    draw(&mut demo, "review-long", [790, 570])?;
    Ok(())
}

#[test]
fn the_session_tabs_preview_works_without_a_commit_or_review_request() -> Result<()> {
    let (dir, mut source, ctx) = app()?;
    for name in ["api", "web"] {
        std::fs::create_dir(dir.path().join(name))?;
    }
    source
        .desk
        .session_mut()
        .history
        .push(asked("You", "Review the cart"));
    let mut shown = 0;
    repository_previews(
        dir.path(),
        &source,
        &ctx,
        Some("session-tabs"),
        |scene, name, size| {
            if name == "session-tabs" {
                assert!(matches!(scene.tab, Tab::Sessions));
                let out = render(scene, &ctx, size, 1.);
                assert!(shows(&out, "Cart totals"));
                assert!(shows(&out, "Landing page"));
                shown += 1;
            }
            Ok(())
        },
    )?;
    assert_eq!(shown, 1);
    Ok(())
}
