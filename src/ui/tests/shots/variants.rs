//! Preview sets whose images can have several prefixes.
use super::*;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Set {
    Tabs,
    Keys,
    Lines,
}

impl Set {
    pub(super) fn selected(names: &str) -> Option<Self> {
        let starts = |prefixes: &[&str]| prefixes.iter().any(|prefix| names.starts_with(prefix));
        if starts(&["tabs-", "shortcuts-tabs-"]) {
            Some(Self::Tabs)
        } else if starts(&["keys-", "shortcuts-keys-", "unfocused-keys-"]) {
            Some(Self::Keys)
        } else if starts(&["lines-", "recall-", "drop-"]) {
            Some(Self::Lines)
        } else {
            None
        }
    }

    pub(super) fn draw(
        self,
        root: &Path,
        app: &mut App,
        ctx: &Context,
        draw: &mut impl FnMut(&mut App, &str, [u32; 2]) -> Result<()>,
    ) -> Result<()> {
        match self {
            Self::Tabs => tabs(root, app, ctx, draw),
            Self::Keys => keys(app, ctx, draw),
            Self::Lines => lines(root, app, ctx, draw),
        }
    }
}

fn tabs(
    root: &Path,
    app: &mut App,
    ctx: &Context,
    draw: &mut impl FnMut(&mut App, &str, [u32; 2]) -> Result<()>,
) -> Result<()> {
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
    questionnaire(app, ctx, Provider::Claude);
    app.desk.active = 1;
    running(app, ctx, Provider::Codex, working(), 12);
    app.desk.sessions[2].unread = Some(false);
    app.desk.sessions[2].background[0] = true;
    app.desk.sessions[3].unread = Some(true);
    let root = model::normalise(root)?;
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
        draw(app, &format!("tabs-{name}"), [1430, 640])?;
        draw(app, &format!("tabs-narrow-{name}"), [790, 570])?;
        app.dialog = Dialog::Appearance;
        draw(app, &format!("tabs-setting-{name}"), [790, 900])?;
    }
    app.dialog = Dialog::None;
    for (name, scheme) in schemes {
        app.desk.appearance.scheme = scheme;
        draw(app, &format!("tabs-hover-{name}"), [1430, 640])?;
    }
    let mut ex = app.explorer.remove(&4).unwrap();
    ex.active = Some(0);
    app.explorer.insert(5, ex);
    app.closed = vec![(4, None)];
    app.desk.open_tabs.remove(4);
    for (name, scheme) in schemes {
        app.desk.appearance.scheme = scheme;
        draw(app, &format!("shortcuts-tabs-{name}"), [1430, 640])?;
        draw(app, &format!("shortcuts-tabs-narrow-{name}"), [790, 570])?;
    }
    Ok(())
}

fn keys(
    app: &mut App,
    ctx: &Context,
    draw: &mut impl FnMut(&mut App, &str, [u32; 2]) -> Result<()>,
) -> Result<()> {
    use crate::store::Scheme;
    let p = Provider::Claude;
    app.desk.session_mut().draft.text = "Then update the shipping guide.".into();
    for approval in [true, false] {
        for (name, scheme) in [("dark", Scheme::Dark), ("light", Scheme::Light)] {
            app.desk.appearance.scheme = scheme;
            for (kind, size) in [("", [1130, 740]), ("small-", [790, 570])] {
                let what = if approval { "approval" } else { "question" };
                let name = format!("keys-{what}-{kind}{name}");
                questionnaire(app, ctx, p);
                draw(app, &format!("unfocused-{name}"), size)?;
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
                draw(app, &name, size)?;
                draw(app, &format!("shortcuts-{name}"), size)?;
            }
        }
    }
    Ok(())
}

fn lines(
    root: &Path,
    app: &mut App,
    ctx: &Context,
    draw: &mut impl FnMut(&mut App, &str, [u32; 2]) -> Result<()>,
) -> Result<()> {
    use crate::store::Scheme::{Dark, Light};
    let file = compose::scene(app, root)?;
    for (theme, scheme) in [("dark", Dark), ("light", Light)] {
        app.desk.appearance.scheme = scheme;
        for (size, [w, h]) in [("", [1240, 800]), ("-small", [790, 570])] {
            egui::Popup::close_all(ctx);
            app.desk.session_mut().draft.text.clear();
            app.focus_prompt = true;
            draw(app, &format!("recall-{theme}{size}"), [w, h])?;
            draw(app, &format!("drop-{theme}{size}"), [w, h])?;
            app.explorer.get_mut(&0).unwrap().jump = Some(crate::locations::Location {
                path: file.clone(),
                line: 3,
                column: 1,
            });
            app.desk.session_mut().draft.text = compose::QUOTE.into();
            draw(app, &format!("lines-{theme}{size}"), [w, h])?;
        }
    }
    Ok(())
}

#[test]
fn any_variant_can_be_requested_first() -> Result<()> {
    for (set, example) in [
        (Set::Tabs, "shortcuts-tabs-dark"),
        (Set::Keys, "unfocused-keys-question-dark"),
        (Set::Lines, "recall-dark"),
    ] {
        let (dir, mut app, ctx) = app()?;
        let mut names = Vec::new();
        set.draw(dir.path(), &mut app, &ctx, &mut |_, name, _| {
            names.push(name.to_owned());
            Ok(())
        })?;
        assert!(names.iter().any(|name| name == example));
        for name in names {
            assert_eq!(Set::selected(&name), Some(set), "{name}");
            assert_eq!(Set::selected(&format!("{name},{example}")), Some(set));
        }
    }
    assert_eq!(Set::selected("shortcuts"), None);
    assert_eq!(Set::selected("shortcuts-small"), None);
    Ok(())
}
