use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use super::{CommandContext, CommandId};

impl CommandContext {
    pub fn command_for_key(&self, key: KeyEvent) -> Option<CommandId> {
        let key = normalize(key)?;
        self.active_commands()
            .find(|command| command.keys_in(self).any(|binding| binding == key))
            .map(|command| command.id)
    }
}

fn normalize(key: KeyEvent) -> Option<KeyEvent> {
    if key.modifiers.contains(KeyModifiers::CONTROL) {
        return Some(KeyEvent::new(key.code, KeyModifiers::CONTROL));
    }
    if key
        .modifiers
        .intersects(KeyModifiers::ALT | KeyModifiers::SUPER)
    {
        return None;
    }
    let code = if key.code == KeyCode::Tab && key.modifiers.contains(KeyModifiers::SHIFT) {
        KeyCode::BackTab
    } else {
        key.code
    };
    Some(KeyEvent::new(code, KeyModifiers::NONE))
}
