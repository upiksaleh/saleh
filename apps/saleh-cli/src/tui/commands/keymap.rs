use std::collections::{HashMap, HashSet};
use std::fs;
use std::io;
use std::path::Path;

use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use toml_edit::Document;

use super::registry::{Binding, COMMANDS};
use super::{CommandContext, CommandId};

#[derive(Default)]
pub(in crate::tui) struct Keymap {
    overrides: HashMap<CommandId, Vec<KeyEvent>>,
    keyboard_enhancement: bool,
}

impl Keymap {
    pub fn load(profile: &Path) -> (Self, Option<String>) {
        let path = profile.join("keys.toml");
        let result = match fs::read_to_string(&path) {
            Ok(source) => Self::parse(source),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                return (Self::default(), None);
            }
            Err(error) => Err(error.to_string()),
        };
        match result {
            Ok(keymap) => (keymap, None),
            Err(error) => (
                Self::default(),
                Some(format!(
                    "{}: {}. Using default shortcuts.",
                    path.display(),
                    error.trim_end()
                )),
            ),
        }
    }

    fn parse(source: String) -> Result<Self, String> {
        let document = Document::parse(source).map_err(|error| error.to_string())?;
        let mut keymap = Self::default();
        for (name, item) in document.iter() {
            let command = COMMANDS
                .iter()
                .find(|command| command.name == name)
                .ok_or_else(|| format!("unknown command {name:?}"))?;
            let type_error =
                || format!("{name:?} must be a shortcut string or an array of strings");
            let keys = if let Some(key) = item.as_str() {
                vec![key]
            } else if let Some(keys) = item.as_array() {
                keys.iter()
                    .map(|key| key.as_str().ok_or_else(type_error))
                    .collect::<Result<Vec<_>, _>>()?
            } else {
                return Err(type_error());
            };
            let mut seen = HashSet::new();
            let mut overrides = Vec::new();
            for text in keys {
                let key = parse_key(text)
                    .ok_or_else(|| format!("invalid shortcut {text:?} for {name:?}"))?;
                if !seen.insert(key) {
                    return Err(format!("duplicate shortcut {text:?} for {name:?}"));
                }
                if !command
                    .default_keys
                    .iter()
                    .any(|binding| binding.fallback && binding.key == key)
                {
                    overrides.push(key);
                }
            }
            keymap.overrides.insert(command.id, overrides);
        }
        if !keymap.overrides.is_empty() {
            keymap.validate()?;
        }
        Ok(keymap)
    }

    pub fn set_keyboard_enhancement(&mut self, enabled: bool) {
        self.keyboard_enhancement = enabled;
    }

    pub fn command_for_key(&self, context: &CommandContext, key: KeyEvent) -> Option<CommandId> {
        if key.kind == KeyEventKind::Release {
            return None;
        }
        let key = normalize(key);
        context
            .active_commands()
            .find(|command| {
                self.keys_for(command.id, context)
                    .any(|binding| binding == key)
            })
            .map(|command| command.id)
    }

    pub fn keys_for<'a>(
        &'a self,
        id: CommandId,
        context: &'a CommandContext,
    ) -> impl Iterator<Item = KeyEvent> + 'a {
        self.bindings_for(id, context)
            .filter(|key| self.keyboard_enhancement || !requires_enhancement(*key))
    }

    pub fn menu_key(&self, id: CommandId, context: &CommandContext) -> Option<KeyEvent> {
        if id.definition().is_active(context) {
            return self.keys_for(id, context).next();
        }
        let overrides = self.overrides.get(&id);
        id.definition()
            .default_keys
            .iter()
            .filter(|binding| overrides.is_none() || binding.fallback)
            .map(|binding| binding.key)
            .chain(overrides.into_iter().flatten().copied())
            .find(|key| self.keyboard_enhancement || !requires_enhancement(*key))
    }

    fn bindings_for<'a>(
        &'a self,
        id: CommandId,
        context: &'a CommandContext,
    ) -> impl Iterator<Item = KeyEvent> + 'a {
        let command = id.definition();
        let active = command.is_active(context);
        let overrides = self.overrides.get(&id);
        let defaults = command.default_keys;
        let default_keys = defaults
            .iter()
            .filter(move |binding| {
                (overrides.is_none() || binding.fallback) && (binding.when)(context)
            })
            .map(|binding| binding.key);
        let overridden_keys = overrides
            .into_iter()
            .flatten()
            .copied()
            .filter(move |key| override_active(defaults, *key, context));

        default_keys.chain(overridden_keys).filter(move |key| {
            active
                && (!context.typing()
                    || !matches!(key.code, KeyCode::Char(_))
                    || !key.modifiers.is_empty())
        })
    }

    pub(super) fn validate(&self) -> Result<(), String> {
        let mut claimed = HashMap::new();
        CommandContext::check_all(|context| {
            claimed.clear();
            for command in context.active_commands() {
                for key in self.bindings_for(command.id, context) {
                    if let Some(other) = claimed.insert(key, command.id) {
                        return Err(format!(
                            "shortcut {:?} binds both {other:?} and {:?} in the same context",
                            format_key(key),
                            command.name,
                            other = other.definition().name,
                        ));
                    }
                }
            }
            Ok(())
        })
    }
}

fn override_active(defaults: &[Binding], key: KeyEvent, context: &CommandContext) -> bool {
    // Keep the focus restrictions on a default binding, such as Enter in a list.
    if let Some(binding) = defaults.iter().find(|binding| binding.key == key) {
        return (binding.when)(context);
    }
    defaults.iter().all(|binding| binding.fallback)
        || defaults
            .iter()
            .any(|binding| !binding.fallback && (binding.when)(context))
}

fn requires_enhancement(key: KeyEvent) -> bool {
    matches!(key.code, KeyCode::Char(_))
        && key
            .modifiers
            .contains(KeyModifiers::CONTROL | KeyModifiers::SHIFT)
}

fn normalize(key: KeyEvent) -> KeyEvent {
    let mut modifiers = key.modifiers;
    let code = match key.code {
        KeyCode::BackTab => {
            modifiers.remove(KeyModifiers::SHIFT);
            KeyCode::BackTab
        }
        KeyCode::Tab if modifiers.contains(KeyModifiers::SHIFT) => {
            modifiers.remove(KeyModifiers::SHIFT);
            KeyCode::BackTab
        }
        KeyCode::Char(ch) if modifiers == KeyModifiers::SHIFT => {
            modifiers.remove(KeyModifiers::SHIFT);
            KeyCode::Char(ch.to_ascii_uppercase())
        }
        KeyCode::Char(ch) if !modifiers.is_empty() => KeyCode::Char(ch.to_ascii_lowercase()),
        code => code,
    };
    KeyEvent::new(code, modifiers)
}

fn parse_key(mut text: &str) -> Option<KeyEvent> {
    let mut modifiers = KeyModifiers::NONE;
    text = text.trim();
    while let Some((prefix, rest)) = text.split_once('+') {
        if text == "+" {
            break;
        }
        let modifier = match prefix.trim().to_ascii_lowercase().as_str() {
            "ctrl" | "control" => KeyModifiers::CONTROL,
            "alt" => KeyModifiers::ALT,
            "shift" => KeyModifiers::SHIFT,
            "super" => KeyModifiers::SUPER,
            _ => return None,
        };
        if modifiers.contains(modifier) {
            return None;
        }
        modifiers.insert(modifier);
        text = rest.trim();
    }

    let code = match text.to_ascii_lowercase().as_str() {
        "space" => KeyCode::Char(' '),
        "esc" | "escape" => KeyCode::Esc,
        "enter" => KeyCode::Enter,
        "tab" => KeyCode::Tab,
        "backtab" => KeyCode::BackTab,
        "backspace" => KeyCode::Backspace,
        "delete" | "del" => KeyCode::Delete,
        "insert" => KeyCode::Insert,
        "left" => KeyCode::Left,
        "right" => KeyCode::Right,
        "up" => KeyCode::Up,
        "down" => KeyCode::Down,
        "home" => KeyCode::Home,
        "end" => KeyCode::End,
        "pgup" | "pageup" => KeyCode::PageUp,
        "pgdn" | "pagedown" => KeyCode::PageDown,
        name if name.len() > 1 && name.starts_with('f') => {
            let number = name[1..].parse().ok().filter(|n| (1..=35).contains(n))?;
            KeyCode::F(number)
        }
        _ => {
            let mut chars = text.chars();
            let ch = chars.next()?;
            if chars.next().is_some() || ch.is_control() {
                return None;
            }
            KeyCode::Char(ch)
        }
    };
    Some(normalize(KeyEvent::new(code, modifiers)))
}

pub(in crate::tui) fn display_key(key: KeyEvent) -> String {
    if key.modifiers.is_empty() {
        match key.code {
            KeyCode::Up => return "↑".into(),
            KeyCode::Down => return "↓".into(),
            KeyCode::Left => return "←".into(),
            KeyCode::Right => return "→".into(),
            _ => (),
        }
    }
    format_key(key)
}

pub(in crate::tui) fn format_key(key: KeyEvent) -> String {
    let mut label = String::new();
    for (modifier, prefix) in [
        (KeyModifiers::CONTROL, "Ctrl+"),
        (KeyModifiers::ALT, "Alt+"),
        (KeyModifiers::SHIFT, "Shift+"),
        (KeyModifiers::SUPER, "Super+"),
    ] {
        if key.modifiers.contains(modifier) {
            label.push_str(prefix);
        }
    }
    match key.code {
        KeyCode::BackTab => label.push_str("Shift+Tab"),
        KeyCode::PageUp => label.push_str("PgUp"),
        KeyCode::PageDown => label.push_str("PgDn"),
        KeyCode::Char(' ') => label.push_str("Space"),
        KeyCode::Char(ch) if !key.modifiers.is_empty() && ch.is_ascii_alphabetic() => {
            label.push(ch.to_ascii_uppercase());
        }
        code => label.push_str(&code.to_string()),
    }
    label
}
