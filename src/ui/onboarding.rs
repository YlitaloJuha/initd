//! Setup lives outside the session. Hiding the dialog never loses a running
//! login, and switching chats never sends a prompt or changes its provider.
use super::*;
use provider::setup::{Event, Step};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

#[derive(Default)]
pub(super) struct Connection {
    active: Option<Attempt>,
    error: Option<String>,
    retry_models: bool,
}

struct Attempt {
    step: Step,
    stop: Arc<AtomicBool>,
    input: Option<mpsc::Sender<String>>,
    code: String,
}

impl Drop for Attempt {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
    }
}

impl Connection {
    pub fn running(&self) -> bool {
        self.active.is_some()
    }

    pub fn cancel(&self) {
        if let Some(attempt) = &self.active {
            attempt.stop.store(true, Ordering::Release);
        }
    }
}

impl Setup {
    pub(super) fn ready(&self, p: Provider) -> bool {
        let info = &self.info[p as usize];
        info.signed_in && !info.models.is_empty()
    }

    pub(super) fn needs_models(&self, p: Provider) -> bool {
        let i = p as usize;
        self.connections[i].retry_models
            || (self.info[i].signed_in && self.info[i].models.is_empty())
    }

    pub(super) fn connect_action(&self, p: Provider) -> Option<&'static str> {
        let i = p as usize;
        if self.connections[i].running() {
            Some("View setup")
        } else if self.updating[i] || self.checking[i] || self.ready(p) {
            None
        } else if self.needs_models(p) {
            Some("Load models…")
        } else {
            Some(match (p, self.info[i].exe.as_os_str().is_empty()) {
                (Provider::Claude, true) => "Set up Claude Code…",
                (Provider::Codex, true) => "Set up Codex…",
                (Provider::Claude, false) => "Sign in to Claude…",
                (Provider::Codex, false) => "Sign in to Codex…",
            })
        }
    }

    pub(super) fn progress(&mut self, p: Provider, event: Event) {
        let i = p as usize;
        if let Some(attempt) = &mut self.connections[i].active {
            match event {
                Event::Progress(step) => attempt.step = step,
                // Keep the installed version even if the user later cancels
                // sign-in. A retry should only need to log in.
                Event::Installed(info) => self.info[i] = info,
            }
        }
    }
}

impl App {
    pub(super) fn begin_setup(&mut self, p: Provider, ctx: &Context) {
        let i = p as usize;
        if self.setup.checking[i]
            || self.setup.updating[i]
            || self.provider_busy(p)
            || self.plugins.changes(p)
        {
            return;
        }
        let allow_install = self.setup.info[i].exe.as_os_str().is_empty();
        let environment = self.setup.environment.clone();
        let stop = Arc::new(AtomicBool::new(false));
        let (input, codes) = mpsc::channel();
        self.setup.connections[i] = Connection {
            active: Some(Attempt {
                step: Step::Checking,
                stop: stop.clone(),
                input: Some(input),
                code: String::new(),
            }),
            ..Default::default()
        };
        // Share the check lock with the watcher, updater and queue dispatcher.
        self.setup.checking[i] = true;
        self.notice.clear();
        let tx = self.tx.clone();
        let repaint = ctx.clone();
        self.background(ctx, move || {
            let result = environment.connect(p, allow_install, &stop, codes, |event| {
                let _ = tx.send(Message::Connecting(p, event));
                repaint.request_repaint();
            });
            Message::Connected(p, result.map_err(|e| e.to_string()))
        });
    }

    pub(super) fn set_provider(&mut self, ctx: &Context, p: Provider, info: Installation) {
        if self.desk.news.record(p, &info.version, &info.models) {
            self.changed(ctx);
        }
        self.setup.info[p as usize] = info;
    }

    pub(super) fn finish_setup(&mut self, ctx: &Context, p: Provider, result: Reply<Installation>) {
        let i = p as usize;
        let Some(attempt) = self.setup.connections[i].active.take() else {
            return;
        };
        self.setup.checking[i] = false;
        TextEdit::store_state(ctx, code_field(p), Default::default());
        let error = if attempt.stop.load(Ordering::Acquire) {
            Some("Setup cancelled. Any completed installation stays on this computer.".to_owned())
        } else {
            match result {
                Ok(info) => {
                    self.set_provider(ctx, p, info);
                    None
                }
                Err(message) => Some(message),
            }
        };
        if self.dialog != Dialog::Connect(p) && self.dialog != Dialog::Closing {
            self.notice = match &error {
                Some(e) => format!("{} setup · {e}", p.name()),
                None => format!("{} is ready. Choose it in the composer.", p.name()),
            };
        }
        self.setup.connections[i].retry_models =
            error.is_some() && matches!(attempt.step, Step::Models);
        self.setup.connections[i].error = error;
    }

    pub(super) fn connect_dialog(&mut self, ui: &mut Ui, ctx: &Context, p: Provider) {
        let i = p as usize;
        let info = &self.setup.info[i];
        let installed = !info.exe.as_os_str().is_empty();
        let (vendor, account, manual, login) = match p {
            Provider::Claude => (
                "Anthropic",
                "Claude",
                "https://code.claude.com/docs/en/setup",
                "claude auth login",
            ),
            Provider::Codex => (
                "OpenAI",
                "ChatGPT",
                "https://developers.openai.com/codex/cli/",
                "codex login",
            ),
        };
        let busy = self.provider_busy(p) || self.plugins.changes(p);
        let ready = self.setup.ready(p);
        let needs_models = self.setup.needs_models(p);
        let connection = &mut self.setup.connections[i];
        ui.add_space(5.);
        card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            let completed = match connection.active.as_ref().map(|a| &a.step) {
                Some(Step::Downloading | Step::Installing) => 0,
                Some(Step::SignIn(_) | Step::Verifying) => 1,
                Some(Step::Models) => 2,
                _ if ready => 3,
                _ if needs_models => 2,
                _ => usize::from(installed),
            };
            stages(ui, completed);
            ui.separator();
            if installed {
                let caption = if info.version.is_empty() {
                    "Installed".to_owned()
                } else {
                    format!("Installed · {}", info.version)
                };
                ui.label(label(caption)).on_hover_text(info.exe.display().to_string());
            }
            if let Some(attempt) = &mut connection.active {
                attempt.show(ui, ctx, p);
            } else if self.setup.checking[i] || self.setup.updating[i] {
                dots::line(ui, Sign::Load, "Checking the CLI…");
            } else if ready {
                ui.colored_label(colors().good, format!("Ready · {} available", model::count(info.models.len(), "model")));
                ui.label(label(if self.desk.session().folders.is_empty() {
                    "Choose a project folder in Files to start chatting."
                } else {
                    "Select this provider for your current chat. Your draft will stay in place."
                }));
            } else {
                if let Some(error) = &connection.error {
                    ui.colored_label(colors().warn, error);
                    ui.add_space(5.);
                }
                if !installed {
                    ui.label(format!("initd will download and run {vendor}’s official installer for your user account."));
                    inset().show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(label("Official installer · SHA-256 checked before running"));
                        ui.add(egui::Label::new(RichText::new(crate::provider::setup::installer_source(p,cfg!(windows))).monospace().size(12.)).wrap().selectable(true));
                    });
                    if cfg!(target_os = "macos") && p == Provider::Claude {
                        ui.label(label("Claude Code requires macOS 13 or later."));
                    }
                }
                if needs_models {
                    if connection.error.is_none() {
                        ui.label("The CLI is signed in. Load the available models to finish setup.");
                    }
                } else {
                    ui.label(format!("Sign in with {account} in your browser. The CLI keeps your credentials."));
                }
                if busy {
                    ui.colored_label(colors().warn, "Finish running tasks before starting setup.");
                }
            }
        });
        ui.add_space(7.);
        if let Some(attempt) = &connection.active {
            if !attempt.stop.load(Ordering::Acquire) && ui.button("Cancel setup").clicked() {
                connection.cancel();
            }
            return;
        }
        if self.setup.checking[i] || self.setup.updating[i] {
            return;
        }
        if ready {
            if ui.add(primary(&format!("Use {}", p.name()))).clicked() {
                self.desk.session_mut().order.route = Route::Single(p);
                self.dialog = Dialog::None;
                self.focus_prompt = true;
                self.changed(ctx);
            }
            return;
        }
        let action = if connection.error.is_some() {
            "Retry setup"
        } else if needs_models {
            "Load models"
        } else if installed {
            "Sign in"
        } else {
            "Install & sign in"
        };
        let start = ui
            .horizontal_wrapped(|ui| {
                let start = ui.add_enabled(!busy, primary(action)).clicked();
                if ui.button("Back to providers").clicked() {
                    self.dialog = Dialog::Setup;
                }
                start
            })
            .inner;
        ui.add_space(5.);
        ui.collapsing("Set up manually", |ui| {
            ui.hyperlink_to("Installation instructions", manual);
            ui.label(label(
                "Run this in your terminal, then choose Check again in Providers.",
            ));
            dialogs::copy(ui, ctx, login);
        });
        if start {
            self.begin_setup(p, ctx);
        }
    }
}

fn stages(ui: &mut Ui, completed: usize) {
    let c = colors();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.;
        for (n, stage) in ["Install", "Sign in", "Load models"]
            .into_iter()
            .enumerate()
        {
            if n > 0 {
                let (_, rule) = ui.allocate_space(egui::vec2(24., 16.));
                ui.painter().hline(
                    rule.x_range(),
                    rule.center().y,
                    Stroke::new(1_f32, c.border),
                );
            }
            let (_, rect) = ui.allocate_space(egui::Vec2::splat(18.));
            if n < completed {
                Icon::Check.draw(ui.painter(), rect.center(), 16., c.good);
            } else {
                let active = n == completed;
                let fill = if active { c.accent } else { c.surface };
                let ink = if active { c.on_accent } else { c.muted };
                ui.painter().circle_filled(rect.center(), 9., fill);
                ui.painter().text(
                    rect.center(),
                    egui::Align2::CENTER_CENTER,
                    n + 1,
                    egui::FontId::proportional(11.),
                    ink,
                );
            }
            ui.label(RichText::new(stage).size(13.).color(if n <= completed {
                c.fg
            } else {
                c.muted
            }));
        }
    });
}

fn code_field(p: Provider) -> egui::Id {
    egui::Id::new(("provider login code", p))
}

impl Attempt {
    fn show(&mut self, ui: &mut Ui, ctx: &Context, p: Provider) {
        let stopping = self.stop.load(Ordering::Acquire);
        let (sign, status) = if stopping {
            (Some(Sign::Work), "Cancelling setup…")
        } else {
            match self.step {
                Step::Checking => (Some(Sign::Load), "Checking the CLI and your account…"),
                Step::Downloading => (Some(Sign::Work), "Downloading the installer…"),
                Step::Installing => (Some(Sign::Work), "Installing the CLI…"),
                // Waits for the person.
                Step::SignIn(_) => (None, "Continue in your browser"),
                Step::Verifying => (Some(Sign::Load), "Verifying sign-in…"),
                Step::Models => (Some(Sign::Load), "Loading models…"),
            }
        };
        ui.horizontal(|ui| {
            if let Some(sign) = sign {
                dots::show(ui, sign);
            }
            ui.label(status);
        });
        if stopping {
            return;
        }
        if let Step::SignIn(link) = &self.step {
            ui.label(label(
                "The CLI keeps your credentials. Return here when you’re done. Setup continues automatically.",
            ));
            if let Some(link) = link
                && ui.button("Open sign-in page").clicked()
            {
                ctx.open_url(egui::OpenUrl::new_tab(link));
            }
            if p == Provider::Claude && self.input.is_some() {
                ui.add_space(5.);
                ui.label(label("Only if Claude shows a one-time code"));
                ui.horizontal(|ui| {
                    let field = ui.add(
                        TextEdit::singleline(&mut self.code)
                            .id(code_field(p))
                            .password(true)
                            .hint_text("Paste code")
                            .char_limit(4097),
                    );
                    art::field_name(&field, "Claude one-time code");
                    let code = self.code.trim();
                    let valid = (1..=4096).contains(&code.len())
                        && !code.contains(|c: char| c.is_whitespace() || c.is_control());
                    let send = ui.add_enabled(valid, Button::new("Submit code")).clicked()
                        || field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                    if send
                        && valid
                        && let Some(input) = self.input.take()
                    {
                        let _ = input.send(code.into());
                        self.code.clear();
                        TextEdit::store_state(ctx, code_field(p), Default::default());
                    }
                });
            }
        }
    }
}
