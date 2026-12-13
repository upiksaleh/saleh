use crossterm::event::KeyCode;
use ratatui::layout::Rect;

use crate::tui::commands::{CommandId, Keep};
use crate::tui::hit::{Focus, RowId};
use crate::tui::messages::Messages;
use crate::tui::palette::Item;
use crate::tui::sections::Section;
use crate::tui::surahs;
use crate::tui::theme::BOLD;
use crate::tui::ui::{
    Button, Ui, button_rows, edit_input,
    layout::{above, after, below, bottom, left_of, top},
    list::{Choices, ListRow},
    text_view::width,
};
use ratatui::style::Style;

use super::{
    Browser,
    screen::{Screen, recording_status},
    shelf::CatalogRow,
};

impl Section for Browser {
    fn title(&self) -> &'static str {
        self.screen().title()
    }

    fn palette_items(&self, items: &mut Vec<Item>, messages: &Messages) {
        let mut seen = HashSet::new();
        if let Some(Screen::Installed(recordings)) =
            self.screens.first().map(|layer| &layer.content)
        {
            for recording in recordings.rows.iter().filter(|row| row.available) {
                items.push(Item::recording(recording));
                if seen.insert(&recording.reciter) {
                    items.push(Item::local_reciter(&recording.reciter, messages));
                }
            }
        }
        if let Some(reciters) = self
            .screens
            .iter()
            .rev()
            .find_map(|layer| match &layer.content {
                Screen::Reciters(rows) => Some(&rows.rows),
                _ => None,
            })
        {
            items.extend(
                reciters
                    .iter()
                    .map(|reciter| Item::catalog_reciter(&reciter.name, &reciter.code)),
            );
        }
    }

    fn preferred_focus(&self) -> Focus {
        if matches!(self.screen(), Screen::Search(_)) {
            Focus::Input
        } else {
            Focus::List
        }
    }

    fn render(&mut self, ui: &mut Ui<'_, '_, '_>, area: Rect, _wide: bool) {
        let m = ui.messages;
        let busy = self.busy();
        let area = self.tabs(ui, area);

        let status = self.status.as_deref();
        let status_height = if status.is_some() && busy {
            2
        } else {
            u16::from(status.is_some())
        };
        if let Some(status) = status {
            ui.paragraph(bottom(area, status_height), status, ui.styles.accent);
        }
        let area = above(area, status_height);

        let screen = self.screen();
        let search = matches!(screen, Screen::Search(_));
        let local = matches!(screen, Screen::Installed(_));
        let (list, panel) = if !search && area.width >= PANEL_MIN_COLS {
            let (list, panel) = ui.split(area, area.width / 2 - 1);
            (list, Some(panel))
        } else {
            (area, None)
        };

        // Without a side panel, the catalog keeps its buttons under the list.
        let mut list = list;
        if panel.is_none() && !local {
            let actions = self.actions(m, false);
            let height = button_rows(list.width, &actions);
            ui.buttons(bottom(list, height), &actions);
            list = above(list, height + 1);
        }
        if let Some(panel) = panel {
            self.panel(ui, panel);
        }

        // Local and Queue are tabs of their own, so their lists need no title.
        if local || matches!(screen, Screen::Queue(_)) {
            ui.focus_area(list, Focus::List);
        } else {
            let title = match screen {
                Screen::Surahs { code, .. } => format!("{} · {code}", m.text(screen.title())),
                Screen::Sections { shelf, .. } | Screen::Entries { shelf, .. } => {
                    format!("{} · {}", m.text(screen.title()), shelf.title())
                }
                Screen::Collection { shelf, entry, .. } => format!(
                    "{} · {}",
                    m.text(screen.title()),
                    shelf
                        .entry(entry)
                        .map(|e| e.title(shelf.language))
                        .unwrap_or_default()
                ),
                Screen::Tracks { shelf, entry, .. } => format!(
                    "{} · {}",
                    m.text(screen.title()),
                    shelf
                        .entry(entry)
                        .map(|e| e.title(shelf.language))
                        .unwrap_or_default()
                ),
                _ => m.text(screen.title()).into_owned(),
            };
            if search {
                ui.label(list, &title, BOLD);
            } else {
                ui.panel_title(list, &title, Focus::List, !busy);
            }
            list = below(list, 1);
            if panel.is_none() && !search {
                if let Some(selected) = self
                    .pending_label()
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned)
                    .or_else(|| screen.selection())
                {
                    ui.label(list, &selected, ui.styles.muted);
                    list = below(list, 1);
                }
            }
        }

        let offline = self.offline;
        let playing = self.now_playing.clone();
        let playing_queued = self.playing_queued;
        match self.screen_mut() {
            Screen::Search(query) => {
                ui.paragraph(top(list, 2), &m.text("audio-search"), ui.styles.muted);
                let field = top(below(list, 2), 1);
                if busy {
                    ui.label(field, query, ui.styles.base);
                } else {
                    ui.input(field, query, &m.text("action-find"));
                }
            }
            Screen::Installed(rows) if rows.rows.is_empty() => {
                let mut label = m.text("audio-empty").into_owned();
                if offline {
                    label.push('\n');
                    label.push_str(&m.text("audio-offline"));
                }
                ui.paragraph(list, &label, ui.styles.muted);
            }
            Screen::Installed(rows) => {
                let len = rows.rows.len();
                let enabled = !busy;
                ui.list_with(
                    list,
                    &mut rows.cursor,
                    len,
                    enabled,
                    |ui, row, index, selected| {
                        let r = &rows.rows[index];
                        let now = playing.as_ref().is_some_and(|(surah, reciter)| {
                            *surah == r.surah && *reciter == r.reciter
                        });
                        let (marker, marker_style) = if now {
                            (ui.styles.icons.play, ui.styles.ok)
                        } else if selected {
                            (ui.styles.icons.cursor, ui.styles.accent)
                        } else {
                            (" ", Style::new())
                        };
                        let installation =
                            r.installation.map_or(String::new(), |id| format!("#{id} "));
                        let label =
                            format!("{installation}{} · {}", surahs::name(r.surah), r.reciter);
                        let (state, state_style) = if r.available {
                            ("audio-local", ui.styles.muted)
                        } else {
                            ("missing", ui.styles.warn)
                        };
                        let (label_style, state_style) = if selected {
                            (ui.styles.selected, ui.styles.selected)
                        } else {
                            (Style::new(), state_style)
                        };
                        ui.label(
                            top(row, 1),
                            marker,
                            marker_style.patch(
                                label_style
                                    .bg
                                    .map_or(Style::new(), |bg| Style::new().bg(bg)),
                            ),
                        );
                        ui.paired(
                            after(row, 3),
                            &label,
                            &m.text(state),
                            label_style,
                            state_style,
                        );
                        Some(RowId::Recording(r.surah, r.installation, r.digest.clone()))
                    },
                );
            }
            Screen::Queue(rows) if rows.rows.is_empty() => {
                ui.paragraph(list, &m.text("queue-empty"), ui.styles.muted);
            }
            Screen::Queue(rows) => {
                let len = rows.rows.len();
                ui.list_with(
                    list,
                    &mut rows.cursor,
                    len,
                    !busy,
                    |ui, row, index, selected| {
                        let track = &rows.rows[index];
                        let number = format!("{}.", index + 1);
                        let (marker, marker_style) = if playing_queued == Some(index) {
                            (ui.styles.icons.play, ui.styles.ok)
                        } else {
                            (number.as_str(), ui.styles.muted)
                        };
                        let (state, state_style) = if track.streaming() {
                            ("audio-stream", ui.styles.warn)
                        } else {
                            ("audio-local", ui.styles.ok)
                        };
                        let (label_style, state_style, marker_style) = if selected {
                            (ui.styles.selected, ui.styles.selected, ui.styles.selected)
                        } else {
                            (Style::new(), state_style, marker_style)
                        };
                        ui.label(top(row, 1), marker, marker_style);
                        ui.paired(
                            after(row, QUEUE_NUMBER_COLS),
                            &track.label(),
                            &m.text(state),
                            label_style,
                            state_style,
                        );
                        Some(RowId::Queued(index))
                    },
                );
            }
            Screen::Reciters(rows) => draw_choices(ui, list, rows, !busy, |r| {
                ListRow::new(RowId::Reciter(r.code.clone()), &r.name).hint(&r.code)
            }),
            Screen::Sets(rows) => draw_choices(ui, list, rows, !busy, |r| {
                ListRow::new(RowId::Set(r.code.clone()), &r.code).hint(format!(
                    "{} · {}",
                    r.style,
                    r.riwayahs.join(", ")
                ))
            }),
            Screen::Surahs { choices, .. } | Screen::Tracks { choices, .. } => {
                draw_choices(ui, list, choices, !busy, |&id| {
                    ListRow::new(
                        RowId::Surah(id),
                        format!("{:03}  {}", id.number(), surahs::name(id)),
                    )
                });
            }
            Screen::Catalogs(rows) => draw_choices(ui, list, rows, !busy, |row| match row {
                CatalogRow::Catalog(item) => {
                    ListRow::new(RowId::Catalog(Some(item.id.clone())), &item.title)
                        .hint(item.hint(m))
                        .minor()
                }
                CatalogRow::Search => {
                    let row = ListRow::new(RowId::Catalog(None), m.text("catalog-search"));
                    if offline {
                        row.hint(m.text("catalog-online-only")).minor()
                    } else {
                        row
                    }
                }
            }),
            Screen::Sections { choices, .. } => draw_choices(ui, list, choices, !busy, |r| {
                ListRow::new(RowId::CatalogSection(r.id.clone()), &r.title)
                    .hint(r.count.to_string())
            }),
            Screen::Entries { shelf, choices, .. }
                if choices.rows.is_empty()
                    && shelf.opened.record.kind == crate::catalogs::store::Kind::Mine =>
            {
                ui.paragraph(list, &m.text("mine-empty"), ui.styles.muted);
            }
            Screen::Entries { choices, .. } => draw_choices(ui, list, choices, !busy, |r| {
                ListRow::new(RowId::Entry(r.id.clone()), &r.title)
                    .hint(m.text(r.kind))
                    .minor()
            }),
            Screen::Collection { choices, .. } => draw_choices(ui, list, choices, !busy, |item| {
                let row = ListRow::new(RowId::Item(item.position), &item.title);
                if item.missing {
                    row.hint(m.text("collection-unavailable")).minor()
                } else {
                    row.hint(item.surah_hint())
                }
            }),
        }
    }

    fn select_row(&mut self, row: &RowId) -> bool {
        !self.busy() && self.screen_mut().select(row)
    }

    fn scroll(&mut self, panel: Focus, delta: isize) {
        if panel == Focus::List {
            self.screen_mut().scroll(delta);
        }
    }

    fn navigate(&mut self, focus: Option<Focus>, key: KeyCode) {
        if focus == Some(Focus::List) && !self.busy() {
            self.screen_mut().navigate(key);
        }
    }

    fn edit_input(&mut self, key: KeyCode) {
        if !self.busy() {
            if let Screen::Search(query) = self.screen_mut() {
                edit_input(query, key);
            }
        }
    }
}

/// Room for the play marker or a two-digit queue number.
const QUEUE_NUMBER_COLS: u16 = 4;

/// The side panel appears from an 80-column terminal, as in the library.
const PANEL_MIN_COLS: u16 = 76;

impl Browser {
    /// Draws the Lokal, Katalog and Antrean tabs and returns the area under them.
    fn tabs(&self, ui: &mut Ui<'_, '_, '_>, area: Rect) -> Rect {
        let m = ui.messages;
        let local = matches!(self.screen(), Screen::Installed(_));
        let queue = matches!(self.screen(), Screen::Queue(_));
        let queue_label = m
            .format("tab-queue", &[("count", &self.queue_len().to_string())])
            .into_owned();
        let mut row = top(area, 1);
        for (id, text, chosen) in [
            (
                CommandId::LocalRecordings,
                m.text("tab-local").into_owned(),
                local,
            ),
            (
                CommandId::Catalog,
                m.text("tab-catalog").into_owned(),
                !local && !queue,
            ),
            (CommandId::Queue, queue_label, queue),
        ] {
            let label = format!(" {text} ");
            let cols = width(&label);
            let cell = top(left_of(row, cols), 1);
            if chosen {
                ui.label(cell, &label, ui.styles.selected.patch(BOLD));
            } else if self.busy() {
                ui.label(cell, &label, ui.styles.muted);
            } else {
                ui.chip(cell, id, &label, ui.styles.raised);
            }
            row = after(row, cols + 2);
        }
        below(area, 2)
    }

    /// The buttons for the selection, and Back inside the catalog.
    fn actions<'a>(&self, m: &'a Messages, panel: bool) -> Vec<Button<'a>> {
        let screen = self.screen();
        let busy = self.busy();
        let mut actions = vec![];
        if !busy && screen.has_selection() {
            actions.push(
                Button::new(CommandId::OpenSelection, m.text(screen.primary_label())).primary(),
            );
            match screen {
                Screen::Installed(_) => actions.push(Button::with_title(CommandId::Restart, m)),
                Screen::Surahs { .. } => actions.push(Button::with_title(CommandId::Download, m)),
                _ => (),
            }
            if matches!(screen, Screen::Queue(_)) {
                actions.push(Button::with_title(CommandId::Dequeue, m));
            } else if self.playable() {
                actions.push(Button::with_title(CommandId::Enqueue, m));
            }
            match self.keep() {
                Keep::Save => actions.push(Button::with_title(CommandId::SaveToMine, m)),
                Keep::Remove => actions.push(Button::with_title(CommandId::RemoveFromMine, m)),
                Keep::Nothing => (),
            }
            if !panel
                && screen.primary_label() != "action-details"
                && !matches!(
                    screen,
                    Screen::Search(_) | Screen::Installed(_) | Screen::Queue(_)
                )
            {
                actions.push(Button::with_title(CommandId::Details, m));
            }
        }
        if !matches!(screen, Screen::Installed(_) | Screen::Queue(_))
            && (!busy || self.downloading())
        {
            actions.push(Button::with_title(CommandId::Back, m));
        }
        actions
    }

    fn panel(&self, ui: &mut Ui<'_, '_, '_>, area: Rect) {
        let m = ui.messages;
        let line = |y: u16| Rect::new(area.x, area.y + y, area.width, u16::from(y < area.height));
        let mut y = 0;
        if let Screen::Installed(rows) = self.screen() {
            let Some(r) = rows.selected() else {
                return;
            };
            ui.label(line(0), surahs::name(r.surah), BOLD);
            ui.label(line(1), &r.reciter, Style::new());
            ui.label(line(2), &r.code, ui.styles.muted);
            let (state, style) = match recording_status(r) {
                "active-local" => (m.text("offline-ready"), ui.styles.ok),
                "installed" => (m.text("installed"), Style::new()),
                other => (m.text(other), ui.styles.warn),
            };
            let label = m.text("status");
            ui.label(line(4), &label, ui.styles.muted);
            ui.label(after(line(4), STATUS_COLS), &state, style);
            y = 6;
        } else if let Some(details) = self.details(m) {
            let lines = ui.layout.lines(&details, area.width, false).len();
            ui.paragraph(
                top(area, area.height.saturating_sub(1)),
                &details,
                ui.styles.muted,
            );
            y = u16::try_from(lines).unwrap_or(u16::MAX).saturating_add(1);
        }
        if y >= area.height {
            return;
        }
        let actions: Vec<_> = self
            .actions(m, true)
            .into_iter()
            .map(|button| {
                if button.action == CommandId::OpenSelection {
                    button.key(ui.shortcut(CommandId::OpenSelection))
                } else {
                    button
                }
            })
            .collect();
        let height = button_rows(area.width, &actions);
        ui.buttons(
            Rect::new(area.x, area.y + y, area.width, height.min(area.height - y)),
            &actions,
        );
        y += height + 1;
        if matches!(self.screen(), Screen::Installed(_)) && y < area.height {
            ui.paragraph(
                Rect::new(area.x, area.y + y, area.width, area.height - y),
                &m.text("listen-actions-note"),
                ui.styles.muted,
            );
        }
    }
}

const STATUS_COLS: u16 = 10;

fn draw_choices<T>(
    ui: &mut Ui<'_, '_, '_>,
    area: Rect,
    choices: &mut Choices<T>,
    enabled: bool,
    row: impl Fn(&T) -> ListRow,
) {
    if choices.rows.is_empty() {
        ui.paragraph(area, &ui.messages.text("audio-no-matches"), ui.styles.muted);
    } else {
        ui.list(
            area,
            &mut choices.cursor,
            choices.rows.len(),
            enabled,
            |index| row(&choices.rows[index]),
        );
    }
}
use std::collections::HashSet;
