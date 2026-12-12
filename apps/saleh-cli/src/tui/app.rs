use std::path::PathBuf;
use std::time::{Duration, Instant};

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::layout::Position;
use saleh_reader::EditionKind;

use crate::bookmarks::{Bookmark, Bookmarks, OpenedEdition};
use crate::editions::{EditionSource, Library};
use crate::playback::{Playback, SeekInfo};
use crate::profile::StoreResult;

use super::interaction::{
    Action, Focus, FrameMap, Layer, ListCursor, Pointer, RowId, Scroll, Target,
};
use super::listen::{self, Browser, Choices, Outcome, Screen};
use super::messages::{Language, Messages};
use super::reading::{Editions, Home, Reading, edit_input, edition_details, source_details};
use super::surahs;

pub(super) const MIN_WIDTH: u16 = 28;
pub(super) const MIN_HEIGHT: u16 = 12;
const SEEK_STEP: Duration = Duration::from_secs(5);

pub(super) enum Effect {
    None,
    Copy(String),
    Quit,
}

pub(super) enum Page {
    Home(Home),
    Reading(Box<Reading>),
    Listen(Browser),
    Bookmarks(Choices<(String, Bookmark)>),
}

impl Page {
    fn preferred_focus(&self) -> Focus {
        match self {
            Self::Reading(_) => Focus::Text,
            Self::Listen(browser) if matches!(browser.screen(), Screen::Search(_)) => Focus::Input,
            _ => Focus::List,
        }
    }

    pub fn title(&self) -> &'static str {
        match self {
            Self::Home(_) => "library",
            Self::Reading(_) => "reading",
            Self::Listen(browser) => browser.screen().title(),
            Self::Bookmarks(_) => "bookmarks",
        }
    }
}

pub(super) enum Dialog {
    Menu,
    ReaderActions,
    Editions(Editions),
    Ayahs { cursor: ListCursor, total: u16 },
    Text(TextDialog),
    Input(InputDialog),
    Player,
}

impl Dialog {
    fn preferred_focus(&self) -> Option<Focus> {
        match self {
            Self::Editions(_) | Self::Ayahs { .. } => Some(Focus::List),
            Self::Text(_) => Some(Focus::Text),
            Self::Input(_) => Some(Focus::Input),
            Self::Player => Some(Focus::Button(Action::Toggle)),
            _ => None,
        }
    }
}

pub(super) struct TextDialog {
    pub title: &'static str,
    pub body: String,
    pub scroll: Scroll,
    pub recovery: Option<Action>,
}

#[derive(Clone, Copy)]
pub(super) enum InputKind {
    Bookmark,
    Ayah,
    Time(u64),
}

pub(super) struct InputDialog {
    pub kind: InputKind,
    pub value: String,
    pub error: Option<String>,
}

pub(super) struct PlayerView {
    pub session: u64,
    pub position: Duration,
    pub preview: Option<Duration>,
    pub info: SeekInfo,
    pub paused: bool,
    pub streaming: bool,
    pub title: String,
}

pub(super) struct View<'a> {
    pub page: &'a mut Page,
    pub dialog: Option<&'a mut Dialog>,
    pub focus: Option<Focus>,
    pub preferred: Option<Focus>,
    pub messages: &'a Messages,
    pub notice: Option<&'a str>,
    pub offline: bool,
    pub free_reading: bool,
    pub player: Option<PlayerView>,
}

pub(super) struct App {
    profile: PathBuf,
    language: Language,
    offline: bool,
    library: Library,
    bookmarks: Bookmarks,
    pages: Vec<Layer<Page>>,
    dialogs: Vec<Layer<Dialog>>,
    download: Option<BackgroundDownload>,
    messages: Messages,
    notice: Option<String>,
    playback: Option<Box<Playback>>,
    session: u64,
    seek_info: SeekInfo,
    map: FrameMap,
    pointer: Pointer,
}

struct BackgroundDownload {
    browser: Browser,
    failure: Option<String>,
}

impl App {
    pub(super) fn new(profile: PathBuf, language: Language, offline: bool) -> StoreResult<Self> {
        let bookmarks = Bookmarks::new(&profile);
        let library = Library::new(profile.clone());
        let home = Home::load(&library)?;
        Ok(Self {
            profile,
            language,
            offline,
            library,
            bookmarks,
            pages: vec![Layer::new(Page::Home(home))],
            dialogs: Vec::new(),
            download: None,
            messages: Messages::new(language),
            notice: None,
            playback: None,
            session: 0,
            seek_info: SeekInfo::default(),
            map: FrameMap::default(),
            pointer: Pointer::default(),
        })
    }

    fn current(&self) -> &Layer<Page> {
        self.pages.last().expect("the library page stays open")
    }

    fn page_mut(&mut self) -> &mut Page {
        &mut self
            .pages
            .last_mut()
            .expect("the library page stays open")
            .content
    }

    fn requested_focus(&self) -> Option<Focus> {
        if let Some(dialog) = self.dialogs.last() {
            dialog.focus
        } else if let Page::Listen(browser) = &self.current().content {
            browser.focus()
        } else {
            self.current().focus
        }
    }

    fn preferred_focus(&self) -> Option<Focus> {
        match self.dialogs.last() {
            Some(dialog) => dialog.content.preferred_focus(),
            None => Some(self.current().content.preferred_focus()),
        }
    }

    fn focus(&self) -> Option<Focus> {
        let requested = self.requested_focus();
        let preferred = self.preferred_focus();
        if self.map.area.is_empty() {
            requested.or(preferred)
        } else {
            self.map.focus(requested, preferred)
        }
    }

    fn set_focus(&mut self, focus: Focus) {
        if let Some(dialog) = self.dialogs.last_mut() {
            dialog.focus = Some(focus);
        } else if let Page::Listen(browser) = self.page_mut() {
            browser.set_focus(focus);
        } else {
            self.pages
                .last_mut()
                .expect("the library page stays open")
                .focus = Some(focus);
        }
    }

    pub(super) fn view(&mut self) -> View<'_> {
        let focus = self.requested_focus();
        let preferred = self.preferred_focus();
        let free_reading = self.free_reading();
        let player = self.playback.as_ref().map(|p| PlayerView {
            session: self.session,
            position: p.position,
            preview: self.pointer.preview(),
            info: self.seek_info,
            paused: p.paused,
            streaming: p.streaming,
            title: format!("{} · {}", surahs::name(p.surah), p.reciter),
        });
        View {
            page: &mut self
                .pages
                .last_mut()
                .expect("the library page stays open")
                .content,
            dialog: self.dialogs.last_mut().map(|d| &mut d.content),
            focus,
            preferred,
            messages: &self.messages,
            notice: self
                .notice
                .as_deref()
                .or_else(|| self.download.as_ref()?.browser.status.as_deref()),
            offline: self.offline,
            free_reading,
            player,
        }
    }

    pub(super) fn set_frame(&mut self, map: FrameMap) {
        self.pointer.redraw(&self.map, &map);
        self.map = map;
    }

    pub(super) fn frame_size(&self) -> (u16, u16) {
        (self.map.area.width, self.map.area.height)
    }

    pub(super) fn invalidate_frame(&mut self) {
        self.map = FrameMap::default();
        self.pointer.cancel();
    }

    fn open_dialog(&mut self, dialog: Dialog) {
        self.dialogs.push(Layer::new(dialog));
        self.invalidate_frame();
    }

    fn close_dialog(&mut self) {
        self.dialogs.pop();
        self.invalidate_frame();
    }

    fn text_dialog(&mut self, title: &'static str, body: String, recovery: Option<Action>) {
        self.open_dialog(Dialog::Text(TextDialog {
            title,
            body,
            recovery,
            scroll: Scroll::default(),
        }));
    }

    fn input_dialog(&mut self, kind: InputKind) {
        self.open_dialog(Dialog::Input(InputDialog {
            kind,
            value: String::new(),
            error: None,
        }));
    }

    fn error(&mut self, error: Box<dyn std::error::Error>) -> Effect {
        self.text_dialog("error", error.to_string(), None);
        Effect::None
    }

    pub(super) fn ticking(&self) -> bool {
        self.playback.is_some()
            || self.busy()
            || self.download.as_ref().is_some_and(|d| d.browser.busy())
    }

    pub(super) fn stop(&mut self) -> StoreResult<()> {
        listen::stop(&mut self.playback)
    }

    pub(super) fn tick(&mut self) {
        if let Some(player) = &mut self.playback {
            match player.poll() {
                Ok(false) => self.seek_info = player.seek_info().unwrap_or_default(),
                Ok(true) => self.finish_playback(self.messages.text("audio-finished").into_owned()),
                Err(error) => self.finish_playback(error.to_string()),
            }
        }
        if let Some(Layer {
            content: Page::Listen(browser),
            ..
        }) = self.pages.last_mut()
        {
            let was_busy = browser.busy();
            let outcome = browser.poll(&self.messages);
            if was_busy && !browser.busy() {
                self.invalidate_frame();
            }
            match outcome {
                Ok(outcome) => self.listen_outcome(outcome),
                Err(error) => {
                    self.error(error);
                }
            }
        }
        if let Some(download) = &mut self.download {
            let failure = match download.browser.poll(&self.messages) {
                Ok(Outcome::Failed(error, _)) => Some(error),
                Err(error) => Some(error.to_string()),
                _ => None,
            };
            if failure.is_some() {
                download.failure = failure;
                download.browser.status = Some(self.messages.text("download-failed").into_owned());
            }
        }
    }

    fn finish_playback(&mut self, notice: String) {
        self.playback = None;
        self.seek_info = SeekInfo::default();
        if let Some(index) = self.dialogs.iter().position(|d| {
            matches!(
                d.content,
                Dialog::Player
                    | Dialog::Input(InputDialog {
                        kind: InputKind::Time(_),
                        ..
                    })
            )
        }) {
            self.dialogs.truncate(index);
        }
        self.notice = Some(notice);
        self.invalidate_frame();
    }

    fn listen_outcome(&mut self, outcome: Outcome) {
        match outcome {
            Outcome::Stay => (),
            Outcome::Close => {
                self.pages.pop();
                self.invalidate_frame();
            }
            Outcome::Playing(mut player) => {
                self.pages.pop();
                self.session = self.session.wrapping_add(1);
                self.seek_info = player.seek_info().unwrap_or_default();
                if !player.resumable {
                    self.notice = Some(self.messages.text("audio-no-revision").into_owned());
                }
                self.playback = Some(player);
                self.invalidate_frame();
            }
            Outcome::Failed(message, recovery) => self.text_dialog("error", message, recovery),
        }
    }

    pub(super) fn on_mouse(&mut self, event: MouseEvent, now: Instant) -> Effect {
        if event.modifiers.contains(KeyModifiers::SHIFT) {
            self.pointer.cancel();
            return Effect::None;
        }
        let pos = Position::new(event.column, event.row);
        let result = match event.kind {
            MouseEventKind::Down(MouseButton::Left) => match self.map.hit(pos).cloned() {
                Some(Target::Row(row)) => {
                    if self.select_row(&row) {
                        self.pointer.row_down(row, pos.y);
                        self.set_focus(Focus::List);
                    }
                    Ok(())
                }
                Some(Target::Control(Focus::Button(action))) => return self.dispatch(action),
                Some(Target::Control(focus)) => {
                    self.pointer.cancel();
                    self.set_focus(focus);
                    Ok(())
                }
                Some(Target::Seek(bar)) => {
                    self.set_focus(Focus::Seek);
                    self.pointer.start_drag(bar, pos.x);
                    Ok(())
                }
                None => {
                    self.pointer.cancel();
                    Ok(())
                }
            },
            MouseEventKind::Drag(MouseButton::Left) => {
                self.pointer.drag(pos.x);
                Ok(())
            }
            MouseEventKind::Up(MouseButton::Left) => {
                if let Some((session, offset)) = self.pointer.release(pos.x) {
                    self.seek(session, offset)
                } else if self.pointer.row_up(self.map.hit(pos), pos.y, now) {
                    return self.dispatch(Action::Primary);
                } else {
                    Ok(())
                }
            }
            MouseEventKind::ScrollDown | MouseEventKind::ScrollUp => {
                self.pointer.cancel();
                if let Some(panel) = self.map.panel_at(pos) {
                    let delta = if event.kind == MouseEventKind::ScrollDown {
                        3
                    } else {
                        -3
                    };
                    self.scroll(panel, delta);
                }
                Ok(())
            }
            _ => Ok(()),
        };
        match result {
            Ok(()) => Effect::None,
            Err(error) => self.error(error),
        }
    }

    fn select_row(&mut self, row: &RowId) -> bool {
        if let Some(dialog) = self.dialogs.last_mut() {
            return match (&mut dialog.content, row) {
                (Dialog::Editions(editions), RowId::Edition(id)) => editions
                    .choices
                    .select(|entry| entry.as_ref().map(|edition| edition.installation_id) == *id),
                (Dialog::Ayahs { cursor, total }, RowId::Ayah(ayah))
                    if (1..=*total).contains(ayah) =>
                {
                    cursor.select(Some(usize::from(*ayah - 1)));
                    true
                }
                _ => false,
            };
        }
        match (self.page_mut(), row) {
            (Page::Home(home), RowId::Surah(surah)) => home.select(*surah),
            (Page::Reading(reading), RowId::Ayah(ayah)) => {
                reading.set_ayah(*ayah);
                true
            }
            (Page::Bookmarks(rows), RowId::Bookmark(name)) => rows.select(|(n, _)| n == name),
            (Page::Listen(browser), _) if !browser.busy() => browser.screen_mut().select(row),
            _ => false,
        }
    }

    fn scroll(&mut self, panel: Focus, delta: isize) {
        if let Some(dialog) = self.dialogs.last_mut() {
            match (&mut dialog.content, panel) {
                (Dialog::Editions(editions), Focus::List) => editions.choices.scroll(delta),
                (Dialog::Ayahs { cursor, total }, Focus::List) => {
                    cursor.scroll(usize::from(*total), delta)
                }
                (Dialog::Text(text), Focus::Text) => text.scroll.scroll(delta),
                _ => (),
            }
        } else {
            match (self.page_mut(), panel) {
                (Page::Home(home), Focus::List) => home.scroll(delta),
                (Page::Reading(reading), Focus::List) => {
                    let total = reading.total();
                    reading.ayahs.scroll(usize::from(total), delta);
                }
                (Page::Reading(reading), Focus::Text) => reading.scroll.scroll(delta),
                (Page::Bookmarks(rows), Focus::List) => rows.scroll(delta),
                (Page::Listen(browser), Focus::List) => browser.screen_mut().scroll(delta),
                _ => (),
            }
        }
    }

    pub(super) fn on_key(&mut self, key: KeyEvent) -> Effect {
        if key.code == KeyCode::Char('c') && key.modifiers.contains(KeyModifiers::CONTROL) {
            return Effect::Quit;
        }
        if key
            .modifiers
            .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT | KeyModifiers::SUPER)
        {
            return Effect::None;
        }
        let was_dragging = self.pointer.dragging();
        self.pointer.cancel();
        if !self.map.area.is_empty()
            && (self.map.area.width < MIN_WIDTH || self.map.area.height < MIN_HEIGHT)
        {
            return if key.code == KeyCode::Char('q') {
                Effect::Quit
            } else {
                Effect::None
            };
        }
        let code = key.code;
        let focus = self.focus();
        match code {
            KeyCode::Esc if was_dragging => return Effect::None,
            KeyCode::Esc => return self.dispatch(Action::Back),
            KeyCode::Tab | KeyCode::BackTab => {
                let reverse =
                    code == KeyCode::BackTab || key.modifiers.contains(KeyModifiers::SHIFT);
                if let Some(next) = self.map.tab(focus, reverse) {
                    self.set_focus(next);
                }
                return Effect::None;
            }
            KeyCode::Enter => {
                return match focus {
                    Some(Focus::Button(action)) => self.dispatch(action),
                    Some(Focus::List | Focus::Input) => self.dispatch(Action::Primary),
                    Some(Focus::Seek) => self.dispatch(Action::Time),
                    _ => Effect::None,
                };
            }
            _ => (),
        }
        if focus == Some(Focus::Input) {
            self.type_input(code);
            return Effect::None;
        }
        if focus == Some(Focus::Seek) && matches!(code, KeyCode::Left | KeyCode::Right) {
            return match self.seek_relative(code == KeyCode::Right) {
                Ok(()) => Effect::None,
                Err(error) => self.error(error),
            };
        }
        if let Some(action) = self.shortcut(code) {
            return self.dispatch(action);
        }
        self.navigate(code, focus);
        Effect::None
    }

    fn type_input(&mut self, code: KeyCode) {
        if let Some(Layer {
            content: Dialog::Input(input),
            ..
        }) = self.dialogs.last_mut()
        {
            if edit_input(&mut input.value, code) {
                input.error = None;
            }
            return;
        }
        match self.page_mut() {
            Page::Home(home) => home.edit_search(code),
            Page::Listen(browser) if !browser.busy() => {
                if let Screen::Search(query) = browser.screen_mut() {
                    edit_input(query, code);
                }
            }
            _ => (),
        }
    }

    fn shortcut(&self, key: KeyCode) -> Option<Action> {
        if let Some(dialog) = self.dialogs.last() {
            return match (&dialog.content, key) {
                (Dialog::Input(_), _) => None,
                (_, KeyCode::Char('q')) => Some(Action::Quit),
                (Dialog::Editions(_), KeyCode::Char('i')) => Some(Action::Details),
                (Dialog::Ayahs { .. }, KeyCode::Char('g')) => Some(Action::Jump),
                (Dialog::Player, KeyCode::Char(' ')) => Some(Action::Toggle),
                (Dialog::Player, KeyCode::Char('i')) => Some(Action::Credit),
                _ => None,
            };
        }
        match (&self.current().content, key) {
            (_, KeyCode::Char('q')) => Some(Action::Quit),
            (_, KeyCode::Char(' ')) if self.playback.is_some() => Some(Action::Toggle),
            (_, KeyCode::Char('?')) => Some(Action::Help),
            (_, KeyCode::Char('p')) if self.playback.is_some() => Some(Action::Player),
            (_, KeyCode::Char('l')) => Some(Action::Listen),
            (_, KeyCode::Char('b')) => Some(Action::Bookmarks),
            (_, KeyCode::Char('i'))
                if self.playback.is_some()
                    && !matches!(&self.current().content, Page::Listen(_)) =>
            {
                Some(Action::Credit)
            }
            (Page::Home(_), KeyCode::Char('/')) => Some(Action::Filter),
            (Page::Home(_), KeyCode::Char('e')) => Some(Action::Editions),
            (Page::Home(_), KeyCode::Char('r')) => Some(Action::Refresh),
            (Page::Reading(_), KeyCode::Char('g')) => Some(Action::Jump),
            (Page::Reading(_), KeyCode::Char('t')) => Some(Action::Translations),
            (Page::Reading(_), KeyCode::Char('m')) => Some(Action::Bookmark),
            (Page::Reading(_), KeyCode::Char('a')) => Some(Action::Sources),
            (Page::Reading(_), KeyCode::Char('y')) => Some(Action::Copy),
            (Page::Listen(_), KeyCode::Char('/')) => Some(Action::Catalog),
            (Page::Listen(_), KeyCode::Char('0')) => Some(Action::Restart),
            (Page::Listen(_), KeyCode::Char('d')) => Some(Action::Download),
            (Page::Listen(_) | Page::Bookmarks(_), KeyCode::Char('i')) => Some(Action::Details),
            _ => None,
        }
    }

    fn navigate(&mut self, key: KeyCode, focus: Option<Focus>) {
        if let Some(dialog) = self.dialogs.last_mut() {
            match (&mut dialog.content, focus) {
                (Dialog::Editions(editions), Some(Focus::List)) => editions.choices.navigate(key),
                (Dialog::Ayahs { cursor, total }, Some(Focus::List)) => {
                    cursor.navigate(usize::from(*total), key)
                }
                (Dialog::Text(text), Some(Focus::Text)) => text.scroll.navigate(key, true),
                _ => (),
            }
            return;
        }
        match (self.page_mut(), focus) {
            (Page::Home(home), Some(Focus::List)) => home.navigate(key),
            (Page::Reading(reading), Some(Focus::List | Focus::Text)) => {
                reading.scroll.navigate(key, reading.bookmark.is_some());
                reading.move_ayah(key);
            }
            (Page::Bookmarks(rows), Some(Focus::List)) => rows.navigate(key),
            (Page::Listen(browser), Some(Focus::List)) if !browser.busy() => {
                browser.screen_mut().navigate(key);
            }
            _ => (),
        }
    }

    fn dispatch(&mut self, action: Action) -> Effect {
        self.pointer.cancel();
        self.notice = None;
        match self.activate(action) {
            Ok(effect) => effect,
            Err(error) => self.error(error),
        }
    }

    fn activate(&mut self, action: Action) -> StoreResult<Effect> {
        if matches!(
            self.dialogs.last().map(|d| &d.content),
            Some(Dialog::Menu | Dialog::ReaderActions)
        ) && !matches!(action, Action::Back | Action::Quit)
        {
            self.close_dialog();
        }
        if matches!(self.dialogs.last().map(|d| &d.content),
            Some(Dialog::Text(text)) if text.recovery == Some(action))
        {
            self.close_dialog();
        }
        match action {
            Action::Quit => return Ok(Effect::Quit),
            Action::Back => return self.back(),
            Action::Primary => self.primary()?,
            Action::Menu => self.open_dialog(Dialog::Menu),
            Action::ReaderActions => self.open_dialog(Dialog::ReaderActions),
            Action::Library => self.go_to_library(),
            Action::Bookmarks => self.show_bookmarks()?,
            Action::Listen | Action::ListenToSelection => self.show_listen()?,
            Action::Help => self.help(),
            Action::Filter => {
                let focus = self.requested_focus();
                if let Page::Home(home) = self.page_mut() {
                    if home.has_surahs() {
                        home.start_search(focus);
                        self.set_focus(Focus::Input);
                        self.invalidate_frame();
                    }
                }
            }
            Action::Refresh => self.refresh_home()?,
            Action::Editions => {
                self.open_dialog(Dialog::Editions(Editions::load(&self.library, false)?))
            }
            Action::Translations => {
                if self.free_reading() {
                    self.open_dialog(Dialog::Editions(Editions::load(&self.library, true)?));
                }
            }
            Action::Ayahs => {
                if let Page::Reading(reading) = &self.current().content {
                    let cursor = ListCursor::new(Some(usize::from(reading.ayah - 1)));
                    self.open_dialog(Dialog::Ayahs {
                        cursor,
                        total: reading.total(),
                    });
                }
            }
            Action::Jump if self.free_reading() => self.input_dialog(InputKind::Ayah),
            Action::Jump => (),
            Action::Previous | Action::Next => {
                if let Page::Reading(reading) = self.page_mut() {
                    reading.move_ayah(if action == Action::Next {
                        KeyCode::Down
                    } else {
                        KeyCode::Up
                    });
                }
            }
            Action::Bookmark => self.input_dialog(InputKind::Bookmark),
            Action::Sources => {
                if let Page::Reading(reading) = &self.current().content {
                    self.text_dialog("sources", source_details(&self.messages, reading), None);
                }
            }
            Action::Copy => {
                if let Page::Reading(reading) = &self.current().content {
                    let text = reading.verse().text().to_owned();
                    self.notice = Some(self.messages.text("copy-sent").into_owned());
                    return Ok(Effect::Copy(text));
                }
            }
            Action::Details => self.details(),
            Action::Catalog | Action::Restart | Action::Download => self.browser_action(action)?,
            Action::Player => {
                if self.playback.is_some() {
                    self.open_dialog(Dialog::Player);
                }
            }
            Action::Toggle => {
                if let Some(player) = &mut self.playback {
                    player.pause(!player.paused)?;
                }
            }
            Action::Time => {
                if self.seek_limit().is_some() {
                    self.input_dialog(InputKind::Time(self.session));
                }
            }
            Action::Credit => {
                if let Some(p) = &self.playback {
                    self.text_dialog(
                        "audio-source",
                        format!(
                            "{} · {}\n{}\n{}",
                            surahs::name(p.surah),
                            p.reciter,
                            p.source,
                            p.attribution
                        ),
                        None,
                    );
                }
            }
        }
        Ok(Effect::None)
    }

    fn free_reading(&self) -> bool {
        matches!(&self.current().content, Page::Reading(reading) if reading.bookmark.is_none())
    }

    fn back(&mut self) -> StoreResult<Effect> {
        if !self.dialogs.is_empty() {
            self.close_dialog();
        } else if matches!(&self.current().content, Page::Listen(browser) if browser.downloading())
        {
            if let Some(Layer {
                content: Page::Listen(browser),
                ..
            }) = self.pages.pop()
            {
                self.download = Some(BackgroundDownload {
                    browser,
                    failure: None,
                });
                self.invalidate_frame();
            }
        } else if matches!(&self.current().content, Page::Listen(_)) {
            self.browser_action(Action::Back)?;
        } else if let Some(Layer {
            content: Page::Home(home),
            focus,
        }) = self.pages.last_mut()
        {
            if home.query().is_none() {
                return Ok(Effect::Quit);
            }
            *focus = home.cancel_search();
            self.invalidate_frame();
        } else {
            self.pages.pop();
            self.invalidate_frame();
        }
        Ok(Effect::None)
    }

    fn primary(&mut self) -> StoreResult<()> {
        if let Some(dialog) = self.dialogs.last() {
            match &dialog.content {
                Dialog::Input(_) => self.submit_input()?,
                Dialog::Editions(editions) => {
                    if let Some(choice) = editions.choices.selected() {
                        self.choose_edition(
                            choice.as_ref().map(|e| e.installation_id),
                            editions.translations_only,
                        )?;
                    }
                }
                Dialog::Ayahs { cursor, .. } => {
                    if let Some(ayah) = cursor.selected().map(|idx| idx as u16 + 1) {
                        self.close_dialog();
                        if let Page::Reading(reading) = self.page_mut() {
                            reading.set_ayah(ayah);
                        }
                    }
                }
                _ => (),
            }
            return Ok(());
        }
        match &self.current().content {
            Page::Home(home) => {
                if let Some(surah) = home.selected() {
                    let reading = Reading::open(&self.library, surah)?;
                    if let Some(Layer {
                        content: Page::Home(home),
                        focus,
                    }) = self.pages.last_mut()
                    {
                        if home.query().is_some() {
                            *focus = home.finish_search(surah);
                        }
                    }
                    self.pages
                        .push(Layer::new(Page::Reading(Box::new(reading))));
                    self.invalidate_frame();
                }
            }
            Page::Bookmarks(rows) => {
                if let Some((name, _)) = rows.selected() {
                    let reading = Reading::open_bookmark(&self.bookmarks, name)?;
                    self.pages
                        .push(Layer::new(Page::Reading(Box::new(reading))));
                    self.invalidate_frame();
                }
            }
            Page::Listen(_) => self.browser_action(Action::Primary)?,
            Page::Reading(_) => (),
        }
        Ok(())
    }

    fn submit_input(&mut self) -> StoreResult<()> {
        let Some(Layer {
            content: Dialog::Input(input),
            ..
        }) = self.dialogs.last()
        else {
            return Ok(());
        };
        let value = input.value.clone();
        match input.kind {
            InputKind::Bookmark => {
                if let Page::Reading(reading) = &self.current().content {
                    let saved = self.bookmarks.save_verse(
                        &value,
                        reading.verse().reference(),
                        &reading.arabic,
                        reading.translated().map(|(edition, _)| edition),
                    );
                    match saved {
                        Ok(_) => {
                            self.close_dialog();
                            self.notice = Some(
                                self.messages
                                    .format("bookmark-saved", &[("name", &value)])
                                    .into_owned(),
                            );
                        }
                        Err(error) => self.input_error(error.to_string()),
                    }
                }
            }
            InputKind::Ayah => {
                if let Page::Reading(reading) = self.page_mut() {
                    let total = reading.total();
                    if let Some(ayah) = value
                        .trim()
                        .parse::<u16>()
                        .ok()
                        .filter(|n| (1..=total).contains(n))
                    {
                        reading.set_ayah(ayah);
                        self.close_dialog();
                        if matches!(
                            self.dialogs.last().map(|d| &d.content),
                            Some(Dialog::Ayahs { .. })
                        ) {
                            self.close_dialog();
                        }
                    } else {
                        let error = self
                            .messages
                            .format("invalid-ayah", &[("total", &total.to_string())])
                            .into_owned();
                        self.input_error(error);
                    }
                }
            }
            InputKind::Time(session) => {
                if let Some(offset) = parse_time(&value)
                    .filter(|offset| self.seek_limit().is_some_and(|d| *offset <= d))
                {
                    self.close_dialog();
                    self.seek(session, offset)?;
                } else {
                    self.input_error(self.messages.text("invalid-time").into_owned());
                }
            }
        }
        Ok(())
    }

    fn input_error(&mut self, error: String) {
        if let Some(Layer {
            content: Dialog::Input(input),
            focus,
        }) = self.dialogs.last_mut()
        {
            input.error = Some(error);
            *focus = Some(Focus::Input);
        }
    }

    fn browser_action(&mut self, action: Action) -> StoreResult<()> {
        if let Some(Layer {
            content: Page::Listen(browser),
            ..
        }) = self.pages.last_mut()
        {
            let outcome = browser.activate(action, &self.messages, &mut self.playback)?;
            self.invalidate_frame();
            self.listen_outcome(outcome);
        }
        Ok(())
    }

    fn go_to_library(&mut self) {
        if !self.busy() {
            self.pages.truncate(1);
            self.invalidate_frame();
        }
    }

    fn show_bookmarks(&mut self) -> StoreResult<()> {
        if self.busy() || matches!(&self.current().content, Page::Bookmarks(_)) {
            return Ok(());
        }
        let items = self.bookmarks.list()?;
        if let Some(index) = self
            .pages
            .iter()
            .rposition(|p| matches!(p.content, Page::Bookmarks(_)))
        {
            self.pages.truncate(index + 1);
            if let Page::Bookmarks(rows) = self.page_mut() {
                let selected = rows.selected().map(|(name, _)| name);
                let index = items.iter().position(|(name, _)| Some(name) == selected);
                *rows = Choices::new(items, index);
            }
        } else {
            self.pages
                .push(Layer::new(Page::Bookmarks(Choices::new(items, None))));
        }
        self.invalidate_frame();
        Ok(())
    }

    fn show_listen(&mut self) -> StoreResult<()> {
        if matches!(&self.current().content, Page::Listen(_)) {
            return Ok(());
        }
        if let Some(download) = self.download.take() {
            self.pages.push(Layer::new(Page::Listen(download.browser)));
            self.invalidate_frame();
            if let Some(error) = download.failure {
                self.text_dialog("error", error, Some(Action::Download));
            }
            return Ok(());
        }
        let preferred = self.pages.iter().rev().find_map(|p| match &p.content {
            Page::Home(home) => home.selected(),
            Page::Reading(reading) => Some(reading.surah),
            _ => None,
        });
        self.pages.push(Layer::new(Page::Listen(Browser::new(
            &self.profile,
            self.language,
            self.offline,
            preferred,
        )?)));
        self.invalidate_frame();
        Ok(())
    }

    fn busy(&self) -> bool {
        matches!(&self.current().content, Page::Listen(browser) if browser.busy())
    }

    fn refresh_home(&mut self) -> StoreResult<()> {
        if let Some(Layer {
            content: Page::Home(home),
            ..
        }) = self.pages.first_mut()
        {
            home.refresh(&self.library)?;
        }
        Ok(())
    }

    fn choose_edition(&mut self, id: Option<i64>, translations_only: bool) -> StoreResult<()> {
        let selected = if let Some(id) = id {
            Some(self.library.select(id)?)
        } else {
            self.library.clear_translation()?;
            None
        };
        if translations_only {
            let translation = selected
                .map(|edition| {
                    OpenedEdition::open(EditionSource::Installed(edition), EditionKind::Translation)
                })
                .transpose()?;
            if let Page::Reading(reading) = self.page_mut() {
                reading.translation = translation;
                reading.translation_error = None;
            }
        }
        self.refresh_home()?;
        self.close_dialog();
        Ok(())
    }

    fn details(&mut self) {
        let details = match self.dialogs.last().map(|d| &d.content) {
            Some(Dialog::Editions(editions)) => editions
                .choices
                .selected()
                .and_then(Option::as_ref)
                .map(|edition| ("details", edition_details(&self.messages, edition))),
            None => match &self.current().content {
                Page::Bookmarks(rows) => rows
                    .selected()
                    .map(|(name, b)| ("bookmarks", format!("{name}\n{b}"))),
                Page::Listen(browser) if !browser.busy() => {
                    listen::details(browser.screen(), &self.messages)
                        .map(|text| ("recording-details", text))
                }
                _ => None,
            },
            _ => None,
        };
        if let Some((title, body)) = details {
            self.text_dialog(title, body, None);
        }
    }

    fn help(&mut self) {
        if self.busy() {
            return;
        }
        let key = match &self.current().content {
            Page::Home(_) => "help-library",
            Page::Reading(_) => "help-reader",
            Page::Listen(_) => "help-listen",
            Page::Bookmarks(_) => "help-bookmarks",
        };
        let mut help = format!(
            "{}\n\n{}",
            self.messages.text("help-navigation"),
            self.messages.text(key)
        );
        if self.playback.is_some() {
            help.push_str("\n\n");
            help.push_str(&self.messages.text("help-player"));
        }
        self.text_dialog("help", help, None);
    }

    fn seek_limit(&self) -> Option<Duration> {
        if self.seek_info.seekable && self.playback.is_some() {
            self.seek_info.duration
        } else {
            None
        }
    }

    fn seek_relative(&mut self, forward: bool) -> StoreResult<()> {
        if let Some(player) = &self.playback {
            let offset = if forward {
                player.position.saturating_add(SEEK_STEP)
            } else {
                player.position.saturating_sub(SEEK_STEP)
            };
            self.seek(self.session, offset)?;
        }
        Ok(())
    }

    fn seek(&mut self, session: u64, offset: Duration) -> StoreResult<()> {
        if session == self.session {
            if let Some(limit) = self.seek_limit() {
                if let Some(player) = &mut self.playback {
                    if player.seek(offset.min(limit))? {
                        self.finish_playback(self.messages.text("audio-finished").into_owned());
                    }
                }
            }
        }
        Ok(())
    }
}

pub(super) fn time_label(duration: Duration) -> String {
    let seconds = duration.as_secs();
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

fn parse_time(text: &str) -> Option<Duration> {
    let (minutes, seconds) = text.trim().split_once(':')?;
    let minutes = minutes.parse::<u64>().ok()?;
    let seconds = seconds.parse::<u64>().ok().filter(|s| *s < 60)?;
    Some(Duration::from_secs(
        minutes.checked_mul(60)?.checked_add(seconds)?,
    ))
}
