//! The controls around the draft. Drawing the menu never opens a file picker.
use super::*;

impl App {
    pub(super) fn steering_control(
        &self,
        ui: &mut Ui,
        active_job: Option<&Job>,
        keys: bool,
    ) -> bool {
        let idx = self.desk.active;
        let editing = queue::edited(ui.ctx(), self.desk.session());
        let mut steer = false;
        if let Some((_, p, text)) = &self.desk.session().steering {
            inset().inner_margin(7).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(
                    label(format!("Waiting for {} to read correction…", p.name()))
                        .color(colors().accent),
                );
                ui.add(egui::Label::new(text).truncate())
                    .on_hover_text(text);
            });
        } else if keys
            && !editing
            && !self.documents.pending(self.desk.session())
            && !self.paint.saving(idx)
            && let Some(job) = active_job
            && !self.desk.session().draft.text.trim().is_empty()
        {
            let provider = job.route.provider().name();
            let target = job.steer_target(self.desk.session());
            let reason = job.steer_input(self.desk.session(), None).err();
            ui.push_id(("steer", idx, target), |ui| {
                ui.horizontal(|ui| {
                    let hint = format!(
                        "Send this text to the active {provider} turn with its current settings. \
                         No extra macro."
                    );
                    steer = ui
                        .add_enabled(target.is_some(), primary("Steer now"))
                        .on_disabled_hover_text(reason.unwrap_or_default())
                        .on_hover_text(hint)
                        .clicked();
                    let hint = reason.map_or_else(
                        || format!("Use the current {provider} turn’s settings"),
                        String::from,
                    );
                    ui.add(egui::Label::new(label(&hint)).truncate())
                        .on_hover_text(hint);
                });
            });
        }
        steer
    }
}

pub(super) struct SendState {
    pub clear_now: bool,
    pub must_wait: bool,
    pub editing: bool,
    pub saving: bool,
    pub converting: bool,
}

impl SendState {
    pub(super) fn availability(
        self,
        s: &model::Session,
        command: Command,
    ) -> (bool, std::borrow::Cow<'static, str>) {
        let Self {
            clear_now,
            must_wait,
            editing,
            saving,
            converting,
        } = self;
        if converting {
            return (false, "Wait for MarkItDown or turn it off".into());
        }
        if saving {
            return (false, "Waiting for images to finish saving".into());
        }
        if editing {
            return (false, "Finish editing the queued prompt first".into());
        }
        let local =
            clear_now || !matches!(command, Command::Prompt | Command::Compact | Command::Clear);
        if (must_wait && !local)
            || (command == Command::Clear && (s.paused || s.staged) && !clear_now)
        {
            return (
                false,
                format!("Busy · {} to queue", shortcut("Enter")).into(),
            );
        }
        let hint = if clear_now {
            "Clear context and keep the queue on hold"
        } else if local {
            "Open command"
        } else {
            "Send"
        };
        let ready = !s.draft.text.trim().is_empty() || !s.draft.images.is_empty();
        (ready, hint.into())
    }
}

pub(super) fn button(
    ui: &mut Ui,
    r: egui::Rect,
    session_id: egui::Id,
    running: Option<(Provider, bool)>,
    enabled: bool,
    hint: &str,
) -> Option<Intent> {
    let ctx = ui.ctx();
    // A turn may finish between pointer-down and pointer-up.
    // A Stop click must never send the draft (or vice versa).
    let action = if running.is_some() { "stop" } else { "send" };
    let interactive = running.map_or(enabled, |(_, stopping)| !stopping);
    let sense = if interactive {
        egui::Sense::click()
    } else {
        egui::Sense::hover()
    };
    let resp = ui.interact(r, session_id.with(action), sense);
    let place = session_id.with("action");
    let late = theme::repeated_on_another(ui, place, action, motion::dialog::PAUSE);
    let hot = interactive && (resp.hovered() || resp.has_focus());
    let fill = if interactive {
        let tint = motion::shown(ctx, resp.id.with("hover"), hot, motion::TOUCH);
        mix(colors().accent, colors().on_accent, tint * 0.12)
    } else if colors().light {
        colors().bubble
    } else {
        colors().select
    };
    let ink = if interactive {
        colors().on_accent
    } else {
        colors().faint
    };
    ui.painter().rect_filled(r, 16., fill);
    if let Some((p, stopping)) = running {
        let square = egui::Rect::from_center_size(r.center(), vec2(10., 10.));
        ui.painter().rect_filled(square, 2., ink);
        let hint = if stopping {
            "Stopping…".to_owned()
        } else {
            format!("Stop {} and its agents in this session", p.name())
        };
        (art::named_action(resp, &hint, interactive).clicked() && !stopping && !late)
            .then_some(Intent::Stop)
    } else {
        Icon::Send.draw(ui.painter(), r.center(), 17., ink);
        (art::named_action(resp, hint, interactive).clicked() && enabled && !late)
            .then_some(Intent::Send)
    }
}

pub(super) fn drop_target(ui: &mut Ui, rect: egui::Rect) {
    let area = rect.shrink2(vec2(2., 0.));
    let (c, p) = (colors(), ui.painter());
    let edge = Stroke::new(1.5_f32, c.accent);
    p.rect(
        area,
        12,
        mix(c.bar, c.accent, 0.08),
        edge,
        egui::StrokeKind::Inside,
    );
    p.text(
        area.center(),
        egui::Align2::CENTER_CENTER,
        "Drop to add to this message",
        FontId::proportional(13.5),
        c.fg,
    );
}

#[derive(Clone, Copy)]
pub(super) enum Attachment {
    File,
    Folder,
    Documents,
    Image,
    Paste,
    Commands,
}

pub(super) fn attachments(ui: &mut Ui) -> Option<Attachment> {
    use Attachment::*;
    let paperclip = Icon::Paperclip.button(ui, 30., false, "Attach files and commands");
    let mut result = None;
    egui::Popup::menu(&paperclip)
        .frame(chrome::menu_frame(ui.ctx()))
        .show(|ui| {
            ui.set_width(215.);
            ui.spacing_mut().item_spacing.y = 0.;
            for (item, icon, caption) in [
                (File, Icon::File, "Insert file path…"),
                (Folder, Icon::Folder, "Reference folder…"),
                (Documents, Icon::FileText, "Attach documents…"),
                (Image, Icon::Media, "Attach image…"),
                (Paste, Icon::Copy, "Paste image"),
                (Commands, Icon::TextQuote, "Commands"),
            ] {
                if matches!(item, Commands) {
                    chrome::menu_separator(ui);
                }
                let mut row = chrome::menu_row(ui, icon, caption, None, false);
                if matches!(item, Documents) {
                    row = row.on_hover_text(
                        "Add visible file references. Use MarkItDown to include their contents.",
                    );
                }
                if row.clicked() {
                    result = Some(item);
                    ui.close();
                }
            }
        });
    result
}

impl App {
    pub(super) fn attachment(&mut self, ctx: &Context, item: Attachment) {
        use Attachment::*;
        match item {
            File | Folder => {
                let picker = rfd::FileDialog::new().set_title("Choose inside a working folder");
                let path = if matches!(item, Folder) {
                    picker.pick_folder()
                } else {
                    picker.pick_file()
                };
                let Some(path) = path else { return };
                let s = self.desk.session_mut();
                match s.draft.mention(&path, &s.folders) {
                    Ok(()) => {
                        focus_end(ctx, self.desk.active);
                        self.changed(ctx);
                    }
                    Err(e) => self.notice = e.to_string(),
                }
            }
            Documents => {
                let paths = rfd::FileDialog::new()
                    .set_title("Attach documents")
                    .add_filter("Documents", crate::markitdown::EXTENSIONS)
                    .pick_files();
                let Some(paths) = paths else { return };
                let s = self.desk.session_mut();
                let mut changed = false;
                for path in paths {
                    match s.draft.attach_document(&path, &s.folders) {
                        Ok(()) => changed = true,
                        Err(e) => self.notice = e.to_string(),
                    }
                }
                if changed {
                    self.changed(ctx);
                }
                focus_end(ctx, self.desk.active);
            }
            Image => {
                let path = rfd::FileDialog::new()
                    .add_filter("Images", &["png", "jpg", "jpeg", "webp"])
                    .pick_file();
                if let Some(path) = path {
                    self.attach(ctx, Some(path));
                }
            }
            Paste => self.attach(ctx, None),
            Commands => self.dialog = Dialog::Help,
        }
    }
}
