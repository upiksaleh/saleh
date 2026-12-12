use crate::tui::commands::{CommandContext, Keymap, keymap::display_key};
use crate::tui::messages::Messages;
use crate::tui::ui::text_view::{shorten, width};

/// Keys sit in one column so titles line up; longer bindings are cut with an ellipsis.
const KEY_COLS: u16 = 12;

pub(in crate::tui) fn body(
    messages: &Messages,
    context: &CommandContext,
    keymap: &Keymap,
) -> String {
    let mut commands: Vec<_> = context.active_commands().collect();
    commands.sort_by_key(|command| command.category);

    let mut category = None;
    let mut lines = Vec::new();
    for command in commands {
        if category != Some(command.category) {
            lines.push(command.category.title(messages).into_owned());
            category = Some(command.category);
        }
        let keys = keymap
            .keys_for(command.id, context)
            .map(display_key)
            .collect::<Vec<_>>()
            .join(" ");
        let keys = shorten(&keys, KEY_COLS);
        let pad = " ".repeat(usize::from(KEY_COLS.saturating_sub(width(&keys))));
        lines.push(format!("{keys}{pad} {}", command.title(messages)));
    }
    lines.join("\n")
}
