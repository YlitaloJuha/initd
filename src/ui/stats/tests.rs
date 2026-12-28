use super::*;
use anyhow::Result;
use jiff::ToSpan;

// The Usage dialog on its own, read back as the text it draws.
struct Screen {
    app: App,
    ctx: Context,
    _dir: tempfile::TempDir,
}
impl Screen {
    fn open(section: Section, records: Vec<usage::Record>) -> Result<Self> {
        let dir = tempfile::tempdir()?;
        let (store, desk) = Store::open(dir.path().into())?;
        let mut app = App::new(store, desk);
        app.stats.section = section;
        app.desk.session_mut().ledger.records = records;
        let ctx = Context::default();
        configure(&ctx);
        Ok(Self {
            app,
            ctx,
            _dir: dir,
        })
    }
    fn frame(&mut self, events: Vec<egui::Event>) -> Vec<(String, Pos2)> {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1100., 1400.))),
            time: Some(self.ctx.input(|i| i.time) + 0.3),
            events,
            ..Default::default()
        };
        let out = self.ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| self.app.usage(ui, ctx));
        });
        out.shapes
            .iter()
            .filter_map(|s| match &s.shape {
                Shape::Text(t) => {
                    let at = t.galley.rect.translate(t.pos.to_vec2()).center();
                    Some((t.galley.text().to_owned(), at))
                }
                _ => None,
            })
            .collect()
    }
    // The second frame has the sizes measured in the first.
    fn texts(&mut self) -> Vec<String> {
        self.frame(vec![]);
        self.frame(vec![]).into_iter().map(|t| t.0).collect()
    }
    fn shows(&mut self, text: &str) -> bool {
        self.texts().iter().any(|t| t == text)
    }
    // The figure drawn under or beside a caption.
    fn figure(&mut self, caption: &str) -> String {
        let texts = self.texts();
        let i = texts.iter().rposition(|t| t == caption).expect(caption);
        texts[i + 1].clone()
    }
    fn press(&mut self, caption: &str) {
        self.frame(vec![]);
        let texts = self.frame(vec![]);
        let at = texts.iter().rfind(|t| t.0 == caption).expect(caption).1;
        for pressed in [true, false] {
            self.frame(vec![
                egui::Event::PointerMoved(at),
                egui::Event::PointerButton {
                    pos: at,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ]);
        }
    }
}

fn record(p: Provider, model: &str, input: Option<u64>) -> usage::Record {
    usage::Record {
        at: jiff::Timestamp::now().as_second() - 60,
        provider: p,
        fast: false,
        freehand: false,
        background: false,
        ms: 0,
        failed: false,
        charges: vec![usage::Charge {
            model: model.into(),
            tokens: input.map(|input| usage::Tokens {
                input,
                ..Default::default()
            }),
            usd: None,
        }],
    }
}

#[test]
fn a_custom_rate_applies_once_saved_and_until_the_default_is_restored() -> Result<()> {
    const MODEL: &str = "gpt-6.3-astra";
    let row = record(Provider::Codex, MODEL, Some(1_100_000));
    let mut screen = Screen::open(Section::Cost, vec![row])?;
    assert!(screen.shows("$8.80"));
    let edit = |screen: &mut Screen, input, fast| {
        screen.press(MODEL);
        let rate = &mut screen.app.stats.editing.as_mut().unwrap().2;
        assert_eq!((rate.input, rate.fast), (8., 2.));
        (rate.input, rate.output, rate.fast) = (input, 0., fast);
    };
    // No price at all, or Fast below the standard price, is a slip.
    for (input, fast) in [(0., 2.), (3., 0.5)] {
        edit(&mut screen, input, fast);
        screen.press("Save rate");
        screen.press("Cancel");
    }
    edit(&mut screen, 3., 2.);
    screen.press("Cancel");
    assert!(screen.app.desk.prices[1].is_empty() && screen.app.save_at.is_none());
    edit(&mut screen, 3., 0.);
    screen.press("Save rate");
    assert!(screen.shows("$3.30") && !screen.shows("$8.80"));
    assert!(!screen.shows("Save rate"));
    assert!(screen.app.save_at.take().is_some());
    assert_eq!(screen.app.desk.prices[1][MODEL].input, 3.);
    screen.press(MODEL);
    assert_eq!(screen.app.stats.editing.as_ref().unwrap().2.input, 3.);
    screen.press("Use default");
    assert!(screen.shows("$8.80") && !screen.shows("$3.30"));
    assert!(screen.app.save_at.is_some() && screen.app.desk.prices[1].is_empty());
    Ok(())
}

#[test]
fn usage_follows_the_session_filter_and_the_latest_scan() -> Result<()> {
    let row = |n| record(Provider::Claude, "sample", Some(n));
    let mut screen = Screen::open(Section::Tokens, vec![row(10)])?;
    screen.app.desk.new_session(false);
    screen.app.desk.session_mut().ledger.records = vec![row(20), row(20)];
    assert_eq!(screen.figure("Processed tokens"), "50");
    screen.app.stats.sources[0].busy = true;
    let mut found = history::Imported::default();
    found.rows = vec![row(100); 3];
    found.sessions = vec![0, 0, 1];
    screen.app.stats.finish_import(Provider::Claude, Ok(found));
    assert!(!screen.app.stats.sources[0].busy);
    assert_eq!(screen.figure("Processed tokens"), "350");
    assert_eq!(screen.figure("initd turns"), "3");
    assert_eq!(screen.figure("Imported"), "3");
    // Neither session includes the scan, nor the other's turns.
    screen.app.stats.filter.current = true;
    assert_eq!(screen.figure("Processed tokens"), "40");
    screen.app.desk.active = 0;
    assert_eq!(screen.figure("Processed tokens"), "10");
    screen.app.stats.filter.current = false;
    // A failed scan says so and leaves the last good one in place.
    let failed = Err("No local transcript directory".into());
    screen.app.stats.finish_import(Provider::Claude, failed);
    assert_eq!(screen.figure("Processed tokens"), "350");
    screen.app.stats.section = Section::History;
    assert!(screen.shows("No local transcript directory"));
    screen.press("Forget imported counts");
    screen.app.stats.section = Section::Tokens;
    assert_eq!(screen.figure("Processed tokens"), "50");
    Ok(())
}

#[test]
fn a_missing_period_breaks_the_usage_line_but_a_measured_zero_still_draws() {
    let ctx = Context::default();
    configure(&ctx);
    for metric in [Metric::Tokens, Metric::Cost] {
        let end = summary::period_end(&Local::now(), 7);
        let mut r = Report::new(Filter::default(), &end);
        // Two pairs of points and an isolated zero. The other metric
        // has a value every day, including the two gaps in this one.
        let counts = [Some(1), Some(2), None, Some(0), None, Some(3), Some(4)];
        for (day, count) in counts.into_iter().enumerate() {
            let mut row = record(Provider::Codex, "sample", Some(1));
            row.at = r.edges[day] + 1;
            let charge = &mut row.charges[0];
            if metric == Metric::Cost {
                charge.usd = count.map(f64::from);
            } else {
                charge.usd = Some(1.);
                charge.tokens = count.map(|n| usage::Tokens {
                    input: n as u64,
                    ..Default::default()
                });
            }
            r.add(&Default::default(), &row, Origin::Session(0));
        }
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(900., 400.))),
            ..Default::default()
        };
        let out = ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| trend::chart(ui, &r, metric));
        });
        let mut lines = vec![];
        let mut dots = vec![];
        for shape in &out.shapes {
            match &shape.shape {
                Shape::Path(p) => lines.push(p.points.as_slice()),
                Shape::Circle(c) if c.fill == provider_ink(Provider::Codex) => dots.push(c.center),
                _ => {}
            }
        }
        assert_eq!(lines.len(), 2);
        assert_eq!(dots.len(), 1);
        assert!(lines[0].last().unwrap().x < dots[0].x && dots[0].x < lines[1][0].x);
        assert!(lines.into_iter().flatten().all(|p| p.y < dots[0].y));
    }
}

#[test]
fn missing_counters_are_distinct_from_zero_in_every_usage_view() -> Result<()> {
    for (count, tokens, cost, share) in [
        (None, "—", "Unpriced", "—"),
        (Some(0), "0", "$0.00", "0%"),
        (Some(42), "42", "$0.00", "100%"),
    ] {
        let mut row = record(Provider::Claude, "test-model", count);
        row.at = Local::now().start_of_day()?.timestamp().as_second() - 1;
        row.charges[0].usd = count.map(|_| 0.);
        let day = period_label(row.at, false);
        let mut screen = Screen::open(Section::Tokens, vec![row])?;
        screen.app.desk.session_mut().title = "Check measurements".into();
        for (section, headline, caption) in [
            (Section::Tokens, tokens, "1 session"),
            (Section::Cost, cost, "1 session · API estimate"),
        ] {
            screen.app.stats.section = section;
            let words = screen.texts();
            let at = words.iter().position(|w| w == caption).unwrap();
            assert_eq!(words[at - 1], headline);
            if section == Section::Tokens && count.is_none() {
                assert!(words.iter().any(|w| w.starts_with("1 model record lacks ")));
            }
            let detail = if section == Section::Tokens {
                format!("{share} of tokens · {cost}")
            } else {
                let share = if count.is_some() { "0%" } else { "—" };
                format!("{share} of cost · {tokens} tokens")
            };
            assert!(words.contains(&detail), "{detail}");
            assert_eq!(screen.figure("Processed tokens"), tokens);
            assert_eq!(screen.figure("Uncached input"), tokens);
            for caption in ["Cached input", "Output"] {
                assert_eq!(
                    screen.figure(caption),
                    if count.is_some() { "0" } else { "—" }
                );
            }
            assert_eq!(
                screen.figure("Cache savings"),
                if count.is_some() { "$0.00" } else { "—" }
            );
            for (breakdown, row) in [
                (Breakdown::Model, "test-model"),
                (Breakdown::Day, day.as_str()),
                (Breakdown::Session, "Check measurements"),
            ] {
                screen.app.stats.breakdown = breakdown;
                let words = screen.texts();
                let at = words.iter().rposition(|w| w == row).expect(row);
                // The cells are painted from right to left, starting with tokens.
                assert_eq!(words[at + 1], tokens, "{row}");
                if section == Section::Tokens && breakdown != Breakdown::Day {
                    assert_eq!(words[at + 2], if count.is_none() { "" } else { share });
                }
            }
        }
    }
    Ok(())
}

#[test]
fn a_reported_price_does_not_imply_a_known_cache_rate() -> Result<()> {
    let mut row = record(Provider::Codex, "unlisted", Some(0));
    row.charges[0].tokens.as_mut().unwrap().read = 70;
    row.charges[0].usd = Some(0.25);
    let mut screen = Screen::open(Section::Cost, vec![row])?;
    assert!(screen.shows("$0.25"));
    assert_eq!(screen.figure("Cached input"), "70");
    assert_eq!(screen.figure("Cache savings"), "—");
    Ok(())
}

#[test]
fn missing_prices_and_counters_are_not_shown_as_zero() -> Result<()> {
    let rows = vec![
        record(Provider::Claude, "", None),
        record(Provider::Codex, "gpt-next", Some(700)),
        record(Provider::Codex, "gpt-next", None),
    ];
    let mut screen = Screen::open(Section::Cost, rows)?;
    for (section, claude, codex, note) in [
        (Section::Cost, "Unpriced", "Unpriced", "Partial total"),
        (Section::Tokens, "—", "700", "2 model records lack"),
    ] {
        screen.app.stats.section = section;
        let texts = screen.texts();
        // The session count comes between a provider and its figure.
        let figure = |p: Provider| &texts[texts.iter().position(|t| t == p.name()).unwrap() + 2];
        assert_eq!(
            [Provider::Claude, Provider::Codex].map(figure),
            [claude, codex]
        );
        assert!(texts.iter().any(|t| t.starts_with(note)), "{note}");
    }
    // Only a named model can have a rate.
    screen.app.stats.section = Section::Cost;
    screen.press("Unreported");
    assert!(screen.app.stats.editing.is_none());
    Ok(())
}

#[test]
fn limits_show_the_newest_reading_and_nothing_past_its_reset() -> Result<()> {
    let now = jiff::Timestamp::now().as_second();
    let window = |label: &str, used, seen, reset| Window {
        label: label.into(),
        used: Some(used),
        reset: Some(now + reset),
        seen: now + seen,
        ..Default::default()
    };
    let mut screen = Screen::open(Section::Limits, vec![])?;
    let desk = &mut screen.app.desk;
    desk.session_mut().ledger.limits[1] = vec![window("5 h", 20., -90, 3600)];
    desk.new_session(false);
    desk.session_mut().ledger.limits[1] = vec![window("5 h", 35., -30, 3600)];
    let weekly = window("Weekly", 90., -60, -10);
    screen.app.stats.quota_busy = true;
    assert!(screen.shows("Checking…"));
    screen.app.stats.finish_quota(Ok(vec![weekly]));
    for offline in [false, true] {
        assert!(!screen.shows("Checking…"));
        assert_eq!(screen.figure("5 h"), "65%");
        assert_eq!(screen.figure("Weekly"), "—");
        assert!(screen.shows("Reset time passed · waiting for a fresh reading"));
        assert_eq!(screen.shows("The CLI is offline"), offline);
        screen.app.stats.quota_busy = true;
        let failed = Err("The CLI is offline".into());
        screen.app.stats.finish_quota(failed);
    }
    // Signed out, there is no CLI to ask.
    let ctx = screen.ctx.clone();
    screen.app.usage_refresh(&ctx);
    assert!(!screen.app.stats.quota_busy);
    Ok(())
}

#[test]
fn a_limit_past_its_reset_is_read_out_like_its_chip() {
    let ctx = Context::default();
    configure(&ctx);
    ctx.enable_accesskit();
    let w = Window {
        used: Some(40.),
        reset: Some(1000),
        ..Default::default()
    };
    let read_at = |now| {
        let out = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                limits::limit_bar(ui, Provider::Codex, &w, w.remaining(), now);
            });
        });
        let nodes = out.platform_output.accesskit_update.unwrap().nodes;
        let bar = nodes
            .iter()
            .find(|(_, n)| n.role() == egui::accesskit::Role::ProgressIndicator);
        bar.unwrap().1.label().unwrap().to_owned()
    };
    assert!(read_at(970).ends_with("60% left resets in <1m"));
    let passed = read_at(1060);
    assert!(passed.ends_with("60% left Reset due"), "{passed}");
}

#[test]
fn a_clock_change_keeps_every_turn_on_its_own_day() -> anyhow::Result<()> {
    const CHILD: &str = "INITD_TEST_CLOCK_CHANGE";
    if std::env::var_os(CHILD).is_none() {
        // The clocks went forward, or back, ten days ago.
        let day = (Local::now() - 10.days()).day_of_year().min(365);
        let other = (day + 180) % 365 + 1;
        for (start, end) in [(day, other), (other, day)] {
            crate::test_support::check(
                crate::test_support::this_test()?
                    .env(CHILD, "1")
                    .env("TZ", format!("EET-2EEST,J{start},J{end}")),
            )?;
        }
        return Ok(());
    }
    let mut desk = Desk::default();
    let mut expected = vec![];
    let mut offsets = std::collections::BTreeSet::new();
    for ago in 0..20 {
        let at = (Local::now().date() - ago.days())
            .at(0, 30, 0, 0)
            .to_zoned_datetime(jiff::tz::TimeZone::system())?;
        offsets.insert(at.offset().seconds());
        desk.session_mut().ledger.records.push(usage::Record {
            at: at.timestamp().as_second(),
            provider: Provider::Claude,
            fast: false,
            freehand: false,
            background: false,
            ms: 1,
            failed: false,
            charges: vec![],
        });
        expected.push((at.strftime("%-d %b").to_string(), 1));
    }
    assert_eq!(
        offsets,
        [2 * 3600, 3 * 3600].into(),
        "fixture must cross a clock change"
    );
    let mut view = View::default();
    view.filter.days = 30;
    let listed = view
        .report(&desk)
        .periods()
        .iter()
        .map(|p| (period_label(p.start, false), p.total.requests))
        .collect::<Vec<_>>();
    assert_eq!(listed, expected);
    Ok(())
}
