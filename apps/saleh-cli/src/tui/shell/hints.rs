use crossterm::event::KeyCode;
use ratatui::layout::Rect;

use crate::tui::commands::{CommandContext, CommandId, Keymap, keymap::format_key};
use crate::tui::ui::{
    Ui,
    layout::{after, left_of, right_of},
    text_view::width,
};

pub(super) fn draw(
    ui: &mut Ui<'_, '_, '_>,
    area: Rect,
    context: &CommandContext,
    keymap: &Keymap,
    notice: Option<&str>,
) {
    if area.is_empty() {
        return;
    }
    if let Some(notice) = notice {
        ui.label(area, notice, ui.styles.accent);
        return;
    }

    let mut remaining = area;
    if let Some(key) = shortcut(CommandId::Help, context, keymap) {
        let help = format!("{key} {}", ui.messages.text("help"));
        ui.label(right_of(area, width(&help)), &help, ui.styles.faint);
        remaining = left_of(area, area.width.saturating_sub(width(&help) + 2));
    }
    let mut commands = context
        .active_commands()
        .filter(|command| command.id != CommandId::Help)
        .collect::<Vec<_>>();
    commands.sort_by_key(|command| command.hint_priority);
    let mut shown = 0;
    for command in commands {
        let Some(key) = shortcut(command.id, context, keymap) else {
            continue;
        };
        let hint = format!("{key} {}", command.title(ui.messages));
        let cols = width(&hint);
        if cols <= remaining.width {
            ui.label(remaining, &hint, ui.styles.faint);
            remaining = after(remaining, cols + 2);
            shown += 1;
            if shown == 6 {
                break;
            }
        }
    }
}

pub(super) fn shortcut(id: CommandId, context: &CommandContext, keymap: &Keymap) -> Option<String> {
    keymap.keys_for(id, context).next().map(|key| {
        if key.modifiers.is_empty() {
            match key.code {
                KeyCode::Up => return "↑".into(),
                KeyCode::Down => return "↓".into(),
                KeyCode::Left => return "←".into(),
                KeyCode::Right => return "→".into(),
                KeyCode::Char(' ') => return "Space".into(),
                _ => (),
            }
        }
        format_key(key)
    })
}
