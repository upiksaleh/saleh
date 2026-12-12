use std::borrow::Cow;

use crossterm::event::KeyCode;
use ratatui::{
    layout::{Position, Rect},
    style::{Modifier, Style},
    text::Line,
    widgets::{Block, Clear},
};

use crate::tui::commands::{Category, CommandContext, CommandId, Keymap, keymap::display_key};
use crate::tui::hit::{Focus, FrameMap, MenuTarget, RowId};
use crate::tui::theme::BOLD;

use super::{
    Ui,
    layout::{below, inset_x, left_of, right_of},
    list::ListCursor,
    text_view::width,
};

pub(in crate::tui) struct Menu {
    kind: Kind,
    cursor: ListCursor,
}

enum Kind {
    Bar(Category),
    Selection {
        row: RowId,
        clicked: Option<Position>,
    },
}

impl Menu {
    pub fn bar() -> Self {
        Self::new(Kind::Bar(Category::Saleh))
    }

    pub fn selection(row: RowId, clicked: Option<Position>) -> Self {
        Self::new(Kind::Selection { row, clicked })
    }

    fn new(kind: Kind) -> Self {
        Self {
            kind,
            cursor: ListCursor::new(Some(0)),
        }
    }

    pub fn is_bar(&self) -> bool {
        matches!(self.kind, Kind::Bar(_))
    }

    pub fn choose_category(&mut self, category: Category) {
        if let Kind::Bar(current) = &mut self.kind {
            if *current != category {
                *current = category;
                self.cursor = ListCursor::new(Some(0));
            }
        }
    }

    pub fn move_category(&mut self, forward: bool) {
        let Kind::Bar(category) = self.kind else {
            return;
        };
        let count = Category::ALL.len();
        let index = Category::ALL
            .iter()
            .position(|&group| group == category)
            .unwrap();
        let step = if forward { 1 } else { count - 1 };
        self.choose_category(Category::ALL[(index + step) % count]);
    }

    pub fn commands(&self, context: &CommandContext) -> Vec<CommandId> {
        match self.kind {
            Kind::Bar(category) => category.commands().map(|command| command.id).collect(),
            Kind::Selection { .. } => context
                .selection_commands()
                .map(|command| command.id)
                .collect(),
        }
    }

    pub fn navigate(&mut self, context: &CommandContext, key: KeyCode) {
        self.cursor.navigate(self.commands(context).len(), key);
    }

    pub fn scroll(&mut self, context: &CommandContext, delta: isize) {
        self.cursor.scroll(self.commands(context).len(), delta);
    }

    pub fn selected(&self, context: &CommandContext) -> Option<CommandId> {
        self.commands(context).get(self.cursor.selected()?).copied()
    }
}

pub(in crate::tui) fn draw(
    ui: &mut Ui<'_, '_, '_>,
    chrome: Rect,
    content: Rect,
    menu: &mut Menu,
    context: &CommandContext,
    keymap: &Keymap,
) {
    ui.marks.clear();
    let (bounds, anchor, title) = match &menu.kind {
        Kind::Bar(active) => {
            let (position, bar_height) = draw_categories(ui, chrome, *active);
            let overflow = bar_height.saturating_sub(chrome.height);
            (below(content, overflow), position, None)
        }
        Kind::Selection { row, clicked } => (
            content,
            selection_anchor(&ui.map, content, row, *clicked),
            Some(ui.messages.text("actions")),
        ),
    };
    let rows: Vec<_> = menu
        .commands(context)
        .into_iter()
        .map(|id| {
            let command = id.definition();
            MenuRow {
                id,
                title: command.title(ui.messages),
                shortcut: keymap
                    .menu_key(id, context)
                    .map(display_key)
                    .unwrap_or_default(),
                active: command.is_active(context),
            }
        })
        .collect();
    draw_popup(
        ui,
        bounds,
        anchor,
        title.as_deref(),
        &rows,
        &mut menu.cursor,
    );
}

/// Draws the categories on the top row. When they do not all fit, the row starts at
/// the first category that keeps the active one in view; ←→ still reaches the rest.
fn draw_categories(ui: &mut Ui<'_, '_, '_>, chrome: Rect, active: Category) -> (Position, u16) {
    let labels = Category::ALL.map(|category| category.title(ui.messages));
    let spacious = labels.iter().map(|label| width(label) + 3).sum::<u16>() <= chrome.width;
    let cols = labels
        .each_ref()
        .map(|label| (width(label) + if spacious { 3 } else { 1 }).min(chrome.width));
    let active_index = Category::ALL
        .iter()
        .position(|category| *category == active)
        .unwrap_or_default();
    let first = (0..=active_index)
        .find(|&start| cols[start..=active_index].iter().sum::<u16>() <= chrome.width)
        .unwrap_or(active_index);
    let background = Rect {
        height: 1,
        ..chrome
    };
    ui.frame.render_widget(Clear, background);
    ui.background(background, ui.styles.surface);
    let mut anchor = Position::new(chrome.x, chrome.y);
    let mut x = chrome.x;
    for (index, (category, label)) in Category::ALL
        .into_iter()
        .zip(labels)
        .enumerate()
        .skip(first)
    {
        if x + cols[index] > chrome.right() {
            break;
        }
        let tab = Rect::new(x, chrome.y, cols[index], 1);
        x += cols[index];
        let style = if category == active {
            anchor.x = tab.x;
            ui.styles.selected.patch(BOLD)
        } else {
            ui.styles.raised
        };
        let hit = if spacious {
            if category != Category::Help {
                ui.label(right_of(tab, 1), "·", ui.styles.faint);
            }
            ui.label(left_of(tab, tab.width - 1), &format!(" {label} "), style);
            left_of(tab, tab.width - 1)
        } else {
            ui.label(tab, &format!("{label} "), style);
            tab
        };
        ui.map.menu_target(hit, MenuTarget::Category(category));
    }
    (anchor, 1)
}

fn selection_anchor(
    map: &FrameMap,
    content: Rect,
    row: &RowId,
    clicked: Option<Position>,
) -> Position {
    let focus = if matches!(row, RowId::Ayah(_)) {
        Focus::Text
    } else {
        Focus::List
    };
    let row_area = map.row_area(row);
    clicked
        .filter(|&position| {
            row_area.is_some_and(|area| area.contains(position))
                || (focus == Focus::Text && map.panel_at(position) == Some(focus))
        })
        .unwrap_or_else(|| {
            let area = row_area
                .or_else(|| map.panel_area(focus))
                .unwrap_or(content);
            Position::new(area.x, area.y)
        })
}

struct MenuRow<'a> {
    id: CommandId,
    title: Cow<'a, str>,
    shortcut: String,
    active: bool,
}

fn draw_popup(
    ui: &mut Ui<'_, '_, '_>,
    bounds: Rect,
    anchor: Position,
    title: Option<&str>,
    rows: &[MenuRow<'_>],
    cursor: &mut ListCursor,
) {
    let empty = ui.messages.text("menu-empty");
    let cols = rows
        .iter()
        .map(|row| {
            let hint = if row.shortcut.is_empty() {
                0
            } else {
                width(&row.shortcut) + 2
            };
            width(&row.title) + hint
        })
        .max()
        .unwrap_or_else(|| width(&empty));
    let cols = cols
        .max(title.map_or(0, width))
        .saturating_add(4)
        .min(bounds.width);
    let height = (rows.len().max(1) as u16).saturating_add(2);
    let area = popup_area(bounds, anchor, cols, height);
    ui.frame.render_widget(Clear, area);
    let mut block = Block::bordered()
        .border_style(ui.styles.line)
        .style(ui.styles.raised);
    if let Some(title) = title {
        block = block.title(Line::styled(
            format!(" {title} "),
            ui.styles.accent.patch(BOLD),
        ));
    }
    let inner = block.inner(area);
    ui.frame.render_widget(block, area);
    ui.map.menu_target(area, MenuTarget::Panel);
    if rows.is_empty() {
        ui.label(inset_x(inner, 1), &empty, ui.styles.muted);
        return;
    }

    let visible = cursor.visible(rows.len(), inner.height);
    for (y, index) in (inner.y..).zip(visible.clone()) {
        let row = &rows[index];
        let area = Rect::new(inner.x, y, inner.width, 1);
        let highlight = if cursor.selected() == Some(index) {
            ui.background(area, ui.styles.selected);
            ui.styles.selected
        } else {
            ui.styles.raised
        };
        let disabled = ui
            .styles
            .muted
            .patch(Style::new().add_modifier(Modifier::DIM));
        let title = if row.active {
            highlight
        } else {
            highlight.patch(disabled)
        };
        let shortcut = if row.active {
            highlight.patch(ui.styles.muted)
        } else {
            title
        };
        ui.paired(inset_x(area, 1), &row.title, &row.shortcut, title, shortcut);
        ui.map.menu_target(area, MenuTarget::Command(row.id));
    }
    let track = Rect::new(area.x, inner.y, area.width, inner.height);
    ui.scrollbar(track, rows.len(), visible.start);
}

fn popup_area(bounds: Rect, anchor: Position, width: u16, height: u16) -> Rect {
    let x = anchor.x.clamp(bounds.x, bounds.right() - width);
    let below = anchor.y.saturating_add(1).clamp(bounds.y, bounds.bottom());
    let above = anchor.y.clamp(bounds.y, bounds.bottom());
    let lower = bounds.bottom() - below;
    let upper = above - bounds.y;
    let (y, height) = if lower >= height || lower >= upper {
        (below, height.min(lower))
    } else {
        let height = height.min(upper);
        (above - height, height)
    };
    Rect::new(x, y, width, height)
}
