use std::borrow::Cow;
use std::fmt::Write as _;

use ratatui::layout::Rect;
use saleh_reader::{EditionKind, Reader};

use crate::editions::{Installation, Library};
use crate::profile::StoreResult;
use crate::tui::commands::Action;
use crate::tui::hit::{Focus, RowId};
use crate::tui::messages::Messages;
use crate::tui::theme::tokens::MUTED;
use crate::tui::ui::{
    Button, Ui, button_rows,
    layout::{above, below, bottom},
    list::{Choices, ListRow},
};

pub(in crate::tui) struct Editions {
    // An empty choice clears the active translation.
    pub choices: Choices<Option<Installation>>,
    pub translations_only: bool,
}

impl Editions {
    pub fn load(library: &Library, translations_only: bool) -> StoreResult<Self> {
        let (arabic, translations): (Vec<_>, Vec<_>) = library
            .installations(false)?
            .into_iter()
            .partition(|edition| edition.kind == EditionKind::ArabicText);
        let mut choices = Vec::new();
        if !translations_only {
            choices.extend(arabic.into_iter().map(Some));
        }
        if !translations.is_empty() {
            choices.push(None);
            choices.extend(translations.into_iter().map(Some));
        }
        let selected = choices
            .iter()
            .position(|choice| choice.as_ref().is_some_and(|edition| edition.active));
        Ok(Self {
            choices: Choices::new(choices, selected),
            translations_only,
        })
    }

    pub fn render(&mut self, ui: &mut Ui<'_, '_, '_>, area: Rect) {
        let m = ui.messages;
        let mut buttons = vec![];
        if let Some(choice) = self.choices.selected() {
            buttons.push(Button::new(Action::Primary, m.text("action-select")).primary());
            if choice.is_some() {
                buttons.push(Button::new(Action::Details, m.text("action-details")));
            }
        }
        buttons.push(Button::new(Action::Back, m.text("action-close")));
        let action_height = button_rows(area.width, &buttons);
        let list = above(area, action_height);
        ui.panel_title(list, &m.text("installed"), Focus::List, true);
        let list = below(list, 1);
        if self.choices.rows.is_empty() {
            let key = if self.translations_only {
                "no-translations"
            } else {
                "no-editions"
            };
            ui.paragraph(list, &m.text(key), MUTED);
        } else {
            let rows = &self.choices.rows;
            ui.list(
                list,
                &mut self.choices.cursor,
                rows.len(),
                true,
                |index| match &rows[index] {
                    Some(e) => {
                        let state = if !e.has_files() {
                            m.text("reinstall")
                        } else if e.active {
                            m.text("active")
                        } else {
                            kind_name(m, e.kind)
                        };
                        let citation = short_citation(m, &e.edition_id, &e.revision);
                        ListRow::new(
                            RowId::Edition(Some(e.installation_id)),
                            format!(
                                "#{} {} · {}",
                                e.installation_id,
                                citation,
                                e.language.to_uppercase()
                            ),
                        )
                        .hint(state)
                    }
                    None => ListRow::new(RowId::Edition(None), m.text("arabic-only")),
                },
            );
        }
        ui.buttons(bottom(area, action_height), &buttons);
    }
}

pub(in crate::tui) fn kind_name(messages: &Messages, kind: EditionKind) -> Cow<'_, str> {
    messages.text(match kind {
        EditionKind::ArabicText => "arabic",
        EditionKind::Translation => "translation",
    })
}

pub(in crate::tui) fn short_citation(messages: &Messages, id: &str, rev: &str) -> String {
    messages
        .format("short-citation", &[("edition", id), ("revision", rev)])
        .into_owned()
}

pub(in crate::tui) fn edition_details(messages: &Messages, edition: &Installation) -> String {
    let coverage = messages.format(
        "edition-coverage",
        &[
            ("first", &edition.first_surah.to_string()),
            ("last", &edition.last_surah.to_string()),
        ],
    );
    let mut details = format!(
        "#{} · {} ({})\n{coverage}\n{}\n",
        edition.installation_id,
        kind_name(messages, edition.kind),
        edition.language,
        edition.directory.display(),
    );
    match edition.open() {
        Ok(reader) => details.push_str(&reader_details(messages, &reader)),
        Err(error) => {
            let _ = write!(details, "{}\n{error}", messages.text("reinstall"));
        }
    }
    details
}

pub(in crate::tui) fn reader_details(messages: &Messages, reader: &Reader) -> String {
    let edition = reader.edition();
    let citation = messages.format(
        "edition-citation",
        &[
            ("provider", &edition.provider),
            ("edition", &edition.id),
            ("revision", &edition.revision),
        ],
    );
    let attribution = &edition.attribution;
    let mut details = format!("{} · {citation}\n", kind_name(messages, reader.kind()));
    if let Some(translator) = reader.translator() {
        let _ = writeln!(
            details,
            "{}",
            messages.format("translator", &[("name", translator)])
        );
    }
    let _ = write!(
        details,
        "{}\n{}\n{}\n{}",
        attribution.publisher, attribution.source_url, attribution.license_url, attribution.notice
    );
    details
}
