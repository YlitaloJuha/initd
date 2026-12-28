//! Keeps one version of each movement. A screen that draws its own fails here
//! and is told what to use.

use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

struct Rule {
    /// What a screen may not call by itself.
    find: &'static [&'static str],
    /// What to use in its place.
    instead: &'static str,
    /// Uses that are something else, with the reason beside them.
    fine: &'static [(&'static str, usize)],
    /// Uses that still have to move. The counts are exact, so this only shrinks.
    left: &'static [(&'static str, usize)],
}

const RULES: &[Rule] = &[
    Rule {
        find: &[
            ".on_hover_text",
            ".on_hover_ui",
            ".on_disabled_hover",
            ".show_tooltip_ui",
            ".show_tooltip_text",
            "Tooltip::",
        ],
        instead: "Tip::tip, or add the reason to tooltip/plain.rs",
        fine: super::tooltip::PLAIN,
        left: &[],
    },
    Rule {
        find: &["animate_bool", "animate_value", ".animation_time"],
        instead: "motion::on or motion::shown",
        // Where Reduce motion sets the time.
        fine: &[("theme.rs", 1)],
        left: &[],
    },
    Rule {
        find: &["Sense::drag()", "click_and_drag()", "Sense::DRAG", "dnd_"],
        instead: "motion::reorder",
        fine: &[
            // Dividers, and the window itself.
            ("dock/mod.rs", 1),
            ("panels.rs", 1),
            ("session_tabs.rs", 1),
            // Marks on a picture or a page.
            ("dock/annotation.rs", 1),
            ("paint.rs", 1),
            // Selected text and lines.
            ("dock/browser.rs", 1),
            ("history/diff.rs", 1),
            ("terminal.rs", 1),
            // Keeps the pointer from what is behind the comment box.
            ("transcript/quote/comment.rs", 1),
        ],
        left: &[],
    },
    Rule {
        find: &["Spinner", ".spinner()", "ProgressBar", "Vec2::angled("],
        instead: "the dot matrix, dots::show or dots::paint",
        // The round corner of a frame.
        fine: &[("theme.rs", 1)],
        left: &[],
    },
    Rule {
        // An arc or a pulse of its own.
        find: &[".cos()", ".sin()"],
        instead: "the dot matrix, dots::show or dots::paint",
        // Icons, and the ring that shows how full the context is.
        fine: &[("art.rs", 4), ("chat/context.rs", 2)],
        left: &[],
    },
    Rule {
        // What reads the clock itself can move, blink or ask for every frame.
        find: &["i.time"],
        instead: "dots::show, dots::step or motion::shown",
        fine: &[
            // Wait before something shows, goes or is asked again.
            ("code.rs", 2),
            ("palette.rs", 1),
            ("plugins/question.rs", 1),
            ("settings.rs", 1),
            ("terminal/find.rs", 1),
            // How long a request has been in front.
            ("chat/requests.rs", 1),
            // How long a button has been in the place of another.
            ("theme.rs", 1),
            // "Copied" for a moment.
            ("dock/browser.rs", 2),
            ("info.rs", 1),
            ("terminal.rs", 1),
            ("terminal/toolbar.rs", 1),
            // Flick waves, and what is new in the transcript slides in. Both end.
            ("mascot.rs", 2),
            ("transcript.rs", 3),
            ("transcript/markdown.rs", 1),
            ("transcript/scroll.rs", 4),
        ],
        left: &[],
    },
    Rule {
        find: &["egui::Slider"],
        instead: "motion::slider::Slider",
        fine: &[],
        left: &[],
    },
    Rule {
        // A page that dims, hides, fades or moves something on its own.
        find: &[
            "from_black_alpha(",
            "ViewportCommand::Screenshot",
            "set_opacity(",
            "multiply_opacity(",
            "transform_layer",
            "with_visual_transform",
            "TSTransform",
            "motion::page",
            "page::{",
            "page::Slide",
        ],
        instead: "a page of the settings, App::open_page or Sheet::show",
        fine: &[
            // The page itself, and what is behind it.
            ("dialogs.rs", 1),
            ("sheet.rs", 4),
            // Shadows.
            ("preferences.rs", 1),
            ("stacks/cards.rs", 1),
            ("theme.rs", 2),
            ("transcript/chapters.rs", 1),
            // What is old or new in the transcript.
            ("transcript.rs", 2),
            ("transcript/entries.rs", 1),
            ("transcript/markdown.rs", 1),
        ],
        left: &[],
    },
    Rule {
        find: &["egui::Modal", "Modal::new", "Modal {", "Window::new"],
        instead: "motion::dialog::Dialog",
        // Where a dialog stands.
        fine: &[("dialogs.rs", 1)],
        left: &[],
    },
];

fn sources(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_stem().unwrap();
        if name == "tests" || name == "motion" {
            continue;
        }
        if path.is_dir() {
            sources(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

/// The code of a file without comments and without the tests at its end.
fn code(text: &str) -> String {
    let text = text.replace("\r\n", "\n");
    let text = text.split("\n#[cfg(test)]\nmod tests {").next().unwrap();
    text.lines()
        .filter(|line| !line.trim_start().starts_with("//"))
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn tests_and_comments_are_excluded_with_either_line_ending() {
    let source = "// Spinner\nshow()\n#[cfg(test)]\nmod tests {\nSpinner\n}";
    assert_eq!(code(source), "show()");
    assert_eq!(code(&source.replace('\n', "\r\n")), "show()");
}

#[test]
fn every_movement_comes_from_one_place() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/ui");
    let mut files = vec![];
    sources(&root, &mut files);
    assert!(files.len() > 50, "the sources were not found");
    let files: Vec<_> = files
        .iter()
        .map(|path| {
            let name = path.strip_prefix(&root).unwrap().to_str().unwrap();
            (
                name.replace('\\', "/"),
                code(&fs::read_to_string(path).unwrap()),
            )
        })
        .collect();
    let mut wrong = vec![];
    for rule in RULES {
        let mut expected = BTreeMap::<&str, usize>::new();
        for (file, count) in rule.fine.iter().chain(rule.left) {
            *expected.entry(file).or_default() += count;
        }
        for (file, text) in &files {
            let found: usize = rule.find.iter().map(|f| text.matches(f).count()).sum();
            let listed = expected.remove(file.as_str()).unwrap_or_default();
            if found > listed {
                wrong.push(format!(
                    "{file} has {found} of {:?}, {listed} listed. Use {}.",
                    rule.find, rule.instead
                ));
            } else if found < listed {
                wrong.push(format!(
                    "{file} has {found} of {:?}, {listed} listed. Lower the number.",
                    rule.find
                ));
            }
        }
        for file in expected.keys() {
            wrong.push(format!("{file} is listed for {:?} but is gone.", rule.find));
        }
    }
    assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
}
