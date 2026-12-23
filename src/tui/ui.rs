//! Rendering: header, transcript, input box, status bar, approval modal.

use super::app::App;
use crate::config::ApprovalMode;
use crate::markdown;
use ratatui::backend::CrosstermBackend;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Paragraph, Wrap};
use ratatui::Terminal;
use std::io;

const SPINNER: [&str; 4] = ["|", "/", "-", "\\"];

pub fn draw(
    app: &mut App,
    terminal: &mut Terminal<CrosstermBackend<io::Stdout>>,
) -> crate::errors::Result<()> {
    let size = terminal.size()?;
    let area = Rect::new(0, 0, size.width, size.height);
    if size.width < 20 || size.height < 5 {
        // Minimum-size fallback: just show a message.
        terminal.draw(|f| {
            let msg = Paragraph::new("terminal too small — resize to at least 20x5")
                .style(Style::default().fg(Color::Yellow));
            f.render_widget(msg, f.area());
        })?;
        return Ok(());
    }

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1),                 // header
            Constraint::Min(3),                    // transcript
            Constraint::Length(input_height(app)), // input + completion
            Constraint::Length(1),                 // status bar
        ])
        .split(area);

    draw_header(app, terminal, chunks[0])?;
    draw_transcript(app, terminal, chunks[1])?;
    draw_input(app, terminal, chunks[2])?;
    draw_status(app, terminal, chunks[3])?;

    if app.pending_approval.is_some() {
        draw_approval_modal(app, terminal, area)?;
    }
    Ok(())
}

fn input_height(app: &App) -> u16 {
    let lines = app.input.lines().count() as u16 + 1;
    let completion = if app.show_completion {
        app.completion.len().min(6) as u16 + 1
    } else {
        0
    };
    (lines + 2 + completion).clamp(3, 10)
}

fn draw_header(
    app: &App,
    terminal: &mut Terminal<CrosstermBackend<io::Stdout>>,
    area: Rect,
) -> crate::errors::Result<()> {
    let model = app
        .engine
        .as_ref()
        .map(|e| format!("{} ({})", e.model_name, e.model_id))
        .unwrap_or_else(|| "no model".into());
    let mode = match app.config.approval_mode {
        ApprovalMode::Ask => "ask",
        ApprovalMode::Auto => "auto",
        ApprovalMode::Bypass => "bypass",
    };
    let web = if app
        .engine
        .as_ref()
        .map(|e| e.tool_ctx_has_firecrawl())
        .unwrap_or(false)
    {
        "web:on"
    } else {
        "web:off"
    };
    let left = format!(" chimpchat  {model}  [{mode}]  {web}");
    let right = app
        .usage
        .map(|(i, o)| format!("tokens: {i}+{o}   "))
        .unwrap_or_default();
    let width = area.width as usize;
    let mut text = left;
    if text.len() < width.saturating_sub(right.len()) {
        text.push_str(&" ".repeat(width - text.len() - right.len()));
        text.push_str(&right);
    }
    terminal.draw(|f| {
        let p = Paragraph::new(text)
            .style(Style::default().bg(Color::Rgb(20, 20, 30)).fg(Color::White));
        f.render_widget(p, area);
    })?;
    Ok(())
}

fn entry_lines(app: &App, idx: usize) -> Vec<Line<'static>> {
    let entry = &app.entries[idx];
    if let Some(cached) = &entry.cached_lines {
        return cached.clone();
    }
    let width = 100usize; // wrapped later by Paragraph
    let lines = match entry.kind {
        super::app::EntryKind::User => vec![Line::from(vec![
            Span::styled("you > ", app.theme.user.add_modifier(Modifier::BOLD)),
            Span::styled(entry.text.clone(), app.theme.user),
        ])],
        super::app::EntryKind::Assistant => {
            markdown::render_markdown(&entry.text, app.theme.assistant, &app.theme, width)
        }
        super::app::EntryKind::Tool => {
            let style = match entry.tool_ok {
                Some(true) => app.theme.status_ok,
                Some(false) => app.theme.status_err,
                None => app.theme.tool,
            };
            entry
                .text
                .lines()
                .map(|l| Line::from(Span::styled(format!("  {l}"), style)))
                .collect()
        }
        super::app::EntryKind::System => entry
            .text
            .lines()
            .map(|l| Line::from(Span::styled(format!("  {l}"), app.theme.system)))
            .collect(),
        super::app::EntryKind::Error => entry
            .text
            .lines()
            .map(|l| Line::from(Span::styled(format!("  ! {l}"), app.theme.error)))
            .collect(),
    };
    // Cache requires mutating entry — done by caller via cache_entry().
    lines
}

fn draw_transcript(
    app: &mut App,
    terminal: &mut Terminal<CrosstermBackend<io::Stdout>>,
    area: Rect,
) -> crate::errors::Result<()> {
    // Build all lines (with caching).
    let mut all: Vec<Line<'static>> = Vec::new();
    for i in 0..app.entries.len() {
        // Ensure cache populated.
        if app.entries[i].cached_lines.is_none() {
            let lines = entry_lines(app, i);
            app.entries[i].cached_lines = Some(lines.clone());
        }
        if let Some(c) = &app.entries[i].cached_lines {
            all.extend(c.iter().cloned());
        }
        all.push(Line::from(""));
    }
    let total = all.len() as u16;
    app.max_scroll = total.saturating_sub(area.height);
    app.scroll = app.scroll.min(app.max_scroll);
    // Auto-scroll to bottom when near bottom.
    if app.scroll == 0 {
        // already at bottom
    }

    let scroll =
        ratatui::widgets::ScrollbarState::new(total as usize).position(app.scroll as usize);

    terminal.draw(|f| {
        let p = Paragraph::new(all)
            .scroll((app.scroll, 0))
            .wrap(Wrap { trim: false });
        f.render_widget(p, area);
        let scrollbar =
            ratatui::widgets::Scrollbar::new(ratatui::widgets::ScrollbarOrientation::VerticalRight)
                .begin_symbol(None)
                .end_symbol(None)
                .track_symbol(None)
                .thumb_symbol("█")
                .style(Style::default().fg(Color::DarkGray));
        f.render_stateful_widget(scrollbar, area, &mut scroll.clone());
    })?;
    Ok(())
}

fn draw_input(
    app: &App,
    terminal: &mut Terminal<CrosstermBackend<io::Stdout>>,
    area: Rect,
) -> crate::errors::Result<()> {
    let mut lines: Vec<Line<'static>> = Vec::new();
    // Completion popup above input.
    if app.show_completion && !app.completion.is_empty() {
        for (i, c) in app.completion.iter().take(6).enumerate() {
            let style = if i == app.completion_sel {
                Style::default().bg(Color::DarkGray).fg(Color::White)
            } else {
                Style::default().fg(Color::Gray)
            };
            lines.push(Line::from(Span::styled(format!("  {c}"), style)));
        }
    }
    // Input box with prompt.
    let input_text = if app.input.is_empty() {
        "".to_string()
    } else {
        app.input.clone()
    };
    let prompt = if app.running {
        format!("{} ", SPINNER[app.spinner_frame])
    } else {
        "> ".to_string()
    };
    let mut input_lines: Vec<Line<'static>> = Vec::new();
    for (i, l) in input_text.lines().enumerate() {
        if i == 0 {
            input_lines.push(Line::from(vec![
                Span::styled(prompt.clone(), app.theme.prompt),
                Span::styled(l.to_string(), Style::default().fg(Color::White)),
            ]));
        } else {
            input_lines.push(Line::from(vec![
                Span::styled("  ".to_string(), app.theme.prompt),
                Span::styled(l.to_string(), Style::default().fg(Color::White)),
            ]));
        }
    }
    if input_lines.is_empty() {
        input_lines.push(Line::from(vec![
            Span::styled(prompt, app.theme.prompt),
            Span::styled("", Style::default()),
        ]));
    }
    // Cursor line highlight is implicit; block border shows focus.
    lines.extend(input_lines);

    terminal.draw(|f| {
        let block = Block::default()
            .borders(Borders::TOP)
            .border_style(Style::default().fg(Color::DarkGray));
        let p = Paragraph::new(lines).block(block);
        f.render_widget(p, area);
    })?;
    Ok(())
}

fn draw_status(
    app: &App,
    terminal: &mut Terminal<CrosstermBackend<io::Stdout>>,
    area: Rect,
) -> crate::errors::Result<()> {
    let mut parts: Vec<Span<'static>> = Vec::new();
    if !app.refs.is_empty() {
        parts.push(Span::styled(
            format!(" refs:{}", app.refs.len()),
            Style::default().fg(Color::Yellow),
        ));
    }
    if !app.status_msg.is_empty() {
        parts.push(Span::styled(
            format!(" {}", app.status_msg),
            Style::default().fg(Color::DarkGray),
        ));
    }
    parts.push(Span::styled(
        "  /help for commands",
        Style::default().fg(Color::DarkGray),
    ));
    terminal.draw(|f| {
        let p = Paragraph::new(Line::from(parts));
        f.render_widget(p, area);
    })?;
    Ok(())
}

fn draw_approval_modal(
    app: &App,
    terminal: &mut Terminal<CrosstermBackend<io::Stdout>>,
    size: Rect,
) -> crate::errors::Result<()> {
    let Some(req) = &app.pending_approval else {
        return Ok(());
    };
    let w = size.width.min(70);
    let h = 12u16.min(size.height);
    let x = (size.width.saturating_sub(w)) / 2;
    let y = (size.height.saturating_sub(h)) / 2;
    let area = Rect::new(x, y, w, h);

    let desc = &req.verdict.description;
    let class = format!("{:?}", req.verdict.class);
    let text = vec![
        Line::from(Span::styled(
            " APPROVAL REQUIRED",
            Style::default()
                .fg(Color::Yellow)
                .add_modifier(Modifier::BOLD),
        )),
        Line::from(""),
        Line::from(format!("  operation: {class}")),
        Line::from(format!("  {desc}")),
        Line::from(""),
        Line::from(Span::styled(
            "  [y] allow once   [a] allow   [n] deny   [Esc] deny",
            Style::default().fg(Color::Gray),
        )),
    ];
    terminal.draw(|f| {
        let block = Block::default()
            .title(" chimpchat ")
            .borders(Borders::ALL)
            .border_style(Style::default().fg(Color::Yellow))
            .style(Style::default().bg(Color::Rgb(25, 25, 35)));
        let p = Paragraph::new(text).block(block).wrap(Wrap { trim: false });
        f.render_widget(p, area);
    })?;
    Ok(())
}
