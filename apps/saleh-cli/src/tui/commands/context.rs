use crate::tui::hit::Focus;
use crate::tui::sections::{Page, settings_page::SettingId};
use crate::tui::ui::dialog::Dialog;

use super::registry::{COMMANDS, Command, CommandId};

#[derive(Clone, Copy, Debug)]
pub(in crate::tui) enum ListenPanel {
    Local,
    Search,
    Catalog,
    CatalogSurahs,
    Queue,
}

#[derive(Clone, Copy, Debug)]
pub(in crate::tui) struct ListenContext {
    pub panel: ListenPanel,
    pub selected: bool,
    pub busy: bool,
    /// The selection is a recording that can be played or queued.
    pub playable: bool,
    /// What the selection can do with My catalog.
    pub keep: Keep,
    /// The selection can be added to a playlist of My catalog.
    pub listable: bool,
}

/// Saving the selection to My catalog, or taking it out.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(in crate::tui) enum Keep {
    #[default]
    Nothing,
    Save,
    Remove,
}

/// Which neighbours of the playing track the queue holds.
#[derive(Clone, Copy, Debug, Default)]
pub(in crate::tui) struct TrackMoves {
    pub previous: bool,
    pub next: bool,
}

#[derive(Clone, Copy, Debug)]
pub(super) enum Screen {
    Library {
        filterable: bool,
        selected: bool,
        searching: bool,
        resumable: bool,
    },
    Reader {
        free: bool,
    },
    Listen(ListenContext),
    Saved {
        selected: bool,
    },
    Settings {
        changeable: bool,
    },
}

/// Which set of hints the bottom row shows: the top layer owns it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::tui) enum HintLayer {
    Commands,
    Palette,
    Input,
    Dialog,
    Filtering,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Overlay {
    Editions { selected: bool, details: bool },
    Ayahs,
    Text { recovery: Option<CommandId> },
    Input,
    Palette { selected: bool },
    Player,
}

#[derive(Clone, Copy, Debug)]
pub(in crate::tui) struct CommandContext {
    pub(super) screen: Screen,
    pub(super) overlay: Option<Overlay>,
    pub(super) focus: Option<Focus>,
    pub(super) playing: bool,
    pub(super) seekable: bool,
    pub(super) supported: bool,
    pub(super) tracks: TrackMoves,
}

impl CommandContext {
    pub fn new(
        page: &Page,
        dialog: Option<&Dialog>,
        focus: Option<Focus>,
        playing: bool,
        seekable: bool,
        supported: bool,
    ) -> Self {
        let screen = match page {
            Page::Home(home) => Screen::Library {
                filterable: home.has_surahs(),
                selected: home.selected().is_some(),
                searching: home.query().is_some(),
                resumable: home.resume().is_some(),
            },
            Page::Reading(_) => Screen::Reader {
                free: page.free_reading(),
            },
            Page::Listen(browser) => Screen::Listen(browser.command_context()),
            Page::Bookmarks(saved) => Screen::Saved {
                selected: saved.selected().is_some(),
            },
            Page::Settings(settings) => Screen::Settings {
                changeable: settings
                    .selected_setting()
                    .is_some_and(SettingId::changeable),
            },
        };
        let overlay = dialog.map(|dialog| match dialog {
            Dialog::Editions(editions) => Overlay::Editions {
                selected: editions.choices.selected().is_some(),
                details: editions.choices.selected().is_some_and(Option::is_some),
            },
            Dialog::Ayahs { .. } => Overlay::Ayahs,
            Dialog::Text(text) => Overlay::Text {
                recovery: text.recovery,
            },
            Dialog::Input(_) => Overlay::Input,
            Dialog::Palette(palette) => Overlay::Palette {
                selected: palette.selected().is_some(),
            },
            Dialog::Player => Overlay::Player,
        });
        Self {
            screen,
            overlay,
            focus,
            playing,
            seekable,
            supported,
            tracks: TrackMoves::default(),
        }
    }

    pub fn with_tracks(mut self, tracks: TrackMoves) -> Self {
        self.tracks = tracks;
        self
    }

    pub fn active_commands(&self) -> impl Iterator<Item = &'static Command> + '_ {
        COMMANDS.iter().filter(|command| command.is_active(self))
    }

    pub(in crate::tui) fn is_active(&self, id: CommandId) -> bool {
        self.active_commands().any(|command| command.id == id)
    }

    pub fn selection_commands(&self) -> impl Iterator<Item = &'static Command> + '_ {
        let selected = self.page()
            && match self.screen {
                Screen::Library { selected, .. } | Screen::Saved { selected } => selected,
                Screen::Reader { .. } => true,
                Screen::Listen(listen) => {
                    listen.selected && !listen.busy && !matches!(listen.panel, ListenPanel::Search)
                }
                Screen::Settings { .. } => false,
            };
        COMMANDS
            .iter()
            .filter(move |command| selected && command.selection_action && command.is_active(self))
    }

    pub(super) fn check_all<E>(mut check: impl FnMut(&Self) -> Result<(), E>) -> Result<(), E> {
        let mut screens = vec![Screen::Library {
            filterable: false,
            selected: false,
            searching: false,
            resumable: false,
        }];
        for selected in [false, true] {
            screens.extend([
                Screen::Library {
                    filterable: true,
                    selected,
                    searching: false,
                    resumable: selected,
                },
                Screen::Library {
                    filterable: true,
                    selected,
                    searching: true,
                    resumable: false,
                },
                Screen::Reader { free: selected },
                Screen::Saved { selected },
                Screen::Settings {
                    changeable: selected,
                },
            ]);
            for panel in [
                ListenPanel::Local,
                ListenPanel::Search,
                ListenPanel::Catalog,
                ListenPanel::CatalogSurahs,
                ListenPanel::Queue,
            ] {
                for playable in [false, true] {
                    screens.extend([false, true].map(|busy| {
                        Screen::Listen(ListenContext {
                            panel,
                            selected,
                            busy,
                            playable: playable && selected,
                            keep: Keep::Nothing,
                            listable: false,
                        })
                    }));
                }
                if selected && matches!(panel, ListenPanel::Catalog | ListenPanel::CatalogSurahs) {
                    for keep in [Keep::Save, Keep::Remove] {
                        for listable in [false, true] {
                            screens.push(Screen::Listen(ListenContext {
                                panel,
                                selected,
                                busy: false,
                                playable: listable,
                                keep,
                                listable,
                            }));
                        }
                    }
                }
            }
        }
        let overlays = [
            None,
            Some(Overlay::Editions {
                selected: false,
                details: false,
            }),
            Some(Overlay::Editions {
                selected: true,
                details: false,
            }),
            Some(Overlay::Editions {
                selected: true,
                details: true,
            }),
            Some(Overlay::Ayahs),
            Some(Overlay::Text { recovery: None }),
            Some(Overlay::Text {
                recovery: Some(CommandId::Restart),
            }),
            Some(Overlay::Text {
                recovery: Some(CommandId::Download),
            }),
            Some(Overlay::Input),
            Some(Overlay::Palette { selected: false }),
            Some(Overlay::Palette { selected: true }),
            Some(Overlay::Player),
        ];
        let focuses = [
            None,
            Some(Focus::List),
            Some(Focus::Text),
            Some(Focus::Input),
            Some(Focus::Seek),
            Some(Focus::Button(CommandId::Back)),
        ];

        for screen in screens {
            for overlay in overlays {
                for focus in focuses {
                    for (playing, seekable) in [(false, false), (true, false), (true, true)] {
                        for supported in [false, true] {
                            for (previous, next) in [(false, false), (true, true)] {
                                check(&Self {
                                    screen,
                                    overlay,
                                    focus,
                                    playing,
                                    seekable,
                                    supported,
                                    tracks: TrackMoves {
                                        previous: previous && playing,
                                        next: next && playing,
                                    },
                                })?;
                            }
                        }
                    }
                }
            }
        }
        Ok(())
    }

    pub(super) fn page(&self) -> bool {
        self.overlay.is_none()
    }

    pub(super) fn library(&self) -> bool {
        self.page() && matches!(self.screen, Screen::Library { .. })
    }

    pub(super) fn resume_reading(&self) -> bool {
        self.library()
            && matches!(
                self.screen,
                Screen::Library {
                    resumable: true,
                    ..
                }
            )
    }

    pub(super) fn filter(&self) -> bool {
        self.library()
            && matches!(
                self.screen,
                Screen::Library {
                    filterable: true,
                    ..
                }
            )
    }

    pub(super) fn busy(&self) -> bool {
        matches!(
            self.screen,
            Screen::Listen(ListenContext { busy: true, .. })
        )
    }

    pub(super) fn reader(&self) -> bool {
        self.page() && matches!(self.screen, Screen::Reader { .. })
    }

    pub(super) fn free_reading(&self) -> bool {
        matches!(self.screen, Screen::Reader { free: true })
    }

    pub(super) fn reader_arrows(&self) -> bool {
        self.reader()
            && self.free_reading()
            && matches!(self.focus, Some(Focus::List | Focus::Text))
    }

    /// Up and Down move a list or a text, except where they move the reader's ayah.
    pub(super) fn lines_move(&self) -> bool {
        !self.reader_arrows()
    }

    pub fn typing(&self) -> bool {
        self.supported && self.focus == Some(Focus::Input)
    }

    pub(super) fn plain_quit(&self) -> bool {
        !self.supported || !matches!(self.overlay, Some(Overlay::Input | Overlay::Palette { .. }))
    }

    pub(super) fn enter_selection(&self) -> bool {
        matches!(self.focus, Some(Focus::List | Focus::Input))
    }

    pub(super) fn enter_button(&self) -> bool {
        matches!(self.focus, Some(Focus::Button(_)))
    }

    pub(super) fn open_selection(&self) -> bool {
        match self.overlay {
            Some(
                Overlay::Input
                | Overlay::Ayahs
                | Overlay::Editions { selected: true, .. }
                | Overlay::Palette { selected: true },
            ) => true,
            Some(_) => false,
            None => match self.screen {
                Screen::Library { selected, .. } | Screen::Saved { selected } => selected,
                Screen::Listen(listen) => !listen.busy && listen.selected,
                Screen::Settings { changeable } => changeable,
                Screen::Reader { .. } => false,
            },
        }
    }

    pub(super) fn details(&self) -> bool {
        match self.overlay {
            Some(Overlay::Editions { details, .. }) => details,
            Some(_) => false,
            None => match self.screen {
                Screen::Saved { selected } => selected,
                Screen::Listen(listen) => {
                    !listen.busy && listen.selected && !matches!(listen.panel, ListenPanel::Search)
                }
                _ => false,
            },
        }
    }

    pub(super) fn catalog(&self) -> bool {
        self.page()
            && matches!(
                self.screen,
                Screen::Listen(ListenContext {
                    panel: ListenPanel::Local | ListenPanel::Queue,
                    busy: false,
                    ..
                })
            )
    }

    pub(super) fn queue_tab(&self) -> bool {
        self.page()
            && !self.busy()
            && !matches!(
                self.screen,
                Screen::Listen(ListenContext {
                    panel: ListenPanel::Queue,
                    ..
                })
            )
    }

    pub(super) fn enqueue(&self) -> bool {
        self.page()
            && matches!(
                self.screen,
                Screen::Listen(ListenContext {
                    panel: ListenPanel::Local | ListenPanel::Catalog | ListenPanel::CatalogSurahs,
                    playable: true,
                    busy: false,
                    ..
                })
            )
    }

    pub(super) fn save_mine(&self) -> bool {
        self.page()
            && matches!(
                self.screen,
                Screen::Listen(ListenContext {
                    keep: Keep::Save,
                    selected: true,
                    busy: false,
                    ..
                })
            )
    }

    pub(super) fn remove_mine(&self) -> bool {
        self.page()
            && matches!(
                self.screen,
                Screen::Listen(ListenContext {
                    panel: ListenPanel::Catalog,
                    keep: Keep::Remove,
                    selected: true,
                    busy: false,
                    ..
                })
            )
    }

    pub(super) fn add_to_playlist(&self) -> bool {
        self.page()
            && matches!(
                self.screen,
                Screen::Listen(ListenContext {
                    listable: true,
                    selected: true,
                    busy: false,
                    ..
                })
            )
    }

    pub(super) fn dequeue(&self) -> bool {
        self.page()
            && matches!(
                self.screen,
                Screen::Listen(ListenContext {
                    panel: ListenPanel::Queue,
                    selected: true,
                    busy: false,
                    ..
                })
            )
    }

    pub(super) fn previous_track(&self) -> bool {
        self.player_controls() && self.tracks.previous
    }

    pub(super) fn next_track(&self) -> bool {
        self.player_controls() && self.tracks.next
    }

    /// `r` refreshes the library, so repeat takes it everywhere else.
    /// In the library r refreshes, so repeat is left to the dock and the palette there.
    pub(super) fn repeat_key(&self) -> bool {
        !self.library()
    }

    pub(super) fn local_recordings(&self) -> bool {
        self.page()
            && matches!(
                self.screen,
                Screen::Listen(ListenContext {
                    panel: ListenPanel::Search
                        | ListenPanel::Catalog
                        | ListenPanel::CatalogSurahs
                        | ListenPanel::Queue,
                    busy: false,
                    ..
                })
            )
    }

    pub(super) fn restart(&self) -> bool {
        self.recovering(CommandId::Restart)
            || self.page()
                && matches!(
                    self.screen,
                    Screen::Listen(ListenContext {
                        panel: ListenPanel::Local | ListenPanel::CatalogSurahs | ListenPanel::Queue,
                        selected: true,
                        busy: false,
                        ..
                    })
                )
    }

    pub(super) fn download(&self) -> bool {
        self.recovering(CommandId::Download)
            || self.page()
                && matches!(
                    self.screen,
                    Screen::Listen(ListenContext {
                        panel: ListenPanel::CatalogSurahs,
                        selected: true,
                        busy: false,
                        ..
                    })
                )
    }

    fn recovering(&self, command: CommandId) -> bool {
        self.overlay
            == Some(Overlay::Text {
                recovery: Some(command),
            })
    }

    pub(in crate::tui) fn hint_layer(&self) -> HintLayer {
        match self.overlay {
            Some(Overlay::Palette { .. }) => HintLayer::Palette,
            Some(Overlay::Input) => HintLayer::Input,
            Some(_) => HintLayer::Dialog,
            None if matches!(
                self.screen,
                Screen::Library {
                    searching: true,
                    ..
                }
            ) =>
            {
                HintLayer::Filtering
            }
            None => HintLayer::Commands,
        }
    }

    /// Listening to the selected surah is the library's hint; the reader keeps the key only.
    pub(in crate::tui) fn hinted(&self, id: CommandId) -> bool {
        id != CommandId::ListenToSelection || self.library()
    }

    pub(super) fn can_go_back(&self) -> bool {
        self.overlay.is_some()
            || !matches!(
                self.screen,
                Screen::Library {
                    searching: false,
                    ..
                }
            )
    }

    pub(super) fn toggle(&self) -> bool {
        self.player_controls() || self.page() && !self.busy()
    }

    pub(super) fn player_controls(&self) -> bool {
        self.playing && (self.page() || self.overlay == Some(Overlay::Player))
    }

    pub(super) fn seek_bar(&self) -> bool {
        self.focus == Some(Focus::Seek)
    }

    pub(super) fn credit_shortcut(&self) -> bool {
        self.overlay == Some(Overlay::Player) || !matches!(self.screen, Screen::Listen(_))
    }

    pub(super) fn details_shortcut(&self) -> bool {
        // On the saved page during playback, the shortcut opens the recording source.
        !(self.page() && matches!(self.screen, Screen::Saved { .. }) && self.playing)
    }

    pub(super) fn navigate(&self) -> bool {
        match (self.overlay, self.focus) {
            (
                Some(Overlay::Editions { selected: true, .. } | Overlay::Ayahs),
                Some(Focus::List),
            )
            | (Some(Overlay::Palette { selected: true }), Some(Focus::Input))
            | (Some(Overlay::Text { .. }), Some(Focus::Text)) => true,
            (None, Some(Focus::List | Focus::Text)) => match self.screen {
                Screen::Reader { .. } | Screen::Settings { .. } => true,
                Screen::Library { selected, .. } | Screen::Saved { selected } => selected,
                Screen::Listen(listen) => {
                    !listen.busy && listen.selected && !matches!(listen.panel, ListenPanel::Search)
                }
            },
            _ => false,
        }
    }
}
