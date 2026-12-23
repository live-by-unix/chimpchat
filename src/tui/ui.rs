//! Rendering: header, transcript, input box, status bar, approval modal.

use super::app::App;
use crate::config::ApprovalMode;
use crate::markdown;
use ratatui::backend::CrosstermBackend;
use ratatui::layout::{Constraint, Direction, Layout, Position, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Paragraph, Wrap};
use ratatui::{Frame, Terminal};
use std::io;
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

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

    terminal.draw(|f| {
        draw_header(app, f, chunks[0]);
        draw_transcript(app, f, chunks[1]);
        draw_input(app, f, chunks[2]);
        draw_status(app, f, chunks[3]);

        if app.pending_approval.is_some() {
            draw_approval_modal(app, f, area);
        }
        draw_model_picker(app, f, area);
    })?;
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

fn truncate_width(s: &str, width: usize) -> String {
    if UnicodeWidthStr::width(s) <= width {
        return s.to_string();
    }
    let mut out = String::new();
    let mut used = 0usize;
    for ch in s.chars() {
        let w = UnicodeWidthChar::width(ch).unwrap_or(0);
        if used + w > width {
            break;
        }
        out.push(ch);
        used += w;
    }
    out
}

fn input_cursor_position(app: &App, area: Rect) -> Option<Position> {
    if area.width < 3 || area.height < 2 {
        return None;
    }

    let inner_y = area.y + 1;
    let inner_height = area.height - 1;
    let completion_rows = if app.show_completion {
        app.completion.len().min(6) as u16
    } else {
        0
    };

    let mut input_row = 0u16;
    let mut remaining = app.input_cursor;
    let mut cursor_col = 2u16;
    for line in app.input.split('\n') {
        if remaining <= line.len() {
            let before_cursor = line.get(..remaining).unwrap_or(line);
            let width =
                unicode_width::UnicodeWidthStr::width(before_cursor).min(u16::MAX as usize) as u16;
            cursor_col = 2u16.saturating_add(width);
            break;
        }
        remaining -= line.len() + 1;
        input_row = input_row.saturating_add(1);
    }

    let row = completion_rows.saturating_add(input_row);
    if row >= inner_height {
        return None;
    }

    let max_x = area.x + area.width - 1;
    let x = area.x.saturating_add(cursor_col).min(max_x);
    Some(Position::new(x, inner_y.saturating_add(row)))
}

fn draw_header(app: &App, f: &mut Frame, area: Rect) {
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
    let p = Paragraph::new(text).style(app.theme.chrome_style());
    f.render_widget(p, area);
}

fn entry_lines(app: &App, idx: usize) -> Vec<Line<'static>> {
    let entry = &app.entries[idx];
    if let Some(cached) = &entry.cached_lines {
        return cached.clone();
    }
    let width = 100usize; // wrapped later by Paragraph
    let lines = match entry.kind {
        super::app::EntryKind::User => vec![Line::from(vec![
            Span::styled("❯ ", app.theme.user.add_modifier(Modifier::BOLD)),
            Span::styled(entry.text.clone(), app.theme.user),
        ])],
        super::app::EntryKind::Assistant => {
            markdown::render_markdown(&entry.text, app.theme.assistant, &app.theme, width)
        }
        super::app::EntryKind::Tool => {
            if entry.tool_name.is_none() && !entry.text.is_empty() {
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
            } else {
                let name = entry.tool_name.clone().unwrap_or_default();
                let args = entry.tool_args.clone().unwrap_or_default();
                let mut spans = vec![
                    Span::styled(
                        format!("⏺ {name}"),
                        app.theme.tool.add_modifier(Modifier::BOLD),
                    ),
                    Span::styled(
                        if args.is_empty() {
                            String::new()
                        } else {
                            format!("({args})")
                        },
                        app.theme.dim_style(),
                    ),
                ];
                if entry.streaming {
                    spans.push(Span::styled(" …", app.theme.dim_style()));
                }
                let mut lines = vec![Line::from(spans)];
                if let Some(out) = &entry.tool_output {
                    let (mark, style) = match entry.tool_ok {
                        Some(true) => ("✓", app.theme.status_ok),
                        Some(false) => ("✗", app.theme.status_err),
                        None => ("…", app.theme.tool),
                    };
                    lines.push(Line::from(Span::styled(format!("  {mark} {out}"), style)));
                }
                lines
            }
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

fn draw_transcript(app: &mut App, f: &mut Frame, area: Rect) {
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

    let mut scroll =
        ratatui::widgets::ScrollbarState::new(total as usize).position(app.scroll as usize);

    let p = Paragraph::new(all)
        .style(app.theme.surface_style())
        .scroll((app.scroll, 0))
        .wrap(Wrap { trim: false });
    f.render_widget(p, area);
    let scrollbar =
        ratatui::widgets::Scrollbar::new(ratatui::widgets::ScrollbarOrientation::VerticalRight)
            .begin_symbol(None)
            .end_symbol(None)
            .track_symbol(None)
            .thumb_symbol("█")
            .style(app.theme.dim_style());
    f.render_stateful_widget(scrollbar, area, &mut scroll);
}

fn draw_input(app: &App, f: &mut Frame, area: Rect) {
    let mut lines: Vec<Line<'static>> = Vec::new();
    // Completion popup above input.
    if app.show_completion && !app.completion.is_empty() {
        for (i, c) in app.completion.iter().take(6).enumerate() {
            let selected = i == app.completion_sel;
            let cmd_style = if selected {
                app.theme.selection_style().add_modifier(Modifier::BOLD)
            } else {
                app.theme.on_surface_style().add_modifier(Modifier::BOLD)
            };
            let detail_style = if selected {
                app.theme.selection_style()
            } else {
                app.theme.dim_style()
            };
            let cmd_w = UnicodeWidthStr::width(c.text.as_str());
            let detail_w = (area.width as usize).saturating_sub(cmd_w + 6).max(8);
            let detail = truncate_width(&c.detail, detail_w);
            lines.push(Line::from(vec![
                Span::styled(format!("  {}", c.text), cmd_style),
                Span::styled(format!("  {detail}"), detail_style),
            ]));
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
    for (i, l) in input_text.split('\n').enumerate() {
        if i == 0 {
            input_lines.push(Line::from(vec![
                Span::styled(prompt.clone(), app.theme.prompt),
                Span::styled(l.to_string(), app.theme.on_surface_style()),
            ]));
        } else {
            input_lines.push(Line::from(vec![
                Span::styled("  ".to_string(), app.theme.prompt),
                Span::styled(l.to_string(), app.theme.on_surface_style()),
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

    let block = Block::default()
        .borders(Borders::TOP)
        .border_style(app.theme.border);
    let p = Paragraph::new(lines)
        .style(app.theme.surface_style())
        .block(block);
    f.render_widget(p, area);

    if app.pending_approval.is_none() && app.model_picker.is_none() {
        if let Some(position) = input_cursor_position(app, area) {
            f.set_cursor_position(position);
        }
    }
}

fn draw_status(app: &App, f: &mut Frame, area: Rect) {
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
            app.theme.dim_style(),
        ));
    }
    parts.push(Span::styled("  /help for commands", app.theme.dim_style()));
    let p = Paragraph::new(Line::from(parts)).style(app.theme.surface_style());
    f.render_widget(p, area);
}

fn draw_approval_modal(app: &App, f: &mut Frame, size: Rect) {
    let Some(req) = &app.pending_approval else {
        return;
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
            app.theme.status_warn.add_modifier(Modifier::BOLD),
        )),
        Line::from(""),
        Line::from(Span::styled(
            format!("  operation: {class}"),
            app.theme.on_surface_style(),
        )),
        Line::from(Span::styled(
            format!("  {desc}"),
            app.theme.on_surface_style(),
        )),
        Line::from(""),
        Line::from(Span::styled(
            "  [y] allow once   [a] allow   [n] deny   [Esc] deny",
            app.theme.dim_style(),
        )),
    ];
    let block = Block::default()
        .title(" chimpchat ")
        .borders(Borders::ALL)
        .border_style(Style::default().fg(Color::Yellow))
        .style(
            Style::default()
                .bg(app.theme.surface_color())
                .fg(app.theme.on_surface_color()),
        );
    let p = Paragraph::new(text).block(block).wrap(Wrap { trim: false });
    f.render_widget(p, area);
}

fn draw_model_picker(app: &App, f: &mut Frame, size: Rect) {
    let Some(picker) = &app.model_picker else {
        return;
    };
    let w = size.width.min(84);
    let visible = picker.items.len().min(10) as u16;
    let h = (visible + 7).clamp(9, size.height.min(24));
    let x = (size.width.saturating_sub(w)) / 2;
    let y = (size.height.saturating_sub(h)) / 2;
    let area = Rect::new(x, y, w, h);

    let mut lines = vec![
        Line::from(Span::styled(
            format!(" ❯ {}", picker.query),
            app.theme.prompt,
        )),
        Line::from(""),
    ];
    if picker.items.is_empty() {
        lines.push(Line::from(Span::styled(
            "  no models match",
            app.theme.dim_style(),
        )));
    } else {
        for (i, m) in picker.items.iter().take(10).enumerate() {
            let selected = i == picker.sel;
            let style = if selected {
                app.theme.selection_style()
            } else {
                app.theme.on_surface_style()
            };
            let marker = if selected { "❯" } else { " " };
            let ctx = m
                .context_window
                .map(|c| c.to_string())
                .unwrap_or_else(|| "?".into());
            let detail = format!("{} • {} • ctx {ctx}", m.model_id, m.provider);
            let detail_w = (area.width as usize).saturating_sub(24).max(12);
            lines.push(Line::from(vec![
                Span::styled(
                    format!(" {marker} {:<18}", m.name),
                    style.add_modifier(Modifier::BOLD),
                ),
                Span::styled(
                    truncate_width(&detail, detail_w),
                    if selected {
                        style
                    } else {
                        app.theme.dim_style()
                    },
                ),
            ]));
        }
        if picker.items.len() > 10 {
            lines.push(Line::from(Span::styled(
                format!("  … {} more", picker.items.len() - 10),
                app.theme.dim_style(),
            )));
        }
    }
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        " ↑↓ move • Enter select • Esc close • type to filter",
        app.theme.dim_style(),
    )));

    let block = Block::default()
        .title(" model ")
        .borders(Borders::ALL)
        .border_style(app.theme.selection_style())
        .style(app.theme.surface_style());
    let p = Paragraph::new(lines)
        .block(block)
        .wrap(Wrap { trim: false });
    f.render_widget(p, area);
}
