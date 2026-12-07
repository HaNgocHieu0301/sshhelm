//! Bottom line: a temporary message, otherwise the key hints for what is
//! selected (host / read-only host / group / search).

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use crate::ui::tree::Row;

use super::super::state::{AppState, ScreenMode};
use super::super::theme;

/// Key / label pairs of the hint bar for the current context.
pub fn hints(app: &AppState) -> Vec<(&'static str, &'static str)> {
    if matches!(app.mode, ScreenMode::Search) {
        return vec![
            ("type", "alias, host or tag"),
            ("tag:", "tags only"),
            ("⏎", "keep filter"),
            ("Esc", "clear"),
        ];
    }
    if matches!(app.mode, ScreenMode::Help(_)) {
        // Help lists every key itself; the bar only says how to leave.
        return vec![("Esc", "close")];
    }
    if let ScreenMode::Keys(k) = &app.mode {
        if let Some(g) = &k.key_gen {
            if g.confirm_overwrite {
                return vec![("y", "overwrite"), ("Esc/n", "cancel")];
            }
            if g.focus == 1 {
                return vec![
                    ("←→", "type"),
                    ("⏎", "next"),
                    ("Tab", "field"),
                    ("Ctrl+S", "generate"),
                    ("Esc", "cancel"),
                ];
            }
            let enter = if g.focus < 3 { "next" } else { "generate" };
            return vec![
                ("⏎", enter),
                ("Tab", "field"),
                ("Ctrl+S", "generate"),
                ("Esc", "cancel"),
            ];
        }
        if k.filtering {
            return vec![("type", "key name"), ("⏎", "keep filter"), ("Esc", "clear")];
        }
        return vec![
            ("⏎/a", "new host"),
            ("g", "generate"),
            ("y", "copy pubkey"),
            ("s", "ssh-add"),
            ("/", "filter"),
            ("Esc", "back"),
        ];
    }
    let view = app.tree.mode.toggle().label();
    // Short on purpose: the rest is in `:` (palette) and `?` (help).
    let mut out = match app.selected_row() {
        Some(Row::Group(_)) => vec![
            ("⏎", "fold"),
            ("←→", "close/open"),
            ("a", "add"),
            ("v", view),
        ],
        Some(Row::Host { .. }) => {
            let read_only = app.selected_server().is_some_and(|s| s.source.read_only);
            let mut v = vec![("⏎", "ssh"), ("a", "add")];
            if read_only {
                v.push(("o", "open source"));
            } else {
                v.push(("e", "edit"));
            }
            v.extend([("p", "pin"), ("c", "copy cmd"), ("v", view)]);
            v
        }
        None => vec![("a", "add"), ("v", view)],
    };
    if !app.search_query.is_empty() {
        out.push(("Esc", "clear search"));
    }
    out.extend([
        ("/", "search"),
        (":", "commands"),
        ("?", "help"),
        ("q", "quit"),
    ]);
    out
}

pub fn render(f: &mut Frame, area: Rect, app: &AppState) {
    let form = match &app.mode {
        ScreenMode::ServerForm(form) => Some(form),
        _ => None,
    };
    let line = if let Some(form) = form.filter(|f| f.confirming_discard()) {
        form.hint_line()
    } else if let Some((ref msg, color, _)) = app.status_override {
        Line::from(Span::styled(format!(" {msg}"), Style::default().fg(color)))
    } else if let Some(form) = form {
        form.hint_line()
    } else {
        let mut spans = vec![Span::raw(" ")];
        for (key, label) in hints(app) {
            spans.push(Span::styled(key, theme::key_cap()));
            spans.push(Span::styled(format!(" {label}  "), theme::dim()));
        }
        Line::from(spans)
    };
    f.render_widget(Paragraph::new(line), area);
}
