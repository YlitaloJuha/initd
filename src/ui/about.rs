use super::*;

const GITHUB: &str = "https://github.com/YlitaloJuha/initd";

pub(super) fn show(app: &mut App, ui: &mut Ui, ctx: &Context) {
    ui.horizontal(|ui| {
        mascot::welcome(ui, "about initd");
        ui.vertical(|ui| {
            ui.add_space(10.);
            ui.horizontal_wrapped(|ui| {
                ui.label(title("initd").size(24.));
                ui.label(label(concat!("Version ", env!("CARGO_PKG_VERSION"))));
            });
            ui.label("© 2026 Juha Ylitalo");
            ui.hyperlink_to("initd on GitHub", GITHUB)
                .on_hover_text("Repository access may be required");
        });
    });
    ui.add_space(6.);
    card().show(ui, |ui| {
        ui.set_width(ui.available_width());
        app.initd_settings(ui, ctx);
    });
    #[cfg(target_os = "macos")]
    {
        ui.add_space(4.);
        let key = egui::Id::new("web data removal status");
        let status = ui.ctx().data(|d| d.get_temp::<String>(key));
        ui.horizontal(|ui| {
            if ui
                .add_enabled(
                    status.as_deref() != Some("Clearing…"),
                    egui::Button::new("Clear browser data…"),
                )
                .clicked()
                && let Some(forget) = ask_to_clear()
            {
                let ctx = ui.ctx().clone();
                ctx.data_mut(|d| d.insert_temp(key, "Clearing…".to_owned()));
                if let Err(e) = crate::store::Store::path().and_then(|dir| {
                    webview::clear_website_data(&dir.join(webview::PROFILE), move || {
                        // Only now are the sign-ins gone that the closed sites protect.
                        let message = match if forget {
                            crate::shared::forget()
                        } else {
                            Ok(())
                        } {
                            Ok(()) => "Browser data cleared".to_owned(),
                            Err(e) => format!("Browser data cleared. {e:#}"),
                        };
                        ctx.data_mut(|d| d.insert_temp(key, message));
                        ctx.request_repaint();
                    })
                }) {
                    ui.ctx().data_mut(|d| {
                        d.insert_temp(key, format!("Could not clear website data: {e}"))
                    });
                }
            }
            if let Some(message) = status {
                ui.add(egui::Label::new(&message).truncate())
                    .on_hover_text(message);
            }
        });
    }
    ui.spacing_mut().item_spacing.y = 4.;
    ui.add_space(4.);
    ui.separator();
    ui.label(title("Licenses and notices"));
    ui.label(label(
        "Third-party components retain their own copyrights and licenses.",
    ));
    ui.collapsing("initd code · MIT license", |ui| {
        ui.label(include_str!("../../LICENSE"));
    });
    notice_links(ui);
    for (name, text) in [
        (
            "JetBrains Mono license",
            include_str!("../../assets/fonts/OFL.txt"),
        ),
        ("Inter license", include_str!("../../licenses/Inter.txt")),
        (
            "Lucide icon licenses",
            include_str!("../../licenses/Lucide.txt"),
        ),
        (
            "EasyList and EasyPrivacy license",
            include_str!("../../licenses/EasyList.txt"),
        ),
    ] {
        ui.collapsing(name, |ui| {
            ui.add(egui::Label::new(label(text)).wrap().selectable(true));
        });
    }
}

/// Whether to clear the browser data, and with it the sites closed to agents.
#[cfg(target_os = "macos")]
fn ask_to_clear() -> Option<bool> {
    use rfd::{MessageButtons, MessageDialogResult as Answer};
    const DATA: &str = "Clear browser data";
    const BOTH: &str = "Clear data and closed sites";
    let mut text = "Close all browser tabs first. This permanently removes cookies and website data from initd’s browser and signs you out of sites. Your projects and chat history stay on disk.".to_owned();
    let buttons = if crate::shared::remembered() {
        text += "\n\nSome sites are closed to agents because you entered a password there. You can clear that list too. Agents may then ask to use these sites again.";
        MessageButtons::YesNoCancelCustom(DATA.into(), BOTH.into(), "Cancel".into())
    } else {
        MessageButtons::YesNo
    };
    let answer = rfd::MessageDialog::new()
        .set_title("Clear initd browser data?")
        .set_description(text)
        .set_buttons(buttons)
        .show();
    match answer {
        Answer::Yes => Some(false),
        Answer::Custom(chosen) if chosen == DATA => Some(false),
        Answer::Custom(chosen) if chosen == BOTH => Some(true),
        _ => None,
    }
}

// Resolve the files shipped with this exact build, independent of the working directory.
#[cfg(any(windows, target_os = "macos"))]
fn notice_links(ui: &mut Ui) {
    static LINKS: std::sync::LazyLock<Vec<(&str, url::Url)>> = std::sync::LazyLock::new(|| {
        let Ok(exe) = std::env::current_exe() else {
            return Vec::new();
        };
        [
            ("Third-party licenses", "THIRD-PARTY.txt"),
            ("Rust standard library notices", "COPYRIGHT-library.html"),
        ]
        .into_iter()
        .filter_map(|(name, file)| Some((name, notice_url(&exe, file)?)))
        .collect()
    });
    for (name, url) in LINKS.iter() {
        ui.hyperlink_to(*name, url.as_str());
    }
}

#[cfg(any(windows, target_os = "macos"))]
fn notice_url(exe: &Path, file: &str) -> Option<url::Url> {
    #[cfg(target_os = "macos")]
    let path = exe.parent()?.parent()?.join("Resources").join(file);
    #[cfg(windows)]
    let path = exe.parent()?.join(file);
    #[cfg(debug_assertions)]
    let path = if path.is_file() {
        path
    } else {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("licenses")
            .join(file)
    };
    if !path.is_file() {
        return None;
    }
    url::Url::from_file_path(path).ok()
}

#[cfg(not(any(windows, target_os = "macos")))]
fn notice_links(ui: &mut Ui) {
    ui.hyperlink_to(
        "Third-party licenses",
        format!("{GITHUB}/blob/main/licenses/THIRD-PARTY.txt"),
    );
}

#[cfg(all(test, any(windows, target_os = "macos")))]
#[test]
fn notice_links_use_the_installed_copies() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path().join("initd #1");
    #[cfg(target_os = "macos")]
    let (exe, resources) = (
        root.join("Contents/MacOS/initd"),
        root.join("Contents/Resources"),
    );
    #[cfg(windows)]
    let (exe, resources) = (root.join("initd.exe"), root);
    std::fs::create_dir_all(&resources)?;
    for file in ["THIRD-PARTY.txt", "COPYRIGHT-library.html"] {
        let path = resources.join(file);
        std::fs::write(&path, "credits")?;
        assert_eq!(
            notice_url(&exe, file).unwrap().to_file_path().unwrap(),
            path
        );
    }
    assert!(notice_url(&exe, "missing.txt").is_none());
    Ok(())
}

impl App {
    pub(super) fn check_initd(&mut self, ctx: &Context) {
        if self.checking_initd {
            return;
        }
        self.checking_initd = true;
        self.initd_check_failed = false;
        self.desk.news.app.checked = Some(jiff::Timestamp::now().as_second());
        self.changed(ctx);
        self.background(ctx, || {
            Message::InitdVersion(news::app_update::fetch().ok())
        });
    }

    fn initd_settings(&mut self, ui: &mut Ui, ctx: &Context) {
        if preferences::setting_switch(ui, &mut self.desk.news.app.daily, "Check for initd updates")
            .changed()
        {
            self.changed(ctx);
        }
        ui.label(label(
            "Automatic checks contact GitHub once a day while initd is open. Downloads are manual.",
        ));
        ui.add_space(4.);
        // A result replaces the idle status in the same row. Keep the action and
        // everything below it still during a check, even with a cached release.
        let stacked = ui.available_width() < 450.;
        ui.horizontal(|ui| {
            if ui
                .add_enabled(
                    !self.checking_initd,
                    egui::Button::new("Check for updates now"),
                )
                .clicked()
            {
                self.check_initd(ctx);
            }
            if !stacked {
                self.update_status(ui);
            }
        });
        if stacked {
            ui.horizontal(|ui| self.update_status(ui));
        }
    }

    fn update_status(&self, ui: &mut Ui) {
        ui.set_min_height(ui.spacing().interact_size.y.max(18.));
        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
        let state = &self.desk.news.app;
        let release = state.available();
        if self.checking_initd {
            ui.spinner();
            ui.label(label(if release.is_some() {
                "Checking…"
            } else {
                "Checking GitHub…"
            }));
        } else if self.initd_check_failed {
            ui.colored_label(
                colors().warn,
                if release.is_some() {
                    "Check failed"
                } else {
                    "Couldn’t check GitHub. Try again later."
                },
            );
        } else if release.is_none() && state.latest.is_some() {
            ui.label(label("No newer version found at the last check."));
        }
        if let Some(v) = release {
            let text = if self.checking_initd || self.initd_check_failed {
                format!("View initd {v}")
            } else {
                format!("initd {v} is available · View release")
            };
            ui.hyperlink_to(text, format!("{GITHUB}/releases/tag/v{v}"));
        }
    }
}
