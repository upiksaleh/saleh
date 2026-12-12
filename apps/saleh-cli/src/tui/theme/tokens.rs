use ratatui::style::{Color, Modifier, Style};

const BACKGROUND: Color = Color::Rgb(20, 28, 25);
const FOREGROUND: Color = Color::Rgb(235, 230, 213);
pub(in crate::tui) const BASE: Style = Style::new().fg(FOREGROUND).bg(BACKGROUND);
pub(in crate::tui) const SURFACE: Style = Style::new().fg(FOREGROUND).bg(Color::Rgb(36, 49, 42));
pub(in crate::tui) const MUTED: Style = Style::new().fg(Color::Rgb(181, 190, 171));
pub(in crate::tui) const ACCENT: Style = Style::new().fg(Color::Rgb(234, 201, 130));
pub(in crate::tui) const BORDER: Style = Style::new().fg(Color::Rgb(93, 117, 101));
pub(in crate::tui) const BOLD: Style = Style::new().add_modifier(Modifier::BOLD);
pub(in crate::tui) const SELECTED: Style = Style::new().fg(FOREGROUND).bg(Color::Rgb(47, 76, 61));
pub(in crate::tui) const PRIMARY: Style = Style::new()
    .fg(BACKGROUND)
    .bg(Color::Rgb(234, 201, 130))
    .add_modifier(Modifier::BOLD);
