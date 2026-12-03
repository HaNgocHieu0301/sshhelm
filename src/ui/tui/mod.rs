//! Main TUI: terminal lifecycle and the event loop.
//!
//! Layout of this module:
//! - [`state`]: `AppState` (data shown on screen) and `ScreenMode` (which screen/modal is active).
//! - [`background`]: messages from worker threads (`BgMsg`) and the jobs that send them.
//! - [`input`]: key handling, one file per screen mode; returns an [`input::Effect`].
//! - [`render`]: drawing, one file per area of the screen.
//! - [`theme`]: shared colours.
//!
//! `Tui` itself only owns the terminal: it drains background messages, draws a
//! frame, reads a key, and runs effects that need the terminal (suspend for ssh).

mod background;
mod help;
mod input;
mod keys;
mod palette;
mod ping;
mod render;
mod ssh_error;
mod state;
pub(crate) mod theme;

#[cfg(test)]
mod editing_tests;
#[cfg(test)]
mod keys_screen_tests;
#[cfg(test)]
mod ping_palette_help_tests;
#[cfg(test)]
mod prod_and_form_tests;
#[cfg(test)]
mod snapshot_tests;
#[cfg(test)]
mod tree_tests;

use std::io::{self, IsTerminal};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use crossterm::event::{self, Event};
use crossterm::execute;
use crossterm::terminal::{
    EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode,
};
use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;

use crate::editor::open_in_editor;
use crate::ports::ServerService;
use crate::ui::ui_state::UiState;

use input::{Effect, SuspendTask};
use state::AppState;

pub struct Tui {
    app: AppState,
}

impl Tui {
    pub fn new(service: Arc<dyn ServerService>, version: String, commit: String) -> Self {
        Self {
            app: AppState::new(service, version, commit),
        }
    }

    /// Remembers the tree view in `path` and starts in the view saved there.
    pub fn set_ui_state_path(&mut self, path: PathBuf) {
        self.app.tree.mode = UiState::load(&path).view;
        self.app.ui_state_path = Some(path);
    }

    /// Queues a status-line notice shown once the UI starts (e.g. metadata migration).
    pub fn notify(&mut self, msg: String) {
        self.app.push_notice(msg, theme::OK);
    }

    pub fn run(&mut self) -> Result<(), String> {
        if !io::stdout().is_terminal() || !io::stdin().is_terminal() {
            return Err(
                "sshhelm needs an interactive terminal (stdin and stdout must be a TTY)"
                    .to_string(),
            );
        }

        enable_raw_mode().map_err(|e| format!("cannot switch the terminal to raw mode: {e}"))?;
        let mut stdout = io::stdout();
        execute!(stdout, EnterAlternateScreen).map_err(|e| e.to_string())?;
        let backend = CrosstermBackend::new(stdout);
        let mut terminal = Terminal::new(backend).map_err(|e| e.to_string())?;

        self.app.refresh_servers();
        self.app.push_config_warnings();

        let res = self.event_loop(&mut terminal);

        let _ = disable_raw_mode();
        let _ = execute!(terminal.backend_mut(), LeaveAlternateScreen);
        let _ = terminal.show_cursor();

        res
    }

    fn event_loop<B: ratatui::backend::Backend + io::Write>(
        &mut self,
        terminal: &mut Terminal<B>,
    ) -> Result<(), String> {
        // Idle frames only when something may have changed, plus one per
        // IDLE_REDRAW for relative times such as "2h ago".
        const IDLE_REDRAW: Duration = Duration::from_secs(1);
        let mut dirty = true;
        let mut last_draw = std::time::Instant::now();
        loop {
            dirty |= self.app.drain_background();
            dirty |= self.app.tick_ping();
            dirty |= self.app.expire_status();

            if dirty || last_draw.elapsed() >= IDLE_REDRAW {
                terminal
                    .draw(|f| render::render(f, &mut self.app))
                    .map_err(|e| e.to_string())?;
                dirty = false;
                last_draw = std::time::Instant::now();
            }

            if event::poll(Duration::from_millis(100)).map_err(|e| e.to_string())? {
                dirty = true;
                if let Event::Key(key) = event::read().map_err(|e| e.to_string())? {
                    let effect = input::handle_key(&mut self.app, key);
                    if self.apply(effect, terminal)? {
                        return Ok(());
                    }
                }
            }
        }
    }

    /// Runs an [`Effect`]; returns `true` when the app should quit.
    fn apply<B: ratatui::backend::Backend + io::Write>(
        &mut self,
        effect: Effect,
        terminal: &mut Terminal<B>,
    ) -> Result<bool, String> {
        match effect {
            Effect::None => Ok(false),
            Effect::Quit => Ok(true),
            Effect::Suspend(task) => {
                let svc = Arc::clone(&self.app.service);
                match task {
                    SuspendTask::Ssh { alias } => {
                        let mut result = Err("ssh did not run".to_string());
                        run_suspended(terminal, || {
                            result = svc.ssh(&alias);
                        })?;
                        // Back to the same row (last-seen / count changed).
                        self.app.refresh_and_select(&alias);
                        self.app.after_ssh(&alias, None, result);
                    }
                    SuspendTask::SshWithArgs { alias, args } => {
                        let mut result = Err("ssh did not run".to_string());
                        run_suspended(terminal, || {
                            result = svc.ssh_with_args(&alias, &args);
                        })?;
                        self.app.after_ssh(&alias, Some(args), result);
                    }
                    SuspendTask::SshAdd { key } => {
                        let mut result = Err("ssh-add did not run".to_string());
                        run_suspended(terminal, || {
                            result = svc.ssh_add(&key);
                        })?;
                        self.app.after_ssh_add(&key, result);
                    }
                    SuspendTask::OpenEditor { alias, file, line } => {
                        let mut result = Ok(());
                        run_suspended(terminal, || {
                            result = open_in_editor(&file, line);
                        })?;
                        self.app.refresh_and_select(&alias);
                        match result {
                            Ok(()) => self
                                .app
                                .set_status_temp("Config reloaded".to_string(), theme::OK),
                            Err(e) => self.app.set_status_temp(e, theme::ERR),
                        }
                        self.app.push_config_warnings();
                    }
                }
                Ok(false)
            }
        }
    }
}

/// Leaves the alternate screen, runs `f` (e.g. an interactive `ssh`), then restores the TUI.
fn run_suspended<B: ratatui::backend::Backend + io::Write, F: FnOnce()>(
    terminal: &mut Terminal<B>,
    f: F,
) -> Result<(), String> {
    let _ = disable_raw_mode();
    let _ = execute!(terminal.backend_mut(), LeaveAlternateScreen);
    let _ = terminal.show_cursor();

    f();

    enable_raw_mode().map_err(|e| e.to_string())?;
    execute!(terminal.backend_mut(), EnterAlternateScreen).map_err(|e| e.to_string())?;
    terminal.clear().map_err(|e| e.to_string())?;
    Ok(())
}
