//! What a page or the browser asks the user. It stands between the address and
//! the page, where a page cannot draw, and names the site that asks.
use super::*;
use crate::provider::interaction::visible;
use crate::ui::webview::{Ask, Dialog, Said};
use egui::{Align, Layout, TextEdit};

pub(super) struct Open {
    pub dialog: Dialog,
    /// What the user has typed so far.
    name: String,
    text: String,
}

/// What the user did with it.
pub(super) enum Choice {
    Say(Said),
    /// Open the system window for files.
    Files,
    /// No, and no more messages from this page.
    Never,
}

impl Open {
    pub(super) fn new(dialog: Dialog) -> Self {
        let text = match &dialog.ask {
            Ask::Prompt { default } => default.clone(),
            _ => String::new(),
        };
        Self {
            dialog,
            name: String::new(),
            text,
        }
    }

    /// A page can ask for a password in a message as well. What is typed there
    /// counts as one.
    pub(super) fn secret(&self) -> bool {
        matches!(&self.dialog.ask, Ask::Prompt { .. }) && names_password(&self.dialog.text)
    }

    pub(super) fn site(&self) -> String {
        match browser::site(&self.dialog.from) {
            site if site.is_empty() || site == "null" => "An embedded frame".into(),
            site => site,
        }
    }

    fn title(&self) -> String {
        let site = self.site();
        match &self.dialog.ask {
            Ask::Alert => format!("{site} says"),
            Ask::Confirm | Ask::Prompt { .. } => format!("{site} asks"),
            Ask::Leave => format!("Leave {site}?"),
            Ask::SignIn { .. } => format!("{site} wants you to sign in"),
            Ask::Files { many, folders, .. } => match (many, folders) {
                (_, true) => format!("{site} asks for a folder"),
                (true, _) => format!("{site} asks for files"),
                _ => format!("{site} asks for a file"),
            },
            Ask::Permission(what) => format!("{site} wants to {what}"),
        }
    }

    /// What initd adds, and whether it is a warning.
    fn note(&self) -> Option<(&'static str, bool)> {
        Some(match &self.dialog.ask {
            Ask::Leave => ("What you entered on this page may not be saved.", false),
            Ask::SignIn { secure: false, .. } => (
                "Not encrypted. Others on the way can read your password.",
                true,
            ),
            Ask::SignIn { again: true, .. } => {
                ("That name or password was not right. Try again.", true)
            }
            Ask::SignIn { .. } => ("Agents lose access to this site when you sign in.", false),
            Ask::Files { by_user: false, .. } => {
                ("Only a file that you choose is given to the site.", false)
            }
            Ask::Prompt { .. } if self.secret() => (
                "Agents lose access to this site when you enter a password.",
                false,
            ),
            _ => return None,
        })
    }

    fn buttons(&self) -> (Option<&'static str>, &'static str) {
        match &self.dialog.ask {
            Ask::Alert => (None, "OK"),
            Ask::Confirm | Ask::Prompt { .. } => (Some("Cancel"), "OK"),
            Ask::Leave => (Some("Stay"), "Leave"),
            Ask::SignIn { .. } => (Some("Cancel"), "Sign in"),
            Ask::Files { .. } => (Some("Cancel"), "Choose file…"),
            Ask::Permission(_) => (Some("Block"), "Allow once"),
        }
    }

    /// The answer that the main button gives.
    fn yes(&mut self) -> Choice {
        Choice::Say(match &self.dialog.ask {
            Ask::Files { .. } => return Choice::Files,
            Ask::Prompt { .. } => Said::Text(std::mem::take(&mut self.text)),
            Ask::SignIn { .. } => Said::SignIn {
                name: std::mem::take(&mut self.name),
                password: std::mem::take(&mut self.text),
            },
            _ => Said::Yes,
        })
    }

    pub(super) fn show(&mut self, ui: &mut Ui) -> Option<Choice> {
        let c = colors();
        let id = egui::Id::new(("page dialog", self.dialog.id));
        let mut choice = None;
        let frame = Frame::new()
            .inner_margin(egui::Margin::symmetric(12, 10))
            .corner_radius(10.)
            .fill(c.select);
        frame.show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing = vec2(6., 6.);
            ui.add(egui::Label::new(RichText::new(self.title()).family(bold())).wrap());
            // A page cannot hide anything in its text from the user.
            let said = visible(self.dialog.text.trim(), &['\n', '\t']);
            if !said.is_empty() {
                ScrollArea::vertical()
                    .id_salt(id.with("text"))
                    .max_height(110.)
                    .show(ui, |ui| {
                        ui.add(egui::Label::new(said).wrap().selectable(true))
                    });
            }
            if let Some((note, warn)) = self.note() {
                let ink = if warn { c.warn } else { c.muted };
                ui.add(egui::Label::new(label(note).color(ink)).wrap());
            }
            let mut enter = false;
            let mut field = |ui: &mut Ui, text: &mut String, name: &str, secret: bool| {
                let edit = TextEdit::singleline(text)
                    .id(id.with(name))
                    .password(secret)
                    .hint_text(if name == "Answer" { "" } else { name })
                    .desired_width(f32::INFINITY);
                let edit = ui.add(edit);
                art::field_name(&edit, name);
                enter |= edit.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            };
            match self.dialog.ask {
                Ask::Prompt { .. } => {
                    let secret = self.secret();
                    field(ui, &mut self.text, "Answer", secret);
                }
                Ask::SignIn { .. } => {
                    field(ui, &mut self.name, "Name", false);
                    field(ui, &mut self.text, "Password", true);
                }
                _ => {}
            }
            let (no, yes) = self.buttons();
            let more = self.dialog.again && self.dialog.ask.is_message();
            ui.horizontal_wrapped(|ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.add(primary(yes)).clicked() || enter {
                        choice = Some(self.yes());
                    }
                    if no.is_some_and(|no| ui.button(no).clicked()) {
                        choice = Some(Choice::Say(Said::No));
                    }
                    if more && ui.button("No more dialogs from this page").clicked() {
                        choice = Some(Choice::Never);
                    }
                });
            });
        });
        ui.add_space(4.);
        choice
    }
}

/// The words that also mark a field as one for a password in watch.js.
const PASSWORD: [&str; 18] = [
    "passw",
    "passcode",
    "pwd",
    "kennwort",
    "salasana",
    "lösenord",
    "adgangskode",
    "wachtwoord",
    "contrase",
    "mot de passe",
    "senha",
    "hasło",
    "пароль",
    "密码",
    "密碼",
    "パスワード",
    "비밀번호",
    "passphrase",
];

pub(super) fn names_password(text: &str) -> bool {
    let text = text.to_lowercase();
    PASSWORD.iter().any(|word| text.contains(word)) || text.trim() == "pass"
}

#[test]
fn a_message_that_asks_for_a_password_uses_the_words_of_the_watch_script() {
    let script = include_str!("../webview/watch.js");
    let named = script
        .lines()
        .find_map(|line| line.trim().strip_prefix("const named = /^pass$|"))
        .and_then(|line| line.strip_suffix("/i;"))
        .expect("the words in watch.js");
    for word in named.split('|') {
        assert!(PASSWORD.contains(&word), "{word}");
    }
    for text in ["Your PASSWORD?", "Anna salasana", "pass", "Passphrase:"] {
        assert!(names_password(text), "{text}");
    }
    for text in ["Your name", "Which compass?", ""] {
        assert!(!names_password(text), "{text}");
    }
}
