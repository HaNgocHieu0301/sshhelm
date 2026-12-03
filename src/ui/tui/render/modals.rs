//! Popups over the main screen: delete confirm, edit tags, port forward, errors.
//! Sized to content; key hints stay on the last inner row on short terminals.

use ratatui::Frame;
use ratatui::layout::{Alignment, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Clear, Padding, Paragraph, Wrap};

use crate::domain::Server;

use super::super::input::port_forward::build_forward_args;
use super::super::ssh_error::SshErrorInfo;
use super::super::state::{PortForwardForm, ProdAction, ScreenMode};
use super::super::theme::{ACCENT, DIM, ERR, PROD, WARN};
use super::popup;

pub fn render(f: &mut Frame, area: Rect, mode: &ScreenMode) {
    match mode {
        ScreenMode::DeleteConfirm(srv) => delete_confirm(f, area, srv),
        ScreenMode::EditTags { server, input } => edit_tags(f, area, server, input),
        ScreenMode::PortForward(pf) => port_forward(f, area, pf),
        ScreenMode::ErrorModal(msg) => error(f, area, msg),
        ScreenMode::ConfirmProd { server, action } => confirm_prod(f, area, server, action),
        ScreenMode::Main
        | ScreenMode::Search
        | ScreenMode::ServerForm(_)
        | ScreenMode::Palette(_)
        | ScreenMode::Help(_)
        | ScreenMode::Keys(_) => {}
        ScreenMode::SshError(info) => ssh_error(f, area, info),
    }
}

/// Draws `body` then a blank row and `hints` on the last inner row.
fn show(
    f: &mut Frame,
    area: Rect,
    width: u16,
    block: Block,
    body: Vec<Line<'static>>,
    hints: Line<'static>,
    align: Alignment,
) {
    let inner_w = popup::rect(area, width, 0).width.saturating_sub(4);
    let body_h = popup::wrapped_height(&body, inner_w);
    let r = popup::rect(area, width, body_h + 2);
    f.render_widget(Clear, r);
    let block = block.padding(Padding::horizontal(1));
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
            .alignment(align)
            .wrap(Wrap { trim: false }),
        body_area,
    );
    f.render_widget(Paragraph::new(hints).alignment(align), hint_area);
}

fn title(text: String, style: Style) -> Span<'static> {
    Span::styled(format!(" {text} "), style.add_modifier(Modifier::BOLD))
}

/// `user@host:port` as shown in dialogs.
fn target(srv: &Server) -> String {
    let user = if srv.user.is_empty() {
        String::new()
    } else {
        format!("{}@", srv.user)
    };
    let port = if srv.port > 0 { srv.port } else { 22 };
    format!("{user}{}:{port}", srv.host)
}

fn delete_confirm(f: &mut Frame, area: Rect, srv: &Server) {
    let color = if srv.is_prod() { PROD } else { WARN };
    let mut body = Vec::new();
    if srv.is_prod() {
        body.push(Line::styled(
            "⚠ PRODUCTION HOST",
            Style::default().fg(PROD).add_modifier(Modifier::BOLD),
        ));
        body.push(Line::raw(""));
    }
    body.push(Line::raw(format!("Delete {}?", srv.alias)));
    body.push(Line::styled(target(srv), Style::default().fg(DIM)));
    body.push(Line::raw(""));
    body.push(Line::styled(
        "The config is backed up before the Host block is removed.",
        Style::default().fg(DIM),
    ));
    let block = Block::default()
        .borders(Borders::ALL)
        .title(title(
            format!("Delete {}", srv.alias),
            Style::default().fg(color),
        ))
        .title_alignment(Alignment::Center)
        .border_style(Style::default().fg(color));
    let hints = popup::hints(&[("d", "delete"), ("Esc", "cancel")]);
    show(f, area, 56, block, body, hints, Alignment::Center);
}

fn edit_tags(f: &mut Frame, area: Rect, server: &Server, input: &str) {
    let body = vec![
        Line::from(vec![
            Span::styled("Tags  ", Style::default().fg(DIM)),
            Span::raw(input.to_string()),
            Span::styled("▏", Style::default().fg(ACCENT)),
        ]),
        Line::styled(
            "comma-separated · `prod` asks before ssh / edit",
            Style::default().fg(DIM),
        ),
    ];
    let block = Block::default()
        .borders(Borders::ALL)
        .title(title(format!("Tags · {}", server.alias), Style::default()))
        .border_style(Style::default().fg(ACCENT));
    let hints = popup::hints(&[("⏎", "save"), ("Ctrl+U", "clear"), ("Esc", "cancel")]);
    show(f, area, 56, block, body, hints, Alignment::Left);
}

fn port_forward(f: &mut Frame, area: Rect, pf: &PortForwardForm) {
    let dynamic = pf.ft_idx == 2;
    let ft = ["Local", "Remote", "Dynamic"][pf.ft_idx];
    let md = ["Only forward", "Forward + SSH"][pf.mode_idx];
    let not_used = "not used for Dynamic";
    let rows: [(&str, String, bool); 6] = [
        ("Type", format!("‹ {ft} ›"), true),
        ("Port", pf.port.clone(), true),
        ("Host", pf.host.clone(), !dynamic),
        ("Host port", pf.host_port.clone(), !dynamic),
        ("Bind", pf.bind_addr.clone(), true),
        ("Mode", format!("‹ {md} ›"), true),
    ];
    let dim = Style::default().fg(DIM);
    let mut body = Vec::new();
    for (i, (label, value, enabled)) in rows.into_iter().enumerate() {
        let focused = pf.field_idx == i;
        let label_style = if focused {
            Style::default().fg(ACCENT).add_modifier(Modifier::BOLD)
        } else {
            dim
        };
        let mut spans = vec![
            Span::styled(if focused { "▶ " } else { "  " }, label_style),
            Span::styled(format!("{label:<10}"), label_style),
        ];
        if !enabled {
            spans.push(Span::styled(not_used, dim));
        } else if value.is_empty() && label == "Bind" {
            spans.push(Span::styled("optional", dim));
        } else {
            spans.push(Span::raw(value));
        }
        if focused && enabled && !matches!(label, "Type" | "Mode") {
            spans.push(Span::styled("▏", Style::default().fg(ACCENT)));
        }
        body.push(Line::from(spans));
    }
    body.push(Line::raw(""));
    let template = [
        "-L port:host:host_port",
        "-R port:host:host_port",
        "-D port",
    ][pf.ft_idx];
    body.push(match build_forward_args(pf) {
        Ok(args) => Line::from(vec![
            Span::styled("ssh ", dim),
            Span::raw(format!("{} {}", args.join(" "), pf.server.alias)),
        ]),
        Err(_) if pf.port.trim().is_empty() => {
            Line::styled(format!("ssh {template} {}", pf.server.alias), dim)
        }
        Err(e) => Line::styled(e, Style::default().fg(WARN)),
    });
    let block = Block::default()
        .borders(Borders::ALL)
        .title(title(
            format!("Port forward · {}", pf.server.alias),
            Style::default(),
        ))
        .border_style(Style::default().fg(ACCENT));
    let hints = popup::hints(&[
        ("⏎", "start"),
        ("↑↓", "field"),
        ("←→", "change"),
        ("Esc", "cancel"),
    ]);
    show(f, area, 60, block, body, hints, Alignment::Left);
}

fn confirm_prod(f: &mut Frame, area: Rect, srv: &Server, action: &ProdAction) {
    let bold_red = Style::default().fg(PROD).add_modifier(Modifier::BOLD);
    let body = vec![
        Line::styled("⚠ PRODUCTION HOST", bold_red),
        Line::raw(""),
        Line::raw(format!("{} {}?", action.verb(), srv.alias)),
        Line::styled(target(srv), Style::default().fg(DIM)),
    ];
    let block = Block::default()
        .borders(Borders::ALL)
        .title(title(
            format!("PROD · {}", srv.alias),
            Style::default().fg(PROD),
        ))
        .title_alignment(Alignment::Center)
        .border_style(Style::default().fg(PROD));
    // `n` cancels too, Enter is ignored (see input::modals::confirm_prod).
    let hints = popup::hints(&[("y", "continue"), ("Esc", "cancel")]);
    show(f, area, 56, block, body, hints, Alignment::Center);
}

fn error(f: &mut Frame, area: Rect, msg: &str) {
    let body = msg.lines().map(|l| Line::raw(l.to_string())).collect();
    let block = Block::default()
        .borders(Borders::ALL)
        .title(title("Error".into(), Style::default().fg(ERR)))
        .border_style(Style::default().fg(ERR));
    let hints = popup::hints(&[("⏎/Esc", "close")]);
    show(f, area, 60, block, body, hints, Alignment::Left);
}

/// Red "Can't connect to <alias>" popup after ssh exits with 255.
fn ssh_error(f: &mut Frame, area: Rect, info: &SshErrorInfo) {
    let dim = Style::default().fg(DIM);
    let mut body = vec![
        Line::styled(format!("ssh exited with code {}", info.code), dim),
        Line::raw(""),
    ];
    let shown = info.display_lines();
    if shown.is_empty() {
        body.push(Line::styled("(ssh printed no error)", dim));
    }
    for l in shown {
        body.push(Line::styled(l, Style::default().fg(ERR)));
    }
    let block = Block::default()
        .borders(Borders::ALL)
        .title(title(
            format!("Can't connect to {}", info.alias),
            Style::default().fg(ERR),
        ))
        .border_style(Style::default().fg(ERR));
    let hints = popup::hints(&[("r", "retry"), ("c", "copy"), ("⏎/Esc", "close")]);
    show(f, area, 76, block, body, hints, Alignment::Left);
}
