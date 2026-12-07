//! Drawing. `render` lays out the main screen and delegates each area to its
//! own module; modals are drawn on top by [`modals`].
//!
//! Main screen: one-line header, two panes (tree | details), one-line hint bar.

mod details;
mod header;
mod help;
mod keys;
mod modals;
mod palette;
mod popup;
mod server_list;
mod status_bar;

use ratatui::Frame;
use ratatui::layout::{Constraint, Direction, Layout};

use super::state::{AppState, ScreenMode};

#[cfg(test)]
pub fn server_list_columns_for_test(
    inner_w: usize,
    servers: &[&crate::domain::Server],
) -> (usize, usize) {
    let c = server_list::Columns::fit(inner_w, servers.iter().copied());
    (c.alias, c.host)
}

pub fn render(f: &mut Frame, app: &mut AppState) {
    let area = f.area();
    let form_open = matches!(app.mode, ScreenMode::ServerForm(_));

    let root = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1),
            Constraint::Min(1),
            Constraint::Length(1),
        ])
        .split(area);

    header::render(f, root[0], app);

    let split = if form_open {
        [Constraint::Percentage(38), Constraint::Percentage(62)]
    } else if area.width < 110 {
        [Constraint::Percentage(55), Constraint::Percentage(45)]
    } else {
        [Constraint::Percentage(50), Constraint::Percentage(50)]
    };

    let content = Layout::default()
        .direction(Direction::Horizontal)
        .constraints(split)
        .split(root[1]);

    if let Some(k) = app.keys_view() {
        // Keys: one table over both panes.
        keys::render(f, root[1], k);
    } else {
        server_list::render(f, content[0], app);
        if let ScreenMode::ServerForm(form) = &app.mode {
            form.render(f, content[1]);
        } else {
            details::render(f, content[1], app);
        }
    }
    status_bar::render(f, root[2], app);

    if !form_open {
        modals::render(f, area, &app.mode);
    }
    match &app.mode {
        ScreenMode::Palette(p) => palette::render(f, area, app, p),
        ScreenMode::Help(h) => help::render(f, area, app, h),
        _ => {}
    }
}
