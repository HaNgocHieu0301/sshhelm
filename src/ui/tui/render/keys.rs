//! Keys screen (`K`): key list on the left, the selected key on the right.

use ratatui::Frame;
use ratatui::layout::{Alignment, Constraint, Direction, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Clear, Padding, Paragraph, Wrap};

use crate::ui::server_form::KeyGen;

use super::super::keys::{Agent, KeyRow, KeysState};
use super::super::theme::{self, ACCENT, DIM, ERR, OK, WARN};
use super::popup;

const TYPE_W: usize = 9;
/// Hosts named in "Used by" before `+N`.
const USED_BY_MAX: usize = 3;

fn fit(s: &str, w: usize) -> String {
    let n = s.chars().count();
    if n <= w {
        format!("{s}{}", " ".repeat(w - n))
    } else if w == 0 {
        String::new()
    } else {
        let cut: String = s.chars().take(w - 1).collect();
        format!("{cut}…")
    }
}

/// `ED25519`, `RSA 4096`, `no .pub`, or `?` when the `.pub` is unreadable.
pub fn type_short(k: &KeyRow) -> String {
    match (&k.fingerprint, k.has_pub) {
        (Some(f), _) if f.kind.eq_ignore_ascii_case("ED25519") => f.kind.clone(),
        (Some(f), _) => format!("{} {}", f.kind, f.bits),
        (None, false) => "no .pub".into(),
        (None, true) if k.loading => "…".into(),
        (None, true) => "?".into(),
    }
}

/// `web-01, web-02, db-01, +2`.
pub fn used_by(hosts: &[String]) -> String {
    if hosts.len() <= USED_BY_MAX {
        hosts.join(", ")
    } else {
        format!(
            "{}, +{}",
            hosts[..USED_BY_MAX].join(", "),
            hosts.len() - USED_BY_MAX
        )
    }
}

fn row_line(keys: &KeysState, k: &KeyRow, selected: bool, name_w: usize) -> Line<'static> {
    let type_style = if k.has_pub {
        Style::default()
    } else {
        Style::default().fg(DIM)
    };
    let agent = if keys.agent_state(k) == Agent::Loaded {
        Span::styled("● ", Style::default().fg(OK))
    } else {
        Span::raw("  ")
    };
    let count = if k.hosts.is_empty() {
        Span::styled("◌", Style::default().fg(DIM))
    } else {
        Span::raw(k.hosts.len().to_string())
    };
    let name_style = if selected {
        Style::default().add_modifier(Modifier::BOLD)
    } else {
        Style::default()
    };
    let marker = if selected {
        Span::styled(
            "▶ ",
            Style::default().fg(ACCENT).add_modifier(Modifier::BOLD),
        )
    } else {
        Span::raw("  ")
    };
    Line::from(vec![
        marker,
        Span::styled(fit(k.name(), name_w), name_style),
        Span::raw(" "),
        Span::styled(fit(&type_short(k), TYPE_W), type_style),
        if k.is_weak() {
            Span::styled("⚠ ", Style::default().fg(WARN))
        } else {
            Span::raw("  ")
        },
        agent,
        count,
    ])
}

fn list(f: &mut Frame, area: Rect, keys: &KeysState) {
    let block = theme::pane_block(" Keys ", true);
    let inner = block.inner(area);
    let visible = keys.visible();
    let mut lines = Vec::new();
    if keys.rows.is_empty() {
        lines.push(Line::from(Span::styled(
            "  No keys in ~/.ssh · g to generate one",
            Style::default().fg(DIM),
        )));
    } else if visible.is_empty() {
        lines.push(Line::from(Span::styled(
            "  No key matches",
            Style::default().fg(DIM),
        )));
    } else {
        let height = (inner.height as usize).max(1);
        let name_w = (inner.width as usize).saturating_sub(18).clamp(12, 36);
        let start = keys.idx.saturating_sub(height - 1);
        for (i, k) in visible.iter().enumerate().skip(start).take(height) {
            lines.push(row_line(keys, k, i == keys.idx, name_w));
        }
    }
    f.render_widget(Paragraph::new(lines).block(block), area);
}

fn details(f: &mut Frame, area: Rect, keys: &KeysState) {
    let Some(k) = keys.selected() else {
        let block = theme::pane_block("", false);
        f.render_widget(block, area);
        return;
    };
    let block = theme::pane_block(format!(" {} ", k.name()), false);
    let inner_w = block.inner(area).width as usize;
    let dim = Style::default().fg(DIM);
    let row = |label: &str, value: Span<'static>| {
        Line::from(vec![Span::styled(format!(" {label:<10}"), dim), value])
    };
    let dash = || Span::styled(if k.loading { "…" } else { "—" }, dim);
    let fp = k.fingerprint.as_ref();
    let mut lines = vec![
        row(
            "Type",
            match fp {
                Some(f) if k.is_weak() => Span::styled(
                    format!("{} {}  ⚠ weak", f.kind, f.bits),
                    Style::default().fg(WARN),
                ),
                Some(f) => Span::raw(format!("{} {}", f.kind, f.bits)),
                None => dash(),
            },
        ),
        row(
            "SHA256",
            match fp {
                Some(f) => Span::raw(fit(
                    f.hash.strip_prefix("SHA256:").unwrap_or(&f.hash),
                    inner_w.saturating_sub(11),
                )),
                None => dash(),
            },
        ),
        row(
            "Comment",
            match fp {
                Some(f) if !f.comment.is_empty() => Span::raw(f.comment.clone()),
                _ => dash(),
            },
        ),
        row(
            "Agent",
            match keys.agent_state(k) {
                Agent::Loaded => Span::styled("● loaded", Style::default().fg(OK)),
                Agent::NotLoaded => Span::raw("not loaded · s ssh-add"),
                Agent::Unknown => dash(),
                Agent::NoneRunning => Span::styled("no agent running", dim),
                Agent::Checking => Span::styled("…", dim),
            },
        ),
        row(
            "Used by",
            if k.hosts.is_empty() {
                Span::styled("no host", dim)
            } else {
                Span::raw(used_by(&k.hosts))
            },
        ),
        row("File", Span::styled(k.path.clone(), dim)),
    ];
    if !k.has_pub {
        lines.push(Line::from(""));
        lines.push(Line::from(Span::styled(
            " no .pub: type and fingerprint need the public key",
            dim,
        )));
    }
    if k.is_weak() {
        lines.push(Line::from(""));
        lines.push(Line::from(Span::styled(
            " ⚠ weak key: RSA under 2048 bit, DSA or ECDSA under 256 bit",
            Style::default().fg(WARN),
        )));
    }
    lines.push(Line::from(""));
    lines.push(Line::from(vec![
        Span::styled(" ⏎", Style::default().add_modifier(Modifier::BOLD)),
        Span::styled(" new host with this key", dim),
    ]));
    f.render_widget(Paragraph::new(lines).block(block), area);
}

pub fn render(f: &mut Frame, area: Rect, keys: &KeysState) {
    let panes = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(50), Constraint::Percentage(50)])
        .split(area);
    list(f, panes[0], keys);
    details(f, panes[1], keys);
    if let Some(g) = &keys.key_gen {
        render_key_gen_modal(f, area, g);
    }
}

fn render_key_gen_modal(f: &mut Frame, area: Rect, g: &KeyGen) {
    let type_text = format!("‹ {} ›", g.key_type.label());
    let fields = [
        (0usize, "File", g.file.as_str(), false, false, ""),
        (1, "Type", type_text.as_str(), false, true, ""),
        (
            2,
            "Comment",
            g.comment.as_str(),
            false,
            false,
            "optional, e.g. user@host",
        ),
        (
            3,
            "Pass",
            g.passphrase.as_str(),
            true,
            false,
            "empty = no passphrase",
        ),
    ];
    let mut body = Vec::new();
    for (i, label, raw, secret, is_selector, placeholder) in fields {
        let focused = g.focus == i && !g.confirm_overwrite;
        let label_style = if focused {
            Style::default().fg(ACCENT).add_modifier(Modifier::BOLD)
        } else {
            theme::dim()
        };
        let mut spans = vec![
            Span::styled(if focused { "▶ " } else { "  " }, label_style),
            Span::styled(format!("{label:<9}"), label_style),
        ];
        let shown = if secret {
            "•".repeat(raw.chars().count())
        } else {
            raw.to_string()
        };
        if is_selector {
            spans.push(Span::styled(
                shown,
                if focused {
                    Style::default().fg(ACCENT).add_modifier(Modifier::BOLD)
                } else {
                    Style::default()
                },
            ));
        } else if focused {
            let at = g.cursor().min(shown.chars().count());
            let byte = shown.char_indices().nth(at).map_or(shown.len(), |(b, _)| b);
            let (before, rest) = shown.split_at(byte);
            if !before.is_empty() {
                spans.push(Span::raw(before.to_string()));
            }
            let mut chars = rest.chars();
            match chars.next() {
                Some(c) => {
                    spans.push(Span::styled(
                        c.to_string(),
                        Style::default().add_modifier(Modifier::REVERSED),
                    ));
                    let tail: String = chars.collect();
                    if !tail.is_empty() {
                        spans.push(Span::raw(tail));
                    }
                }
                None => spans.push(Span::styled(theme::CURSOR, theme::cursor())),
            }
        } else if !shown.is_empty() {
            spans.push(Span::raw(shown));
        } else if !placeholder.is_empty() {
            spans.push(Span::styled(placeholder.to_string(), theme::dim()));
        }
        body.push(Line::from(spans));
    }
    if let Some(e) = &g.error {
        body.push(Line::raw(""));
        let style = if g.confirm_overwrite {
            Style::default().fg(WARN)
        } else {
            Style::default().fg(ERR)
        };
        body.push(Line::from(Span::styled(format!("⚠ {e}"), style)));
    }

    let hints = if g.confirm_overwrite {
        popup::hints(&[("y", "overwrite"), ("Esc/n", "cancel")])
    } else if g.focus == 1 {
        popup::hints(&[
            ("←→", "type"),
            ("⏎", "next"),
            ("Tab", "field"),
            ("Esc", "cancel"),
        ])
    } else {
        let enter = if g.focus < 3 { "next" } else { "generate" };
        popup::hints(&[
            ("⏎", enter),
            ("Tab", "field"),
            ("Ctrl+U", "clear"),
            ("Esc", "cancel"),
        ])
    };

    let inner_w = popup::rect(area, 64, 0).width.saturating_sub(4);
    let body_h = popup::wrapped_height(&body, inner_w);
    let r = popup::rect(area, 64, body_h + 2);
    f.render_widget(Clear, r);
    let block = theme::modal_block(Span::styled(" Generate SSH key ", theme::title()), ACCENT)
        .padding(Padding::horizontal(1));
    let inner = block.inner(r);
    f.render_widget(block, r);
    if inner.height == 0 {
        return;
    }
    let body_area = Rect {
        height: inner.height.saturating_sub(2),
        ..inner
    };
    let hint_area = Rect {
        y: inner.y + inner.height - 1,
        height: 1,
        ..inner
    };
    f.render_widget(
        Paragraph::new(body)
            .alignment(Alignment::Left)
            .wrap(Wrap { trim: false }),
        body_area,
    );
    f.render_widget(Paragraph::new(hints).alignment(Alignment::Left), hint_area);
}
