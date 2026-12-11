mod app;
mod messages;
mod render;
mod surahs;
mod text;

#[cfg(test)]
mod tests;

use std::io::{self, Write};

use base64::{Engine, engine::general_purpose::STANDARD};
use crossterm::{
    cursor::Show,
    event::{self, Event, KeyEventKind},
    execute,
    terminal::{LeaveAlternateScreen, disable_raw_mode},
};

use crate::profile::{StoreResult, data_directory};

use app::{App, Effect};
pub(crate) use messages::Language;
use messages::Messages;
use text::VerseLayout;

pub(crate) fn run(language: Language, terminal_bidi: bool) -> StoreResult<()> {
    let mut app = App::new(data_directory()?, Messages::new(language))?;
    let verse_layout = VerseLayout::new(terminal_bidi);
    let _restore = RestoreTerminal;
    let mut terminal = ratatui::try_init()?;
    loop {
        terminal.draw(|frame| render::draw(frame, &mut app, &verse_layout))?;
        let Event::Key(key) = event::read()? else {
            continue;
        };
        if key.kind == KeyEventKind::Release {
            continue;
        }
        match app.on_key(key) {
            Effect::None => (),
            Effect::Copy(text) => {
                let encoded = STANDARD.encode(text);
                let mut output = io::stdout().lock();
                write!(output, "\x1b]52;c;{encoded}\x1b\\")?;
                output.flush()?;
            }
            Effect::Quit => return Ok(()),
        }
    }
}

struct RestoreTerminal;

impl Drop for RestoreTerminal {
    fn drop(&mut self) {
        let _ = disable_raw_mode();
        let _ = execute!(io::stdout(), LeaveAlternateScreen, Show);
    }
}
