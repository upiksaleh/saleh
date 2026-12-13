use std::collections::HashSet;
use std::fs;

use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};

use crate::tui::hit::Focus;
use crate::tui::messages::{Language, Messages};
use crate::tui::palette::{Action, Palette};
use crate::tui::ui::menu::Menu;

use super::Keymap;
use super::context::{CommandContext, Overlay, Screen};
use super::registry::{COMMANDS, Category, CommandId};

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
    let mut keymap = Keymap::default();
    keymap.set_keyboard_enhancement(true);
    keymap.validate().unwrap();
    CommandContext::check_all(|context| {
        for command in context.active_commands() {
            for key in keymap.keys_for(command.id, context) {
                assert_eq!(
                    keymap.command_for_key(context, key),
                    Some(command.id),
                    "{key:?} in {context:?}"
                );
            }
        }
        Ok::<(), std::convert::Infallible>(())
    })
    .unwrap();
}

#[test]
fn menus_preserve_registry_order_and_filter_only_selection_actions() {
    use crate::tui::hit::RowId;

    let mut bar = Menu::bar();
    let actions = Menu::selection(RowId::Ayah(1), None);
    CommandContext::check_all(|context| {
        for category in Category::ALL {
            bar.choose_category(category);
            assert_eq!(
                bar.commands(context),
                COMMANDS
                    .iter()
                    .filter(|cmd| cmd.category == category)
                    .map(|cmd| cmd.id)
                    .collect::<Vec<_>>()
            );
        }
        assert_eq!(
            actions.commands(context),
            context
                .selection_commands()
                .map(|cmd| cmd.id)
                .collect::<Vec<_>>()
        );
        assert_eq!(
            CommandId::SelectionActions.definition().is_active(context),
            !actions.commands(context).is_empty()
        );
        Ok::<(), std::convert::Infallible>(())
    })
    .unwrap();
    let library = library();
    assert_eq!(
        actions.commands(&library),
        [CommandId::ListenToSelection, CommandId::OpenSelection]
    );
    let reader = CommandContext {
        screen: Screen::Reader { free: true },
        ..library
    };
    assert_eq!(
        actions.commands(&reader),
        [
            CommandId::ListenToSelection,
            CommandId::Translations,
            CommandId::Bookmark,
            CommandId::ReadingList,
            CommandId::Sources,
            CommandId::Copy
        ]
    );
    let recording = CommandContext {
        screen: Screen::Listen(super::ListenContext {
            panel: super::ListenPanel::Local,
            selected: true,
            busy: false,
            playable: true,
            keep: super::Keep::Nothing,
            listable: false,
        }),
        ..library
    };
    assert_eq!(
        actions.commands(&recording),
        [
            CommandId::OpenSelection,
            CommandId::Details,
            CommandId::Enqueue,
            CommandId::Restart
        ]
    );
    let saved = CommandContext {
        screen: Screen::Saved { selected: true },
        ..library
    };
    assert_eq!(
        actions.commands(&saved),
        [CommandId::OpenSelection, CommandId::Details]
    );
}

#[test]
fn disabled_menu_commands_display_the_configured_shortcut() {
    let profile = tempfile::tempdir().unwrap();
    fs::write(
        profile.path().join("keys.toml"),
        r#""reader.translation" = "Ctrl+R""#,
    )
    .unwrap();
    let (keymap, warning) = Keymap::load(profile.path());
    assert_eq!(warning, None);
    let context = library();
    let key = KeyEvent::new(KeyCode::Char('r'), KeyModifiers::CONTROL);
    assert_eq!(
        keymap.menu_key(CommandId::Translations, &context),
        Some(key)
    );
    assert_eq!(keymap.command_for_key(&context, key), None);
}

#[test]
fn palette_includes_every_active_command_in_each_context() {
    let messages = Messages::new(Language::Id);
    let keymap = Keymap::default();
    CommandContext::check_all(|context| {
        let active: HashSet<_> = context
            .active_commands()
            .map(|command| command.id)
            .collect();
        let items = Palette::command_items(context, &keymap, &messages);
        let commands: HashSet<_> = items
            .iter()
            .map(|item| match item.action {
                Action::Command(id) => id,
                _ => panic!("a command result must contain a registry ID"),
            })
            .collect();
        assert_eq!(items.len(), active.len(), "{context:?}");
        assert_eq!(commands, active, "{context:?}");
        Ok::<(), std::convert::Infallible>(())
    })
    .unwrap();
}

fn library() -> CommandContext {
    CommandContext {
        screen: Screen::Library {
            filterable: true,
            selected: true,
            searching: false,
            resumable: false,
        },
        overlay: None,
        focus: Some(Focus::List),
        playing: true,
        seekable: true,
        supported: true,
        tracks: Default::default(),
    }
}

#[test]
fn input_reserves_printable_keys_for_text_and_keeps_control_keys() {
    let keymap = Keymap::default();
    for overlay in [
        None,
        Some(Overlay::Input),
        Some(Overlay::Palette { selected: true }),
    ] {
        let context = CommandContext {
            screen: Screen::Library {
                filterable: true,
                selected: true,
                searching: overlay.is_none(),
                resumable: false,
            },
            overlay,
            focus: Some(Focus::Input),
            ..library()
        };
        let command_for = |key| keymap.command_for_key(&context, key);
        for ch in ['q', '/', '?', ' ', 'l', ':'] {
            assert_eq!(command_for(KeyCode::Char(ch).into()), None);
        }
        assert_eq!(command_for(KeyCode::Esc.into()), Some(CommandId::Back));
        assert_eq!(
            command_for(KeyCode::F(1).into()),
            Some(CommandId::CommandPalette)
        );
        assert_eq!(
            command_for(KeyCode::Enter.into()),
            Some(CommandId::OpenSelection)
        );
        assert_eq!(
            command_for(KeyEvent::new(KeyCode::Tab, KeyModifiers::SHIFT)),
            Some(CommandId::FocusPrevious),
        );
        assert_eq!(
            command_for(KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL)),
            Some(CommandId::Quit),
        );
    }
}

#[test]
fn profile_overrides_replace_defaults_and_allow_shared_keys_on_different_screens() {
    let profile = tempfile::tempdir().unwrap();
    fs::write(
        profile.path().join("keys.toml"),
        r#"
        "library.refresh" = ["x", "Ctrl+R"]
        "reader.mark" = "x"
        "selection.open" = "Enter"
        "app.command-palette" = []
        "view.bookmarks" = []
        "#,
    )
    .unwrap();
    let (mut keymap, warning) = Keymap::load(profile.path());
    assert_eq!(warning, None);
    keymap.set_keyboard_enhancement(true);
    let library = library();
    let reader = CommandContext {
        screen: Screen::Reader { free: true },
        ..library
    };
    let x = KeyCode::Char('x').into();
    assert_eq!(
        keymap.command_for_key(&library, x),
        Some(CommandId::Refresh)
    );
    assert_eq!(
        keymap.command_for_key(&reader, x),
        Some(CommandId::Bookmark)
    );
    for ch in ['b', 'r'] {
        assert_eq!(
            keymap.command_for_key(&library, KeyCode::Char(ch).into()),
            None
        );
    }
    assert_eq!(
        keymap.command_for_key(
            &library,
            KeyEvent::new(KeyCode::Char('r'), KeyModifiers::CONTROL)
        ),
        Some(CommandId::Refresh),
    );
    assert_eq!(
        keymap
            .keys_for(CommandId::CommandPalette, &reader)
            .map(|key| key.code)
            .collect::<Vec<_>>(),
        [KeyCode::Char(':'), KeyCode::F(1)]
    );
}

#[test]
fn a_conflicting_profile_reports_both_bindings_and_keeps_all_defaults() {
    let profile = tempfile::tempdir().unwrap();
    let path = profile.path().join("keys.toml");
    for (content, other) in [
        (r#""library.refresh" = "q""#, "app.quit"),
        (r#""library.refresh" = "F1""#, "app.command-palette"),
        (
            r#""library.refresh" = "shift+ctrl+p""#,
            "app.command-palette",
        ),
    ] {
        fs::write(&path, format!("{content}\n\"view.bookmarks\" = []\n")).unwrap();
        let (keymap, warning) = Keymap::load(profile.path());
        let warning = warning.unwrap();
        for part in [
            "keys.toml",
            "library.refresh",
            other,
            "Using default shortcuts",
        ] {
            assert!(warning.contains(part), "{warning}");
        }
        assert_eq!(
            keymap.command_for_key(&library(), KeyCode::Char('r').into()),
            Some(CommandId::Refresh),
        );
        assert_eq!(
            keymap.command_for_key(&library(), KeyCode::Char('b').into()),
            Some(CommandId::Bookmarks),
        );
    }
}

#[test]
fn ctrl_shift_p_requires_keyboard_enhancement_and_keeps_both_fallbacks() {
    let mut keymap = Keymap::default();
    let context = library();
    let ctrl_p = KeyEvent::new(KeyCode::Char('p'), KeyModifiers::CONTROL);
    for enabled in [false, true] {
        keymap.set_keyboard_enhancement(enabled);
        assert_eq!(
            keymap.command_for_key(&context, ctrl_p),
            Some(CommandId::QuickOpen)
        );
        for ch in ['p', 'P'] {
            let ctrl_shift_p = KeyEvent::new(
                KeyCode::Char(ch),
                KeyModifiers::CONTROL | KeyModifiers::SHIFT,
            );
            assert_eq!(
                keymap.command_for_key(&context, ctrl_shift_p),
                enabled.then_some(CommandId::CommandPalette),
            );
            assert_eq!(
                keymap.command_for_key(
                    &context,
                    KeyEvent {
                        kind: KeyEventKind::Release,
                        ..ctrl_shift_p
                    }
                ),
                None,
            );
        }
        for code in [KeyCode::Char(':'), KeyCode::F(1)] {
            assert_eq!(
                keymap.command_for_key(&context, code.into()),
                Some(CommandId::CommandPalette)
            );
        }
    }
}
