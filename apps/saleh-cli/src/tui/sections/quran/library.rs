use std::collections::HashMap;
use std::path::Path;

use chrono::{DateTime, FixedOffset, Local};
use crossterm::event::KeyCode;
use ratatui::{layout::Rect, style::Style};
use saleh_reader::{EditionKind, Reader, SurahId, Verse, VerseNumbering, VerseRef};

use crate::audio_library::AudioLibrary;
use crate::bookmarks::{Bookmarks, LastRead};
use crate::editions::{Installation, Library};
use crate::profile::StoreResult;
use crate::tui::commands::CommandId;
use crate::tui::hit::{Focus, RowId};
use crate::tui::messages::Messages;
use crate::tui::palette::Item;
use crate::tui::sections::{Section, settings::kind_name};
use crate::tui::surahs::{self, Revelation};
use crate::tui::theme::BOLD;
use crate::tui::ui::{
    Button, Ui, button_columns, button_rows, edit_input,
    layout::{above, after, below, bottom, inset_x, left_of, right_of, top},
    list::ListCursor,
    text_view::width as width_of,
};

/// Content width of an 80-column terminal, where the detail panel appears.
const DETAILS_MIN_COLS: u16 = 76;
const LIST_MAX_COLS: u16 = 56;
const ARABIC_ROW_COLS: u16 = 12;
const ARABIC_TITLE_COLS: u16 = 16;
const EDITION_LABEL_COLS: u16 = 12;
/// The resume card stays hidden on 12- and 13-row terminals.
const RESUME_MIN_ROWS: u16 = 14;

pub(in crate::tui) struct Home {
    pub editions: Vec<Installation>,
    pub cursor: ListCursor,
    surahs: Vec<SurahId>,
    search: Option<Search>,
    /// Local recordings and bookmarks per surah, for the ♪ and ● marks.
    marks: HashMap<u8, Marks>,
    arabic: Option<Box<Reader>>,
    translation: Option<Box<Reader>>,
    resume: Option<Resume>,
    /// The last recitation and where it stopped, for wide resume cards.
    recitation: Option<String>,
    /// Fixed clock for tests; the local time otherwise.
    clock: Option<DateTime<FixedOffset>>,
}

/// The last reading position, offered on the resume card.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::tui) struct Resume {
    pub surah: SurahId,
    pub ayah: u16,
    /// Seconds since the Unix epoch.
    pub read_at: i64,
}

impl Resume {
    pub fn from_last(last: &LastRead) -> Option<Self> {
        Some(Self {
            surah: SurahId::try_from(last.verse.surah()).ok()?,
            ayah: last.verse.ayah(),
            read_at: last.read_at,
        })
    }
}

#[derive(Clone, Copy, Default)]
struct Marks {
    recordings: usize,
    bookmarks: usize,
}

struct Search {
    query: String,
    original: ListCursor,
    focus: Option<Focus>,
}

impl Home {
    pub fn load(library: &Library, profile: &Path) -> StoreResult<Self> {
        let editions = library.installations(true)?;
        let surahs = Self::coverage(&editions);
        let cursor = ListCursor::new((!surahs.is_empty()).then_some(0));
        let mut home = Self {
            editions,
            cursor,
            surahs,
            search: None,
            marks: HashMap::new(),
            arabic: None,
            translation: None,
            resume: None,
            recitation: None,
            clock: None,
        };
        home.open_readers();
        home.refresh_marks(profile);
        Ok(home)
    }

    pub fn refresh(&mut self, library: &Library, profile: &Path) -> StoreResult<()> {
        let editions = library.installations(true)?;
        let coverage = Self::coverage(&editions);
        if self.surahs != coverage {
            let previous = self.selected();
            self.search = None;
            self.surahs = coverage;
            self.reselect(previous);
        }
        let changed = editions.len() != self.editions.len()
            || editions
                .iter()
                .zip(&self.editions)
                .any(|(new, old)| new.installation_id != old.installation_id);
        self.editions = editions;
        if changed {
            self.open_readers();
        }
        self.refresh_marks(profile);
        Ok(())
    }

    /// Counts recordings and bookmarks again; either can change on another page.
    pub fn refresh_marks(&mut self, profile: &Path) {
        let mut marks: HashMap<u8, Marks> = HashMap::new();
        for entry in AudioLibrary::local_entries(profile).unwrap_or_default() {
            if entry.available {
                marks.entry(entry.surah.number()).or_default().recordings += 1;
            }
        }
        for (_, bookmark) in Bookmarks::new(profile).list().unwrap_or_default() {
            if let Ok(surah) = SurahId::try_from(bookmark.surah()) {
                marks.entry(surah.number()).or_default().bookmarks += 1;
            }
        }
        self.marks = marks;
        self.resume = Bookmarks::new(profile)
            .last_read()
            .ok()
            .flatten()
            .as_ref()
            .and_then(Resume::from_last);
    }

    pub fn resume(&self) -> Option<Resume> {
        self.resume
    }

    pub fn set_resume(&mut self, resume: Option<Resume>) {
        self.resume = resume;
    }

    pub fn set_recitation(&mut self, recitation: Option<String>) {
        self.recitation = recitation;
    }

    #[cfg(test)]
    pub fn set_clock(&mut self, now: DateTime<FixedOffset>) {
        self.clock = Some(now);
    }

    fn now(&self) -> DateTime<FixedOffset> {
        self.clock.unwrap_or_else(|| Local::now().fixed_offset())
    }

    /// Draws the resume card above the list and returns the space left.
    fn resume_card(&self, ui: &mut Ui<'_, '_, '_>, area: Rect) -> Rect {
        let Some(resume) = self.resume else {
            return area;
        };
        if ui.frame.area().height < RESUME_MIN_ROWS || area.height < 8 {
            return area;
        }
        let m = ui.messages;
        let terminal = ui.frame.area().width;
        let row = top(area, 1);
        let fill = if ui.styles.flat {
            ui.styles.base
        } else {
            ui.styles.surface
        };
        ui.background(row, fill);
        let title = m.text("resume-reading");
        let mut x = 1;
        ui.label(
            after(row, x),
            &title,
            fill.patch(ui.styles.accent).patch(BOLD),
        );
        x += width_of(&title) + 2;
        let verse = format!(
            "{} {}:{}",
            surahs::name(resume.surah),
            resume.surah.number(),
            resume.ayah
        );
        ui.label(after(row, x), &verse, fill.patch(BOLD));
        x += width_of(&verse) + 1;
        let action = format!("⏎ {}", m.text("resume-reading-action"));
        let action_x = row.width.saturating_sub(width_of(&action) + 1);
        let mut details = Vec::new();
        if terminal >= 60 {
            details.push(format!("· {}", read_when(m, resume.read_at, self.now())));
        }
        if terminal >= 96 {
            details.extend(
                self.recitation
                    .as_ref()
                    .map(|text| format!("{} {text}", ui.styles.icons.recitation)),
            );
        }
        for text in details {
            let end = x + width_of(&text);
            if terminal >= 46 && end + 2 > action_x || end > row.width {
                break;
            }
            ui.label(after(row, x), &text, fill.patch(ui.styles.muted));
            x = end + 3;
        }
        if terminal >= 46 && x <= action_x {
            ui.label(after(row, action_x), &action, fill.patch(ui.styles.accent));
        }
        let focus = Focus::Button(CommandId::ResumeReading);
        ui.row_control(row, focus);
        below(area, 2)
    }

    fn open_readers(&mut self) {
        let open = |kind| {
            self.editions
                .iter()
                .find(|edition| edition.kind == kind && edition.has_files())
                .and_then(|edition| edition.open().ok())
                .map(Box::new)
        };
        self.arabic = open(EditionKind::ArabicText);
        self.translation = open(EditionKind::Translation);
    }

    fn coverage(editions: &[Installation]) -> Vec<SurahId> {
        editions
            .iter()
            .find(|edition| edition.kind == EditionKind::ArabicText && edition.has_files())
            .into_iter()
            .flat_map(|arabic| arabic.first_surah..=arabic.last_surah)
            .filter_map(|number| SurahId::try_from(u16::from(number)).ok())
            .collect()
    }

    pub fn has_surahs(&self) -> bool {
        !self.surahs.is_empty()
    }

    pub fn query(&self) -> Option<&str> {
        self.search.as_ref().map(|s| s.query.as_str())
    }

    pub fn visible_surahs(&self) -> impl Iterator<Item = SurahId> + '_ {
        let query = search_key(self.query().unwrap_or_default());
        let number = query.parse::<u8>().ok();
        self.surahs.iter().copied().filter(move |surah| {
            number.map_or_else(
                || {
                    let entry = surahs::metadata(*surah);
                    query.is_empty()
                        || [entry.name, entry.meaning_id, entry.meaning_en]
                            .iter()
                            .any(|text| search_key(text).contains(&query))
                },
                |number| surah.number() == number,
            )
        })
    }

    pub fn selected(&self) -> Option<SurahId> {
        self.visible_surahs().nth(self.cursor.selected()?)
    }

    pub fn select(&mut self, id: SurahId) -> bool {
        let index = self.visible_surahs().position(|surah| surah == id);
        if index.is_some() {
            self.cursor.select(index);
        }
        index.is_some()
    }

    fn reselect(&mut self, previous: Option<SurahId>) {
        let index = self
            .visible_surahs()
            .position(|id| Some(id) == previous)
            .or_else(|| self.visible_surahs().next().map(|_| 0));
        self.cursor.select(index);
    }

    pub fn start_search(&mut self, focus: Option<Focus>) {
        if self.search.is_none() {
            self.search = Some(Search {
                query: String::new(),
                original: self.cursor.clone(),
                focus,
            });
        }
    }

    pub fn edit_search(&mut self, key: KeyCode) {
        let previous = self.selected();
        if let Some(search) = &mut self.search {
            if edit_input(&mut search.query, key) {
                self.reselect(previous);
            } else {
                self.navigate(key);
            }
        }
    }

    pub fn cancel_search(&mut self) -> Option<Focus> {
        let search = self.search.take()?;
        self.cursor = search.original;
        search.focus
    }

    pub fn finish_search(&mut self, surah: SurahId) -> Option<Focus> {
        let search = self.search.take()?;
        self.cursor = search.original;
        self.reselect(Some(surah));
        search.focus
    }

    pub fn navigate(&mut self, key: KeyCode) {
        let count = self.visible_surahs().count();
        self.cursor.navigate(count, key);
    }

    pub fn scroll(&mut self, delta: isize) {
        let count = self.visible_surahs().count();
        self.cursor.scroll(count, delta);
    }
}

fn search_key(text: &str) -> String {
    text.chars()
        .filter(|ch| ch.is_alphanumeric())
        .map(|ch| ch.to_ascii_lowercase())
        .collect()
}

impl Section for Home {
    fn title(&self) -> &'static str {
        "library"
    }

    fn render(&mut self, ui: &mut Ui<'_, '_, '_>, area: Rect, _wide: bool) {
        let m = ui.messages;
        if !self.has_surahs() {
            let actions = [
                Button::with_title(CommandId::Editions, m),
                Button::with_title(CommandId::Refresh, m),
            ];
            ui.paragraph(
                below(above(area, button_rows(area.width, &actions)), 1),
                &m.text("no-arabic"),
                ui.styles.base,
            );
            ui.buttons(bottom(area, button_rows(area.width, &actions)), &actions);
            return;
        }

        let area = self.resume_card(ui, area);
        let (list, details) = if area.width >= DETAILS_MIN_COLS {
            // The shell keeps two columns on each side, so this is the 80-column layout.
            let terminal = area.width.saturating_add(4);
            let width = (terminal * 46 / 100).min(LIST_MAX_COLS) - 1;
            let (list, details) = ui.split(area, width);
            (list, Some(details))
        } else {
            (area, None)
        };

        let rows: Vec<_> = self.visible_surahs().collect();
        let count = surah_count(m, rows.len());
        ui.search_field(
            top(list, 1),
            CommandId::Filter,
            self.query(),
            &m.text("search-placeholder"),
            Some(&count),
        );
        let body = below(list, 2);
        ui.focus_area(body, Focus::List);
        if rows.is_empty() {
            ui.paragraph(
                inset_x(body, 2),
                &m.text("no-surahs-found"),
                ui.styles.muted,
            );
        } else {
            let marks = &self.marks;
            ui.list_with(
                body,
                &mut self.cursor,
                rows.len(),
                true,
                |ui, row, index, selected| {
                    let surah = rows[index];
                    surah_row(
                        ui,
                        row,
                        surah,
                        marks.get(&surah.number()).copied(),
                        selected,
                    );
                    Some(RowId::Surah(surah))
                },
            );
        }

        if let (Some(details), Some(surah)) = (details, self.selected()) {
            self.details(ui, details, surah);
        }
    }

    fn select_row(&mut self, row: &RowId) -> bool {
        match row {
            RowId::Surah(surah) => self.select(*surah),
            _ => false,
        }
    }

    fn scroll(&mut self, panel: Focus, delta: isize) {
        if panel == Focus::List {
            self.scroll(delta);
        }
    }

    fn navigate(&mut self, focus: Option<Focus>, key: KeyCode) {
        if focus == Some(Focus::List) {
            self.navigate(key);
        }
    }

    fn edit_input(&mut self, key: KeyCode) {
        self.edit_search(key);
    }

    fn palette_items(&self, items: &mut Vec<Item>, _: &Messages) {
        items.extend(self.surahs.iter().copied().map(Item::surah));
    }
}

impl Home {
    fn details(&self, ui: &mut Ui<'_, '_, '_>, area: Rect, surah: SurahId) {
        let m = ui.messages;
        let entry = surahs::metadata(surah);
        let width = area.width;
        let line = |y: u16| Rect::new(area.x, area.y + y, width, 1);
        let fits = |y: u16| y < area.height;

        ui.label(line(0), &format!("{:03}", surah.number()), ui.styles.muted);
        let arabic_cols = ARABIC_TITLE_COLS.min(width.saturating_sub(5 + width_of(entry.name) + 2));
        ui.label(
            left_of(after(line(0), 5), width.saturating_sub(5 + arabic_cols)),
            entry.name,
            BOLD,
        );
        ui.arabic(
            right_of(line(0), arabic_cols),
            entry.arabic_name,
            ui.styles.accent,
        );

        let revelation = m.text(match entry.revelation {
            Revelation::Meccan => "meccan",
            Revelation::Medinan => "medinan",
        });
        let meaning = if m.indonesian() {
            entry.meaning_id
        } else {
            entry.meaning_en
        };
        ui.label(
            line(1),
            &format!("{meaning} · {revelation} · {}", ayah_count(m, surah)),
            ui.styles.muted,
        );
        let marks = self.marks.get(&surah.number()).copied().unwrap_or_default();
        let info = [
            (marks.recordings > 0).then(|| {
                format!(
                    "{} {}",
                    ui.styles.icons.recitation,
                    counted(m, "local-recordings", marks.recordings)
                )
            }),
            (marks.bookmarks > 0).then(|| {
                format!(
                    "{} {}",
                    ui.styles.icons.bookmark,
                    counted(m, "bookmark-count", marks.bookmarks)
                )
            }),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join("   ");
        ui.label(line(2), &info, ui.styles.ok);

        let mut y = 4;
        if fits(y) {
            let mut actions = vec![
                Button::new(CommandId::OpenSelection, m.text("reading"))
                    .key(ui.shortcut(CommandId::OpenSelection))
                    .primary(),
                Button::new(CommandId::ListenToSelection, m.text("listen"))
                    .key(ui.shortcut(CommandId::ListenToSelection)),
            ];
            if width > 34 {
                actions.push(
                    Button::with_title(CommandId::SelectionActions, m)
                        .key(ui.shortcut(CommandId::SelectionActions)),
                );
            }
            while button_columns(&actions) > width && actions.len() > 1 {
                actions.pop();
            }
            ui.buttons(line(y), &actions);
            y += 2;
        }

        if let Some(text) = self.first_ayah(surah, EditionKind::Translation) {
            let arabic = self.first_ayah(surah, EditionKind::ArabicText);
            let arabic_lines = arabic.map_or_else(Vec::new, |text| {
                ui.layout
                    .lines(text, width, true)
                    .into_iter()
                    .take(2)
                    .collect()
            });
            let lines = ui.layout.lines(text, width, false);
            let lines = &lines[..lines.len().min(3)];
            let needed = 1 + arabic_lines.len() + lines.len() + 1;
            if fits(y + u16::try_from(needed).unwrap_or(u16::MAX) + 3) {
                ui.label(line(y), &m.text("first-ayah"), ui.styles.muted);
                y += 1;
                for arabic in arabic_lines {
                    ui.frame
                        .render_widget(arabic.style(ui.styles.arabic), line(y));
                    y += 1;
                }
                for text in lines {
                    ui.frame.render_widget(text.clone(), line(y));
                    y += 1;
                }
                y += 1;
            }
        }

        if fits(y + 1) {
            ui.label(line(y), &m.text("active-editions"), ui.styles.muted);
            y += 1;
            for edition in &self.editions {
                if !fits(y) {
                    break;
                }
                ui.label(line(y), &kind_name(m, edition.kind), ui.styles.muted);
                let (label, style) = if edition.has_files() {
                    (edition_label(edition), Style::new())
                } else {
                    (m.text("reinstall").into_owned(), ui.styles.warn)
                };
                ui.label(after(line(y), EDITION_LABEL_COLS), &label, style);
                y += 1;
            }
        }
    }

    fn first_ayah(&self, surah: SurahId, kind: EditionKind) -> Option<&str> {
        let reader = match kind {
            EditionKind::ArabicText => self.arabic.as_deref(),
            EditionKind::Translation => self.translation.as_deref(),
        }?;
        let reference = VerseRef::new(reader.edition().numbering, surah, 1).ok()?;
        reader.verse(reference).ok().map(Verse::text)
    }
}

/// One surah: number, Latin name, ♪ and ● marks, ayah count, and the Arabic name.
/// Narrow lists drop the Arabic name first, then the marks and the count.
fn surah_row(
    ui: &mut Ui<'_, '_, '_>,
    row: Rect,
    surah: SurahId,
    marks: Option<Marks>,
    selected: bool,
) {
    let entry = surahs::metadata(surah);
    let tint = |style: Style| {
        if selected {
            ui.styles.selected.patch(Style {
                fg: style.fg,
                ..Style::new()
            })
        } else {
            style
        }
    };
    let (mark, number, name, marks_style, count_style, arabic) = (
        tint(ui.styles.accent),
        tint(if selected {
            ui.styles.accent
        } else {
            ui.styles.muted
        }),
        if selected {
            ui.styles.selected.patch(BOLD)
        } else {
            Style::new()
        },
        tint(ui.styles.ok),
        tint(ui.styles.muted),
        tint(if selected {
            ui.styles.accent
        } else {
            ui.styles.arabic
        }),
    );
    let cols = row.width;
    let at = |x: u16, width: u16| Rect::new(row.x + x, row.y, width.min(cols.saturating_sub(x)), 1);
    if selected {
        ui.label(at(0, 1), ui.styles.icons.cursor, mark);
    }
    ui.label(at(1, 3), &format!("{:>3}", surah.number()), number);
    let arabic_cols = if cols >= 40 { ARABIC_ROW_COLS } else { 0 };
    let counts = cols >= 34;
    let name_cols = cols
        .saturating_sub(6 + arabic_cols + if counts { 9 } else { 0 })
        .saturating_sub(1);
    ui.label(at(6, name_cols), entry.name, name);
    if counts {
        let marks = marks.unwrap_or_default();
        let text = format!(
            "{}{}",
            if marks.recordings > 0 {
                ui.styles.icons.recitation
            } else {
                " "
            },
            if marks.bookmarks > 0 {
                ui.styles.icons.bookmark
            } else {
                " "
            }
        );
        ui.label(at(cols - arabic_cols - 10, 2), &text, marks_style);
        let count = VerseNumbering::Kufan.verse_count(surah);
        ui.label(
            at(cols - arabic_cols - 7, 4),
            &format!("{count:>4}"),
            count_style,
        );
    }
    if arabic_cols > 0 {
        ui.arabic(
            at(cols - arabic_cols - 2, arabic_cols),
            entry.arabic_name,
            arabic,
        );
    }
}

/// A readable name for an edition, such as "Tanzil Uthmani · 1.1" or "Translation A · ID".
pub(in crate::tui) fn edition_label(edition: &Installation) -> String {
    let title = edition
        .edition_id
        .split(['-', '_', '.'])
        .filter(|word| !word.is_empty())
        .map(|word| {
            let mut chars = word.chars();
            chars.next().map_or_else(String::new, |first| {
                first.to_uppercase().chain(chars).collect()
            })
        })
        .collect::<Vec<_>>()
        .join(" ");
    let detail = match edition.kind {
        EditionKind::ArabicText => edition.revision.clone(),
        EditionKind::Translation => edition.language.to_uppercase(),
    };
    format!("{title} · {detail}")
}

fn counted(messages: &Messages, key: &str, count: usize) -> String {
    let one = format!("{key}-one");
    if count == 1 {
        messages.text(&one).into_owned()
    } else {
        messages
            .format(key, &[("count", &count.to_string())])
            .into_owned()
    }
}

fn surah_count(messages: &Messages, count: usize) -> String {
    counted(messages, "surah-count", count)
}

fn ayah_count(messages: &Messages, surah: saleh_reader::SurahId) -> String {
    let count = VerseNumbering::Kufan.verse_count(surah);
    messages
        .format("ayah-count", &[("count", &count.to_string())])
        .into_owned()
}

const MONTHS_ID: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "Mei", "Jun", "Jul", "Agu", "Sep", "Okt", "Nov", "Des",
];
const MONTHS_EN: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

/// When the last reading happened, as "yesterday 21:40" or "Dec 10".
fn read_when(messages: &Messages, read_at: i64, now: DateTime<FixedOffset>) -> String {
    use chrono::Datelike;

    let Some(read) = DateTime::from_timestamp(read_at, 0) else {
        return String::new();
    };
    let read = read.with_timezone(now.offset());
    let indonesian = messages.indonesian();
    let time = read
        .format(if indonesian { "%H.%M" } else { "%H:%M" })
        .to_string();
    match (now.date_naive() - read.date_naive()).num_days() {
        ..=0 => messages
            .format("read-today", &[("time", &time)])
            .into_owned(),
        1 => messages
            .format("read-yesterday", &[("time", &time)])
            .into_owned(),
        _ => {
            let month = read.month0() as usize;
            let mut date = if indonesian {
                format!("{} {}", read.day(), MONTHS_ID[month])
            } else {
                format!("{} {}", MONTHS_EN[month], read.day())
            };
            if read.year() != now.year() {
                date = format!("{date} {}", read.year());
            }
            date
        }
    }
}
