mod keymap;

pub(super) use keymap::shortcut;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Action {
    Menu,
    Library,
    Listen,
    ListenToSelection,
    Bookmarks,
    Help,
    Quit,
    Back,
    Primary,
    Filter,
    Refresh,
    Editions,
    Translations,
    Ayahs,
    Jump,
    Previous,
    Next,
    ReaderActions,
    Bookmark,
    Sources,
    Copy,
    Details,
    Catalog,
    Restart,
    Download,
    Player,
    Toggle,
    Time,
    Credit,
}
