use chimpchat::config::{ApprovalMode, PermissionsConfig};
use chimpchat::paths::{PathClass, PathPolicy};
use chimpchat::permissions::{
    classify_command_risk, ApprovalDecision, CommandRisk, OperationClass, PermissionEngine,
};
use std::fs;
use std::path::Path;

fn engine(mode: ApprovalMode) -> (PermissionEngine, tempfile::TempDir) {
    let tmp = tempfile::tempdir().unwrap();
    let ws = tmp.path().join("ws");
    fs::create_dir_all(&ws).unwrap();
    let policy = PathPolicy::new(&ws, &[], &[]).unwrap();
    (
        PermissionEngine::new(mode, PermissionsConfig::default(), policy),
        tmp,
    )
}

#[test]
fn path_traversal_blocked() {
    let (e, _t) = engine(ApprovalMode::Ask);
    assert!(e.policy.ensure_allowed("../etc/passwd").is_err());
    assert!(e.policy.ensure_allowed("a/../../b").is_err());
    assert!(e.policy.ensure_allowed("/etc/passwd").is_err());
}

#[test]
fn symlink_escape_classified_outside() {
    let tmp = tempfile::tempdir().unwrap();
    let ws = tmp.path().join("ws");
    let out = tmp.path().join("out");
    fs::create_dir_all(&ws).unwrap();
    fs::create_dir_all(&out).unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(&out, ws.join("link")).unwrap();
    #[cfg(windows)]
    std::os::windows::fs::symlink_dir(&out, ws.join("link")).unwrap();
    let policy = PathPolicy::new(&ws, &[], &[]).unwrap();
    let (_canon, class) = policy.classify("link/file.txt").unwrap();
    assert_eq!(class, PathClass::Outside);
    assert!(policy.ensure_allowed("link/file.txt").is_err());
}

#[test]
fn deny_paths_blocked() {
    let tmp = tempfile::tempdir().unwrap();
    let ws = tmp.path().join("ws");
    fs::create_dir_all(ws.join(".ssh")).unwrap();
    let policy = PathPolicy::new(&ws, &[], &[".ssh".into()]).unwrap();
    assert!(policy.ensure_allowed(".ssh/id_rsa").is_err());
    let _ = Path::new(&ws);
}

#[test]
fn safe_commands_auto_allowed_in_ask_mode() {
    let (e, _t) = engine(ApprovalMode::Ask);
    for c in ["ls -la", "git status", "cargo test"] {
        let v = e.classify_command(c);
        assert_eq!(e.decide(&v), ApprovalDecision::Allow, "{c}");
    }
}

#[test]
fn normal_commands_ask_in_ask_mode() {
    let (e, _t) = engine(ApprovalMode::Ask);
    let v = e.classify_command("npm run build");
    assert_eq!(e.decide(&v), ApprovalDecision::Ask);
}

#[test]
fn auto_mode_allows_normal_but_not_dangerous() {
    let (e, _t) = engine(ApprovalMode::Auto);
    let normal = e.classify_command("npm run build");
    assert_eq!(e.decide(&normal), ApprovalDecision::Allow);
    let danger = e.classify_command("sudo rm -rf /");
    assert_eq!(e.decide(&danger), ApprovalDecision::Ask);
}

#[test]
fn bypass_still_asks_for_dangerous_and_destructive() {
    let (e, _t) = engine(ApprovalMode::Bypass);
    let danger = e.classify_command("mkfs.ext4 /dev/sda");
    assert_eq!(e.decide(&danger), ApprovalDecision::Ask);
    let del = e.classify_delete("foo.txt", false).unwrap();
    assert_eq!(e.decide(&del), ApprovalDecision::Ask);
}

#[test]
fn writes_ask_in_ask_mode() {
    let (e, _t) = engine(ApprovalMode::Ask);
    let v = e.classify_write("newfile.txt", false).unwrap();
    assert_eq!(v.class, OperationClass::Write);
    assert_eq!(e.decide(&v), ApprovalDecision::Ask);
}

#[test]
fn writes_allowed_in_auto() {
    let (e, _t) = engine(ApprovalMode::Auto);
    let v = e.classify_write("newfile.txt", false).unwrap();
    assert_eq!(e.decide(&v), ApprovalDecision::Allow);
}

#[test]
fn delete_outside_root_is_destructive() {
    let (e, _t) = engine(ApprovalMode::Bypass);
    let v = e.classify_delete("/etc/hostname", false).unwrap();
    assert_eq!(v.class, OperationClass::Destructive);
}

#[test]
fn command_risk_classification() {
    assert_eq!(
        classify_command_risk("sudo apt update", &PermissionsConfig::default()),
        CommandRisk::Dangerous
    );
    assert_eq!(
        classify_command_risk("dd if=/dev/zero of=/tmp/x", &PermissionsConfig::default()),
        CommandRisk::Dangerous
    );
    assert_eq!(
        classify_command_risk("ls", &PermissionsConfig::default()),
        CommandRisk::Safe
    );
    assert_eq!(
        classify_command_risk("cargo build --release", &PermissionsConfig::default()),
        CommandRisk::Safe
    );
}
