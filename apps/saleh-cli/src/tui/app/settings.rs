use std::path::Path;

use saleh_reader::EditionKind;

use crate::profile::StoreResult;
use crate::tui::hit::Layer;
use crate::tui::messages::{Language, Messages};
use crate::tui::palette::Mode;
use crate::tui::preferences::Preferences;
use crate::tui::queue::speed_label;
use crate::tui::sections::{
    Page,
    quran::edition_label,
    settings_page::{Entry, SettingId, SettingsPage},
};

use super::App;

impl App {
    pub(in crate::tui) fn show_settings(&mut self) {
        if self.busy() || matches!(&self.current().content, Page::Settings(_)) {
            return;
        }
        let entries = self.settings_entries();
        if let Some(index) = self
            .pages
            .iter()
            .rposition(|page| matches!(page.content, Page::Settings(_)))
        {
            self.pages.truncate(index + 1);
            if let Page::Settings(settings) = self.page_mut() {
                settings.replace(entries);
            }
        } else {
            let first = entries
                .iter()
                .position(|entry| matches!(entry, Entry::Setting { .. }));
            let settings = SettingsPage::new(entries, first);
            self.pages.push(Layer::new(Page::Settings(settings)));
        }
        self.invalidate_frame();
    }

    /// Rebuilds an open settings page after a change made anywhere in the app.
    pub(super) fn refresh_settings(&mut self) {
        if !self
            .pages
            .iter()
            .any(|page| matches!(page.content, Page::Settings(_)))
        {
            return;
        }
        let entries = self.settings_entries();
        for page in &mut self.pages {
            if let Page::Settings(settings) = &mut page.content {
                settings.replace(entries);
                break;
            }
        }
    }

    pub(super) fn change_setting(&mut self, id: SettingId) -> StoreResult<()> {
        match id {
            SettingId::Theme => self.show_palette(Mode::Themes),
            SettingId::AsciiIcons => self.toggle_ascii_icons(),
            SettingId::Navigator => self.toggle_navigator(),
            SettingId::Language => self.toggle_language(),
            SettingId::ArabicEdition => self.choose_edition_dialog(false)?,
            SettingId::Translation => self.choose_edition_dialog(true)?,
            SettingId::TextMode => self.cycle_text_mode(),
            SettingId::Speed => self.cycle_speed(),
            SettingId::Repeat => self.cycle_repeat(),
            SettingId::Listening
            | SettingId::Keys
            | SettingId::Profile
            | SettingId::Offline
            | SettingId::SettingsFile => (),
        }
        Ok(())
    }

    pub(in crate::tui) fn toggle_language(&mut self) {
        let language = match self.language {
            Language::En => Language::Id,
            Language::Id => Language::En,
        };
        self.language = language;
        self.messages = Messages::new(language);
        self.invalidate_frame();
        self.notify(self.messages.text("toast-language").into_owned());
        self.remember(|preferences| preferences.language = Some(language));
    }

    /// Saves a changed preference and shows why when the profile cannot keep it.
    pub(super) fn remember(&mut self, change: impl FnOnce(&mut Preferences)) {
        change(&mut self.preferences);
        if let Err(error) = self.preference_file.save(&self.preferences) {
            let text = self
                .messages
                .format("settings-not-saved", &[("error", &error)]);
            self.notify(text.into_owned());
        }
        self.refresh_settings();
    }

    fn settings_entries(&self) -> Vec<Entry> {
        let m = &self.messages;
        let on_off = |on: bool| {
            m.text(if on { "setting-on" } else { "setting-off" })
                .into_owned()
        };
        let editions = self.library.installations(true).unwrap_or_default();
        let edition = |kind: EditionKind| {
            editions
                .iter()
                .find(|edition| edition.kind == kind)
                .map_or_else(|| m.text("setting-none").into_owned(), edition_label)
        };
        let setting = |id, label: &str, value: String, help: &str| Entry::Setting {
            id,
            label: m.text(label).into_owned(),
            value,
            detail: None,
            help: m.text(help).into_owned(),
            warning: false,
        };
        // A file row lists a short state and shows its path, or what is wrong with it, beside the list.
        let file = |id, label: &str, path: &Path, problem: Option<&str>, help: &str| {
            let value = if problem.is_some() {
                m.text("setting-problem")
            } else if path.exists() {
                m.text("setting-in-use")
            } else {
                m.text("setting-default")
            };
            Entry::Setting {
                id,
                label: m.text(label).into_owned(),
                value: value.into_owned(),
                detail: Some(path.display().to_string()),
                warning: problem.is_some(),
                help: problem.map_or_else(|| m.text(help).into_owned(), str::to_owned),
            }
        };
        let group = |key: &str| Entry::Group(m.text(key).into_owned());
        let keys = self.profile.join("keys.toml");
        let profile = Entry::Setting {
            id: SettingId::Profile,
            label: m.text("setting-profile").into_owned(),
            value: m
                .text(if std::env::var_os("SALEH_DATA_DIR").is_some() {
                    "setting-from-env"
                } else {
                    "setting-default"
                })
                .into_owned(),
            detail: Some(self.profile.display().to_string()),
            help: m.text("setting-profile-help").into_owned(),
            warning: false,
        };
        let reciter = self.last_playback.as_ref().map_or_else(
            || m.text("setting-none").into_owned(),
            |record| record.reciter.clone(),
        );
        vec![
            group("category-appearance"),
            setting(
                SettingId::Theme,
                "setting-theme",
                self.theme.name().to_owned(),
                "setting-theme-help",
            ),
            setting(
                SettingId::AsciiIcons,
                "command-ascii-icons",
                on_off(self.ascii_icons),
                "setting-ascii-help",
            ),
            setting(
                SettingId::Navigator,
                "command-navigator",
                on_off(self.navigator),
                "setting-navigator-help",
            ),
            group("setting-group-language"),
            setting(
                SettingId::Language,
                "setting-language",
                m.text("language-name").into_owned(),
                "setting-language-help",
            ),
            group("category-read"),
            setting(
                SettingId::ArabicEdition,
                "setting-arabic",
                edition(EditionKind::ArabicText),
                "setting-arabic-help",
            ),
            setting(
                SettingId::Translation,
                "setting-translation",
                edition(EditionKind::Translation),
                "setting-translation-help",
            ),
            setting(
                SettingId::TextMode,
                "setting-text-mode",
                m.text(self.text_mode.message()).into_owned(),
                "setting-text-mode-help",
            ),
            group("listen"),
            setting(
                SettingId::Listening,
                "setting-reciter",
                reciter,
                "setting-reciter-help",
            ),
            setting(
                SettingId::Speed,
                "setting-speed",
                speed_label(self.speed, "×"),
                "setting-speed-help",
            ),
            setting(
                SettingId::Repeat,
                "setting-repeat",
                m.text(self.repeat.key()).into_owned(),
                "setting-repeat-help",
            ),
            group("setting-group-keys"),
            file(
                SettingId::Keys,
                "setting-keys",
                &keys,
                self.keymap_problem.as_deref(),
                "setting-keys-help",
            ),
            group("setting-group-data"),
            profile,
            setting(
                SettingId::Offline,
                "offline",
                on_off(self.offline),
                "setting-offline-help",
            ),
            file(
                SettingId::SettingsFile,
                "setting-file",
                self.preference_file.path(),
                self.preference_file.problem(),
                "setting-file-help",
            ),
        ]
    }
}
