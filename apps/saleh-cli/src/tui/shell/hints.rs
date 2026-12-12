use crossterm::event::{KeyCode, KeyEvent};
use ratatui::layout::Rect;

use crate::tui::commands::{CommandContext, CommandId, HintLayer, Keymap, keymap::display_key};
use crate::tui::theme::BOLD;
use crate::tui::ui::{
    Ui,
    layout::{after, left_of, right_of},
    text_view::width,
};

const MAX_HINTS: usize = 6;
const GAP: u16 = 3;

/// Draws the hint row for the top layer: the screen's highest priority commands,
/// or the fixed keys of the palette, a dialog, a menu, or the library filter.
pub(super) fn draw(ui: &mut Ui<'_, '_, '_>, area: Rect, context: &CommandContext, keymap: &Keymap) {
    let Some(remaining) = help(ui, area, context, keymap) else {
        return;
    };
    let fixed: &[(&str, &str)] = match context.hint_layer() {
        HintLayer::Commands => return commands(ui, remaining, context, keymap),
        HintLayer::Palette => &[
            ("↑↓", "hint-choose"),
            ("⏎", "hint-open"),
            ("Esc", "hint-close"),
            (">", "hint-commands"),
            ("#", "hint-surah"),
            (":", "hint-ayah"),
            ("@", "hint-reciter"),
            ("*", "hint-bookmark"),
        ],
        HintLayer::Input => &[("⏎", "hint-save"), ("Esc", "hint-cancel")],
        HintLayer::Dialog => &[
            ("↑↓", "hint-choose"),
            ("⏎", "hint-run"),
            ("Esc", "hint-close"),
        ],
        HintLayer::Filtering => &[
            ("hint-type", "hint-filter"),
            ("⏎", "hint-done"),
            ("Esc", "hint-clear-filter"),
        ],
    };
    row(ui, remaining, fixed);
}

/// Hints while a menu is open, which owns the row like any other layer.
pub(super) fn draw_menu(
    ui: &mut Ui<'_, '_, '_>,
    area: Rect,
    bar: bool,
    context: &CommandContext,
    keymap: &Keymap,
) {
    let Some(remaining) = help(ui, area, context, keymap) else {
        return;
    };
    let fixed: &[(&str, &str)] = if bar {
        &[
            ("←→", "hint-menu"),
            ("↑↓", "hint-choose"),
            ("⏎", "hint-run"),
            ("Esc", "hint-close"),
        ]
    } else {
        &[
            ("↑↓", "hint-choose"),
            ("⏎", "hint-run"),
            ("Esc", "hint-close"),
        ]
    };
    row(ui, remaining, fixed);
}

/// Puts "? help" at the right and returns the space left of it.
fn help(
    ui: &mut Ui<'_, '_, '_>,
    area: Rect,
    context: &CommandContext,
    keymap: &Keymap,
) -> Option<Rect> {
    if area.is_empty() {
        return None;
    }
    let Some(key) = shortcut(CommandId::Help, context, keymap) else {
        return Some(area);
    };
    let title = lowercase_first(&ui.messages.text("help"));
    let cols = width(&key) + 1 + width(&title);
    hint(ui, right_of(area, cols), &key, &title);
    Some(left_of(area, area.width.saturating_sub(cols + GAP)))
}

fn commands(
    ui: &mut Ui<'_, '_, '_>,
    mut remaining: Rect,
    context: &CommandContext,
    keymap: &Keymap,
) {
    let mut commands = context
        .active_commands()
        .filter(|command| command.hint_priority > 0 && context.hinted(command.id))
        .collect::<Vec<_>>();
    commands.sort_by_key(|command| std::cmp::Reverse(command.hint_priority));
    let entries = commands
        .into_iter()
        .filter_map(|command| {
            let key = hint_key(command.id, context, keymap)?;
            Some((key, lowercase_first(&command.title(ui.messages))))
        })
        .chain(
            [
                (CommandId::QuickOpen, "hint-search"),
                (CommandId::CommandPalette, "hint-commands"),
            ]
            .into_iter()
            .filter(|(id, _)| context.is_active(*id))
            .filter_map(|(id, title)| {
                Some((
                    hint_key(id, context, keymap)?,
                    ui.messages.text(title).into_owned(),
                ))
            }),
        )
        .take(MAX_HINTS)
        .collect::<Vec<_>>();
    for (key, title) in entries {
        let cols = width(&key) + 1 + width(&title);
        if cols > remaining.width {
            break;
        }
        hint(ui, remaining, &key, &title);
        remaining = after(remaining, cols + GAP);
    }
}

fn row(ui: &mut Ui<'_, '_, '_>, mut remaining: Rect, entries: &[(&str, &str)]) {
    for (key, title) in entries {
        // A key written as a message id is a word, such as "type" while filtering.
        let key = if key.starts_with("hint-") {
            ui.messages.text(key).into_owned()
        } else {
            (*key).to_owned()
        };
        let title = ui.messages.text(title);
        let cols = width(&key) + 1 + width(&title);
        if cols > remaining.width {
            break;
        }
        hint(ui, remaining, &key, &title);
        remaining = after(remaining, cols + GAP);
    }
}

fn hint(ui: &mut Ui<'_, '_, '_>, area: Rect, key: &str, title: &str) {
    ui.label(area, key, ui.styles.accent.patch(BOLD));
    ui.label(after(area, width(key) + 1), title, ui.styles.muted);
}

fn hint_key(id: CommandId, context: &CommandContext, keymap: &Keymap) -> Option<String> {
    keymap.keys_for(id, context).next().map(|key| match key {
        KeyEvent {
            code: KeyCode::Char(' '),
            modifiers,
            ..
        } if modifiers.is_empty() => "␣".to_owned(),
        key => display_key(key),
    })
}

fn lowercase_first(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_lowercase().chain(chars).collect()
    })
}

pub(super) fn shortcut(id: CommandId, context: &CommandContext, keymap: &Keymap) -> Option<String> {
    keymap.keys_for(id, context).next().map(display_key)
}
