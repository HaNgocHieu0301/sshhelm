//! Help popup keys: Esc / ? / q close (selection untouched), ↑↓ j k scroll.

use crossterm::event::{KeyCode, KeyEvent};

use super::super::help::HelpState;
use super::super::state::ScreenMode;
use super::{Effect, Step};

pub fn handle(h: &mut HelpState, key: KeyEvent) -> Step {
    match key.code {
        KeyCode::Esc | KeyCode::Char('?') | KeyCode::Char('q') | KeyCode::Enter => {
            let back = match h.keys.take() {
                Some(k) => ScreenMode::Keys(k),
                None => ScreenMode::Main,
            };
            return (Some(back), Effect::None);
        }
        KeyCode::Down | KeyCode::Char('j') => h.scroll = h.scroll.saturating_add(1),
        KeyCode::Up | KeyCode::Char('k') => h.scroll = h.scroll.saturating_sub(1),
        KeyCode::PageDown => h.scroll = h.scroll.saturating_add(10),
        KeyCode::PageUp => h.scroll = h.scroll.saturating_sub(10),
        KeyCode::Home => h.scroll = 0,
        KeyCode::End => h.scroll = h.max_scroll.get(),
        _ => {}
    }
    h.scroll = h.scroll.min(h.max_scroll.get());
    (None, Effect::None)
}
