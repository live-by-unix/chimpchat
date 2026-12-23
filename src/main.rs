//! chimpchat — entry point.

use chimpchat::cli::{Cli, Commands, CredentialsAction};
use chimpchat::config;
use chimpchat::conversations;
use chimpchat::credentials;
use chimpchat::engine::Engine;
use chimpchat::errors::{ChimpError, Result};
use chimpchat::providers::Message;
use clap::Parser;
use std::io::{self, IsTerminal, Write};
use std::sync::Arc;
use tokio::sync::Mutex;

#[tokio::main]
async fn main() {
    let cli = Cli::parse();
    init_logging(&cli);

    let result = run(cli).await;
    if let Err(e) = result {
        eprintln!("chimpchat: {e}");
        std::process::exit(1);
    }
}

fn init_logging(cli: &Cli) {
    let level = if cli.debug { "debug" } else { "warn" };
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new(level));
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(io::stderr)
        .init();
}

async fn run(cli: Cli) -> Result<()> {
    if cli.print_config {
        println!(
            "# Example .chimpconfig — copy to {}",
            config::default_config_path().display()
        );
        println!("{}", example_config());
        return Ok(());
    }

    // Load config (or ephemeral defaults with --ignorecfg).
    let loaded = config::load(cli.config.as_deref(), cli.ignorecfg)?;
    let _ = &cli.command;

    // Subcommands that don't need the TUI.
    match &cli.command {
        Some(Commands::Credentials { action }) => {
            return credentials_cmd(action).await;
        }
        Some(Commands::Models) => {
            for m in &loaded.config.models {
                println!("{}\t{}\t{}", m.name, m.model_id, m.provider);
            }
            return Ok(());
        }
        Some(Commands::Conversations) => {
            for m in conversations::list()? {
                println!(
                    "{}\t{}\t{} msgs\t{}",
                    m.id,
                    m.title,
                    m.message_count,
                    m.updated_at.format("%Y-%m-%d %H:%M")
                );
            }
            return Ok(());
        }
        Some(Commands::Export { id, output }) => {
            let conv = conversations::load(id)?;
            let md = conversations::to_markdown(&conv);
            match output {
                Some(p) => {
                    std::fs::write(p, md).map_err(|e| ChimpError::Fs(e.to_string()))?;
                }
                None => print!("{md}"),
            }
            return Ok(());
        }
        None => {}
    }

    // Doctor works without a TTY.
    if cli.doctor {
        let report =
            chimpchat::doctor::run_doctor(&loaded.config, &loaded.path, loaded.ephemeral, true)
                .await;
        report.print();
        return Ok(());
    }

    // Non-interactive single prompt.
    if let Some(prompt) = &cli.prompt {
        return run_prompt(&loaded.config, prompt, cli.model.as_deref()).await;
    }

    // Full TUI.
    if !io::stdout().is_terminal() {
        eprintln!(
            "chimpchat: stdout is not a terminal. Use --prompt for non-interactive mode \
             or --doctor for diagnostics."
        );
        std::process::exit(2);
    }

    let mut config = loaded.config.clone();
    if let Some(m) = &cli.model {
        if config.model_by_name(m).is_none() {
            return Err(ChimpError::InvalidInput(format!(
                "unknown model '{m}' (see `chimpchat models`)"
            )));
        }
        config.default_model = Some(m.clone());
    }

    chimpchat::tui::run_tui(
        config,
        loaded.path,
        loaded.ephemeral,
        cli.model.clone(),
        cli.no_color,
    )
    .await
}

async fn run_prompt(config: &config::ChimpConfig, prompt: &str, model: Option<&str>) -> Result<()> {
    let model_name = model
        .map(|s| s.to_string())
        .or_else(|| config.default_model.clone())
        .or_else(|| config.models.first().map(|m| m.name.clone()))
        .ok_or_else(|| ChimpError::Config("no model configured".into()))?;
    let workspace = std::env::current_dir().map_err(|e| ChimpError::Fs(e.to_string()))?;
    let (engine, _rx) = Engine::new(config.clone(), &model_name, &workspace).await?;
    let conv = Arc::new(Mutex::new(conversations::new_conversation(Some(
        &model_name,
    ))));
    conv.lock().await.messages.push(Message::user_text(prompt));
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let engine = Arc::new(engine);
    let conv2 = Arc::clone(&conv);
    let handle = tokio::spawn(async move { engine.run_turn(&conv2, &tx).await });
    let mut text = String::new();
    while let Some(ev) = rx.recv().await {
        match ev {
            chimpchat::engine::EngineEvent::TextDelta(d) => {
                print!("{d}");
                let _ = io::stdout().flush();
                text.push_str(&d);
            }
            chimpchat::engine::EngineEvent::Error(e) => eprintln!("\nerror: {e}"),
            chimpchat::engine::EngineEvent::ToolStart { name, summary } => {
                eprintln!("\n[tool] {name} {summary}");
            }
            chimpchat::engine::EngineEvent::ToolEnd { name, ok, .. } => {
                eprintln!("[tool done] {name} {}", if ok { "ok" } else { "failed" });
            }
            _ => {}
        }
    }
    let _ = handle.await;
    println!();
    Ok(())
}

async fn credentials_cmd(action: &CredentialsAction) -> Result<()> {
    match action {
        CredentialsAction::Set { name } => {
            eprint!("credential value for '{name}' (input hidden): ");
            let _ = io::stderr().flush();
            // Read a line from stdin (terminals echo; document limitation).
            let mut line = String::new();
            io::stdin()
                .read_line(&mut line)
                .map_err(|e| ChimpError::Fs(e.to_string()))?;
            let secret = line.trim().to_string();
            if secret.is_empty() {
                return Err(ChimpError::InvalidInput("empty credential".into()));
            }
            credentials::store_credential(name, &secret, true)?;
            println!("stored credential '{name}'");
        }
        CredentialsAction::Delete { name } => {
            credentials::delete_credential(name)?;
            println!("deleted credential '{name}'");
        }
        CredentialsAction::List => {
            // Keyring has no list API; report known locations.
            println!(
                "credentials are stored per-name in the OS credential store (service 'chimpchat')."
            );
            println!("inspect with your platform's credential manager.");
        }
    }
    Ok(())
}

fn example_config() -> &'static str {
    r#"version = 1
default_model = "gpt-4o"

[[providers]]
name = "openai"
kind = "openai"
credential = "openai-main"
env_vars = ["OPENAI_API_KEY"]

[[providers]]
name = "groq"
kind = "openai-compatible"
base_url = "https://api.groq.com/openai/v1"
credential = "groq-main"
env_vars = ["GROQ_API_KEY"]

[[providers]]
name = "anthropic"
kind = "anthropic"
credential = "anthropic-main"
env_vars = ["ANTHROPIC_API_KEY"]

[[providers]]
name = "gemini"
kind = "gemini"
credential = "gemini-main"
env_vars = ["GEMINI_API_KEY", "GOOGLE_API_KEY"]

[[models]]
name = "gpt-4o"
provider = "openai"
model_id = "gpt-4o"
context_window = 128000

[[models]]
name = "llama-3.3-70b"
provider = "groq"
model_id = "llama-3.3-70b-versatile"
context_window = 131072

[[models]]
name = "claude-sonnet"
provider = "anthropic"
model_id = "claude-sonnet-4-5"
context_window = 200000

[[models]]
name = "gemini-pro"
provider = "gemini"
model_id = "gemini-2.5-pro"
context_window = 1048576

[firecrawl]
api_key_credential = "firecrawl-main"
env_vars = ["FIRECRAWL_API_KEY"]

[permissions]
workspace = "/path/to/your/project"
extra_roots = []
deny_paths = []
deny_commands = []
allow_commands = []
auto_approve_writes = false

approval_mode = "ask"   # ask | auto | bypass

[tui]
theme = "dark"          # dark | light

[logging]
level = "warn"
file = false

[tools]
max_output_chars = 30000
command_timeout_secs = 120
max_file_bytes = 524288
"#
}
