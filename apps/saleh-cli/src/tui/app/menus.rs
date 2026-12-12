use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, MouseButton, MouseEventKind};
use ratatui::layout::Position;

use crate::tui::commands::CommandId;
use crate::tui::hit::{Focus, MenuTarget, Target};
use crate::tui::sections::Page;
use crate::tui::ui::menu::Menu;

use super::{App, Effect};

impl App {
    pub(in crate::tui) fn show_menu_bar(&mut self) {
        self.menu = Some(Menu::bar());
    }

    pub(in crate::tui) fn show_selection_menu(&mut self, clicked: Option<Position>) {
        if let Some(row) = self.current().content.selected_row() {
            self.menu = Some(Menu::selection(row, clicked));
        }
    }

    pub(super) fn close_menu(&mut self) {
        self.menu = None;
        self.map.clear_menu();
    }

    pub(super) fn open_clicked_selection(&mut self, position: Position) {
        if !self.dialogs.is_empty() || self.busy() {
            return;
        }
        self.pointer.cancel();
        if let Some(Target::Row(row)) = self.map.hit(position).cloned() {
            if !self.select_row(&row) {
                return;
            }
            self.set_focus(Focus::List);
        } else if matches!(self.current().content, Page::Reading(_))
            && self.map.panel_at(position) == Some(Focus::Text)
        {
            self.set_focus(Focus::Text);
        } else {
            return;
        }
        if CommandId::SelectionActions
            .definition()
            .is_active(&self.command_context())
        {
            self.show_selection_menu(Some(position));
        }
    }

    pub(super) fn on_menu_key(&mut self, key: KeyEvent) -> Effect {
        if key.kind == KeyEventKind::Release {
            return Effect::None;
        }
        let context = self.command_context();
        let menu = self.menu.as_mut().expect("the menu is open");
        if key.modifiers.is_empty() {
            match key.code {
                KeyCode::Esc => self.close_menu(),
                KeyCode::Enter => {
                    return menu
                        .selected(&context)
                        .map_or(Effect::None, |id| self.run_menu_command(id));
                }
                KeyCode::Left | KeyCode::Right => menu.move_category(key.code == KeyCode::Right),
                KeyCode::Up
                | KeyCode::Down
                | KeyCode::PageUp
                | KeyCode::PageDown
                | KeyCode::Home
                | KeyCode::End => {
                    menu.navigate(&context, key.code);
                }
                _ => return self.menu_shortcut(key),
            }
            return Effect::None;
        }
        self.menu_shortcut(key)
    }

    fn menu_shortcut(&mut self, key: KeyEvent) -> Effect {
        let context = self.command_context();
        let menu = self.menu.as_ref().expect("the menu is open");
        let Some(id) = self.keymap.command_for_key(&context, key) else {
            return Effect::None;
        };
        match id {
            CommandId::Back => self.close_menu(),
            CommandId::Menu if menu.is_bar() => self.close_menu(),
            CommandId::SelectionActions if !menu.is_bar() => self.close_menu(),
            CommandId::Menu
            | CommandId::SelectionActions
            | CommandId::QuickOpen
            | CommandId::CommandPalette
            | CommandId::Quit => {
                return self.run_menu_command(id);
            }
            id if menu.commands(&context).contains(&id) => return self.run_menu_command(id),
            _ => (),
        }
        Effect::None
    }

    pub(super) fn on_menu_mouse(&mut self, kind: MouseEventKind, position: Position) -> Effect {
        let context = self.command_context();
        let target = self.map.menu_at(position);
        let menu = self.menu.as_mut().expect("the menu is open");
        match (kind, target) {
            (MouseEventKind::Down(MouseButton::Left), Some(MenuTarget::Category(category))) => {
                menu.choose_category(category);
            }
            (MouseEventKind::Down(MouseButton::Left), Some(MenuTarget::Command(id))) => {
                if menu.commands(&context).contains(&id) {
                    return self.run_menu_command(id);
                }
            }
            (MouseEventKind::Down(_), None) => self.close_menu(),
            (
                MouseEventKind::ScrollDown | MouseEventKind::ScrollUp,
                Some(MenuTarget::Command(_) | MenuTarget::Panel),
            ) => {
                let delta = if kind == MouseEventKind::ScrollDown {
                    3
                } else {
                    -3
                };
                menu.scroll(&context, delta);
            }
            _ => (),
        }
        Effect::None
    }

    fn run_menu_command(&mut self, id: CommandId) -> Effect {
        if !id.definition().is_active(&self.command_context()) {
            return Effect::None;
        }
        self.close_menu();
        self.dispatch(id)
    }
}
