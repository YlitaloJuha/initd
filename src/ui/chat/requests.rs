//! Provider questions, approvals and keyboard focus while the next request arrives.
use super::*;

/// Where the keyboard is in a request. It only gets there when the user asks.
struct Keyboard {
    enter: bool,
    was_here: bool,
    here: bool,
}

impl Keyboard {
    /// Take the focus if it was asked for, outline it and keep it in view.
    fn visit(&mut self, ui: &Ui, r: &Response, area: egui::Rect) {
        if std::mem::take(&mut self.enter) {
            r.request_focus();
        }
        // Counts behind another window too, unlike has_focus.
        if ui.memory(|m| m.has_focus(r.id)) {
            self.here = true;
            let stroke = Stroke::new(2_f32, colors().accent);
            // Controls start at the edge of the column, which would cut it off.
            let mut p = ui.painter().clone();
            p.set_clip_rect(p.clip_rect().expand2(vec2(4., 0.)));
            p.rect_stroke(area.expand(2.), 6, stroke, egui::StrokeKind::Outside);
            if r.gained_focus() {
                ui.scroll_to_rect(area, None);
            }
        }
    }
}

// One line to type in. The first is the outlined area, the second the text box.
fn answer_field(ui: &mut Ui, text: &mut String, hint: &str, pad: i8) -> (egui::Rect, Response) {
    let field = Frame::new()
        .inner_margin(egui::Margin::symmetric(5, pad))
        .fill(colors().bar)
        .corner_radius(5)
        .stroke(Stroke::new(1_f32, colors().edge))
        .show(ui, |ui| {
            ui.add(
                TextEdit::singleline(text)
                    .frame(false)
                    .hint_text(hint)
                    // Enter would drop the focus.
                    .return_key(None)
                    .desired_width(f32::INFINITY),
            )
        });
    (field.response.rect, field.inner)
}

const TOLD_HINT: &str = "Only a denied request passes your text on. Clear it to allow this.";

fn provider_request(
    ui: &mut Ui,
    provider: Provider,
    request: &mut provider::interaction::Request,
    count: usize,
    max_question_height: f32,
    keyboard: &mut Keyboard,
    link: &mut Option<super::transcript::Action>,
) -> Option<provider::interaction::Reply> {
    use provider::interaction::Reply;
    let question = !request.questions.is_empty();
    let title = if question {
        "needs your answer"
    } else {
        "requests permission"
    };
    // The last number that chose an option in the frame before.
    let offered = ui.id().with("offered");
    let header = ui.horizontal_wrapped(|ui| {
        ui.colored_label(colors().warn, format!("{} {title}", provider.name()));
        if request.questions.len() > 1 {
            ui.label(label(model::count(request.questions.len(), "question")));
        }
        if count > 1 {
            ui.label(label(format!("1 of {count}")));
        }
        if let Some(last) = ui.data_mut(|d| d.remove_temp::<usize>(offered)) {
            ui.label(label(format!("1–{last} to choose")));
        }
    });
    let (min_height, max_height) = if question || request.plan.is_some() {
        // Keep the heading and actions inside the same budget as the questions.
        // The composer measures itself in a scroll area that may still be short
        // on the first frame. Let the body report its full height up to the cap.
        let spacing = ui.spacing();
        let buttons = spacing
            .interact_size
            .y
            .max(ui.text_style_height(&egui::TextStyle::Button) + 2. * spacing.button_padding.y);
        let height = (max_question_height
            - header.response.rect.height()
            - buttons
            - 2. * spacing.item_spacing.y)
            .floor()
            .max(0.);
        (height, height)
    } else {
        (64., 124.)
    };
    // Tab would stop at the scroll bar, where no outline shows.
    let bar = !ui.input(|i| i.key_pressed(Key::Tab));
    ScrollArea::vertical()
        .scroll_source(egui::scroll_area::ScrollSource {
            scroll_bar: bar,
            ..Default::default()
        })
        .auto_shrink([false, true])
        .min_scrolled_height(min_height)
        .max_height(max_height)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            if !request.detail.is_empty() {
                inset().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.add(
                        egui::Label::new(RichText::new(&request.detail).monospace())
                            .wrap()
                            .selectable(true),
                    );
                });
            }
            if let Some(plan) = &request.plan {
                super::transcript::plan(ui, plan, link);
            }
            for (i, q) in request.questions.iter_mut().enumerate() {
                ui.push_id(i, |ui| {
                    if i != 0 {
                        ui.separator();
                    }
                    ui.add(egui::Label::new(RichText::new(&q.text).strong()).wrap());
                    // Line descriptions up beside their choices when there is
                    // room. Keep long labels and narrow panes free to wrap.
                    let font = egui::TextStyle::Body.resolve(ui.style());
                    let mut column = egui::Vec2::ZERO;
                    for o in &q.options {
                        let text =
                            ui.painter()
                                .layout_no_wrap(o.label.clone(), font.clone(), colors().fg);
                        column = column.max(text.size());
                    }
                    column.x += 8.;
                    let inline = ui.available_width() >= 500.
                        && column.x <= ui.available_width() / 3.
                        && column.y <= ui.spacing().interact_size.y;
                    if inline {
                        ui.spacing_mut().item_spacing.y = 2.;
                    }
                    let mut selected = None;
                    let mut choices = vec![];
                    for (n, o) in q.options.iter().enumerate() {
                        use egui::AtomExt;
                        let describe = !o.description.is_empty() && o.description != o.label;
                        let choice = if inline && describe {
                            egui::Atoms::new((
                                o.label.as_str().atom_size(column),
                                label(&o.description).atom_shrink(true),
                            ))
                        } else {
                            egui::Atoms::new(&o.label)
                        };
                        let r = if q.multiple {
                            let mut checked = o.selected;
                            theme::checkbox(ui, &mut checked, choice)
                        } else {
                            ui.radio(o.selected, choice)
                        };
                        if r.clicked() {
                            selected = Some(n);
                        }
                        keyboard.visit(ui, &r, r.rect);
                        choices.push(r);
                        if describe && !inline {
                            ui.indent(n, |ui| {
                                ui.add(egui::Label::new(label(&o.description)).wrap());
                            });
                        }
                    }
                    // A digit from the frame of the shortcut was typed before it.
                    if keyboard.was_here && choices.iter().any(Response::has_focus) {
                        if choices.len() > 1 {
                            let last = choices.len().min(9);
                            ui.data_mut(|d| d.insert_temp(offered, last));
                        }
                        for (n, r) in choices.iter().enumerate().take(9) {
                            let key = Key::from_name(&(n + 1).to_string()).unwrap();
                            if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, key)) {
                                selected = Some(n);
                                r.request_focus();
                                r.scroll_to_me(None);
                            }
                        }
                    }
                    if let Some(n) = selected {
                        q.select(n);
                    }
                    if q.freeform {
                        let hint = if q.options.is_empty() {
                            "Your answer"
                        } else {
                            "Other answer"
                        };
                        let (area, field) = answer_field(ui, &mut q.other, hint, 5);
                        keyboard.visit(ui, &field, area);
                        if field.changed() && !q.multiple && !q.other.is_empty() {
                            for o in &mut q.options {
                                o.selected = false;
                            }
                        }
                    }
                });
            }
        });
    if let Some(covers) = &request.covers {
        // The colour marks where the provider's text starts and ends.
        let mut line = egui::text::LayoutJob::default();
        for part in [
            label("Allow for this run covers "),
            label(covers).color(colors().fg),
            label(format!(
                " until {} and its background work finish.",
                provider.name()
            )),
        ] {
            part.append_to(
                &mut line,
                ui.style(),
                Default::default(),
                egui::Align::Center,
            );
        }
        ui.add(egui::Label::new(line).wrap());
    }
    // A double-click must not also allow the request that takes its place.
    let repeated = !question && repeated(ui);
    let response = request.answer();
    // Nobody would read the reason if the request were allowed.
    let told = request.reason.as_ref().map_or("", |s| s.trim()).to_owned();
    let buttons = ui.horizontal_wrapped(|ui| {
        let no = ui.button(if question { "Skip" } else { "Deny" });
        let mut yes = ui.add_enabled(
            response.is_some() && told.is_empty(),
            primary(request.action),
        );
        if !told.is_empty() {
            yes = yes.on_disabled_hover_text(TOLD_HINT);
        }
        let run = (request.covers.is_some())
            .then(|| ui.add_enabled(told.is_empty(), Button::new("Allow for this run")));
        for button in [Some(&no), Some(&yes), run.as_ref()].into_iter().flatten() {
            keyboard.visit(ui, button, button.rect);
        }
        (no, yes, run)
    });
    let (no, yes, run) = buttons.inner;
    let (mut typing, mut pointed) = (false, false);
    if let Some(reason) = &mut request.reason {
        let hint = format!("Tell {} what to change", provider.name());
        let (area, field) = answer_field(ui, reason, &hint, 1);
        art::field_name(&field, &hint);
        keyboard.visit(ui, &field, area);
        typing = ui.memory(|m| m.has_focus(field.id));
        pointed = field.clicked() || field.is_pointer_button_down_on();
    }
    // Shift+Tab from the message box reaches the buttons that allow first, and
    // a key still down when the window comes back would press one.
    let arrived = !keyboard.was_here && !pointed || !typing && !ui.input(|i| i.focused);
    if !question && keyboard.here && arrived && !no.has_focus() {
        no.request_focus();
        return None;
    }
    if no.clicked() || typing && ui.input(|i| i.key_pressed(Key::Enter)) {
        Some(if told.is_empty() {
            Reply::Decline
        } else {
            Reply::DeclineWith(told)
        })
    } else if yes.clicked() && !repeated {
        response
    } else if run.is_some_and(|run| run.clicked()) && !repeated {
        Some(Reply::ApproveRun)
    } else {
        None
    }
}

impl App {
    pub(super) fn composer_requests(
        &mut self,
        ui: &mut Ui,
        ctx: &Context,
        max_question_height: f32,
    ) {
        let idx = self.desk.active;
        let mut enter = std::mem::take(&mut self.focus_request);
        let asked = self.asking.take();
        let mut waiting = false;
        let mut badge = hints::workspace(ctx);
        if asked.is_some() && !self.covered() {
            // A key that is still down was not pressed for this request, and
            // ⌘Enter is for the message box. egui would press a button with both.
            ctx.input_mut(|i| {
                i.events.retain(|event| match event {
                    egui::Event::Key {
                        key: Key::Enter | Key::Space,
                        repeat,
                        modifiers,
                        ..
                    } => !repeat && modifiers.is_none(),
                    egui::Event::Key { key, repeat, .. } => {
                        !repeat || key.name().parse::<u8>().is_err()
                    }
                    _ => true,
                });
            });
        }
        let mut link = None;
        for p in BOTH {
            if let Some(job) = self
                .jobs
                .get_mut(&idx)
                .filter(|j| j.route.provider() == p)
                .or_else(|| self.background_jobs.get_mut(&(idx, p)))
            {
                let requests = &mut job.sides[p as usize].requests;
                let count = requests.len();
                if let Some(request) = requests.front_mut() {
                    let this = (idx, p, request.id);
                    let mut keyboard = Keyboard {
                        enter: std::mem::take(&mut enter),
                        was_here: asked == Some(this),
                        here: false,
                    };
                    let shown = ui.push_id(("request", this), |ui| {
                        let height = max_question_height;
                        provider_request(ui, p, request, count, height, &mut keyboard, &mut link)
                    });
                    if std::mem::take(&mut badge) {
                        let at = shown.response.rect.right_top() + vec2(-10., 9.);
                        hints::badge(ctx, at, "J");
                    }
                    if let Some(answer) = shown.inner {
                        requests.pop_front().unwrap().respond(answer);
                    } else {
                        waiting |= keyboard.was_here;
                        self.asking = self.asking.or(keyboard.here.then_some(this));
                    }
                    ui.separator();
                }
            }
        }
        self.plan_link = link;
        // The next key must not answer a request that took this one's place.
        if asked.is_some() && self.asking.is_none() {
            let held = ctx.input(|i| i.key_down(Key::Enter) || i.key_down(Key::Space));
            match (waiting, self.covered()) {
                (false, true) => self.dialog_return_focus = Some(egui::Id::new(("prompt", idx))),
                (false, false) if !held => {
                    self.focus_prompt = true;
                    self.returned = Some(Instant::now());
                }
                (true, false) => {}
                _ => self.asking = asked,
            }
        }
    }
}
