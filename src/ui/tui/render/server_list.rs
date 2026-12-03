//! Left pane: hosts grouped by tag or by file (`v`), Pinned first.

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, List, ListItem, Paragraph, Wrap};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

use crate::domain::{Server, is_prod_tag};
use crate::ui::tree::{Group, GroupKey, Row};

use crate::ui::server_form::ServerFormMode;

use super::super::ping::{self, PingStatus};
use super::super::state::{AppState, ScreenMode};
use super::super::theme::{ACCENT, DIM, ERR, OK, PROD, WARN};

pub fn render(f: &mut Frame, area: Rect, app: &mut AppState) {
    let form_open = matches!(app.mode, ScreenMode::ServerForm(_));
    let adding = matches!(
        &app.mode,
        ScreenMode::ServerForm(form) if form.mode == ServerFormMode::Add
    );
    let block = Block::default()
        .borders(Borders::ALL)
        .title(Line::from(vec![
            Span::styled(
                format!(" Servers · {} ", app.tree.mode.label()),
                Style::default().add_modifier(Modifier::BOLD),
            ),
            Span::raw("─ "),
            Span::styled("v", Style::default().fg(DIM)),
            Span::raw(" "),
        ]))
        .border_style(Style::default().fg(if form_open { DIM } else { ACCENT }));
    let block = match search_prompt(app) {
        Some(prompt) => block.title_bottom(prompt),
        None => block,
    };

    if app.tree.rows.is_empty() && !adding {
        let msg = if app.search_query.is_empty() {
            "No hosts yet · press a to add one".to_string()
        } else {
            format!(
                "No hosts match `{}` · Esc to clear search",
                app.search_query
            )
        };
        f.render_widget(
            Paragraph::new(format!(" {msg}"))
                .style(Style::default().fg(DIM))
                .wrap(Wrap { trim: false })
                .block(block),
            area,
        );
        return;
    }

    let terms = search_terms(&app.search_query);
    let cols = Columns::fit(
        area.width.saturating_sub(2) as usize,
        app.tree.rows.iter().filter_map(|row| match *row {
            Row::Host { server, .. } => Some(&app.servers[server]),
            Row::Group(_) => None,
        }),
    );
    let mut items: Vec<ListItem> = app
        .tree
        .rows
        .iter()
        .map(|row| match *row {
            Row::Group(g) => {
                let group = &app.tree.groups[g];
                let counts = app
                    .pings
                    .counts(group.hosts.iter().map(|&i| app.servers[i].alias.as_str()));
                group_item(group, app.tree.is_expanded(g), counts)
            }
            Row::Host { server, .. } => {
                let s = &app.servers[server];
                let ping = ping_cell(s, app.pings.get(&s.alias));
                host_item(s, app.service.is_forwarding(&s.alias), &terms, ping, &cols)
            }
        })
        .collect();

    let saved = app.list_state.selected();
    if adding {
        items.push(ListItem::new(Span::styled(
            "   + (new host)",
            Style::default().fg(ACCENT),
        )));
        app.list_state.select(Some(items.len().saturating_sub(1)));
    }

    let list = List::new(items)
        .block(block)
        .highlight_style(Style::default().add_modifier(Modifier::REVERSED));
    f.render_stateful_widget(list, area, &mut app.list_state);
    if adding {
        app.list_state.select(saved);
    }
}

/// `/ query▏` on the tree's bottom border while typing, `/ query · Esc clear` once kept.
fn search_prompt(app: &AppState) -> Option<Line<'static>> {
    let typing = matches!(app.mode, ScreenMode::Search);
    if !typing && app.search_query.is_empty() {
        return None;
    }
    let mut spans = vec![
        Span::raw(" "),
        Span::styled(
            "/ ",
            Style::default().fg(ACCENT).add_modifier(Modifier::BOLD),
        ),
    ];
    if typing {
        spans.push(Span::raw(app.search_query.clone()));
        spans.push(Span::styled("▏", Style::default().fg(ACCENT)));
    } else {
        spans.push(Span::styled(
            app.search_query.clone(),
            Style::default().fg(WARN),
        ));
        spans.push(Span::styled(" · Esc clear", Style::default().fg(DIM)));
    }
    spans.push(Span::raw(" "));
    Some(Line::from(spans))
}

/// Search terms to mark in aliases (`tag:` terms match tags, nothing to mark).
fn search_terms(query: &str) -> Vec<String> {
    crate::ssh_config_file::crud::query_terms(query)
        .into_iter()
        .filter(|t| !t.starts_with("tag:"))
        .collect()
}

fn group_item(g: &Group, expanded: bool, (online, down): (usize, usize)) -> ListItem<'static> {
    let arrow = if expanded { "▾" } else { "▸" };
    let prod = matches!(&g.key, GroupKey::Tag(t) if is_prod_tag(t));
    let style = if prod {
        Style::default().fg(PROD).add_modifier(Modifier::BOLD)
    } else {
        Style::default().add_modifier(Modifier::BOLD)
    };
    let mut spans = vec![Span::styled(format!(" {arrow} {}", g.label), style)];
    if g.read_only {
        spans.push(Span::raw(" 🔒"));
    }
    if g.error.is_some() {
        spans.push(Span::styled(" ⚠", Style::default().fg(PROD)));
    }
    if g.key != GroupKey::Pinned {
        spans.push(Span::styled(
            format!(" ({})", g.hosts.len()),
            Style::default().fg(DIM),
        ));
    }
    if online > 0 {
        spans.push(Span::styled(
            format!("  ●{online}"),
            Style::default().fg(OK),
        ));
    }
    if down > 0 {
        spans.push(Span::styled(format!("  ○{down}"), Style::default().fg(ERR)));
    }
    ListItem::new(Line::from(spans))
}

/// Dot before the alias and text after the host: `● 18ms`, `○ down`, `…`,
/// `◦ via jump` (behind a jump host and not pinged yet).
pub struct PingCell {
    pub dot: &'static str,
    pub text: String,
    pub color: Color,
}

pub fn ping_cell(s: &Server, status: Option<&PingStatus>) -> PingCell {
    match status {
        Some(PingStatus::Up(d)) => PingCell {
            dot: "●",
            text: ping::format_latency(*d),
            color: if *d >= ping::SLOW { WARN } else { OK },
        },
        Some(PingStatus::Down(_)) => PingCell {
            dot: "○",
            text: "down".into(),
            color: ERR,
        },
        None if ping::skipped_by_sweep(s) => PingCell {
            dot: "◦",
            text: "via jump".into(),
            color: DIM,
        },
        Some(PingStatus::Pending) | None => PingCell {
            dot: "…",
            text: String::new(),
            color: DIM,
        },
    }
}

/// Widths of the host row: `   ● alias  host  status Ⓕ`, fitted to the pane.
/// The ping status is kept first, the host column is dropped when it no longer fits.
pub struct Columns {
    pub alias: usize,
    pub host: usize,
}

const PREFIX_W: usize = 5;
const STATUS_W: usize = 8;
const FORWARD_W: usize = 2;
const MIN_HOST_W: usize = 8;

impl Columns {
    pub fn fit<'a>(inner_w: usize, servers: impl Iterator<Item = &'a Server>) -> Self {
        let (mut max_alias, mut max_host) = (0, 0);
        for s in servers {
            max_alias = max_alias.max(s.alias.width());
            max_host = max_host.max(s.host.width());
        }
        let room = inner_w.saturating_sub(PREFIX_W + 1 + STATUS_W + FORWARD_W);
        let alias = max_alias.clamp(1, room.max(1));
        let host_room = room.saturating_sub(alias + 2);
        if host_room >= MIN_HOST_W.min(max_host) && max_host > 0 {
            return Self {
                alias,
                host: host_room.min(max_host),
            };
        }
        let shrunk = (room * 3 / 5).max(10).min(alias);
        let host_room = room.saturating_sub(shrunk + 2);
        if host_room >= MIN_HOST_W && max_host > 0 {
            Self {
                alias: shrunk,
                host: host_room.min(max_host),
            }
        } else {
            Self { alias, host: 0 }
        }
    }
}

/// `text` cut to `w` columns with `…`, then padded to exactly `w`.
fn fit(text: &str, w: usize) -> String {
    let mut out = String::new();
    if text.width() <= w {
        out.push_str(text);
    } else {
        let mut used = 0;
        for c in text.chars() {
            let cw = c.width().unwrap_or(0);
            if used + cw + 1 > w {
                break;
            }
            out.push(c);
            used += cw;
        }
        out.push('…');
    }
    let pad = w.saturating_sub(out.width());
    out.push_str(&" ".repeat(pad));
    out
}

fn host_item(
    s: &Server,
    forwarding: bool,
    terms: &[String],
    ping: PingCell,
    cols: &Columns,
) -> ListItem<'static> {
    let prod = s.is_prod();
    let alias_style = if prod {
        Style::default().fg(PROD)
    } else {
        Style::default()
    };
    let mut spans = vec![
        Span::raw("   "),
        Span::styled(ping.dot, Style::default().fg(ping.color)),
        Span::raw(" "),
    ];
    let alias = fit(&s.alias, cols.alias);
    if alias.trim_end() == s.alias {
        spans.extend(highlight(&alias, terms, alias_style));
    } else {
        spans.push(Span::styled(alias, alias_style));
    }
    if cols.host > 0 {
        spans.push(Span::raw("  "));
        spans.push(Span::styled(
            fit(&s.host, cols.host),
            Style::default().fg(DIM),
        ));
    }
    spans.push(Span::styled(
        format!(" {:>STATUS_W$}", ping.text),
        Style::default().fg(ping.color),
    ));
    if forwarding {
        spans.push(Span::styled(" Ⓕ", Style::default().fg(OK)));
    }
    ListItem::new(Line::from(spans))
}

/// Marks in `text` each term's first substring match, or its letters in
/// order when it only matches fuzzily (same rules as the search).
fn highlight(text: &str, terms: &[String], base: Style) -> Vec<Span<'static>> {
    let chars: Vec<char> = text.chars().collect();
    let lower: String = chars
        .iter()
        .map(|c| c.to_lowercase().next().unwrap_or(*c))
        .collect();
    let mut marked = vec![false; chars.len()];
    for t in terms {
        let tl = t.chars().count();
        if let Some(b) = lower.find(t.as_str()) {
            let start = lower[..b].chars().count();
            marked[start..(start + tl).min(chars.len())].fill(true);
        } else if let Some(pos) = crate::ssh_config_file::crud::subsequence(&lower, t) {
            for i in pos {
                marked[i] = true;
            }
        }
    }
    let hit = base.fg(WARN).add_modifier(Modifier::BOLD);
    let mut spans = Vec::new();
    let mut run = String::new();
    let mut run_marked = false;
    for (c, m) in chars.into_iter().zip(marked) {
        if m != run_marked && !run.is_empty() {
            spans.push(Span::styled(
                std::mem::take(&mut run),
                if run_marked { hit } else { base },
            ));
        }
        run_marked = m;
        run.push(c);
    }
    if !run.is_empty() {
        spans.push(Span::styled(run, if run_marked { hit } else { base }));
    }
    spans
}
