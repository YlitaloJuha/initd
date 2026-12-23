use super::*;

fn recipient(
    ui: &mut Ui,
    task: &Pending,
    p: Provider,
    has_thread: bool,
    folders: &[std::path::PathBuf],
    parts: &[(&str, &str)],
) {
    let profile = &task.order.profiles[p as usize];
    let draft = task.for_provider(p);
    card().show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            let (icon, color) = Icon::route(Route::Single(p));
            let (r, _) = ui.allocate_exact_size(egui::vec2(19., 19.), egui::Sense::hover());
            icon.draw(ui.painter(), r.center(), 18., color);
            ui.label(title(p.name()));
            if profile.freehand {
                ui.label(label("FreeHand").color(colors().accent));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if !draft.text.is_empty()
                    && Icon::Copy
                        .button(ui, 24., false, "Copy prompt text")
                        .clicked()
                {
                    ui.ctx().copy_text(draft.text.clone());
                }
            });
        });
        let name = if profile.model.is_empty() {
            "CLI default"
        } else {
            &profile.model
        };
        let context = if has_thread {
            "Resume conversation"
        } else {
            "New conversation"
        };
        ui.label(label(format!("{name}  ·  {context}")));
        if !parts.is_empty() {
            let key = ui.id().with("instruction source");
            let mut selected = ui.data(|d| d.get_temp::<Option<usize>>(key)).flatten();
            ui.horizontal_wrapped(|ui| {
                ui.label(label("Applied"));
                for (i, &(name, text)) in parts.iter().enumerate() {
                    let active = selected == Some(i);
                    if ui
                        .add(choice_button(active, name))
                        .on_hover_text(text)
                        .clicked()
                    {
                        selected = (!active).then_some(i);
                    }
                }
            });
            ui.data_mut(|d| d.insert_temp(key, selected));
            if let Some((_, text)) = selected.and_then(|i| parts.get(i)) {
                ui.add(egui::Label::new(label(*text)).wrap().selectable(true));
            }
        }
        ui.separator();
        if !parts.is_empty() {
            section(ui, "Combined message");
        }
        if draft.text.is_empty() {
            ui.label(label(if draft.images.is_empty() {
                "Type a request in the composer."
            } else {
                "Image only"
            }));
        } else {
            ui.add(egui::Label::new(draft.text).wrap().selectable(true));
        }
        for image in draft.images {
            ui.label(label(format!("Image · {}", file_name(&image))))
                .on_hover_text(image.display().to_string());
        }
        if let Some(note) = model::folder_context(folders) {
            ui.add_space(5.);
            ui.collapsing("Session folders", |ui| {
                ui.add(egui::Label::new(label(note)).wrap().selectable(true));
            });
        }
        if let Some(text) = profile.freehand_instructions() {
            ui.add_space(5.);
            ui.collapsing("FreeHand instructions", |ui| {
                ui.add(egui::Label::new(label(text)).wrap().selectable(true));
            });
        }
    });
}

impl App {
    pub(super) fn prompt_preview(&self, ui: &mut Ui) {
        let s = self.desk.session();
        if self.documents.pending(s) {
            ui.label("Finish MarkItDown conversion or turn it off before previewing.");
            return;
        }
        if model::command(&s.draft.text, s.order.route) != Command::Prompt {
            ui.label("This is a command. Enter a message to preview the outgoing prompt.");
            return;
        }
        let order = self.desk.chat_order(s);
        let task = Pending {
            draft: s.chat_draft(&order),
            order,
        };
        // Source details can expand, but the header and source buttons should
        // stay in place as the user switches between instructions.
        if !task.macros().is_empty() {
            ui.set_min_height((ui.ctx().content_rect().height() - 112.).clamp(100., 430.));
        }
        ui.add_space(6.);
        let p = task.order.primary();
        let thread = s.thread(p, task.order.freehand());
        let original = &s.order.profiles[p as usize];
        let parts = if task.macros().is_empty() {
            Vec::new()
        } else {
            let scope = if original.includes_project(&s.folders) {
                s.folders.as_slice()
            } else {
                &[]
            };
            self.desk
                .skills
                .parts(scope, p, &original.model, &original.steering)
        };
        ui.push_id(p, |ui| {
            recipient(ui, &task, p, thread.id.is_some(), &s.folders, &parts)
        });
        if let Some(guest) = task.guest() {
            let q = guest.order.primary();
            ui.separator();
            ui.push_id(q, |ui| {
                recipient(
                    ui,
                    &guest,
                    q,
                    s.thread(q, false).id.is_some(),
                    &s.folders,
                    &[],
                )
            });
            ui.label(label("Both providers receive your question. Only the first receives attachments. They can wait for each other’s reply."));
        }
        if task.draft.group.is_some() && !task.order.freehand() {
            ui.label(label(
                "Participants can search earlier chat text since the last /clear.",
            ));
        }
        ui.add_space(4.);
        ui.label(label("This is the message initd prepares, including any enabled macro. The CLI may load additional instructions."));
    }
}
