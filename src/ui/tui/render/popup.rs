//! Shared popup pieces: a box sized to its content and the `key label · key label`
//! hint line used at the bottom of every dialog.

use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use unicode_width::UnicodeWidthStr;

use super::super::theme::DIM;

/// Centered box `width` wide (at most `area.width - 4`) and tall enough for
/// `content_h` rows plus borders, never taller than `area`.
pub fn rect(area: Rect, width: u16, content_h: u16) -> Rect {
    let w = width
        .min(area.width.saturating_sub(4))
        .max(area.width.min(20));
    let h = (content_h + 2).min(area.height);
    Rect {
        x: area.x + area.width.saturating_sub(w) / 2,
        y: area.y + area.height.saturating_sub(h) / 2,
        width: w,
        height: h,
    }
}

/// Rows `lines` take once wrapped to `inner_w` columns.
pub fn wrapped_height(lines: &[Line], inner_w: u16) -> u16 {
    let inner_w = inner_w.max(1) as usize;
    lines
        .iter()
        .map(|l| {
            let w: usize = l.spans.iter().map(|s| s.content.width()).sum();
            w.max(1).div_ceil(inner_w) as u16
        })
        .sum()
}

/// `y continue · Esc cancel`: keys bold, labels dim.
pub fn hints(pairs: &[(&str, &str)]) -> Line<'static> {
    let dim = Style::default().fg(DIM);
    let bold = Style::default().add_modifier(Modifier::BOLD);
    let mut spans = Vec::new();
    for (i, (k, l)) in pairs.iter().enumerate() {
        if i > 0 {
            spans.push(Span::styled(" · ", dim));
        }
        spans.push(Span::styled(k.to_string(), bold));
        spans.push(Span::styled(format!(" {l}"), dim));
    }
    Line::from(spans)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rect_fits_content_and_area() {
        let area = Rect::new(0, 0, 80, 24);
        let r = rect(area, 56, 7);
        assert_eq!((r.width, r.height), (56, 9));
        assert_eq!((r.x, r.y), (12, 7));
        let small = rect(Rect::new(0, 0, 30, 6), 56, 10);
        assert_eq!((small.width, small.height), (26, 6));
    }

    #[test]
    fn wrapped_height_counts_wrapped_rows() {
        let lines = vec![Line::raw("abcdef"), Line::raw(""), Line::raw("abc")];
        assert_eq!(wrapped_height(&lines, 4), 2 + 1 + 1);
    }
}
