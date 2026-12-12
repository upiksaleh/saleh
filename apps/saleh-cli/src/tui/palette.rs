use std::borrow::Cow;
use std::collections::BTreeMap;

use crossterm::event::KeyCode;
use nucleo_matcher::{
    Config, Matcher, Utf32Str,
    pattern::{CaseMatching, Normalization, Pattern},
};
use saleh_reader::{SurahId, VerseNumbering, VerseRef};

use crate::audio_library::{PlaybackRecord, RecordingEntry};

use super::commands::{Category, CommandContext, CommandId, Keymap, keymap::display_key};
use super::hit::{Focus, FrameMap, RowId};
use super::messages::Messages;
use super::surahs;
use super::theme::Builtin;
use super::ui::{edit_input, list::Choices};

#[cfg(test)]
mod tests;

#[derive(Clone, Copy)]
pub(in crate::tui) enum Mode {
    QuickOpen,
    Commands,
    Themes,
}

impl Mode {
    pub fn title(self) -> &'static str {
        match self {
            Self::QuickOpen => "command-quick-open",
            Self::Commands => "command-palette",
            Self::Themes => "palette-themes",
        }
    }
}

#[derive(Clone, Copy, Eq, Ord, PartialEq, PartialOrd)]
pub(in crate::tui) enum Group {
    Recent,
    Ayahs,
    Surahs,
    Bookmarks,
    Reciters,
    Recordings,
    Themes,
    Commands(Category),
    GoTo,
}

impl Group {
    pub fn title(self, messages: &Messages) -> Cow<'_, str> {
        messages.text(match self {
            Self::Recent => "palette-recent",
            Self::Ayahs => "action-ayah",
            Self::Surahs => "surahs",
            Self::Bookmarks => "bookmarks",
            Self::Reciters => "palette-reciters",
            Self::Recordings => "recordings",
            Self::Themes => "palette-themes",
            Self::Commands(category) => return category.title(messages),
            Self::GoTo => "palette-go-to",
        })
    }
}

#[derive(Clone, Eq, PartialEq)]
pub(in crate::tui) enum Action {
    ReadSurah(SurahId),
    ReadAyah(VerseRef),
    Bookmark(String),
    LocalReciter(String),
    CatalogReciter(String),
    Recording(RowId),
    SearchReciters(String),
    Resume,
    Theme(Builtin),
    Command(CommandId),
}

#[derive(Clone)]
pub(in crate::tui) struct Item {
    group: Group,
    pub label: String,
    pub hint: String,
    pub action: Action,
    terms: String,
}

impl Item {
    fn new(
        group: Group,
        action: Action,
        label: impl Into<String>,
        hint: impl Into<String>,
    ) -> Self {
        let hint = hint.into();
        Self {
            group,
            action,
            label: label.into(),
            terms: hint.clone(),
            hint,
        }
    }

    pub fn surah(id: SurahId) -> Self {
        let meta = surahs::metadata(id);
        let mut item = Self::new(
            Group::Surahs,
            Action::ReadSurah(id),
            meta.name,
            format!("{:03}", id.number()),
        );
        item.terms = format!(
            "{} {} {} {}",
            item.hint, meta.arabic_name, meta.meaning_en, meta.meaning_id
        );
        item
    }

    fn ayah(reference: VerseRef) -> Self {
        Self::new(
            Group::Ayahs,
            Action::ReadAyah(reference),
            surahs::name(reference.surah()),
            format!("{}:{}", reference.surah(), reference.ayah()),
        )
    }

    pub fn recent_ayah(reference: VerseRef, messages: &Messages) -> Self {
        let mut item = Self::ayah(reference);
        item.group = Group::Recent;
        item.terms = format!("{} {}", item.label, item.hint);
        item.label = format!(
            "{} · {}",
            messages.text("palette-continue-reading"),
            item.label
        );
        item
    }

    pub fn resume(record: &PlaybackRecord, messages: &Messages) -> Self {
        let title = format!("{} · {}", surahs::name(record.surah), record.reciter);
        Self::new(
            Group::Recent,
            Action::Resume,
            format!("{} · {title}", messages.text("audio-continue")),
            "",
        )
    }

    pub fn bookmark(name: &str, address: String) -> Self {
        Self::new(
            Group::Bookmarks,
            Action::Bookmark(name.to_owned()),
            name,
            address,
        )
    }

    pub fn recording(row: &RecordingEntry) -> Self {
        Self::new(
            Group::Recordings,
            Action::Recording(RowId::Recording(
                row.surah,
                row.installation,
                row.digest.clone(),
            )),
            format!("{} · {}", surahs::name(row.surah), row.reciter),
            row.surah.to_string(),
        )
    }

    pub fn local_reciter(name: &str, messages: &Messages) -> Self {
        Self::new(
            Group::Reciters,
            Action::LocalReciter(name.to_owned()),
            name,
            messages.text("audio-local"),
        )
    }

    pub fn catalog_reciter(name: &str, code: &str) -> Self {
        Self::new(
            Group::Reciters,
            Action::CatalogReciter(code.to_owned()),
            name,
            code,
        )
    }

    fn theme(builtin: Builtin) -> Self {
        let mut item = Self::new(Group::Themes, Action::Theme(builtin), builtin.name(), "");
        item.terms = builtin.id().to_owned();
        item
    }
}

pub(in crate::tui) enum Row {
    Heading(Group),
    Item(Item),
}

pub(in crate::tui) struct Palette {
    pub mode: Mode,
    pub query: String,
    pub rows: Choices<Row>,
    pub empty: Option<String>,
    pub origin: FrameMap,
    pub origin_focus: Option<Focus>,
    items: Vec<Item>,
    matcher: Matcher,
    preferred: Option<SurahId>,
    online_catalog: bool,
}

impl Palette {
    pub fn new(
        mode: Mode,
        items: Vec<Item>,
        preferred: Option<SurahId>,
        online_catalog: bool,
        origin: FrameMap,
    ) -> Self {
        Self {
            mode,
            query: String::new(),
            rows: Choices::new(Vec::new(), None),
            empty: None,
            origin,
            origin_focus: None,
            items,
            matcher: Matcher::new(Config::DEFAULT),
            preferred,
            online_catalog,
        }
    }

    /// Sections to jump to, listed under "Go to" in quick open.
    pub fn section_items(
        context: &CommandContext,
        keymap: &Keymap,
        messages: &Messages,
    ) -> Vec<Item> {
        [
            (CommandId::Library, "section-quran"),
            (CommandId::Listen, "listen"),
            (CommandId::Bookmarks, "section-saved"),
        ]
        .into_iter()
        .filter(|(id, _)| context.is_active(*id))
        .map(|(id, label)| {
            let hint = keymap.keys_for(id, context).next().map(display_key);
            Item::new(
                Group::GoTo,
                Action::Command(id),
                messages.text(label),
                hint.unwrap_or_default(),
            )
        })
        .collect()
    }

    pub fn theme_items() -> impl Iterator<Item = Item> {
        Builtin::ALL.into_iter().map(Item::theme)
    }

    pub fn command_items(
        context: &CommandContext,
        keymap: &Keymap,
        messages: &Messages,
    ) -> Vec<Item> {
        let mut commands: Vec<_> = context.active_commands().collect();
        commands.sort_by_key(|command| matches!(command.id, CommandId::Back | CommandId::Quit));
        commands
            .into_iter()
            .map(|command| {
                let hint = keymap
                    .keys_for(command.id, context)
                    .map(display_key)
                    .collect::<Vec<_>>()
                    .join(" · ");
                let mut item = Item::new(
                    Group::Commands(command.category),
                    Action::Command(command.id),
                    command.title(messages),
                    hint,
                );
                item.terms = format!("{} {}", command.name, command.category.title(messages));
                item
            })
            .collect()
    }

    pub fn selected(&self) -> Option<&Action> {
        match self.rows.selected()? {
            Row::Item(item) => Some(&item.action),
            Row::Heading(_) => None,
        }
    }

    pub fn select(&mut self, index: usize) -> bool {
        if matches!(self.rows.rows.get(index), Some(Row::Item(_))) {
            self.rows.cursor.select(Some(index));
            true
        } else {
            false
        }
    }

    pub fn select_action(&mut self, action: &Action) {
        self.rows
            .select(|row| matches!(row, Row::Item(item) if item.action == *action));
    }

    pub fn navigate(&mut self, key: KeyCode) {
        self.rows.navigate(key);
        if let Some(index) = self.rows.cursor.selected() {
            if matches!(self.rows.rows.get(index), Some(Row::Heading(_))) {
                let next = if index > 0 && matches!(key, KeyCode::Up | KeyCode::PageUp) {
                    index - 1
                } else {
                    index + 1
                };
                self.select(next);
            }
        }
    }

    pub fn edit(&mut self, key: KeyCode, messages: &Messages) {
        if edit_input(&mut self.query, key) {
            self.refresh(messages);
        }
    }

    pub fn refresh(&mut self, messages: &Messages) {
        let query = self.query.trim();
        let (scope, terms) = Scope::query(self.mode, query);
        self.empty = None;
        if scope == Scope::Ayahs || (!matches!(self.mode, Mode::Themes) && is_address(query)) {
            let results = ayahs(terms, self.preferred, &self.items);
            match results {
                Ok(items) => self.set_rows(items.into_iter().map(|item| (0, item))),
                Err(total) => {
                    self.empty = Some(
                        messages
                            .format("invalid-ayah", &[("total", &total.to_string())])
                            .into_owned(),
                    );
                    self.set_rows(std::iter::empty());
                }
            }
            return;
        }

        if terms.is_empty() && scope == Scope::All {
            // Before typing, quick open offers where to go next instead of every match.
            let start = [Group::Recent, Group::Bookmarks, Group::GoTo, Group::Surahs];
            let mut rows = Vec::new();
            for group in start {
                let items = self.items.iter().filter(|item| item.group == group);
                let mut items = items.map(|item| Row::Item(item.clone())).peekable();
                if items.peek().is_some() {
                    rows.push(Row::Heading(group));
                    rows.extend(items);
                }
            }
            let first = (!rows.is_empty()).then_some(1);
            self.rows = Choices::new(rows, first);
            return;
        }

        let pattern = Pattern::parse(terms, CaseMatching::Ignore, Normalization::Smart);
        let mut buffer = Vec::new();
        let mut matches: Vec<_> = self
            .items
            .iter()
            .filter(|item| scope.includes(item.group))
            .filter_map(|item| {
                let title =
                    pattern.score(Utf32Str::new(&item.label, &mut buffer), &mut self.matcher);
                let aliases =
                    pattern.score(Utf32Str::new(&item.terms, &mut buffer), &mut self.matcher);
                let score = title.max(aliases)?;
                Some((score, item.clone()))
            })
            .collect();
        if matches.is_empty() && scope == Scope::Reciters && self.online_catalog {
            matches.push((
                0,
                Item::new(
                    Group::GoTo,
                    Action::SearchReciters(terms.to_owned()),
                    messages.text("catalog-search"),
                    terms,
                ),
            ));
        }
        self.set_rows(matches);
    }

    fn set_rows(&mut self, matches: impl IntoIterator<Item = (u32, Item)>) {
        let mut by_group = BTreeMap::<_, Vec<_>>::new();
        for (score, item) in matches {
            by_group.entry(item.group).or_default().push((score, item));
        }
        let mut groups: Vec<_> = by_group.into_iter().collect();
        for (_, entries) in &mut groups {
            entries.sort_by_key(|(score, _)| std::cmp::Reverse(*score));
        }
        groups.sort_by_key(|(_, entries)| std::cmp::Reverse(entries[0].0));
        let rows: Vec<_> = groups
            .into_iter()
            .flat_map(|(group, entries)| {
                std::iter::once(Row::Heading(group))
                    .chain(entries.into_iter().map(|(_, item)| Row::Item(item)))
            })
            .collect();
        let first = (!rows.is_empty()).then_some(1);
        self.rows = Choices::new(rows, first);
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Scope {
    All,
    Commands,
    Surahs,
    Ayahs,
    Reciters,
    Bookmarks,
    Themes,
}

impl Scope {
    fn query(mode: Mode, query: &str) -> (Self, &str) {
        let default = match mode {
            Mode::QuickOpen => Self::All,
            Mode::Commands => Self::Commands,
            Mode::Themes => Self::Themes,
        };
        let scope = match query.chars().next() {
            Some('>') => Self::Commands,
            Some('#') => Self::Surahs,
            Some(':') => Self::Ayahs,
            Some('@') => Self::Reciters,
            Some('*') => Self::Bookmarks,
            _ => return (default, query),
        };
        (scope, query[1..].trim())
    }

    fn includes(self, group: Group) -> bool {
        match self {
            Self::All => true,
            Self::Commands => matches!(group, Group::Commands(_)),
            Self::Surahs => group == Group::Surahs,
            Self::Ayahs => group == Group::Ayahs,
            Self::Reciters => group == Group::Reciters,
            Self::Bookmarks => group == Group::Bookmarks,
            Self::Themes => group == Group::Themes,
        }
    }
}

fn split_address(terms: &str) -> Option<(&str, &str)> {
    if let Some((surah, ayah)) = terms.split_once(':') {
        return Some((surah.trim(), ayah.trim()));
    }
    let mut fields = terms.split_whitespace();
    let address = (fields.next()?, fields.next()?);
    fields.next().is_none().then_some(address)
}

fn is_address(terms: &str) -> bool {
    split_address(terms).is_some_and(|(surah, ayah)| {
        !surah.is_empty()
            && surah.bytes().all(|ch| ch.is_ascii_digit())
            && ayah.bytes().all(|ch| ch.is_ascii_digit())
    })
}

fn ayahs(terms: &str, preferred: Option<SurahId>, candidates: &[Item]) -> Result<Vec<Item>, u16> {
    let (number, verse) = split_address(terms).unwrap_or((terms, ""));
    let surah = if number.is_empty() {
        preferred
    } else {
        number
            .parse::<u16>()
            .ok()
            .and_then(|n| SurahId::try_from(n).ok())
    };
    let Some(surah) = surah.filter(|id| {
        candidates
            .iter()
            .any(|item| item.action == Action::ReadSurah(*id))
    }) else {
        return Ok(Vec::new());
    };

    let numbering = VerseNumbering::Kufan;
    if !verse.is_empty() {
        let reference = verse
            .parse::<u16>()
            .ok()
            .and_then(|ayah| VerseRef::new(numbering, surah, ayah).ok())
            .ok_or_else(|| numbering.verse_count(surah))?;
        return Ok(vec![Item::ayah(reference)]);
    }
    Ok((1..=numbering.verse_count(surah))
        .filter_map(|ayah| VerseRef::new(numbering, surah, ayah).ok())
        .map(Item::ayah)
        .collect())
}
