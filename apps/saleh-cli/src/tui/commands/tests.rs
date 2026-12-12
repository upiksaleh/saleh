use std::collections::{HashMap, HashSet};

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use crate::tui::hit::Focus;
use crate::tui::messages::{Language, Messages};

use super::context::{CommandContext, ListenContext, ListenPanel, Overlay, Screen};
use super::registry::{COMMANDS, CommandId};

#[test]
fn commands_have_unique_names_and_localized_titles() {
    let mut names = HashSet::new();
    let english = Messages::new(Language::En);
    let indonesian = Messages::new(Language::Id);
    let indonesian_catalog = include_str!("../id.ftl");

    for command in COMMANDS {
        assert!(
            names.insert(command.name),
            "duplicate command {}",
            command.id
        );
        assert!(std::ptr::eq(command, command.id.definition()));
        assert!(
            indonesian_catalog.lines().any(|line| {
                line.split_once(" = ")
                    .is_some_and(|(key, _)| key == command.title_key)
            }),
            "missing Indonesian title for {}",
            command.id,
        );
        for messages in [&english, &indonesian] {
            let title = command.title(messages);
            assert!(
                !title.is_empty() && title != command.title_key,
                "{}",
                command.id
            );
        }
    }
}

#[test]
fn default_keys_resolve_without_conflicts_in_each_context() {
    let mut screens = vec![Screen::Library {
        filterable: false,
        selected: false,
    }];
    for selected in [false, true] {
        screens.extend([
            Screen::Library {
                filterable: true,
                selected,
            },
            Screen::Reader { free: selected },
            Screen::Saved { selected },
        ]);
        for panel in [
            ListenPanel::Local,
            ListenPanel::Search,
            ListenPanel::Catalog,
            ListenPanel::CatalogSurahs,
        ] {
            screens.extend([false, true].map(|busy| {
                Screen::Listen(ListenContext {
                    panel,
                    selected,
                    busy,
                })
            }));
        }
    }
    let overlays = [
        None,
        Some(Overlay::Menu),
        Some(Overlay::ReaderActions),
        Some(Overlay::Editions {
            selected: false,
            details: false,
        }),
        Some(Overlay::Editions {
            selected: true,
            details: false,
        }),
        Some(Overlay::Editions {
            selected: true,
            details: true,
        }),
        Some(Overlay::Ayahs),
        Some(Overlay::Text { recovery: None }),
        Some(Overlay::Text {
            recovery: Some(CommandId::Restart),
        }),
        Some(Overlay::Text {
            recovery: Some(CommandId::Download),
        }),
        Some(Overlay::Input),
        Some(Overlay::Player),
    ];
    let focuses = [
        None,
        Some(Focus::List),
        Some(Focus::Text),
        Some(Focus::Input),
        Some(Focus::Seek),
        Some(Focus::Button(CommandId::Back)),
    ];

    for screen in screens {
        for overlay in overlays {
            for focus in focuses {
                for (playing, seekable) in [(false, false), (true, false), (true, true)] {
                    for supported in [false, true] {
                        let context = CommandContext {
                            screen,
                            overlay,
                            focus,
                            playing,
                            seekable,
                            supported,
                        };
                        assert_unique_keys(context);
                    }
                }
            }
        }
    }
}

fn assert_unique_keys(context: CommandContext) {
    let mut keys = HashMap::new();
    for command in context.active_commands() {
        for key in command.keys_in(&context) {
            if let Some(other) = keys.insert(key, command.id) {
                panic!(
                    "{key:?} binds both {other} and {} in {context:?}",
                    command.id
                );
            }
            assert_eq!(
                context.command_for_key(key),
                Some(command.id),
                "{key:?} in {context:?}"
            );
        }
    }
}

#[test]
fn input_reserves_printable_keys_for_text_and_keeps_control_keys() {
    let base = CommandContext {
        screen: Screen::Library {
            filterable: true,
            selected: true,
        },
        overlay: None,
        focus: Some(Focus::Input),
        playing: true,
        seekable: true,
        supported: true,
    };
    for overlay in [None, Some(Overlay::Input)] {
        let context = CommandContext { overlay, ..base };
        for ch in ['q', '/', '?', ' ', 'l'] {
            assert_eq!(context.command_for_key(KeyCode::Char(ch).into()), None);
        }
        assert_eq!(
            context.command_for_key(KeyCode::Esc.into()),
            Some(CommandId::Back)
        );
        assert_eq!(
            context.command_for_key(KeyCode::Enter.into()),
            Some(CommandId::OpenSelection)
        );
        assert_eq!(
            context.command_for_key(KeyEvent::new(KeyCode::Tab, KeyModifiers::SHIFT)),
            Some(CommandId::FocusPrevious),
        );
        assert_eq!(
            context.command_for_key(KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL)),
            Some(CommandId::Quit),
        );
    }
}
