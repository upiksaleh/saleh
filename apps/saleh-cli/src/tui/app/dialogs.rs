use crate::profile::StoreResult;
use crate::tui::commands::CommandId;
use crate::tui::hit::{Focus, Layer};
use crate::tui::player::parse_time;
use crate::tui::sections::{Page, settings::edition_details};
use crate::tui::ui::{
    dialog::{Dialog, InputDialog, InputKind, TextDialog},
    text_view::Scroll,
};

use super::{App, Effect};

impl App {
    pub(in crate::tui) fn open_dialog(&mut self, dialog: Dialog) {
        self.dialogs.push(Layer::new(dialog));
        self.invalidate_frame();
    }

    pub(super) fn close_dialog(&mut self) {
        self.dialogs.pop();
        self.invalidate_frame();
    }

    pub(super) fn text_dialog(
        &mut self,
        title: &'static str,
        body: String,
        recovery: Option<CommandId>,
    ) {
        self.open_dialog(Dialog::Text(TextDialog {
            title,
            body,
            recovery,
            scroll: Scroll::default(),
        }));
    }

    pub(in crate::tui) fn input_dialog(&mut self, kind: InputKind) {
        self.open_dialog(Dialog::Input(InputDialog {
            kind,
            value: String::new(),
            error: None,
        }));
    }

    pub(super) fn error(&mut self, error: Box<dyn std::error::Error>) -> Effect {
        self.text_dialog("error", error.to_string(), None);
        Effect::None
    }

    pub(super) fn submit_input(&mut self) -> StoreResult<()> {
        let Some(Layer {
            content: Dialog::Input(input),
            ..
        }) = self.dialogs.last()
        else {
            return Ok(());
        };
        let value = input.value.clone();
        match input.kind {
            InputKind::Bookmark => {
                if let Page::Reading(reading) = &self.current().content {
                    let saved = self.bookmarks.save_verse(
                        &value,
                        reading.verse().reference(),
                        &reading.arabic,
                        reading.translated().map(|(edition, _)| edition),
                    );
                    match saved {
                        Ok(_) => {
                            self.close_dialog();
                            self.notice = Some(
                                self.messages
                                    .format("bookmark-saved", &[("name", &value)])
                                    .into_owned(),
                            );
                        }
                        Err(error) => self.input_error(error.to_string()),
                    }
                }
            }
            InputKind::Ayah => {
                if let Page::Reading(reading) = self.page_mut() {
                    let total = reading.total();
                    if let Some(ayah) = value
                        .trim()
                        .parse::<u16>()
                        .ok()
                        .filter(|n| (1..=total).contains(n))
                    {
                        reading.set_ayah(ayah);
                        self.close_dialog();
                        if matches!(
                            self.dialogs.last().map(|d| &d.content),
                            Some(Dialog::Ayahs { .. })
                        ) {
                            self.close_dialog();
                        }
                    } else {
                        let error = self
                            .messages
                            .format("invalid-ayah", &[("total", &total.to_string())])
                            .into_owned();
                        self.input_error(error);
                    }
                }
            }
            InputKind::Time(session) => {
                if let Some(offset) = parse_time(&value)
                    .filter(|offset| self.seek_limit().is_some_and(|d| *offset <= d))
                {
                    self.close_dialog();
                    self.seek(session, offset)?;
                } else {
                    self.input_error(self.messages.text("invalid-time").into_owned());
                }
            }
        }
        Ok(())
    }

    fn input_error(&mut self, error: String) {
        if let Some(Layer {
            content: Dialog::Input(input),
            focus,
        }) = self.dialogs.last_mut()
        {
            input.error = Some(error);
            *focus = Some(Focus::Input);
        }
    }

    pub(in crate::tui) fn details(&mut self) {
        let details = match self.dialogs.last().map(|d| &d.content) {
            Some(Dialog::Editions(editions)) => editions
                .choices
                .selected()
                .and_then(Option::as_ref)
                .map(|edition| ("details", edition_details(&self.messages, edition))),
            None => match &self.current().content {
                Page::Bookmarks(rows) => rows
                    .selected()
                    .map(|(name, b)| ("bookmarks", format!("{name}\n{b}"))),
                Page::Listen(browser) if !browser.busy() => browser
                    .details(&self.messages)
                    .map(|text| ("recording-details", text)),
                _ => None,
            },
            _ => None,
        };
        if let Some((title, body)) = details {
            self.text_dialog(title, body, None);
        }
    }

    pub(in crate::tui) fn help(&mut self) {
        if matches!(self.dialogs.last().map(|dialog| &dialog.content),
            Some(Dialog::Text(text)) if text.title == "help")
        {
            return;
        }
        let key = match &self.current().content {
            Page::Home(_) => "help-library",
            Page::Reading(_) => "help-reader",
            Page::Listen(_) => "help-listen",
            Page::Bookmarks(_) => "help-bookmarks",
        };
        let mut help = format!(
            "{}\n\n{}",
            self.messages.text("help-navigation"),
            self.messages.text(key)
        );
        if self.playback.is_some() {
            help.push_str("\n\n");
            help.push_str(&self.messages.text("help-player"));
        }
        self.text_dialog("help", help, None);
    }
}
