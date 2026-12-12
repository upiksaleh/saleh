use std::borrow::Cow;

use ratatui::{
    Frame,
    layout::{Constraint, Layout, Margin, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{
        Block, BorderType, List, ListItem, ListState, Padding, Paragraph, Scrollbar,
        ScrollbarOrientation, ScrollbarState,
    },
};
use saleh_reader::{Edition, EditionKind, VerseNumbering};
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

use crate::editions::Installation;

use super::app::{App, BookmarkList, Editions, Home, Page, Reading, ReadingInput, Scroll};
use super::listen::{Browser, Choices, Screen};
use super::messages::Messages;
use super::{surahs, text::VerseLayout};

const BASE: Style = Style::new()
    .fg(Color::Rgb(237, 233, 221))
    .bg(Color::Rgb(16, 24, 22));
const SURFACE: Style = Style::new().bg(Color::Rgb(26, 38, 34));
const MUTED: Style = Style::new().fg(Color::Rgb(166, 183, 173));
const BORDER: Style = Style::new().fg(Color::Rgb(67, 90, 80));
const ACCENT: Style = Style::new().fg(Color::Rgb(236, 199, 130));
const LOCAL: Style = Style::new().fg(Color::Rgb(162, 211, 181));
const BOLD: Style = Style::new().add_modifier(Modifier::BOLD);
const SELECTED: Style = BOLD.bg(Color::Rgb(45, 65, 56));

pub(super) fn draw(frame: &mut Frame, app: &mut App, verse_layout: &VerseLayout) {
    let screen = frame.area();
    if screen.is_empty() {
        return;
    }
    frame.render_widget(Block::default().style(BASE), screen);
    let horizontal = match screen.width {
        0..=15 => 0,
        16..=47 => 1,
        _ => 3,
    };
    let area = centered(
        screen.inner(Margin {
            horizontal,
            vertical: u16::from(screen.height >= 20),
        }),
        132,
    );
    let player = app.player_status().map(|(state, reciter, source)| {
        let credit = format!("{reciter} · {source}");
        let credit = if credit.width() <= usize::from(area.width) {
            credit
        } else {
            reciter.to_owned()
        };
        (state, credit)
    });
    let offline = app.offline();
    let (page, messages, notice) = app.view();
    let title = messages.text(match page {
        Page::Home(_) => "library",
        Page::Editions(editions) if editions.translations_only => "translations",
        Page::Editions(_) => "editions",
        Page::Bookmarks(_) => "bookmarks",
        Page::Reading(_) => "reading",
        Page::Listen(browser) => match browser.screen() {
            Screen::Installed(_) => "recordings",
            Screen::Search(_) => "catalog-search",
            Screen::Reciters(_) => "reciters",
            Screen::Sets(_) => "recitations",
            Screen::Surahs { .. } => "surahs",
        },
        Page::Text(text) => text.title,
    });
    let footer = if area.height >= 5 {
        shortcuts(
            page,
            messages,
            area.width,
            if area.height >= 17 { 2 } else { 1 },
        )
    } else {
        Vec::new()
    };
    let header_height = if area.height >= 15 { 3 } else { 1 };
    let has_footer_rule = area.height >= 10;
    let notice = notice.filter(|_| area.height >= 7);
    let player_height = player
        .as_ref()
        .map_or(0, |_| if area.height >= 8 { 2 } else { 1 });
    let [
        header,
        body,
        notice_area,
        footer_rule,
        player_area,
        footer_area,
    ] = Layout::vertical([
        Constraint::Length(header_height),
        Constraint::Min(1),
        Constraint::Length(u16::from(notice.is_some())),
        Constraint::Length(u16::from(has_footer_rule)),
        Constraint::Length(player_height),
        Constraint::Length(footer.len() as u16),
    ])
    .areas(area);

    let brand = Line::from(vec![
        Span::styled("Saleh", ACCENT.patch(BOLD)),
        Span::styled("  /  ", MUTED),
        Span::styled(title, BOLD),
    ]);
    let status = if offline {
        Line::styled(messages.text("offline"), LOCAL)
    } else {
        Line::default()
    };
    let header_row = Rect {
        height: 1,
        ..header
    };
    frame.render_widget(join_row(brand, status, header.width, 3), header_row);
    if header.height > 1 {
        rule(
            frame,
            Rect {
                y: header.y + 1,
                ..header_row
            },
        );
    }

    if let Some(notice) = notice {
        frame.render_widget(Line::styled(notice, ACCENT), notice_area);
    }
    rule(frame, footer_rule);
    if let Some((state, source)) = player {
        let hint = if page.editing() {
            Line::default()
        } else {
            Line::styled(messages.text("keys-player"), MUTED)
        };
        let status = join_row(Line::styled(state, ACCENT), hint, player_area.width, 2);
        let details = verse_layout.lines(&source, player_area.width, false);
        let bar = std::iter::once(status)
            .chain(details)
            .take(usize::from(player_area.height))
            .collect::<Vec<_>>();
        frame.render_widget(Paragraph::new(bar).style(SURFACE), player_area);
    }
    frame.render_widget(Paragraph::new(footer), footer_area);

    match page {
        Page::Home(home) => draw_home(frame, body, home, messages, verse_layout),
        Page::Editions(editions) => draw_editions(frame, body, editions, messages, verse_layout),
        Page::Bookmarks(bookmarks) => {
            draw_bookmarks(frame, body, bookmarks, messages, verse_layout)
        }
        Page::Reading(reading) => draw_reading(frame, body, reading, messages, verse_layout),
        Page::Listen(browser) => draw_browser(frame, body, browser, messages, verse_layout),
        Page::Text(text) => {
            let area = centered(body, 80);
            let lines = verse_layout.lines(&text.body, text_width(area), false);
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
    let area = if let Screen::Surahs { code, .. } = browser.screen() {
        let [title, list] =
            Layout::vertical([Constraint::Length(1), Constraint::Min(1)]).areas(area);
        frame.render_widget(Line::styled(code.as_str(), ACCENT), title);
        list
    } else {
        area
    };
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
            .map(|r| ListItem::new(layout.lines(&label(r), area.width.saturating_sub(3), false)));
        draw_list(frame, area, items, &mut choices.cursor);
    }
}

fn shortcuts<'a>(page: &Page, messages: &'a Messages, width: u16, rows: usize) -> Vec<Line<'a>> {
    let width = usize::from(width);
    let help = if !page.accepts_help() || width < 5 {
        Line::default()
    } else if width < 60 {
        Line::styled("[?]", ACCENT)
    } else {
        shortcut("?", messages.text("help"))
    };
    let mut budget = width.saturating_sub(help.width() + 2 * usize::from(help.width() > 0));
    let mut lines = Vec::new();
    let mut line = Line::default();
    let (primary, _) = page.shortcuts();
    for &(key, label) in primary {
        let hint = shortcut(key, messages.text(label));
        if line.width() + hint.width() + 3 * usize::from(!line.spans.is_empty()) > budget {
            lines.push(std::mem::take(&mut line));
            if lines.len() == rows {
                break;
            }
            budget = width;
        }
        if !line.spans.is_empty() {
            line.spans.push(Span::raw("   "));
        }
        line.spans.extend(hint.spans);
    }
    if lines.len() < rows && (!line.spans.is_empty() || lines.is_empty()) {
        lines.push(line);
    }
    if let Some(first) = lines.first_mut() {
        *first = join_row(std::mem::take(first), help, width as u16, 2);
    }
    lines
}

fn shortcut<'a>(key: &'static str, label: Cow<'a, str>) -> Line<'a> {
    Line::from(vec![
        Span::styled(format!("[{key}]"), ACCENT),
        Span::raw(" "),
        Span::styled(label, MUTED),
    ])
}

fn join_row<'a>(mut left: Line<'a>, right: Line<'a>, width: u16, gap: usize) -> Line<'a> {
    let used = left.width() + right.width();
    if !right.spans.is_empty() && used + gap <= usize::from(width) {
        left.spans
            .push(Span::raw(" ".repeat(usize::from(width) - used)));
        let style = right.style;
        left.spans.extend(right.spans.into_iter().map(|mut span| {
            span.style = style.patch(span.style);
            span
        }));
    }
    left
}

fn rule(frame: &mut Frame, area: Rect) {
    if !area.is_empty() {
        frame.render_widget(
            Line::styled("─".repeat(usize::from(area.width)), BORDER),
            area,
        );
    }
}

fn centered(area: Rect, max_width: u16) -> Rect {
    let width = area.width.min(max_width);
    Rect {
        x: area.x + (area.width - width) / 2,
        width,
        ..area
    }
}

fn with_sidebar(area: Rect, show: bool) -> (Rect, Option<Rect>) {
    if !show || area.width < 84 || area.height < 11 {
        return (area, None);
    }
    let [main, _, side] = Layout::horizontal([
        Constraint::Min(1),
        Constraint::Length(3),
        Constraint::Length((area.width / 3).clamp(28, 36)),
    ])
    .areas(area);
    (main, Some(side))
}

fn sidebar(frame: &mut Frame, area: Rect, title: Cow<'_, str>, lines: Vec<Line<'_>>) {
    let height = area
        .height
        .min(u16::try_from(lines.len() + 4).unwrap_or(u16::MAX));
    let area = Rect { height, ..area };
    let block = Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(BORDER)
        .style(SURFACE)
        .title(Line::styled(format!(" {title} "), MUTED.patch(BOLD)))
        .padding(Padding::new(2, 2, 1, 1));
    frame.render_widget(Paragraph::new(lines).block(block), area);
}

fn draw_home(
    frame: &mut Frame,
    area: Rect,
    home: &mut Home,
    messages: &Messages,
    layout: &VerseLayout,
) {
    let (catalog, details) = with_sidebar(area, !home.editions.is_empty());
    let count = home.visible_surahs().count();
    let [heading, search, _, list] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(u16::from(home.has_surahs() && catalog.height >= 3)),
        Constraint::Length(u16::from(catalog.height >= 10)),
        Constraint::Min(1),
    ])
    .areas(catalog);
    let title = Line::styled(messages.text("surahs"), BOLD);
    let count_label = if home.has_surahs() {
        Line::styled(count.to_string(), MUTED)
    } else {
        Line::default()
    };
    frame.render_widget(join_row(title, count_label, heading.width, 2), heading);

    if home.has_surahs() {
        draw_search(frame, search, home.query(), messages);
    }
    let empty = if !home.has_surahs() {
        Some("no-arabic")
    } else if count == 0 {
        Some("no-surahs-found")
    } else {
        None
    };
    if let Some(key) = empty {
        let lines = layout.lines(&messages.text(key), list.width, false);
        frame.render_widget(Paragraph::new(lines), list);
    } else {
        let width = list.width.saturating_sub(5);
        let items: Vec<_> = home
            .visible_surahs()
            .map(|id| {
                let title = Line::from(vec![
                    Span::styled(format!("{:03}  ", id.number()), MUTED),
                    Span::raw(surahs::name(id)),
                ]);
                let verses = VerseNumbering::Kufan.verse_count(id).to_string();
                let count = Line::styled(
                    messages
                        .format("ayah-count", &[("count", &verses)])
                        .into_owned(),
                    MUTED,
                );
                ListItem::new(join_row(title, count, width, 2))
            })
            .collect();
        draw_list(frame, list, items, &mut home.cursor);
        if count > usize::from(list.height) {
            draw_scrollbar(frame, list, count, home.cursor.offset());
        }
    }
    if let Some(details) = details {
        draw_active_editions(frame, details, &home.editions, messages, layout);
    }
}

fn draw_search(frame: &mut Frame, area: Rect, query: Option<&str>, messages: &Messages) {
    let prompt = match query {
        Some("") => Span::styled(messages.text("search-placeholder"), MUTED),
        Some(query) => Span::raw(input_tail(query, area.width.saturating_sub(5))),
        None => Span::styled(messages.text("search-surahs"), MUTED),
    };
    let key = if query.is_some() { " / › " } else { " /   " };
    let line = Line::from(vec![Span::styled(key, ACCENT), prompt]).style(SURFACE);
    frame.render_widget(line, area);
}

fn draw_active_editions(
    frame: &mut Frame,
    area: Rect,
    editions: &[Installation],
    messages: &Messages,
    layout: &VerseLayout,
) {
    let width = area.width.saturating_sub(6);
    let mut lines = Vec::new();
    for edition in editions {
        let kind = kind_name(messages, edition.kind);
        let label = if edition.kind == EditionKind::Translation {
            Cow::Owned(format!("{kind} · {}", edition.language.to_uppercase()))
        } else {
            kind
        };
        lines.push(Line::styled(label, ACCENT));
        let citation = installation_citation(messages, edition);
        lines.extend(layout.lines(&citation, width, false));
        let (status, style) = if edition.has_files() {
            ("installed", LOCAL)
        } else {
            ("reinstall", ACCENT)
        };
        lines.push(Line::styled(messages.text(status), style));
        lines.push(Line::default());
    }
    if !editions
        .iter()
        .any(|edition| edition.kind == EditionKind::Translation)
    {
        lines.push(Line::styled(messages.text("arabic-only"), MUTED));
    } else {
        lines.pop();
    }
    sidebar(frame, area, messages.text("active-editions"), lines);
}

fn draw_editions(
    frame: &mut Frame,
    area: Rect,
    editions: &mut Editions,
    messages: &Messages,
    layout: &VerseLayout,
) {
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
            let status = if edition.has_files() { "" } else { " ! " };
            (
                format!("{status}{tag} ({})  ·  {citation}", edition.language),
                edition.active,
            )
        } else {
            (
                messages.text("arabic-only").into_owned(),
                !translation_is_active,
            )
        };
        let marker = if active { "●  " } else { "   " };
        ListItem::new(Line::from(vec![
            Span::styled(marker, LOCAL),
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
    let Some(selected) = bookmarks.cursor.selected() else {
        let lines = layout.lines(&messages.text("no-bookmarks"), area.width, false);
        frame.render_widget(Paragraph::new(lines), area);
        return;
    };
    let citation = bookmarks.items[selected].1.to_string();
    let lines = layout.lines(&citation, area.width, false);
    let detail_height = lines.len().min(usize::from(area.height / 3)) as u16;
    let [list, spacer, detail] = Layout::vertical([
        Constraint::Min(1),
        Constraint::Length(u16::from(area.height >= 6)),
        Constraint::Length(detail_height),
    ])
    .areas(area);
    let items = bookmarks
        .items
        .iter()
        .map(|(name, _)| ListItem::new(name.as_str()));
    draw_list(frame, list, items, &mut bookmarks.cursor);
    rule(frame, spacer);
    frame.render_widget(Paragraph::new(lines).style(MUTED), detail);
}

fn draw_list<'a>(
    frame: &mut Frame,
    area: Rect,
    items: impl IntoIterator<Item = ListItem<'a>>,
    state: &mut ListState,
) {
    let list = List::new(items)
        .highlight_symbol("›  ")
        .highlight_style(SELECTED);
    frame.render_stateful_widget(list, area, state);
}

fn draw_reading(
    frame: &mut Frame,
    area: Rect,
    reading: &mut Reading,
    messages: &Messages,
    layout: &VerseLayout,
) {
    let (main, details) = with_sidebar(area, true);
    let main = centered(main, 72);
    let position = messages.format(
        "ayah-position",
        &[
            ("ayah", &reading.ayah.to_string()),
            ("total", &reading.total().to_string()),
        ],
    );
    let [heading, meta, bookmark, divider, text_area, prompt] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Length(u16::from(reading.bookmark.is_some() && main.height >= 6)),
        Constraint::Length(u16::from(main.height >= 7)),
        Constraint::Min(1),
        Constraint::Length(if reading.input.is_some() { 2 } else { 0 }),
    ])
    .areas(main);
    frame.render_widget(
        Line::from(vec![
            Span::styled(format!("{:03}  ", reading.surah.number()), ACCENT),
            Span::styled(surahs::name(reading.surah), BOLD),
        ]),
        heading,
    );
    frame.render_widget(Line::styled(position, MUTED), meta);
    if let Some(name) = &reading.bookmark {
        let label = messages.format("bookmark-reading", &[("name", name)]);
        frame.render_widget(Line::styled(label, ACCENT), bookmark);
    }
    rule(frame, divider);

    let width = text_width(text_area);
    let mut lines = Vec::new();
    if text_area.height >= 8 {
        lines.push(Line::default());
    }
    lines.extend(layout.lines(reading.verse().text(), width, true));
    if let Some((source, verse)) = reading.translated() {
        let language = source.reader.edition().language.to_uppercase();
        let label = format!("{} · {language}", messages.text("translation"));
        lines.push(Line::default());
        lines.push(Line::styled(label, ACCENT));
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
    draw_scrolled(frame, text_area, lines, &mut reading.scroll);

    if let Some(input) = &reading.input {
        let (label, text) = match input {
            ReadingInput::Bookmark(name) => (messages.text("bookmark-name"), name),
            ReadingInput::Jump(number) => (messages.text("jump-ayah"), number),
        };
        let lines = vec![
            Line::styled(label, ACCENT),
            Line::raw(input_tail(text, prompt.width)),
        ];
        frame.render_widget(Paragraph::new(lines).style(SURFACE), prompt);
    }
    if let Some(details) = details {
        draw_reading_sources(frame, details, reading, messages, layout);
    }
}

fn draw_reading_sources(
    frame: &mut Frame,
    area: Rect,
    reading: &Reading,
    messages: &Messages,
    layout: &VerseLayout,
) {
    let width = area.width.saturating_sub(6);
    let mut lines = Vec::new();
    let arabic = &reading.arabic.reader;
    lines.push(Line::styled(messages.text("arabic"), ACCENT));
    lines.extend(layout.lines(&arabic.edition().attribution.publisher, width, false));
    let citation = short_citation(messages, arabic.edition());
    lines.extend(
        layout
            .lines(&citation, width, false)
            .into_iter()
            .map(|line| line.style(MUTED)),
    );

    if let Some((translation, _)) = reading.translated() {
        let reader = &translation.reader;
        lines.push(Line::default());
        lines.push(Line::styled(messages.text("translation"), ACCENT));
        if let Some(translator) = reader.translator() {
            lines.extend(layout.lines(translator, width, false));
        }
        let citation = short_citation(messages, reader.edition());
        lines.extend(
            layout
                .lines(&citation, width, false)
                .into_iter()
                .map(|line| line.style(MUTED)),
        );
    }
    lines.push(Line::default());
    lines.push(shortcut("a", messages.text("action-attribution")));
    sidebar(frame, area, messages.text("reading-sources"), lines);
}

fn input_tail(text: &str, width: u16) -> String {
    let visible_width = usize::from(width.saturating_sub(1));
    let mut used = 0;
    let mut start = text.len();
    for (index, cluster) in text.grapheme_indices(true).rev() {
        used += cluster.width();
        if used > visible_width {
            break;
        }
        start = index;
    }
    format!("{}▏", &text[start..])
}

fn text_width(area: Rect) -> u16 {
    area.width.saturating_sub(u16::from(area.width >= 8))
}

fn draw_scrolled(frame: &mut Frame, area: Rect, lines: Vec<Line<'_>>, scroll: &mut Scroll) {
    scroll.height = usize::from(area.height);
    let count = lines.len();
    scroll.offset = scroll.offset.min(count.saturating_sub(scroll.height));
    let visible: Vec<_> = lines
        .into_iter()
        .skip(scroll.offset)
        .take(scroll.height)
        .collect();
    frame.render_widget(
        Paragraph::new(visible),
        Rect {
            width: text_width(area),
            ..area
        },
    );
    if count > scroll.height {
        draw_scrollbar(frame, area, count, scroll.offset);
    }
}

fn draw_scrollbar(frame: &mut Frame, area: Rect, count: usize, offset: usize) {
    if area.height < 2 || area.width < 8 {
        return;
    }
    let visible = usize::from(area.height);
    let mut state = ScrollbarState::new(count.saturating_sub(visible) + 1)
        .position(offset)
        .viewport_content_length(visible);
    let scrollbar = Scrollbar::new(ScrollbarOrientation::VerticalRight)
        .begin_symbol(None)
        .end_symbol(None)
        .track_symbol(Some("│"))
        .track_style(BORDER)
        .thumb_symbol("┃")
        .thumb_style(MUTED);
    frame.render_stateful_widget(scrollbar, area, &mut state);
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

fn short_citation(messages: &Messages, edition: &Edition) -> String {
    messages
        .format(
            "short-citation",
            &[("edition", &edition.id), ("revision", &edition.revision)],
        )
        .into_owned()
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
