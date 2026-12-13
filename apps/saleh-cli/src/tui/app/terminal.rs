use std::io::{self, Write};
use std::path::Path;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use std::time::{Duration, Instant};

use base64::{Engine, engine::general_purpose::STANDARD};
use crossterm::{
    cursor::{Hide, Show},
    event::{
        self, DisableMouseCapture, EnableMouseCapture, Event, KeyEventKind,
        KeyboardEnhancementFlags, MouseEventKind, PopKeyboardEnhancementFlags,
        PushKeyboardEnhancementFlags,
    },
    execute,
    terminal::{
        EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode, size,
        supports_keyboard_enhancement,
    },
};
use ratatui::{Terminal, backend::CrosstermBackend};

use crate::profile::{StoreResult, data_directory};

use crate::tui::{
    messages::Language,
    preferences::PreferenceFile,
    shell,
    theme::{ColorLevel, Theme, ascii_by_default},
    ui::VerseLayout,
};

use super::{App, Effect};

const TICK: Duration = Duration::from_millis(160);

pub(crate) fn run(
    language: Option<Language>,
    terminal_bidi: bool,
    offline: bool,
    mouse: bool,
    theme: Option<&Path>,
) -> StoreResult<()> {
    // A flag wins over the saved choice, which wins over the default; flags last one session.
    let profile = data_directory()?;
    let language = language
        .or_else(|| PreferenceFile::load(&profile).1.language)
        .unwrap_or(Language::En);
    let mut app = App::new(profile, language, offline)?;
    if theme.is_some() {
        let (theme, warning) = Theme::select(theme);
        if let Some(warning) = warning {
            eprintln!("{warning}");
        }
        app.theme = theme;
    }
    let color_level = ColorLevel::detect(|key| std::env::var_os(key));
    if app.preferences.ascii_icons.is_none() {
        app.ascii_icons = ascii_by_default(|key| std::env::var_os(key));
    }
    let interrupted = Arc::new(AtomicBool::new(false));
    #[cfg(unix)]
    for signal in [
        signal_hook::consts::SIGINT,
        signal_hook::consts::SIGTERM,
        signal_hook::consts::SIGHUP,
    ] {
        signal_hook::flag::register(signal, Arc::clone(&interrupted))?;
    }

    let result = run_terminal(
        &mut app,
        &VerseLayout::new(terminal_bidi),
        color_level,
        mouse,
        &interrupted,
    );
    app.save_reading_position(Instant::now(), true);
    let stopped = app.stop();
    result.and(stopped)
}

fn run_terminal(
    app: &mut App,
    layout: &VerseLayout,
    color_level: ColorLevel,
    mouse: bool,
    interrupted: &AtomicBool,
) -> StoreResult<()> {
    enable_raw_mode()?;
    let mut restore = RestoreTerminal {
        mouse,
        keyboard_enhancement: false,
    };
    execute!(io::stdout(), EnterAlternateScreen, Hide)?;
    if supports_keyboard_enhancement().unwrap_or(false) {
        restore.keyboard_enhancement = true;
        execute!(
            io::stdout(),
            PushKeyboardEnhancementFlags(KeyboardEnhancementFlags::DISAMBIGUATE_ESCAPE_CODES)
        )?;
    }
    app.keymap
        .set_keyboard_enhancement(restore.keyboard_enhancement);
    if mouse {
        execute!(io::stdout(), EnableMouseCapture)?;
    }
    let mut terminal = Terminal::new(CrosstermBackend::new(io::stdout()))?;
    let mut last_tick = Instant::now();
    let mut redraw = true;
    while !interrupted.load(Ordering::Relaxed) {
        let now = Instant::now();
        redraw |= app.expire_toast(now);
        redraw |= app.save_reading_position(now, false);
        redraw |= app.follow_recitation(now);
        if app.ticking() && now.duration_since(last_tick) >= TICK {
            app.tick();
            last_tick = now;
            redraw = true;
        }
        if redraw {
            let mut map = None;
            let styles = app.styles(color_level);
            terminal.draw(|frame| map = Some(shell::draw(frame, app, layout, &styles)))?;
            app.set_frame(map.expect("a successful draw produced a frame"));
            redraw = false;
        }
        if !event::poll(TICK)? {
            continue;
        }
        let effect = match event::read()? {
            Event::Key(key) if key.kind != KeyEventKind::Release => app.on_key(key),
            Event::Mouse(event) if mouse && event.kind != MouseEventKind::Moved => {
                if size()? != app.frame_size() {
                    app.invalidate_frame();
                    redraw = true;
                    continue;
                }
                app.on_mouse(event, Instant::now())
            }
            Event::Resize(_, _) => {
                app.invalidate_frame();
                Effect::None
            }
            _ => continue,
        };
        redraw = true;
        match effect {
            Effect::None => (),
            Effect::Copy(text) => {
                let encoded = STANDARD.encode(text);
                let mut output = io::stdout().lock();
                write!(output, "\x1b]52;c;{encoded}\x1b\\")?;
                output.flush()?;
            }
            Effect::Quit => break,
        }
    }
    Ok(())
}

struct RestoreTerminal {
    mouse: bool,
    keyboard_enhancement: bool,
}

impl Drop for RestoreTerminal {
    fn drop(&mut self) {
        if self.keyboard_enhancement {
            let _ = execute!(io::stdout(), PopKeyboardEnhancementFlags);
        }
        if self.mouse {
            let _ = execute!(io::stdout(), DisableMouseCapture);
        }
        let _ = execute!(io::stdout(), LeaveAlternateScreen, Show);
        let _ = disable_raw_mode();
    }
}
