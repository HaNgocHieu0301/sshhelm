//! Command palette popup: query line, commands with their shortcut on the right.

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Clear, Paragraph};

use super::super::palette::{self, Palette};
use super::super::state::AppState;
use super::super::theme::{self, ACCENT, DIM, WARN};
use super::popup;

pub fn render(f: &mut Frame, area: Rect, app: &AppState, p: &Palette) {
    let items = p.items();
    let width = area.width.saturating_sub(4).min(56);
    // Border, query, blank, rows (at least one), blank, hint, border.
    let rows = items.len().max(1) as u16;
    let height = (rows + 6).min(area.height.saturating_sub(2));
    let popup = Rect {
        x: area.x + (area.width.saturating_sub(width)) / 2,
        y: area.y + (area.height.saturating_sub(height)) / 4,
        width,
        height,
    };
    f.render_widget(Clear, popup);

    let inner_w = width.saturating_sub(2) as usize;
    let dim = Style::default().fg(DIM);
    let mut lines = vec![
        Line::from(vec![
            Span::styled(
                " : ",
                Style::default().fg(ACCENT).add_modifier(Modifier::BOLD),
            ),
            Span::raw(p.query.clone()),
            Span::styled(theme::CURSOR, theme::cursor()),
        ]),
        Line::raw(""),
    ];
    if items.is_empty() {
        lines.push(Line::styled("   No command matches", dim));
    }
    // Keep the selected row visible when the list is taller than the popup.
    let visible = height.saturating_sub(6) as usize;
    let start = p.idx.saturating_sub(visible.saturating_sub(1));
    for (i, info) in items.iter().enumerate().skip(start).take(visible.max(1)) {
        let selected = i == p.idx;
        let off = palette::state(app, info.cmd);
        let marker = if selected { " ▶ " } else { "   " };
        let note = off
            .as_ref()
            .map(|d| format!(" · {}", d.label()))
            .unwrap_or_default();
        let key = info.key;
        let used = 3 + info.label.chars().count() + note.chars().count() + key.chars().count() + 1;
        let pad = " ".repeat(inner_w.saturating_sub(used).max(1));
        let base = if off.is_some() { dim } else { Style::default() };
        let base = if selected {
            base.add_modifier(Modifier::REVERSED)
        } else {
            base
        };
        lines.push(Line::from(vec![
            Span::styled(marker, base),
            Span::styled(info.label, base),
            Span::styled(note, base.fg(if off.is_some() { WARN } else { DIM })),
            Span::styled(pad, base),
            Span::styled(key, base.fg(ACCENT)),
            Span::styled(" ", base),
        ]));
    }
    lines.push(Line::raw(""));
    let mut hint = popup::hints(&[("⏎", "run"), ("↑↓", "choose"), ("Esc", "close")]);
    hint.spans.insert(0, Span::raw(" "));
    lines.push(hint);

    let block = theme::modal_block(" Commands ", ACCENT);
    f.render_widget(Paragraph::new(lines).block(block), popup);
}
