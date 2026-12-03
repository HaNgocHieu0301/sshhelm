//! Colours shared by several screens.
//!
//! Only the 16 ANSI colours (plus the terminal's default foreground /
//! background), so the user's terminal theme decides the actual shades and the
//! app reads well on light and dark backgrounds. Never use `Color::Rgb` or
//! `Color::Indexed` here or anywhere in the UI (a test enforces it).

use ratatui::style::Color;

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
