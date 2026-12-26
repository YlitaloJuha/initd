use super::*;
use anyhow::Result;

fn scan(roots: &[PathBuf], previous: Option<&Index>) -> Index {
    Index::scan(roots, previous, false, &AtomicBool::new(false)).unwrap()
}

#[test]
fn syntax_across_languages_ignores_comments_and_literals() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = crate::model::normalise(dir.path())?;
    for (name, body) in [
        (
            "client.rs",
            "fn run() { let _ = \"ship()\"; obj.ship::<u32>(); } // ship()",
        ),
        ("client.ts", "const run = () => client.ship(); // ship()"),
        ("client.tsx", "function run() { return <a>{ship()}</a>; }"),
        ("client.py", "def run():\n    client.ship() # ship()\n"),
        (
            "client.go",
            "package client\nfunc run() { client.ship() }\n",
        ),
        ("client.jsx", "class Checkout { run() { ship('ship()'); } }"),
    ] {
        fs::write(root.join(name), body)?;
    }
    let index = scan(&[root], None);
    assert_eq!(index.partial, 0);
    for mode in [Mode::Callers, Mode::References] {
        let hits = index.query(mode, "ship").hits;
        assert_eq!(hits.len(), 6);
        assert!(hits.iter().all(|h| h.detail.starts_with("run ")));
    }
    let definitions = index.query(Mode::Definitions, "run");
    assert!(definitions.ambiguous);
    assert_eq!(definitions.hits.len(), 6);
    Ok(())
}

#[test]
fn impact_is_bounded_and_stops_at_ambiguous_names() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = crate::model::normalise(dir.path())?;
    let path = root.join("lib.rs");
    fs::write(
        &path,
        "fn save() {}\nfn commit() { save(); }\n#[test]\nfn verify() { commit(); }\nfn entry() { verify(); }\nfn setup() { let _ = save; }",
    )?;
    let index = scan(std::slice::from_ref(&root), None);
    assert_eq!(index.query(Mode::References, "save").hits.len(), 2);
    assert_eq!(index.query(Mode::Callers, "save").hits.len(), 1);
    let impact = index.query(Mode::Impact, "save");
    assert_eq!(impact.hits.len(), 2);
    assert!(impact.hits[1].test && impact.hits[1].indirect);
    assert_eq!(impact.hits[1].line, 4);
    fs::write(
        root.join("other.rs"),
        "fn commit() {}\nfn another() { commit(); }",
    )?;
    let next = scan(&[root], Some(&index));
    assert_eq!(next.parsed, 1);
    let impact = next.query(Mode::Impact, "save");
    assert!(impact.ambiguous);
    assert_eq!(impact.hits.len(), 1);
    assert!(next.query(Mode::Callers, "commit").ambiguous);
    assert!(!next.query(Mode::Callers, "save").ambiguous);
    Ok(())
}

#[test]
fn definitions_list_exact_names_then_prefixes_then_fragments() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = crate::model::normalise(dir.path())?;
    fs::write(
        root.join("lib.rs"),
        "fn autosave() {}\nfn save_now() {}\nfn save() {}",
    )?;
    let hits = scan(&[root], None).query(Mode::Definitions, "save").hits;
    assert_eq!(
        hits.iter().map(|h| &*h.name).collect::<Vec<_>>(),
        ["save", "save_now", "autosave"]
    );
    Ok(())
}

#[test]
fn scans_obey_ignores_size_deletion_cancellation_and_worktree_scope() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = crate::model::normalise(dir.path())?;
    let a = root.join("a");
    let b = root.join("b");
    fs::create_dir_all(a.join("target"))?;
    fs::create_dir(&b)?;
    fs::write(a.join(".gitignore"), "secret.rs\n")?;
    for file in ["secret.rs", ".hidden.rs", "target/vendor.rs"] {
        fs::write(a.join(file), "fn invisible() {}")?;
    }
    // The largest file that still counts, and one byte more.
    fs::write(a.join("full.rs"), vec![b' '; MAX_FILE as usize])?;
    fs::write(a.join("large.rs"), vec![b' '; MAX_FILE as usize + 1])?;
    fs::write(a.join("app.rs"), "fn red() {}")?;
    fs::write(b.join("app.rs"), "fn blue() { red(); }")?;
    #[cfg(unix)]
    std::os::unix::fs::symlink(b.join("app.rs"), a.join("escape.rs"))?;
    let first = scan(std::slice::from_ref(&a), None);
    assert_eq!(first.file_count(), 2);
    assert_eq!(first.partial, 1);
    assert!(!first.by_name.contains_key("blue"));
    let roots = [a.clone(), b.clone()];
    let both = scan(&roots, Some(&first));
    assert_eq!(both.parsed, 1);
    let uses = both.query(Mode::Callers, "red");
    assert_eq!(uses.hits[0].location, "2/app.rs:1");
    assert_eq!(uses.hits[0].path, b.join("app.rs"));
    fs::remove_file(b.join("app.rs"))?;
    fs::write(a.join("app.rs"), "fn new() {}")?;
    let after = scan(&roots, Some(&both));
    assert_eq!(after.parsed, 1);
    assert_eq!(after.definitions, 1);
    assert!(after.by_name.contains_key("new"));
    assert!(!after.by_name.contains_key("red") && !after.by_name.contains_key("blue"));
    assert!(Index::scan(&roots, None, true, &AtomicBool::new(true)).is_none());
    Ok(())
}

// The check every 30 seconds reads a file only if its date or size changed.
#[test]
fn timed_checks_find_edits_that_keep_the_date_or_the_size() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let roots = [crate::model::normalise(dir.path())?];
    let path = roots[0].join("app.rs");
    let check = |previous: &Index| {
        Index::scan(&roots, Some(previous), true, &AtomicBool::new(false)).unwrap()
    };
    let mut index = Index::default();
    for (seconds, name) in [(1, "one"), (2, "two"), (2, "three")] {
        fs::write(&path, format!("fn {name}() {{}}"))?;
        File::options()
            .write(true)
            .open(&path)?
            .set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(seconds))?;
        index = check(&index);
        assert!(index.by_name.contains_key(name), "{name}");
    }
    assert_eq!(check(&index).parsed, 0);
    Ok(())
}

#[test]
fn a_project_over_the_total_limit_is_cut_short_and_says_so() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = crate::model::normalise(dir.path())?;
    let empty = Arc::new(Parsed {
        digest: [0; 32],
        items: vec![],
        partial: false,
    });
    // A timed check trusts unchanged files, so these holes are never read.
    let mut known = Index::default();
    for i in 0..=MAX_BYTES / MAX_FILE {
        let path = root.join(format!("{i}.rs"));
        File::create(&path)?.set_len(MAX_FILE)?;
        known.files.push(Source {
            modified: path.metadata()?.modified().ok(),
            path,
            folder: 0,
            size: MAX_FILE,
            parsed: empty.clone(),
        });
    }
    let index = Index::scan(&[root], Some(&known), true, &AtomicBool::new(false)).unwrap();
    assert_eq!(index.file_count() as u64, MAX_BYTES / MAX_FILE);
    assert!(index.query(Mode::Callers, "save").partial);
    Ok(())
}

#[test]
fn code_nested_too_deeply_is_reported_as_incomplete() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = crate::model::normalise(dir.path())?;
    let [open, close] = ["[", "]"].map(|s| s.repeat(200));
    fs::write(root.join("deep.js"), format!("{open}save(){close}"))?;
    let report = scan(&[root], None)
        .query(Mode::Callers, "save")
        .report(Mode::Callers, "save");
    assert!(report.ends_with("Index incomplete. No matches found."));
    Ok(())
}

// Dotfiles kept in a home repository commonly use a "*" ignore rule.
#[test]
fn ignore_rules_stop_at_the_repository_like_git() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let home = crate::model::normalise(dir.path())?;
    let repo = home.join("app");
    let src = repo.join("src");
    fs::create_dir_all(repo.join(".git"))?;
    fs::create_dir(&src)?;
    fs::write(home.join(".gitignore"), "*\n")?;
    fs::write(repo.join(".gitignore"), "generated.rs\n")?;
    for file in ["main.rs", "generated.rs"] {
        fs::write(src.join(file), "fn run() {}")?;
    }
    for root in [repo, src] {
        assert_eq!(scan(&[root], None).file_count(), 1);
    }
    Ok(())
}

#[cfg(any(windows, target_os = "macos"))]
#[test]
fn grants_are_revocable_bounded_and_do_not_return_source_or_absolute_paths() -> Result<()> {
    use serde_json::json;
    let dir = tempfile::tempdir()?;
    let root = crate::model::normalise(dir.path())?;
    fs::write(
        root.join("lib.rs"),
        format!(
            "fn save() {{}}\nfn run() {{\n{}\n}}",
            "save(); // private\n".repeat(400)
        ),
    )?;
    let index = scan(std::slice::from_ref(&root), None);
    let state: Shared = Arc::new(Mutex::new(State {
        index: Some(Arc::new(index)),
        busy: false,
        ..Default::default()
    }));
    let sharing = Sharing::new(state.clone());
    let grant = sharing.grant(crate::model::Provider::Claude);
    let request = json!({"name":"explore_code","arguments":{"mode":"callers","symbol":"save"}});
    // A follow-up can join the running provider only with an equal grant.
    assert!(grant == sharing.grant(crate::model::Provider::Claude));
    assert!(grant != sharing.grant(crate::model::Provider::Codex));
    let answer = grant.answer(request.clone()).unwrap();
    assert!(answer.contains("lib.rs:3") && answer.contains("omitted"));
    assert!(
        answer.len() < 8192
            && !answer.contains("private")
            && !answer.contains(root.to_str().unwrap())
    );
    for args in [
        json!({"mode":"callers","symbol":"../secret"}),
        json!({"mode":"read","symbol":"save"}),
        json!({"mode":"impact","symbol":"save","path":"/"}),
        json!({"mode":"definitions","symbol":""}),
    ] {
        assert!(
            grant
                .answer(json!({"name":"explore_code","arguments":args}))
                .is_err()
        );
    }
    drop(sharing);
    let next = Sharing::new(state);
    assert!(grant.answer(request.clone()).is_err());
    assert!(
        grant != next.grant(crate::model::Provider::Claude)
            && next
                .grant(crate::model::Provider::Claude)
                .answer(request)
                .is_ok()
    );
    Ok(())
}

#[test]
#[ignore = "Measure a saved checkout without executing project code"]
fn measure_index() -> Result<()> {
    let root = crate::model::normalise(Path::new(&std::env::var("INITD_INDEX_ROOT")?))?;
    let roots = [root];
    let index = scan(&roots, None);
    println!(
        "files={} definitions={} entries={} partial={} limited={} cold={:?}",
        index.file_count(),
        index.definitions,
        index.by_name.values().map(Vec::len).sum::<usize>(),
        index.partial,
        index.limited,
        index.elapsed
    );
    for symbol in [
        "start_autosave",
        "open_palette",
        "folder_context",
        "append_markdown",
        "documents",
    ] {
        let start = Instant::now();
        let hits = index.query(Mode::Callers, symbol);
        println!(
            "{} in {:?}",
            hits.report(Mode::Callers, symbol),
            start.elapsed()
        );
    }
    let warm = Index::scan(&roots, Some(&index), true, &AtomicBool::new(false)).unwrap();
    println!("warm={:?} files reparsed={}", warm.elapsed, warm.parsed);
    Ok(())
}

#[test]
fn rust_assertions_count_as_calls_without_expanding_macros() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = crate::model::normalise(dir.path())?;
    fs::write(
        root.join("lib.rs"),
        "#[test]\nfn write_ok() { assert!(store.save(&data)?); assert_eq!(save(), 42); }\nfn run() { println!(\"save()\", save[0]); }",
    )?;
    let index = scan(&[root], None);
    let callers = index.query(Mode::Callers, "save");
    assert_eq!(callers.hits.len(), 1);
    assert!(callers.hits[0].test && callers.hits[0].detail.contains("write_ok"));
    Ok(())
}

#[test]
fn rust_tests_with_several_attributes_are_labelled() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = crate::model::normalise(dir.path())?;
    fs::write(
        root.join("lib.rs"),
        "#[test]\n#[should_panic(expected = \"full\")]\n// A comment\nfn rejects() { save(); }\n#[test]\nfn accepts() {}\nfn run() { save(); }",
    )?;
    let callers = scan(&[root], None).query(Mode::Callers, "save");
    let tests = callers.hits.iter().map(|h| h.test).collect::<Vec<_>>();
    // Tests sort after production code.
    assert_eq!(tests, [false, true]);
    Ok(())
}

#[test]
fn files_and_modules_named_as_tests_are_labelled() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = crate::model::normalise(dir.path())?;
    let production = [
        ("contest.py", "def check(): save()"),
        ("latest.rs", "mod attests { fn check() { save(); } }"),
    ];
    let tests = [
        ("cart.spec.ts", "const check = () => save();"),
        ("cart.test.ts", "const check = () => save();"),
        ("cart_test.go", "package cart\nfunc check() { save() }"),
        ("cart_test.py", "def check(): save()"),
        ("inline.rs", "mod tests { fn check() { save(); } }"),
        ("test_cart.py", "def check(): save()"),
        ("tests.rs", "fn check() { save(); }"),
    ];
    for (name, body) in production.into_iter().chain(tests) {
        fs::write(root.join(name), body)?;
    }
    let hits = scan(&[root], None).query(Mode::Callers, "save").hits;
    let labelled = |test: bool| {
        let hits = hits.iter().filter(move |h| h.test == test);
        hits.map(|h| h.location.trim_end_matches(char::is_numeric))
            .map(|h| h.trim_end_matches(':'))
            .collect::<Vec<_>>()
    };
    assert_eq!(labelled(false), production.map(|(name, _)| name));
    assert_eq!(labelled(true), tests.map(|(name, _)| name));
    Ok(())
}

#[test]
fn impact_follows_type_uses_and_their_enclosing_callers() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = crate::model::normalise(dir.path())?;
    fs::write(
        root.join("types.ts"),
        "type Basket = string[];\nfunction total(items: Basket) {return items.length;}\nconst count = () => total([]);",
    )?;
    let index = scan(&[root], None);
    let impact = index.query(Mode::Impact, "Basket");
    assert_eq!(impact.hits.len(), 2);
    assert_eq!(impact.hits[0].line, 2);
    assert!(impact.hits[1].indirect);
    assert!(index.query(Mode::Callers, "Basket").hits.is_empty());
    Ok(())
}

#[test]
fn production_code_that_resembles_tests_stays_in_impact() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = crate::model::normalise(dir.path())?;
    fs::write(
        root.join("lib.rs"),
        "#[cfg(not(test))]\nfn send() { post(); }\n#[cfg_attr(test, inline)]\nfn run() { send(); }",
    )?;
    fs::write(
        root.join("models.py"),
        "class Testimonial:\n    def publish(self): post()\ndef approve(t): t.publish()\n",
    )?;
    let impact = scan(&[root], None).query(Mode::Impact, "post");
    assert!(impact.hits.iter().all(|h| !h.test));
    let indirect = impact.hits.iter().filter(|h| h.indirect);
    assert_eq!(
        indirect.map(|h| &*h.location).collect::<Vec<_>>(),
        ["models.py:3", "lib.rs:4"]
    );
    Ok(())
}

#[test]
fn a_refresh_wakes_the_window_and_counts_only_real_updates() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let usage = tempfile::tempdir()?;
    let root = crate::model::normalise(dir.path())?;
    let path = root.join("app.py");
    fs::write(&path, "def one(): pass")?;
    let ctx = eframe::egui::Context::default();
    let (tx, frames) = mpsc::channel();
    ctx.set_request_repaint_callback(move |_| {
        let _ = tx.send(());
    });
    let mut ledger = lifetime::Ledger::open(usage.path());
    let service = Service::tracked(vec![root.clone()], ctx.clone(), ledger.recorder())?;
    // The names found by the next scan, and the updates counted so far.
    let next = || -> Result<(Arc<Index>, u64)> {
        frames.recv_timeout(Duration::from_secs(120))?;
        while ctx.has_requested_repaint() {
            let _ = ctx.run(Default::default(), |_| {});
        }
        frames.try_iter().for_each(drop);
        let days = ledger.snapshot().0;
        let builds = days.days.values().map(|day| day.builds).sum();
        Ok((service.snapshot().0.unwrap(), builds))
    };
    let (index, builds) = next()?;
    assert!(index.by_name.contains_key("one") && builds == 1);
    service.refresh();
    assert_eq!(next()?.1, 1);
    fs::write(&path, "def two(): pass")?;
    service.refresh();
    let (index, builds) = next()?;
    assert!(index.by_name.contains_key("two") && !index.by_name.contains_key("one"));
    assert_eq!(builds, 2);
    // An unreadable file changes what the index covers, not what it holds.
    fs::write(root.join("binary.py"), [0])?;
    service.refresh();
    let (index, builds) = next()?;
    assert_eq!((index.partial, builds), (1, 3));
    #[cfg(any(windows, target_os = "macos"))]
    {
        let mut service = service;
        service.share(true);
        let grant = service
            .sharing
            .as_ref()
            .unwrap()
            .grant(crate::model::Provider::Claude);
        let answer = || {
            grant.answer(serde_json::json!({"name":"explore_code","arguments":{"mode":"definitions","symbol":"two"}}))
        };
        assert!(answer().is_ok());
        drop(service);
        assert!(answer().is_err());
    }
    Ok(())
}

#[test]
fn activity_separates_scan_freshness_from_lookups_and_bounds_history() {
    let mut usage = Activity::default();
    let index = Index::default();
    usage.scanned(&index, true);
    assert_eq!(usage.checked, usage.updated);
    usage.updated = Some(42);
    usage.scanned(&index, false);
    assert_eq!(usage.updated, Some(42));
    assert_ne!(usage.checked, usage.updated);
    assert!(usage.recent.is_empty());
    let results = Results::default();
    for i in 0..HISTORY + 5 {
        let q = format!("symbol_{i}");
        usage.record(Lookup::new(
            None,
            Mode::Definitions,
            &q,
            Duration::ZERO,
            Some(&results),
        ));
    }
    assert_eq!(usage.searches, HISTORY + 5);
    assert_eq!(usage.recent.len(), HISTORY);
    assert_eq!(usage.recent.back().unwrap().symbol, "symbol_5");
    assert_eq!(usage.recent[0].outcome, "0 matches");
    usage.record(Lookup::new(
        None,
        Mode::Callers,
        "/private/path",
        Duration::ZERO,
        Some(&results),
    ));
    assert_eq!(usage.recent[0].symbol, "Search");
    assert_eq!(usage.calls, [0, 0]);
    usage.scanned(&index, true);
    assert_eq!(usage.updated, usage.checked);
}

#[cfg(any(windows, target_os = "macos"))]
#[test]
fn activity_counts_only_valid_requests_during_an_active_grant() {
    use crate::model::Provider;
    use serde_json::json;
    let state: Shared = Default::default();
    let sharing = Sharing::new(state.clone());
    let grant = sharing.grant(Provider::Codex);
    let params = json!({"name":"explore_code","arguments":{"mode":"callers","symbol":"run"}});
    assert!(grant.answer(params.clone()).is_err());
    let first = state.lock().unwrap().activity.clone();
    assert_eq!(first.recent[0].outcome, "Unavailable");
    assert_eq!(first.calls, [0, 1]);
    {
        let mut s = state.lock().unwrap();
        s.busy = true;
        s.index = Some(Arc::default());
    }
    assert!(grant.answer(params.clone()).is_err());
    state.lock().unwrap().busy = false;
    assert!(grant.answer(params.clone()).is_ok());
    assert!(
        grant
            .answer(
                json!({"name":"explore_code","arguments":{"mode":"callers","symbol":"../secret"}})
            )
            .is_err()
    );
    drop(sharing);
    assert!(grant.answer(params).is_err());
    let usage = state.lock().unwrap().activity.clone();
    assert_eq!(first.calls, [0, 1]);
    assert_eq!(usage.calls, [0, 3]);
    assert_eq!(usage.recent[0].outcome, "0 matches");
    assert_eq!(usage.recent[1].outcome, "Unavailable");
    assert_eq!(usage.recent.len(), 3);
}

#[test]
fn delayed_local_search_does_not_replace_a_newer_agent_call() -> Result<()> {
    let mut usage = Activity::default();
    let mut search = Lookup::new(None, Mode::Definitions, "save", Duration::ZERO, None);
    search.at = jiff::Timestamp::from_second(10)?;
    let mut call = Lookup::new(
        Some(crate::model::Provider::Claude),
        Mode::Callers,
        "save",
        Duration::ZERO,
        None,
    );
    call.at = jiff::Timestamp::from_second(11)?;
    usage.record(call);
    usage.record(search);
    assert_eq!(usage.recent[0].agent, Some(crate::model::Provider::Claude));
    assert!(usage.recent[1].agent.is_none());
    Ok(())
}
