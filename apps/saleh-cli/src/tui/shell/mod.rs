mod dock;
mod hints;
pub(super) mod layout;
mod topbar;

use ratatui::Frame;

use super::app::App;
use super::hit::FrameMap;
use super::sections::Page;
use super::theme::Styles;
use super::ui::{
    Ui, VerseLayout, dialog,
    layout::{above, centered},
};

use layout::Layout;

pub(super) fn draw(
    frame: &mut Frame,
    app: &mut App,
    layout: &VerseLayout,
    styles: &Styles,
) -> FrameMap {
    let area = frame.area();
    let supported = layout::supports(area);
    let view = app.view(supported);
    let mut ui = Ui::new(frame, view.messages, layout, styles);
    ui.background(area, styles.base);
    if !supported {
        let message = view.messages.text("resize-terminal");
        ui.paragraph(centered(area, 52), &message, styles.accent);
        return ui.finish(None, None);
    }

    let dock_height = dock::height(area, view.player.is_some());
    let layout = Layout::new(area, dock_height, styles.flat, view.notice.is_some());
    topbar::draw(
        &mut ui,
        layout.chrome,
        area.width,
        view.page,
        &view.context,
        view.keymap,
        view.offline,
    );
    view.page
        .section_mut()
        .render(&mut ui, layout.content, layout.wide);
    let progress = match view.page {
        Page::Listen(browser) => browser.audio_progress(),
        _ => None,
    }
    .or(view.background_progress);
    dock::draw(
        &mut ui,
        layout.dock,
        view.player.as_ref(),
        view.last_playback,
        progress,
        &view.context,
        view.keymap,
    );
    hints::draw(
        &mut ui,
        layout.hints,
        &view.context,
        view.keymap,
        view.notice,
    );
    if let Some(overlay) = view.dialog {
        dialog::draw(
            &mut ui,
            above(layout.shell, layout.dock.height + layout.hints.height),
            overlay,
            view.player.as_ref(),
            view.free_reading,
        );
    }
    ui.finish(view.focus, view.preferred)
}
