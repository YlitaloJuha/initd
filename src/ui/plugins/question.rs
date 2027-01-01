//! The question before each change: what it is, what it brings and where it counts.
use super::*;
use egui::Label;

/// A question takes no answer at first, so that a double-click or a click meant for something
/// else on the page does not give one.
const PAUSE: f64 = 0.8;

const COMPARE: &str = "Compare the publishers first.";

/// A name in a column of its own, and all there is to say.
fn fact(ui: &mut Ui, name: &str, value: &str) {
    ui.horizontal_top(|ui| {
        ui.spacing_mut().interact_size.y = 0.;
        let font = egui::FontId::proportional(12.);
        let muted = colors().muted;
        let text = ui.painter().layout_no_wrap(name.to_owned(), font, muted);
        let size = egui::vec2(text.size().x.max(76.), 17.);
        let (r, _) = ui.allocate_exact_size(size, egui::Sense::hover());
        let at = r.left_center() - egui::vec2(0., text.size().y / 2.);
        ui.painter().galley(at, text, muted);
        ui.add(Label::new(RichText::new(value).size(13.)).wrap());
    });
}

/// One plugin that the question is about.
pub(super) struct Item {
    pub provider: Provider,
    /// The installed version that an update replaces.
    pub from: Option<String>,
    /// What the marketplace wants to run, and the hash that accepts it.
    pub command: Option<(String, String)>,
    pub read: Reading,
}
impl Item {
    pub fn new(provider: Provider, read: Reading) -> Self {
        Self {
            provider,
            from: None,
            command: None,
            read,
        }
    }
}

pub(super) struct Question {
    pub change: Change,
    pub items: Vec<Item>,
    /// The same plugin of the other CLI, by id, and how that is known.
    pub other: Option<(String, String)>,
    /// Where the keyboard was, for the way back.
    pub back: Option<egui::Id>,
    focused: Cell<bool>,
    /// When it came on screen, and whether all of it was.
    shown: Cell<Option<f64>>,
    read: Cell<bool>,
}
impl Question {
    pub fn new(change: Change, items: Vec<Item>) -> Self {
        Self {
            change,
            items,
            other: None,
            back: None,
            focused: Cell::new(false),
            shown: Cell::new(None),
            read: Cell::new(false),
        }
    }
    pub fn one(change: Change, p: Provider, plugin: &Plugin) -> Self {
        Self::new(change, vec![Item::new(p, Reading::none(plugin.clone()))])
    }
    pub fn update(p: Provider, side: &Side, plugins: &[&Plugin]) -> Self {
        let item = |plugin: &&Plugin| {
            let offer = side.offer(plugin)?;
            Some(Item {
                from: Some(plugin.version.clone()),
                ..Item::new(p, Reading::none(offer.plugin.clone()))
            })
        };
        Self::new(Change::Update, plugins.iter().filter_map(item).collect())
    }
    /// It says something else now, which takes another look.
    pub fn again(&self) {
        self.shown.set(None);
        self.read.set(false);
    }
    pub fn closed(&self, ctx: &Context) {
        motion::dialog::turned(ctx);
        if let Some(back) = self.back {
            ctx.memory_mut(|memory| memory.request_focus(back));
        }
    }
}

impl View {
    /// The other plugins that a yes also installs or turns on, and what is not known about it.
    fn beside(&self, change: Change, item: &Item) -> (Vec<String>, Vec<String>) {
        let on = |id: &String| {
            let mut installed = self.sides[item.provider as usize].installed.iter();
            installed.any(|p| p.id == *id && p.state.as_ref().is_some_and(|s| s.enabled))
        };
        let plugin = &item.read.plugin;
        let (needs, unknown): (Vec<&String>, Vec<String>) = match &item.read.look {
            Look::Unread | Look::Loading => return Default::default(),
            Look::Ready(details) => {
                let note = Some(details.note.clone()).filter(|note| !note.is_empty());
                let unknown = note.into_iter().chain(details.gaps.iter().cloned());
                (details.needs.iter().collect(), unknown.collect())
            }
            // The marketplace may still have named some.
            Look::Failed(error) => {
                let unknown = [format!("What it adds is not known. {error}")];
                let gaps = plugin.along.gaps(plugin.name());
                let needs = if change == Change::Install {
                    plugin.along.all().collect()
                } else {
                    plugin.along.needs.iter().collect()
                };
                (needs, unknown.into_iter().chain(gaps).collect())
            }
        };
        let needs = needs.into_iter().filter(|id| !on(id)).cloned().collect();
        (needs, unknown)
    }

    pub(super) fn ask(&self, ui: &mut Ui, setup: &Setup, room: f32, act: &mut Option<Act>) {
        let Some(question) = &self.question else {
            return;
        };
        let Some(first) = question.items.first() else {
            return;
        };
        let (change, items) = (question.change, &question.items);
        let name = first.read.plugin.title();
        let both = items.iter().any(|item| item.provider != first.provider);
        let place = if both { "both" } else { first.provider.name() };
        let command = first.command.as_ref();
        let several = items.len() > 1 && !both;
        let (heading, text, button) = match change {
            _ if command.is_some() => (
                format!(
                    "Run a command to {} {name}?",
                    if change == Change::Update {
                        "update"
                    } else {
                        "install"
                    }
                ),
                "The marketplace runs this on your computer:",
                if change == Change::Update {
                    "Run and update"
                } else {
                    "Run and install"
                },
            ),
            Change::Install => (
                format!("Install {name} for {place}?"),
                "It can run code on this computer. Only install from a publisher you trust.",
                if both { "Install both" } else { "Install" },
            ),
            Change::Update => (
                if several {
                    format!("Update {} plugins in {place}?", items.len())
                } else {
                    format!("Update {name} in {place}?")
                },
                "What is new can run code on this computer.",
                if several { "Update all" } else { "Update" },
            ),
            Change::Remove => (
                format!("Remove {name} from {place}?"),
                "Its saved data is deleted too.",
                "Remove",
            ),
            Change::TurnOn => (
                format!("Turn on {name} in {place}?"),
                "It can run code on this computer again.",
                "Turn on",
            ),
            Change::TurnOff => (format!("Turn off {name} in {place}?"), "", "Turn off"),
        };
        let now = ui.input(|i| i.time);
        let shown = question.shown.get().unwrap_or(now);
        question.shown.set(Some(shown));
        let wait = shown + PAUSE - now;
        if wait > 0. {
            ui.ctx()
                .request_repaint_after(Duration::from_secs_f64(wait));
        }
        // The panel has the height of the last frame, and this can need more.
        ui.set_max_height(room);
        let warn = colors().warn;
        inset().stroke(Stroke::new(1_f32, warn)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 4.;
            ui.label(RichText::new(heading).font(egui::FontId::new(14., bold())));
            if !text.is_empty() {
                ui.label(text);
            }
            if let Some((_, why)) = question.other.as_ref().filter(|_| command.is_none()) {
                let other = BOTH[1 - first.provider as usize];
                let mut on = both;
                if checkbox(ui, &mut on, format!("Also for {}", other.name())).changed() {
                    *act = Some(Act::Both(on));
                }
                if both {
                    ui.label(format!("{why}. {COMPARE}"));
                }
            }
            let facts = ScrollArea::vertical()
                .id_salt(("plugin question", command.is_some(), change as u8))
                .max_height((room * 0.4).clamp(70., 300.))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    if let Some((command, _)) = command {
                        let text = RichText::new(command).monospace().size(12.);
                        caret::wrapped(ui, text);
                        return;
                    }
                    for (n, item) in items.iter().enumerate() {
                        if n > 0 {
                            ui.add_space(4.);
                        }
                        self.item(ui, question, item, several);
                    }
                    if change == Change::Update {
                        if several {
                            ui.add_space(4.);
                        }
                        fact(ui, "Files", "Scripts and other files can still differ");
                    }
                });
            // A long command must not hide its end below the edge.
            let end = facts.state.offset.y + facts.inner_rect.height();
            let loading = items.iter().any(|item| item.read.loading());
            if !loading && end >= facts.content_size.y - 2. {
                question.read.set(true);
            }
            if !loading && !question.read.get() {
                ui.colored_label(warn, "Scroll to the end to go on.");
            }
            let ready = items.iter().all(|item| self.ready(item.provider, setup))
                && question.read.get()
                && wait <= 0.;
            let mut yes = |ui: &mut Ui| {
                let button = if change == Change::Remove {
                    danger(button)
                } else {
                    primary(button)
                };
                if ui.add_enabled(ready, button).clicked() {
                    *act = Some(Act::Answer);
                }
            };
            let no = ui.horizontal(|ui| {
                if command.is_some() {
                    // This comes right after the first yes, so its own is somewhere else.
                    let no = ui.button("Cancel");
                    ui.label(label(page::OUTSIDE));
                    let right = egui::Layout::right_to_left(egui::Align::Center);
                    ui.with_layout(right, yes);
                    no
                } else {
                    yes(ui);
                    let no = ui.button("Cancel");
                    ui.label(label(page::OUTSIDE));
                    no
                }
            });
            // Someone at the keyboard goes on from here.
            if question.back.is_some() && !question.focused.replace(true) {
                no.inner.request_focus();
            }
            let escape = ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
            if no.inner.clicked() || escape {
                *act = Some(Act::Cancel);
            }
        });
    }

    fn item(&self, ui: &mut Ui, question: &Question, item: &Item, several: bool) {
        let warn = colors().warn;
        let (change, plugin) = (question.change, &item.read.plugin);
        if !matches!(change, Change::Install | Change::TurnOn | Change::Update) {
            return;
        }
        // With more than one, the versions stand beside the name to keep the list short.
        let head = |ui: &mut Ui, versions: &str| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().interact_size.y = 0.;
                ui.label(RichText::new(plugin.title()).font(egui::FontId::new(13., bold())));
                ui.label(RichText::new(versions).size(13.));
            });
        };
        if several && change != Change::Update {
            head(ui, "");
        }
        if change == Change::Update {
            let side = &self.sides[item.provider as usize];
            let from = match item.from.as_deref() {
                None | Some("") => "The installed one",
                Some(from) => from,
            };
            let versions = match side.offers.get(&plugin.id).and_then(|o| o.new.as_ref()) {
                Some(New::Version(to)) => format!("{from} → {to}"),
                Some(New::Files) => "Newer files, no version".into(),
                _ => String::new(),
            };
            if several {
                head(ui, &versions);
            }
            match versions.as_str() {
                "" => {
                    ui.colored_label(
                        warn,
                        "Not known if there is something new. Claude Code checks and installs it.",
                    );
                }
                versions if !several => fact(ui, "Version", versions),
                _ => {}
            }
        }
        if change != Change::TurnOn {
            let from = format!("{} · {}", plugin.id, plugin.source.describe());
            let both = question.items.iter().any(|i| i.provider != item.provider);
            let name = if both { item.provider.name() } else { "From" };
            fact(ui, name, &from);
            // Anyone can write any name here, so it is not beside the source.
            fact(ui, "By", page::by(plugin));
        }
        match &item.read.look {
            Look::Unread | Look::Loading => {
                dots::line(ui, Sign::Load, label("Reading…"));
            }
            Look::Failed(_) => {}
            Look::Ready(details) => match &details.news {
                Some(news) if news.is_empty() => {
                    // What could not be compared stands below.
                    if details.gaps.is_empty() {
                        fact(ui, "New", "No new parts or commands");
                    }
                }
                Some(news) => {
                    for same in news.chunk_by(|a, b| a.0 == b.0) {
                        let what: Vec<_> = same.iter().map(|(_, what)| what.as_str()).collect();
                        fact(ui, &same[0].0, &what.join("\n"));
                    }
                }
                None if details.note.is_empty() => {
                    fact(ui, "Adds", &page::adds(details));
                    let same = |a: &String, b: &String| does(a) == does(b);
                    for lines in details.permissions.chunk_by(same) {
                        fact(ui, does(&lines[0]), &lines.join("\n"));
                    }
                }
                None => {}
            },
        }
        let (needs, unknown) = self.beside(change, item);
        if !needs.is_empty() {
            let names = needs.join(", ");
            let text = format!("Also installs or turns on: {names}");
            ui.colored_label(warn, text);
        }
        for text in unknown {
            ui.colored_label(warn, text);
        }
    }
}
