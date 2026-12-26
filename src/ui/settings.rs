//! What opens over the settings from one of their lines. The page of a plugin is in `plugins`.
use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Page {
    /// With its list of models open or not.
    Provider(Provider, bool),
    /// Of one provider when they were opened from its page, and then back to it.
    Notes(Option<Provider>),
    /// The rules and the suggestions for the folders and the model of the chat.
    Rules,
    Suggestions,
    /// How learning works.
    Learning,
    Licenses,
}

impl Page {
    pub fn home(self) -> Dialog {
        match self {
            Self::Provider(..) | Self::Notes(_) => Dialog::Setup,
            Self::Rules | Self::Suggestions | Self::Learning => Dialog::Learning,
            Self::Licenses => Dialog::About,
        }
    }

    /// Without what is open on it, as that is still the same page.
    fn closed(self) -> Self {
        match self {
            Self::Provider(p, _) => Self::Provider(p, false),
            page => page,
        }
    }

    fn name(self) -> String {
        match self {
            Self::Provider(p, _) => p.name().into(),
            Self::Notes(None) => "Release notes".into(),
            Self::Rules => "Project rules".into(),
            Self::Suggestions => "Suggest rules".into(),
            Self::Learning => "How learning works".into(),
            Self::Licenses => "Licenses".into(),
            Self::Notes(Some(p)) => format!("{} release notes", p.name()),
        }
    }
}

impl App {
    pub(super) fn page_open(&self) -> bool {
        self.plugins.opened() || self.page.is_some()
    }

    /// `back` is the line that it came from, for someone who uses the keyboard.
    pub(super) fn open_page(&mut self, page: Page, back: Option<egui::Id>, ctx: &Context) {
        self.page = Some(page);
        self.sheet.open(ctx, back);
    }

    /// Whether the settings are there in full, to take a picture of them.
    pub(super) fn settings_shown(&self, ctx: &Context) -> bool {
        let area = egui::AreaState::load(ctx, egui::Id::new(("dialog", "Settings")));
        let since = area.and_then(|area| area.last_became_visible_at);
        let wait = if motion::on(ctx) { motion::SHOW } else { 0. };
        let shown = since.is_some_and(|since| ctx.input(|i| i.time) - since > f64::from(wait));
        if !shown {
            ctx.request_repaint();
        }
        shown
    }

    pub(super) fn leave_page(&mut self, ctx: &Context) {
        if self.plugins.opened() {
            return self.close_plugin(ctx);
        }
        if let Some(Page::Notes(Some(p))) = self.page {
            self.page = Some(Page::Provider(p, false));
            self.sheet.turn(ctx, true);
            return;
        }
        self.page = None;
        self.sheet.close(ctx);
    }

    pub(super) fn page_over(&mut self, ui: &mut Ui, ctx: &Context, bounds: egui::Rect) {
        if self.plugins.opened() {
            return self.plugin_page(ui, ctx, bounds);
        }
        let Some(page) = self.page else { return };
        // The body can use all of the rest.
        let mut sheet = std::mem::take(&mut self.sheet);
        let done = sheet.show(ui, bounds, &page.name(), |ui| {
            ui.spacing_mut().item_spacing = egui::vec2(8., 0.);
            ScrollArea::vertical()
                .id_salt(("settings page", std::mem::discriminant(&page)))
                .auto_shrink([false, false])
                .show(ui, |ui| match page {
                    Page::Provider(p, models) => self.provider_page(ui, ctx, p, models),
                    Page::Notes(p) => self.release_notes(ui, ctx, p),
                    Page::Rules => self.learning_page(ui, ctx, false),
                    Page::Suggestions => self.learning_page(ui, ctx, true),
                    Page::Learning => self.learning_help(ui),
                    Page::Licenses => about::licenses(ui),
                });
        });
        self.sheet = sheet;
        if done {
            self.leave_page(ctx);
        } else if self.page.map(Page::closed) != Some(page.closed()) {
            self.sheet.turn(ctx, false);
        }
    }
}
