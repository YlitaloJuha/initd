//! Real, local Git history shared by the offscreen interaction test and previews.
use super::*;
use anyhow::Context as _;
use std::fs;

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

fn git(root: &Path, step: u8, args: &[&str]) -> Result<()> {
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

const SIZE: [u32; 2] = [1160, 780];

fn wait_for(app: &mut App, ctx: &Context, text: &str) -> egui::FullOutput {
    let deadline = Instant::now() + Duration::from_secs(12);
    loop {
        let out = render(app, ctx, SIZE, ctx.input(|i| i.time) + 0.04);
        if out
            .shapes
            .iter()
            .any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == text))
            || Instant::now() >= deadline
        {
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
        out.shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Text(t)
                    if t.pos.x < 260. && t.pos.y > 36. && t.galley.text() == name =>
                {
                    Some(t.pos + t.galley.size() * 0.5)
                }
                _ => None,
            })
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
    assert!(
        out.shapes.iter().any(
            |s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text().starts_with("@@ "))
        )
    );
    click(&mut app, &ctx, SIZE, label_pos(&out, "tests/cart.test.ts"));
    let out = wait_for(&mut app, &ctx, "+assert.equal(total(cart, 100), 880);");
    label_pos(&out, "+++ b/tests/cart.test.ts");
    click(&mut app, &ctx, SIZE, label_pos(&out, "Close"));
    assert!(app.dialog == Dialog::None);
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
        render(&mut app, &ctx, size, 0.);
        let first = render(&mut app, &ctx, size, 0.1);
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
        render(&mut app, &ctx, size, 1.);
        let initial = render(&mut app, &ctx, size, 1.1);
        click(&mut app, &ctx, size, label_pos(&initial, "Isolate in Git"));
        let trees = render(&mut app, &ctx, size, 1.6);
        fixed(
            &initial,
            &trees,
            &["Share folder", "Isolate in Git", "Start new chat"],
        );
        app.dialog = Dialog::GitHub;
        render(&mut app, &ctx, size, 2.);
        let scope = render(&mut app, &ctx, size, 2.1);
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
