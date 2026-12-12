use ratatui::{Frame, layout::Rect, text::Line};
use saleh_reader::VerseNumbering;

use super::app::{App, MIN_HEIGHT, MIN_WIDTH, Page};
use super::interaction::{Action, Focus, FrameMap, RowId};
use super::listen::{self, Browser, Choices, Screen};
use super::overlays;
use super::player;
use super::reading::{Home, Reading, kind_name, short_citation};
use super::surahs;
use super::text::VerseLayout;
use super::widgets::{
    ACCENT, BASE, BOLD, Button, ListRow, MUTED, Ui, above, after, below, bottom, button_rows,
    centered, inset_x, left_of, right_of, top, width,
};

pub(super) fn draw(frame: &mut Frame, app: &mut App, layout: &VerseLayout) -> FrameMap {
    let view = app.view();
    let area = frame.area();
    let mut ui = Ui::new(frame, view.messages, layout);
    ui.background(area, BASE);
    if area.width < MIN_WIDTH || area.height < MIN_HEIGHT {
        let message = view.messages.text("resize-terminal");
        ui.paragraph(centered(area, 52), &message, ACCENT);
        return ui.finish(None, None);
    }

    let wide = area.width >= 96 && area.height >= 18;
    let shell = inset_x(area, if area.width >= 60 { 2 } else { 1 });
    let chrome = top(shell, 2);
    let footer = bottom(shell, 1);
    let player_height = view.player.as_ref().map_or(0, |_| player::height(area));
    let content = above(below(shell, chrome.height), footer.height + player_height);
    let transport = above(bottom(shell, footer.height + player_height), footer.height);

    draw_header(&mut ui, chrome, view.page, view.offline, area.width >= 60);
    match view.page {
        Page::Home(home) => draw_home(&mut ui, content, home, wide),
        Page::Reading(reading) => draw_reading(&mut ui, content, reading, wide),
        Page::Listen(browser) => draw_listen(&mut ui, content, browser, wide),
        Page::Bookmarks(rows) => draw_bookmarks(&mut ui, content, rows, wide),
    }
    if let Some(player) = &view.player {
        player::bar(&mut ui, transport, player);
    }
    draw_footer(&mut ui, footer, view.page, view.notice);
    if let Some(dialog) = view.dialog {
        overlays::draw(
            &mut ui,
            shell,
            dialog,
            view.player.as_ref(),
            view.free_reading,
        );
    }
    ui.finish(view.focus, view.preferred)
}

fn draw_header(ui: &mut Ui<'_, '_, '_>, area: Rect, page: &Page, offline: bool, full: bool) {
    let m = ui.messages;
    let busy = matches!(page, Page::Listen(b) if b.busy());
    let mut row = top(area, 1);
    if full {
        ui.label(left_of(row, 5), "Saleh", ACCENT.patch(BOLD));
        row = after(row, 7);
        for (action, label, current) in [
            (Action::Library, "library", matches!(page, Page::Home(_))),
            (Action::Listen, "listen", matches!(page, Page::Listen(_))),
            (
                Action::Bookmarks,
                "bookmarks",
                matches!(page, Page::Bookmarks(_)),
            ),
        ] {
            let button = Button::new(action, m.text(label));
            let button = if current { button.current() } else { button };
            let cols = if busy {
                ui.label(row, &button.label, MUTED);
                width(&button.label)
            } else {
                ui.button(row, &button)
            };
            row = after(row, cols + 1);
        }
    } else {
        let button = Button::new(Action::Menu, m.text("menu"));
        if !busy {
            let cols = ui.button(row, &button);
            row = after(row, cols + 1);
        }
        let label = match page {
            Page::Home(_) | Page::Bookmarks(_) => m.text(page.title()),
            _ => "Saleh".into(),
        };
        let tail = if offline {
            width(&m.text("offline")) + 2
        } else {
            0
        };
        ui.label(
            left_of(row, row.width.saturating_sub(tail + 4)),
            &label,
            ACCENT.patch(BOLD),
        );
    }

    let help = Button::new(Action::Help, "?");
    if !busy {
        ui.button(right_of(row, help.width()), &help);
    }
    if offline {
        let row = left_of(row, row.width.saturating_sub(help.width() + 2));
        let label = m.text("offline");
        ui.label(right_of(row, width(&label)), &label, ACCENT);
    }
    ui.rule(below(area, 1));
}

fn draw_footer(ui: &mut Ui<'_, '_, '_>, area: Rect, page: &Page, notice: Option<&str>) {
    if let Some(notice) = notice {
        ui.label(area, notice, ACCENT);
        return;
    }
    let m = ui.messages;
    let choices: &[(&str, &str)] = match page {
        Page::Home(home) if home.query().is_some() => &[
            ("Esc", "action-cancel"),
            ("Enter", "reading"),
            ("↑↓", "action-move"),
        ],
        Page::Home(home) if !home.has_surahs() => &[
            ("Tab", "action-focus"),
            ("r", "action-refresh"),
            ("q", "action-quit"),
        ],
        Page::Home(_) => &[
            ("↑↓", "action-move"),
            ("Enter", "reading"),
            ("/", "action-search"),
            ("Tab", "action-focus"),
            ("q", "action-quit"),
        ],
        Page::Reading(_) => &[
            ("Esc", "action-back"),
            ("↑↓", "action-ayah"),
            ("PgUp/PgDn", "action-scroll"),
            ("Tab", "action-focus"),
            ("l", "listen"),
        ],
        Page::Listen(_) | Page::Bookmarks(_) => &[
            ("Esc", "action-back"),
            ("↑↓", "action-move"),
            ("Tab", "action-focus"),
        ],
    };
    let mut remaining = area;
    for (key, label) in choices {
        let hint = format!("{key} {}", m.text(label));
        let cols = width(&hint);
        if cols <= remaining.width {
            ui.label(remaining, &hint, MUTED);
            remaining = after(remaining, cols + 3);
        }
    }
}

fn split(ui: &mut Ui<'_, '_, '_>, area: Rect, width: u16) -> (Rect, Rect) {
    ui.divider(left_of(after(area, width + 1), 1));
    (left_of(area, width), after(area, width + 3))
}

fn draw_home(ui: &mut Ui<'_, '_, '_>, area: Rect, home: &mut Home, wide: bool) {
    let m = ui.messages;
    let mut actions = vec![];
    if home.selected().is_some() {
        actions.push(Button::new(Action::Primary, m.text("reading")).primary());
    }
    actions.push(Button::new(Action::ListenToSelection, m.text("listen")));
    actions.push(Button::new(Action::Editions, m.text("editions")));
    if !home.has_surahs() {
        actions.push(Button::new(Action::Refresh, m.text("action-refresh")));
        ui.paragraph(
            below(above(area, button_rows(area.width, &actions)), 1),
            &m.text("no-arabic"),
            BASE,
        );
        ui.buttons(bottom(area, button_rows(area.width, &actions)), &actions);
        return;
    }

    let (list, details) = if wide {
        let (list, details) = split(ui, area, area.width - 41);
        (list, Some(details))
    } else {
        let action_height = button_rows(area.width, &actions);
        (above(area, action_height), None)
    };

    let selected = home.selected();
    let heading = match (selected, details.is_some()) {
        (Some(id), false) => format!(
            "{} · {:03} {}",
            m.text("surahs"),
            id.number(),
            surahs::name(id)
        ),
        _ => m.text("surahs").into_owned(),
    };
    let header = top(list, 1);
    ui.panel_title(header, &heading, Focus::List, true);
    let search = top(below(list, 1), 1);
    if let Some(query) = home.query() {
        let cancel = Button::new(Action::Back, m.text("action-cancel"));
        ui.input(
            left_of(search, search.width.saturating_sub(cancel.width() + 1)),
            query,
            &m.text("search-placeholder"),
        );
        ui.button(right_of(search, cancel.width()), &cancel);
    } else {
        ui.button(
            search,
            &Button::new(Action::Filter, format!("/ {}", m.text("action-search"))),
        );
    }
    let rows: Vec<_> = home.visible_surahs().collect();
    let body = below(list, 2);
    if rows.is_empty() {
        ui.paragraph(body, &m.text("no-surahs-found"), MUTED);
    } else {
        ui.list(body, &mut home.cursor, rows.len(), true, |index| {
            let surah = rows[index];
            let row = ListRow::new(
                RowId::Surah(surah),
                format!("{:03}  {}", surah.number(), surahs::name(surah)),
            );
            if body.width >= 36 {
                row.hint(ayah_count(m, surah))
            } else {
                row
            }
        });
    }

    if let Some(details) = details {
        if let Some(id) = selected {
            ui.label(
                details,
                &format!("{:03}  {}", id.number(), surahs::name(id)),
                BOLD,
            );
            ui.label(below(details, 1), &ayah_count(m, id), MUTED);
        }
        ui.buttons(
            top(below(details, 3), button_rows(details.width, &actions)),
            &actions,
        );
        let editions = below(details, 6);
        ui.label(editions, &m.text("active-editions"), ACCENT.patch(BOLD));
        let mut row = below(editions, 2);
        for edition in &home.editions {
            ui.label(row, &kind_name(m, edition.kind), BOLD);
            let citation = short_citation(m, &edition.edition_id, &edition.revision);
            ui.label(below(row, 1), &citation, MUTED);
            if !edition.has_files() {
                ui.label(below(row, 2), &m.text("reinstall"), ACCENT);
            }
            row = below(row, 4);
        }
    } else {
        ui.buttons(bottom(area, button_rows(area.width, &actions)), &actions);
    }
}

fn ayah_count(messages: &super::messages::Messages, surah: saleh_reader::SurahId) -> String {
    let count = VerseNumbering::Kufan.verse_count(surah);
    messages
        .format("ayah-count", &[("count", &count.to_string())])
        .into_owned()
}

fn draw_reading(ui: &mut Ui<'_, '_, '_>, area: Rect, reading: &mut Reading, wide: bool) {
    let m = ui.messages;
    let free = reading.bookmark.is_none();
    let total = reading.total();
    let (rail, main) = if wide && free {
        let (rail, main) = split(ui, area, 23);
        (Some(rail), main)
    } else {
        (None, area)
    };
    let main = centered(main, 74);
    let small = main.width < 44;
    let heading = if small {
        format!(
            "{}:{} {}",
            reading.surah.number(),
            reading.ayah,
            surahs::name(reading.surah)
        )
    } else {
        let position = m.format(
            "ayah-position",
            &[
                ("ayah", &reading.ayah.to_string()),
                ("total", &total.to_string()),
            ],
        );
        format!("{}  ·  {position}", surahs::name(reading.surah))
    };

    let mut actions = Vec::new();
    if free {
        actions.push(Button::new(Action::Previous, "‹"));
        actions.push(Button::new(Action::Next, "›"));
    }
    if wide {
        if free {
            actions.push(Button::new(Action::Translations, m.text("translation")));
        }
        actions.extend([
            Button::new(Action::Bookmark, m.text("action-bookmark")),
            Button::new(Action::Sources, m.text("sources")),
            Button::new(Action::Copy, m.text("copy")),
        ]);
    } else {
        actions.push(Button::new(Action::ReaderActions, m.text("actions")));
    }
    actions.push(Button::new(Action::Back, m.text("action-back")));
    let action_height = button_rows(main.width, &actions);

    let title = top(main, 1);
    if free {
        let ayahs = Button::new(Action::Ayahs, m.text("action-ayah"));
        ui.panel_title(
            left_of(title, title.width.saturating_sub(ayahs.width() + 1)),
            &heading,
            Focus::Text,
            true,
        );
        ui.button(right_of(title, ayahs.width()), &ayahs);
    } else {
        ui.panel_title(title, &heading, Focus::Text, true);
    }
    let space = u16::from(reading.bookmark.is_some());
    if let Some(bookmark) = &reading.bookmark {
        ui.label(
            below(main, 1),
            &m.format("bookmark-reading", &[("name", bookmark)]),
            ACCENT,
        );
    }

    let text = above(below(main, 1 + space), action_height);
    let width = text.width.saturating_sub(1);
    let mut lines = Vec::new();
    if text.height >= 13 {
        lines.push(((0, 0), Line::default()));
    }
    let layout = ui.layout;
    let laid_out = |block, text, arabic| {
        layout
            .anchored_lines(text, width, arabic)
            .into_iter()
            .map(move |(start, line)| ((block, start), line))
    };
    lines.extend(laid_out(1, reading.verse().text(), true));
    if let Some((source, verse)) = reading.translated() {
        let language = source.reader.edition().language.to_uppercase();
        let label = format!("{} · {language}", m.text("translation"));
        lines.extend([
            ((2, 0), Line::default()),
            ((3, 0), Line::styled(label, ACCENT)),
        ]);
        lines.extend(laid_out(4, verse.text(), false));
        if let Some(notes) = verse.footnotes() {
            lines.extend([
                ((5, 0), Line::default()),
                (
                    (6, 0),
                    Line::styled(m.text("footnotes").into_owned(), ACCENT),
                ),
            ]);
            lines.extend(laid_out(7, notes, false));
        }
    } else if let Some(message) = reading
        .translation_error
        .as_ref()
        .map(|s| s.as_str().into())
        .or_else(|| reading.translation.is_some().then(|| m.text("no-coverage")))
    {
        lines.push(((2, 0), Line::default()));
        lines.extend(laid_out(4, &message, false));
    }
    ui.scrolled(text, lines, &mut reading.scroll);
    ui.buttons(bottom(main, action_height), &actions);

    if let Some(rail) = rail {
        ui.panel_title(rail, &m.text("ayahs"), Focus::List, true);
        let source_rows = if rail.height >= 15 { 5 } else { 0 };
        ui.list(
            above(below(rail, 1), source_rows),
            &mut reading.ayahs,
            usize::from(total),
            true,
            |index| {
                let ayah = index as u16 + 1;
                ListRow::new(RowId::Ayah(ayah), format!("{ayah:>3}"))
            },
        );
        if source_rows > 0 {
            let source = bottom(rail, source_rows);
            ui.rule(top(source, 1));
            ui.label(below(source, 1), &m.text("reading-sources"), ACCENT);
            ui.label(
                below(source, 2),
                &reading.arabic.reader.edition().attribution.publisher,
                MUTED,
            );
            if let Some((translation, _)) = reading.translated() {
                let reader = &translation.reader;
                let translator = reader
                    .translator()
                    .unwrap_or(&reader.edition().attribution.publisher);
                ui.paragraph(below(source, 3), translator, MUTED);
            }
        }
    }
}

fn draw_bookmarks(
    ui: &mut Ui<'_, '_, '_>,
    area: Rect,
    bookmarks: &mut Choices<(String, crate::bookmarks::Bookmark)>,
    wide: bool,
) {
    let m = ui.messages;
    let mut actions = vec![];
    if bookmarks.selected().is_some() {
        actions.push(Button::new(Action::Primary, m.text("action-open")).primary());
        actions.push(Button::new(Action::Details, m.text("action-details")));
    }
    actions.push(Button::new(Action::Back, m.text("action-back")));
    let height = button_rows(area.width, &actions);
    let area = {
        ui.buttons(bottom(area, height), &actions);
        above(area, height)
    };
    let (list, right) = if wide {
        let (list, right) = split(ui, area, area.width - 47);
        (list, Some(right))
    } else {
        (area, None)
    };

    ui.panel_title(list, &m.text("bookmarks"), Focus::List, true);
    let mut list = below(list, 1);
    if let Some((name, bookmark)) = bookmarks.selected() {
        if let Some(right) = right {
            ui.label(right, name, BOLD);
            ui.paragraph(below(right, 2), &bookmark.to_string(), MUTED);
        } else {
            ui.label(list, &format!("{name} · {}", bookmark.address()), MUTED);
            list = below(list, 1);
        }
    }
    if bookmarks.rows.is_empty() {
        ui.paragraph(list, &m.text("no-bookmarks"), MUTED);
    } else {
        ui.list(
            list,
            &mut bookmarks.cursor,
            bookmarks.rows.len(),
            true,
            |index| {
                let (name, b) = &bookmarks.rows[index];
                ListRow::new(RowId::Bookmark(name.clone()), name).hint(b.address())
            },
        );
    }
}

fn draw_listen(ui: &mut Ui<'_, '_, '_>, area: Rect, browser: &mut Browser, wide: bool) {
    let m = ui.messages;
    let busy = browser.busy();
    let screen = browser.screen();
    let search = matches!(screen, Screen::Search(_));
    let mut actions = vec![];
    if !busy {
        if screen.has_selection() {
            actions.push(Button::new(Action::Primary, m.text(screen.primary_label())).primary());
            match screen {
                Screen::Installed(_) => {
                    actions.push(Button::new(Action::Restart, m.text("action-from-start")))
                }
                Screen::Surahs { .. } => {
                    actions.push(Button::new(Action::Download, m.text("action-download")))
                }
                _ => (),
            }
            if !search {
                actions.push(Button::new(Action::Details, m.text("action-details")));
            }
        }
        if matches!(screen, Screen::Installed(_)) {
            actions.push(Button::new(Action::Catalog, m.text("catalog-search")));
        }
    }
    if !busy || browser.downloading() {
        actions.push(Button::new(Action::Back, m.text("action-back")));
    }

    let status = browser.status.as_deref();
    let action_height = button_rows(area.width, &actions);
    let status_height = if status.is_some() && busy {
        2
    } else {
        u16::from(status.is_some())
    };
    if let Some(status) = status {
        ui.paragraph(
            top(bottom(area, status_height + action_height), status_height),
            status,
            ACCENT,
        );
    }
    ui.buttons(bottom(area, action_height), &actions);
    let area = above(area, status_height + action_height);
    let (list, right) = if wide && !search {
        let (list, right) = split(ui, area, area.width - 43);
        (list, Some(right))
    } else {
        (area, None)
    };

    let title = match screen {
        Screen::Surahs { code, .. } => format!("{} · {code}", m.text(screen.title())),
        _ => m.text(screen.title()).into_owned(),
    };
    if search {
        ui.label(list, &title, BOLD);
    } else {
        ui.panel_title(list, &title, Focus::List, !busy);
    }
    let mut list = below(list, 1);
    let selection = browser
        .pending_label()
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .or_else(|| screen.selection());
    if let Some(right) = right {
        if let Some(details) = listen::details(screen, m) {
            ui.paragraph(below(right, 1), &details, MUTED);
        }
    } else if let Some(selected) = selection {
        ui.label(list, &selected, MUTED);
        list = below(list, 1);
    }
    let offline = browser.offline;
    match browser.screen_mut() {
        Screen::Search(query) => {
            ui.paragraph(top(list, 2), &m.text("audio-search"), MUTED);
            let field = top(below(list, 2), 1);
            if busy {
                ui.label(field, query, BASE);
            } else {
                ui.input(field, query, &m.text("action-find"));
            }
        }
        Screen::Installed(rows) if rows.rows.is_empty() => {
            let mut label = m.text("audio-empty").into_owned();
            if offline {
                label.push('\n');
                label.push_str(&m.text("audio-offline"));
            }
            ui.paragraph(list, &label, MUTED);
        }
        Screen::Installed(rows) => draw_choices(ui, list, rows, !busy, |r| {
            let installation = r.installation.map_or(String::new(), |id| format!("#{id} "));
            let label = format!(
                "{installation}{:03}  {} · {}",
                r.surah.number(),
                surahs::name(r.surah),
                r.reciter
            );
            let state = if list.width >= 38 {
                listen::recording_status(r)
            } else if r.available {
                "audio-local"
            } else {
                "missing"
            };
            ListRow::new(
                RowId::Recording(r.surah, r.installation, r.digest.clone()),
                label,
            )
            .hint(m.text(state))
        }),
        Screen::Reciters(rows) => draw_choices(ui, list, rows, !busy, |r| {
            ListRow::new(RowId::Reciter(r.code.clone()), &r.name).hint(&r.code)
        }),
        Screen::Sets(rows) => draw_choices(ui, list, rows, !busy, |r| {
            ListRow::new(RowId::Set(r.code.clone()), &r.code).hint(format!(
                "{} · {}",
                r.style,
                r.riwayahs.join(", ")
            ))
        }),
        Screen::Surahs { choices, .. } => draw_choices(ui, list, choices, !busy, |&id| {
            ListRow::new(
                RowId::Surah(id),
                format!("{:03}  {}", id.number(), surahs::name(id)),
            )
        }),
    }
}

fn draw_choices<T>(
    ui: &mut Ui<'_, '_, '_>,
    area: Rect,
    choices: &mut Choices<T>,
    enabled: bool,
    row: impl Fn(&T) -> ListRow,
) {
    if choices.rows.is_empty() {
        ui.paragraph(area, &ui.messages.text("audio-no-matches"), MUTED);
    } else {
        ui.list(
            area,
            &mut choices.cursor,
            choices.rows.len(),
            enabled,
            |index| row(&choices.rows[index]),
        );
    }
}
