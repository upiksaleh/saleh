use std::borrow::Cow;

use ratatui::{
    Frame,
    layout::{Constraint, Layout, Margin, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, List, ListItem, ListState, Padding, Paragraph},
};
use saleh_reader::{Edition, EditionKind};
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

use crate::editions::Installation;

use super::app::{App, BookmarkList, Editions, Home, Page, Reading, Scroll};
use super::listen::{Browser, Choices, Screen};
use super::messages::Messages;
use super::{surahs, text::VerseLayout};

const ACCENT: Style = Style::new().fg(Color::LightCyan);
const EMPHASIS: Style = Style::new().add_modifier(Modifier::BOLD);

pub(super) fn draw(frame: &mut Frame, app: &mut App, verse_layout: &VerseLayout) {
    let area = frame.area();
    if area.is_empty() {
        return;
    }
    let area = area.inner(Margin {
        horizontal: u16::from(area.width >= 24),
        vertical: u16::from(area.height >= 18),
    });
    let player = app.player_status();
    let (page, messages, notice) = app.view();
    let (title, hints): (_, &[&str]) = match page {
        Page::Home(_) => (
            messages.text("library"),
            &[
                "keys-move",
                "keys-open",
                "keys-listen",
                "keys-editions",
                "keys-bookmarks",
                "keys-refresh",
                "keys-quit",
            ],
        ),
        Page::Editions(editions) => (
            messages.text(if editions.translations_only {
                "translations"
            } else {
                "editions"
            }),
            &["keys-move", "keys-select", "keys-details", "keys-back"],
        ),
        Page::Bookmarks(_) => (
            messages.text("bookmarks"),
            &["keys-move", "keys-open", "keys-back"],
        ),
        Page::Reading(reading) => {
            let hints: &[&str] = if reading.draft.is_some() {
                &["keys-confirm", "keys-cancel"]
            } else if reading.bookmark.is_some() {
                &[
                    "keys-listen",
                    "keys-scroll",
                    "keys-sources",
                    "keys-save-bookmark",
                    "keys-copy",
                    "keys-back",
                ]
            } else {
                &[
                    "keys-ayah",
                    "keys-translation",
                    "keys-listen",
                    "keys-scroll",
                    "keys-sources",
                    "keys-save-bookmark",
                    "keys-copy",
                    "keys-back",
                ]
            };
            (
                format!("{} {}", reading.surah, surahs::name(reading.surah)).into(),
                hints,
            )
        }
        Page::Listen(browser) => {
            let (title, keys): (_, &[&str]) = match browser.screen() {
                Screen::Installed(_) if browser.offline => (
                    "recordings",
                    &["keys-audio-play", "keys-from-start", "keys-back"],
                ),
                Screen::Installed(_) => (
                    "recordings",
                    &[
                        "keys-audio-search",
                        "keys-audio-play",
                        "keys-from-start",
                        "keys-back",
                    ],
                ),
                Screen::Search(_) => ("catalog-search", &["keys-search-submit", "keys-back"]),
                Screen::Reciters(_) => ("reciters", &["keys-select", "keys-back"]),
                Screen::Sets(_) => ("recitations", &["keys-select", "keys-back"]),
                Screen::Surahs { .. } => (
                    "surahs",
                    &[
                        "keys-audio-stream",
                        "keys-audio-download",
                        "keys-from-start",
                        "keys-back",
                    ],
                ),
            };
            (
                messages.text(title),
                if browser.busy() { &["keys-quit"] } else { keys },
            )
        }
        Page::Text(text) => (messages.text(text.title), &["keys-scroll", "keys-back"]),
    };
    let mut hints = hints.to_vec();
    if player.is_some()
        && (matches!(page, Page::Home(_)) || matches!(page, Page::Reading(r) if r.draft.is_none()))
    {
        hints.push("keys-audio-source");
    }
    let mut footer = help_lines(messages, &hints, area.width);
    footer.truncate(usize::from(area.height / 3));
    if let Some(notice) = notice.filter(|_| area.height >= 6) {
        footer.insert(0, Line::styled(notice, ACCENT));
    }
    let mut bar = Vec::new();
    if let Some((state, source)) = player {
        bar.extend(verse_layout.lines(&state, area.width, false));
        bar.extend(verse_layout.lines(&source, area.width, false));
        bar.truncate(usize::from((area.height / 3).max(1)));
    }
    let [top, body, audio, bottom] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Min(1),
        Constraint::Length(bar.len() as u16),
        Constraint::Length(footer.len() as u16),
    ])
    .areas(area);
    frame.render_widget(
        Line::from(vec![
            Span::styled("Saleh", ACCENT.patch(EMPHASIS)),
            Span::raw("  /  "),
            Span::styled(title, EMPHASIS),
        ]),
        top,
    );
    frame.render_widget(Paragraph::new(bar).style(ACCENT), audio);
    frame.render_widget(Paragraph::new(footer), bottom);

    match page {
        Page::Home(home) => draw_home(frame, body, home, messages, verse_layout),
        Page::Editions(editions) => draw_editions(frame, body, editions, messages, verse_layout),
        Page::Bookmarks(bookmarks) => {
            draw_bookmarks(frame, body, bookmarks, messages, verse_layout)
        }
        Page::Reading(reading) => draw_reading(frame, body, reading, messages, verse_layout),
        Page::Listen(browser) => draw_browser(frame, body, browser, messages, verse_layout),
        Page::Text(text) => {
            let area = panel(frame, body, "");
            let lines = verse_layout.lines(&text.body, area.width, false);
            draw_scrolled(frame, area, lines, &mut text.scroll);
        }
    }
}

fn draw_browser(
    frame: &mut Frame,
    area: Rect,
    browser: &mut Browser,
    messages: &Messages,
    layout: &VerseLayout,
) {
    let title = match browser.screen() {
        Screen::Surahs { code, .. } => code.as_str(),
        _ => "",
    };
    let area = panel(frame, area, title);
    let status = browser
        .status
        .as_ref()
        .map(|s| layout.lines(s, area.width, false))
        .unwrap_or_default();
    let [area, note] =
        Layout::vertical([Constraint::Min(1), Constraint::Length(status.len() as u16)]).areas(area);
    frame.render_widget(Paragraph::new(status).style(ACCENT), note);
    let offline = browser.offline;
    match browser.screen_mut() {
        Screen::Installed(rows) if rows.rows.is_empty() => {
            let mut text = messages.text("audio-empty").into_owned();
            if offline {
                text.push_str(&format!("\n{}", messages.text("audio-offline")));
            }
            frame.render_widget(Paragraph::new(layout.lines(&text, area.width, false)), area);
        }
        Screen::Installed(rows) => draw_choices(frame, area, rows, messages, layout, |r| {
            let id = r
                .installation
                .map(|id| format!("#{id} "))
                .unwrap_or_default();
            let status = if !r.available {
                format!(" · {}", messages.text("reinstall"))
            } else if r.active {
                format!(" · {}", messages.text("active"))
            } else {
                String::new()
            };
            format!(
                "{id}{} {} · {} · {}{status}",
                r.surah,
                surahs::name(r.surah),
                r.reciter,
                r.code
            )
        }),
        Screen::Search(query) => {
            let mut lines = layout.lines(&messages.text("audio-search"), area.width, false);
            lines.extend(layout.lines(&format!("{query}▏"), area.width, false));
            frame.render_widget(Paragraph::new(lines), area);
        }
        Screen::Reciters(rows) => draw_choices(frame, area, rows, messages, layout, |r| {
            format!("{} · {}", r.code, r.name)
        }),
        Screen::Sets(rows) => draw_choices(frame, area, rows, messages, layout, |r| {
            format!("{} · {} · {}", r.code, r.style, r.riwayahs.join(", "))
        }),
        Screen::Surahs { choices, .. } => {
            draw_choices(frame, area, choices, messages, layout, |id| {
                format!("{:>3}   {}", id.number(), surahs::name(*id))
            })
        }
    }
}

fn draw_choices<T>(
    frame: &mut Frame,
    area: Rect,
    choices: &mut Choices<T>,
    messages: &Messages,
    layout: &VerseLayout,
    label: impl Fn(&T) -> String,
) {
    if choices.rows.is_empty() {
        frame.render_widget(Paragraph::new(messages.text("audio-no-matches")), area);
    } else {
        let items = choices
            .rows
            .iter()
            .map(|r| ListItem::new(layout.lines(&label(r), area.width.saturating_sub(2), false)));
        draw_list(frame, area, items, &mut choices.cursor);
    }
}

fn help_lines<'a>(messages: &'a Messages, hints: &[&str], width: u16) -> Vec<Line<'a>> {
    let mut lines = Vec::new();
    let mut line = String::new();
    for hint in hints {
        let hint = messages.text(hint);
        if !line.is_empty() && line.width() + 3 + hint.width() > usize::from(width) {
            lines.push(Line::from(std::mem::take(&mut line)));
        }
        if !line.is_empty() {
            line.push_str("   ");
        }
        line.push_str(&hint);
    }
    lines.push(Line::from(line));
    lines
}

fn draw_home(
    frame: &mut Frame,
    area: Rect,
    home: &mut Home,
    messages: &Messages,
    layout: &VerseLayout,
) {
    let (catalog, details) = if area.width >= 66 && !home.editions.is_empty() {
        let [catalog, details] =
            Layout::horizontal([Constraint::Percentage(44), Constraint::Min(1)]).areas(area);
        (catalog, Some(details))
    } else if area.height >= 13 && !home.editions.is_empty() {
        let [catalog, details] =
            Layout::vertical([Constraint::Min(4), Constraint::Length(7)]).areas(area);
        (catalog, Some(details))
    } else {
        (area, None)
    };
    let catalog = panel(frame, catalog, messages.text("surahs").as_ref());
    if home.surahs.is_empty() {
        let prompt = layout.lines(&messages.text("no-arabic"), catalog.width, false);
        frame.render_widget(Paragraph::new(prompt), catalog);
    } else {
        let surahs = home
            .surahs
            .iter()
            .map(|id| ListItem::new(format!("{:>3}   {}", id.number(), surahs::name(*id))));
        draw_list(frame, catalog, surahs, &mut home.cursor);
    }
    if let Some(details) = details {
        let details = panel(frame, details, messages.text("active-editions").as_ref());
        let mut lines = Vec::new();
        for edition in &home.editions {
            let kind = kind_name(messages, edition.kind);
            lines.push(Line::styled(
                format!("{kind} · {}", edition.language),
                ACCENT,
            ));
            let citation = installation_citation(messages, edition);
            lines.extend(layout.lines(&citation, details.width, false));
            if !edition.has_files() {
                lines.push(Line::styled(messages.text("reinstall"), EMPHASIS));
            }
        }
        if !home
            .editions
            .iter()
            .any(|edition| edition.kind == EditionKind::Translation)
        {
            lines.push(Line::from(messages.text("arabic-only")));
        }
        frame.render_widget(Paragraph::new(lines), details);
    }
}

fn draw_editions(
    frame: &mut Frame,
    area: Rect,
    editions: &mut Editions,
    messages: &Messages,
    layout: &VerseLayout,
) {
    let area = panel(frame, area, "");
    if editions.choices.is_empty() {
        let key = if editions.translations_only {
            "no-translations"
        } else {
            "no-editions"
        };
        let lines = layout.lines(&messages.text(key), area.width, false);
        frame.render_widget(Paragraph::new(lines), area);
        return;
    }
    let translation_is_active = editions
        .choices
        .iter()
        .flatten()
        .any(|edition| edition.active && edition.kind == EditionKind::Translation);
    let items = editions.choices.iter().map(|choice| {
        let (name, active) = if let Some(edition) = choice {
            let citation = installation_citation(messages, edition);
            let tag = kind_name(messages, edition.kind);
            let status = if edition.has_files() { "" } else { " !" };
            (
                format!("{citation}{status}   ·   {tag} ({})", edition.language),
                edition.active,
            )
        } else {
            (
                messages.text("arabic-only").into_owned(),
                !translation_is_active,
            )
        };
        let marker = if active { "● " } else { "  " };
        ListItem::new(Line::from(vec![
            Span::styled(marker, ACCENT),
            Span::raw(name),
        ]))
    });
    draw_list(frame, area, items, &mut editions.cursor);
}

fn draw_bookmarks(
    frame: &mut Frame,
    area: Rect,
    bookmarks: &mut BookmarkList,
    messages: &Messages,
    layout: &VerseLayout,
) {
    let area = panel(frame, area, "");
    let Some(selected) = bookmarks.cursor.selected() else {
        let lines = layout.lines(&messages.text("no-bookmarks"), area.width, false);
        frame.render_widget(Paragraph::new(lines), area);
        return;
    };
    let citation = bookmarks.items[selected].1.to_string();
    let lines = layout.lines(&citation, area.width, false);
    let detail_height = lines.len().min(usize::from(area.height / 3)) as u16;
    let [list, detail] =
        Layout::vertical([Constraint::Min(1), Constraint::Length(detail_height)]).areas(area);
    let items = bookmarks
        .items
        .iter()
        .map(|(name, _)| ListItem::new(name.as_str()));
    draw_list(frame, list, items, &mut bookmarks.cursor);
    frame.render_widget(Paragraph::new(lines), detail);
}

fn draw_list<'a>(
    frame: &mut Frame,
    area: Rect,
    items: impl IntoIterator<Item = ListItem<'a>>,
    state: &mut ListState,
) {
    let list = List::new(items)
        .highlight_symbol("› ")
        .highlight_style(EMPHASIS.add_modifier(Modifier::REVERSED));
    frame.render_stateful_widget(list, area, state);
}

fn draw_reading(
    frame: &mut Frame,
    area: Rect,
    reading: &mut Reading,
    messages: &Messages,
    layout: &VerseLayout,
) {
    let position = messages.format(
        "ayah-position",
        &[
            ("ayah", &reading.ayah.to_string()),
            ("total", &reading.total().to_string()),
        ],
    );
    let area = panel(frame, area, &position);
    let [verse_area, prompt_area] = Layout::vertical([
        Constraint::Min(1),
        Constraint::Length(if reading.draft.is_some() { 2 } else { 0 }),
    ])
    .areas(area);
    let width = verse_area.width;
    let mut lines = Vec::new();
    if let Some(name) = &reading.bookmark {
        let title = messages.format("bookmark-reading", &[("name", name)]);
        lines.extend(layout.lines(&title, width, false));
    }
    lines.extend(layout.lines(reading.verse().text(), width, true));
    if let Some((edition, verse)) = reading.translated() {
        let citation = reader_citation(messages, edition.reader.edition());
        lines.push(Line::default());
        lines.extend(
            layout
                .lines(&citation, width, false)
                .into_iter()
                .map(|line| line.style(ACCENT)),
        );
        lines.extend(layout.lines(verse.text(), width, false));
        if let Some(notes) = verse.footnotes() {
            lines.push(Line::default());
            lines.extend(layout.lines(notes, width, false));
        }
    } else if let Some(message) = &reading.translation_error {
        lines.push(Line::default());
        lines.extend(layout.lines(message, width, false));
    } else if reading.translation.is_some() {
        lines.push(Line::default());
        lines.extend(layout.lines(&messages.text("no-coverage"), width, false));
    }
    draw_scrolled(frame, verse_area, lines, &mut reading.scroll);
    if let Some(draft) = &reading.draft {
        let visible_width = usize::from(prompt_area.width.saturating_sub(1));
        let mut used = 0;
        let mut start = draft.len();
        for (index, cluster) in draft.grapheme_indices(true).rev() {
            used += cluster.width();
            if used > visible_width {
                break;
            }
            start = index;
        }
        let lines = vec![
            Line::styled(messages.text("bookmark-name"), ACCENT),
            Line::raw(format!("{}▏", &draft[start..])),
        ];
        frame.render_widget(Paragraph::new(lines), prompt_area);
    }
}

fn draw_scrolled(frame: &mut Frame, area: Rect, lines: Vec<Line<'_>>, scroll: &mut Scroll) {
    scroll.height = usize::from(area.height);
    scroll.offset = scroll.offset.min(lines.len().saturating_sub(scroll.height));
    let visible: Vec<_> = lines
        .into_iter()
        .skip(scroll.offset)
        .take(scroll.height)
        .collect();
    frame.render_widget(Paragraph::new(visible), area);
}

fn panel(frame: &mut Frame, area: Rect, title: &str) -> Rect {
    if area.width < 7 || area.height < 3 {
        return area;
    }
    let block = Block::bordered()
        .border_style(Style::new().fg(Color::DarkGray))
        .title(Line::styled(title, ACCENT.patch(EMPHASIS)))
        .padding(Padding::horizontal(1));
    let content = block.inner(area);
    frame.render_widget(block, area);
    content
}

fn kind_name(messages: &Messages, kind: EditionKind) -> Cow<'_, str> {
    messages.text(match kind {
        EditionKind::ArabicText => "arabic",
        EditionKind::Translation => "translation",
    })
}

fn installation_citation(messages: &Messages, edition: &Installation) -> String {
    citation(
        messages,
        &edition.provider,
        &edition.edition_id,
        &edition.revision,
    )
}

fn reader_citation(messages: &Messages, edition: &Edition) -> String {
    citation(messages, &edition.provider, &edition.id, &edition.revision)
}

fn citation(messages: &Messages, provider: &str, edition: &str, revision: &str) -> String {
    messages
        .format(
            "edition-citation",
            &[
                ("provider", provider),
                ("edition", edition),
                ("revision", revision),
            ],
        )
        .into_owned()
}

pub(super) fn edition_details(messages: &Messages, edition: &Installation) -> String {
    let coverage = messages.format(
        "edition-coverage",
        &[
            ("first", &edition.first_surah.to_string()),
            ("last", &edition.last_surah.to_string()),
        ],
    );
    let kind = kind_name(messages, edition.kind);
    let status = if !edition.has_files() {
        format!("\n{}", messages.text("reinstall"))
    } else if edition.active {
        format!("\n{}", messages.text("active"))
    } else {
        String::new()
    };
    format!(
        "{}\n{kind} ({})\n{coverage}\n{}{status}",
        installation_citation(messages, edition),
        edition.language,
        edition.directory.display(),
    )
}

pub(super) fn source_details(messages: &Messages, reading: &Reading) -> String {
    let mut details = Vec::new();
    let mut editions = vec![&reading.arabic];
    if let Some((translation, _)) = reading.translated() {
        editions.push(translation);
    }
    for source in editions {
        let edition = source.reader.edition();
        let attribution = &edition.attribution;
        details.push(format!(
            "{} · {}",
            kind_name(messages, source.reader.kind()),
            reader_citation(messages, edition)
        ));
        if let Some(translator) = source.reader.translator() {
            details.push(
                messages
                    .format("translator", &[("name", translator)])
                    .into_owned(),
            );
        }
        details.push(attribution.publisher.clone());
        details.push(attribution.source_url.clone());
        details.push(attribution.license_url.clone());
        details.push(attribution.notice.clone());
        details.push(String::new());
    }
    details.join("\n")
}
