//! Command palette keys: type to filter, ↑↓ / Ctrl+N/P choose, ⏎ run, Esc close.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use super::super::help::HelpState;
use super::super::palette::{self, Cmd, Disabled, Palette};
use super::super::state::{AppState, ScreenMode};
use super::super::theme::{ERR, OK};
use super::{Effect, Step, main_list};

pub fn handle(app: &mut AppState, p: &mut Palette, key: KeyEvent) -> Step {
    let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
    match key.code {
        KeyCode::Esc => return (Some(ScreenMode::Main), Effect::None),
        KeyCode::Up => p.cycle(false),
        KeyCode::Down | KeyCode::Tab => p.cycle(true),
        KeyCode::Char('p') if ctrl => p.cycle(false),
        KeyCode::Char('n') if ctrl => p.cycle(true),
        KeyCode::Backspace => p.pop(),
        KeyCode::Enter => {
            return match p.selected() {
                Some(info) => run(app, info.cmd),
                None => (None, Effect::None),
            };
        }
        KeyCode::Char(c) if !ctrl => p.push(c),
        _ => {}
    }
    (None, Effect::None)
}

/// Runs `cmd` as if its key was pressed on the tree, and closes the palette.
pub fn run(app: &mut AppState, cmd: Cmd) -> Step {
    if palette::state(app, cmd) == Some(Disabled::NoHost) {
        app.set_status_temp("Select a host first".to_string(), ERR);
        return (Some(ScreenMode::Main), Effect::None);
    }
    let key = match cmd {
        Cmd::Help => return (Some(ScreenMode::Help(HelpState::default())), Effect::None),
        Cmd::PingAll => {
            if app.pings.sweeping() {
                app.set_status_temp("Ping already running".to_string(), OK);
            } else {
                app.start_ping_sweep();
                app.set_status_temp("Pinging all servers…".to_string(), OK);
            }
            return (Some(ScreenMode::Main), Effect::None);
        }
        Cmd::ToggleAutoPing => {
            app.pings.auto = !app.pings.auto;
            let state = if app.pings.auto { "on" } else { "off" };
            app.set_status_temp(format!("Background ping {state}"), OK);
            return (Some(ScreenMode::Main), Effect::None);
        }
        Cmd::Ssh => KeyCode::Enter,
        Cmd::Add => KeyCode::Char('a'),
        Cmd::Edit => KeyCode::Char('e'),
        Cmd::OpenSource => KeyCode::Char('o'),
        Cmd::Delete => KeyCode::Char('d'),
        Cmd::Pin => KeyCode::Char('p'),
        Cmd::Tags => KeyCode::Char('t'),
        Cmd::CopySsh => KeyCode::Char('c'),
        Cmd::Ping => KeyCode::Char('g'),
        Cmd::ToggleView => KeyCode::Char('v'),
        Cmd::Search => KeyCode::Char('/'),
        Cmd::Keys => KeyCode::Char('K'),
        Cmd::Refresh => KeyCode::Char('r'),
        Cmd::Forward => KeyCode::Char('f'),
        Cmd::StopForward => KeyCode::Char('x'),
        Cmd::Quit => KeyCode::Char('q'),
    };
    // Same handler as the shortcut: read-only refusal and PROD confirm included.
    let (next, effect) = main_list::handle(app, KeyEvent::new(key, KeyModifiers::NONE));
    (Some(next.unwrap_or(ScreenMode::Main)), effect)
}
