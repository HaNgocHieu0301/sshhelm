//! Help popup: keys by context. Notes about the selected host come first.

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Clear, Paragraph};

use super::super::help::{HelpState, SECTIONS};
use super::super::state::AppState;
use super::super::theme::{ACCENT, WARN};
use super::popup;

pub fn lines(app: &AppState) -> Vec<Line<'static>> {
    let mut out = Vec::new();
    if let Some(srv) = app.selected_server()
        && srv.source.read_only
    {
        out.push(Line::styled(
            format!(
                " {} is in a read-only file: e and d are off, o opens the file",
                srv.alias
            ),
            Style::default().fg(WARN),
        ));
        out.push(Line::raw(""));
    }
    for (title, rows) in SECTIONS {
        out.push(Line::styled(
            format!(" {title}"),
            Style::default().fg(ACCENT).add_modifier(Modifier::BOLD),
        ));
        for (keys, action) in *rows {
            out.push(Line::from(vec![
                Span::styled(
                    format!("   {keys:<12}"),
                    Style::default().add_modifier(Modifier::BOLD),
                ),
                Span::raw(*action),
            ]));
        }
        out.push(Line::raw(""));
    }
    out.pop();
    out
}

pub fn render(f: &mut Frame, area: Rect, app: &AppState, h: &HelpState) {
    let width = area.width.saturating_sub(4).min(72);
    let height = area.height.saturating_sub(2);
    let popup = Rect {
        x: area.x + (area.width.saturating_sub(width)) / 2,
        y: area.y + 1,
        width,
        height,
    };
    f.render_widget(Clear, popup);
    let block = Block::default()
        .borders(Borders::ALL)
        .title(" Help ")
        .border_style(Style::default().fg(ACCENT));
    let inner = block.inner(popup);
    f.render_widget(block, popup);
    if inner.height < 2 {
        return;
    }
    let body = lines(app);
    let visible = inner.height - 1;
    let max = (body.len() as u16).saturating_sub(visible);
    h.max_scroll.set(max);
    let scroll = h.scroll.min(max);
    f.render_widget(
        Paragraph::new(body).scroll((scroll, 0)),
        Rect {
            height: visible,
            ..inner
        },
    );
    let mut hint = popup::hints(&[("↑↓", "scroll"), ("Esc", "close")]);
    if scroll < max {
        hint.spans
            .insert(0, Span::styled("more ↓   ", Style::default().fg(WARN)));
    }
    hint.spans.insert(0, Span::raw(" "));
    f.render_widget(
        Paragraph::new(hint),
        Rect {
            y: inner.y + visible,
            height: 1,
            ..inner
        },
    );
}
