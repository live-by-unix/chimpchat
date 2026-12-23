//! Lightweight Markdown -> ratatui rendering with fenced-code syntax
//! highlighting via syntect.

use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use std::collections::HashMap;
use std::sync::OnceLock;
use syntect::easy::HighlightLines;
use syntect::highlighting::{Style as SynStyle, ThemeSet};
use syntect::parsing::SyntaxSet;
use syntect::util::{as_24_bit_terminal_escaped, LinesWithEndings};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemeName {
    Dark,
    Light,
    Claude,
}

pub struct Theme {
    pub name: ThemeName,
    pub user: Style,
    pub assistant: Style,
    pub system: Style,
    pub tool: Style,
    pub error: Style,
    pub border: Style,
    pub heading: Style,
    pub code_bg: Color,
    pub inline_code: Style,
    pub link: Style,
    pub quote: Style,
    pub status_ok: Style,
    pub status_warn: Style,
    pub status_err: Style,
    pub prompt: Style,
}

impl Theme {
    pub fn dark() -> Self {
        Self {
            name: ThemeName::Dark,
            user: Style::default().fg(Color::Cyan),
            assistant: Style::default().fg(Color::White),
            system: Style::default().fg(Color::DarkGray),
            tool: Style::default().fg(Color::Yellow),
            error: Style::default().fg(Color::Red),
            border: Style::default().fg(Color::DarkGray),
            heading: Style::default()
                .fg(Color::Magenta)
                .add_modifier(Modifier::BOLD),
            code_bg: Color::Rgb(30, 30, 40),
            inline_code: Style::default()
                .fg(Color::LightGreen)
                .bg(Color::Rgb(40, 40, 50)),
            link: Style::default()
                .fg(Color::Blue)
                .add_modifier(Modifier::UNDERLINED),
            quote: Style::default().fg(Color::DarkGray),
            status_ok: Style::default().fg(Color::Green),
            status_warn: Style::default().fg(Color::Yellow),
            status_err: Style::default().fg(Color::Red),
            prompt: Style::default()
                .fg(Color::Green)
                .add_modifier(Modifier::BOLD),
        }
    }

    pub fn claude() -> Self {
        Self {
            name: ThemeName::Claude,
            user: Style::default()
                .fg(Color::Black)
                .bg(Color::White)
                .add_modifier(Modifier::BOLD),
            assistant: Style::default().fg(Color::Black).bg(Color::White),
            system: Style::default().fg(Color::Gray).bg(Color::White),
            tool: Style::default().fg(Color::Rgb(0, 80, 160)).bg(Color::White),
            error: Style::default().fg(Color::Rgb(180, 0, 0)).bg(Color::White),
            border: Style::default().fg(Color::Gray),
            heading: Style::default()
                .fg(Color::Black)
                .bg(Color::White)
                .add_modifier(Modifier::BOLD),
            code_bg: Color::Rgb(245, 245, 245),
            inline_code: Style::default()
                .fg(Color::Rgb(0, 80, 160))
                .bg(Color::Rgb(235, 235, 240)),
            link: Style::default()
                .fg(Color::Rgb(0, 80, 160))
                .bg(Color::White)
                .add_modifier(Modifier::UNDERLINED),
            quote: Style::default().fg(Color::Gray).bg(Color::White),
            status_ok: Style::default().fg(Color::Rgb(0, 110, 0)).bg(Color::White),
            status_warn: Style::default().fg(Color::Rgb(150, 90, 0)).bg(Color::White),
            status_err: Style::default().fg(Color::Rgb(180, 0, 0)).bg(Color::White),
            prompt: Style::default()
                .fg(Color::Black)
                .bg(Color::White)
                .add_modifier(Modifier::BOLD),
        }
    }

    pub fn light() -> Self {
        Self {
            name: ThemeName::Light,
            user: Style::default().fg(Color::Blue),
            assistant: Style::default().fg(Color::Black),
            system: Style::default().fg(Color::DarkGray),
            tool: Style::default().fg(Color::Rgb(150, 80, 0)),
            error: Style::default().fg(Color::Red),
            border: Style::default().fg(Color::Gray),
            heading: Style::default()
                .fg(Color::Magenta)
                .add_modifier(Modifier::BOLD),
            code_bg: Color::Rgb(240, 240, 245),
            inline_code: Style::default()
                .fg(Color::Green)
                .bg(Color::Rgb(230, 230, 240)),
            link: Style::default()
                .fg(Color::Blue)
                .add_modifier(Modifier::UNDERLINED),
            quote: Style::default().fg(Color::Gray),
            status_ok: Style::default().fg(Color::Green),
            status_warn: Style::default().fg(Color::Yellow),
            status_err: Style::default().fg(Color::Red),
            prompt: Style::default()
                .fg(Color::Green)
                .add_modifier(Modifier::BOLD),
        }
    }

    pub fn from_name(name: Option<&str>) -> Self {
        match name {
            Some("dark") => Self::dark(),
            Some("light") => Self::light(),
            _ => Self::claude(),
        }
    }

    pub fn surface_color(&self) -> Color {
        match self.name {
            ThemeName::Dark => Color::Rgb(20, 20, 30),
            ThemeName::Light => Color::Rgb(250, 250, 250),
            ThemeName::Claude => Color::White,
        }
    }

    pub fn on_surface_color(&self) -> Color {
        match self.name {
            ThemeName::Dark => Color::White,
            ThemeName::Light | ThemeName::Claude => Color::Black,
        }
    }

    pub fn uses_surface_background(&self) -> bool {
        matches!(self.name, ThemeName::Light | ThemeName::Claude)
    }

    pub fn surface_style(&self) -> Style {
        if self.uses_surface_background() {
            Style::default().bg(self.surface_color())
        } else {
            Style::default()
        }
    }

    pub fn chrome_style(&self) -> Style {
        Style::default()
            .fg(self.on_surface_color())
            .bg(self.surface_color())
    }

    pub fn on_surface_style(&self) -> Style {
        Style::default().fg(self.on_surface_color())
    }

    pub fn dim_style(&self) -> Style {
        match self.name {
            ThemeName::Dark | ThemeName::Light => Style::default().fg(Color::DarkGray),
            ThemeName::Claude => Style::default().fg(Color::Gray),
        }
    }

    pub fn selection_style(&self) -> Style {
        match self.name {
            ThemeName::Dark => Style::default().fg(Color::White).bg(Color::Rgb(45, 45, 65)),
            ThemeName::Light => Style::default()
                .fg(Color::Black)
                .bg(Color::Rgb(220, 220, 230)),
            ThemeName::Claude => Style::default()
                .fg(Color::Black)
                .bg(Color::Rgb(230, 230, 235)),
        }
    }
}

static SYNTAXES: OnceLock<SyntaxSet> = OnceLock::new();
static THEMES: OnceLock<ThemeSet> = OnceLock::new();

fn syntaxes() -> &'static SyntaxSet {
    SYNTAXES.get_or_init(SyntaxSet::load_defaults_newlines)
}

fn themes() -> &'static ThemeSet {
    THEMES.get_or_init(ThemeSet::load_defaults)
}

/// Find a syntect theme matching our palette.
fn syntect_theme(theme: ThemeName) -> &'static syntect::highlighting::Theme {
    let set = themes();
    match theme {
        ThemeName::Dark => set
            .themes
            .get("base16-ocean.dark")
            .or_else(|| set.themes.values().next())
            .expect("at least one theme"),
        ThemeName::Light | ThemeName::Claude => set
            .themes
            .get("InspiredGitHub")
            .or_else(|| set.themes.values().next())
            .expect("at least one theme"),
    }
}

fn syn_style_to_ratatui(s: SynStyle, bg: Color) -> Style {
    Style::default()
        .fg(Color::Rgb(s.foreground.r, s.foreground.g, s.foreground.b))
        .bg(bg)
}

/// Render a fenced code block with syntax highlighting.
pub fn render_code_block(
    code: &str,
    lang: &str,
    theme: ThemeName,
    bg: Color,
) -> Vec<Line<'static>> {
    let syntax_set = syntaxes();
    let syntax = syntax_set
        .find_syntax_by_token(lang)
        .unwrap_or_else(|| syntax_set.find_syntax_plain_text());
    let syn_theme = syntect_theme(theme);
    let mut highlighter = HighlightLines::new(syntax, syn_theme);
    let mut lines = Vec::new();
    let header = if lang.is_empty() {
        "```".to_string()
    } else {
        format!("```{lang}")
    };
    lines.push(Line::from(vec![Span::styled(header, theme_inline(theme))]));
    for line in LinesWithEndings::from(code) {
        let ranges = highlighter
            .highlight_line(line, syntax_set)
            .unwrap_or_default();
        let spans: Vec<Span<'static>> = ranges
            .iter()
            .map(|(style, text)| {
                Span::styled(text.to_string(), syn_style_to_ratatui(*style, bg).bg(bg))
            })
            .collect();
        lines.push(Line::from(spans).style(Style::default().bg(bg)));
    }
    lines.push(Line::from(vec![Span::styled(
        "```".to_string(),
        theme_inline(theme),
    )]));
    lines
}

fn theme_inline(_t: ThemeName) -> Style {
    Style::default().fg(Color::DarkGray)
}

/// Render inline markdown: `code`, **bold**, *italic*, [links](url).
/// Returns styled spans. Kept intentionally small.
pub fn render_inline(
    text: &str,
    base: Style,
    code_style: Style,
    link_style: Style,
) -> Vec<Span<'static>> {
    let mut spans = Vec::new();
    let mut rest = text;
    while !rest.is_empty() {
        // Inline code first.
        if let Some(start) = rest.find('`') {
            let before = &rest[..start];
            if !before.is_empty() {
                spans.extend(styled_text(before, base));
            }
            let after_tick = &rest[start + 1..];
            if let Some(end) = after_tick.find('`') {
                let code = &after_tick[..end];
                spans.push(Span::styled(format!("`{code}`"), code_style));
                rest = &after_tick[end + 1..];
                continue;
            } else {
                spans.push(Span::styled("`".to_string(), base));
                rest = after_tick;
                continue;
            }
        }
        // Links [text](url)
        if let Some(start) = rest.find("](") {
            if let Some(open) = rest[..start].rfind('[') {
                let label = &rest[open + 1..start];
                let after = &rest[start + 2..];
                if let Some(close) = after.find(')') {
                    let url = &after[..close];
                    spans.extend(styled_text(&rest[..open], base));
                    spans.push(Span::styled(format!("{label} ({url})"), link_style));
                    rest = &after[close + 1..];
                    continue;
                }
            }
        }
        // Bold **text**
        if let Some(start) = rest.find("**") {
            let after = &rest[start + 2..];
            if let Some(end) = after.find("**") {
                spans.extend(styled_text(&rest[..start], base));
                spans.extend(styled_text(
                    &after[..end],
                    base.add_modifier(Modifier::BOLD),
                ));
                rest = &after[end + 2..];
                continue;
            }
        }
        spans.extend(styled_text(rest, base));
        break;
    }
    spans
}

fn styled_text(text: &str, style: Style) -> Vec<Span<'static>> {
    if text.is_empty() {
        return Vec::new();
    }
    vec![Span::styled(text.to_string(), style)]
}

/// Render a full markdown document into terminal lines.
pub fn render_markdown(
    text: &str,
    base: Style,
    theme: &Theme,
    max_width: usize,
) -> Vec<Line<'static>> {
    let mut lines: Vec<Line<'static>> = Vec::new();
    let mut in_code = false;
    let mut code_lang = String::new();
    let mut code_buf = String::new();
    let width = max_width.max(20);

    for raw in text.lines() {
        let line = raw.trim_end();
        if let Some(rest) = line.strip_prefix("```") {
            if in_code {
                lines.extend(render_code_block(
                    &code_buf,
                    &code_lang,
                    theme.name,
                    theme.code_bg,
                ));
                code_buf.clear();
                code_lang.clear();
                in_code = false;
            } else {
                in_code = true;
                code_lang = rest.trim().to_string();
            }
            continue;
        }
        if in_code {
            code_buf.push_str(line);
            code_buf.push('\n');
            continue;
        }

        // Headings
        let hashes = line.chars().take_while(|c| *c == '#').count();
        if hashes > 0 && hashes <= 6 && line[hashes..].starts_with(' ') {
            let content = line[hashes..].trim();
            let style = match hashes {
                1 => theme.heading.add_modifier(Modifier::BOLD),
                2 => theme.heading,
                _ => base.add_modifier(Modifier::BOLD),
            };
            let spans = render_inline(content, style, theme.inline_code, theme.link);
            lines.push(Line::from(spans));
            lines.push(Line::from(""));
            continue;
        }

        // Blockquote
        if let Some(q) = line.strip_prefix("> ") {
            let spans = render_inline(q, theme.quote, theme.inline_code, theme.link);
            let mut v = vec![Span::styled("│ ", theme.quote)];
            v.extend(spans);
            lines.push(Line::from(v));
            continue;
        }

        // Unordered list
        if let Some(item) = line.strip_prefix("- ").or_else(|| line.strip_prefix("* ")) {
            let spans = render_inline(item, base, theme.inline_code, theme.link);
            let mut v = vec![Span::styled("• ", base)];
            v.extend(spans);
            wrap_spans(&mut lines, v, width.saturating_sub(2), 2);
            continue;
        }

        // Ordered list
        if let Some(idx_end) = line.find(". ") {
            if idx_end > 0 && line[..idx_end].chars().all(|c| c.is_ascii_digit()) {
                let item = &line[idx_end + 2..];
                let spans = render_inline(item, base, theme.inline_code, theme.link);
                let prefix = format!("{} ", &line[..idx_end + 1]);
                let mut v = vec![Span::styled(prefix, base.add_modifier(Modifier::BOLD))];
                v.extend(spans);
                wrap_spans(&mut lines, v, width, 0);
                continue;
            }
        }

        if line.trim().is_empty() {
            lines.push(Line::from(""));
            continue;
        }

        let spans = render_inline(line, base, theme.inline_code, theme.link);
        wrap_spans(&mut lines, spans, width, 0);
    }
    if in_code {
        lines.extend(render_code_block(
            &code_buf,
            &code_lang,
            theme.name,
            theme.code_bg,
        ));
    }
    lines
}

/// Naive word-wrap for styled spans.
fn wrap_spans(
    lines: &mut Vec<Line<'static>>,
    spans: Vec<Span<'static>>,
    width: usize,
    indent: usize,
) {
    let mut current: Vec<Span<'static>> = Vec::new();
    let mut col = indent;
    let mut buf = String::new();
    let mut buf_style = Style::default();

    let flush_span = |current: &mut Vec<Span<'static>>, buf: &mut String, style: Style| {
        if !buf.is_empty() {
            current.push(Span::styled(std::mem::take(buf), style));
        }
    };

    for span in spans {
        for word in span.content.split_inclusive(' ') {
            let wlen = unicode_width::UnicodeWidthStr::width(word.trim_end());
            if col + wlen > width && col > indent {
                flush_span(&mut current, &mut buf, buf_style);
                lines.push(Line::from(std::mem::take(&mut current)));
                col = indent;
            }
            if buf.is_empty() {
                buf_style = span.style;
            }
            buf.push_str(word);
            col += unicode_width::UnicodeWidthStr::width(word);
        }
    }
    flush_span(&mut current, &mut buf, buf_style);
    if !current.is_empty() || !lines.is_empty() {
        lines.push(Line::from(current));
    }
}

/// Convert ANSI-escaped text (e.g. from non-streaming providers) — not
/// needed since providers emit plain deltas, but kept for utilities.
pub fn strip_ansi(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c == '\x1b' {
            for c2 in chars.by_ref() {
                if c2 == 'm' {
                    break;
                }
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// Cache of rendered markdown for transcript entries.
pub type RenderCache = HashMap<String, Vec<Line<'static>>>;

/// ANSI 24-bit escape for debugging.
#[allow(dead_code)]
fn _unused(_: &str) {
    let _ = as_24_bit_terminal_escaped;
}
