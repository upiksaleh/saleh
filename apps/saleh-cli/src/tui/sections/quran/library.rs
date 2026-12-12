use crossterm::event::KeyCode;
use ratatui::layout::Rect;
use saleh_reader::{EditionKind, SurahId, VerseNumbering};

use crate::editions::{Installation, Library};
use crate::profile::StoreResult;
use crate::tui::commands::Action;
use crate::tui::hit::{Focus, RowId};
use crate::tui::messages::Messages;
use crate::tui::sections::{
    Section,
    settings::{kind_name, short_citation},
};
use crate::tui::surahs;
use crate::tui::theme::BOLD;
use crate::tui::ui::{
    Button, Ui, button_rows, edit_input,
    layout::{above, below, bottom, left_of, right_of, top},
    list::{ListCursor, ListRow},
};

pub(in crate::tui) struct Home {
    pub editions: Vec<Installation>,
    pub cursor: ListCursor,
    surahs: Vec<SurahId>,
    search: Option<Search>,
}

struct Search {
    query: String,
    original: ListCursor,
    focus: Option<Focus>,
}

impl Home {
    pub fn load(library: &Library) -> StoreResult<Self> {
        let editions = library.installations(true)?;
        let surahs = Self::coverage(&editions);
        let cursor = ListCursor::new((!surahs.is_empty()).then_some(0));
        Ok(Self {
            editions,
            cursor,
            surahs,
            search: None,
        })
    }

    pub fn refresh(&mut self, library: &Library) -> StoreResult<()> {
        let editions = library.installations(true)?;
        let coverage = Self::coverage(&editions);
        if self.surahs != coverage {
            let previous = self.selected();
            self.search = None;
            self.surahs = coverage;
            self.reselect(previous);
        }
        self.editions = editions;
        Ok(())
    }

    fn coverage(editions: &[Installation]) -> Vec<SurahId> {
        editions
            .iter()
            .find(|edition| edition.kind == EditionKind::ArabicText && edition.has_files())
            .into_iter()
            .flat_map(|arabic| arabic.first_surah..=arabic.last_surah)
            .filter_map(|number| SurahId::try_from(u16::from(number)).ok())
            .collect()
    }

    pub fn has_surahs(&self) -> bool {
        !self.surahs.is_empty()
    }

    pub fn query(&self) -> Option<&str> {
        self.search.as_ref().map(|s| s.query.as_str())
    }

    pub fn visible_surahs(&self) -> impl Iterator<Item = SurahId> + '_ {
        let query = search_key(self.query().unwrap_or_default());
        let number = query.parse::<u8>().ok();
        self.surahs.iter().copied().filter(move |surah| {
            number.map_or_else(
                || query.is_empty() || search_key(surahs::name(*surah)).contains(&query),
                |number| surah.number() == number,
            )
        })
    }

    pub fn selected(&self) -> Option<SurahId> {
        self.visible_surahs().nth(self.cursor.selected()?)
    }

    pub fn select(&mut self, id: SurahId) -> bool {
        let index = self.visible_surahs().position(|surah| surah == id);
        if index.is_some() {
            self.cursor.select(index);
        }
        index.is_some()
    }

    fn reselect(&mut self, previous: Option<SurahId>) {
        let index = self
            .visible_surahs()
            .position(|id| Some(id) == previous)
            .or_else(|| self.visible_surahs().next().map(|_| 0));
        self.cursor.select(index);
    }

    pub fn start_search(&mut self, focus: Option<Focus>) {
        if self.search.is_none() {
            self.search = Some(Search {
                query: String::new(),
                original: self.cursor.clone(),
                focus,
            });
        }
    }

    pub fn edit_search(&mut self, key: KeyCode) {
        let previous = self.selected();
        if let Some(search) = &mut self.search {
            if edit_input(&mut search.query, key) {
                self.reselect(previous);
            } else {
                self.navigate(key);
            }
        }
    }

    pub fn cancel_search(&mut self) -> Option<Focus> {
        let search = self.search.take()?;
        self.cursor = search.original;
        search.focus
    }

    pub fn finish_search(&mut self, surah: SurahId) -> Option<Focus> {
        let search = self.search.take()?;
        self.cursor = search.original;
        self.reselect(Some(surah));
        search.focus
    }

    pub fn navigate(&mut self, key: KeyCode) {
        let count = self.visible_surahs().count();
        self.cursor.navigate(count, key);
    }

    pub fn scroll(&mut self, delta: isize) {
        let count = self.visible_surahs().count();
        self.cursor.scroll(count, delta);
    }
}

fn search_key(text: &str) -> String {
    text.chars()
        .filter(|ch| ch.is_alphanumeric())
        .map(|ch| ch.to_ascii_lowercase())
        .collect()
}

impl Section for Home {
    fn title(&self) -> &'static str {
        "library"
    }

    fn shortcut(&self, key: KeyCode) -> Option<Action> {
        match key {
            KeyCode::Char('/') => Some(Action::Filter),
            KeyCode::Char('e') => Some(Action::Editions),
            KeyCode::Char('r') => Some(Action::Refresh),
            _ => None,
        }
    }

    fn render(&mut self, ui: &mut Ui<'_, '_, '_>, area: Rect, wide: bool) {
        let m = ui.messages;
        let mut actions = vec![];
        if self.selected().is_some() {
            actions.push(Button::new(Action::Primary, m.text("reading")).primary());
        }
        actions.push(Button::new(Action::ListenToSelection, m.text("listen")));
        actions.push(Button::new(Action::Editions, m.text("editions")));
        if !self.has_surahs() {
            actions.push(Button::new(Action::Refresh, m.text("action-refresh")));
            ui.paragraph(
                below(above(area, button_rows(area.width, &actions)), 1),
                &m.text("no-arabic"),
                ui.styles.base,
            );
            ui.buttons(bottom(area, button_rows(area.width, &actions)), &actions);
            return;
        }

        let (list, details) = if wide {
            let (list, details) = ui.split(area, area.width - 41);
            (list, Some(details))
        } else {
            let action_height = button_rows(area.width, &actions);
            (above(area, action_height), None)
        };

        let selected = self.selected();
        let heading = match (selected, details.is_some()) {
            (Some(id), false) => format!(
                "{} · {:03} {}",
                m.text("surahs"),
                id.number(),
                surahs::name(id)
            ),
            _ => m.text("surahs").into_owned(),
        };
        let header = top(list, 1);
        ui.panel_title(header, &heading, Focus::List, true);
        let search = top(below(list, 1), 1);
        if let Some(query) = self.query() {
            let cancel = Button::new(Action::Back, m.text("action-cancel"));
            ui.input(
                left_of(search, search.width.saturating_sub(cancel.width() + 1)),
                query,
                &m.text("search-placeholder"),
            );
            ui.button(right_of(search, cancel.width()), &cancel);
        } else {
            ui.button(
                search,
                &Button::new(Action::Filter, format!("/ {}", m.text("action-search"))),
            );
        }
        let rows: Vec<_> = self.visible_surahs().collect();
        let body = below(list, 2);
        if rows.is_empty() {
            ui.paragraph(body, &m.text("no-surahs-found"), ui.styles.muted);
        } else {
            ui.list(body, &mut self.cursor, rows.len(), true, |index| {
                let surah = rows[index];
                let row = ListRow::new(
                    RowId::Surah(surah),
                    format!("{:03}  {}", surah.number(), surahs::name(surah)),
                );
                if body.width >= 36 {
                    row.hint(ayah_count(m, surah))
                } else {
                    row
                }
            });
        }

        if let Some(details) = details {
            if let Some(id) = selected {
                ui.label(
                    details,
                    &format!("{:03}  {}", id.number(), surahs::name(id)),
                    BOLD,
                );
                ui.label(below(details, 1), &ayah_count(m, id), ui.styles.muted);
            }
            ui.buttons(
                top(below(details, 3), button_rows(details.width, &actions)),
                &actions,
            );
            let editions = below(details, 6);
            ui.label(
                editions,
                &m.text("active-editions"),
                ui.styles.accent.patch(BOLD),
            );
            let mut row = below(editions, 2);
            for edition in &self.editions {
                ui.label(row, &kind_name(m, edition.kind), BOLD);
                let citation = short_citation(m, &edition.edition_id, &edition.revision);
                ui.label(below(row, 1), &citation, ui.styles.muted);
                if !edition.has_files() {
                    ui.label(below(row, 2), &m.text("reinstall"), ui.styles.warn);
                }
                row = below(row, 4);
            }
        } else {
            ui.buttons(bottom(area, button_rows(area.width, &actions)), &actions);
        }
    }

    fn select_row(&mut self, row: &RowId) -> bool {
        match row {
            RowId::Surah(surah) => self.select(*surah),
            _ => false,
        }
    }

    fn scroll(&mut self, panel: Focus, delta: isize) {
        if panel == Focus::List {
            self.scroll(delta);
        }
    }

    fn navigate(&mut self, focus: Option<Focus>, key: KeyCode) {
        if focus == Some(Focus::List) {
            self.navigate(key);
        }
    }

    fn edit_input(&mut self, key: KeyCode) {
        self.edit_search(key);
    }
}

fn ayah_count(messages: &Messages, surah: saleh_reader::SurahId) -> String {
    let count = VerseNumbering::Kufan.verse_count(surah);
    messages
        .format("ayah-count", &[("count", &count.to_string())])
        .into_owned()
}
