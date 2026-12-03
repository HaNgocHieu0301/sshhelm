//! Top line: app name, version, config in use and host count on the left;
//! `/ search  ? help` (Keys screen: its filter) on the right. The tree shows an active search.

use ratatui::Frame;
use ratatui::layout::{Alignment, Constraint, Direction, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use crate::ui::tree::file_label;

use super::super::state::AppState;
use super::super::theme::{ACCENT, DIM, WARN};

/// `~/.ssh/config` (or the path of the main config) as shown in the header.
pub fn config_label(app: &AppState) -> String {
    match app.config_files.first() {
        Some(f) => file_label(&f.path, Some(&f.path), app.home.as_deref()),
        None => "~/.ssh/config".to_string(),
    }
}

pub fn render(f: &mut Frame, area: Rect, app: &AppState) {
    let dim = Style::default().fg(DIM);
    let hosts = match app.total_hosts {
        1 => "1 host".to_string(),
        n => format!("{n} hosts"),
    };
    let left = Line::from(vec![
        Span::raw(" "),
        Span::styled(
            "sshhelm",
            Style::default().fg(ACCENT).add_modifier(Modifier::BOLD),
        ),
        Span::styled(format!(" {}", app.version), dim),
        Span::raw("  "),
    ]);
    let mut left = left;
    if let Some(k) = app.keys_view() {
        left.spans.push(Span::raw("Keys"));
        left.spans
            .push(Span::styled(format!(" · ~/.ssh ({})", k.rows.len()), dim));
    } else {
        left.spans.push(Span::raw(config_label(app)));
        left.spans.push(Span::styled(format!(" · {hosts}"), dim));
    }

    let keys = app.keys_view();
    let right = if let Some(k) = keys.filter(|k| k.filtering || !k.filter.is_empty()) {
        let mut v = vec![Span::styled("/ ", Style::default().fg(ACCENT))];
        if k.filtering {
            v.push(Span::raw(format!("{}_ ", k.filter)));
        } else {
            v.push(Span::styled(k.filter.clone(), Style::default().fg(WARN)));
            v.push(Span::styled("  Esc clear ", dim));
        }
        Line::from(v)
    } else if keys.is_some() {
        Line::from(vec![
            Span::styled("/", Style::default().add_modifier(Modifier::BOLD)),
            Span::styled(" filter  ", dim),
            Span::styled("?", Style::default().add_modifier(Modifier::BOLD)),
            Span::styled(" help ", dim),
        ])
    } else {
        Line::from(vec![
            Span::styled("/", Style::default().add_modifier(Modifier::BOLD)),
            Span::styled(" search  ", dim),
            Span::styled("?", Style::default().add_modifier(Modifier::BOLD)),
            Span::styled(" help ", dim),
        ])
    };

    let right_w = (right.width() as u16).min(area.width / 2);
    let cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Min(1), Constraint::Length(right_w)])
        .split(area);
    f.render_widget(Paragraph::new(left), cols[0]);
    f.render_widget(Paragraph::new(right).alignment(Alignment::Right), cols[1]);
}
