use crossterm::event::KeyCode;
use saleh_reader::EditionKind;

use crate::bookmarks::OpenedEdition;
use crate::editions::EditionSource;
use crate::profile::StoreResult;
use crate::tui::commands::Action;
use crate::tui::hit::{Focus, Layer};
use crate::tui::sections::{
    Page,
    quran::{Reading, source_details},
    saved::Saved,
    settings::Editions,
};
use crate::tui::surahs;
use crate::tui::ui::{
    dialog::{Dialog, InputKind},
    list::ListCursor,
};

use super::{App, Effect};

impl App {
    pub(super) fn dispatch(&mut self, action: Action) -> Effect {
        self.pointer.cancel();
        self.notice = None;
        match self.activate(action) {
            Ok(effect) => effect,
            Err(error) => self.error(error),
        }
    }

    fn activate(&mut self, action: Action) -> StoreResult<Effect> {
        if matches!(
            self.dialogs.last().map(|d| &d.content),
            Some(Dialog::Menu | Dialog::ReaderActions)
        ) && !matches!(action, Action::Back | Action::Quit)
        {
            self.close_dialog();
        }
        if matches!(self.dialogs.last().map(|d| &d.content),
            Some(Dialog::Text(text)) if text.recovery == Some(action))
        {
            self.close_dialog();
        }
        match action {
            Action::Quit => return Ok(Effect::Quit),
            Action::Back => return self.back(),
            Action::Primary => self.primary()?,
            Action::Menu => self.open_dialog(Dialog::Menu),
            Action::ReaderActions => self.open_dialog(Dialog::ReaderActions),
            Action::Library => self.go_to_library(),
            Action::Bookmarks => self.show_bookmarks()?,
            Action::Listen | Action::ListenToSelection => self.show_listen()?,
            Action::Help => self.help(),
            Action::Filter => {
                let focus = self.requested_focus();
                if let Page::Home(home) = self.page_mut() {
                    if home.has_surahs() {
                        home.start_search(focus);
                        self.set_focus(Focus::Input);
                        self.invalidate_frame();
                    }
                }
            }
            Action::Refresh => self.refresh_home()?,
            Action::Editions => {
                self.open_dialog(Dialog::Editions(Editions::load(&self.library, false)?))
            }
            Action::Translations => {
                if self.current().content.free_reading() {
                    self.open_dialog(Dialog::Editions(Editions::load(&self.library, true)?));
                }
            }
            Action::Ayahs => {
                if let Page::Reading(reading) = &self.current().content {
                    let cursor = ListCursor::new(Some(usize::from(reading.ayah - 1)));
                    self.open_dialog(Dialog::Ayahs {
                        cursor,
                        total: reading.total(),
                    });
                }
            }
            Action::Jump if self.current().content.free_reading() => {
                self.input_dialog(InputKind::Ayah)
            }
            Action::Jump => (),
            Action::Previous | Action::Next => {
                if let Page::Reading(reading) = self.page_mut() {
                    reading.move_ayah(if action == Action::Next {
                        KeyCode::Down
                    } else {
                        KeyCode::Up
                    });
                }
            }
            Action::Bookmark => self.input_dialog(InputKind::Bookmark),
            Action::Sources => {
                if let Page::Reading(reading) = &self.current().content {
                    self.text_dialog("sources", source_details(&self.messages, reading), None);
                }
            }
            Action::Copy => {
                if let Page::Reading(reading) = &self.current().content {
                    let text = reading.verse().text().to_owned();
                    self.notice = Some(self.messages.text("copy-sent").into_owned());
                    return Ok(Effect::Copy(text));
                }
            }
            Action::Details => self.details(),
            Action::Catalog | Action::Restart | Action::Download => self.browser_action(action)?,
            Action::Player => {
                if self.playback.is_some() {
                    self.open_dialog(Dialog::Player);
                }
            }
            Action::Toggle => {
                if let Some(player) = &mut self.playback {
                    player.pause(!player.paused)?;
                }
            }
            Action::Time => {
                if self.seek_limit().is_some() {
                    self.input_dialog(InputKind::Time(self.session));
                }
            }
            Action::Credit => {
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
        Ok(Effect::None)
    }

    fn back(&mut self) -> StoreResult<Effect> {
        if !self.dialogs.is_empty() {
            self.close_dialog();
        } else if matches!(&self.current().content, Page::Listen(_)) {
            self.back_from_listen()?;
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
            self.invalidate_frame();
        }
        Ok(Effect::None)
    }

    fn primary(&mut self) -> StoreResult<()> {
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
                _ => (),
            }
            return Ok(());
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
                    self.pages
                        .push(Layer::new(Page::Reading(Box::new(reading))));
                    self.invalidate_frame();
                }
            }
            Page::Bookmarks(rows) => {
                if let Some((name, _)) = rows.selected() {
                    let reading = Reading::open_bookmark(&self.bookmarks, name)?;
                    self.pages
                        .push(Layer::new(Page::Reading(Box::new(reading))));
                    self.invalidate_frame();
                }
            }
            Page::Listen(_) => self.browser_action(Action::Primary)?,
            Page::Reading(_) => (),
        }
        Ok(())
    }

    fn go_to_library(&mut self) {
        if !self.busy() {
            self.pages.truncate(1);
            self.invalidate_frame();
        }
    }

    fn show_bookmarks(&mut self) -> StoreResult<()> {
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

    fn refresh_home(&mut self) -> StoreResult<()> {
        if let Some(Layer {
            content: Page::Home(home),
            ..
        }) = self.pages.first_mut()
        {
            home.refresh(&self.library)?;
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
        Ok(())
    }
}
