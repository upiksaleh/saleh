mod app;
mod listen;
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
use std::time::{Duration, Instant};
use text::VerseLayout;

pub(crate) fn run(language: Language, terminal_bidi: bool, offline: bool) -> StoreResult<()> {
    let mut app = App::new(data_directory()?, language, offline)?;
    let verse_layout = VerseLayout::new(terminal_bidi);
    let _restore = RestoreTerminal;
    let mut terminal = ratatui::try_init()?;
    let mut last_tick = Instant::now();
    loop {
        if app.ticking() && last_tick.elapsed() >= Duration::from_millis(160) {
            app.tick();
            last_tick = Instant::now();
        }
        terminal.draw(|frame| render::draw(frame, &mut app, &verse_layout))?;
        if app.ticking() && !event::poll(Duration::from_millis(160))? {
            continue;
        }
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
            Effect::Quit => return app.stop(),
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
