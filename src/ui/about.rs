use super::*;

const GITHUB: &str = "https://github.com/YlitaloJuha/initd";

/// Every text that has to come with the app.
const LICENSES: [(&str, &str, &str); 6] = [
    ("initd", "MIT", include_str!("../../LICENSE")),
    (
        "JetBrains Mono",
        "Font",
        include_str!("../../assets/fonts/OFL.txt"),
    ),
    ("Inter", "Font", include_str!("../../licenses/Inter.txt")),
    ("Lucide", "Icons", include_str!("../../licenses/Lucide.txt")),
    (
        "Noto Emoji",
        "Font",
        include_str!("../../licenses/NotoEmoji.txt"),
    ),
    (
        "EasyList and EasyPrivacy",
        "Ads and trackers",
        include_str!("../../licenses/EasyList.txt"),
    ),
];

pub(super) fn show(app: &mut App, ui: &mut Ui, ctx: &Context) {
    ui.spacing_mut().item_spacing.y = 0.;
    ui.horizontal(|ui| {
        mascot::welcome(ui, "about initd");
        ui.vertical(|ui| {
            ui.add_space(26.);
            ui.label(title("initd").size(24.));
            ui.add_space(4.);
            ui.label(label(concat!("Version ", env!("CARGO_PKG_VERSION"))));
        });
    });
    ui.add_space(preferences::GAP);
    rows::boxed(ui, |ui| {
        app.initd_updates(ui, ctx);
        let daily = &mut app.desk.news.app.daily;
        let daily = rows::line("Check daily")
            .about("Contacts GitHub while initd is open")
            .switch(ui, daily)
            .on_hover_text("Downloads are manual.");
        if daily.changed() {
            app.changed(ctx);
        }
    });
    ui.add_space(preferences::GAP);
    rows::boxed(ui, |ui| {
        rows::line("GitHub")
            .open(ui, rows::End::Web(GITHUB), |_| {})
            .0
            .on_hover_text("Repository access may be required");
        let (licenses, ()) = rows::line("Licenses").open(ui, rows::End::Page, |_| {});
        if licenses.clicked() {
            app.open_page(settings::Page::Licenses, rows::from_key(ui, &licenses), ctx);
        }
    });
    ui.add_space(preferences::GAP);
    ui.label(label("© 2026 Juha Ylitalo"));
}

/// The page with every license, each closed until it is selected.
pub(super) fn licenses(ui: &mut Ui) {
    ui.add(
        egui::Label::new(label(
            "Third-party components retain their own copyrights and licenses.",
        ))
        .wrap(),
    );
    ui.add_space(preferences::GAP);
    rows::boxed(ui, |ui| {
        for (name, about, text) in LICENSES {
            rows::part(ui, name, |ui| {
                let id = ui.id().with("open");
                let open = ui.data(|d| d.get_temp::<bool>(id)).unwrap_or_default();
                let row = rows::line(name).about(about);
                if row.open(ui, rows::End::List(open), |_| {}).0.clicked() {
                    ui.data_mut(|d| d.insert_temp(id, !open));
                }
                if open {
                    rows::contents(ui, &[text.to_owned()], rows::PAD, false);
                }
            });
        }
    });
    ui.add_space(preferences::GAP);
    rows::boxed(ui, notice_links);
    ui.add_space(8.);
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
        rows::line(name).open(ui, rows::End::Web(url.as_str()), |_| {});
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
    let page = format!("{GITHUB}/blob/main/licenses/THIRD-PARTY.txt");
    rows::line("Third-party licenses").open(ui, rows::End::Web(&page), |_| {});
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

    /// One line of the same height in every state, so that nothing moves during a check.
    fn initd_updates(&mut self, ui: &mut Ui, ctx: &Context) {
        let state = &self.desk.news.app;
        let release = state.available().map(|v| v.to_string());
        let out = release.as_ref().map(|v| format!("{v} is out"));
        let failed = self.initd_check_failed && !self.checking_initd;
        let about = match out {
            _ if self.checking_initd => "Checking GitHub…".into(),
            Some(out) if failed => format!("Check failed · {out}"),
            None if failed => "Couldn’t check GitHub. Try again later.".into(),
            Some(out) => out,
            None if state.latest.is_some() => "No newer version at the last check".into(),
            None => String::new(),
        };
        let row = rows::line("Updates").about(&about).warn(failed);
        let (_, check) = row.show(ui, |ui| {
            let button = egui::Button::new("Check for updates");
            let check = ui.add_enabled(!self.checking_initd, button).clicked();
            if let Some(v) = &release {
                let page = format!("{GITHUB}/releases/tag/v{v}");
                let view = ui.button("View release").on_hover_text(&page);
                if view.clicked() {
                    ui.ctx().open_url(egui::OpenUrl::new_tab(page));
                }
            }
            if self.checking_initd {
                dots::show(ui, Sign::Load);
            }
            check
        });
        if check {
            self.check_initd(ctx);
        }
    }
}
