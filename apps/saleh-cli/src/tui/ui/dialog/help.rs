use crate::tui::commands::{CommandContext, Keymap, keymap::display_key};
use crate::tui::messages::Messages;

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
            if category.is_some() {
                lines.push(String::new());
            }
            lines.push(command.category.title(messages).into_owned());
            category = Some(command.category);
        }
        let title = command.title(messages);
        let keys = keymap
            .keys_for(command.id, context)
            .map(display_key)
            .collect::<Vec<_>>()
            .join(" · ");
        if keys.is_empty() {
            lines.push(format!("  {title}"));
        } else {
            lines.push(format!("  {title}  {keys}"));
        }
    }
    lines.join("\n")
}
