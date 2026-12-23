//! Slash-command registry and dispatch tests.

use chimpchat::commands::{self, CommandEnv, CommandOutcome, FileRef};
use chimpchat::config::{ApprovalMode, ChimpConfig};
use chimpchat::conversations::{self, Conversation, ConversationMeta};
use chimpchat::providers::Message;
use std::path::{Path, PathBuf};

struct Harness {
    config: ChimpConfig,
    config_path: PathBuf,
    conv: Conversation,
    refs: Vec<FileRef>,
    workspace: PathBuf,
    undo: Vec<Vec<Message>>,
    redo: Vec<Vec<Message>>,
    requested: Option<String>,
    new_conv: bool,
    bypass: bool,
    out: String,
}

impl Harness {
    fn new(workspace: &Path) -> Self {
        Harness {
            config: ChimpConfig::default(),
            config_path: workspace.join(".chimpconfig"),
            conv: Conversation {
                meta: ConversationMeta {
                    id: "test".into(),
                    title: String::new(),
                    created_at: chrono::Utc::now(),
                    updated_at: chrono::Utc::now(),
                    model: None,
                    message_count: 0,
                },
                messages: vec![],
            },
            refs: vec![],
            workspace: workspace.to_path_buf(),
            undo: vec![],
            redo: vec![],
            requested: None,
            new_conv: false,
            bypass: false,
            out: String::new(),
        }
    }

    fn run(&mut self, input: &str) -> CommandOutcome {
        self.out.clear();
        let mut env = CommandEnv {
            config: &mut self.config,
            config_path: &self.config_path,
            config_ephemeral: true,
            conv: &mut self.conv,
            engine: None,
            refs: &mut self.refs,
            workspace: &self.workspace,
            undo_stack: &mut self.undo,
            redo_stack: &mut self.redo,
            requested_model: &mut self.requested,
            new_conversation_requested: &mut self.new_conv,
            bypass_armed: &mut self.bypass,
            output: &mut self.out,
        };
        commands::run(input, &mut env).unwrap()
    }

    fn output(&self) -> &str {
        &self.out
    }
}

#[test]
fn registry_has_all_required_commands() {
    let names: Vec<&str> = commands::registry().iter().map(|c| c.name).collect();
    for required in [
        "help",
        "config",
        "modelnow",
        "reference",
        "auto",
        "bypass",
        "models",
        "providers",
        "history",
        "clear",
        "compact",
        "tokens",
        "cost",
        "permissions",
        "tools",
        "web",
        "files",
        "terminal",
        "export",
        "theme",
        "doctor",
        "version",
        "status",
        "reset",
        "undo",
        "redo",
        "copy",
        "new",
        "resume",
        "rename",
        "search",
        "settings",
        "shortcuts",
        "feedback",
        "quit",
        "exit",
    ] {
        assert!(names.contains(&required), "missing command: {required}");
    }
    let mut sorted = names.clone();
    sorted.sort();
    sorted.dedup();
    assert_eq!(sorted.len(), names.len());
}

#[test]
fn non_command_passthrough() {
    let tmp = tempfile::tempdir().unwrap();
    let mut h = Harness::new(tmp.path());
    let r = h.run("hello world");
    assert!(matches!(r, CommandOutcome::NotACommand));
}

#[test]
fn help_lists_commands() {
    let tmp = tempfile::tempdir().unwrap();
    let mut h = Harness::new(tmp.path());
    h.run("/help");
    let out = h.output().to_string();
    assert!(out.contains("/help"));
    assert!(out.contains("/bypass"));
    assert!(out.contains("/reference"));
}

#[test]
fn unknown_command_suggests() {
    let tmp = tempfile::tempdir().unwrap();
    let mut h = Harness::new(tmp.path());
    h.run("/hlep");
    assert!(h.output().contains("help"), "{}", h.output());
}

#[test]
fn undo_redo_roundtrip() {
    let tmp = tempfile::tempdir().unwrap();
    let mut h = Harness::new(tmp.path());
    h.conv.messages = vec![Message::user_text("q"), Message::assistant_text("a")];
    h.undo.push(vec![]); // snapshot before exchange
    h.run("/undo");
    assert!(h.conv.messages.is_empty());
    h.run("/redo");
    assert_eq!(h.conv.messages.len(), 2);
}

#[test]
fn reference_add_file() {
    let tmp = tempfile::tempdir().unwrap();
    std::fs::write(tmp.path().join("doc.txt"), "referenced content").unwrap();
    let mut h = Harness::new(tmp.path());
    h.run("/reference add doc.txt");
    assert_eq!(h.refs.len(), 1);
    assert!(h.refs[0]
        .content
        .as_deref()
        .unwrap()
        .contains("referenced content"));
    let ctx = commands::refs_context(&h.refs);
    assert!(ctx.contains("referenced content"));
}

#[test]
fn bypass_requires_double_confirm() {
    let tmp = tempfile::tempdir().unwrap();
    let mut h = Harness::new(tmp.path());
    h.run("/bypass");
    assert_ne!(h.config.approval_mode, ApprovalMode::Bypass);
    h.run("/bypass");
    assert_eq!(h.config.approval_mode, ApprovalMode::Bypass);
}

#[test]
fn auto_toggles_mode() {
    let tmp = tempfile::tempdir().unwrap();
    let mut h = Harness::new(tmp.path());
    h.run("/auto");
    assert_eq!(h.config.approval_mode, ApprovalMode::Auto);
    h.run("/auto");
    assert_eq!(h.config.approval_mode, ApprovalMode::Ask);
}

#[test]
fn quit_emits_marker() {
    let tmp = tempfile::tempdir().unwrap();
    let mut h = Harness::new(tmp.path());
    h.run("/quit");
    assert!(h.output().contains("__QUIT__"));
}

#[test]
fn model_switch_requests_model() {
    let tmp = tempfile::tempdir().unwrap();
    let mut h = Harness::new(tmp.path());
    h.config.models.push(chimpchat::config::ModelConfig {
        name: "m2".into(),
        provider: "p".into(),
        model_id: "m2-id".into(),
        context_window: None,
        price_input_per_mtok: None,
        price_output_per_mtok: None,
        capabilities: Default::default(),
    });
    h.config.providers.push(chimpchat::config::ProviderConfig {
        name: "p".into(),
        kind: chimpchat::config::ProviderKind::OpenAiCompatible,
        base_url: None,
        credential: None,
        env_vars: vec![],
        headers: vec![],
        timeout_secs: None,
        no_stream: false,
    });
    h.run("/modelnow m2");
    assert_eq!(h.requested.as_deref(), Some("m2"));
}

#[test]
fn conversation_persistence_smoke() {
    // save/load via the real conversations dir (uses uuid ids; cleans up).
    let mut conv = conversations::new_conversation(None);
    conv.messages.push(Message::user_text("persist me"));
    conversations::save(&conv).unwrap();
    let loaded = conversations::load(&conv.meta.id).unwrap();
    assert_eq!(loaded.messages.len(), 1);
    conversations::delete(&conv.meta.id).unwrap();
}
