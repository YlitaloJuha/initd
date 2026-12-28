//! Details, permissions and removal for a single plugin across providers.
use super::*;

const NAMES: f32 = 84.;

impl View {
    /// The page of one plugin: a block for each CLI, and what can be done with it.
    pub(in crate::ui::plugins) fn details(
        &self,
        ui: &mut Ui,
        setup: &Setup,
        act: &mut Option<Act>,
    ) {
        let Some(open) = &self.open else { return };
        ui.spacing_mut().item_spacing = vec2(8., 6.);
        self.foot(ui, setup, Some(open), act);
        ScrollArea::vertical()
            .id_salt("plugin page")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.;
                let abouts = open.blocks.iter().flat_map(|(_, read)| {
                    let long = read.details().map(|details| details.about.as_str());
                    [long.unwrap_or_default(), &read.plugin.about]
                });
                if let Some(about) = abouts.into_iter().find(|about| !about.is_empty()) {
                    let about = RichText::new(about).size(13.).color(colors().muted);
                    ui.add(egui::Label::new(about).wrap());
                }
                self.signing_in(ui, act);
                for (p, read) in &open.blocks {
                    ui.push_id(p, |ui| {
                        self.block(ui, setup, *p, read, open.more, act);
                    });
                }
            });
    }

    fn block(
        &self,
        ui: &mut Ui,
        setup: &Setup,
        p: Provider,
        read: &Reading,
        more: Option<(Provider, Fact)>,
        act: &mut Option<Act>,
    ) {
        let c = colors();
        let side = &self.sides[p as usize];
        let Some(row) = side.index(&read.plugin.id) else {
            return;
        };
        let plugin = &side.plugins[row];
        let ready = self.ready(p, setup) && self.question.is_none();
        ui.add_space(12.);
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 32.), Sense::hover());
        let (icon, ink) = Icon::route(Route::Single(p));
        icon.draw(ui.painter(), r.left_center() + vec2(9., 0.), 15., ink);
        let mut right = self.right(p, plugin);
        let unknown = side.offer(plugin).map(|offer| &offer.new) == Some(&Some(New::Unknown));
        let check = unknown && right.button.is_none();
        if check {
            right.button = Some(("Check for update…".into(), false));
        }
        let (edge, hit) = controls(ui, r, plugin.title(), p, &right, ready);
        let font = FontId::new(14., bold());
        let name = ui.painter().layout_no_wrap(p.name().to_owned(), font, c.fg);
        let at = r.left_center() + vec2(24., -name.size().y / 2.);
        let left = at.x + name.size().x + 8.;
        ui.painter().galley(at, name, c.fg);
        let version = r.with_min_x(left).with_max_x(edge);
        let text = short(&plugin.version);
        chrome::line(
            ui.painter(),
            version,
            text,
            FontId::proportional(12.),
            c.muted,
        );
        if let Some((hit, resp)) = hit {
            if hit == Hit::Button && check {
                *act = Some(ask(ui, &resp, Question::update(p, side, &[plugin])));
            } else {
                self.hit(ui, setup, p, row, (hit, resp), act);
            }
        }
        ui.add_space(4.);
        let warn = |ui: &mut Ui, text: &str| {
            ui.colored_label(c.warn, text);
            ui.add_space(4.);
        };
        self.results(ui, p, act);
        if plugin.state.is_none() && !plugin.refused.is_empty() {
            warn(ui, &plugin.refused);
        }
        if let Some(fixed) = plugin.state.as_ref().and_then(|state| state.fixed) {
            ui.label(label(fixed));
            ui.add_space(4.);
        }
        if let Look::Failed(error) = &read.look {
            warn(ui, error);
        }
        if let Some(details) = read.details() {
            let gaps = details.gaps.iter().chain([&details.note]);
            for gap in gaps.filter(|gap| !gap.is_empty()) {
                warn(ui, gap);
            }
        }
        boxed(ui, |ui| self.facts(ui, p, row, read, more, act));
    }

    fn facts(
        &self,
        ui: &mut Ui,
        p: Provider,
        row: usize,
        read: &Reading,
        more: Option<(Provider, Fact)>,
        act: &mut Option<Act>,
    ) {
        let plugin = &self.sides[p as usize].plugins[row];
        let mut list = |ui: &mut Ui, what: Fact, name: &str, value: &str, lines: &[String]| {
            let open = more == Some((p, what));
            let end = if lines.is_empty() {
                End::Nothing
            } else {
                End::List(open)
            };
            if fact(ui, name, value, end) {
                *act = Some(Act::More((!open).then_some((p, what))));
            }
            if open {
                contents(ui, lines, NAMES, what == Fact::Runs);
            }
        };
        if read.loading() {
            fact(ui, "Adds", "Reading…", End::Busy);
        }
        if let Some(details) = read.details() {
            if details.note.is_empty() {
                list(ui, Fact::Adds, "Adds", &adds(details), &parts(details));
            }
            if !details.permissions.is_empty() {
                let runs = runs(&details.permissions);
                // Commands are the first thing to know.
                let hooks = details.permissions.iter().any(|line| does(line) == "Runs");
                let name = if hooks { "Runs" } else { "May use" };
                list(ui, Fact::Runs, name, &runs, &details.permissions);
            }
            if let Some((always, uses)) = &details.cost {
                let uses: Vec<_> = uses
                    .iter()
                    .map(|(name, n)| format!("{name} · {n}"))
                    .collect();
                list(ui, Fact::Cost, "Cost", &format!("{always} per chat"), &uses);
            }
            if !details.needs.is_empty() {
                let count = model::count(details.needs.len(), "plugin");
                list(ui, Fact::Brings, "Brings", &count, &details.needs);
            }
        }
        if builtin(plugin) {
            fact(ui, "From", "Claude Code", End::Nothing);
            return;
        }
        let (from, page) = place(plugin);
        let end = page.as_deref().map_or(End::Nothing, End::Page);
        if fact(ui, "From", &from, end)
            && let Some(page) = &page
        {
            ui.ctx().open_url(egui::OpenUrl::new_tab(page));
        }
        // A title can copy another one, and the full name cannot.
        let mut lines = vec![plugin.id.clone(), plugin.source.describe()];
        let own = [("Website", plugin.website.clone())];
        let links = match read.details() {
            Some(details) if !details.links.is_empty() => details.links.as_slice(),
            _ => &own,
        };
        let links = links.iter().filter(|(_, page)| !page.is_empty());
        lines.extend(links.map(|(name, page)| format!("{name} · {page}")));
        let other = BOTH[1 - p as usize].name();
        if let Some((_, why)) = self.pair(p, row) {
            lines.push(why.to_owned());
        } else if let Some(namesake) = self.namesake(p, row) {
            let by = by(namesake);
            lines.push(format!("{other} has another plugin with this name · {by}"));
        }
        list(ui, Fact::By, "By", by(plugin), &lines);
    }

    pub(super) fn removal(&self, ui: &mut Ui, setup: &Setup, open: &Open, act: &mut Option<Act>) {
        let of = |(p, read): &(Provider, Reading)| {
            let plugin = self.sides[*p as usize].find(&read.plugin.id)?;
            removable(plugin).then_some((*p, plugin))
        };
        let own: Vec<_> = open.blocks.iter().filter_map(of).collect();
        for (p, plugin) in own.iter().rev() {
            let text = if own.len() > 1 {
                format!("Remove from {}…", p.name())
            } else {
                "Remove…".into()
            };
            let text = RichText::new(text).color(colors().red);
            let button = ui.add_enabled(self.ready(*p, setup), Button::new(text));
            let name = format!("Remove {} from {}…", plugin.title(), p.name());
            art::field_name(&button, &name);
            if button.clicked() {
                *act = Some(ask(ui, &button, Question::one(Change::Remove, *p, plugin)));
            }
        }
    }
}

/// Where the files come from in short, and the page of that place.
fn place(plugin: &Plugin) -> (String, Option<String>) {
    let page = match &plugin.source {
        crate::plugins::Source::Git { url, .. } => url.starts_with("https://").then(|| url.clone()),
        _ => None,
    };
    let from = plugin.source.repository();
    (from.unwrap_or_else(|| plugin.source.describe()), page)
}

/// The first part of a commit is enough to tell it from another.
fn short(version: &str) -> &str {
    if version.len() >= 12 && version.chars().all(|c| c.is_ascii_hexdigit()) {
        &version[..7]
    } else {
        version
    }
}

/// What a line of facts does when it is selected.
enum End<'a> {
    Nothing,
    /// It is on its way.
    Busy,
    /// Whether its list is open.
    List(bool),
    Page(&'a str),
}

/// One short fact. Returns whether it was selected.
fn fact(ui: &mut Ui, name: &str, value: &str, end: End) -> bool {
    let c = colors();
    let first = first(ui);
    let (sense, kind) = match end {
        End::Nothing | End::Busy => (Sense::hover(), egui::WidgetType::Label),
        End::List(_) => (Sense::click(), egui::WidgetType::Button),
        End::Page(_) => (Sense::click(), egui::WidgetType::Link),
    };
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), sense);
    let said = format!("{name} · {value}");
    resp.widget_info(|| egui::WidgetInfo::labeled(kind, resp.enabled(), &said));
    if resp.gained_focus() {
        resp.scroll_to_me(None);
    }
    if let End::List(open) = end {
        ui.ctx()
            .accesskit_node_builder(resp.id, |node| node.set_expanded(open));
    }
    if ui.is_rect_visible(r) {
        if sense.senses_click() {
            choice_background(ui, r, &resp, false, Color32::TRANSPARENT);
        }
        let p = ui.painter();
        if !first {
            p.hline(r.x_range(), r.top(), Stroke::new(1_f32, c.edge));
        }
        let font = FontId::proportional(13.);
        let at = r.with_min_x(r.left() + 12.);
        chrome::line(
            p,
            at.with_max_x(r.left() + NAMES),
            name,
            font.clone(),
            c.muted,
        );
        let at = r.with_min_x(r.left() + NAMES).with_max_x(r.right() - 34.);
        chrome::line(p, at, value, font, c.fg);
        let icon = match end {
            End::Nothing | End::Busy => None,
            End::List(true) => Some(Icon::Down),
            End::List(false) => Some(Icon::Right),
            End::Page(_) => Some(Icon::Globe),
        };
        if let Some(icon) = icon {
            icon.draw(p, r.right_center() - vec2(17., 0.), 13., c.muted);
        } else if matches!(end, End::Busy) {
            let at = r.right_center() - vec2(17., 0.);
            dots::late(p, resp.id, at, dots::SIZE, Sign::Load);
        }
    }
    match end {
        End::Nothing | End::Busy => false,
        End::List(_) => resp
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked(),
        End::Page(page) => resp
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(page)
            .clicked(),
    }
}

/// Every name, by kind.
fn parts(details: &Details) -> Vec<String> {
    let parts = details.parts.iter().filter(|part| part.count > 0);
    let line = |part: &crate::plugins::Part| {
        let mut names = part.names.clone();
        if part.count > names.len() {
            names.push(format!("{} more", part.count - names.len()));
        }
        format!("{} · {}", part.kind, names.join(", "))
    };
    parts.map(line).collect()
}

/// Such as `1 command, 2 permissions`.
fn runs(permissions: &[String]) -> String {
    let hooks = permissions.iter().filter(|line| does(line) == "Runs");
    let hooks = hooks.count();
    let mut text = vec![];
    if hooks > 0 {
        text.push(model::count(hooks, "command"));
    }
    if permissions.len() > hooks {
        text.push(model::count(permissions.len() - hooks, "permission"));
    }
    text.join(", ")
}
