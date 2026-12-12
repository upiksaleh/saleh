use ratatui::layout::Rect;

use super::app::{Dialog, InputKind, PlayerView, time_label};
use super::interaction::{Action, Focus, RowId};
use super::player;
use super::reading::{kind_name, short_citation};
use super::widgets::{
    ACCENT, Button, ListRow, MUTED, Ui, above, below, bottom, button_rows, centered, inset_x, top,
};

pub(super) fn draw(
    ui: &mut Ui<'_, '_, '_>,
    shell: Rect,
    dialog: &mut Dialog,
    player: Option<&PlayerView>,
    free_reading: bool,
) {
    let m = ui.messages;
    let (title, height, width) = match dialog {
        Dialog::Menu => ("menu", 7, 30),
        Dialog::ReaderActions => ("actions", 9, 42),
        Dialog::Editions(editions) => {
            let title = if editions.translations_only {
                "translations"
            } else {
                "editions"
            };
            (title, 16, 70)
        }
        Dialog::Ayahs { .. } => ("ayahs", 16, 44),
        Dialog::Text(text) => (text.title, 20, 80),
        Dialog::Input(input) => {
            let title = match input.kind {
                InputKind::Bookmark => "bookmark-name",
                InputKind::Ayah => "jump-ayah",
                InputKind::Time(_) => "time",
            };
            (title, 8, 64)
        }
        Dialog::Player => ("player", 9, 76),
    };
    let height = height.min(shell.height - 2);
    let area = centered(
        top(below(shell, (shell.height - height) / 2), height),
        width,
    );
    let area = inset_x(ui.modal(area, &m.text(title)), 1);

    match dialog {
        Dialog::Menu => menu(
            ui,
            area,
            &[
                (Action::Library, "library"),
                (Action::Listen, "listen"),
                (Action::Bookmarks, "bookmarks"),
                (Action::Quit, "action-quit"),
                (Action::Back, "action-close"),
            ],
        ),
        Dialog::ReaderActions => {
            let mut items = vec![
                (Action::Translations, "translation"),
                (Action::Bookmark, "action-bookmark"),
                (Action::Sources, "sources"),
                (Action::Copy, "action-copy"),
                (Action::Listen, "listen"),
                (Action::Back, "action-close"),
            ];
            if !free_reading {
                items.remove(0);
            }
            menu(ui, area, &items);
        }
        Dialog::Editions(editions) => {
            let mut buttons = vec![];
            if let Some(choice) = editions.choices.selected() {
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
            if editions.choices.rows.is_empty() {
                let key = if editions.translations_only {
                    "no-translations"
                } else {
                    "no-editions"
                };
                ui.paragraph(list, &m.text(key), MUTED);
            } else {
                let rows = &editions.choices.rows;
                ui.list(
                    list,
                    &mut editions.choices.cursor,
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
        Dialog::Ayahs { cursor, total } => {
            let buttons = [
                Button::new(Action::Primary, m.text("action-select")).primary(),
                Button::new(Action::Jump, m.text("number")),
                Button::new(Action::Back, m.text("action-cancel")),
            ];
            let height = button_rows(area.width, &buttons);
            let position = m.format(
                "ayah-position",
                &[
                    ("ayah", &(cursor.selected().unwrap_or(0) + 1).to_string()),
                    ("total", &total.to_string()),
                ],
            );
            ui.panel_title(area, &position, Focus::List, true);
            ui.list(
                above(below(area, 1), height),
                cursor,
                usize::from(*total),
                true,
                |index| {
                    let ayah = index as u16 + 1;
                    ListRow::new(RowId::Ayah(ayah), format!("{ayah}"))
                },
            );
            ui.buttons(bottom(area, height), &buttons);
        }
        Dialog::Text(text) => {
            let mut buttons = vec![];
            if let Some(action) = text.recovery {
                let label = if action == Action::Restart {
                    "action-from-start"
                } else {
                    "action-retry"
                };
                buttons.push(Button::new(action, m.text(label)).primary());
            }
            buttons.push(Button::new(Action::Back, m.text("action-close")));
            if text.title == "help" {
                buttons.push(Button::new(Action::Quit, m.text("action-quit")));
            }
            let height = button_rows(area.width, &buttons);
            let content = above(area, height + 1);
            let lines = ui
                .layout
                .anchored_lines(&text.body, content.width.saturating_sub(2), false)
                .into_iter()
                .map(|(offset, line)| ((0, offset), line))
                .collect();
            ui.panel_title(content, "", Focus::Text, true);
            ui.scrolled(super::widgets::after(content, 1), lines, &mut text.scroll);
            ui.buttons(bottom(area, height), &buttons);
        }
        Dialog::Input(input) => {
            let label = if matches!(input.kind, InputKind::Bookmark) {
                "action-save"
            } else {
                "action-select"
            };
            let buttons = [
                Button::new(Action::Primary, m.text(label)).primary(),
                Button::new(Action::Back, m.text("action-cancel")),
            ];
            let placeholder = match input.kind {
                InputKind::Bookmark => m.text("bookmark-name").into_owned(),
                InputKind::Ayah => m.text("number").into_owned(),
                InputKind::Time(_) => player.and_then(|p| p.info.duration).map_or_else(
                    || m.text("time-format").into_owned(),
                    |d| format!("0:00–{}", time_label(d)),
                ),
            };
            ui.input(top(below(area, 1), 1), &input.value, &placeholder);
            let height = button_rows(area.width, &buttons);
            if let Some(error) = &input.error {
                ui.paragraph(above(below(area, 2), height), error, ACCENT);
            }
            ui.buttons(bottom(area, height), &buttons);
        }
        Dialog::Player => {
            if let Some(player) = player {
                player::controls(ui, area, player);
            }
        }
    }
}

fn menu(ui: &mut Ui<'_, '_, '_>, area: Rect, items: &[(Action, &str)]) {
    let m = ui.messages;
    for (index, &(action, name)) in items.iter().enumerate() {
        ui.button(
            top(below(area, index as u16), 1),
            &Button::new(action, m.text(name)),
        );
    }
}
