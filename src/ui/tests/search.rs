use super::*;

const SIZE: [u32; 2] = [790, 570];

// A project whose files are listed in this order, as after a folder walk.
fn project(files: &[&str]) -> Result<(tempfile::TempDir, App, Context, PathBuf)> {
    let (dir, mut app, ctx) = app()?;
    let root = model::normalise(dir.path())?.join("shop");
    fill(&mut app, &root, files)?;
    Ok((dir, app, ctx, root))
}

fn fill(app: &mut App, root: &Path, files: &[&str]) -> Result<()> {
    for name in files {
        let path = root.join(name);
        std::fs::create_dir_all(path.parent().unwrap())?;
        std::fs::write(path, "")?;
    }
    app.desk.session_mut().folders = vec![root.to_owned()];
    let ws = &mut app.explorer.get_mut(&0).unwrap().workspace;
    ws.roots = vec![root.to_owned()];
    ws.files = files.iter().map(|name| root.join(name)).collect();
    Ok(())
}

fn send(app: &mut App, ctx: &Context, events: Vec<egui::Event>) -> egui::FullOutput {
    let time = ctx.input(|i| i.time) + 0.1;
    frame(app, ctx, SIZE, time, events);
    render(app, ctx, SIZE, time + 0.1)
}

// Open the palette and type. Returns the rows from the top.
fn search(app: &mut App, ctx: &Context, text: &str) -> Vec<String> {
    app.open_palette();
    send(app, ctx, vec![]);
    let out = send(app, ctx, typed(text));
    let field = texts(&out).find(|t| t.galley.text() == text).unwrap().pos;
    let rows = texts(&out).filter(|t| t.pos.y > field.y + 20. && (t.pos.x - field.x).abs() < 9.);
    let mut rows: Vec<_> = rows
        .map(|t| (t.pos.y, t.galley.text().to_owned()))
        .collect();
    rows.sort_by(|a, b| a.0.total_cmp(&b.0));
    rows.into_iter().map(|(_, text)| text).collect()
}

#[test]
fn the_palette_puts_the_named_action_or_file_before_loose_matches() -> Result<()> {
    let many: Vec<_> = (0..90).map(|n| format!("charts/{n}.csv")).collect();
    let mut files: Vec<_> = many.iter().map(String::as_str).collect();
    files.extend([
        "src/pie_chart.rs",
        "src/settings.rs",
        "src/chart.rs",
        "src/index.ts",
    ]);
    let (_dir, mut app, ctx, root) = project(&files)?;
    for title in ["Chart colours", "Orchard charts", "Chart"] {
        app.desk.new_session(true);
        app.desk.session_mut().title = title.into();
    }
    app.activate(&ctx, 0);
    let rows = search(&mut app, &ctx, "chart");
    assert_eq!(
        rows[..5],
        [
            "Session   /   Chart",
            "shop/src/chart.rs",
            "Session   /   Chart colours",
            "Session   /   Orchard charts",
            "shop/src/pie_chart.rs",
        ],
        "{rows:?}"
    );
    // A file of the same name does not get in the way of an action.
    assert!(search(&mut app, &ctx, "settings")[0].starts_with("Settings · "));
    assert!(search(&mut app, &ctx, "index")[0].starts_with("Code index · "));
    search(&mut app, &ctx, "chart.rs");
    send(&mut app, &ctx, vec![key(Key::Enter)]);
    wait_while(&mut app, &ctx, |app| app.explorer[&0].docs.is_empty());
    assert_eq!(app.explorer[&0].docs[0].path, root.join("src/chart.rs"));
    Ok(())
}

#[test]
fn a_path_in_a_session_name_does_not_count_as_folders() -> Result<()> {
    let (_dir, mut app, ctx, _) = project(&["docs/prefix.md"])?;
    for title in ["Fix src/ui/chat.rs", "Prefix list", r"Read api\cart"] {
        app.desk.new_session(true);
        app.desk.session_mut().title = title.into();
    }
    app.activate(&ctx, 0);
    let found = [
        "Session   /   Fix src/ui/chat.rs",
        "Session   /   Prefix list",
        "shop/docs/prefix.md",
    ];
    assert_eq!(search(&mut app, &ctx, "fix"), found);
    assert_eq!(search(&mut app, &ctx, "src/ui"), found[..1]);
    let windows = search(&mut app, &ctx, r"api\cart");
    assert_eq!(windows, [r"Session   /   Read api\cart"]);
    Ok(())
}

#[cfg(any(windows, target_os = "macos"))]
#[test]
fn the_side_panel_finds_the_last_file_and_one_created_while_searching() -> Result<()> {
    let many: Vec<_> = (0..30).map(|n| format!("charts/{n}.csv")).collect();
    let mut files: Vec<_> = many.iter().map(String::as_str).collect();
    files.push("src/chart.rs");
    let (_dir, mut app, ctx, root) = project(&files)?;
    app.dock.launch(dock::Launch::New);
    send(&mut app, &ctx, vec![]);
    let out = send(&mut app, &ctx, typed("chart"));
    let first = label_pos(&out, "chart.rs").y;
    assert!(first < label_pos(&out, "0.csv").y);
    assert!(shows(&out, "6.csv") && !shows(&out, "7.csv"));
    // An agent adds one meanwhile. It is listed without another key press.
    std::fs::write(root.join("chart.md"), "")?;
    app.refresh(&ctx, 0);
    wait_while(&mut app, &ctx, |app| app.explorer[&0].loading);
    let out = send(&mut app, &ctx, vec![]);
    assert_eq!(label_pos(&out, "chart.md").y, first);
    send(&mut app, &ctx, vec![key(Key::Enter)]);
    wait_while(&mut app, &ctx, |app| app.explorer[&0].docs.is_empty());
    assert_eq!(app.explorer[&0].docs[0].path, root.join("chart.md"));
    Ok(())
}

// Several good matches and some long ones, for the previews.
#[cfg(any(windows, target_os = "macos"))]
pub(super) fn shipping(app: &mut App, root: &Path) -> Result<()> {
    let files = [
        "docs/islands/shipping-heavy-parcels-to-islands-and-other-remote-regions-in-winter.md",
        "src/api/middleware/relationship_loader.ts",
        "src/checkout/free_shipping.ts",
        "src/checkout/quoteShipping.ts",
        "src/shipping/index.ts",
        "src/shipping.ts",
        "tests/shipping.test.ts",
        "ship.sh",
    ];
    fill(app, root, &files)?;
    for title in ["Island relationships", "Shipping rates", "Cart totals"] {
        let folders = app.desk.session().folders.clone();
        let mut s = model::Session::new(folders, Route::Single(Provider::Claude));
        s.title = title.into();
        app.desk.sessions.push(s);
    }
    Ok(())
}
