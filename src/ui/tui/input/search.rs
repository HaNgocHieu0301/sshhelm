//! Keys while the search bar is focused (`/`).

use crossterm::event::{KeyCode, KeyEvent};

use super::super::state::{AppState, ScreenMode};
use super::{Effect, Step};

pub fn handle(app: &mut AppState, key: KeyEvent) -> Step {
    let mut next_mode = None;
    match key.code {
        // Esc drops the filter; Enter / arrows keep it and go back to the tree.
        KeyCode::Esc => {
            next_mode = Some(ScreenMode::Main);
            if !app.search_query.is_empty() {
                app.search_query.clear();
                app.refilter();
            }
        }
        KeyCode::Enter | KeyCode::Down | KeyCode::Up => {
            next_mode = Some(ScreenMode::Main);
        }
        KeyCode::Backspace => {
            app.search_query.pop();
            app.refilter();
            app.select_first_host();
        }
        KeyCode::Char(c) => {
            app.search_query.push(c);
            app.refilter();
            app.select_first_host();
        }
        _ => {}
    }
    (next_mode, Effect::None)
}
