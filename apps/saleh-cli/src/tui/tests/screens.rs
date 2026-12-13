use std::ffi::OsString;
use std::path::Path;

use ratatui::style::Color;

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
