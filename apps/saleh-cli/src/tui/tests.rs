use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::time::Duration;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use fluent_syntax::{
    ast::{Entry, Expression, InlineExpression, PatternElement},
    parser,
};
use ratatui::{
    Terminal,
    backend::TestBackend,
    buffer::Buffer,
    style::{Color, Modifier},
};
use saleh_reader::Reader;
use tempfile::tempdir;
use unicode_segmentation::UnicodeSegmentation;

use crate::bookmarks::Bookmarks;
use crate::editions::Library;

use super::app::{App, Effect};
use super::commands::keymap::display_key;
use super::messages::{Language, Messages};
use super::player::{self, PlayerView};
use super::sections::Page;
use super::shell;
use super::theme::{ColorLevel, Styles, Theme};
use super::ui::{
    Ui, VerseLayout,
    dialog::Dialog,
    text_view::{shorten, width},
};

mod menus;
mod screens;

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../crates/saleh-reader/tests/fixtures")
}

fn press(app: &mut App, code: KeyCode) -> Effect {
    app.on_key(KeyEvent::new(code, KeyModifiers::NONE))
}

fn draw_screen(terminal: &mut Terminal<TestBackend>, app: &mut App, layout: &VerseLayout) {
    static STYLES: LazyLock<Styles> =
        LazyLock::new(|| Theme::default().styles(ColorLevel::TrueColor));
    draw_with_styles(terminal, app, layout, &STYLES);
}

fn draw_with_styles(
    terminal: &mut Terminal<TestBackend>,
    app: &mut App,
    layout: &VerseLayout,
    styles: &Styles,
) {
    let mut map = None;
    terminal
        .draw(|frame| map = Some(shell::draw(frame, app, layout, styles)))
        .unwrap();
    app.set_frame(map.unwrap());
}

fn screen(terminal: &mut Terminal<TestBackend>, app: &mut App, layout: &VerseLayout) -> String {
    draw_screen(terminal, app, layout);
    buffer_text(terminal.backend().buffer())
}

fn buffer_text(buffer: &Buffer) -> String {
    buffer
        .content()
        .chunks(usize::from(buffer.area.width))
        .map(|row| row.iter().map(|cell| cell.symbol()).collect::<String>())
        .collect::<Vec<_>>()
        .join("\n")
}

fn dialog_width(output: &str, title: &str) -> u16 {
    let heading = format!("┌ {title} ");
    let line = output
        .lines()
        .find(|line| line.contains(&heading))
        .unwrap_or_else(|| panic!("missing {title} dialog in\n{output}"));
    let (_, frame) = line.split_once('┌').unwrap();
    let (inside, _) = frame.split_once('┐').unwrap();
    width(inside) + 2
}

#[test]
fn no_color_preserves_text_selection_focus_errors_and_audio_origin() {
    let temp = tempdir().unwrap();
    let profile = temp.path().to_owned();
    Library::new(profile.clone())
        .install(&fixtures().join("edition"))
        .unwrap();
    let mut app = App::new(profile, Language::En, true).unwrap();
    let mut terminal = Terminal::new(TestBackend::new(80, 24)).unwrap();
    let layout = VerseLayout::new(false);
    let cap = ColorLevel::detect(|key| {
        match key {
            "NO_COLOR" => Some("1"),
            "COLORTERM" => Some("truecolor"),
            "TERM" => Some("xterm-256color"),
            _ => None,
        }
        .map(Into::into)
    });
    let (theme, _) = Theme::select(Some(Path::new("mushaf")));
    let styles = theme.styles(cap);
    let has_no_colors = |buffer: &Buffer| {
        assert!(
            buffer
                .content()
                .iter()
                .all(|cell| cell.fg == Color::Reset && cell.bg == Color::Reset)
        );
    };
    draw_with_styles(&mut terminal, &mut app, &layout, &styles);
    let buffer = terminal.backend().buffer();
    let text = buffer_text(buffer);
    for label in ["◆ Saleh", "Quran", "Offline", "c Resume", "? help"] {
        assert!(text.contains(label), "{text}");
    }
    has_no_colors(buffer);
    assert_eq!(buffer[(2, 1)].symbol(), "─");
    assert_eq!(buffer[(3, 2)].symbol(), "/");
    assert_eq!(buffer[(2, 4)].symbol(), "▌");
    assert!(buffer[(2, 4)].modifier.contains(Modifier::REVERSED));
    assert!(buffer[(36, 4)].modifier.contains(Modifier::REVERSED));

    press(&mut app, KeyCode::Char('l'));
    draw_with_styles(&mut terminal, &mut app, &layout, &styles);
    press(&mut app, KeyCode::Char('/'));
    press(&mut app, KeyCode::End);
    press(&mut app, KeyCode::Enter);
    draw_with_styles(&mut terminal, &mut app, &layout, &styles);
    let buffer = terminal.backend().buffer();
    let text = buffer_text(buffer);
    assert!(text.contains("Could not complete the action"), "{text}");
    assert!(text.contains("--offline"), "{text}");
    has_no_colors(buffer);

    let messages = Messages::new(Language::En);
    for (streaming, origin) in [(false, "Local"), (true, "Stream")] {
        let player = PlayerView {
            session: 1,
            position: Duration::ZERO,
            preview: None,
            info: Default::default(),
            paused: false,
            streaming,
            title: "Sample recording".into(),
            surah: "Al-Fatihah".into(),
            ayah: None,
            queue: 0,
            tracks: Default::default(),
            repeat: Default::default(),
            speed: 1.0,
        };
        terminal
            .draw(|frame| {
                let area = frame.area();
                let mut ui = Ui::new(frame, &messages, &layout, &styles);
                player::controls(&mut ui, area, &player);
            })
            .unwrap();
        let buffer = terminal.backend().buffer();
        assert!(buffer_text(buffer).contains(&format!("Playing · {origin}")));
        has_no_colors(buffer);
    }
}

#[test]
fn renders_library_styles_in_each_builtin_and_indexed_color() {
    let temp = tempdir().unwrap();
    let profile = temp.path().to_owned();
    Library::new(profile.clone())
        .install(&fixtures().join("edition"))
        .unwrap();
    let mut app = App::new(profile, Language::En, true).unwrap();
    let mut terminal = Terminal::new(TestBackend::new(80, 24)).unwrap();
    let layout = VerseLayout::new(false);
    let mut output = String::new();
    for (id, cap) in [
        ("saleh-night", ColorLevel::TrueColor),
        ("saleh-night", ColorLevel::Ansi256),
        ("saleh-day", ColorLevel::TrueColor),
        ("mushaf", ColorLevel::TrueColor),
        ("high-contrast", ColorLevel::TrueColor),
        ("terminal", ColorLevel::Ansi16),
        ("monochrome", ColorLevel::Monochrome),
    ] {
        let (theme, warning) = Theme::select(Some(Path::new(id)));
        assert!(warning.is_none());
        let styles = theme.styles(cap);
        draw_with_styles(&mut terminal, &mut app, &layout, &styles);
        let buffer = terminal.backend().buffer();
        writeln!(output, "{id} ({cap:?})").unwrap();
        let content_row = if styles.flat { 2 } else { 1 };
        for (label, position) in [
            ("Base", (0, 0)),
            ("Title", (2, 0)),
            ("Current tab", (10, 0)),
            ("Separator", (2, 1)),
            ("List focus", (2, content_row)),
            ("Selected row", (2, content_row + 2)),
            ("Selected hint", (74, content_row + 2)),
            ("Idle dock", (2, 22)),
            ("Read button", (2, 21)),
            ("Listen button", (9, 21)),
        ] {
            let cell = &buffer[position];
            writeln!(
                output,
                "  {label:14} {:?}  fg {:<8} bg {:<8} {:?}",
                cell.symbol(),
                cell.fg,
                cell.bg,
                cell.modifier
            )
            .unwrap();
        }
        output.push('\n');
    }
    insta::assert_snapshot!("library_theme_styles", output);
}

#[test]
fn renders_chip_focus_and_padded_backgrounds_at_minimum_width() {
    let temp = tempdir().unwrap();
    let profile = temp.path().to_owned();
    Library::new(profile.clone())
        .install(&fixtures().join("edition"))
        .unwrap();
    let layout = VerseLayout::new(false);
    for (name, level) in [
        ("color", ColorLevel::TrueColor),
        (
            "no_color",
            ColorLevel::detect(|key| (key == "NO_COLOR").then(|| "1".into())),
        ),
    ] {
        let styles = Theme::default().styles(level);
        let mut app = App::new(profile.clone(), Language::En, false).unwrap();
        let mut terminal = Terminal::new(TestBackend::new(28, 12)).unwrap();
        draw_with_styles(&mut terminal, &mut app, &layout, &styles);
        press(&mut app, KeyCode::BackTab);
        draw_with_styles(&mut terminal, &mut app, &layout, &styles);
        let buffer = terminal.backend().buffer();
        // The filter row sits above the list, so Shift+Tab reaches it first.
        let field = &buffer[(3, 1)];
        let text = buffer_text(buffer);
        assert_eq!(buffer[(2, 1)].symbol(), "/", "{text}");
        if level == ColorLevel::Monochrome {
            assert_eq!(buffer[(1, 1)].symbol(), "{", "{text}");
            assert_eq!(buffer[(26, 1)].symbol(), "}", "{text}");
            assert!(!field.modifier.contains(Modifier::UNDERLINED));
        } else {
            assert!(!text.contains(['[', ']', '{', '}']), "{text}");
            assert_eq!(field.bg, styles.raised.bg.unwrap());
            assert!(field.modifier.contains(Modifier::UNDERLINED));
        }
        insta::assert_snapshot!(format!("chip_focus_{name}_28x12"), terminal.backend());
    }
}

#[test]
fn renders_library_reader_listen_bookmarks_and_help_at_supported_sizes() {
    let temp = tempdir().unwrap();
    let profile = temp.path();
    let library = Library::new(profile.to_owned());
    for name in ["edition", "translation-a"] {
        library.install(&fixtures().join(name)).unwrap();
    }
    let recording = profile.join("recordings/1");
    std::fs::create_dir_all(&recording).unwrap();
    let recording_fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/recording");
    for file in ["audio.wav", "manifest.json"] {
        std::fs::copy(recording_fixture.join(file), recording.join(file)).unwrap();
    }

    let layout = VerseLayout::new(false);
    let mut setup = App::new(profile.to_owned(), Language::En, true).unwrap();
    let mut terminal = Terminal::new(TestBackend::new(80, 24)).unwrap();
    draw_screen(&mut terminal, &mut setup, &layout);
    press(&mut setup, KeyCode::Enter);
    draw_screen(&mut terminal, &mut setup, &layout);
    press(&mut setup, KeyCode::Char('m'));
    draw_screen(&mut terminal, &mut setup, &layout);
    for ch in "Morning reading".chars() {
        press(&mut setup, KeyCode::Char(ch));
    }
    press(&mut setup, KeyCode::Enter);
    assert_eq!(Bookmarks::new(profile).list().unwrap().len(), 1);

    for (width, height) in [(160, 40), (120, 30), (80, 24), (46, 18), (28, 12)] {
        let mut app = App::new(profile.to_owned(), Language::En, true).unwrap();
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        draw_screen(&mut terminal, &mut app, &layout);
        insta::assert_snapshot!(format!("library_{width}x{height}"), terminal.backend());

        for (screen, key) in [
            ("reader", KeyCode::Enter),
            ("listen", KeyCode::Char('l')),
            ("bookmarks", KeyCode::Char('b')),
            ("help", KeyCode::Char('?')),
        ] {
            press(&mut app, key);
            draw_screen(&mut terminal, &mut app, &layout);
            insta::assert_snapshot!(format!("{screen}_{width}x{height}"), terminal.backend());
            press(&mut app, KeyCode::Esc);
            draw_screen(&mut terminal, &mut app, &layout);
        }
    }
}

/// Writes an Arabic edition and a translation that cover all 114 surahs.
fn write_full_editions(root: &Path) -> [PathBuf; 2] {
    use sha2::{Digest, Sha256};

    let editions = [
        ("example-uthmani", "1.1", "arabic_text", "ar"),
        ("example-translation", "2", "translation", "id"),
    ];
    editions.map(|(id, revision, kind, language)| {
        let directory = root.join(id);
        std::fs::create_dir_all(&directory).unwrap();
        let mut verses = Vec::new();
        for number in 1..=114_u16 {
            let surah = saleh_reader::SurahId::try_from(number).unwrap();
            for ayah in 1..=saleh_reader::VerseNumbering::Kufan.verse_count(surah) {
                let text = if kind == "arabic_text" {
                    format!("نَصٌّ تَجْرِيبِيٌّ {ayah}")
                } else {
                    format!("Contoh terjemahan ayat {number}:{ayah}")
                };
                verses.push(serde_json::json!({"surah": number, "ayah": ayah, "text": text}));
            }
        }
        let verses = serde_json::to_vec(&verses).unwrap();
        let mut manifest = serde_json::json!({
            "schema_version": 1,
            "provider": "saleh-test",
            "id": id,
            "revision": revision,
            "attribution": {
                "publisher": "Saleh test data",
                "source_url": "https://example.invalid/saleh-test-data",
                "license_url": "https://example.invalid/saleh-test-data",
                "notice": "Synthetic text created for software tests."
            },
            "kind": kind,
            "language": language,
            "numbering": "kufan",
            "first_surah": 1,
            "last_surah": 114,
            "verses_sha256": format!("{:x}", Sha256::digest(&verses)),
        });
        if kind == "translation" {
            manifest["translator"] = "Example translator".into();
        }
        std::fs::write(directory.join("verses.json"), verses).unwrap();
        std::fs::write(
            directory.join("manifest.json"),
            serde_json::to_vec_pretty(&manifest).unwrap(),
        )
        .unwrap();
        directory
    })
}

/// A profile with every surah, a recording of Al-Fatihah, and bookmarks in surahs 1 and 2.
fn full_library_profile(root: &Path) -> PathBuf {
    let profile = root.join("profile");
    let library = Library::new(profile.clone());
    for edition in write_full_editions(&root.join("editions")) {
        library.install(&edition).unwrap();
    }
    let recording = profile.join("recordings/1");
    std::fs::create_dir_all(&recording).unwrap();
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/recording");
    for file in ["audio.wav", "manifest.json"] {
        std::fs::copy(fixture.join(file), recording.join(file)).unwrap();
    }
    let (arabic, translation) = library.active_sources(true).unwrap();
    let arabic =
        crate::bookmarks::OpenedEdition::open(arabic, saleh_reader::EditionKind::ArabicText)
            .unwrap();
    let translation = translation.map(|source| {
        crate::bookmarks::OpenedEdition::open(source, saleh_reader::EditionKind::Translation)
            .unwrap()
    });
    for (name, surah, ayah) in [("Pagi", 1, 5), ("Kursi", 2, 255)] {
        let surah = saleh_reader::SurahId::try_from(surah).unwrap();
        let reference =
            saleh_reader::VerseRef::new(saleh_reader::VerseNumbering::Kufan, surah, ayah).unwrap();
        Bookmarks::new(&profile)
            .save_verse(name, reference, &arabic, translation.as_ref())
            .unwrap();
    }
    profile
}

#[test]
fn library_lists_every_surah_with_marks_and_shows_details_from_80_columns() {
    let temp = tempdir().unwrap();
    let profile = full_library_profile(temp.path());
    let layout = VerseLayout::new(false);
    for (width, height) in [(120, 30), (80, 24), (28, 12)] {
        let mut app = App::new(profile.clone(), Language::Id, true).unwrap();
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        let output = screen(&mut terminal, &mut app, &layout);
        assert!(output.contains("/ Cari nama, arti, atau"), "{output}");
        assert!(output.contains("▌  1  Al-Fatihah"), "{output}");
        assert_eq!(output.contains("♪●    7"), width >= 80, "{output}");
        assert_eq!(output.contains("●  286"), width >= 80, "{output}");
        assert_eq!(
            output.contains("Pembukaan · Makkiyah · 7 ayat"),
            width >= 80,
            "{output}"
        );
        assert_eq!(
            output.contains("♪ 1 rekaman lokal"),
            width >= 80,
            "{output}"
        );
        assert_eq!(
            output.contains("Example Uthmani · 1.1") && output.contains("Example Translation · ID"),
            width >= 80,
            "{output}"
        );
        assert!(!output.contains("example-uthmani"), "{output}");
        assert!(
            !output
                .split(|ch: char| !ch.is_ascii_hexdigit())
                .any(|word| word.len() >= 16),
            "{output}"
        );
        insta::assert_snapshot!(format!("library_full_{width}x{height}"), terminal.backend());
    }
}

#[test]
fn library_resume_card_reopens_the_last_verse_read() {
    let temp = tempdir().unwrap();
    let profile = full_library_profile(temp.path());
    let layout = VerseLayout::new(false);
    let mut app = App::new(profile.clone(), Language::Id, true).unwrap();
    let mut terminal = Terminal::new(TestBackend::new(80, 24)).unwrap();
    let output = screen(&mut terminal, &mut app, &layout);
    assert!(!output.contains("Lanjutkan  Al-"), "{output}");

    app.on_key(KeyEvent::new(KeyCode::Char('p'), KeyModifiers::CONTROL));
    for ch in "2:255".chars() {
        press(&mut app, KeyCode::Char(ch));
    }
    press(&mut app, KeyCode::Enter);
    let output = screen(&mut terminal, &mut app, &layout);
    assert!(output.contains("Ayat 255/286"), "{output}");
    assert!(app.save_reading_position(std::time::Instant::now(), true));
    press(&mut app, KeyCode::Esc);
    let output = screen(&mut terminal, &mut app, &layout);
    assert!(output.contains("Lanjutkan  Al-Baqarah 2:255"), "{output}");
    drop(app);

    // A new session reads the position from the profile and opens it.
    rusqlite::Connection::open(profile.join("bookmarks.sqlite3"))
        .unwrap()
        .execute("UPDATE last_read SET read_at = 1797082800", [])
        .unwrap();
    let now = chrono::DateTime::parse_from_rfc3339("2026-12-13T08:00:00+08:00").unwrap();
    for (width, height) in [(120, 30), (80, 24), (28, 12)] {
        let mut app = App::new(profile.clone(), Language::Id, true).unwrap();
        app.set_clock(now);
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        let output = screen(&mut terminal, &mut app, &layout);
        assert_eq!(
            output.contains("Lanjutkan  Al-Baqarah 2:255 · kemarin 21.40"),
            height >= 14,
            "{output}"
        );
        insta::assert_snapshot!(
            format!("library_resume_{width}x{height}"),
            terminal.backend()
        );
    }
    let mut app = App::new(profile.clone(), Language::Id, true).unwrap();
    screen(&mut terminal, &mut app, &layout);
    press(&mut app, KeyCode::BackTab);
    press(&mut app, KeyCode::BackTab);
    press(&mut app, KeyCode::Enter);
    let output = screen(&mut terminal, &mut app, &layout);
    assert!(
        output.contains("Al-Baqarah · Sapi Betina") && output.contains("Ayat 255/286"),
        "{output}"
    );
}

#[test]
fn profiles_without_a_reading_position_still_open_bookmarks() {
    let temp = tempdir().unwrap();
    let profile = full_library_profile(temp.path());
    let bookmarks = Bookmarks::new(&profile);
    assert!(bookmarks.last_read().unwrap().is_none());
    assert_eq!(bookmarks.list().unwrap().len(), 2);
    let layout = VerseLayout::new(false);
    let mut app = App::new(profile, Language::Id, true).unwrap();
    let mut terminal = Terminal::new(TestBackend::new(80, 24)).unwrap();
    let output = screen(&mut terminal, &mut app, &layout);
    assert!(!output.contains("Lanjutkan  Al-"), "{output}");
}

#[test]
fn library_filter_matches_names_meanings_and_numbers() {
    let temp = tempdir().unwrap();
    let profile = full_library_profile(temp.path());
    let layout = VerseLayout::new(false);
    let mut app = App::new(profile, Language::Id, true).unwrap();
    let mut terminal = Terminal::new(TestBackend::new(120, 30)).unwrap();
    for (query, expected, count) in [
        ("sapi", "▌  2  Al-Baqarah", "1 surah"),
        ("cow", "▌  2  Al-Baqarah", "1 surah"),
        ("114", "▌114  An-Nas", "1 surah"),
        ("al-a", "▌  6  Al-An'am", "surah"),
    ] {
        press(&mut app, KeyCode::Char('/'));
        for ch in query.chars() {
            press(&mut app, KeyCode::Char(ch));
        }
        let output = screen(&mut terminal, &mut app, &layout);
        assert!(output.contains(expected), "{query}: {output}");
        assert!(output.contains(count), "{query}: {output}");
        press(&mut app, KeyCode::Esc);
    }
    press(&mut app, KeyCode::Char('/'));
    for ch in "zzz".chars() {
        press(&mut app, KeyCode::Char(ch));
    }
    let output = screen(&mut terminal, &mut app, &layout);
    assert!(output.contains("Tidak ada surah yang cocok"), "{output}");
}

#[test]
fn help_lists_active_commands_and_effective_shortcuts_by_category_on_each_page() {
    let temp = tempdir().unwrap();
    let profile = temp.path().to_owned();
    Library::new(profile.clone())
        .install(&fixtures().join("edition"))
        .unwrap();
    std::fs::write(
        profile.join("keys.toml"),
        r#"
        "help.show" = "H"
        "reader.mark" = ["x", "Ctrl+Shift+M"]
        "navigation.down" = []
        "#,
    )
    .unwrap();
    let mut app = App::new(profile, Language::En, true).unwrap();
    let mut terminal = Terminal::new(TestBackend::new(120, 30)).unwrap();
    let layout = VerseLayout::new(false);

    for key in [
        None,
        Some(KeyCode::Enter),
        Some(KeyCode::Char('l')),
        Some(KeyCode::Char('b')),
    ] {
        if let Some(key) = key {
            press(&mut app, key);
        }
        draw_screen(&mut terminal, &mut app, &layout);
        let expected = {
            let view = app.view(true);
            assert!(matches!(
                (key, view.page),
                (None, Page::Home(_))
                    | (Some(KeyCode::Enter), Page::Reading(_))
                    | (Some(KeyCode::Char('l')), Page::Listen(_))
                    | (Some(KeyCode::Char('b')), Page::Bookmarks(_))
            ));
            let mut groups = BTreeMap::new();
            for command in view.context.active_commands() {
                let keys = view
                    .keymap
                    .keys_for(command.id, &view.context)
                    .map(display_key)
                    .collect::<Vec<_>>();
                groups
                    .entry(command.category)
                    .or_insert_with(|| {
                        (
                            command.category.title(view.messages).into_owned(),
                            Vec::new(),
                        )
                    })
                    .1
                    .push((command.title(view.messages).into_owned(), keys));
            }
            groups.into_values().collect::<Vec<_>>()
        };

        press(&mut app, KeyCode::Char('H'));
        let output = screen(&mut terminal, &mut app, &layout);
        assert!(dialog_width(&output, "Help") <= 60, "{output}");
        let Some(Dialog::Text(text)) = app.view(true).dialog else {
            panic!("missing help for {key:?}");
        };
        let mut lines = Vec::new();
        for (heading, entries) in &expected {
            lines.push(heading.clone());
            for (title, keys) in entries {
                let keys = keys.join(" ");
                let keys = shorten(&keys, 12);
                lines.push(format!("{keys:<12} {title}"));
            }
        }
        assert_eq!(text.body, lines.join("\n"), "{key:?}");

        if key == Some(KeyCode::Enter) {
            assert!(text.body.contains("\nx            Bookmark ayah\n"));
            assert!(!text.body.contains("Ctrl+Shift+M"));
            assert!(text.body.contains("\n             Down\n"));
            terminal.backend_mut().resize(28, 12);
            draw_screen(&mut terminal, &mut app, &layout);
            press(&mut app, KeyCode::End);
            let narrow = screen(&mut terminal, &mut app, &layout);
            assert!(
                narrow.contains("Help") && !narrow.contains(" Close "),
                "{narrow}"
            );
            terminal.backend_mut().resize(120, 30);
        }
        press(&mut app, KeyCode::Esc);
        if key.is_some() {
            press(&mut app, KeyCode::Esc);
        }
        draw_screen(&mut terminal, &mut app, &layout);
    }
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
    let output = screen(&mut terminal, &mut app, &layout);
    assert!(output.contains("Cari di MP3Quran"), "{output}");
    press(&mut app, KeyCode::End);
    press(&mut app, KeyCode::Enter);
    for c in "qari contoh".chars() {
        assert!(matches!(press(&mut app, KeyCode::Char(c)), Effect::None));
    }
    assert!(screen(&mut terminal, &mut app, &layout).contains("qari contoh"));
    press(&mut app, KeyCode::Esc);
    press(&mut app, KeyCode::Esc);
    assert!(screen(&mut terminal, &mut app, &layout).contains("Rekaman lokal"));

    let mut app = App::new(profile.clone(), Language::Id, true).unwrap();
    press(&mut app, KeyCode::Char('l'));
    press(&mut app, KeyCode::Char('/'));
    press(&mut app, KeyCode::End);
    press(&mut app, KeyCode::Enter);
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
    assert!(output.contains("▌  1  Al-Fatihah"), "{output}");
    assert!(output.contains("Active editions"), "{output}");
    press(&mut app, KeyCode::Enter);
    press(&mut app, KeyCode::Down);
    let output = screen(&mut terminal, &mut app, &layout);
    assert!(output.contains("Ayah 2/7"), "{output}");
    assert!(output.contains("Contoh A ayat 2"), "{output}");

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
    assert!(output.contains("Ayah 2/7"), "{output}");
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

    press(&mut app, KeyCode::Char('s'));
    let output = screen(&mut terminal, &mut app, &layout);
    assert!(output.contains("Example translator B"), "{output}");
    assert!(output.contains("Example publisher B"), "{output}");
    press(&mut app, KeyCode::Esc);
    terminal.backend_mut().resize(31, 12);
    let narrow = screen(&mut terminal, &mut app, &layout);
    assert!(
        narrow.contains("Al-Fatihah") && narrow.contains("2/7"),
        "{narrow}"
    );
    assert!(narrow.lines().next().unwrap().ends_with("? "), "{narrow}");
    press(&mut app, KeyCode::PageDown);
    let scrolled = screen(&mut terminal, &mut app, &layout);
    assert!(
        !scrolled.contains("2/7") && scrolled.contains("Contoh B ayat"),
        "{scrolled}"
    );

    press(&mut app, KeyCode::Esc);
    press(&mut app, KeyCode::Char('b'));
    press(&mut app, KeyCode::Enter);
    terminal.backend_mut().resize(65, 16);
    let reopened = screen(&mut terminal, &mut app, &layout);
    assert!(reopened.contains("Bookmark · morning"), "{reopened}");
    assert!(reopened.contains("Ayah 2/7"), "{reopened}");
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
    press(&mut app, KeyCode::End);
    let recovery = screen(&mut terminal, &mut app, &layout);
    assert!(recovery.contains("saleh quran install DIR"), "{recovery}");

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
    assert!(screen(&mut terminal, &mut app, &layout).contains("▌  1  Al-Fatihah"));

    for query in ["al fatihah", "001"] {
        press(&mut app, KeyCode::Char('/'));
        for ch in query.chars() {
            press(&mut app, KeyCode::Char(ch));
        }
        press(&mut app, KeyCode::Enter);
        let output = screen(&mut terminal, &mut app, &layout);
        assert!(output.contains("Ayah 1/7"), "{output}");
        press(&mut app, KeyCode::Esc);
    }
    press(&mut app, KeyCode::Enter);

    press(&mut app, KeyCode::Char('g'));
    press(&mut app, KeyCode::Char('8'));
    press(&mut app, KeyCode::Enter);
    let output = screen(&mut terminal, &mut app, &layout);
    assert!(output.contains("Enter a number from 1 to 7."), "{output}");
    assert!(output.contains("Ayah 1/7"), "{output}");

    press(&mut app, KeyCode::Backspace);
    press(&mut app, KeyCode::Char('7'));
    press(&mut app, KeyCode::Enter);
    let output = screen(&mut terminal, &mut app, &layout);
    assert!(output.contains("Ayah 7/7"), "{output}");
}

#[test]
fn opens_palette_results_and_runs_localized_commands() {
    let temp = tempdir().unwrap();
    let profile = temp.path();
    Library::new(profile.to_owned())
        .install(&fixtures().join("edition"))
        .unwrap();
    let layout = VerseLayout::new(false);
    let mut app = App::new(profile.to_owned(), Language::Id, true).unwrap();
    let mut terminal = Terminal::new(TestBackend::new(120, 30)).unwrap();
    draw_screen(&mut terminal, &mut app, &layout);

    let quick_open = KeyEvent::new(KeyCode::Char('p'), KeyModifiers::CONTROL);
    app.on_key(quick_open);
    draw_screen(&mut terminal, &mut app, &layout);
    insta::assert_snapshot!("quick_open_120x30", terminal.backend());

    for ch in "1:2".chars() {
        press(&mut app, KeyCode::Char(ch));
    }
    press(&mut app, KeyCode::Enter);
    let output = screen(&mut terminal, &mut app, &layout);
    assert!(output.contains("Ayat 2/7"), "{output}");

    press(&mut app, KeyCode::Char(':'));
    draw_screen(&mut terminal, &mut app, &layout);
    insta::assert_snapshot!("commands_120x30", terminal.backend());
    for ch in "ter".chars() {
        press(&mut app, KeyCode::Char(ch));
    }
    terminal.backend_mut().resize(28, 12);
    draw_screen(&mut terminal, &mut app, &layout);
    insta::assert_snapshot!("commands_search_28x12", terminal.backend());
    press(&mut app, KeyCode::Enter);
    let output = screen(&mut terminal, &mut app, &layout);
    assert!(output.contains("┌ Terjemahan"), "{output}");
    press(&mut app, KeyCode::Esc);

    press(&mut app, KeyCode::Char('g'));
    press(&mut app, KeyCode::Char('3'));
    draw_screen(&mut terminal, &mut app, &layout);
    insta::assert_snapshot!("quick_open_ayah_28x12", terminal.backend());
    press(&mut app, KeyCode::Enter);
    let output = screen(&mut terminal, &mut app, &layout);
    assert!(
        output.contains("3/7") && output.contains("▌  3"),
        "{output}"
    );

    press(&mut app, KeyCode::Esc);
    draw_screen(&mut terminal, &mut app, &layout);
    app.on_key(quick_open);
    press(&mut app, KeyCode::Enter);
    let output = screen(&mut terminal, &mut app, &layout);
    assert!(
        output.contains("3/7") && output.contains("▌  3"),
        "{output}"
    );
}

#[test]
fn previews_a_theme_restores_it_on_escape_and_keeps_the_choice_after_reopening() {
    let temp = tempdir().unwrap();
    let profile = temp.path().join("profile");
    let mut app = App::new(profile.clone(), Language::Id, true).unwrap();
    let layout = VerseLayout::new(false);
    let mut terminal = Terminal::new(TestBackend::new(120, 30)).unwrap();
    draw_screen(&mut terminal, &mut app, &layout);
    let cap = ColorLevel::TrueColor;
    let before = app.styles(cap).base.bg;

    for close in [KeyCode::Esc, KeyCode::Enter] {
        press(&mut app, KeyCode::F(10));
        press(&mut app, KeyCode::Right);
        press(&mut app, KeyCode::F(1));
        for ch in ">tema".chars() {
            press(&mut app, KeyCode::Char(ch));
        }
        assert!(screen(&mut terminal, &mut app, &layout).contains("Ganti tema"));
        press(&mut app, KeyCode::Enter);
        for ch in "siang".chars() {
            press(&mut app, KeyCode::Char(ch));
        }
        let preview = app.styles(cap);
        assert_ne!(preview.base.bg, before);
        draw_with_styles(&mut terminal, &mut app, &layout, &preview);
        if close == KeyCode::Esc {
            insta::assert_snapshot!("theme_preview_120x30", terminal.backend());
        }
        press(&mut app, close);
        let expected = if close == KeyCode::Esc {
            before
        } else {
            preview.base.bg
        };
        assert_eq!(app.styles(cap).base.bg, expected);
        draw_screen(&mut terminal, &mut app, &layout);
    }
    let chosen = app.styles(cap).base.bg;
    let settings = std::fs::read_to_string(profile.join("settings.toml")).unwrap();
    assert!(settings.contains("theme = \"saleh-day\""), "{settings}");
    let reopened = App::new(profile, Language::Id, true).unwrap();
    assert_eq!(reopened.styles(cap).base.bg, chosen);
}

#[test]
fn sizes_input_dialogs_to_the_field_and_actions() {
    let temp = tempdir().unwrap();
    let profile = temp.path().to_owned();
    Library::new(profile.clone())
        .install(&fixtures().join("edition"))
        .unwrap();
    let layout = VerseLayout::new(false);
    let mut app = App::new(profile, Language::En, false).unwrap();
    let mut terminal = Terminal::new(TestBackend::new(120, 30)).unwrap();
    draw_screen(&mut terminal, &mut app, &layout);
    press(&mut app, KeyCode::Enter);
    press(&mut app, KeyCode::Char('m'));
    let output = screen(&mut terminal, &mut app, &layout);
    assert!(dialog_width(&output, "Bookmark name") < 40, "{output}");
    let mut rows = output
        .lines()
        .skip_while(|line| !line.contains("┌ Bookmark name"));
    rows.next().unwrap();
    let field = rows.next().unwrap();
    assert!(
        field.contains("Bookmark name") && !field.contains('{'),
        "{output}"
    );
    let actions = rows.next().unwrap();
    assert!(
        actions.contains(" Save ") && actions.contains(" Cancel "),
        "{output}"
    );
    assert!(rows.next().unwrap().contains('└'), "{output}");

    terminal.backend_mut().resize(28, 12);
    let narrow = screen(&mut terminal, &mut app, &layout);
    assert!(
        !narrow.contains('{') && narrow.contains(" Save ") && narrow.contains(" Cancel "),
        "{narrow}"
    );
}

#[test]
fn fits_the_editions_and_source_dialogs_to_their_content_in_both_languages() {
    let temp = tempdir().unwrap();
    let profile = temp.path().to_owned();
    Library::new(profile.clone())
        .install(&fixtures().join("edition"))
        .unwrap();
    let layout = VerseLayout::new(false);

    for (language, editions, sources, close) in [
        (Language::En, "Editions", "Source and License", "Close"),
        (Language::Id, "Edisi", "Sumber dan Lisensi", "Tutup"),
    ] {
        let mut app = App::new(profile.clone(), language, true).unwrap();
        let mut terminal = Terminal::new(TestBackend::new(120, 30)).unwrap();
        draw_screen(&mut terminal, &mut app, &layout);
        press(&mut app, KeyCode::Char('e'));
        let output = screen(&mut terminal, &mut app, &layout);
        assert!(dialog_width(&output, editions) <= 56, "{output}");
        assert!(output.contains("#1 synthetic-example"), "{output}");
        press(&mut app, KeyCode::Esc);

        press(&mut app, KeyCode::Enter);
        press(&mut app, KeyCode::Char('s'));
        let output = screen(&mut terminal, &mut app, &layout);
        assert!(dialog_width(&output, sources) <= 60, "{output}");
        assert!(
            output.contains("https://example.invalid/saleh-test-data"),
            "{output}"
        );
        terminal.backend_mut().resize(28, 12);
        let output = screen(&mut terminal, &mut app, &layout);
        assert!(dialog_width(&output, sources) <= 28, "{output}");
        assert!(output.contains(&format!(" {close} ")), "{output}");
    }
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

#[test]
fn presents_affordances_at_size_breakpoints_in_both_languages() {
    let temp = tempdir().unwrap();
    Library::new(temp.path().to_owned())
        .install(&fixtures().join("edition"))
        .unwrap();
    let layout = VerseLayout::new(false);
    for language in [Language::En, Language::Id] {
        let (read, listen, actions, ayahs, reader_position) = match language {
            Language::En => (" Read ", " Listen ", " Actions ", "Ayahs", "Ayah 1/7"),
            Language::Id => (" Baca ", " Dengar ", " Aksi ", "Daftar ayat", "Ayat 1/7"),
        };
        let mut app = App::new(temp.path().to_owned(), language, true).unwrap();
        let mut terminal = Terminal::new(TestBackend::new(28, 12)).unwrap();
        for (width, height) in [
            (120, 30),
            (96, 18),
            (95, 18),
            (80, 24),
            (60, 24),
            (59, 24),
            (46, 18),
            (28, 12),
        ] {
            terminal.backend_mut().resize(width, height);
            let home = screen(&mut terminal, &mut app, &layout);
            // Below 80 columns the list stands alone, as in the design; Enter and l still work.
            assert_eq!(
                home.contains(read) && home.contains(listen),
                width >= 80,
                "{home}"
            );
            assert_eq!(home.contains("≡ Quran"), width < 60, "{home}");
            assert!(home.lines().next().unwrap().contains("◆ Saleh"), "{home}");
            assert_eq!(
                home.lines().next().unwrap().contains("Ctrl+P"),
                width >= 80,
                "{home}"
            );
            let resume = if matches!(language, Language::Id) {
                "c Lanjutkan"
            } else {
                "c Resume"
            };
            assert!(home.contains(resume), "{home}");
            let hint = if matches!(language, Language::Id) {
                "? bantuan"
            } else {
                "? help"
            };
            assert_eq!(home.contains(hint), height >= 16, "{home}");
            assert!(home.contains("/ ") && home.contains("▌  1"), "{home}");
            press(&mut app, KeyCode::Enter);
            let reading = screen(&mut terminal, &mut app, &layout);
            let navigator = format!("{ayahs} · Al-Fatihah");
            assert_eq!(reading.contains(&navigator), width >= 120, "{reading}");
            assert!(reading.contains("▌  1"), "{reading}");
            assert!(!reading.contains(actions), "{reading}");
            if width < 46 {
                assert!(reading.contains("1/7"), "{reading}");
            } else {
                assert!(reading.contains(reader_position), "{reading}");
            }
            if width == 28 {
                press(&mut app, KeyCode::Down);
                terminal.backend_mut().resize(26, 9);
                let minimum = screen(&mut terminal, &mut app, &layout);
                assert!(minimum.contains("28×12"), "{minimum}");
                terminal.backend_mut().resize(28, 12);
                let restored = screen(&mut terminal, &mut app, &layout);
                assert!(
                    restored.contains("2/7") && restored.contains("▌  2"),
                    "{restored}"
                );
            }
            press(&mut app, KeyCode::Esc);
        }
    }
}

#[test]
fn clamps_seek_coordinates_and_cancels_a_drag_when_the_session_changes() {
    use std::time::Duration;

    use ratatui::layout::Rect;

    use super::hit::{FrameMap, Pointer, SeekBar};

    let bar = SeekBar {
        area: Rect::new(10, 1, 13, 1),
        session: 1,
        duration: Duration::from_secs(12),
    };
    let mut map = FrameMap::default();
    map.area = bar.area;
    map.seek_bar(bar);
    let mut pointer = Pointer::default();
    pointer.start_drag(bar, 14);
    assert_eq!(pointer.preview(), Some(Duration::from_secs(4)));
    pointer.drag(1);
    assert_eq!(pointer.preview(), Some(Duration::ZERO));
    pointer.drag(80);
    assert_eq!(pointer.preview(), Some(bar.duration));
    assert_eq!(pointer.release(90), Some((bar.session, bar.duration)));
    assert_eq!(pointer.release(90), None);

    pointer.start_drag(bar, 14);
    let mut replacement = FrameMap::default();
    replacement.area = map.area;
    replacement.seek_bar(SeekBar { session: 2, ..bar });
    pointer.redraw(&map, &replacement);
    assert_eq!(pointer.release(22), None);
}

#[test]
fn rewraps_a_scrolled_text_using_its_current_paragraph_and_offset() {
    use super::ui::text_view::Scroll;

    let layout = VerseLayout::new(false);
    let paragraph = "Some words to wrap at two widths without changing the reading position.";
    let mut scroll = Scroll::default();
    let anchors = |width| {
        layout
            .anchored_lines(paragraph, width, false)
            .into_iter()
            .map(|(start, _)| (1, start))
            .collect::<Vec<_>>()
    };
    let narrow = anchors(10);
    assert_eq!(scroll.visible(narrow.clone(), 2).start, 0);
    scroll.scroll(4);
    let expected = narrow[4];
    let wide = anchors(23);
    let visible = scroll.visible(wide.clone(), 2);
    assert!(wide[visible.start] <= expected && expected < wide[visible.start + 1]);
    assert_eq!(scroll.visible(narrow, 2).start, 4);
}

fn open_ayah(app: &mut App, reference: &str) {
    app.on_key(KeyEvent::new(KeyCode::Char('p'), KeyModifiers::CONTROL));
    for ch in reference.chars() {
        press(app, KeyCode::Char(ch));
    }
    press(app, KeyCode::Enter);
}

#[test]
fn reading_flows_several_ayahs_and_switches_the_text_view() {
    let temp = tempdir().unwrap();
    let profile = full_library_profile(temp.path());
    let mut app = App::new(profile, Language::Id, true).unwrap();
    let mut terminal = Terminal::new(TestBackend::new(120, 30)).unwrap();
    let layout = VerseLayout::new(false);
    screen(&mut terminal, &mut app, &layout);
    open_ayah(&mut app, "2:255");
    let output = screen(&mut terminal, &mut app, &layout);
    let shown = (250..=260)
        .filter(|ayah| output.contains(&format!("Contoh terjemahan ayat 2:{ayah}")))
        .count();
    assert!(shown >= 3, "{output}");
    // The active ayah sits in the upper third, with the ones before it above.
    let row = output
        .lines()
        .position(|line| line.contains("▌255●"))
        .unwrap();
    assert!((4..=12).contains(&row), "{output}");
    assert!(output.contains("Daftar ayat · Al-Baqarah"), "{output}");
    assert!(output.contains("Arab + ID"), "{output}");

    for (mode, arabic, translation) in
        [("Arab saja", true, false), ("Terjemahan saja", false, true)]
    {
        press(&mut app, KeyCode::Char('v'));
        let output = screen(&mut terminal, &mut app, &layout);
        assert!(output.contains(mode), "{output}");
        assert_eq!(output.contains("255 ﻲٌّﺒِﻳﺮِﺠْﺗَ"), arabic, "{output}");
        assert_eq!(
            output.contains("Contoh terjemahan ayat 2:255"),
            translation,
            "{output}"
        );
        assert!(output.contains("Al-Baqarah 2:255"), "{output}");
    }
    press(&mut app, KeyCode::Char('v'));
    press(&mut app, KeyCode::Char('}'));
    let output = screen(&mut terminal, &mut app, &layout);
    assert!(output.contains("Ali 'Imran 3:1"), "{output}");
    app.on_key(KeyEvent::new(KeyCode::Char('b'), KeyModifiers::CONTROL));
    let output = screen(&mut terminal, &mut app, &layout);
    assert!(!output.contains("Daftar ayat ·"), "{output}");
}

#[test]
fn reading_keeps_the_active_ayah_through_resizes() {
    let temp = tempdir().unwrap();
    let profile = full_library_profile(temp.path());
    let mut app = App::new(profile, Language::En, true).unwrap();
    let mut terminal = Terminal::new(TestBackend::new(120, 30)).unwrap();
    let layout = VerseLayout::new(false);
    screen(&mut terminal, &mut app, &layout);
    open_ayah(&mut app, "2:200");
    for (width, height) in [(120, 30), (80, 24), (46, 18), (28, 12), (160, 40), (80, 24)] {
        terminal.backend_mut().resize(width, height);
        let output = screen(&mut terminal, &mut app, &layout);
        assert!(output.contains("▌200"), "{width}x{height}\n{output}");
        assert!(output.contains("200/286"), "{width}x{height}\n{output}");
        if height >= 18 {
            assert!(
                output.contains("Contoh terjemahan ayat 2:200"),
                "{width}x{height}\n{output}"
            );
        }
    }
}

#[test]
fn follow_moves_the_active_ayah_with_the_recitation_after_a_manual_move_settles() {
    use std::time::Instant;

    let temp = tempdir().unwrap();
    let profile = temp.path().to_owned();
    let library = Library::new(profile.clone());
    for name in ["edition", "translation-a"] {
        library.install(&fixtures().join(name)).unwrap();
    }
    let mut app = App::new(profile, Language::En, true).unwrap();
    let mut terminal = Terminal::new(TestBackend::new(80, 24)).unwrap();
    let layout = VerseLayout::new(false);
    screen(&mut terminal, &mut app, &layout);
    press(&mut app, KeyCode::Enter);
    let fatihah = saleh_reader::SurahId::try_from(1).unwrap();
    let minute = Duration::from_secs(60);
    let later = || Instant::now() + Duration::from_secs(5);

    // Without Follow the recitation only marks its ayah.
    assert!(!app.recite_at(fatihah, Duration::from_secs(40), minute, later()));
    let output = screen(&mut terminal, &mut app, &layout);
    assert!(
        output.contains("Ayah 1/7") && output.contains(" ♪  5"),
        "{output}"
    );

    app.toggle_follow();
    let output = screen(&mut terminal, &mut app, &layout);
    assert!(
        output.contains("Al-Fatihah 1:5") && output.contains("▌  5"),
        "{output}"
    );
    assert!(app.recite_at(fatihah, Duration::from_secs(59), minute, later()));
    assert!(screen(&mut terminal, &mut app, &layout).contains("Al-Fatihah 1:7"));

    // A manual move holds Follow for a moment, then the recitation leads again.
    press(&mut app, KeyCode::Up);
    press(&mut app, KeyCode::Up);
    assert!(!app.recite_at(fatihah, Duration::from_secs(59), minute, Instant::now()));
    assert!(screen(&mut terminal, &mut app, &layout).contains("Al-Fatihah 1:5"));
    assert!(app.recite_at(fatihah, Duration::from_secs(59), minute, later()));
    assert!(screen(&mut terminal, &mut app, &layout).contains("Al-Fatihah 1:7"));
}
