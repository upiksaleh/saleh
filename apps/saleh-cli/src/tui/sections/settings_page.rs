use crossterm::event::KeyCode;
use ratatui::layout::Rect;
use ratatui::style::Style;

use crate::tui::commands::CommandId;
use crate::tui::hit::{Focus, RowId};
use crate::tui::sections::Section;
use crate::tui::theme::BOLD;
use crate::tui::ui::{
    Button, Ui, button_rows,
    layout::below,
    list::{Choices, ListRow},
    text_view::{shorten, width},
};

/// The side panel needs room for a path and two buttons.
const PANEL_MIN_COLS: u16 = 76;
/// The cursor and padding before a label, and the gap between label and value.
const LABEL_COLS: u16 = 5;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(in crate::tui) enum SettingId {
    Theme,
    AsciiIcons,
    Navigator,
    Language,
    ArabicEdition,
    Translation,
    TextMode,
    Listening,
    Speed,
    Repeat,
    Keys,
    Profile,
    Offline,
    SettingsFile,
}

impl SettingId {
    /// Settings that open a picker or change on Enter; the rest only describe the profile.
    pub fn changeable(self) -> bool {
        !matches!(
            self,
            Self::Listening | Self::Keys | Self::Profile | Self::Offline | Self::SettingsFile
        )
    }
}

pub(in crate::tui) enum Entry {
    Group(String),
    Setting {
        id: SettingId,
        label: String,
        /// The short value the list shows.
        value: String,
        /// The full value, such as a path, shown beside the list in its place.
        detail: Option<String>,
        help: String,
        warning: bool,
    },
}

/// Settings grouped as Appearance, Language, Reading, Listening, Keys, and Data.
pub(in crate::tui) type SettingsPage = Choices<Entry>;

impl SettingsPage {
    pub fn selected_setting(&self) -> Option<SettingId> {
        match self.selected()? {
            Entry::Setting { id, .. } => Some(*id),
            Entry::Group(_) => None,
        }
    }

    /// Rebuilds the rows after a change and keeps the same setting selected.
    pub fn replace(&mut self, entries: Vec<Entry>) {
        let selected = self.selected_setting();
        self.rows = entries;
        if !selected.is_some_and(|id| self.select_setting(id)) {
            self.cursor.select(self.rows.iter().position(is_setting));
        }
    }

    pub fn select_setting(&mut self, wanted: SettingId) -> bool {
        self.select(|entry| matches!(entry, Entry::Setting { id, .. } if *id == wanted))
    }

    fn step(&mut self, key: KeyCode) {
        let len = self.rows.len();
        let Some(start) = self.cursor.selected() else {
            return;
        };
        self.cursor.navigate(len, key);
        let Some(index) = self.cursor.selected() else {
            return;
        };
        if is_setting(&self.rows[index]) {
            return;
        }
        // Headings are skipped in the direction of travel; at either end the cursor turns back.
        let forward = index > start || matches!(key, KeyCode::Home);
        let next = if forward {
            (index..len).find(|&i| is_setting(&self.rows[i]))
        } else {
            (0..index).rev().find(|&i| is_setting(&self.rows[i]))
        };
        let next = next.or_else(|| {
            if forward {
                (0..index).rev().find(|&i| is_setting(&self.rows[i]))
            } else {
                (index..len).find(|&i| is_setting(&self.rows[i]))
            }
        });
        self.cursor.select(next.or(Some(start)));
    }

    fn panel(&self, ui: &mut Ui<'_, '_, '_>, area: Rect) {
        let Some(Entry::Setting {
            id,
            label,
            value,
            detail,
            help,
            warning,
        }) = self.selected()
        else {
            return;
        };
        let m = ui.messages;
        ui.label(area, label, BOLD);
        let value_style = if *warning {
            ui.styles.warn
        } else {
            Style::new()
        };
        let value = detail.as_deref().unwrap_or(value);
        let value_lines = line_count(ui, value, area.width);
        ui.paragraph(below(area, 1), value, value_style);
        let help_y = value_lines.saturating_add(2);
        let lines = line_count(ui, help, area.width);
        ui.paragraph(below(area, help_y), help, ui.styles.muted);
        if id.changeable() {
            let y = help_y.saturating_add(lines).saturating_add(1);
            let buttons = [
                Button::new(CommandId::OpenSelection, m.text("action-change"))
                    .primary()
                    .key(ui.shortcut(CommandId::OpenSelection)),
            ];
            let height = button_rows(area.width, &buttons);
            if y + height <= area.height {
                ui.buttons(Rect::new(area.x, area.y + y, area.width, height), &buttons);
            }
        }
    }
}

fn line_count(ui: &Ui<'_, '_, '_>, text: &str, width: u16) -> u16 {
    let lines = ui.layout.lines(text, width, false).len();
    u16::try_from(lines).unwrap_or(u16::MAX)
}

fn is_setting(entry: &Entry) -> bool {
    matches!(entry, Entry::Setting { .. })
}

impl Section for SettingsPage {
    fn title(&self) -> &'static str {
        "settings"
    }

    fn render(&mut self, ui: &mut Ui<'_, '_, '_>, area: Rect, _wide: bool) {
        let (list, panel) = if area.width >= PANEL_MIN_COLS {
            let (list, panel) = ui.split(area, area.width / 2 - 1);
            (list, Some(panel))
        } else {
            (area, None)
        };
        ui.panel_title(list, &ui.messages.text("settings"), Focus::List, true);
        let list = below(list, 2);
        let rows = &self.rows;
        // The label names the setting, so a long value gives way to it on narrow screens.
        let cols = list.width.saturating_sub(1);
        ui.list(
            list,
            &mut self.cursor,
            rows.len(),
            true,
            |index| match &rows[index] {
                Entry::Group(title) => ListRow::heading(title),
                Entry::Setting {
                    id, label, value, ..
                } => {
                    let room = cols.saturating_sub(width(label) + LABEL_COLS);
                    let value = if room >= 4 {
                        shorten(value, room)
                    } else {
                        "".into()
                    };
                    ListRow::new(RowId::Setting(*id), label).hint(value.into_owned())
                }
            },
        );
        if let Some(panel) = panel {
            self.panel(ui, below(panel, 2));
        }
    }

    fn select_row(&mut self, row: &RowId) -> bool {
        match row {
            RowId::Setting(id) => self.select_setting(*id),
            _ => false,
        }
    }

    fn scroll(&mut self, panel: Focus, delta: isize) {
        if panel == Focus::List {
            Choices::scroll(self, delta);
        }
    }

    fn navigate(&mut self, focus: Option<Focus>, key: KeyCode) {
        if focus == Some(Focus::List) {
            self.step(key);
        }
    }
}
