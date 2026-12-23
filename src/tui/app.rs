//! TUI application state and event loop.

use crate::commands::{self, CommandEnv, CommandOutcome, FileRef};
use crate::config::{ChimpConfig, ModelConfig};
use crate::conversations::{self, Conversation};
use crate::engine::{Engine, EngineEvent};
use crate::errors::Result;
use crate::markdown::Theme;
use crate::permissions::ApprovalDecision;
use crate::providers::Message;
use crossterm::event::{self, Event, KeyCode, KeyEvent, KeyModifiers};
use ratatui::backend::CrosstermBackend;
use ratatui::Terminal;
use std::io;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::{mpsc, Mutex};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntryKind {
    User,
    Assistant,
    Tool,
    System,
    Error,
}

#[derive(Debug)]
pub struct Entry {
    pub(crate) kind: EntryKind,
    /// Raw text (markdown for assistant, plain for others).
    pub(crate) text: String,
    pub(crate) tool_ok: Option<bool>,
    pub(crate) tool_name: Option<String>,
    pub(crate) tool_args: Option<String>,
    pub(crate) tool_output: Option<String>,
    pub(crate) cached_lines: Option<Vec<ratatui::text::Line<'static>>>,
    pub(crate) streaming: bool,
}

impl Entry {
    fn new(kind: EntryKind, text: impl Into<String>) -> Self {
        Self {
            kind,
            text: text.into(),
            tool_ok: None,
            tool_name: None,
            tool_args: None,
            tool_output: None,
            cached_lines: None,
            streaming: false,
        }
    }

    fn streaming_assistant() -> Self {
        Self {
            kind: EntryKind::Assistant,
            text: String::new(),
            tool_ok: None,
            tool_name: None,
            tool_args: None,
            tool_output: None,
            cached_lines: None,
            streaming: true,
        }
    }

    fn tool_start(name: String, args: String) -> Self {
        Self {
            kind: EntryKind::Tool,
            text: String::new(),
            tool_ok: None,
            tool_name: Some(name),
            tool_args: Some(args),
            tool_output: None,
            cached_lines: None,
            streaming: true,
        }
    }

    fn invalidate(&mut self) {
        self.cached_lines = None;
    }
}

#[derive(Debug, Clone)]
pub struct CompletionItem {
    pub text: String,
    pub detail: String,
    pub takes_args: bool,
}

#[derive(Debug)]
pub struct ModelPicker {
    pub all: Vec<ModelConfig>,
    pub items: Vec<ModelConfig>,
    pub query: String,
    pub sel: usize,
}

impl ModelPicker {
    fn new(models: Vec<ModelConfig>, current: Option<&str>) -> Self {
        let sel = current
            .and_then(|name| models.iter().position(|m| m.name == name))
            .unwrap_or(0);
        let mut picker = Self {
            all: models,
            items: Vec::new(),
            query: String::new(),
            sel,
        };
        picker.refilter();
        picker
    }

    fn refilter(&mut self) {
        let query = self.query.trim().to_lowercase();
        self.items = if query.is_empty() {
            self.all.clone()
        } else {
            self.all
                .iter()
                .filter(|m| {
                    m.name.to_lowercase().contains(&query)
                        || m.model_id.to_lowercase().contains(&query)
                        || m.provider.to_lowercase().contains(&query)
                })
                .cloned()
                .collect()
        };
        self.sel = self.sel.min(self.items.len().saturating_sub(1));
    }
}

pub struct App {
    pub config: ChimpConfig,
    pub config_path: PathBuf,
    pub config_ephemeral: bool,
    pub conv: Arc<Mutex<Conversation>>,
    pub engine: Option<Arc<Engine>>,
    pub approval_rx: Option<mpsc::UnboundedReceiver<crate::engine::ApprovalRequest>>,
    pub pending_approval: Option<crate::engine::ApprovalRequest>,
    pub entries: Vec<Entry>,
    pub active_assistant: Option<usize>,
    pub model_picker: Option<ModelPicker>,
    pub input: String,
    pub input_cursor: usize,
    pub history: Vec<String>,
    pub history_idx: Option<usize>,
    pub scroll: u16,
    pub max_scroll: u16,
    pub theme: Theme,
    pub refs: Vec<FileRef>,
    pub undo_stack: Vec<Vec<Message>>,
    pub redo_stack: Vec<Vec<Message>>,
    pub workspace: PathBuf,
    pub running: bool,
    pub turn_done_rx: Option<mpsc::UnboundedReceiver<Result<String>>>,
    pub event_rx: Option<mpsc::UnboundedReceiver<EngineEvent>>,
    pub needs_engine_rebuild: bool,
    pub queued_inputs: Vec<String>,
    pub spinner_frame: usize,
    pub last_activity: Instant,
    pub quit: bool,
    pub status_msg: String,
    pub completion: Vec<CompletionItem>,
    pub completion_sel: usize,
    pub show_completion: bool,
    pub bypass_armed: bool,
    pub usage: Option<(u64, u64)>,
}

struct TerminalGuard;

impl TerminalGuard {
    fn enter() -> Result<Self> {
        crossterm::terminal::enable_raw_mode()?;
        if let Err(e) = crossterm::execute!(
            io::stdout(),
            crossterm::terminal::EnterAlternateScreen,
            crossterm::cursor::Hide
        ) {
            let _ = crossterm::execute!(
                io::stdout(),
                crossterm::terminal::LeaveAlternateScreen,
                crossterm::event::DisableMouseCapture,
                crossterm::cursor::Show
            );
            let _ = crossterm::terminal::disable_raw_mode();
            return Err(e.into());
        }
        Ok(Self)
    }
}

impl Drop for TerminalGuard {
    fn drop(&mut self) {
        let _ = crossterm::terminal::disable_raw_mode();
        let _ = crossterm::execute!(
            io::stdout(),
            crossterm::terminal::LeaveAlternateScreen,
            crossterm::event::DisableMouseCapture,
            crossterm::cursor::Show
        );
    }
}

pub async fn run_tui(
    config: ChimpConfig,
    config_path: PathBuf,
    config_ephemeral: bool,
    model_override: Option<String>,
    no_color: bool,
) -> Result<()> {
    let workspace =
        std::env::current_dir().map_err(|e| crate::errors::ChimpError::Fs(e.to_string()))?;

    let model_name = model_override
        .clone()
        .or_else(|| config.default_model.clone())
        .or_else(|| config.models.first().map(|m| m.name.clone()));

    let theme = Theme::from_name(config.tui.theme.as_deref());
    let conv = Arc::new(Mutex::new(conversations::new_conversation(
        model_name.as_deref(),
    )));

    let mut entries: Vec<Entry> = Vec::new();
    let mut engine = None;
    let mut approval_rx = None;

    if let Some(mn) = &model_name {
        match Engine::new(config.clone(), mn, &workspace).await {
            Ok((e, rx)) => {
                engine = Some(Arc::new(e));
                approval_rx = Some(rx);
                conv.lock().await.meta.model = Some(mn.clone());
            }
            Err(e) => {
                entries.push(Entry::new(
                    EntryKind::Error,
                    format!("could not initialize model '{mn}': {e}"),
                ));
                entries.push(Entry::new(
                    EntryKind::System,
                    "Configure a provider with /config or set credentials, then restart."
                        .to_string(),
                ));
            }
        }
    } else {
        entries.push(Entry::new(
            EntryKind::System,
            "No models configured. Add providers/models to .chimpconfig, \
             set env credentials, or see /help."
                .to_string(),
        ));
    }

    let mut app = App {
        config,
        config_path,
        config_ephemeral,
        conv,
        engine,
        approval_rx,
        pending_approval: None,
        entries,
        active_assistant: None,
        model_picker: None,
        input: String::new(),
        input_cursor: 0,
        history: Vec::new(),
        history_idx: None,
        scroll: 0,
        max_scroll: 0,
        theme,
        refs: Vec::new(),
        undo_stack: Vec::new(),
        redo_stack: Vec::new(),
        workspace,
        running: false,
        turn_done_rx: None,
        event_rx: None,
        needs_engine_rebuild: false,
        queued_inputs: Vec::new(),
        spinner_frame: 0,
        last_activity: Instant::now(),
        quit: false,
        status_msg: String::new(),
        completion: Vec::new(),
        completion_sel: 0,
        show_completion: false,
        bypass_armed: false,
        usage: None,
    };
    let _ = no_color;

    let _terminal_guard = TerminalGuard::enter()?;
    let backend = CrosstermBackend::new(io::stdout());
    let mut terminal = Terminal::new(backend)?;
    terminal.clear()?;

    app.run(&mut terminal).await
}

impl App {
    async fn run(&mut self, terminal: &mut Terminal<CrosstermBackend<io::Stdout>>) -> Result<()> {
        self.draw(terminal)?;
        while !self.quit {
            let mut dirty = false;
            if event::poll(Duration::from_millis(40))? {
                match event::read()? {
                    Event::Key(key)
                        if (key.kind == crossterm::event::KeyEventKind::Press
                            || key.kind == crossterm::event::KeyEventKind::Repeat) =>
                    {
                        self.handle_key(key).await?;
                        dirty = true;
                    }
                    Event::Resize(_, _) => dirty = true,
                    _ => {}
                }
            }
            dirty |= self.pump_turn_events().await;
            dirty |= self.pump_approvals().await;
            if self.running {
                self.spinner_frame = (self.spinner_frame + 1) % 4;
                dirty = true;
            }
            if dirty {
                self.draw(terminal)?;
            }
        }
        Ok(())
    }

    fn draw(&mut self, terminal: &mut Terminal<CrosstermBackend<io::Stdout>>) -> Result<()> {
        crate::tui::ui::draw(self, terminal)
    }

    async fn handle_key(&mut self, key: KeyEvent) -> Result<()> {
        if self.model_picker.is_some() {
            return self.handle_model_picker_key(key).await;
        }
        if self.pending_approval.is_some() {
            return self.handle_approval_key(key).await;
        }

        match key.code {
            KeyCode::Char('c') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                if self.running {
                    self.status_msg =
                        "turn in progress — wait or press Ctrl+C twice to force quit".into();
                } else {
                    self.quit = true;
                }
            }
            KeyCode::Char('l') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                self.entries.clear();
            }
            KeyCode::PageUp => {
                self.scroll = self.scroll.saturating_add(10);
                return Ok(());
            }
            KeyCode::PageDown => {
                self.scroll = self.scroll.saturating_sub(10);
                return Ok(());
            }
            KeyCode::Up if key.modifiers.is_empty() => {
                if self.show_completion && !self.completion.is_empty() {
                    self.completion_sel = self
                        .completion_sel
                        .checked_sub(1)
                        .unwrap_or(self.completion.len() - 1);
                    return Ok(());
                } else if let Some(h) = self.history_prev() {
                    self.set_input(h);
                }
            }
            KeyCode::Down if key.modifiers.is_empty() => {
                if self.show_completion && !self.completion.is_empty() {
                    self.completion_sel = (self.completion_sel + 1) % self.completion.len();
                    return Ok(());
                } else if let Some(h) = self.history_next() {
                    self.set_input(h);
                }
            }
            KeyCode::Tab => {
                let was_open = self.show_completion && !self.completion.is_empty();
                if !was_open {
                    self.update_completion();
                    if self.show_completion && self.completion.len() == 1 {
                        self.accept_completion();
                    }
                } else {
                    self.accept_completion();
                }
                return Ok(());
            }
            KeyCode::Esc => {
                self.show_completion = false;
                self.completion.clear();
                return Ok(());
            }
            KeyCode::Enter => {
                let newline = key.modifiers.contains(KeyModifiers::ALT)
                    || (key.modifiers.contains(KeyModifiers::CONTROL)
                        && matches!(key.code, KeyCode::Char('j') | KeyCode::Enter));
                // Note: Char('j') with Ctrl arrives as Char('j'); plain
                // Enter has no modifiers.
                if !newline && self.show_completion && !self.completion.is_empty() {
                    self.accept_completion();
                    return Ok(());
                } else if newline {
                    self.insert_str("\n");
                } else {
                    self.submit().await?;
                    return Ok(());
                }
            }
            KeyCode::Backspace if self.input_cursor > 0 => {
                let prev = self.input[..self.input_cursor]
                    .char_indices()
                    .next_back()
                    .map(|(i, _)| i)
                    .unwrap_or(0);
                self.input.replace_range(prev..self.input_cursor, "");
                self.input_cursor = prev;
            }
            KeyCode::Delete if self.input_cursor < self.input.len() => {
                let next = self.input[self.input_cursor..]
                    .char_indices()
                    .nth(1)
                    .map(|(i, _)| self.input_cursor + i)
                    .unwrap_or(self.input.len());
                self.input.replace_range(self.input_cursor..next, "");
            }
            KeyCode::Left if self.input_cursor > 0 => {
                self.input_cursor = self.input[..self.input_cursor]
                    .char_indices()
                    .next_back()
                    .map(|(i, _)| i)
                    .unwrap_or(0);
            }
            KeyCode::Right if self.input_cursor < self.input.len() => {
                self.input_cursor = self.input[self.input_cursor..]
                    .char_indices()
                    .nth(1)
                    .map(|(i, _)| self.input_cursor + i)
                    .unwrap_or(self.input.len());
            }
            KeyCode::Home => self.input_cursor = 0,
            KeyCode::End => self.input_cursor = self.input.len(),
            KeyCode::Char(c) => {
                if key.modifiers.contains(KeyModifiers::CONTROL) {
                    match c {
                        'a' => self.input_cursor = 0,
                        'e' => self.input_cursor = self.input.len(),
                        _ => {}
                    }
                } else if key.modifiers.is_empty() || key.modifiers == KeyModifiers::SHIFT {
                    self.insert_char(c);
                }
            }
            _ => {}
        }
        self.update_completion();
        Ok(())
    }

    fn insert_char(&mut self, c: char) {
        self.input.insert(self.input_cursor, c);
        self.input_cursor += c.len_utf8();
        self.show_completion = false;
    }

    fn insert_str(&mut self, s: &str) {
        self.input.insert_str(self.input_cursor, s);
        self.input_cursor += s.len();
    }

    fn set_input(&mut self, s: String) {
        self.input_cursor = s.len();
        self.input = s;
    }

    fn history_prev(&mut self) -> Option<String> {
        if self.history.is_empty() {
            return None;
        }
        let idx = match self.history_idx {
            None => self.history.len() - 1,
            Some(0) => 0,
            Some(i) => i - 1,
        };
        self.history_idx = Some(idx);
        Some(self.history[idx].clone())
    }

    fn history_next(&mut self) -> Option<String> {
        match self.history_idx {
            None => None,
            Some(i) if i + 1 >= self.history.len() => {
                self.history_idx = None;
                Some(String::new())
            }
            Some(i) => {
                self.history_idx = Some(i + 1);
                Some(self.history[i + 1].clone())
            }
        }
    }

    fn update_completion(&mut self) {
        self.completion.clear();
        self.show_completion = false;
        if self.input_cursor == 0 || !self.input.starts_with('/') {
            return;
        }
        let before_cursor = &self.input[..self.input_cursor.min(self.input.len())];
        if before_cursor.contains(char::is_whitespace) {
            return;
        }
        let Some(partial) = before_cursor.strip_prefix('/') else {
            return;
        };
        let partial = partial.to_lowercase();
        self.completion = commands::registry()
            .iter()
            .filter(|c| c.name.to_lowercase().starts_with(&partial))
            .map(|c| CompletionItem {
                text: format!("/{}", c.name),
                detail: c.description.to_string(),
                takes_args: c.usage.contains(' '),
            })
            .filter(|c| c.text != before_cursor || c.takes_args)
            .collect();
        self.completion_sel = 0;
        self.show_completion = !self.completion.is_empty();
    }

    fn accept_completion(&mut self) {
        let Some(item) = self
            .completion
            .get(
                self.completion_sel
                    .min(self.completion.len().saturating_sub(1)),
            )
            .cloned()
        else {
            return;
        };
        let mut text = item.text;
        if item.takes_args {
            text.push(' ');
        }
        self.set_input(text);
        self.show_completion = false;
        self.completion.clear();
    }

    fn open_model_picker(&mut self) {
        if self.config.models.is_empty() {
            self.push_system("no models configured. Add providers/models to .chimpconfig.");
            return;
        }
        let current = self
            .engine
            .as_ref()
            .map(|e| e.model_name.clone())
            .or_else(|| self.config.default_model.clone());
        self.model_picker = Some(ModelPicker::new(
            self.config.models.clone(),
            current.as_deref(),
        ));
    }

    async fn handle_model_picker_key(&mut self, key: KeyEvent) -> Result<()> {
        match key.code {
            KeyCode::Char('c') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                self.quit = true;
            }
            KeyCode::Esc => self.model_picker = None,
            KeyCode::Up => {
                if let Some(p) = &mut self.model_picker {
                    if !p.items.is_empty() {
                        p.sel = p.sel.checked_sub(1).unwrap_or(p.items.len() - 1);
                    }
                }
            }
            KeyCode::Down => {
                if let Some(p) = &mut self.model_picker {
                    if !p.items.is_empty() {
                        p.sel = (p.sel + 1) % p.items.len();
                    }
                }
            }
            KeyCode::Enter => {
                let selected = self
                    .model_picker
                    .as_ref()
                    .and_then(|p| p.items.get(p.sel).map(|m| m.name.clone()));
                self.model_picker = None;
                if let Some(name) = selected {
                    self.switch_model(&name).await;
                }
            }
            KeyCode::Backspace => {
                if let Some(p) = &mut self.model_picker {
                    p.query.pop();
                    p.refilter();
                }
            }
            KeyCode::Char(c)
                if key.modifiers.is_empty() || key.modifiers == KeyModifiers::SHIFT =>
            {
                if let Some(p) = &mut self.model_picker {
                    p.query.push(c);
                    p.refilter();
                }
            }
            _ => {}
        }
        Ok(())
    }

    async fn submit(&mut self) -> Result<()> {
        let input = self.input.trim().to_string();
        if input.is_empty() {
            return Ok(());
        }
        self.input.clear();
        self.input_cursor = 0;
        self.show_completion = false;
        self.history.push(input.clone());
        if self.history.len() > 500 {
            self.history.remove(0);
        }
        self.history_idx = None;

        if input.starts_with('/') {
            self.run_slash_command(&input).await?;
            return Ok(());
        }

        if self.engine.is_none() {
            self.push_system("No model configured — fix provider setup first (see /status).");
            return Ok(());
        }

        if self.running {
            self.queued_inputs.push(input);
            self.push_system("queued (waiting for current turn)");
            return Ok(());
        }
        self.start_turn(input).await?;
        Ok(())
    }

    async fn start_turn(&mut self, input: String) -> Result<()> {
        // Snapshot for undo.
        {
            let conv = self.conv.lock().await;
            self.undo_stack.push(conv.messages.clone());
        }
        if self.undo_stack.len() > 50 {
            self.undo_stack.remove(0);
        }
        self.redo_stack.clear();

        let refs_ctx = commands::refs_context(&self.refs);
        let user_text = format!("{input}{refs_ctx}");
        {
            let mut conv = self.conv.lock().await;
            conv.messages.push(Message::user_text(&user_text));
        }
        self.entries.push(Entry::new(EntryKind::User, input));
        if !self.refs.is_empty() {
            self.entries.push(Entry::new(
                EntryKind::System,
                format!(
                    "[attached: {}]",
                    self.refs
                        .iter()
                        .map(|r| r.display.as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
            ));
        }

        self.entries.push(Entry::streaming_assistant());
        self.active_assistant = Some(self.entries.len() - 1);

        let engine = self.engine.clone().expect("engine checked");
        let conv = Arc::clone(&self.conv);
        let (event_tx, event_rx) = mpsc::unbounded_channel::<EngineEvent>();
        let (done_tx, done_rx) = mpsc::unbounded_channel::<Result<String>>();

        tokio::spawn(async move {
            let result = engine.run_turn(&conv, &event_tx).await;
            let _ = done_tx.send(result);
        });

        self.turn_done_rx = Some(done_rx);
        self.running = true;
        self.last_activity = Instant::now();
        // Store event receiver in a field? We created it locally — need to
        // keep it. Store in self via Option.
        self.event_rx = Some(event_rx);
        Ok(())
    }

    async fn pump_turn_events(&mut self) -> bool {
        let mut changed = false;
        // Drain engine events.
        if let Some(rx) = &mut self.event_rx {
            let mut pending = Vec::new();
            while let Ok(ev) = rx.try_recv() {
                pending.push(ev);
            }
            changed |= !pending.is_empty();
            for ev in pending {
                self.handle_engine_event(ev);
            }
        }
        // Check completion.
        if let Some(rx) = &mut self.turn_done_rx {
            match rx.try_recv() {
                Ok(result) => {
                    changed = true;
                    self.running = false;
                    match result {
                        Ok(_) => {}
                        Err(e) => self.push_error(format!("turn failed: {e}")),
                    }
                    // Finalize streaming entry.
                    if let Some(last) = self.entries.last_mut() {
                        if last.streaming {
                            last.streaming = false;
                            last.invalidate();
                        }
                    }
                    // Save conversation.
                    {
                        let mut conv = self.conv.lock().await;
                        conversations::auto_title(&mut conv);
                        let _ = conversations::save(&conv);
                    }
                    self.turn_done_rx = None;
                    self.event_rx = None;
                    // Process queued inputs.
                    if !self.queued_inputs.is_empty() && !self.quit {
                        let next = self.queued_inputs.remove(0);
                        let _ = self.start_turn(next).await;
                    }
                }
                Err(mpsc::error::TryRecvError::Empty) => {}
                Err(mpsc::error::TryRecvError::Disconnected) => {
                    changed = true;
                    self.running = false;
                    self.turn_done_rx = None;
                    self.event_rx = None;
                }
            }
        }
        changed
    }

    fn finish_active_assistant(&mut self) {
        if let Some(idx) = self.active_assistant.take() {
            if let Some(entry) = self.entries.get_mut(idx) {
                if entry.kind == EntryKind::Assistant && entry.streaming {
                    entry.streaming = false;
                    entry.invalidate();
                }
            }
        }
    }

    fn handle_engine_event(&mut self, ev: EngineEvent) {
        match ev {
            EngineEvent::TextDelta(d) => {
                let idx = match self.active_assistant {
                    Some(i)
                        if i < self.entries.len()
                            && self.entries[i].kind == EntryKind::Assistant
                            && self.entries[i].streaming =>
                    {
                        i
                    }
                    _ => {
                        self.entries.push(Entry::streaming_assistant());
                        let i = self.entries.len() - 1;
                        self.active_assistant = Some(i);
                        i
                    }
                };
                self.entries[idx].text.push_str(&d);
                self.entries[idx].invalidate();
                self.last_activity = Instant::now();
            }
            EngineEvent::AssistantMessage(_) => self.finish_active_assistant(),
            EngineEvent::ToolStart { name, summary } => {
                self.finish_active_assistant();
                self.entries.push(Entry::tool_start(name, summary));
            }
            EngineEvent::ToolEnd { name, ok, summary } => {
                let pending = self.entries.iter_mut().rev().find(|e| {
                    e.kind == EntryKind::Tool
                        && e.streaming
                        && e.tool_name.as_deref() == Some(name.as_str())
                });
                if let Some(entry) = pending {
                    entry.tool_ok = Some(ok);
                    entry.tool_output = Some(summary);
                    entry.streaming = false;
                    entry.invalidate();
                } else {
                    let mut entry = Entry::new(EntryKind::Tool, String::new());
                    entry.tool_ok = Some(ok);
                    entry.tool_name = Some(name);
                    entry.tool_output = Some(summary);
                    self.entries.push(entry);
                }
            }
            EngineEvent::Usage { input, output } => {
                self.usage = Some((input, output));
            }
            EngineEvent::TurnComplete => self.finish_active_assistant(),
            EngineEvent::Error(e) => self.push_error(e),
        }
    }

    async fn pump_approvals(&mut self) -> bool {
        let mut changed = false;
        if let Some(rx) = &mut self.approval_rx {
            while let Ok(req) = rx.try_recv() {
                self.pending_approval = Some(req);
                changed = true;
            }
        }
        changed
    }

    async fn handle_approval_key(&mut self, key: KeyEvent) -> Result<()> {
        let Some(req) = self.pending_approval.take() else {
            return Ok(());
        };
        let decision = match key.code {
            KeyCode::Char('y') | KeyCode::Char('Y') => ApprovalDecision::Allow,
            KeyCode::Char('a') | KeyCode::Char('A') => ApprovalDecision::Allow,
            KeyCode::Char('n') | KeyCode::Char('N') | KeyCode::Esc => ApprovalDecision::Deny,
            _ => {
                self.pending_approval = Some(req);
                return Ok(());
            }
        };
        let _ = req.respond.send(decision);
        Ok(())
    }

    async fn run_slash_command(&mut self, input: &str) -> Result<()> {
        let mut output = String::new();
        let mut requested_model: Option<String> = None;
        let mut new_conv = false;
        let mut bypass_armed = self.bypass_armed;
        let workspace = self.workspace.clone();

        // Lock conv briefly for command dispatch. Commands are synchronous;
        // /compact uses block_in_place internally.
        let cmd_result = {
            let mut conv_guard = self.conv.lock().await;
            let mut env = CommandEnv {
                config: &mut self.config,
                config_path: &self.config_path,
                config_ephemeral: self.config_ephemeral,
                conv: &mut conv_guard,
                engine: self.engine.as_deref(),
                refs: &mut self.refs,
                workspace: &workspace,
                undo_stack: &mut self.undo_stack,
                redo_stack: &mut self.redo_stack,
                requested_model: &mut requested_model,
                new_conversation_requested: &mut new_conv,
                bypass_armed: &mut bypass_armed,
                output: &mut output,
            };
            commands::run(input, &mut env)
        };
        match cmd_result {
            Ok(CommandOutcome::Handled) => {}
            Ok(CommandOutcome::NotACommand) => {
                self.push_system(format!("unknown command: {input}"));
                return Ok(());
            }
            Err(e) => {
                self.push_error(format!("{e}"));
                return Ok(());
            }
        }
        self.bypass_armed = bypass_armed;

        if let Some(m) = requested_model {
            self.switch_model(&m).await;
        }
        if new_conv {
            let model = self.config.default_model.clone();
            *self.conv.lock().await = conversations::new_conversation(model.as_deref());
            self.undo_stack.clear();
            self.redo_stack.clear();
            self.entries
                .push(Entry::new(EntryKind::System, "new conversation started"));
        }
        // Rebuild the engine so runtime config changes (approval mode,
        // permissions, firecrawl) take effect. Engine::new is cheap —
        // it only constructs an HTTP client and provider handle.
        self.rebuild_engine().await;

        if !output.is_empty() {
            for line in output.lines() {
                match line {
                    "__CLEAR_TRANSCRIPT__" => self.entries.clear(),
                    "__QUIT__" => self.quit = true,
                    "__THEME_CHANGED__" => {
                        self.theme = Theme::from_name(self.config.tui.theme.as_deref())
                    }
                    "__MODEL_PICKER__" => self.open_model_picker(),
                    _ => self
                        .entries
                        .push(Entry::new(EntryKind::System, line.to_string())),
                }
            }
        }
        Ok(())
    }

    async fn switch_model(&mut self, name: &str) {
        match Engine::new(self.config.clone(), name, &self.workspace).await {
            Ok((e, rx)) => {
                self.engine = Some(Arc::new(e));
                self.approval_rx = Some(rx);
                self.config.default_model = Some(name.to_string());
                self.conv.lock().await.meta.model = Some(name.to_string());
                if !self.config_ephemeral {
                    let _ = crate::config::save(&self.config_path, &self.config);
                }
                self.push_system(format!("switched to model '{name}'"));
            }
            Err(e) => self.push_error(format!("model switch failed: {e}")),
        }
    }

    async fn rebuild_engine(&mut self) {
        let model = self
            .config
            .default_model
            .clone()
            .or_else(|| self.config.models.first().map(|m| m.name.clone()));
        if let Some(m) = model {
            self.switch_model(&m).await;
        }
    }

    fn push_system(&mut self, s: impl Into<String>) {
        self.entries.push(Entry::new(EntryKind::System, s));
    }
    fn push_error(&mut self, s: impl Into<String>) {
        self.entries.push(Entry::new(EntryKind::Error, s));
    }
}
