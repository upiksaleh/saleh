use std::time::Instant;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::layout::Position;

use crate::tui::commands::{self, Action};
use crate::tui::hit::{Focus, Layer, RowId, Target};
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
        if !self.map.area.is_empty() && !layout::supports(self.map.area) {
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
        let dialog = self.dialogs.last().map(|layer| &layer.content);
        if let Some(action) = commands::shortcut(
            &self.current().content,
            dialog,
            self.playback.is_some(),
            code,
        ) {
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

        self.page_mut().section_mut().edit_input(code);
    }

    fn navigate(&mut self, key: KeyCode, focus: Option<Focus>) {
        if let Some(dialog) = self.dialogs.last_mut() {
            dialog.content.navigate(focus, key);
        } else {
            self.page_mut().section_mut().navigate(focus, key);
        }
    }
}
