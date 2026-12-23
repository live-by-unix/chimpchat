//! ChimpChat — a cross-platform AI agent for your terminal.

pub mod cli;
pub mod commands;
pub mod config;
pub mod conversations;
pub mod credentials;
pub mod doctor;
pub mod engine;
pub mod errors;
pub mod firecrawl;
pub mod markdown;
pub mod paths;
pub mod permissions;
pub mod providers;
pub mod tools;
pub mod tui;

pub const APP_NAME: &str = "chimpchat";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
