use std::time::Instant;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::layout::Position;

use crate::tui::commands::{CommandContext, CommandId};
use crate::tui::hit::{Focus, RowId, Target};
use crate::tui::shell::layout;
use crate::tui::ui::{dialog::Dialog, edit_input};

use super::{App, Effect};

impl App {
    pub(in crate::tui) fn on_mouse(&mut self, event: MouseEvent, now: Instant) -> Effect {
        if event.modifiers.contains(KeyModifiers::SHIFT) {
            self.pointer.cancel();
            return Effect::None;
        }
        let pos = Position::new(event.column, event.row);
        if self.menu.is_some() {
            return self.on_menu_mouse(event.kind, pos);
        }
        if event.kind == MouseEventKind::Down(MouseButton::Right) {
            self.open_clicked_selection(pos);
            return Effect::None;
        }
        let result = match event.kind {
            MouseEventKind::Down(MouseButton::Left) => match self.map.hit(pos).cloned() {
                Some(Target::Row(row)) => {
                    if self.select_row(&row) {
                        let focus = if matches!(row, RowId::Palette(_)) {
                            Focus::Input
                        } else {
                            Focus::List
                        };
                        self.pointer.row_down(row, pos.y);
                        self.set_focus(focus);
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
                    return self.dispatch(CommandId::OpenSelection);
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

    pub(super) fn select_row(&mut self, row: &RowId) -> bool {
        if let Some(dialog) = self.dialogs.last_mut() {
            dialog.content.select_row(row)
        } else {
            self.page_mut().section_mut().select_row(row)
        }
    }

    fn scroll(&mut self, panel: Focus, delta: isize) {
        if let Some(dialog) = self.dialogs.last_mut() {
            dialog.content.scroll(panel, delta);
        } else {
            self.page_mut().section_mut().scroll(panel, delta);
        }
    }

    pub(in crate::tui) fn on_key(&mut self, key: KeyEvent) -> Effect {
        if self.menu.is_some() {
            return self.on_menu_key(key);
        }
        let context = self.command_context();
        let command = self.keymap().command_for_key(&context, key);
        if !(key.modifiers - KeyModifiers::SHIFT).is_empty() {
            return command.map_or(Effect::None, |id| self.dispatch(id));
        }
        let was_dragging = self.pointer.dragging();
        self.pointer.cancel();
        if let Some(id) = command {
            if id != CommandId::Back || !was_dragging {
                return self.dispatch(id);
            }
        } else if context.typing() {
            self.type_input(key.code);
        }
        Effect::None
    }

    pub(super) fn command_context(&self) -> CommandContext {
        self.context_for(self.map.area.is_empty() || layout::supports(self.map.area))
    }

    pub(super) fn context_for(&self, supported: bool) -> CommandContext {
        CommandContext::new(
            &self.current().content,
            self.dialogs.last().map(|layer| &layer.content),
            self.focus(),
            self.playback.is_some(),
            self.seek_limit().is_some(),
            supported,
        )
        .with_tracks(self.track_moves())
    }

    pub(in crate::tui) fn activate_focused(&mut self) -> Effect {
        match self.focus() {
            Some(Focus::Button(id)) => self.dispatch(id),
            _ => Effect::None,
        }
    }

    pub(in crate::tui) fn move_focus(&mut self, reverse: bool) {
        if let Some(next) = self.map.tab(self.focus(), reverse) {
            self.set_focus(next);
        }
    }

    fn type_input(&mut self, code: KeyCode) {
        if let Some(dialog) = self.dialogs.last_mut() {
            match &mut dialog.content {
                Dialog::Input(input) => {
                    if edit_input(&mut input.value, code) {
                        input.error = None;
                    }
                }
                Dialog::Palette(palette) => palette.edit(code, &self.messages),
                _ => (),
            }
            return;
        }

        self.page_mut().section_mut().edit_input(code);
    }

    pub(in crate::tui) fn navigate(&mut self, key: KeyCode) {
        let focus = self.focus();
        if let Some(dialog) = self.dialogs.last_mut() {
            dialog.content.navigate(focus, key);
        } else {
            self.page_mut().section_mut().navigate(focus, key);
        }
    }
}
