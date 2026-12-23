//! Command-line interface definition (Clap).

use clap::{Parser, Subcommand};
use std::path::PathBuf;

#[derive(Parser, Debug)]
#[command(
    name = "chimpchat",
    version,
    about = "ChimpChat — your terminal. Your models. Your agent.",
    long_about = "ChimpChat is a cross-platform AI agent for your terminal. \
                  Chat with multiple AI providers, research the web, create \
                  and edit files, and execute commands through a secure, \
                  extensible Rust TUI."
)]
pub struct Cli {
    /// Launch using the specified model (display name from config).
    #[arg(long, value_name = "MODEL")]
    pub model: Option<String>,

    /// Use a custom configuration file instead of the default
    /// `.chimpconfig`.
    #[arg(long, value_name = "PATH")]
    pub config: Option<PathBuf>,

    /// Ignore `.chimpconfig` completely: no stored providers, models, or
    /// credentials are loaded or modified. Clean temporary defaults are
    /// used; configure providers explicitly (env vars or /config).
    #[arg(long)]
    pub ignorecfg: bool,

    /// Disable color output.
    #[arg(long)]
    pub no_color: bool,

    /// Enable diagnostic logging (writes to stderr and the log file).
    #[arg(long)]
    pub debug: bool,

    /// Run diagnostics and exit (works without a TTY).
    #[arg(long)]
    pub doctor: bool,

    /// Print a sample configuration file to stdout and exit.
    #[arg(long)]
    pub print_config: bool,

    /// Non-interactive prompt: send PROMPT to the model and print the
    /// response to stdout, then exit.
    #[arg(long, value_name = "PROMPT")]
    pub prompt: Option<String>,

    #[command(subcommand)]
    pub command: Option<Commands>,
}

#[derive(Subcommand, Debug)]
pub enum Commands {
    /// Manage credentials in the OS credential store.
    Credentials {
        #[command(subcommand)]
        action: CredentialsAction,
    },
    /// List configured providers and models.
    Models,
    /// Export a conversation to Markdown.
    Export {
        /// Conversation ID (use `chimpchat conversations` to list).
        id: String,
        /// Output file (default: stdout).
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// List stored conversations.
    Conversations,
}

#[derive(Subcommand, Debug)]
pub enum CredentialsAction {
    /// Store a credential interactively (hidden prompt).
    Set { name: String },
    /// Delete a stored credential.
    Delete { name: String },
    /// List credential names (never values).
    List,
}
