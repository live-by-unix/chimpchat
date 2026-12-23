use chimpchat::config::{ApprovalMode, PermissionsConfig};
use chimpchat::paths::PathPolicy;
use chimpchat::permissions::{
    ApprovalDecision, OperationClass, PermissionEngine, PermissionVerdict,
};
use chimpchat::tools::{self, ToolContext, ToolInvocation};
use serde_json::json;
use std::sync::Arc;
use std::time::Duration;

fn make_ctx(dir: &std::path::Path, mode: ApprovalMode) -> ToolContext {
    let policy = PathPolicy::new(dir, &[], &[]).unwrap();
    let engine = PermissionEngine::new(mode, PermissionsConfig::default(), policy);
    ToolContext {
        permissions: engine,
        max_output_chars: 10_000,
        command_timeout_secs: 5,
        max_file_bytes: 1024 * 1024,
        approval: Arc::new(|_v: PermissionVerdict| Box::pin(async { ApprovalDecision::Allow })),
        firecrawl: None,
    }
}

fn deny_ctx(dir: &std::path::Path) -> ToolContext {
    let policy = PathPolicy::new(dir, &[], &[]).unwrap();
    let engine = PermissionEngine::new(ApprovalMode::Ask, PermissionsConfig::default(), policy);
    ToolContext {
        permissions: engine,
        max_output_chars: 10_000,
        command_timeout_secs: 5,
        max_file_bytes: 1024 * 1024,
        approval: Arc::new(|_v| Box::pin(async { ApprovalDecision::Deny })),
        firecrawl: None,
    }
}

fn inv(name: &str, args: serde_json::Value) -> ToolInvocation {
    ToolInvocation {
        id: "t1".into(),
        name: name.into(),
        arguments: args,
    }
}

#[tokio::test]
async fn write_and_read_file() {
    let tmp = tempfile::tempdir().unwrap();
    let ctx = make_ctx(tmp.path(), ApprovalMode::Auto);
    let out = tools::dispatch(
        &ctx,
        &inv(
            "write_file",
            json!({"path": "hello.txt", "content": "hi there"}),
        ),
    )
    .await;
    assert!(!out.is_error, "{}", out.content);
    assert!(tmp.path().join("hello.txt").exists());

    let out = tools::dispatch(&ctx, &inv("read_file", json!({"path": "hello.txt"}))).await;
    assert!(!out.is_error);
    assert!(out.content.contains("hi there"));
}

#[tokio::test]
async fn edit_file_replaces_once() {
    let tmp = tempfile::tempdir().unwrap();
    std::fs::write(tmp.path().join("f.txt"), "foo bar foo").unwrap();
    let ctx = make_ctx(tmp.path(), ApprovalMode::Auto);
    let out = tools::dispatch(
        &ctx,
        &inv(
            "edit_file",
            json!({"path": "f.txt", "old_string": "foo", "new_string": "baz"}),
        ),
    )
    .await;
    assert!(out.is_error); // appears twice
    let out = tools::dispatch(
        &ctx,
        &inv(
            "edit_file",
            json!({"path": "f.txt", "old_string": "bar", "new_string": "qux"}),
        ),
    )
    .await;
    assert!(!out.is_error, "{}", out.content);
    assert_eq!(
        std::fs::read_to_string(tmp.path().join("f.txt")).unwrap(),
        "foo qux foo"
    );
}

#[tokio::test]
async fn path_traversal_write_blocked() {
    let tmp = tempfile::tempdir().unwrap();
    let ws = tmp.path().join("ws");
    std::fs::create_dir_all(&ws).unwrap();
    let ctx = deny_ctx(&ws);
    let out = tools::dispatch(
        &ctx,
        &inv("write_file", json!({"path": "../evil.txt", "content": "x"})),
    )
    .await;
    assert!(out.is_error);
    assert!(!tmp.path().join("evil.txt").exists());
    // And even if approved, nothing may be written outside the workspace
    // when the user declines — verified above. Additionally confirm the
    // classification is Destructive.
    let policy = PathPolicy::new(&ws, &[], &[]).unwrap();
    let engine = PermissionEngine::new(ApprovalMode::Bypass, PermissionsConfig::default(), policy);
    let v = engine.classify_write("../evil.txt", false).unwrap();
    assert_eq!(v.class, OperationClass::Destructive);
}

#[tokio::test]
async fn delete_requires_recursive_for_dirs() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path().join("subdir");
    std::fs::create_dir_all(&d).unwrap();
    std::fs::write(d.join("f"), "x").unwrap();
    let ctx = make_ctx(tmp.path(), ApprovalMode::Auto);
    let out = tools::dispatch(&ctx, &inv("delete_path", json!({"path": "subdir"}))).await;
    assert!(out.is_error);
    let out = tools::dispatch(
        &ctx,
        &inv("delete_path", json!({"path": "subdir", "recursive": true})),
    )
    .await;
    assert!(!out.is_error, "{}", out.content);
    assert!(!d.exists());
}

#[tokio::test]
async fn delete_denied_when_user_denies() {
    let tmp = tempfile::tempdir().unwrap();
    let f = tmp.path().join("victim.txt");
    std::fs::write(&f, "data").unwrap();
    let ctx = deny_ctx(tmp.path());
    let out = tools::dispatch(&ctx, &inv("delete_path", json!({"path": "victim.txt"}))).await;
    assert!(out.is_error);
    assert!(f.exists());
}

#[tokio::test]
async fn cannot_delete_workspace_root() {
    let tmp = tempfile::tempdir().unwrap();
    let ctx = make_ctx(tmp.path(), ApprovalMode::Bypass);
    let out = tools::dispatch(
        &ctx,
        &inv("delete_path", json!({"path": ".", "recursive": true})),
    )
    .await;
    assert!(out.is_error);
    assert!(tmp.path().exists());
}

#[tokio::test]
async fn run_command_executes() {
    let tmp = tempfile::tempdir().unwrap();
    let ctx = make_ctx(tmp.path(), ApprovalMode::Auto);
    let out = tools::dispatch(
        &ctx,
        &inv("run_command", json!({"command": "echo hello-chimp"})),
    )
    .await;
    assert!(!out.is_error, "{}", out.content);
    assert!(out.content.contains("hello-chimp"));
}

#[tokio::test]
async fn run_command_captures_failure() {
    let tmp = tempfile::tempdir().unwrap();
    let ctx = make_ctx(tmp.path(), ApprovalMode::Auto);
    let out = tools::dispatch(&ctx, &inv("run_command", json!({"command": "false"}))).await;
    // `false` isn't in safe list → Normal → auto-allowed in Auto mode; exit 1.
    assert!(out.is_error);
    assert!(out.content.contains("exit code: 1"));
}

#[tokio::test]
async fn command_timeout_kills_process() {
    let tmp = tempfile::tempdir().unwrap();
    let ctx = make_ctx(tmp.path(), ApprovalMode::Auto);
    let start = std::time::Instant::now();
    let out = tools::dispatch(
        &ctx,
        &inv(
            "run_command",
            json!({"command": "sleep 30", "timeout_secs": 1}),
        ),
    )
    .await;
    assert!(start.elapsed() < Duration::from_secs(10));
    assert!(out.content.contains("timed out"), "{}", out.content);
}

#[tokio::test]
async fn dangerous_command_denied_without_approval() {
    let tmp = tempfile::tempdir().unwrap();
    let ctx = deny_ctx(tmp.path());
    let out = tools::dispatch(
        &ctx,
        &inv("run_command", json!({"command": "sudo rm -rf /"})),
    )
    .await;
    assert!(out.is_error);
    assert!(out.content.contains("denied"));
}

#[tokio::test]
async fn dangerous_command_allowed_when_approved() {
    let tmp = tempfile::tempdir().unwrap();
    // `echo` disguised danger test: use a dangerous-classified but harmless
    // command — "curl" is classified dangerous; use it with approval allow.
    let ctx = make_ctx(tmp.path(), ApprovalMode::Ask);
    // Ask mode + dangerous → Ask → our allow callback approves.
    let out = tools::dispatch(
        &ctx,
        &inv("run_command", json!({"command": "curl --version"})),
    )
    .await;
    // curl may not exist; check it ran (not denied).
    assert!(!out.content.contains("denied by"), "{}", out.content);
}

#[tokio::test]
async fn binary_file_read_refused() {
    let tmp = tempfile::tempdir().unwrap();
    let mut bytes = vec![0u8; 100];
    bytes[50] = 1;
    std::fs::write(tmp.path().join("bin.dat"), &bytes).unwrap();
    let ctx = make_ctx(tmp.path(), ApprovalMode::Auto);
    let out = tools::dispatch(&ctx, &inv("read_file", json!({"path": "bin.dat"}))).await;
    assert!(out.is_error);
    assert!(out.content.contains("binary"));
}

#[tokio::test]
async fn list_dir_and_search() {
    let tmp = tempfile::tempdir().unwrap();
    std::fs::write(tmp.path().join("a.rs"), "fn main() {}\nlet x = 1;").unwrap();
    std::fs::create_dir_all(tmp.path().join("sub")).unwrap();
    std::fs::write(tmp.path().join("sub/b.txt"), "hello world").unwrap();
    let ctx = make_ctx(tmp.path(), ApprovalMode::Auto);

    let out = tools::dispatch(&ctx, &inv("list_dir", json!({}))).await;
    assert!(!out.is_error);
    assert!(out.content.contains("a.rs"));

    let out = tools::dispatch(&ctx, &inv("search_files", json!({"pattern": "hello"}))).await;
    assert!(!out.is_error);
    assert!(out.content.contains("b.txt"));
}

#[tokio::test]
async fn output_truncation() {
    let tmp = tempfile::tempdir().unwrap();
    let ctx = make_ctx(tmp.path(), ApprovalMode::Auto);
    let big = "x".repeat(50_000);
    let out = tools::dispatch(
        &ctx,
        &inv("write_file", json!({"path": "big.txt", "content": big})),
    )
    .await;
    assert!(out.content.len() <= 10_500);
}
