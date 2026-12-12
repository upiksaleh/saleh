use std::borrow::Cow;
use std::fmt::Write as _;

use ratatui::layout::Rect;
use saleh_reader::{EditionKind, Reader};

use crate::editions::{Installation, Library};
use crate::profile::StoreResult;
use crate::tui::commands::CommandId;
use crate::tui::hit::{Focus, RowId};
use crate::tui::messages::Messages;
use crate::tui::ui::{
    Button, Ui, button_columns, button_rows,
    dialog::content_width,
    layout::{above, below, bottom},
    list::{Choices, ListRow},
    text_view::width,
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

    pub fn render(&mut self, ui: &mut Ui<'_, '_, '_>, shell: Rect) {
        let m = ui.messages;
        let (title, empty) = if self.translations_only {
            (m.text("translations"), m.text("no-translations"))
        } else {
            (m.text("editions"), m.text("no-editions"))
        };
        let heading = m.text("installed");
        let mut buttons = vec![];
        if let Some(choice) = self.choices.selected() {
            buttons.push(Button::new(CommandId::OpenSelection, m.text("action-select")).primary());
            if choice.is_some() {
                buttons.push(Button::with_title(CommandId::Details, m));
            }
        }
        buttons.push(Button::new(CommandId::Back, m.text("action-close")));
        let rows: Vec<_> = self
            .choices
            .rows
            .iter()
            .map(|edition| edition_row(m, edition.as_ref()))
            .collect();
        let list_cols = rows
            .iter()
            .map(ListRow::width)
            .max()
            .map_or(width(&empty), |cols| cols.saturating_add(1));
        let cols = content_width(
            shell,
            &title,
            button_columns(&buttons)
                .max(width(&heading) + 2)
                .max(list_cols),
        );
        let action_height = button_rows(cols, &buttons);
        let list_height = if rows.is_empty() {
            ui.layout.lines(&empty, cols, false).len()
        } else {
            rows.len()
        };
        let height = u16::try_from(list_height)
            .unwrap_or(u16::MAX)
            .saturating_add(action_height + 1);
        let area = ui.modal(shell, &title, cols, height, false);
        let list = above(area, action_height);
        ui.panel_title(list, &heading, Focus::List, true);
        let list = below(list, 1);
        if rows.is_empty() {
            ui.paragraph(list, &empty, ui.styles.muted);
        } else {
            ui.list(list, &mut self.choices.cursor, rows.len(), true, |index| {
                rows[index].clone()
            });
        }
        ui.buttons(bottom(area, action_height), &buttons);
    }
}

fn edition_row(messages: &Messages, edition: Option<&Installation>) -> ListRow {
    let Some(edition) = edition else {
        return ListRow::new(RowId::Edition(None), messages.text("arabic-only"));
    };
    let state = if !edition.has_files() {
        messages.text("reinstall")
    } else if edition.active {
        messages.text("active")
    } else {
        kind_name(messages, edition.kind)
    };
    let citation = short_citation(messages, &edition.edition_id, &edition.revision);
    ListRow::new(
        RowId::Edition(Some(edition.installation_id)),
        format!(
            "#{} {citation} · {}",
            edition.installation_id,
            edition.language.to_uppercase()
        ),
    )
    .hint(state)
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
