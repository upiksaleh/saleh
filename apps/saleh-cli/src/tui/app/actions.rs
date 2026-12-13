use crossterm::event::KeyCode;
use saleh_reader::EditionKind;

use crate::bookmarks::OpenedEdition;
use crate::editions::EditionSource;
use crate::profile::StoreResult;
use crate::tui::commands::{CommandId, Handler};
use crate::tui::hit::{Focus, Layer};
use crate::tui::sections::{
    Page,
    quran::{Reading, source_details},
    saved::Saved,
    settings::Editions,
};
use crate::tui::surahs;
use crate::tui::theme::Builtin;
use crate::tui::ui::{
    dialog::{Dialog, InputKind},
    list::ListCursor,
};

use super::{App, Effect};

impl App {
    pub(super) fn dispatch(&mut self, id: CommandId) -> Effect {
        let command = id.definition();
        if !command.is_active(&self.command_context()) {
            return Effect::None;
        }
        self.remember_reading();
        let result = match command.handler {
            Handler::Command(execute) => {
                self.prepare_command(id);
                execute(self)
            }
            Handler::Control(execute) => execute(self),
        };
        match result {
            Ok(effect) => effect,
            Err(error) => self.error(error),
        }
    }

    fn prepare_command(&mut self, id: CommandId) {
        self.pointer.cancel();
        self.toast = None;
        if matches!(self.dialogs.last().map(|d| &d.content),
            Some(Dialog::Text(text)) if text.recovery == Some(id))
        {
            self.close_dialog();
        }
    }

    pub(in crate::tui) fn back(&mut self) -> StoreResult<Effect> {
        if !self.dialogs.is_empty() {
            self.close_dialog();
        } else if matches!(&self.current().content, Page::Listen(_)) {
            self.back_from_listen()?;
            self.refresh_home_marks();
        } else if let Some(Layer {
            content: Page::Home(home),
            focus,
        }) = self.pages.last_mut()
        {
            if home.query().is_none() {
                return Ok(Effect::Quit);
            }
            *focus = home.cancel_search();
            self.invalidate_frame();
        } else {
            self.pages.pop();
            self.refresh_home_marks();
            self.invalidate_frame();
        }
        Ok(Effect::None)
    }

    /// Recordings and bookmarks change on other pages; recount them on the way back.
    fn refresh_home_marks(&mut self) {
        if let [
            Layer {
                content: Page::Home(home),
                ..
            },
        ] = self.pages.as_mut_slice()
        {
            home.refresh_marks(&self.profile);
        }
    }

    pub(in crate::tui) fn open_selection(&mut self) -> StoreResult<Effect> {
        if let Some(dialog) = self.dialogs.last() {
            match &dialog.content {
                Dialog::Input(_) => self.submit_input()?,
                Dialog::Editions(editions) => {
                    if let Some(choice) = editions.choices.selected() {
                        self.choose_edition(
                            choice.as_ref().map(|e| e.installation_id),
                            editions.translations_only,
                        )?;
                    }
                }
                Dialog::Ayahs { cursor, .. } => {
                    if let Some(ayah) = cursor.selected().map(|idx| idx as u16 + 1) {
                        self.close_dialog();
                        if let Page::Reading(reading) = self.page_mut() {
                            reading.set_ayah(ayah);
                        }
                    }
                }
                Dialog::Palette(_) => return self.choose_palette_item(),
                _ => (),
            }
            return Ok(Effect::None);
        }
        match &self.current().content {
            Page::Home(home) => {
                if let Some(surah) = home.selected() {
                    let reading = Reading::open(&self.library, surah)?;
                    if let Some(Layer {
                        content: Page::Home(home),
                        focus,
                    }) = self.pages.last_mut()
                    {
                        if home.query().is_some() {
                            *focus = home.finish_search(surah);
                        }
                    }
                    self.push_reading(reading);
                    self.invalidate_frame();
                }
            }
            Page::Bookmarks(rows) => {
                if let Some((name, _)) = rows.selected() {
                    let reading = Reading::open_bookmark(&self.bookmarks, name)?;
                    self.push_reading(reading);
                    self.invalidate_frame();
                }
            }
            Page::Listen(_) => self.browser_action(CommandId::OpenSelection)?,
            Page::Settings(settings) => {
                if let Some(id) = settings.selected_setting() {
                    self.change_setting(id)?;
                }
            }
            Page::Reading(_) => (),
        }
        Ok(Effect::None)
    }

    pub(in crate::tui) fn go_to_library(&mut self) {
        if !self.busy() {
            self.pages.truncate(1);
            self.invalidate_frame();
        }
    }

    pub(in crate::tui) fn show_bookmarks(&mut self) -> StoreResult<()> {
        if self.busy() || matches!(&self.current().content, Page::Bookmarks(_)) {
            return Ok(());
        }
        let items = self.bookmarks.list()?;
        if let Some(index) = self
            .pages
            .iter()
            .rposition(|p| matches!(p.content, Page::Bookmarks(_)))
        {
            self.pages.truncate(index + 1);
            if let Page::Bookmarks(rows) = self.page_mut() {
                let selected = rows.selected().map(|(name, _)| name);
                let index = items.iter().position(|(name, _)| Some(name) == selected);
                *rows = Saved::new(items, index);
            }
        } else {
            self.pages
                .push(Layer::new(Page::Bookmarks(Saved::new(items, None))));
        }
        self.invalidate_frame();
        Ok(())
    }

    pub(in crate::tui) fn refresh_home(&mut self) -> StoreResult<()> {
        if let Some(Layer {
            content: Page::Home(home),
            ..
        }) = self.pages.first_mut()
        {
            home.refresh(&self.library, &self.profile)?;
        }
        Ok(())
    }

    fn choose_edition(&mut self, id: Option<i64>, translations_only: bool) -> StoreResult<()> {
        let selected = if let Some(id) = id {
            Some(self.library.select(id)?)
        } else {
            self.library.clear_translation()?;
            None
        };
        if translations_only {
            let translation = selected
                .map(|edition| {
                    OpenedEdition::open(EditionSource::Installed(edition), EditionKind::Translation)
                })
                .transpose()?;
            if let Page::Reading(reading) = self.page_mut() {
                reading.translation = translation;
                reading.translation_error = None;
            }
        }
        self.refresh_home()?;
        self.close_dialog();
        self.refresh_settings();
        Ok(())
    }

    pub(in crate::tui) fn resume_reading(&mut self) -> StoreResult<()> {
        let Some(last) = self.bookmarks.last_read()? else {
            return Ok(());
        };
        let reading = Reading::open_last(&last, &self.library)?;
        self.push_reading(reading);
        self.invalidate_frame();
        Ok(())
    }

    pub(in crate::tui) fn filter_library(&mut self) {
        let focus = self.requested_focus();
        if let Page::Home(home) = self.page_mut() {
            home.start_search(focus);
            self.set_focus(Focus::Input);
            self.invalidate_frame();
        }
    }

    pub(in crate::tui) fn choose_edition_dialog(&mut self, translations: bool) -> StoreResult<()> {
        self.open_dialog(Dialog::Editions(Editions::load(
            &self.library,
            translations,
        )?));
        Ok(())
    }

    pub(in crate::tui) fn ayahs_dialog(&mut self) {
        if let Page::Reading(reading) = &self.current().content {
            let cursor = ListCursor::new(Some(usize::from(reading.ayah - 1)));
            self.open_dialog(Dialog::Ayahs {
                cursor,
                total: reading.total(),
            });
        }
    }

    pub(in crate::tui) fn move_ayah(&mut self, direction: KeyCode) {
        if let Page::Reading(reading) = self.page_mut() {
            reading.move_ayah(direction);
        }
    }

    pub(in crate::tui) fn reading_sources(&mut self) {
        if let Page::Reading(reading) = &self.current().content {
            self.text_dialog("sources", source_details(&self.messages, reading), None);
        }
    }

    pub(in crate::tui) fn copy_ayah(&mut self) -> Effect {
        let Page::Reading(reading) = &self.current().content else {
            return Effect::None;
        };
        let text = reading.verse().text().to_owned();
        self.notify(self.messages.text("copy-sent").into_owned());
        Effect::Copy(text)
    }

    pub(in crate::tui) fn toggle_playback(&mut self) -> StoreResult<()> {
        match &mut self.playback {
            Some(player) => player.pause(!player.paused)?,
            None => self.resume_playback()?,
        }
        Ok(())
    }

    pub(in crate::tui) fn toggle_ascii_icons(&mut self) {
        self.ascii_icons = !self.ascii_icons;
        let key = if self.ascii_icons {
            "icons-ascii"
        } else {
            "icons-unicode"
        };
        self.notify(self.messages.text(key).into_owned());
        self.invalidate_frame();
        let ascii = self.ascii_icons;
        self.remember(|preferences| preferences.ascii_icons = Some(ascii));
    }

    pub(in crate::tui) fn next_theme(&mut self) {
        let next = Builtin::ALL
            .iter()
            .position(|builtin| builtin.name() == self.theme.name())
            .map_or(0, |index| (index + 1) % Builtin::ALL.len());
        let builtin = Builtin::ALL[next];
        self.theme = builtin.theme();
        self.invalidate_frame();
        let text = self
            .messages
            .format("toast-theme", &[("name", builtin.name())]);
        self.notify(text.into_owned());
        self.remember(|preferences| preferences.theme = Some(builtin));
    }

    pub(in crate::tui) fn time_dialog(&mut self) {
        self.input_dialog(InputKind::Time(self.session));
    }

    pub(in crate::tui) fn playback_credit(&mut self) {
        if let Some(p) = &self.playback {
            self.text_dialog(
                "audio-source",
                format!(
                    "{} · {}\n{}\n{}",
                    surahs::name(p.surah),
                    p.reciter,
                    p.source,
                    p.attribution
                ),
                None,
            );
        }
    }
}
