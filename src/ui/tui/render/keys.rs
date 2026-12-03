//! Keys screen (`K`): key list on the left, the selected key on the right.

use ratatui::Frame;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Paragraph};

use super::super::keys::{Agent, KeyRow, KeysState};
use super::super::theme::{ACCENT, DIM, OK, WARN};

const NAME_W: usize = 18;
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

fn row_line(keys: &KeysState, k: &KeyRow, selected: bool) -> Line<'static> {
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
    let mut line = Line::from(vec![
        Span::raw(if selected { "▶ " } else { "  " }),
        Span::raw(fit(k.name(), NAME_W)),
        Span::raw(" "),
        Span::styled(fit(&type_short(k), TYPE_W), type_style),
        if k.is_weak() {
            Span::styled("⚠ ", Style::default().fg(WARN))
        } else {
            Span::raw("  ")
        },
        agent,
        count,
    ]);
    if selected {
        line = line.style(Style::default().add_modifier(Modifier::REVERSED));
    }
    line
}

fn list(f: &mut Frame, area: Rect, keys: &KeysState) {
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(ACCENT))
        .title(" Keys ");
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
        let start = keys.idx.saturating_sub(height - 1);
        for (i, k) in visible.iter().enumerate().skip(start).take(height) {
            lines.push(row_line(keys, k, i == keys.idx));
        }
    }
    f.render_widget(Paragraph::new(lines).block(block), area);
}

fn details(f: &mut Frame, area: Rect, keys: &KeysState) {
    let Some(k) = keys.selected() else {
        let block = Block::default()
            .borders(Borders::ALL)
            .border_style(Style::default().fg(DIM));
        f.render_widget(block, area);
        return;
    };
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(DIM))
        .title(format!(" {} ", k.name()));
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
}
