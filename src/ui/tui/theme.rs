//! Colours shared by several screens.
//!
//! Only the 16 ANSI colours (plus the terminal's default foreground /
//! background), so the user's terminal theme decides the actual shades and the
//! app reads well on light and dark backgrounds. Never use `Color::Rgb` or
//! `Color::Indexed` here or anywhere in the UI (a test enforces it).

use ratatui::style::{Color, Modifier, Style};
use ratatui::text::Line;
use ratatui::widgets::{Block, BorderType, Borders};

/// Success / info messages, active forward marker.
pub const OK: Color = Color::Green;
/// Errors.
pub const ERR: Color = Color::Red;
/// Accent: app name, focused pane border, focused form field.
pub const ACCENT: Color = Color::Cyan;
/// Hosts and groups tagged `prod`, PROD warnings.
pub const PROD: Color = Color::Red;
/// Warnings that are not errors (read-only file, search match).
pub const WARN: Color = Color::Yellow;
/// Secondary text: source, host names in the tree, hints, unfocused borders.
pub const DIM: Color = Color::DarkGray;

pub const BORDER_TYPE: BorderType = BorderType::Rounded;
pub const CURSOR: &str = "▏";
pub const BADGE_RO: &str = "[RO]";
pub const BADGE_FWD: &str = "[FWD]";

pub fn dim() -> Style {
    Style::default().fg(DIM)
}

pub fn border_focused() -> Style {
    Style::default().fg(ACCENT)
}

pub fn border_unfocused() -> Style {
    Style::default().fg(DIM)
}

pub fn title() -> Style {
    Style::default().add_modifier(Modifier::BOLD)
}

pub fn key_cap() -> Style {
    Style::default().add_modifier(Modifier::BOLD)
}

pub fn tab_active() -> Style {
    Style::default().fg(ACCENT).add_modifier(Modifier::BOLD)
}

pub fn tab_inactive() -> Style {
    Style::default().fg(DIM)
}

pub fn cursor() -> Style {
    Style::default().fg(ACCENT)
}

pub fn badge_ro() -> Style {
    Style::default().fg(WARN)
}

pub fn badge_fwd() -> Style {
    Style::default().fg(OK)
}

pub fn pane_block(title: impl Into<Line<'static>>, focused: bool) -> Block<'static> {
    Block::default()
        .borders(Borders::ALL)
        .border_type(BORDER_TYPE)
        .title(title)
        .border_style(if focused {
            border_focused()
        } else {
            border_unfocused()
        })
}

pub fn modal_block(title: impl Into<Line<'static>>, border_color: Color) -> Block<'static> {
    Block::default()
        .borders(Borders::ALL)
        .border_type(BORDER_TYPE)
        .title(title)
        .border_style(Style::default().fg(border_color))
}

#[cfg(test)]
mod tests {
    /// No truecolor / 256-colour values anywhere in the sources (comments aside).
    #[test]
    fn ui_uses_only_ansi_colours() {
        let banned = [concat!("Color::", "Rgb("), concat!("Color::", "Indexed(")];
        let mut stack = vec![std::path::PathBuf::from(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/src"
        ))];
        let mut offenders = Vec::new();
        while let Some(dir) = stack.pop() {
            for entry in std::fs::read_dir(&dir).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    stack.push(path);
                } else if path.extension().is_some_and(|e| e == "rs") {
                    let text = std::fs::read_to_string(&path).unwrap();
                    for (i, line) in text.lines().enumerate() {
                        let code = line.trim_start();
                        if !code.starts_with("//") && banned.iter().any(|b| code.contains(b)) {
                            offenders.push(format!("{}:{}", path.display(), i + 1));
                        }
                    }
                }
            }
        }
        assert!(offenders.is_empty(), "non-ANSI colours: {offenders:?}");
    }
}
