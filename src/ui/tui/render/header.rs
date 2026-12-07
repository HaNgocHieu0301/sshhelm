//! Top line: app name, version, and 2-tab switcher (`Hosts` | `Keys`) on the left;
//! context summary (`~/.ssh/config · N hosts` or `~/.ssh · N keys`, or Keys filter) on the right.

use ratatui::Frame;
use ratatui::layout::{Alignment, Constraint, Direction, Layout, Rect};
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use crate::ui::tree::file_label;

use super::super::state::AppState;
use super::super::theme::{self, ACCENT, WARN};

/// `~/.ssh/config` (or the path of the main config) as shown in the header.
pub fn config_label(app: &AppState) -> String {
    match app.config_files.first() {
        Some(f) => file_label(&f.path, Some(&f.path), app.home.as_deref()),
        None => "~/.ssh/config".to_string(),
    }
}

pub fn render(f: &mut Frame, area: Rect, app: &AppState) {
    let dim = theme::dim();
    let hosts = match app.total_hosts {
        1 => "1 host".to_string(),
        n => format!("{n} hosts"),
    };
    let keys = app.keys_view();
    let mut left = Line::from(vec![
        Span::raw(" "),
        Span::styled("sshhelm", theme::tab_active()),
        Span::styled(format!(" {}", app.version), dim),
        Span::raw("  "),
    ]);
    if keys.is_some() {
        left.spans
            .push(Span::styled("1 Hosts", theme::tab_inactive()));
        left.spans.push(Span::raw("  "));
        left.spans
            .push(Span::styled("[2] Keys", theme::tab_active()));
    } else {
        left.spans
            .push(Span::styled("[1] Hosts", theme::tab_active()));
        left.spans.push(Span::raw("  "));
        left.spans
            .push(Span::styled("2 Keys", theme::tab_inactive()));
    }

    let right = if let Some(k) = keys.filter(|k| k.filtering || !k.filter.is_empty()) {
        let mut v = vec![Span::styled("/ ", Style::default().fg(ACCENT))];
        if k.filtering {
            v.push(Span::raw(k.filter.clone()));
            v.push(Span::styled(theme::CURSOR, theme::cursor()));
            v.push(Span::raw(" "));
        } else {
            v.push(Span::styled(k.filter.clone(), Style::default().fg(WARN)));
            v.push(Span::styled("  Esc clear ", dim));
        }
        Line::from(v)
    } else if let Some(k) = keys {
        let count = match k.rows.len() {
            1 => "1 key".to_string(),
            n => format!("{n} keys"),
        };
        Line::from(Span::styled(format!("~/.ssh · {count} "), dim))
    } else {
        Line::from(Span::styled(
            format!("{} · {hosts} ", config_label(app)),
            dim,
        ))
    };

    let right_w = (right.width() as u16).min(area.width / 2);
    let cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Min(1), Constraint::Length(right_w)])
        .split(area);
    f.render_widget(Paragraph::new(left), cols[0]);
    f.render_widget(Paragraph::new(right).alignment(Alignment::Right), cols[1]);
}
