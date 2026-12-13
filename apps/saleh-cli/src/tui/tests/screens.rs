use std::ffi::OsString;
use std::path::Path;

use ratatui::style::Color;

use crossterm::event::{KeyEvent, KeyModifiers};

use super::{
    App, ColorLevel, KeyCode, Language, Library, Terminal, TestBackend, Theme, VerseLayout,
    buffer_text, draw_screen, draw_with_styles, fixtures, press, screen, tempdir,
};
use crate::bookmarks::Bookmarks;
use crate::tui::theme::ascii_by_default;

const SIZES: [(u16, u16); 5] = [(160, 40), (120, 30), (80, 24), (46, 18), (28, 12)];
const SCREENS: [(&str, KeyCode); 4] = [
    ("reader", KeyCode::Enter),
    ("listen", KeyCode::Char('l')),
    ("bookmarks", KeyCode::Char('b')),
    ("help", KeyCode::Char('?')),
];
const UNICODE_ICONS: &[char] = &['▶', '❚', '◀', '●', '♪', '✓', '≡', '◆', '⌕', '›', '▌', '━'];

/// A profile with a Quran edition, a translation, one local recording, and one bookmark.
fn recording_profile(profile: &Path) {
    let library = Library::new(profile.to_owned());
    for name in ["edition", "translation-a"] {
        library.install(&fixtures().join(name)).unwrap();
    }
    let recording = profile.join("recordings/1");
    std::fs::create_dir_all(&recording).unwrap();
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/recording");
    for file in ["audio.wav", "manifest.json"] {
        std::fs::copy(source.join(file), recording.join(file)).unwrap();
    }
    let mut app = App::new(profile.to_owned(), Language::En, true).unwrap();
    let mut terminal = Terminal::new(TestBackend::new(80, 24)).unwrap();
    let layout = VerseLayout::new(false);
    screen(&mut terminal, &mut app, &layout);
    press(&mut app, KeyCode::Enter);
    screen(&mut terminal, &mut app, &layout);
    press(&mut app, KeyCode::Char('m'));
    screen(&mut terminal, &mut app, &layout);
    for ch in "Morning reading".chars() {
        press(&mut app, KeyCode::Char(ch));
    }
    press(&mut app, KeyCode::Enter);
    assert_eq!(Bookmarks::new(profile).list().unwrap().len(), 1);
}

/// Draws with the app's own styles, as the terminal loop does.
fn app_screen(terminal: &mut Terminal<TestBackend>, app: &mut App, layout: &VerseLayout) -> String {
    let styles = app.styles(ColorLevel::TrueColor);
    draw_with_styles(terminal, app, layout, &styles);
    buffer_text(terminal.backend().buffer())
}

fn has_digest(output: &str) -> bool {
    output
        .split(|ch: char| !ch.is_ascii_hexdigit())
        .any(|run| run.len() >= 64)
}

#[test]
fn listen_page_tabs_local_recordings_and_the_catalog_and_keeps_digests_in_details() {
    let temp = tempdir().unwrap();
    recording_profile(temp.path());
    let layout = VerseLayout::new(false);
    for (width, height) in SIZES {
        let mut app = App::new(temp.path().to_owned(), Language::Id, true).unwrap();
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        screen(&mut terminal, &mut app, &layout);
        press(&mut app, KeyCode::Char('l'));
        let output = screen(&mut terminal, &mut app, &layout);
        assert!(
            output.contains(" Lokal ") && output.contains(" Katalog "),
            "{output}"
        );
        assert!(
            output.contains("Al-Fatihah · Synthetic tone") || width < 46,
            "{output}"
        );
        assert!(!has_digest(&output), "{width}x{height}\n{output}");
        if width >= 80 {
            assert!(output.contains("Tersedia luring"), "{output}");
            assert!(output.contains("Aksi (a)"), "{output}");
        }
    }

    let mut app = App::new(temp.path().to_owned(), Language::En, true).unwrap();
    let mut terminal = Terminal::new(TestBackend::new(120, 30)).unwrap();
    screen(&mut terminal, &mut app, &layout);
    press(&mut app, KeyCode::Char('l'));
    screen(&mut terminal, &mut app, &layout);
    press(&mut app, KeyCode::Char(':'));
    screen(&mut terminal, &mut app, &layout);
    for ch in "details".chars() {
        press(&mut app, KeyCode::Char(ch));
    }
    press(&mut app, KeyCode::Enter);
    let output = screen(&mut terminal, &mut app, &layout);
    assert!(
        output.contains("SHA-256") && has_digest(&output),
        "{output}"
    );
}

#[test]
fn ascii_icons_replace_the_unicode_glyphs_and_follow_the_locale() {
    let env = |pairs: &'static [(&'static str, &'static str)]| {
        move |key: &str| {
            pairs
                .iter()
                .find(|(name, _)| *name == key)
                .map(|(_, value)| OsString::from(value))
        }
    };
    assert!(!ascii_by_default(env(&[("LANG", "en_US.UTF-8")])));
    assert!(!ascii_by_default(env(&[
        ("LC_ALL", ""),
        ("LANG", "C.utf8")
    ])));
    assert!(ascii_by_default(env(&[("LANG", "C")])));
    assert!(ascii_by_default(env(&[
        ("LC_ALL", "POSIX"),
        ("LANG", "en_US.UTF-8")
    ])));
    assert!(!ascii_by_default(env(&[])));

    let temp = tempdir().unwrap();
    recording_profile(temp.path());
    let layout = VerseLayout::new(false);
    let mut app = App::new(temp.path().to_owned(), Language::En, true).unwrap();
    let mut terminal = Terminal::new(TestBackend::new(120, 30)).unwrap();
    screen(&mut terminal, &mut app, &layout);
    app.toggle_ascii_icons();
    let mut outputs = vec![app_screen(&mut terminal, &mut app, &layout)];
    assert!(outputs[0].contains("ASCII icons on"), "{}", outputs[0]);
    for (_, key) in SCREENS {
        press(&mut app, key);
        outputs.push(app_screen(&mut terminal, &mut app, &layout));
        press(&mut app, KeyCode::Esc);
    }
    for output in &outputs {
        assert!(!output.contains(UNICODE_ICONS), "{output}");
    }
    assert!(outputs[0].contains("+ Saleh") && outputs[0].contains("|  1  Al-Fatihah"));
    insta::assert_snapshot!("ascii_reader_120x30", outputs[1]);

    app.toggle_ascii_icons();
    let output = app_screen(&mut terminal, &mut app, &layout);
    assert!(
        output.contains("◆ Saleh") && output.contains("▌  1  Al-Fatihah"),
        "{output}"
    );
}

#[test]
fn renders_every_screen_at_each_size_in_the_reference_themes() {
    let temp = tempdir().unwrap();
    recording_profile(temp.path());
    let layout = VerseLayout::new(false);
    for (id, level) in [
        ("saleh-night", ColorLevel::TrueColor),
        ("terminal", ColorLevel::Ansi16),
        ("monochrome", ColorLevel::Monochrome),
    ] {
        let (theme, warning) = Theme::select(Some(Path::new(id)));
        assert!(warning.is_none());
        let styles = theme.styles(level);
        for (width, height) in SIZES {
            let mut app = App::new(temp.path().to_owned(), Language::En, true).unwrap();
            let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
            let mut check = |app: &mut App, name: &str| {
                draw_with_styles(&mut terminal, app, &layout, &styles);
                let buffer = terminal.backend().buffer();
                let text = buffer_text(buffer);
                for cell in buffer.content() {
                    for color in [cell.fg, cell.bg] {
                        let allowed = match level {
                            ColorLevel::Monochrome => color == Color::Reset,
                            ColorLevel::Ansi16 => {
                                !matches!(color, Color::Rgb(..) | Color::Indexed(_))
                            }
                            _ => true,
                        };
                        assert!(allowed, "{id} {name} {width}x{height} {color:?}\n{text}");
                    }
                }
                assert!(
                    text.contains("Offline"),
                    "{id} {name} {width}x{height}\n{text}"
                );
                if id != "saleh-night" {
                    insta::assert_snapshot!(format!("{id}_{name}_{width}x{height}"), text);
                }
            };
            check(&mut app, "library");
            for (name, key) in SCREENS {
                press(&mut app, key);
                check(&mut app, name);
                press(&mut app, KeyCode::Esc);
            }
        }
    }
    // The default theme's text at every size is pinned by the screen snapshots.
    let mut app = App::new(temp.path().to_owned(), Language::En, true).unwrap();
    let mut terminal = Terminal::new(TestBackend::new(80, 24)).unwrap();
    draw_screen(&mut terminal, &mut app, &layout);
}

#[test]
fn settings_page_groups_every_setting_and_keeps_changes_after_reopening() {
    let temp = tempdir().unwrap();
    recording_profile(temp.path());
    let layout = VerseLayout::new(false);
    let settings = KeyEvent::new(KeyCode::Char(','), KeyModifiers::CONTROL);
    for (width, height) in SIZES {
        let mut app = App::new(temp.path().to_owned(), Language::Id, true).unwrap();
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        screen(&mut terminal, &mut app, &layout);
        app.on_key(settings);
        let output = screen(&mut terminal, &mut app, &layout);
        assert!(
            output.contains("Pengaturan") && output.contains("Tema"),
            "{output}"
        );
        if height >= 24 {
            for group in ["Tampilan", "Bahasa", "Baca"] {
                assert!(output.contains(group), "{width}x{height}\n{output}");
            }
        }
        if width >= 80 {
            assert!(
                output.contains("Saleh Malam") && output.contains("Ubah"),
                "{output}"
            );
        }
        let profile = temp.path().display().to_string();
        insta::assert_snapshot!(
            format!("settings_{width}x{height}"),
            output.replace(&profile, "/profile")
        );
    }

    let mut app = App::new(temp.path().to_owned(), Language::Id, true).unwrap();
    let mut terminal = Terminal::new(TestBackend::new(120, 30)).unwrap();
    screen(&mut terminal, &mut app, &layout);
    app.on_key(settings);
    screen(&mut terminal, &mut app, &layout);
    // Down skips the group headings; Enter changes the selected setting.
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Enter);
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Enter);
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Enter);
    let output = screen(&mut terminal, &mut app, &layout);
    assert!(
        output.contains("Interface language") && output.contains("English"),
        "{output}"
    );
    press(&mut app, KeyCode::End);
    let output = screen(&mut terminal, &mut app, &layout);
    assert!(output.contains("settings.toml"), "{output}");
    press(&mut app, KeyCode::Home);
    press(&mut app, KeyCode::Enter);
    for ch in "mushaf".chars() {
        press(&mut app, KeyCode::Char(ch));
    }
    press(&mut app, KeyCode::Enter);
    let output = screen(&mut terminal, &mut app, &layout);
    assert!(output.contains("Mushaf"), "{output}");

    let saved = std::fs::read_to_string(temp.path().join("settings.toml")).unwrap();
    for line in [
        "theme = \"mushaf\"",
        "language = \"en\"",
        "navigator = false",
        "ascii_icons = true",
    ] {
        assert!(saved.contains(line), "{saved}");
    }
    let mut reopened = App::new(temp.path().to_owned(), Language::En, true).unwrap();
    assert!(reopened.ascii_icons);
    reopened.on_key(settings);
    let output = screen(&mut terminal, &mut reopened, &layout);
    assert!(
        output.contains("Mushaf") && output.contains("Off"),
        "{output}"
    );
}

#[test]
fn a_settings_file_that_cannot_be_read_is_reported_and_left_as_written() {
    let temp = tempdir().unwrap();
    recording_profile(temp.path());
    let path = temp.path().join("settings.toml");
    std::fs::write(&path, "theme = 3\n").unwrap();
    let layout = VerseLayout::new(false);
    let mut app = App::new(temp.path().to_owned(), Language::En, true).unwrap();
    let mut terminal = Terminal::new(TestBackend::new(120, 30)).unwrap();
    screen(&mut terminal, &mut app, &layout);
    app.next_theme();
    let output = screen(&mut terminal, &mut app, &layout);
    assert!(output.contains("Settings not saved"), "{output}");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "theme = 3\n");
    app.on_key(KeyEvent::new(KeyCode::Char(','), KeyModifiers::CONTROL));
    press(&mut app, KeyCode::End);
    let output = screen(&mut terminal, &mut app, &layout);
    assert!(output.contains("theme"), "{output}");
}

/// A profile with one unsigned catalog read from a folder.
fn catalog_profile(profile: &Path) {
    use crate::catalogs::Catalogs;
    let site = profile.join("site");
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../crates/saleh-catalog/tests/fixtures/sharded");
    for file in ["catalog.json", "mp3quran/id.json"] {
        std::fs::create_dir_all(site.join(file).parent().unwrap()).unwrap();
        std::fs::copy(fixture.join(file), site.join(file)).unwrap();
    }
    let catalogs = Catalogs::for_profile(profile, true).unwrap();
    let preview = catalogs
        .preview(site.to_str().unwrap(), None, 1_797_130_800)
        .unwrap();
    catalogs.add(&preview).unwrap();
}

fn settle(app: &mut App) {
    for _ in 0..500 {
        app.tick();
        if !app.ticking() {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    panic!("the listen page stayed busy");
}

#[test]
fn catalog_tab_lists_catalogs_with_trust_and_opens_their_entries() {
    let temp = tempdir().unwrap();
    catalog_profile(temp.path());
    let layout = VerseLayout::new(false);
    for (width, height) in [(120, 30), (80, 24), (28, 12)] {
        let mut app = App::new(temp.path().to_owned(), Language::En, false).unwrap();
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        screen(&mut terminal, &mut app, &layout);
        press(&mut app, KeyCode::Char('l'));
        screen(&mut terminal, &mut app, &layout);
        press(&mut app, KeyCode::Char('/'));
        let output = screen(&mut terminal, &mut app, &layout);
        assert!(output.contains("Saleh catalog"), "{output}");
        assert!(output.contains("Sample cat"), "{output}");
        insta::assert_snapshot!(format!("catalogs_{width}x{height}"), terminal.backend());

        press(&mut app, KeyCode::Down);
        press(&mut app, KeyCode::Down);
        press(&mut app, KeyCode::Enter);
        settle(&mut app);
        let output = screen(&mut terminal, &mut app, &layout);
        assert!(output.contains("Juz Am"), "{output}");
        insta::assert_snapshot!(
            format!("catalog_entries_{width}x{height}"),
            terminal.backend()
        );

        press(&mut app, KeyCode::Enter);
        let output = screen(&mut terminal, &mut app, &layout);
        assert!(output.contains("Al-Fatihah"), "{output}");
        insta::assert_snapshot!(
            format!("catalog_surahs_{width}x{height}"),
            terminal.backend()
        );
    }

    // Offline, the saved catalogs still open and MP3Quran search explains why it waits.
    let mut app = App::new(temp.path().to_owned(), Language::Id, true).unwrap();
    let mut terminal = Terminal::new(TestBackend::new(80, 24)).unwrap();
    screen(&mut terminal, &mut app, &layout);
    press(&mut app, KeyCode::Char('l'));
    press(&mut app, KeyCode::Char('/'));
    let output = screen(&mut terminal, &mut app, &layout);
    assert!(output.contains("Perlu koneksi"), "{output}");
    assert!(output.contains("Belum diverifikasi"), "{output}");
}

/// The sample catalog, plus a file catalog whose collection reaches into it and into a
/// catalog that is not added.
fn collection_profile(profile: &Path) {
    use crate::catalogs::Catalogs;
    catalog_profile(profile);
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../crates/saleh-catalog/tests/fixtures/inline/catalog.json");
    let text = std::fs::read_to_string(fixture).unwrap().replace(
        r#"{"catalog": "saleh", "ref""#,
        r#"{"catalog": "saleh-sample", "ref": "mahmoud-husary-r1", "surahs": "112-113"},
        {"catalog": "teman-ahmad", "ref""#,
    );
    let file = profile.join("ahmad.json");
    std::fs::write(&file, text).unwrap();
    let catalogs = Catalogs::for_profile(profile, true).unwrap();
    let preview = catalogs
        .preview(file.to_str().unwrap(), None, 1_797_130_800)
        .unwrap();
    catalogs.add(&preview).unwrap();
}

#[test]
fn collection_lists_its_items_with_the_ones_not_available_yet() {
    let temp = tempdir().unwrap();
    collection_profile(temp.path());
    let layout = VerseLayout::new(false);
    for (width, height) in [(120, 30), (80, 24), (28, 12)] {
        let mut app = App::new(temp.path().to_owned(), Language::Id, false).unwrap();
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        screen(&mut terminal, &mut app, &layout);
        press(&mut app, KeyCode::Char('l'));
        press(&mut app, KeyCode::Char('/'));
        screen(&mut terminal, &mut app, &layout);
        for _ in 0..3 {
            press(&mut app, KeyCode::Down);
        }
        press(&mut app, KeyCode::Enter);
        settle(&mut app);
        screen(&mut terminal, &mut app, &layout);
        for _ in 0..3 {
            press(&mut app, KeyCode::Down);
        }
        press(&mut app, KeyCode::Enter);
        let output = screen(&mut terminal, &mut app, &layout);
        assert!(output.contains("Al-Kahf"), "{output}");
        insta::assert_snapshot!(format!("collection_{width}x{height}"), terminal.backend());

        if width >= 80 {
            press(&mut app, KeyCode::Down);
            press(&mut app, KeyCode::Down);
            let output = screen(&mut terminal, &mut app, &layout);
            assert!(output.contains("belum tersedia"), "{output}");
            assert!(output.contains("Katalog teman-ahmad belum"), "{output}");
        }
    }
}

#[test]
fn queue_tab_lists_enqueued_recordings_in_order() {
    let temp = tempdir().unwrap();
    let profile = temp.path();
    recording_profile(profile);
    let recording = profile.join("recordings/2");
    std::fs::create_dir_all(&recording).unwrap();
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/recording");
    std::fs::copy(source.join("audio.wav"), recording.join("audio.wav")).unwrap();
    let manifest = std::fs::read_to_string(source.join("manifest.json"))
        .unwrap()
        .replace("\"surah\": 1", "\"surah\": 2")
        .replace("tone-1", "tone-2");
    std::fs::write(recording.join("manifest.json"), manifest).unwrap();

    let layout = VerseLayout::new(false);
    for (width, height) in [(120, 30), (80, 24), (28, 12)] {
        let mut app = App::new(profile.to_owned(), Language::Id, true).unwrap();
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        screen(&mut terminal, &mut app, &layout);
        press(&mut app, KeyCode::Char('l'));
        screen(&mut terminal, &mut app, &layout);
        press(&mut app, KeyCode::Char('+'));
        press(&mut app, KeyCode::Down);
        press(&mut app, KeyCode::Char('+'));
        app.show_queue().unwrap();
        let later = std::time::Instant::now() + std::time::Duration::from_secs(60);
        assert!(app.expire_toast(later));
        let output = screen(&mut terminal, &mut app, &layout);
        assert!(output.contains("Al-Baqarah"), "{output}");
        insta::assert_snapshot!(format!("queue_{width}x{height}"), terminal.backend());
    }
}

#[test]
fn my_catalog_keeps_saved_entries_playlists_and_reading_lists() {
    use crate::catalogs::{mine, store::Store};
    let temp = tempdir().unwrap();
    catalog_profile(temp.path());
    let mut store = Store::open(temp.path()).unwrap();
    let span = saleh_catalog::VerseSpan::try_from("18:1-10".to_owned()).unwrap();
    mine::add_to_reading_list(
        &mut store,
        None,
        "Daftar bacaan saya",
        span,
        Some("Jumat"),
        1_797_130_800,
    )
    .unwrap();
    drop(store);

    let layout = VerseLayout::new(false);
    let later = || std::time::Instant::now() + std::time::Duration::from_secs(60);
    for (width, height) in [(120, 30), (80, 24), (28, 12)] {
        let profile = tempdir().unwrap();
        copy_dir(temp.path(), profile.path());
        let mut app = App::new(profile.path().to_owned(), Language::Id, false).unwrap();
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        screen(&mut terminal, &mut app, &layout);
        press(&mut app, KeyCode::Char('l'));
        press(&mut app, KeyCode::Char('/'));
        screen(&mut terminal, &mut app, &layout);
        press(&mut app, KeyCode::Down);
        press(&mut app, KeyCode::Down);
        press(&mut app, KeyCode::Enter);
        settle(&mut app);

        // s saves the reciter of another catalog; saving it again changes nothing.
        press(&mut app, KeyCode::Char('s'));
        let output = screen(&mut terminal, &mut app, &layout);
        if width >= 80 {
            assert!(output.contains("Disimpan di Katalog saya"), "{output}");
        }
        press(&mut app, KeyCode::Char('s'));
        assert!(app.expire_toast(later()));
        press(&mut app, KeyCode::Down);
        press(&mut app, KeyCode::Char('s'));
        press(&mut app, KeyCode::Up);
        press(&mut app, KeyCode::Enter);
        press(&mut app, KeyCode::Down);
        app.add_to_playlist().unwrap();
        assert!(app.expire_toast(later()));

        press(&mut app, KeyCode::Esc);
        press(&mut app, KeyCode::Esc);
        press(&mut app, KeyCode::Up);
        press(&mut app, KeyCode::Up);
        let output = screen(&mut terminal, &mut app, &layout);
        assert!(output.contains("Katalog saya"), "{output}");
        press(&mut app, KeyCode::Enter);
        settle(&mut app);
        let output = screen(&mut terminal, &mut app, &layout);
        assert!(output.contains("Daftar bacaan saya"), "{output}");
        insta::assert_snapshot!(format!("mine_{width}x{height}"), terminal.backend());

        let saved = Store::open(profile.path()).unwrap().mine().unwrap();
        assert_eq!(saved.len(), 4, "{saved:?}");

        // Delete takes the selected entry, the reading list, out of the profile.
        press(&mut app, KeyCode::Delete);
        let output = screen(&mut terminal, &mut app, &layout);
        if width >= 80 {
            assert!(output.contains("Dihapus dari Katalog saya"), "{output}");
        }
        let saved = Store::open(profile.path()).unwrap().mine().unwrap();
        assert_eq!(saved.len(), 3, "{saved:?}");
    }

    // An empty My catalog says how to fill it.
    let empty = tempdir().unwrap();
    catalog_profile(empty.path());
    let mut app = App::new(empty.path().to_owned(), Language::Id, false).unwrap();
    let mut terminal = Terminal::new(TestBackend::new(80, 24)).unwrap();
    screen(&mut terminal, &mut app, &layout);
    press(&mut app, KeyCode::Char('l'));
    press(&mut app, KeyCode::Char('/'));
    press(&mut app, KeyCode::Enter);
    settle(&mut app);
    let output = screen(&mut terminal, &mut app, &layout);
    assert!(output.contains("masih kosong"), "{output}");
}

fn copy_dir(from: &Path, to: &Path) {
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            std::fs::create_dir_all(&target).unwrap();
            copy_dir(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), target).unwrap();
        }
    }
}
