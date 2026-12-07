//! Right pane: details of the selected host, or a summary of the selected group.

use std::path::Path;

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Wrap};

use crate::domain::{Server, is_prod_tag};
use crate::ui::tree::{Group, GroupKey};
use crate::ui::utils::humanize_duration;

use super::super::ping::{self, PingStatus};
use super::super::state::AppState;
use super::super::theme::{self, ACCENT, DIM, ERR, OK, PROD, WARN};

const LABEL_W: usize = 10;

pub fn render(f: &mut Frame, area: Rect, app: &AppState) {
    let block = |title: String| {
        theme::pane_block(
            Span::styled(format!(" {title} "), theme::title()),
            false,
        )
    };

    if let Some(s) = app.selected_server() {
        let forwarding = app.service.is_forwarding(&s.alias);
        f.render_widget(
            Paragraph::new(wrap_hanging(
                host_lines(&s, forwarding, app.home.as_deref(), app.pings.get(&s.alias)),
                area.width.saturating_sub(2) as usize,
            ))
            .block(block(s.alias.clone()))
            .wrap(Wrap { trim: false }),
            area,
        );
    } else if let Some(g) = app.selected_group() {
        f.render_widget(
            Paragraph::new(group_lines(
                g,
                app.home.as_deref(),
                app.pings
                    .counts(g.hosts.iter().map(|&i| app.servers[i].alias.as_str())),
            ))
            .block(block(g.label.clone()))
            .wrap(Wrap { trim: false }),
            area,
        );
    } else {
        f.render_widget(
            Paragraph::new(" Nothing selected")
                .style(Style::default().fg(DIM))
                .block(block("Details".to_string())),
            area,
        );
    }
}

fn dim() -> Style {
    Style::default().fg(DIM)
}

fn row(label: &str, value: Vec<Span<'static>>) -> Line<'static> {
    let mut spans = vec![Span::styled(format!(" {label:<LABEL_W$}"), dim())];
    spans.extend(value);
    Line::from(spans)
}

fn text(s: impl Into<String>) -> Vec<Span<'static>> {
    vec![Span::raw(s.into())]
}

fn format_target(s: &Server) -> String {
    if s.host.is_empty() {
        return "-".into();
    }
    let user = if s.user.is_empty() {
        String::new()
    } else {
        format!("{}@", s.user)
    };
    let port = if s.port > 0 && s.port != 22 {
        format!(":{}", s.port)
    } else {
        String::new()
    };
    format!("{user}{}{port}", s.host)
}

pub fn host_lines(
    s: &Server,
    forwarding: bool,
    home: Option<&Path>,
    ping: Option<&PingStatus>,
) -> Vec<Line<'static>> {
    let target_color = if s.is_prod() { PROD } else { ACCENT };
    let mut lines = vec![
        Line::from(Span::styled(
            format!(" {}", format_target(s)),
            Style::default()
                .fg(target_color)
                .add_modifier(Modifier::BOLD),
        )),
        row("Ping", ping_spans(s, ping)),
    ];

    if !s.identity_files.is_empty() {
        lines.push(row("Key", text(s.identity_files.join(", "))));
    }
    if !s.proxy_jump.is_empty() {
        lines.push(row("Jump", text(s.proxy_jump.clone())));
    }

    if !s.tags.is_empty() {
        let tags: Vec<Span> = s
            .tags
            .iter()
            .flat_map(|t| {
                let style = if is_prod_tag(t) {
                    Style::default().fg(PROD)
                } else {
                    Style::default().fg(ACCENT)
                };
                [Span::styled(format!("[{t}]"), style), Span::raw(" ")]
            })
            .collect();
        lines.push(row("Tags", tags));
    }

    let mut fwd: Vec<String> = Vec::new();
    fwd.extend(s.local_forward.iter().map(|f| format!("L {f}")));
    fwd.extend(s.remote_forward.iter().map(|f| format!("R {f}")));
    fwd.extend(s.dynamic_forward.iter().map(|f| format!("D {f}")));
    if !fwd.is_empty() || forwarding {
        let mut v = text(fwd.join(", "));
        if forwarding {
            let sep = if fwd.is_empty() { "" } else { " " };
            v.push(Span::styled(
                format!("{sep}{} active", theme::BADGE_FWD),
                theme::badge_fwd(),
            ));
        }
        lines.push(row("Forwards", v));
    }

    let source = s.source.label(home);
    let has_meta = !source.is_empty() || s.last_seen.is_some() || s.pinned_at.is_some();
    if has_meta {
        lines.push(Line::from(""));
        if !source.is_empty() {
            lines.push(Line::from(Span::styled(
                format!(" {:<LABEL_W$}{source}", "Source"),
                dim(),
            )));
        }
        if s.last_seen.is_some() {
            let times = if s.ssh_count == 1 { "time" } else { "times" };
            let last = format!(
                "{} · {} {times}",
                humanize_duration(s.last_seen),
                s.ssh_count
            );
            lines.push(row("Last SSH", text(last)));
        }
        if s.pinned_at.is_some() {
            lines.push(row("Pinned", text("★ yes")));
        }
    }

    if s.is_prod() || s.source.read_only {
        lines.push(Line::from(""));
    }
    if s.is_prod() {
        lines.push(Line::from(Span::styled(
            " ⚠ PROD host · asks before ssh / edit",
            Style::default().fg(PROD).add_modifier(Modifier::BOLD),
        )));
    }
    if s.source.read_only {
        lines.push(Line::from(Span::styled(
            format!(" {} Read-only file · o: open in editor", theme::BADGE_RO),
            theme::badge_ro(),
        )));
    }

    let adv: Vec<(&str, String)> = vec![
        ("ProxyCommand", s.proxy_command.clone()),
        ("RemoteCommand", s.remote_command.clone()),
        ("ForwardAgent", s.forward_agent.clone()),
        ("ControlMaster", s.control_master.clone()),
        ("StrictHostKeyChecking", s.strict_host_key_checking.clone()),
        ("LogLevel", s.log_level.clone()),
    ];
    let non_empty: Vec<_> = adv.into_iter().filter(|(_, v)| !v.is_empty()).collect();
    if !non_empty.is_empty() {
        lines.push(Line::from(""));
        for (k, v) in non_empty {
            lines.push(Line::from(vec![
                Span::styled(format!(" {k} "), dim()),
                Span::raw(v),
            ]));
        }
    }
    lines
}

/// A few words for common connect errors; anything else is kept as is.
pub fn short_reason(reason: &str) -> String {
    let r = reason.to_lowercase();
    let known = [
        ("refused", "connection refused"),
        ("timed out", "timeout"),
        ("timeout", "timeout"),
        ("lookup", "name not resolved"),
        ("not known", "name not resolved"),
        ("unreachable", "unreachable"),
    ];
    known
        .iter()
        .find(|(needle, _)| r.contains(needle))
        .map(|(_, short)| short.to_string())
        .unwrap_or_else(|| reason.to_string())
}

/// Wraps lines wider than `width`; continuation rows start under the value column.
fn wrap_hanging(lines: Vec<Line<'static>>, width: usize) -> Vec<Line<'static>> {
    use unicode_width::UnicodeWidthChar;
    let indent = LABEL_W + 1;
    if width <= indent + 4 {
        return lines;
    }
    let mut out = Vec::new();
    for line in lines {
        if line.width() <= width {
            out.push(line);
            continue;
        }
        let mut row: Vec<Span<'static>> = Vec::new();
        let mut used = 0;
        for span in line.spans {
            let mut buf = String::new();
            for c in span.content.chars() {
                let cw = c.width().unwrap_or(0);
                if used + cw > width {
                    if !buf.is_empty() {
                        row.push(Span::styled(std::mem::take(&mut buf), span.style));
                    }
                    out.push(Line::from(std::mem::take(&mut row)));
                    row.push(Span::raw(" ".repeat(indent)));
                    used = indent;
                }
                buf.push(c);
                used += cw;
            }
            if !buf.is_empty() {
                row.push(Span::styled(buf, span.style));
            }
        }
        out.push(Line::from(row));
    }
    out
}

fn ping_spans(s: &Server, ping: Option<&PingStatus>) -> Vec<Span<'static>> {
    let hint = Span::styled(" · g ping", dim());
    match ping {
        Some(PingStatus::Up(d)) => {
            let color = if *d >= ping::SLOW { WARN } else { OK };
            vec![Span::styled(
                format!("● up · {}", ping::format_latency(*d)),
                Style::default().fg(color),
            )]
        }
        Some(PingStatus::Down(reason)) => {
            let mut v = vec![Span::styled("○ down", Style::default().fg(ERR))];
            if !reason.is_empty() {
                v.push(Span::styled(format!(" · {}", short_reason(reason)), dim()));
            }
            v
        }
        Some(PingStatus::Pending) => vec![Span::styled("… checking", dim())],
        None if ping::skipped_by_sweep(s) => {
            vec![Span::styled("◦ via jump", dim()), hint]
        }
        None => vec![Span::styled("… not checked", dim()), hint],
    }
}

/// `(online, down)` comes from the last ping results of the group's hosts.
pub fn group_lines(
    g: &Group,
    home: Option<&Path>,
    (online, down): (usize, usize),
) -> Vec<Line<'static>> {
    let mut lines = vec![
        row("Hosts", text(g.hosts.len().to_string())),
        row(
            "Ping",
            vec![
                Span::styled(format!("● {online} online"), Style::default().fg(OK)),
                Span::styled("  ·  ", dim()),
                Span::styled(
                    format!("○ {down} down"),
                    Style::default().fg(if down > 0 { ERR } else { DIM }),
                ),
            ],
        ),
    ];
    match &g.key {
        GroupKey::Pinned => lines.push(row("Group", text("pinned hosts (p to pin/unpin)"))),
        GroupKey::Tag(t) => lines.push(row("Tag", text(t.clone()))),
        GroupKey::Untagged => lines.push(row("Group", text("hosts without tags (t to tag)"))),
        GroupKey::File(path) => {
            let shown = match home.and_then(|h| path.strip_prefix(h).ok()) {
                Some(rel) => format!("~/{}", rel.display()),
                None => path.display().to_string(),
            };
            lines.push(row("File", text(shown)));
            if g.read_only {
                lines.push(Line::from(Span::styled(
                    format!(" {} Read-only · hosts here open with o", theme::BADGE_RO),
                    theme::badge_ro(),
                )));
            }
        }
    }
    if let Some(err) = &g.error {
        lines.push(Line::from(Span::styled(
            format!(" ⚠ {err}"),
            Style::default().fg(PROD),
        )));
    }
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        " ⏎/Space fold · → open · ← close",
        dim(),
    )));
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_values_wrap_under_the_value_column() {
        let lines = vec![row("Host", text("ec2-54-123-45-67.compute.amazonaws.com"))];
        let out: Vec<String> = wrap_hanging(lines, 30)
            .iter()
            .map(|l| l.spans.iter().map(|s| s.content.as_ref()).collect())
            .collect();
        assert_eq!(out[0], " Host      ec2-54-123-45-67.co");
        assert!(out[1].starts_with("           mpute"), "{out:?}");
        assert!(out.iter().all(|l| l.chars().count() <= 30));
    }

    #[test]
    fn common_connect_errors_are_shortened() {
        assert_eq!(
            short_reason("Connection refused (os error 61)"),
            "connection refused"
        );
        assert_eq!(
            short_reason("failed to lookup address information: nodename nor servname"),
            "name not resolved"
        );
        assert_eq!(short_reason("odd error"), "odd error");
    }
}
