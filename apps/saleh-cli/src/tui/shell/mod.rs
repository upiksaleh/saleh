mod dock;
mod hints;
pub(super) mod layout;
mod topbar;

use ratatui::Frame;

use super::app::{App, View};
use super::hit::FrameMap;
use super::player::time_label;
use super::sections::Page;
use super::theme::Styles;
use super::ui::{
    Ui, VerseLayout, dialog,
    layout::{above, centered},
    menu, toast,
};

use layout::Layout;

pub(super) fn draw(
    frame: &mut Frame,
    app: &mut App,
    text_layout: &VerseLayout,
    styles: &Styles,
) -> FrameMap {
    let area = frame.area();
    let supported = layout::supports(area);
    let view = app.view(supported);
    let mut ui = Ui::new(frame, view.messages, text_layout, styles);
    ui.set_shortcuts(&view.context, view.keymap);
    ui.background(area, styles.base);
    if !supported {
        let message = view.messages.text("resize-terminal");
        ui.paragraph(centered(area, 52), &message, styles.accent);
        return ui.finish(None, None);
    }

    let dock_height = dock::height(area, view.player.is_some());
    let layout = Layout::new(area, dock_height, styles.flat);
    topbar::draw(
        &mut ui,
        layout.chrome,
        area.width,
        view.page,
        &view.context,
        view.keymap,
        view.offline,
    );
    let recitation = recitation(&view);
    if let Page::Home(home) = &mut *view.page {
        home.set_recitation(recitation);
    }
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
        &dock::Idle {
            record: view.last_playback,
            position: view.last_position,
        },
        progress,
        &view.context,
        view.keymap,
    );
    if let Some(menu) = view.menu.as_deref() {
        hints::draw_menu(
            &mut ui,
            layout.hints,
            menu.is_bar(),
            &view.context,
            view.keymap,
        );
    } else {
        hints::draw(&mut ui, layout.hints, &view.context, view.keymap);
    }
    let has_overlay = view.menu.is_some() || view.dialog.is_some();
    if let Some(overlay) = view.dialog {
        dialog::draw(
            &mut ui,
            above(layout.shell, layout.dock.height + layout.hints.height),
            overlay,
            view.player.as_ref(),
        );
    } else if let Some(menu) = view.menu {
        menu::draw(
            &mut ui,
            layout.chrome,
            layout.content,
            menu,
            &view.context,
            view.keymap,
        );
    }
    let mut map = ui.finish(view.focus, view.preferred);
    if let Some(text) = view.toast.filter(|_| !has_overlay) {
        let covered = toast::draw(frame, layout.content, text, text_layout, styles);
        map.cover(covered);
    }
    map
}

/// The last recitation and where it stopped, while nothing plays.
fn recitation(view: &View<'_>) -> Option<String> {
    let record = view.last_playback.filter(|_| view.player.is_none())?;
    let position = view.last_position.filter(|position| !position.is_zero())?;
    Some(
        view.messages
            .format(
                "recitation-stopped-at",
                &[
                    ("reciter", record.reciter.as_str()),
                    ("time", &time_label(position)),
                ],
            )
            .into_owned(),
    )
}
