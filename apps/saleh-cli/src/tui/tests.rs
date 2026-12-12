use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use fluent_syntax::{
    ast::{Entry, Expression, InlineExpression, PatternElement},
    parser,
};
use ratatui::{Terminal, backend::TestBackend};
use saleh_reader::Reader;
use tempfile::tempdir;
use unicode_segmentation::UnicodeSegmentation;

use crate::bookmarks::Bookmarks;
use crate::editions::Library;

use super::app::{App, Effect};
use super::messages::Language;
use super::render;
use super::text::VerseLayout;

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../crates/saleh-reader/tests/fixtures")
}

fn press(app: &mut App, code: KeyCode) -> Effect {
    app.on_key(KeyEvent::new(code, KeyModifiers::NONE))
}

fn screen(terminal: &mut Terminal<TestBackend>, app: &mut App, layout: &VerseLayout) -> String {
    terminal
        .draw(|frame| render::draw(frame, app, layout))
        .unwrap();
    let buffer = terminal.backend().buffer();
    buffer
        .content()
        .chunks(usize::from(buffer.area.width))
        .map(|row| row.iter().map(|cell| cell.symbol()).collect::<String>())
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn empty_library_explains_installation_in_indonesian_at_narrow_width() {
    let temp = tempdir().unwrap();
    let profile = temp.path().join("profile");
    let mut app = App::new(profile.clone(), Language::Id, false).unwrap();
    let mut terminal = Terminal::new(TestBackend::new(32, 12)).unwrap();
    let layout = VerseLayout::new(false);

    let output = screen(&mut terminal, &mut app, &layout);
    assert!(output.contains("Pustaka"), "{output}");
    assert!(output.contains("Pasang edisi Arab"), "{output}");
    assert!(output.contains("quran install DIR"), "{output}");
    assert!(!profile.exists());
    press(&mut app, KeyCode::Char('b'));
    assert!(screen(&mut terminal, &mut app, &layout).contains("Buka ayat"));
    press(&mut app, KeyCode::Esc);
    assert!(matches!(press(&mut app, KeyCode::Char('q')), Effect::Quit));
}

#[test]
fn finds_the_reciter_prompt_and_blocks_catalog_access_offline() {
    let temp = tempdir().unwrap();
    let profile = temp.path().join("profile");
    let mut terminal = Terminal::new(TestBackend::new(42, 12)).unwrap();
    let layout = VerseLayout::new(false);
    let mut app = App::new(profile.clone(), Language::Id, false).unwrap();
    press(&mut app, KeyCode::Char('l'));
    assert!(screen(&mut terminal, &mut app, &layout).contains("Belum ada rekaman lokal."));
    press(&mut app, KeyCode::Char('/'));
    for c in "qari contoh".chars() {
        assert!(matches!(press(&mut app, KeyCode::Char(c)), Effect::None));
    }
    assert!(screen(&mut terminal, &mut app, &layout).contains("qari contoh"));
    press(&mut app, KeyCode::Esc);
    assert!(screen(&mut terminal, &mut app, &layout).contains("Rekaman lokal"));

    let mut app = App::new(profile.clone(), Language::Id, true).unwrap();
    press(&mut app, KeyCode::Char('l'));
    press(&mut app, KeyCode::Char('/'));
    let output = screen(&mut terminal, &mut app, &layout);
    assert!(
        output.contains("Tindakan gagal") && output.contains("--offline"),
        "{output}"
    );
    assert!(!app.ticking());
    assert!(!profile.exists());
}

#[test]
fn changes_translation_without_moving_the_ayah_and_reopens_the_bookmarked_editions() {
    let temp = tempdir().unwrap();
    let library = Library::new(temp.path().to_owned());
    let fixtures = fixtures();
    for name in ["edition", "translation-b", "translation-a"] {
        library.install(&fixtures.join(name)).unwrap();
    }
    let mut app = App::new(temp.path().to_owned(), Language::En, false).unwrap();
    let mut terminal = Terminal::new(TestBackend::new(104, 23)).unwrap();
    let layout = VerseLayout::new(false);

    let output = screen(&mut terminal, &mut app, &layout);
    assert!(output.contains("›  001  Al-Fatihah"), "{output}");
    assert!(output.contains("Active editions"), "{output}");
    press(&mut app, KeyCode::Enter);
    press(&mut app, KeyCode::Down);
    let output = screen(&mut terminal, &mut app, &layout);
    assert!(output.contains("Ayah 2 / 7"), "{output}");
    assert!(output.contains("Contoh A ayat 2"), "{output}");
    assert!(output.contains("Reading sources"), "{output}");
    assert!(output.contains("Example translator A"), "{output}");

    press(&mut app, KeyCode::Char('m'));
    assert!(screen(&mut terminal, &mut app, &layout).contains("Bookmark name"));
    for ch in "morning".chars() {
        press(&mut app, KeyCode::Char(ch));
    }
    press(&mut app, KeyCode::Enter);
    assert!(screen(&mut terminal, &mut app, &layout).contains("Saved bookmark morning"));
    assert!(
        matches!(press(&mut app, KeyCode::Char('y')), Effect::Copy(text) if text == "نَصٌّ تَجْرِيبِيٌّ 2")
    );

    press(&mut app, KeyCode::Char('t'));
    press(&mut app, KeyCode::Up);
    press(&mut app, KeyCode::Enter);
    let output = screen(&mut terminal, &mut app, &layout);
    assert!(output.contains("Ayah 2 / 7"), "{output}");
    assert!(output.contains("Contoh B ayat 2"), "{output}");
    press(&mut app, KeyCode::Down);
    let annotated = screen(&mut terminal, &mut app, &layout);
    assert!(annotated.contains("Example note."), "{annotated}");
    assert!(annotated.contains("Second line."), "{annotated}");
    press(&mut app, KeyCode::Up);
    let (_, selected) = library.active_sources(true).unwrap();
    assert_eq!(
        selected
            .unwrap()
            .open(saleh_reader::EditionKind::Translation)
            .unwrap()
            .edition()
            .id,
        "translation-b"
    );

    press(&mut app, KeyCode::Char('a'));
    let output = screen(&mut terminal, &mut app, &layout);
    assert!(output.contains("Example translator B"), "{output}");
    assert!(output.contains("Example publisher B"), "{output}");
    press(&mut app, KeyCode::Esc);
    terminal.backend_mut().resize(31, 12);
    let narrow = screen(&mut terminal, &mut app, &layout);
    assert!(narrow.contains("Ayah 2 / 7"), "{narrow}");
    assert!(!narrow.contains("Reading sources"), "{narrow}");
    assert!(narrow.contains("[?]"), "{narrow}");
    press(&mut app, KeyCode::PageDown);
    let scrolled = screen(&mut terminal, &mut app, &layout);
    assert!(scrolled.contains("Contoh B ayat 2"), "{scrolled}");

    press(&mut app, KeyCode::Esc);
    press(&mut app, KeyCode::Char('b'));
    press(&mut app, KeyCode::Enter);
    terminal.backend_mut().resize(65, 16);
    let reopened = screen(&mut terminal, &mut app, &layout);
    assert!(reopened.contains("Bookmark · morning"), "{reopened}");
    assert!(reopened.contains("Ayah 2 / 7"), "{reopened}");
    assert!(reopened.contains("Contoh A ayat 2"), "{reopened}");

    let saved = Bookmarks::new(temp.path()).open("morning").unwrap();
    assert_eq!(saved.reference.ayah(), 2);
    assert_eq!(
        saved.translation.unwrap().reader.edition().id,
        "translation-a"
    );
    let translation = Reader::open_translation(fixtures.join("translation-a")).unwrap();
    std::fs::remove_file(
        temp.path()
            .join("editions")
            .join(translation.manifest_sha256())
            .join("verses.json"),
    )
    .unwrap();
    press(&mut app, KeyCode::Esc);
    press(&mut app, KeyCode::Enter);
    let error = screen(&mut terminal, &mut app, &layout);
    assert!(error.contains("translation-a (revision 1)"), "{error}");
    assert!(error.contains("saleh quran install DIR"), "{error}");

    press(&mut app, KeyCode::Esc);
    press(&mut app, KeyCode::Esc);
    press(&mut app, KeyCode::Enter);
    press(&mut app, KeyCode::Char('t'));
    press(&mut app, KeyCode::Home);
    press(&mut app, KeyCode::Enter);
    let (_, translation) = library.active_sources(true).unwrap();
    assert!(translation.is_none());
}

#[test]
fn finds_surahs_by_name_and_number_and_jumps_to_an_ayah() {
    let temp = tempdir().unwrap();
    Library::new(temp.path().to_owned())
        .install(&fixtures().join("edition"))
        .unwrap();
    let mut app = App::new(temp.path().to_owned(), Language::En, false).unwrap();
    let mut terminal = Terminal::new(TestBackend::new(48, 16)).unwrap();
    let layout = VerseLayout::new(false);

    press(&mut app, KeyCode::Char('/'));
    press(&mut app, KeyCode::Char('9'));
    press(&mut app, KeyCode::Enter);
    assert!(screen(&mut terminal, &mut app, &layout).contains("No matching surahs"));
    press(&mut app, KeyCode::Esc);
    assert!(screen(&mut terminal, &mut app, &layout).contains("›  001  Al-Fatihah"));

    for query in ["al fatihah", "001"] {
        press(&mut app, KeyCode::Char('/'));
        for ch in query.chars() {
            press(&mut app, KeyCode::Char(ch));
        }
        press(&mut app, KeyCode::Enter);
        let output = screen(&mut terminal, &mut app, &layout);
        assert!(output.contains("Ayah 1 / 7"), "{output}");
        press(&mut app, KeyCode::Esc);
    }
    press(&mut app, KeyCode::Enter);

    press(&mut app, KeyCode::Char('g'));
    press(&mut app, KeyCode::Char('8'));
    press(&mut app, KeyCode::Enter);
    let output = screen(&mut terminal, &mut app, &layout);
    assert!(output.contains("Enter a number from 1 to 7."), "{output}");
    assert!(output.contains("Ayah 1 / 7"), "{output}");

    press(&mut app, KeyCode::Backspace);
    press(&mut app, KeyCode::Char('7'));
    press(&mut app, KeyCode::Enter);
    let output = screen(&mut terminal, &mut app, &layout);
    assert!(output.contains("Ayah 7 / 7"), "{output}");
    press(&mut app, KeyCode::Char('?'));
    let output = screen(&mut terminal, &mut app, &layout);
    assert!(output.contains("Help"), "{output}");
    assert!(output.contains("g  Go to ayah"), "{output}");
    press(&mut app, KeyCode::Esc);
    assert!(screen(&mut terminal, &mut app, &layout).contains("Ayah 7 / 7"));
}

#[test]
fn wraps_arabic_without_separating_marks_or_reversing_numbers() {
    let text = "نَصٌّ (21)";
    let logical = VerseLayout::new(true);
    let visual = VerseLayout::new(false);
    let logical_text = logical.lines(text, 16, true)[0].to_string();
    assert_eq!(logical_text, text);
    let displayed = visual.lines(text, 16, true)[0].to_string();
    assert!(displayed.starts_with("(21) "), "{displayed:?}");
    let letters = visual.lines("نَصٌّ", 1, true);
    assert_eq!(letters.len(), 2);
    let mut clusters = letters.iter().map(ToString::to_string);
    let first = clusters.next().unwrap();
    let second = clusters.next().unwrap();
    assert_eq!(first.graphemes(true).count(), 1);
    assert_eq!(second.graphemes(true).count(), 1);
    assert!(first.ends_with('\u{064e}'));
    assert!(second.ends_with("\u{0651}\u{064c}"));
}

#[test]
fn bundled_languages_define_the_same_messages_and_variables() {
    fn variables(source: &str) -> BTreeMap<&str, BTreeSet<&str>> {
        parser::parse(source)
            .unwrap()
            .body
            .into_iter()
            .filter_map(|entry| match entry {
                Entry::Message(message) => Some((
                    message.id.name,
                    message
                        .value
                        .unwrap()
                        .elements
                        .into_iter()
                        .filter_map(|element| match element {
                            PatternElement::Placeable {
                                expression:
                                    Expression::Inline(InlineExpression::VariableReference { id }),
                            } => Some(id.name),
                            _ => None,
                        })
                        .collect(),
                )),
                _ => None,
            })
            .collect()
    }

    assert_eq!(
        variables(include_str!("en.ftl")),
        variables(include_str!("id.ftl"))
    );
}
