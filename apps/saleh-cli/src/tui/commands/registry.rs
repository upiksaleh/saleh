use std::borrow::Cow;
use std::fmt;

use crossterm::event::{KeyCode, KeyCode::*, KeyEvent, KeyModifiers};

use crate::profile::StoreResult;
use crate::tui::app::{App, Effect};
use crate::tui::messages::Messages;
use crate::tui::palette::Mode;
use crate::tui::ui::dialog::{Dialog, InputKind};

use super::context::{CommandContext, Overlay};

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(in crate::tui) enum Category {
    Saleh,
    View,
    Read,
    Playback,
    Appearance,
    Help,
}

impl Category {
    pub const ALL: [Self; 6] = [
        Self::Saleh,
        Self::View,
        Self::Read,
        Self::Playback,
        Self::Appearance,
        Self::Help,
    ];

    pub fn title(self, messages: &Messages) -> Cow<'_, str> {
        messages.text(match self {
            Self::Saleh => "category-saleh",
            Self::View => "category-view",
            Self::Read => "category-read",
            Self::Playback => "category-playback",
            Self::Appearance => "category-appearance",
            Self::Help => "category-help",
        })
    }

    pub fn commands(self) -> impl Iterator<Item = &'static Command> {
        COMMANDS
            .iter()
            .filter(move |command| command.category == self)
    }
}

pub(in crate::tui) struct Binding {
    pub key: KeyEvent,
    pub(super) when: fn(&CommandContext) -> bool,
    pub(super) fallback: bool,
}

impl Binding {
    const fn when(mut self, when: fn(&CommandContext) -> bool) -> Self {
        self.when = when;
        self
    }

    const fn fallback(mut self) -> Self {
        self.fallback = true;
        self
    }
}

const fn plain(code: KeyCode) -> Binding {
    modified(code, KeyModifiers::NONE)
}

const fn control(code: KeyCode) -> Binding {
    modified(code, KeyModifiers::CONTROL)
}

const fn modified(code: KeyCode, modifiers: KeyModifiers) -> Binding {
    Binding {
        key: KeyEvent::new(code, modifiers),
        when: |_| true,
        fallback: false,
    }
}

type Execute = fn(&mut App) -> StoreResult<Effect>;

#[derive(Clone, Copy)]
pub(in crate::tui) enum Handler {
    Command(Execute),
    Control(Execute),
}

pub(in crate::tui) struct Command {
    pub id: CommandId,
    pub name: &'static str,
    pub(super) title_key: &'static str,
    pub category: Category,
    pub selection_action: bool,
    pub default_keys: &'static [Binding],
    pub hint_priority: u8,
    pub handler: Handler,
    when: fn(&CommandContext) -> bool,
}

impl Command {
    pub fn title<'a>(&self, messages: &'a Messages) -> Cow<'a, str> {
        messages.text(self.title_key)
    }

    pub fn is_active(&self, context: &CommandContext) -> bool {
        (context.supported || self.id == CommandId::Quit) && (self.when)(context)
    }
}

macro_rules! commands {
    (@selection) => { false };
    (@selection selection) => { true };
    ($(
        $variant:ident: $name:literal, $title:literal, $category:ident, $priority:literal;
        $when:expr; $keys:expr; $handler:ident($execute:expr) $(; $selection:ident)?
    ),+ $(,)?) => {
        #[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
        pub(in crate::tui) enum CommandId {
            $($variant),+
        }

        pub(super) static COMMANDS: &[Command] = &[
            $(Command {
                id: CommandId::$variant,
                name: $name,
                title_key: $title,
                category: Category::$category,
                selection_action: commands!(@selection $($selection)?),
                default_keys: $keys,
                hint_priority: $priority,
                handler: Handler::$handler($execute),
                when: $when,
            }),+
        ];

        impl CommandId {
            pub fn definition(self) -> &'static Command {
                &COMMANDS[self as usize]
            }
        }
    };
}

macro_rules! effect {
    ($app:ident => $operation:expr) => {
        |$app| {
            $operation;
            Ok(Effect::None)
        }
    };
}

commands! {
    Quit: "app.quit", "action-quit", Saleh, 0;
    |_| true; &[plain(Char('q')).when(CommandContext::plain_quit), control(Char('c'))];
    Control(|_| Ok(Effect::Quit)),

    Back: "app.back", "action-back", Saleh, 0;
    CommandContext::can_go_back; &[plain(Esc)]; Command(App::back),

    QuickOpen: "app.quick-open", "command-quick-open", Saleh, 0;
    |context| !context.busy(); &[control(Char('p'))];
    Command(effect!(app => app.show_palette(Mode::QuickOpen))),

    CommandPalette: "app.command-palette", "command-palette", Saleh, 0;
    |_| true;
    &[
        plain(Char(':')).fallback(),
        plain(F(1)).fallback(),
        modified(Char('p'), KeyModifiers::CONTROL.union(KeyModifiers::SHIFT)),
    ]; Command(effect!(app => app.show_palette(Mode::Commands))),

    ThemePicker: "view.theme", "command-change-theme", Appearance, 0;
    |context| context.page() && !context.busy(); &[];
    Command(effect!(app => app.show_palette(Mode::Themes))),

    NextTheme: "view.theme-next", "command-next-theme", Appearance, 0;
    |_| true; &[control(Char('t'))]; Control(effect!(app => app.next_theme())),

    AsciiIcons: "view.ascii-icons", "command-ascii-icons", Appearance, 0;
    |_| true; &[]; Control(effect!(app => app.toggle_ascii_icons())),

    Settings: "view.settings", "settings", Saleh, 0;
    |context| context.page() && !context.busy();
    &[control(Char(','))];
    Command(effect!(app => app.show_settings())),

    Language: "view.language", "command-language", Appearance, 0;
    |_| true; &[]; Control(effect!(app => app.toggle_language())),

    Menu: "app.menu", "menu", Saleh, 0;
    |context| context.page() && !context.busy(); &[plain(F(10))];
    Command(effect!(app => app.show_menu_bar())),

    Library: "view.library", "library", View, 0;
    |context| context.page() && !context.busy();
    &[plain(Char('1')), modified(Char('1'), KeyModifiers::ALT)];
    Command(effect!(app => app.go_to_library())),

    Listen: "view.listen", "listen", View, 0;
    |context| !context.busy() && context.page();
    &[plain(Char('2')), modified(Char('2'), KeyModifiers::ALT)];
    Command(effect!(app => app.show_listen()?)),

    ListenToSelection: "library.listen", "command-listen-selection", Playback, 70;
    |context| context.library() || context.reader(); &[plain(Char('l'))];
    Command(effect!(app => app.show_listen()?)); selection,

    Bookmarks: "view.bookmarks", "bookmarks", View, 0;
    |context| context.page() && !context.busy();
    &[plain(Char('3')), modified(Char('3'), KeyModifiers::ALT), plain(Char('b'))];
    Command(effect!(app => app.show_bookmarks()?)),

    Help: "help.show", "help", Help, 0;
    |context| context.page() && !context.busy(); &[plain(Char('?'))];
    Command(effect!(app => app.help())),

    OpenSelection: "selection.open", "command-open-selection", View, 90;
    CommandContext::open_selection; &[plain(Enter).when(CommandContext::enter_selection)];
    Command(App::open_selection); selection,

    ActivateFocused: "focus.activate", "command-activate", View, 85;
    CommandContext::enter_button; &[plain(Enter)]; Control(|app| Ok(app.activate_focused())),

    FocusNext: "focus.next", "command-focus-next", View, 0;
    |_| true; &[plain(Tab)]; Control(effect!(app => app.move_focus(false))),

    FocusPrevious: "focus.previous", "command-focus-previous", View, 0;
    |_| true; &[plain(BackTab)]; Control(effect!(app => app.move_focus(true))),

    NavigateUp: "navigation.up", "command-move-up", View, 0;
    CommandContext::navigate;
    &[plain(Up).when(CommandContext::lines_move), plain(Char('k')).when(CommandContext::lines_move)];
    Control(effect!(app => app.navigate(Up))),

    NavigateDown: "navigation.down", "command-move-down", View, 0;
    CommandContext::navigate;
    &[plain(Down).when(CommandContext::lines_move), plain(Char('j')).when(CommandContext::lines_move)];
    Control(effect!(app => app.navigate(Down))),

    NavigatePageUp: "navigation.page-up", "command-page-up", View, 0;
    CommandContext::navigate; &[plain(PageUp)]; Control(effect!(app => app.navigate(PageUp))),

    NavigatePageDown: "navigation.page-down", "command-page-down", View, 0;
    CommandContext::navigate; &[plain(PageDown)]; Control(effect!(app => app.navigate(PageDown))),

    NavigateFirst: "navigation.first", "command-move-first", View, 0;
    CommandContext::navigate; &[plain(Home)]; Control(effect!(app => app.navigate(Home))),

    NavigateLast: "navigation.last", "command-move-last", View, 0;
    CommandContext::navigate; &[plain(End)]; Control(effect!(app => app.navigate(End))),

    Filter: "library.filter", "command-filter-surah", View, 60;
    CommandContext::filter; &[plain(Char('/'))]; Command(effect!(app => app.filter_library())),

    Refresh: "library.refresh", "action-refresh", View, 0;
    CommandContext::library; &[plain(Char('r'))]; Command(effect!(app => app.refresh_home()?)),

    Editions: "library.editions", "editions", Read, 0;
    CommandContext::library; &[plain(Char('e'))];
    Command(effect!(app => app.choose_edition_dialog(false)?)),

    Translations: "reader.translation", "command-change-translation", Read, 30;
    |context| context.reader() && context.free_reading(); &[plain(Char('t'))];
    Command(effect!(app => app.choose_edition_dialog(true)?)); selection,

    ResumeReading: "library.resume-reading", "command-resume-reading", Read, 0;
    CommandContext::resume_reading; &[]; Command(effect!(app => app.resume_reading()?)),

    Ayahs: "reader.ayahs", "ayahs", Read, 0;
    |context| context.reader() && context.free_reading(); &[];
    Command(effect!(app => app.ayahs_dialog())),

    Jump: "reader.jump", "command-jump-ayah", Read, 40;
    |context| context.free_reading() && (context.reader() || context.overlay == Some(Overlay::Ayahs));
    &[plain(Char('g'))]; Command(effect!(app => app.jump_palette())),

    TextMode: "reader.text-mode", "command-text-mode", Read, 20;
    CommandContext::reader; &[plain(Char('v'))];
    Command(effect!(app => app.cycle_text_mode())),

    NextSurah: "reader.next-surah", "command-next-surah", Read, 0;
    |context| context.reader() && context.free_reading(); &[plain(Char('}'))];
    Command(effect!(app => app.change_surah(true)?)),

    PreviousSurah: "reader.previous-surah", "command-previous-surah", Read, 0;
    |context| context.reader() && context.free_reading(); &[plain(Char('{'))];
    Command(effect!(app => app.change_surah(false)?)),

    Navigator: "reader.navigator", "command-navigator", Read, 0;
    |context| context.reader() && context.free_reading(); &[control(Char('b'))];
    Command(effect!(app => app.toggle_navigator())),

    PreviousAyah: "reader.previous-ayah", "command-previous-ayah", Read, 0;
    |context| context.reader() && context.free_reading();
    &[
        plain(Up).when(CommandContext::reader_arrows),
        plain(Char('k')).when(CommandContext::reader_arrows),
        plain(Left).when(CommandContext::reader_arrows),
    ];
    Command(effect!(app => app.move_ayah(Up))),

    NextAyah: "reader.next-ayah", "command-next-ayah", Read, 90;
    |context| context.reader() && context.free_reading();
    &[
        plain(Down).when(CommandContext::reader_arrows),
        plain(Char('j')).when(CommandContext::reader_arrows),
        plain(Right).when(CommandContext::reader_arrows),
    ];
    Command(effect!(app => app.move_ayah(Down))),

    SelectionActions: "reader.actions", "actions", View, 50;
    |context| context.selection_commands().next().is_some(); &[plain(Char('a'))];
    Command(effect!(app => app.show_selection_menu(None))),

    Bookmark: "reader.mark", "command-mark-ayah", Read, 60;
    CommandContext::reader; &[plain(Char('m'))];
    Command(effect!(app => app.input_dialog(InputKind::Bookmark))); selection,

    ReadingList: "reader.reading-list", "command-add-reading-list", Read, 0;
    CommandContext::reader; &[];
    Command(effect!(app => app.add_to_reading_list()?)); selection,

    Sources: "reader.sources", "sources", Read, 0;
    CommandContext::reader; &[plain(Char('s'))];
    Command(effect!(app => app.reading_sources())); selection,

    Copy: "reader.copy", "action-copy", Read, 0;
    CommandContext::reader; &[plain(Char('y'))];
    Command(|app| Ok(app.copy_ayah())); selection,

    Details: "selection.details", "action-details", View, 0;
    CommandContext::details;
    &[plain(Char('i')).when(CommandContext::details_shortcut)];
    Command(effect!(app => app.details())); selection,

    LocalRecordings: "listen.local", "tab-local", Playback, 0;
    CommandContext::local_recordings; &[];
    Control(effect!(app => app.show_local_recordings())),

    Queue: "listen.queue", "command-show-queue", Playback, 0;
    CommandContext::queue_tab; &[]; Command(effect!(app => app.show_queue()?)),

    Enqueue: "listen.enqueue", "action-enqueue", Playback, 0;
    CommandContext::enqueue; &[plain(Char('+'))];
    Command(effect!(app => app.enqueue_selection()?)); selection,

    Dequeue: "listen.dequeue", "action-dequeue", Playback, 0;
    CommandContext::dequeue; &[plain(Delete)];
    Command(effect!(app => app.dequeue_selection())); selection,

    SaveToMine: "listen.save-mine", "action-save-mine", Playback, 0;
    CommandContext::save_mine; &[plain(Char('s'))];
    Command(effect!(app => app.save_to_mine()?)); selection,

    AddToPlaylist: "listen.add-to-playlist", "action-add-playlist", Playback, 0;
    CommandContext::add_to_playlist; &[];
    Command(effect!(app => app.add_to_playlist()?)); selection,

    RemoveFromMine: "listen.remove-mine", "action-remove-mine", Playback, 0;
    CommandContext::remove_mine; &[plain(Delete)];
    Command(effect!(app => app.remove_from_mine()?)); selection,

    Catalog: "listen.catalog", "catalogs-open", Playback, 0;
    CommandContext::catalog; &[plain(Char('/'))];
    Command(effect!(app => app.browser_action(CommandId::Catalog)?)),

    Restart: "listen.restart", "action-from-start", Playback, 0;
    CommandContext::restart; &[plain(Char('0')).when(CommandContext::page)];
    Command(effect!(app => app.browser_action(CommandId::Restart)?)); selection,

    Download: "listen.download", "action-download", Playback, 0;
    CommandContext::download; &[plain(Char('d')).when(CommandContext::page)];
    Command(effect!(app => app.browser_action(CommandId::Download)?)); selection,

    Resume: "playback.resume", "audio-continue", Playback, 0;
    |context| context.page() && !context.playing && !context.busy(); &[plain(Char('c'))];
    Command(effect!(app => app.resume_playback()?)),

    Player: "playback.controls", "player", Playback, 0;
    |context| context.page() && context.playing; &[plain(Char('p'))];
    Command(effect!(app => app.open_dialog(Dialog::Player))),

    Follow: "playback.follow", "command-follow", Playback, 0;
    |context| context.reader() && context.free_reading() && context.playing; &[plain(Char('f'))];
    Command(effect!(app => app.toggle_follow())),

    Toggle: "playback.toggle", "command-toggle-playback", Playback, 80;
    CommandContext::toggle; &[plain(Char(' '))];
    Command(effect!(app => app.toggle_playback()?)),

    Time: "playback.seek", "time", Playback, 0;
    |context| context.player_controls() && context.seekable;
    &[plain(Enter).when(CommandContext::seek_bar)];
    Command(effect!(app => app.time_dialog())),

    Credit: "playback.credit", "audio-source", Playback, 0;
    CommandContext::player_controls; &[plain(Char('i')).when(CommandContext::credit_shortcut)];
    Command(effect!(app => app.playback_credit())),

    PreviousTrack: "playback.previous-track", "command-previous-track", Playback, 0;
    CommandContext::previous_track; &[plain(Char('<'))];
    Control(effect!(app => app.change_track(false)?)),

    NextTrack: "playback.next-track", "command-next-track", Playback, 0;
    CommandContext::next_track; &[plain(Char('>'))];
    Control(effect!(app => app.change_track(true)?)),

    Repeat: "playback.repeat", "command-repeat", Playback, 0;
    CommandContext::player_controls; &[plain(Char('r')).when(CommandContext::repeat_key)];
    Control(effect!(app => app.cycle_repeat())),

    SpeedDown: "playback.speed-down", "command-speed-down", Playback, 0;
    CommandContext::player_controls; &[plain(Char('['))];
    Control(effect!(app => app.change_speed(false))),

    SpeedUp: "playback.speed-up", "command-speed-up", Playback, 0;
    CommandContext::player_controls; &[plain(Char(']'))];
    Control(effect!(app => app.change_speed(true))),

    SeekBackward: "playback.seek-backward", "command-seek-backward", Playback, 0;
    |context| context.player_controls() && context.seekable;
    &[plain(Char(',')), plain(Left).when(CommandContext::seek_bar)];
    Control(effect!(app => app.seek_relative(false)?)),

    SeekForward: "playback.seek-forward", "command-seek-forward", Playback, 0;
    |context| context.player_controls() && context.seekable;
    &[plain(Char('.')), plain(Right).when(CommandContext::seek_bar)];
    Control(effect!(app => app.seek_relative(true)?)),
}

impl fmt::Display for CommandId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.definition().name)
    }
}
