//! Where a sign that something runs is drawn, and how often it wakes the window.
use super::*;

const SIZE: [u32; 2] = [1100, 820];
const SMALL: [u32; 2] = [790, 570];

// A chat at work, with a command that runs or a reply that is being thought out.
fn at_work(command: bool) -> Result<(tempfile::TempDir, App, Context)> {
    let (dir, mut app, ctx) = app()?;
    app.sidebar = false;
    let s = app.desk.session_mut();
    s.title = "Shipping rules".into();
    s.folders = vec!["shop".into()];
    let prompt = "Check the shipping rules and fix the totals.";
    s.history.push(asked("You  ·  Claude", prompt));
    let mut said = working();
    if command {
        said.push(Signal::Step(StepUpdate {
            id: "5".into(),
            doing: "Running cargo test".into(),
            done: "Ran cargo test".into(),
            detail: "cargo test --locked".into(),
            ..Default::default()
        }));
    }
    running(&mut app, &ctx, Provider::Claude, said, 42);
    Ok((dir, app, ctx))
}

fn with_agents(app: &mut App) {
    app.sidebar = true;
    app.tab = Tab::Agents;
    let live = &mut app.jobs.get_mut(&0).unwrap().sides[0];
    for (id, name) in [("a", "Read the cart"), ("b", "Compare the totals")] {
        live.agents
            .insert(id.into(), (name.into(), "running".into()));
        live.since.insert(id.into(), Instant::now());
    }
}

// The settings while one CLI is checked and the other one updated.
fn providers_at_work(app: &mut App) {
    app.dialog = Dialog::Setup;
    app.setup.checking[0] = true;
    app.setup.updating[1] = true;
    for (info, version) in app.setup.info.iter_mut().zip(["2.1.0", "0.180.0"]) {
        info.version = version.into();
        info.signed_in = true;
        info.models = vec![model::Model::default()];
    }
}

#[test]
fn a_check_and_an_update_move_in_the_settings() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    // Without the welcome behind it, which says the same.
    app.desk.session_mut().history.push(asked("You", "Hello"));
    providers_at_work(&mut app);
    for n in 0..8 {
        render(&mut app, &ctx, SIZE, f64::from(n) * 0.1);
    }
    let out = render(&mut app, &ctx, SIZE, 1.);
    assert!(shows(&out, "Checking for updates…") && shows(&out, "Installing update…"));
    // One beside each name, and the one at the bottom that stays when the settings close.
    assert_eq!(grids(&out).len(), 3, "{:?}", grids(&out));
    Ok(())
}

// Sleeps as the window would, so it counts the frames that would really be drawn.
#[test]
#[ignore = "Count the frames that running signs ask for, in real time"]
fn frames_a_second() -> Result<()> {
    let count = |app: &mut App, ctx: &Context, size| {
        let warm = Duration::from_secs(1);
        let sample = Duration::from_secs(5);
        let start = Instant::now();
        let mut frames = 0;
        loop {
            let now = start.elapsed();
            if now >= warm + sample {
                assert!(frames > 0, "No frames during the sample at {size:?}");
                return f64::from(frames) / sample.as_secs_f64();
            }
            let out = render(app, ctx, size, now.as_secs_f64());
            if now >= warm {
                if frames == 0 {
                    assert!(!grids(&out).is_empty(), "No running sign at {size:?}");
                }
                frames += 1;
            }
            // Draw at most 60 times a second. A window with no scheduled
            // repaint must still wake when the measurement ends.
            let due = now + Duration::from_secs_f64(1. / 60.);
            let elapsed = start.elapsed();
            let wait = wake(&out).max(due.saturating_sub(elapsed));
            thread::sleep(wait.min((warm + sample).saturating_sub(elapsed)));
        }
    };
    let (_dir, mut app, ctx) = at_work(true)?;
    println!("Running turn: {}", count(&mut app, &ctx, SIZE));
    println!("Small window: {}", count(&mut app, &ctx, SMALL));
    with_agents(&mut app);
    println!("With agents: {}", count(&mut app, &ctx, SIZE));
    let (_dir, mut app, ctx) = self::app()?;
    // Without the welcome, where Flick moves.
    app.desk.session_mut().history.push(asked("You", "Hello"));
    providers_at_work(&mut app);
    println!("Provider check: {}", count(&mut app, &ctx, SIZE));
    Ok(())
}

fn grids(out: &egui::FullOutput) -> Vec<egui::Rect> {
    let dots = |s: &egui::epaint::ClippedShape| match &s.shape {
        // Sixteen dots with four corners each, all in shades of one color.
        egui::Shape::Mesh(m) if m.vertices.len() == 64 && m.indices.len() == 96 => {
            Some(m.calc_bounds())
        }
        _ => None,
    };
    out.shapes.iter().filter_map(dots).collect()
}

// How many signs stand right before this text.
fn before(out: &egui::FullOutput, caption: &str) -> usize {
    let beside = |grid: &&egui::Rect| {
        texts(out).any(|t| {
            let text = t.visual_bounding_rect();
            t.galley.text() == caption
                && (text.center().y - grid.center().y).abs() < 4.
                && (0. ..16.).contains(&(text.left() - grid.right()))
        })
    };
    grids(out).iter().filter(beside).count()
}

fn wake(out: &egui::FullOutput) -> Duration {
    out.viewport_output[&egui::ViewportId::ROOT].repaint_delay
}

#[test]
fn a_turn_says_what_it_does() -> Result<()> {
    let sign = |app: &App| Sign::of(&app.jobs[&0]);
    let (_dir, app, _) = at_work(false)?;
    assert_eq!(sign(&app), Some(Sign::Think));
    let (_dir, mut app, ctx) = at_work(true)?;
    // Until a step has gone on for a moment, so that quick ones do not flicker.
    assert_eq!(sign(&app), Some(Sign::Think));
    thread::sleep(Duration::from_millis(1010));
    assert_eq!(sign(&app), Some(Sign::Work));
    app.jobs[&0].stop();
    assert_eq!(sign(&app), None);
    let ask = provider::interaction::Request::questionnaire(vec![]);
    running(&mut app, &ctx, Provider::Claude, vec![Signal::Ask(ask)], 42);
    assert_eq!(sign(&app), None, "it waits for a person");
    Ok(())
}

#[test]
fn a_running_turn_has_one_moving_sign_beside_its_text() -> Result<()> {
    for size in [SIZE, SMALL] {
        let (_dir, mut app, ctx) = at_work(true)?;
        for n in 0..8 {
            render(&mut app, &ctx, size, f64::from(n) * 0.1);
        }
        let out = render(&mut app, &ctx, size, 1.);
        // One in the tab and one before the words, on their line.
        let found = grids(&out);
        assert_eq!(found.len(), 2, "{found:?}");
        assert_eq!(before(&out, "Running cargo test"), 1, "{found:?}");
        assert!(found.iter().any(|r| r.bottom() < 36.), "in the tab");
        // Flick keeps still. Without motion nothing but the clock wakes the window.
        app.desk.appearance.reduce_motion = true;
        for n in 0..3 {
            render(&mut app, &ctx, size, 2. + f64::from(n));
        }
        let out = render(&mut app, &ctx, size, 6.);
        assert_eq!(grids(&out).len(), 2);
        assert!(wake(&out) > Duration::from_millis(300), "{:?}", wake(&out));
        // And no sign stays once the turn is over.
        app.desk.appearance.reduce_motion = false;
        app.jobs.clear();
        app.desk
            .session_mut()
            .history
            .push(Entry::output("Claude", "Done."));
        app.desk.session_mut().draft.text = "Next".into();
        for n in 0..8 {
            render(&mut app, &ctx, size, 7. + f64::from(n) * 0.3);
        }
        let out = render(&mut app, &ctx, size, 12.);
        assert!(grids(&out).is_empty());
        assert!(wake(&out) > Duration::from_millis(300), "{:?}", wake(&out));
    }
    Ok(())
}

#[test]
fn agents_are_read_out_with_their_state_and_hidden_ones_cost_nothing() -> Result<()> {
    let (_dir, mut app, ctx) = at_work(false)?;
    ctx.enable_accesskit();
    with_agents(&mut app);
    let out = settled(&mut app, &ctx, SIZE, 1.);
    let nodes = &out.platform_output.accesskit_update.as_ref().unwrap().nodes;
    let said = |text: &str| nodes.iter().any(|(_, node)| node.value() == Some(text));
    assert!(said("Read the cart · running"));
    assert_eq!(before(&out, "Compare the totals"), 1);
    let shown = grids(&out).len();
    app.sidebar = false;
    let out = settled(&mut app, &ctx, SIZE, 2.);
    assert!(grids(&out).len() < shown);
    Ok(())
}

// The provider has said nothing for more than two minutes.
fn silent(app: &mut App) {
    let live = &mut app.jobs.get_mut(&0).unwrap().sides[0];
    let heard = live.heard.as_mut().unwrap();
    *heard = heard.checked_sub(Duration::from_secs(121)).unwrap();
}

#[test]
fn a_stalled_chat_stops_moving_everywhere() -> Result<()> {
    let (_dir, mut app, ctx) = at_work(false)?;
    app.sidebar = true;
    app.tab = Tab::Sessions;
    // In the tab, in the list of sessions, in the list of agents and above the message box.
    let moving = grids(&settled(&mut app, &ctx, SIZE, 1.)).len();
    assert!(moving >= 3, "{moving}");
    silent(&mut app);
    let out = settled(&mut app, &ctx, SIZE, 2.);
    assert!(shows(&out, "No recent activity"));
    assert_eq!(grids(&out), []);
    Ok(())
}

// The left edge of a text above the status bar.
fn left(out: &egui::FullOutput, size: [u32; 2], caption: &str) -> f32 {
    let bar = size[1] as f32 - 30.;
    let mut found = texts(out).filter(|t| t.galley.text() == caption && t.pos.y < bar);
    let text = found.next();
    text.unwrap_or_else(|| panic!("{caption} is not there"))
        .pos
        .x
}

#[test]
fn the_words_of_a_turn_stay_in_place_when_the_sign_goes() -> Result<()> {
    for size in [SIZE, SMALL] {
        let (_dir, mut app, ctx) = at_work(true)?;
        let x = left(
            &settled(&mut app, &ctx, size, 1.),
            size,
            "Running cargo test",
        );
        app.jobs[&0].stop();
        let out = settled(&mut app, &ctx, size, 2.);
        assert_eq!(left(&out, size, "Stopping…"), x);
        let (_dir, mut app, ctx) = at_work(false)?;
        silent(&mut app);
        let out = settled(&mut app, &ctx, size, 1.);
        assert_eq!(left(&out, size, "No recent activity"), x);
        let ask = provider::interaction::Request::questionnaire(vec![]);
        running(&mut app, &ctx, Provider::Claude, vec![Signal::Ask(ask)], 42);
        let out = settled(&mut app, &ctx, size, 2.);
        assert_eq!(left(&out, size, "Waiting for you"), x);
    }
    Ok(())
}

// A turn that goes on while its chat is free for the next message.
fn in_background(app: &mut App, ctx: &Context, p: Provider) {
    let s = app.desk.session_mut();
    let said = vec![(p, Signal::Activity("Thinking".into()))];
    let job = Job::replay(Route::Single(p), said, Duration::from_secs(5), s, ctx);
    app.background_jobs.insert((0, p), job);
}

#[test]
fn the_words_of_background_work_stay_in_place_when_the_sign_goes() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    app.desk.session_mut().history.push(asked("You", "Hello"));
    in_background(&mut app, &ctx, Provider::Codex);
    app.sidebar = true;
    app.tab = Tab::Agents;
    let out = settled(&mut app, &ctx, SIZE, 1.);
    let bar = left(&out, SIZE, "Codex · Background");
    let moving = grids(&out).len();
    app.background_jobs[&(0, Provider::Codex)].stop();
    let out = settled(&mut app, &ctx, SIZE, 2.);
    assert_eq!(left(&out, SIZE, "Codex · Stopping…"), bar);
    assert!(moving >= 3, "{moving}");
    assert_eq!(grids(&out), []);
    Ok(())
}

#[test]
fn only_an_agent_that_works_has_a_moving_sign() -> Result<()> {
    let (_dir, mut app, ctx) = at_work(false)?;
    with_agents(&mut app);
    let live = &mut app.jobs.get_mut(&0).unwrap().sides[0];
    let states = [("b", "Done", "completed"), ("c", "Ending", "stopping")];
    for (id, name, state) in states {
        live.agents.insert(id.into(), (name.into(), state.into()));
    }
    // The list beside the chat folds those that are done.
    let out = settled(&mut app, &ctx, SIZE, 1.);
    click(&mut app, &ctx, SIZE, label_pos(&out, "1 finished"));
    let out = settled(&mut app, &ctx, SIZE, ctx.input(|i| i.time + 0.1));
    let on_line = |out: &egui::FullOutput, caption: &str| {
        let rows: Vec<_> = texts(out)
            .filter(|t| t.galley.text() == caption)
            .map(|t| t.visual_bounding_rect())
            .collect();
        let side = |r: &egui::Rect| r.center().x < 340.;
        let near = |g: &egui::Rect, row: &egui::Rect| {
            (g.center().y - row.center().y).abs() < 6. && side(g) == side(row)
        };
        let grids = grids(out);
        let signs = rows.iter().map(|row| grids.iter().any(|g| near(g, row)));
        (rows.len(), signs.filter(|sign| *sign).count())
    };
    // In the sidebar and in the list beside the chat.
    for (name, signs) in [("Read the cart", 2), ("Done", 0), ("Ending", 0)] {
        assert_eq!(on_line(&out, name), (2, signs), "{name}");
    }
    app.jobs[&0].stop();
    let out = settled(&mut app, &ctx, SIZE, ctx.input(|i| i.time + 0.1));
    assert_eq!(on_line(&out, "Read the cart"), (2, 0));
    assert_eq!(grids(&out), []);
    Ok(())
}

#[test]
fn a_session_that_needs_the_person_does_not_move_in_the_lists() -> Result<()> {
    let (_dir, mut app, ctx) = at_work(false)?;
    app.sidebar = true;
    app.tab = Tab::Sessions;
    in_background(&mut app, &ctx, Provider::Codex);
    let place = |out: &egui::FullOutput| {
        let grids = grids(out);
        let tabs = grids.iter().filter(|g| g.bottom() < 36.).count();
        let list = grids.iter().filter(|g| g.top() > 36. && g.right() < 260.);
        (tabs, list.count())
    };
    let out = settled(&mut app, &ctx, SIZE, 1.);
    assert_eq!(place(&out), (1, 1), "{:?}", grids(&out));
    // Its background work goes on, but the request comes first.
    let ask = provider::interaction::Request::questionnaire(vec![]);
    running(&mut app, &ctx, Provider::Claude, vec![Signal::Ask(ask)], 42);
    let out = settled(&mut app, &ctx, SIZE, 2.);
    assert_eq!(place(&out), (0, 0), "{:?}", grids(&out));
    assert!(!grids(&out).is_empty(), "the background work");
    Ok(())
}

#[cfg(any(windows, target_os = "macos"))]
#[test]
fn a_browser_that_starts_moves_at_the_shared_pace_and_is_read_out() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    ctx.enable_accesskit();
    app.desk.session_mut().history.push(asked("You", "Hello"));
    app.dock.loading_browser("");
    for n in 0..8 {
        render(&mut app, &ctx, SIZE, f64::from(n) * 0.1);
    }
    // One sign on an empty page.
    let lines = |out: &egui::FullOutput| {
        let line = |s: &egui::epaint::ClippedShape| match &s.shape {
            egui::Shape::LineSegment { points, stroke }
                if stroke.width == 2. && stroke.color == colors().accent =>
            {
                Some(points[1].x - points[0].x)
            }
            _ => None,
        };
        out.shapes.iter().filter_map(line).collect::<Vec<_>>()
    };
    let out = render(&mut app, &ctx, SIZE, 1.);
    assert_eq!((grids(&out).len(), lines(&out).len()), (1, 0));
    let nodes = &out.platform_output.accesskit_update.as_ref().unwrap().nodes;
    assert!(
        nodes
            .iter()
            .any(|(_, n)| n.value() == Some("Loading page…"))
    );
    // And only the line over a page that is there.
    app.dock.loading_browser("https://example.org/");
    for n in 0..8 {
        render(&mut app, &ctx, SIZE, 2. + f64::from(n) * 0.1);
    }
    let out = render(&mut app, &ctx, SIZE, 3.05);
    assert_eq!((grids(&out).len(), lines(&out).len()), (0, 1));
    assert!(wake(&out) > Duration::from_millis(20), "{:?}", wake(&out));
    let part = lines(&out)[0];
    app.desk.appearance.reduce_motion = true;
    for n in 0..3 {
        render(&mut app, &ctx, SIZE, 4. + f64::from(n));
    }
    let out = render(&mut app, &ctx, SIZE, 8.);
    assert!(lines(&out)[0] > part * 2., "the whole line");
    assert!(wake(&out) > Duration::from_millis(300), "{:?}", wake(&out));
    Ok(())
}

type Draw<'a> = dyn FnMut(&mut App, &str, [u32; 2]) -> Result<()> + 'a;

// Rendered by `previews` with INITD_SHOTS=dots-….
pub(super) fn previews(draw: &mut Draw, files: &shots::Files<'_>) -> Result<()> {
    use crate::store::Scheme;
    for (scheme, theme) in [(Scheme::Dark, "dark"), (Scheme::Light, "light")] {
        for (name, command) in [("thinking", false), ("command", true)] {
            let (_dir, mut app, _) = at_work(command)?;
            app.desk.appearance.scheme = scheme;
            thread::sleep(Duration::from_millis(320));
            draw(&mut app, &format!("dots-{name}-{theme}"), SIZE)?;
            draw(&mut app, &format!("dots-{name}-{theme}-small"), [520, 570])?;
        }
        // What stands in the place of the dots once nothing moves.
        for state in ["stopping", "stalled", "waiting"] {
            let (_dir, mut app, ctx) = at_work(false)?;
            app.desk.appearance.scheme = scheme;
            in_background(&mut app, &ctx, Provider::Codex);
            match state {
                "stopping" => {
                    app.jobs[&0].stop();
                    app.background_jobs[&(0, Provider::Codex)].stop();
                }
                "stalled" => silent(&mut app),
                _ => {
                    let ask = provider::interaction::Request::questionnaire(vec![]);
                    running(&mut app, &ctx, Provider::Claude, vec![Signal::Ask(ask)], 42);
                }
            }
            app.sidebar = true;
            app.tab = Tab::Agents;
            draw(&mut app, &format!("dots-{state}-{theme}"), SIZE)?;
            draw(&mut app, &format!("dots-{state}-{theme}-small"), SMALL)?;
        }
        let (_dir, mut app, _) = self::app()?;
        app.desk.appearance.scheme = scheme;
        app.desk.session_mut().history.push(asked("You", "Hello"));
        #[cfg(any(windows, target_os = "macos"))]
        {
            app.dock.loading_browser("");
            draw(&mut app, &format!("dots-browser-{theme}"), SIZE)?;
            app.dock.loading_browser("https://example.org/");
            draw(&mut app, &format!("dots-page-{theme}"), SIZE)?;
        }
        app.dialog = Dialog::GitHub;
        app.github.busy = true;
        draw(&mut app, &format!("dots-github-{theme}"), SIZE)?;
        let (_dir, mut app, _) = at_work(true)?;
        app.desk.appearance.scheme = scheme;
        with_agents(&mut app);
        draw(&mut app, &format!("dots-agents-{theme}"), SIZE)?;
        app.tab = Tab::Sessions;
        draw(&mut app, &format!("dots-sessions-{theme}"), SIZE)?;
        let (_dir, mut app, _) = self::app()?;
        app.desk.appearance.scheme = scheme;
        app.explorer.get_mut(&0).unwrap().loading = true;
        app.desk.session_mut().folders = vec!["shop".into()];
        app.setup.checking[0] = true;
        app.setup.updating[1] = true;
        draw(&mut app, &format!("dots-start-{theme}"), SIZE)?;
        providers_at_work(&mut app);
        draw(&mut app, &format!("dots-providers-{theme}"), SIZE)?;
        let name = format!("dots-sheet-{theme}");
        if files.selected(&name) {
            files.save(&name, &sheet(scheme)?)?;
        }
    }
    Ok(())
}

// Every pattern large, picture by picture, and at its real sizes.
fn sheet(scheme: crate::store::Scheme) -> Result<image::RgbImage> {
    let ctx = Context::default();
    configure(&ctx);
    let prefs = crate::store::Appearance {
        scheme,
        ..Default::default()
    };
    theme::apply(&ctx, &prefs, &[]);
    let size = [1180, 520];
    let room = egui::vec2(size[0] as f32, size[1] as f32);
    let (mut textures, mut shapes) = (HashMap::new(), vec![]);
    let mut run = |time: f64, focused: bool, draw: &dyn Fn(&egui::Painter)| {
        let input = egui::RawInput {
            time: Some(time),
            focused,
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, room)),
            ..Default::default()
        };
        let out = ctx.run(input, |ctx| {
            draw(&ctx.layer_painter(egui::LayerId::background()));
        });
        for (id, delta) in out.textures_delta.set {
            let ImageData::Color(image) = delta.image;
            let Some([x, y]) = delta.pos else {
                textures.insert(id, (*image).clone());
                continue;
            };
            let whole: &mut ColorImage = textures.get_mut(&id).unwrap();
            for j in 0..image.height() {
                for k in 0..image.width() {
                    whole[(x + k, y + j)] = image[(k, j)];
                }
            }
        }
        shapes.extend(out.shapes);
    };
    let c = colors();
    let text = |p: &egui::Painter, x: f32, y: f32, text: &str| {
        let font = egui::FontId::proportional(13.);
        p.text(
            egui::pos2(x, y),
            egui::Align2::LEFT_CENTER,
            text,
            font,
            c.fg,
        );
    };
    run(0., true, &|_| ());
    run(0.001, true, &|p| {
        p.rect_filled(p.ctx().content_rect(), 0., c.canvas);
        text(p, 1034., 20., "Still");
        text(p, 1106., 20., "Real");
    });
    let rows = [
        (Sign::Think, "Thinks or writes"),
        (Sign::Work, "Runs a command"),
        (Sign::Load, "Loads data"),
    ];
    for (row, (sign, means)) in rows.into_iter().enumerate() {
        let y = 100. + 160. * row as f32;
        run(0.002, true, &|p| text(p, 16., y, means));
        for n in 0..10 {
            let time = 1.21 + 0.12 * f64::from(n);
            let at = egui::pos2(180. + 84. * n as f32, y);
            run(time, true, &|p| dots::paint(p, at, 60., sign));
        }
        run(9., false, &|p| {
            dots::paint(p, egui::pos2(1050., y), 60., sign);
        });
        run(9.1, true, &|p| {
            dots::paint(p, egui::pos2(1116., y), dots::SIZE, sign);
            dots::paint(p, egui::pos2(1146., y), dots::SMALL, sign);
        });
    }
    let shapes = ctx.tessellate(shapes, 1.);
    Ok(shots::paint(size, &textures, shapes, 1.))
}
