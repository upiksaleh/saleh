mod dock;
mod hints;
pub(super) mod layout;
mod topbar;

use ratatui::Frame;

use super::app::App;
use super::hit::FrameMap;
use super::theme::Styles;
use super::ui::{Ui, VerseLayout, dialog, layout::centered};

use layout::Layout;

pub(super) fn draw(
    frame: &mut Frame,
    app: &mut App,
    layout: &VerseLayout,
    styles: &Styles,
) -> FrameMap {
    let view = app.view();
    let area = frame.area();
    let mut ui = Ui::new(frame, view.messages, layout, styles);
    ui.background(area, styles.base);
    if !layout::supports(area) {
        let message = view.messages.text("resize-terminal");
        ui.paragraph(centered(area, 52), &message, styles.accent);
        return ui.finish(None, None);
    }

    let dock_height = view.player.as_ref().map_or(0, |_| dock::height(area));
    let layout = Layout::new(area, dock_height);
    topbar::draw(&mut ui, layout.chrome, view.page, view.offline, layout.full);
    view.page
        .section_mut()
        .render(&mut ui, layout.content, layout.wide);
    if let Some(player) = &view.player {
        dock::draw(&mut ui, layout.dock, player);
    }
    hints::draw(&mut ui, layout.hints, view.page, view.notice);
    if let Some(overlay) = view.dialog {
        dialog::draw(
            &mut ui,
            layout.shell,
            overlay,
            view.player.as_ref(),
            view.free_reading,
        );
    }
    ui.finish(view.focus, view.preferred)
}
