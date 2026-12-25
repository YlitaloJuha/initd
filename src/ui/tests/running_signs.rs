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

// Sleeps as the window would, so it counts the frames that would really be drawn.
#[test]
#[ignore = "Count the frames that running signs ask for, in real time"]
fn frames_a_second() -> Result<()> {
    let count = |app: &mut App, ctx: &Context, size| {
        let start = Instant::now();
        let mut frames = 0;
        let warm = 1.;
        loop {
            let now = start.elapsed().as_secs_f64();
            if now > warm + 5. {
                return f64::from(frames) / 5.;
            }
            let out = render(app, ctx, size, now);
            frames += i32::from(now > warm);
            let wait = out.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
            // A window draws at most 60 times a second.
            let due = Duration::from_secs_f64(now + 1. / 60.);
            thread::sleep(wait.max(due.saturating_sub(start.elapsed())));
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
    app.dialog = Dialog::Setup;
    app.setup.info[0].version = "2.1.0".into();
    app.setup.checking[0] = true;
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

type Draw<'a> = dyn FnMut(&mut App, &str, [u32; 2]) -> Result<()> + 'a;

// Rendered by `previews` with INITD_SHOTS=dots-….
pub(super) fn previews(draw: &mut Draw) -> Result<()> {
    use crate::store::Scheme;
    for (scheme, theme) in [(Scheme::Dark, "dark"), (Scheme::Light, "light")] {
        for (name, command) in [("thinking", false), ("command", true)] {
            let (_dir, mut app, _) = at_work(command)?;
            app.desk.appearance.scheme = scheme;
            thread::sleep(Duration::from_millis(320));
            draw(&mut app, &format!("dots-{name}-{theme}"), SIZE)?;
            draw(&mut app, &format!("dots-{name}-{theme}-small"), [520, 570])?;
        }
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
        app.setup.info[1].version = "0.180.0".into();
        draw(&mut app, &format!("dots-start-{theme}"), SIZE)?;
        app.dialog = Dialog::Setup;
        app.setup.info[0].version = "2.1.0".into();
        draw(&mut app, &format!("dots-providers-{theme}"), SIZE)?;
        sheet(scheme, &format!("dots-sheet-{theme}"))?;
    }
    Ok(())
}

// Every pattern large, picture by picture, and at its real sizes.
fn sheet(scheme: crate::store::Scheme, name: &str) -> Result<()> {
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
    paint(size, &textures, shapes, 1.).save(format!("build/{name}.png"))?;
    Ok(())
}
