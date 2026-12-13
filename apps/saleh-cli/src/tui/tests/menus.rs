use std::time::Instant;

use crossterm::event::{MouseButton, MouseEvent, MouseEventKind};
use ratatui::layout::Position;

use super::{
    App, Effect, KeyCode, KeyModifiers, Language, Library, Modifier, Terminal, TestBackend,
    VerseLayout, buffer_text, draw_screen, fixtures, press, screen, tempdir,
};
use crate::tui::ui::text_view::width;

fn click(app: &mut App, position: Position, button: MouseButton) -> Effect {
    app.on_mouse(
        MouseEvent {
            kind: MouseEventKind::Down(button),
            column: position.x,
            row: position.y,
            modifiers: KeyModifiers::NONE,
        },
        Instant::now(),
    )
}

fn position(terminal: &Terminal<TestBackend>, label: &str) -> Position {
    let output = buffer_text(terminal.backend().buffer());
    output
        .lines()
        .enumerate()
        .find_map(|(y, line)| {
            line.split_once(label)
                .map(|(before, _)| Position::new(width(before), y as u16))
        })
        .unwrap_or_else(|| panic!("{label:?} is missing from:\n{output}"))
}

#[test]
fn opens_the_same_section_from_arrows_and_mouse_menu_items() {
    let profile = tempdir().unwrap();
    let mut app = App::new(profile.path().to_owned(), Language::En, true).unwrap();
    let mut terminal = Terminal::new(TestBackend::new(120, 30)).unwrap();
    let layout = VerseLayout::new(false);
    draw_screen(&mut terminal, &mut app, &layout);

    press(&mut app, KeyCode::F(10));
    press(&mut app, KeyCode::Right);
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Enter);
    assert!(screen(&mut terminal, &mut app, &layout).contains("Local recordings"));
    press(&mut app, KeyCode::Esc);
    draw_screen(&mut terminal, &mut app, &layout);

    click(&mut app, position(&terminal, "◆"), MouseButton::Left);
    draw_screen(&mut terminal, &mut app, &layout);
    click(&mut app, position(&terminal, "View"), MouseButton::Left);
    draw_screen(&mut terminal, &mut app, &layout);
    click(&mut app, position(&terminal, "Listen"), MouseButton::Left);
    assert!(screen(&mut terminal, &mut app, &layout).contains("Local recordings"));
}

#[test]
fn dims_inactive_commands_with_their_keys_and_ignores_activation() {
    let profile = tempdir().unwrap();
    let mut app = App::new(profile.path().to_owned(), Language::En, true).unwrap();
    let mut terminal = Terminal::new(TestBackend::new(120, 30)).unwrap();
    let layout = VerseLayout::new(false);
    draw_screen(&mut terminal, &mut app, &layout);
    press(&mut app, KeyCode::F(10));
    press(&mut app, KeyCode::Right);
    press(&mut app, KeyCode::Right);
    let output = screen(&mut terminal, &mut app, &layout);
    let item = position(&terminal, "Change translation");
    assert!(
        output
            .lines()
            .nth(usize::from(item.y))
            .unwrap()
            .contains("t │")
    );
    assert!(
        terminal.backend().buffer()[(item.x, item.y)]
            .modifier
            .contains(Modifier::DIM)
    );
    click(&mut app, item, MouseButton::Left);
    assert!(screen(&mut terminal, &mut app, &layout).contains("Change translation"));

    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Enter);
    assert!(screen(&mut terminal, &mut app, &layout).contains("Change translation"));
    press(&mut app, KeyCode::Esc);
    assert!(screen(&mut terminal, &mut app, &layout).contains("◆ Saleh"));
}

#[test]
fn right_click_selects_the_ayah_and_invokes_the_same_copy_command_as_y() {
    let profile = tempdir().unwrap();
    Library::new(profile.path().to_owned())
        .install(&fixtures().join("edition"))
        .unwrap();
    let mut app = App::new(profile.path().to_owned(), Language::En, true).unwrap();
    let mut terminal = Terminal::new(TestBackend::new(120, 30)).unwrap();
    let layout = VerseLayout::new(false);
    draw_screen(&mut terminal, &mut app, &layout);
    press(&mut app, KeyCode::Enter);
    draw_screen(&mut terminal, &mut app, &layout);

    // The third ayah in the reading column, right of the navigator.
    let mut ayah = position(&terminal, "│         3");
    ayah.x += 10;
    click(&mut app, ayah, MouseButton::Right);
    let output = screen(&mut terminal, &mut app, &layout);
    assert!(output.contains("Ayah 3/7"), "{output}");
    assert!(output.contains("┌ Actions"), "{output}");
    let copy = position(&terminal, "Copy Arabic");
    let Effect::Copy(clicked) = click(&mut app, copy, MouseButton::Left) else {
        panic!("clicking Copy Arabic should issue a copy effect");
    };
    let Effect::Copy(keyboard) = press(&mut app, KeyCode::Char('y')) else {
        panic!("the copy shortcut should issue a copy effect");
    };
    assert_eq!(clicked, keyboard);
    assert!(clicked.ends_with('3'));
}

#[test]
fn recording_actions_apply_to_the_row_clicked() {
    let profile = tempdir().unwrap();
    for (surah, reciter) in [(1, "First reciter"), (2, "Second reciter")] {
        let folder = profile.path().join("recordings").join(surah.to_string());
        std::fs::create_dir_all(&folder).unwrap();
        let manifest = serde_json::json!({
            "schema_version": 1,
            "surah": surah,
            "provider": "test",
            "id": format!("test-{surah}"),
            "reciter": reciter,
            "attribution": "Synthetic recording",
            "format": "wav",
            "sha256": "0".repeat(64),
        });
        std::fs::write(folder.join("manifest.json"), manifest.to_string()).unwrap();
    }
    let mut app = App::new(profile.path().to_owned(), Language::En, true).unwrap();
    let mut terminal = Terminal::new(TestBackend::new(120, 30)).unwrap();
    let layout = VerseLayout::new(false);
    press(&mut app, KeyCode::Char('l'));
    draw_screen(&mut terminal, &mut app, &layout);

    click(
        &mut app,
        position(&terminal, "Second reciter"),
        MouseButton::Right,
    );
    let output = screen(&mut terminal, &mut app, &layout);
    assert!(output.contains("┌ Actions"), "{output}");
    assert!(output.contains("From start"), "{output}");
    let details = output
        .lines()
        .position(|line| line.contains("┌ Actions"))
        .unwrap()
        + 2;
    let line = output.lines().nth(details).unwrap();
    let (before, _) = line.split_once("Details").unwrap();
    click(
        &mut app,
        Position::new(width(before), details as u16),
        MouseButton::Left,
    );
    let output = screen(&mut terminal, &mut app, &layout);
    assert!(
        output.contains("Selection details") && output.contains("test-2"),
        "{output}"
    );
}

#[test]
fn menu_popups_stay_usable_at_minimum_size_and_across_resize() {
    let profile = tempdir().unwrap();
    Library::new(profile.path().to_owned())
        .install(&fixtures().join("edition"))
        .unwrap();
    let mut app = App::new(profile.path().to_owned(), Language::Id, true).unwrap();
    let mut terminal = Terminal::new(TestBackend::new(120, 30)).unwrap();
    let layout = VerseLayout::new(false);
    draw_screen(&mut terminal, &mut app, &layout);
    press(&mut app, KeyCode::F(10));
    press(&mut app, KeyCode::Right);
    press(&mut app, KeyCode::Right);
    draw_screen(&mut terminal, &mut app, &layout);
    insta::assert_snapshot!("menu_bar_120x30", terminal.backend());

    terminal.backend_mut().resize(28, 12);
    press(&mut app, KeyCode::Left);
    let output = screen(&mut terminal, &mut app, &layout);
    // At 28 columns the bar keeps one row and scrolls to the active category.
    assert!(
        !output.lines().nth(1).unwrap().contains("Saleh"),
        "{output}"
    );
    let mut seen = String::new();
    for _ in 0..6 {
        press(&mut app, KeyCode::Right);
        let output = screen(&mut terminal, &mut app, &layout);
        seen.push_str(output.lines().next().unwrap());
    }
    for category in ["Saleh", "Lihat", "Baca", "Putar", "Tampilan", "Bantuan"] {
        assert!(seen.contains(category), "{seen}");
    }
    press(&mut app, KeyCode::End);
    let output = screen(&mut terminal, &mut app, &layout);
    assert!(
        output.contains("Detail") && output.contains("c Lanjutkan"),
        "{output}"
    );
    insta::assert_snapshot!("menu_bar_28x12", terminal.backend());

    terminal.backend_mut().resize(26, 10);
    assert!(screen(&mut terminal, &mut app, &layout).contains("28×12"));
    terminal.backend_mut().resize(28, 12);
    let output = screen(&mut terminal, &mut app, &layout);
    assert!(
        output.lines().next().unwrap().contains("Lihat") && output.contains("Detail"),
        "{output}"
    );
    press(&mut app, KeyCode::Esc);
    press(&mut app, KeyCode::Enter);
    draw_screen(&mut terminal, &mut app, &layout);
    press(&mut app, KeyCode::Char('a'));
    let output = screen(&mut terminal, &mut app, &layout);
    assert!(
        output.contains("┌ Aksi") && output.contains("Tandai ayat"),
        "{output}"
    );
    insta::assert_snapshot!("selection_menu_28x12", terminal.backend());
}
