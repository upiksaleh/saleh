mod app;
mod commands;
mod hit;
mod messages;
mod palette;
mod player;
mod preferences;
mod queue;
mod sections;
mod shell;
mod surahs;
mod theme;
mod ui;

#[cfg(test)]
mod tests;

pub(crate) use app::run;
pub(crate) use messages::Language;
