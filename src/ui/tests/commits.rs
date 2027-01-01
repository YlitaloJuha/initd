//! Real, local Git history shared by the offscreen interaction test and previews.
use super::*;
use anyhow::Context as _;
use std::fs;
use workspace::trees::Tree;

const MERGE: &str = "Merge cart totals";
const CART: &str = r#"export type Item = { price: number; quantity: number };

export function subtotal(items: Item[]) {
  return items.reduce(
    (sum, item) => sum + item.price * item.quantity,
    0,
  );
}

export function total(items: Item[], discount = 0) {
  return Math.max(0, subtotal(items) - discount);
}
"#;

pub(super) fn git(root: &Path, step: u8, args: &[&str]) -> Result<()> {
    let exe = process::locate("git").context("Git is missing")?;
    let mut cmd = process::command(&exe);
    // In particular, never inherit an index, working tree or hook settings
    // when the test happens to run under a Git command.
    for (key, _) in std::env::vars_os() {
        if key
            .to_string_lossy()
            .to_ascii_uppercase()
            .starts_with("GIT_")
        {
            cmd.env_remove(key);
        }
    }
    let timestamp = format!("2026-12-10T09:{step:02}:00+0000");
    let author = if matches!(step, 4 | 5) {
        "Theo Bell"
    } else {
        "Mira Chen"
    };
    cmd.current_dir(root)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", root.join(".git/no-global-config"))
        .env("GIT_ALLOW_PROTOCOL", "")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_AUTHOR_DATE", &timestamp)
        .env("GIT_COMMITTER_DATE", &timestamp)
        .env("GIT_AUTHOR_NAME", author)
        .env("GIT_COMMITTER_NAME", author)
        .env("GIT_AUTHOR_EMAIL", "preview@example.invalid")
        .env("GIT_COMMITTER_EMAIL", "preview@example.invalid")
        .args([
            "-c",
            "core.hooksPath=.git/disabled-hooks",
            "-c",
            "core.autocrlf=false",
            "-c",
            "commit.gpgSign=false",
        ])
        .args(args);
    process::output(&mut cmd, 10, 8192)?;
    Ok(())
}

fn init(root: &Path) -> Result<()> {
    // Refuse existing directories, even if they look like a prior fixture.
    fs::create_dir(root)?;
    git(root, 0, &["init", "-q", "--template=", "-b", "main"])
}

pub(super) fn fixture(root: &Path) -> Result<()> {
    init(root)?;
    fs::create_dir(root.join("src"))?;
    let commit = |step, path: &str, content: &str, subject: &str| -> Result<()> {
        fs::write(root.join(path), content)?;
        git(root, step, &["add", "--", path])?;
        git(root, step, &["commit", "-qm", subject])
    };
    commit(1, "README.md", "# Tea shop\n", "Start the storefront")?;
    commit(
        2,
        "src/cart.ts",
        r#"export type Item = { price: number; quantity: number };

export function subtotal(items: Item[]) {
  return items.reduce((sum, item) => sum + item.price, 0);
}
"#,
        "Calculate the cart subtotal",
    )?;
    commit(
        3,
        "src/checkout.ts",
        "export const shipping = () => 450;\n",
        "Add a delivery charge",
    )?;

    git(root, 4, &["checkout", "-qb", "cart-totals"])?;
    commit(4, "src/cart.ts", CART, "Count every item before discounts")?;
    fs::create_dir(root.join("tests"))?;
    commit(
        5,
        "tests/cart.test.ts",
        r#"import assert from "node:assert/strict";
import { total } from "../src/cart.ts";

const cart = [{ price: 490, quantity: 2 }];
assert.equal(total(cart, 100), 880);
assert.equal(total(cart, 1200), 0);
"#,
        "Cover multi-item discounts",
    )?;

    git(root, 6, &["checkout", "-q", "main"])?;
    commit(
        6,
        "src/checkout.ts",
        "export const shipping = (cents: number) => cents >= 5000 ? 0 : 450;\n",
        "Offer free shipping over €50",
    )?;
    commit(
        7,
        "README.md",
        "# Tea shop\n\nPrices and discounts are in cents.\n",
        "Document pricing units",
    )?;
    git(
        root,
        8,
        &[
            "merge",
            "-q",
            "--no-ff",
            "-m",
            MERGE,
            "-m",
            "Count item quantities and apply the discount once per cart.",
            "cart-totals",
        ],
    )?;

    // The historical diff must stay independent of these two local edits.
    fs::write(
        root.join("src/cart.ts"),
        format!("{CART}\nexport const currency = 'EUR';\n"),
    )?;
    fs::write(
        root.join("src/checkout.ts"),
        "export const shipping = (cents: number) => cents >= 5000 ? 0 : 350;\n",
    )?;
    Ok(())
}

/// One changed file of each kind, on top of the two edits in the fixture.
pub(super) fn edits(root: &Path) -> Result<()> {
    let rates = "src/shipping/rates/international-express.ts";
    let old = "export const rates = [1290, 1890, 2490]; // Zones 1 to 3, in cents, for parcels up to 5 kg\n";
    fs::create_dir_all(root.join("src/shipping/rates"))?;
    fs::write(root.join(rates), old)?;
    git(root, 9, &["add", "--", rates])?;
    git(root, 9, &["commit", "-qm", "Add express rates"])?;
    fs::write(root.join(rates), old.replace("2490", "2690"))?;
    fs::remove_file(root.join("tests/cart.test.ts"))?;
    fs::write(root.join("price list.txt"), "Earl Grey\nSencha\n")?;
    Ok(())
}

pub(super) const SIZE: [u32; 2] = [1160, 780];

pub(super) fn wait_for(app: &mut App, ctx: &Context, text: &str) -> egui::FullOutput {
    let deadline = Instant::now() + Duration::from_secs(120);
    loop {
        let out = render(app, ctx, SIZE, ctx.input(|i| i.time) + 0.04);
        if shows(&out, text) || Instant::now() >= deadline {
            label_pos(&out, text);
            return out;
        }
        thread::sleep(Duration::from_millis(8));
    }
}

#[test]
fn repository_rows_open_an_inspectable_merge_and_file_diffs() -> Result<()> {
    let (dir, mut app, ctx) = app()?;
    let shop = dir.path().join("storefront");
    let stock = dir.path().join("warehouse");
    fixture(&shop)?;
    init(&stock)?;
    let roots = model::folders(&[shop, stock])?;
    app.desk.session_mut().folders = roots.clone();
    app.explorer.get_mut(&0).unwrap().workspace = workspace::scan(roots);
    app.tab = Tab::Changes;
    render(&mut app, &ctx, SIZE, 0.);
    let out = wait_for(&mut app, &ctx, MERGE);
    let repo_row = |out: &egui::FullOutput, name: &str| {
        texts(out)
            .find(|t| t.pos.x < 260. && t.pos.y > 36. && t.galley.text() == name)
            .map(|t| t.pos + t.galley.size() * 0.5)
            .expect("repository row")
    };
    let shop = repo_row(&out, "storefront");
    let stock = repo_row(&out, "warehouse");
    assert!(stock.y >= shop.y + 20. && (stock.x - shop.x).abs() < 12.);
    label_pos(&out, "cart.ts");
    label_pos(&out, "checkout.ts");
    label_pos(&out, "Commit tree");
    label_pos(&out, "cart-totals");

    click(&mut app, &ctx, SIZE, stock);
    let out = wait_for(&mut app, &ctx, "No commits yet.");
    click(&mut app, &ctx, SIZE, repo_row(&out, "storefront"));
    let out = wait_for(&mut app, &ctx, MERGE);
    click(&mut app, &ctx, SIZE, label_pos(&out, MERGE));
    assert!(app.dialog == Dialog::Commit);

    let out = wait_for(
        &mut app,
        &ctx,
        "+  return Math.max(0, subtotal(items) - discount);",
    );
    label_pos(&out, "Commit details");
    label_pos(&out, "src/cart.ts");
    label_pos(&out, "diff --git a/src/cart.ts b/src/cart.ts");
    label_pos(
        &out,
        "-  return items.reduce((sum, item) => sum + item.price, 0);",
    );
    assert!(texts(&out).any(|t| t.galley.text().starts_with("@@ ")));
    click(&mut app, &ctx, SIZE, label_pos(&out, "tests/cart.test.ts"));
    let out = wait_for(&mut app, &ctx, "+assert.equal(total(cart, 100), 880);");
    label_pos(&out, "+++ b/tests/cart.test.ts");
    click(&mut app, &ctx, SIZE, label_pos(&out, "Close"));
    assert!(app.dialog == Dialog::None);
    Ok(())
}

/// A window on the changed files of a project.
pub(super) fn changes() -> Result<(tempfile::TempDir, PathBuf, App, Context)> {
    let (dir, mut app, ctx) = app()?;
    let shop = model::normalise(dir.path())?.join("storefront");
    fixture(&shop)?;
    edits(&shop)?;
    app.desk.session_mut().folders = vec![shop.clone()];
    app.explorer.get_mut(&0).unwrap().workspace = workspace::scan(vec![shop.clone()]);
    app.tab = Tab::Changes;
    settled(&mut app, &ctx, SIZE, 0.);
    Ok((dir, shop, app, ctx))
}

#[test]
fn uncommitted_changes_follow_the_folder_without_losing_the_place() -> Result<()> {
    let (_dir, shop, mut app, ctx) = changes()?;
    let out = settled(&mut app, &ctx, SIZE, 1.);
    let row = label_pos(&out, "price list.txt");
    click_with(&mut app, &ctx, SIZE, row, egui::PointerButton::Secondary);
    let out = settled(&mut app, &ctx, SIZE, 2.);
    assert!(!shows(&out, "Explore change impact"));
    click(&mut app, &ctx, SIZE, label_pos(&out, "Review changes"));
    let out = wait_for(&mut app, &ctx, "+Earl Grey");
    label_pos(&out, "Changed files   5");
    // The end of a long path tells files apart.
    let name = "/international-express.ts";
    assert!(texts(&out).any(|t| {
        let text = t.galley.text();
        text.starts_with('…') && text.ends_with(name)
    }));

    // An agent keeps writing while the diff is open and scrolled.
    let cart = shop.join("src/cart.ts");
    let lines = (0..200).map(|i| format!("// line {i}\n"));
    let long = lines.collect::<String>();
    fs::write(&cart, &long)?;
    let out = click(&mut app, &ctx, SIZE, label_pos(&out, "src/cart.ts"));
    assert!(!shows(&out, "+Earl Grey"));
    let at = label_pos(&wait_for(&mut app, &ctx, "+// line 3"), "+// line 3");
    let wheel = scroll(at, egui::vec2(0., -900.));
    let t = ctx.input(|i| i.time);
    frame(&mut app, &ctx, SIZE, t + 0.1, wheel);
    let mut out = render(&mut app, &ctx, SIZE, t + 0.2);
    for i in 0..60 {
        out = render(&mut app, &ctx, SIZE, t + 0.3 + f64::from(i) * 0.05);
    }
    let place = label_pos(&out, "+// line 50");
    fs::write(&cart, long.replace("line 52", "line 52, edited"))?;
    fs::write(shop.join("NEWS"), "Free shipping\n")?;
    fs::remove_file(shop.join("price list.txt"))?;
    app.refresh(&ctx, 0);
    let deadline = Instant::now() + Duration::from_secs(120);
    while !shows(&out, "+// line 52, edited") {
        assert!(Instant::now() < deadline, "the diff never followed");
        thread::sleep(Duration::from_millis(8));
        out = render(&mut app, &ctx, SIZE, ctx.input(|i| i.time) + 0.04);
        assert_eq!(label_pos(&out, "+// line 50"), place);
    }
    assert!(label_pos(&out, "NEWS").y < label_pos(&out, "src/checkout.ts").y);
    assert!(!mentions(&out, "price list.txt"));

    // Undone elsewhere. The file leaves the list but stays selected.
    fs::write(&cart, CART)?;
    let mut refresh = label_pos(&out, "Close");
    let bar = "storefront   ·   main   ·   Staged and unstaged changes";
    refresh.y = label_pos(&out, bar).y;
    click(&mut app, &ctx, SIZE, refresh);
    let out = wait_for(&mut app, &ctx, "No changes since the last commit.");
    label_pos(&out, "src/checkout.ts");
    assert_eq!(count(&out, "src/cart.ts"), 1);
    Ok(())
}

#[test]
fn a_deleted_row_and_the_line_count_open_the_diff_and_other_rows_the_file() -> Result<()> {
    let (_dir, shop, mut app, ctx) = changes()?;
    let out = settled(&mut app, &ctx, SIZE, 1.);
    click(&mut app, &ctx, SIZE, label_pos(&out, "cart.test.ts"));
    let out = wait_for(&mut app, &ctx, "-assert.equal(total(cart, 100), 880);");
    label_pos(&out, "deleted file mode 100644");
    click(&mut app, &ctx, SIZE, label_pos(&out, "Close"));
    assert!(app.dialog == Dialog::None && !shop.join("tests/cart.test.ts").exists());

    let now = ctx.input(|i| i.time);
    let out = settled(&mut app, &ctx, SIZE, now + 0.1);
    click(&mut app, &ctx, SIZE, label_pos(&out, "cart.ts"));
    ctx.enable_accesskit();
    let out = wait_for(&mut app, &ctx, "+2 −0");
    assert!(app.dialog == Dialog::None);
    let tree = out.platform_output.accesskit_update.as_ref().unwrap();
    let name = Some("Review changes · +2 −0");
    assert!(tree.nodes.iter().any(|(_, node)| node.label() == name));
    click(&mut app, &ctx, SIZE, label_pos(&out, "+2 −0"));
    let out = wait_for(&mut app, &ctx, "+export const currency = 'EUR';");
    let note = "Unsaved edits in the editor are not included.";
    assert!(!shows(&out, note));
    let doc = &mut app.explorer.get_mut(&0).unwrap().docs[0];
    doc.edit(|text| text.push_str("// mine\n"));
    let now = ctx.input(|i| i.time);
    let out = settled(&mut app, &ctx, SIZE, now + 0.1);
    label_pos(&out, note);
    assert!(!shows(&out, "+// mine"));
    // Only the edited file carries the note.
    let out = click(&mut app, &ctx, SIZE, label_pos(&out, "src/checkout.ts"));
    assert!(!shows(&out, note));

    // Opened while the folder is still being read.
    let name = "a-theme-from-another-repository-with-a-long-name";
    let theme = shop.join("zz").join(name);
    fs::create_dir(shop.join("zz"))?;
    init(&theme)?;
    git(&theme, 9, &["commit", "-qm", "Theme", "--allow-empty"])?;
    for i in 0..60 {
        fs::write(shop.join(format!("tag-{i}")), "")?;
    }
    app.refresh(&ctx, 0);
    app.review_file(&shop.join("src/cart.ts"));
    wait_for(&mut app, &ctx, "Changed files   66");
    // The last row of a long list, which is a repository of its own.
    app.review_file(&theme);
    let out = wait_for(&mut app, &ctx, "This folder is a separate Git repository.");
    label_pos(&out, "tag-59");
    label_pos(&out, &format!("…/{name}/"));
    Ok(())
}

#[test]
fn setup_and_worktree_controls_stay_put_when_switching_scope() -> Result<()> {
    for scheme in [crate::store::Scheme::Dark, crate::store::Scheme::Light] {
        let (dir, mut app, ctx) = app()?;
        app.desk.appearance.scheme = scheme;
        let root = model::normalise(dir.path())?.join("shop");
        init(&root)?;
        app.desk.session_mut().folders = vec![root];
        let size = [790, 570];
        let fixed = |before: &egui::FullOutput, after: &egui::FullOutput, names: &[&str]| {
            for name in names {
                let from = label_pos(before, name);
                let to = label_pos(after, name);
                assert!(
                    from.distance(to) < 1.,
                    "{name} moved from {from:?} to {to:?}"
                );
            }
        };
        app.open_session_setup();
        let first = settled(&mut app, &ctx, size, 0.);
        click(
            &mut app,
            &ctx,
            size,
            label_pos(&first, "Use current folders"),
        );
        let folders = render(&mut app, &ctx, size, 0.6);
        fixed(
            &first,
            &folders,
            &["Session name", "Save template", "Start session"],
        );
        let isolated = click(&mut app, &ctx, size, label_pos(&folders, "Use worktree"));
        fixed(&folders, &isolated, &["Use worktree", "Start session"]);
        app.open_trees();
        let initial = settled(&mut app, &ctx, size, 1.);
        click(&mut app, &ctx, size, label_pos(&initial, "Isolate in Git"));
        let trees = render(&mut app, &ctx, size, 1.6);
        fixed(
            &initial,
            &trees,
            &["Share folder", "Isolate in Git", "Start new chat"],
        );
        app.dialog = Dialog::GitHub;
        let scope = settled(&mut app, &ctx, size, 2.);
        click(&mut app, &ctx, size, label_pos(&scope, "All accessible"));
        let all = render(&mut app, &ctx, size, 2.6);
        fixed(
            &scope,
            &all,
            &["Recent commits", "All accessible", "Allow scan"],
        );
    }
    Ok(())
}

const TALL: [u32; 2] = [1160, 1000];

// A session on a repository, in a profile that can manage its worktrees.
pub(super) fn project() -> Result<(tempfile::TempDir, App, Context, PathBuf)> {
    let (dir, profile, source) = workspace::trees::tests::fixture()?;
    let mut app = open(profile)?;
    let ctx = Context::default();
    configure(&ctx);
    app.add_folders(vec![source.clone()], &ctx);
    Ok((dir, app, ctx, source))
}

#[test]
fn one_damaged_record_does_not_hide_other_worktrees() -> Result<()> {
    let (_dir, profile, source) = workspace::trees::tests::fixture()?;
    let first = Tree::create(&profile, &source, "first")?;
    let second = Tree::create(&profile, &source, "second")?;
    let damaged = profile.join("linked").join("unfinished.json");
    fs::write(&damaged, b"{")?;
    let manager = trees::Manager::load(&profile);
    assert_eq!(manager.owned.len(), 2);
    for tree in [first, second] {
        assert_eq!(manager.branch_for(&tree.path), Some(tree.branch.as_str()));
        tree.automation_ready()?;
        tree.verify()?;
    }
    assert_eq!(fs::read(damaged)?, b"{");
    Ok(())
}

fn review(app: &mut App, ctx: &Context, tree: &Tree) {
    app.open_trees();
    let out = settled(app, ctx, TALL, ctx.input(|i| i.time) + 0.1);
    let row = label_pos(&out, &format!("{} → {}", tree.branch, tree.target)).y;
    let button = texts(&out)
        .find(|t| t.galley.text() == "Review commits" && t.pos.y > row)
        .expect("review button");
    click(app, ctx, TALL, button.pos + egui::vec2(6., 6.));
    wait_while(app, ctx, |app| app.trees.busy);
}

// The dialog names what is in the way instead of offering to go ahead.
#[track_caller]
fn held(app: &mut App, ctx: &Context, reason: &str) {
    let out = settled(app, ctx, TALL, ctx.input(|i| i.time) + 0.1);
    assert!(mentions(&out, reason), "{reason}");
    for action in [
        "Fast-forward source to",
        "Remove clean checkout",
        "Switch to worktree",
    ] {
        assert!(!mentions(&out, action), "{action} · {reason}");
    }
}

fn press(app: &mut App, ctx: &Context, action: &str) {
    let out = settled(app, ctx, TALL, ctx.input(|i| i.time) + 0.1);
    click(app, ctx, TALL, label_pos(&out, action));
    wait_while(app, ctx, |app| app.trees.busy);
}

fn later(s: &model::Session) -> Schedule {
    let mut later = schedule_for(s, &Local::now());
    later.enabled = false;
    later
}

#[test]
fn large_worktree_review_shows_each_patch_before_offering_integration() -> Result<()> {
    let (_dir, mut app, ctx, source) = project()?;
    let tree = Tree::create(&app.store.dir, &source, "split")?;
    for name in ["alpha", "beta"] {
        fs::write(tree.path.join(name), "one line of text\n".repeat(68_000))?;
    }
    git(&tree.path, 1, &["add", "."])?;
    git(&tree.path, 2, &["commit", "-qm", "two files"])?;
    review(&mut app, &ctx, &tree);
    held(&mut app, &ctx, "combined patch");
    press(&mut app, &ctx, "Show first patch");
    held(&mut app, &ctx, "1 of 2 · alpha");
    press(&mut app, &ctx, "Next file");
    held(&mut app, &ctx, "2 of 2 · beta");
    press(&mut app, &ctx, "Finish file review");
    let out = settled(&mut app, &ctx, TALL, ctx.input(|i| i.time) + 0.1);
    assert!(mentions(&out, "Fast-forward source to"));
    Ok(())
}

#[test]
fn reviewed_commits_reach_the_source_only_while_both_folders_are_idle() -> Result<()> {
    let (_dir, mut app, ctx, source) = project()?;
    let tree = Tree::create(&app.store.dir, &source, "task")?;
    fs::write(tree.path.join("file"), "reviewed\n")?;
    git(&tree.path, 1, &["commit", "-qam", "update"])?;
    fs::write(tree.path.join("notes"), "")?;
    review(&mut app, &ctx, &tree);
    held(&mut app, &ctx, "Commit or move pending changes");
    fs::remove_file(tree.path.join("notes"))?;
    review(&mut app, &ctx, &tree);

    // A chat without a tab can still have work waiting.
    let route = Route::Single(Provider::Claude);
    let mut chat = model::Session::new(vec![tree.path.clone()], route);
    chat.paused = true;
    app.desk.sessions.push(chat);
    let busy = "Finish interrupted work, agents, queues and automations first";
    app.desk.sessions[1].interrupted = true;
    held(&mut app, &ctx, busy);
    app.desk.sessions[1].interrupted = false;
    let waiting = Pending::plain(app.desk.sessions[1].order.clone(), "later");
    app.desk.sessions[1].queue.push_back(waiting);
    held(&mut app, &ctx, busy);
    app.desk.sessions[1].queue.clear();
    app.desk.schedules.push(later(&app.desk.sessions[1]));
    held(&mut app, &ctx, busy);
    app.desk.schedules.clear();
    running(&mut app, &ctx, Provider::Claude, vec![], 1);
    held(&mut app, &ctx, busy);
    app.jobs.clear();
    let mut doc = Document::open(source.join("file"), std::slice::from_ref(&source))?;
    doc.edit(|text| text.push('!'));
    app.explorer.get_mut(&0).unwrap().docs.push(doc);
    held(&mut app, &ctx, "Save editor changes first");
    app.explorer.get_mut(&0).unwrap().docs.clear();
    let begun = history::Draft::begun();
    app.drafts.insert(source.clone(), begun);
    held(&mut app, &ctx, "Wait until the commit in this folder ends.");
    app.drafts.clear();
    let begun = history::Push::begun();
    app.pushes.insert(tree.path.clone(), begun);
    held(&mut app, &ctx, "Wait until the push in this folder ends.");
    app.pushes.clear();

    let tip = &workspace::history::log(&tree.path, false, 1)?.commits[0].id;
    let update = format!("Fast-forward source to {}", &tip[..12]);
    press(&mut app, &ctx, &update);
    assert_eq!(fs::read(source.join("file"))?, b"reviewed\n");
    assert!(tree.path.exists());
    Ok(())
}

#[test]
fn an_integrated_checkout_is_removed_only_when_nothing_uses_it() -> Result<()> {
    let (_dir, mut app, ctx, source) = project()?;
    let profile = app.store.dir.clone();
    let tree = Tree::create(&profile, &source, "task")?;
    app.open_trees();
    settled(&mut app, &ctx, TALL, 0.);
    press(&mut app, &ctx, "Open in new chat");
    assert_eq!(app.desk.active, 1);
    assert_eq!(app.desk.session().folders, std::slice::from_ref(&tree.path));

    fs::write(tree.path.join("notes"), "keep")?;
    review(&mut app, &ctx, &tree);
    held(&mut app, &ctx, "Save or move pending files");
    fs::remove_file(tree.path.join("notes"))?;
    review(&mut app, &ctx, &tree);
    held(&mut app, &ctx, "Close tabs using the isolated folder first");
    app.close_tab(&ctx, 1);
    let folders = vec![tree.path.clone()];
    app.desk
        .session_templates
        .push(crate::store::SessionTemplate {
            folders,
            ..Default::default()
        });
    held(
        &mut app,
        &ctx,
        "Remove this worktree from saved templates first",
    );
    app.desk.session_templates.clear();
    let nested = Tree::create(&profile, &tree.path, "nested")?;
    review(&mut app, &ctx, &tree);
    held(&mut app, &ctx, "Another worktree depends on this checkout");
    nested.finish(&profile, &nested.review()?, true)?;
    review(&mut app, &ctx, &tree);

    // The closed tab must be on disk before its folder disappears.
    let remove = "Remove clean checkout · keep branch";
    assert!(app.save_now());
    let backup = profile.join("sessions.previous.json");
    fs::remove_file(&backup)?;
    fs::create_dir(&backup)?;
    press(&mut app, &ctx, remove);
    assert!(app.notice.contains("Could not save session"));
    assert!(tree.path.exists());
    fs::remove_dir(&backup)?;
    press(&mut app, &ctx, remove);
    assert!(!tree.path.exists() && workspace::trees::list(&profile)?.is_empty());
    git(&source, 2, &["rev-parse", "--verify", &tree.branch])
}

#[test]
fn switching_to_a_worktree_waits_for_open_work_and_resets_access() -> Result<()> {
    let (dir, mut app, ctx, source) = project()?;
    let notes = model::normalise(dir.path())?.join("notes");
    fs::create_dir(&notes)?;
    fs::write(notes.join("todo"), "")?;
    let folders = vec![notes.clone(), source.clone()];
    let s = app.desk.session_mut();
    s.folders = folders.clone();
    s.draft.mention(&source.join("file"), &folders)?;
    s.threads[0].id = Some("previous".into());
    for (p, mode) in [(0, "bypassPermissions"), (1, "danger-full-access")] {
        s.order.profiles[p].mode = mode.into();
    }
    app.refresh(&ctx, 0);
    wait_while(&mut app, &ctx, |app| app.explorer[&0].loading);
    let edit = |app: &mut App, change: fn(&mut String)| {
        app.explorer.get_mut(&0).unwrap().docs[1].edit(change);
    };
    for path in [notes.join("todo"), source.join("file")] {
        let doc = Document::open(path, &folders)?;
        app.explorer.get_mut(&0).unwrap().docs.push(doc);
    }
    app.switch_to_worktree();
    settled(&mut app, &ctx, TALL, 1.);

    edit(&mut app, |text| text.push('!'));
    held(
        &mut app,
        &ctx,
        "Save or close unsaved files before switching.",
    );
    edit(&mut app, |text| {
        text.pop();
    });
    let busy = "Finish active work and resolve queued messages before switching.";
    app.desk.session_mut().interrupted = true;
    held(&mut app, &ctx, busy);
    app.desk.session_mut().interrupted = false;
    running(&mut app, &ctx, Provider::Codex, vec![], 1);
    held(&mut app, &ctx, busy);
    app.jobs.clear();
    app.desk.session_mut().paused = true;
    let waiting = Pending::plain(app.desk.session().order.clone(), "later");
    app.desk.session_mut().queue.push_back(waiting);
    held(&mut app, &ctx, busy);
    app.desk.session_mut().queue.clear();
    app.desk.schedules.push(later(app.desk.session()));
    held(&mut app, &ctx, "This session is used by an automation.");
    app.desk.schedules.clear();

    // An edit made while Git works keeps the chat where it is.
    let begin = |app: &mut App| {
        let out = settled(app, &ctx, TALL, ctx.input(|i| i.time) + 0.1);
        let start = label_pos(&out, "Switch to worktree");
        tap(app, &ctx, TALL, start, egui::PointerButton::Primary);
        assert!(app.trees.busy);
    };
    begin(&mut app);
    edit(&mut app, |text| text.push('!'));
    wait_while(&mut app, &ctx, |app| app.trees.busy);
    held(&mut app, &ctx, "Created worktrees remain in this profile.");
    assert_eq!(app.desk.session().folders, folders);
    assert_eq!(app.explorer[&0].docs[1].text(), "base\n!");
    edit(&mut app, |text| {
        text.pop();
    });

    // Cancelling a quit closes the dialog, so another chat can be opened.
    begin(&mut app);
    app.desk.new_session(true);
    app.activate(&ctx, 1);
    wait_while(&mut app, &ctx, |app| app.trees.busy);
    assert!(app.desk.sessions.iter().all(|s| s.folders == folders));
    app.close_tab(&ctx, 1);

    press(&mut app, &ctx, "Switch to worktree");
    let s = app.desk.session();
    assert!(app.dialog == Dialog::None && s.folders[0] == notes);
    let linked = &s.folders[1];
    let trees = workspace::trees::list(&app.store.dir)?;
    assert!(trees.iter().any(|t| t.path == *linked) && trees.len() == 3);
    let open = app.explorer[&0].docs.iter().map(|doc| &doc.path);
    assert_eq!(open.collect::<Vec<_>>(), [&notes.join("todo")]);
    let mut draft = model::Draft::default();
    draft.mention(&linked.join("file"), &s.folders)?;
    assert_eq!(s.draft.text, draft.text);
    assert_eq!(s.draft.references, draft.references);
    // Usage from the conversation left behind must not be counted again.
    assert!(s.threads[0].id.is_none() && s.past_threads == ["previous"]);
    assert!(s.order.profiles.iter().all(|p| !p.unrestricted()));

    // An isolated folder is not offered another worktree of its own.
    app.switch_to_worktree();
    press(&mut app, &ctx, "Switch to worktree");
    assert_eq!(workspace::trees::list(&app.store.dir)?.len(), 3);
    Ok(())
}
