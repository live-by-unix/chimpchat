use chimpchat::conversations::{self, Conversation};
use chimpchat::providers::{ContentBlock, Message, Role};

fn sample_conv() -> Conversation {
    let mut c = conversations::new_conversation(Some("test-model"));
    c.meta.title = "Test Chat".into();
    c.messages = vec![
        Message::system("sys prompt"),
        Message::user_text("hello"),
        Message {
            role: Role::Assistant,
            content: vec![
                ContentBlock::text("hi!"),
                ContentBlock::ToolUse {
                    id: "t1".into(),
                    name: "read_file".into(),
                    input: serde_json::json!({"path": "a.txt"}),
                },
            ],
            tool_call_id: None,
            name: None,
        },
        Message::tool_result("t1", "contents", false),
    ];
    c
}

#[test]
fn save_load_roundtrip() {
    // Point conversations dir at a temp location via env override is not
    // supported; use the real config dir but unique id — acceptable for
    // tests since ids are uuid.
    let conv = sample_conv();
    conversations::save(&conv).unwrap();
    let loaded = conversations::load(&conv.meta.id).unwrap();
    assert_eq!(loaded.meta.title, "Test Chat");
    assert_eq!(loaded.messages.len(), 4);
    assert!(matches!(
        loaded.messages[2].content[1],
        ContentBlock::ToolUse { .. }
    ));
    conversations::delete(&conv.meta.id).unwrap();
}

#[test]
fn list_and_delete() {
    let mut conv = sample_conv();
    conv.meta.id = format!("test-{}", uuid::Uuid::new_v4());
    conversations::save(&conv).unwrap();
    let list = conversations::list().unwrap();
    assert!(list.iter().any(|m| m.id == conv.meta.id));
    conversations::delete(&conv.meta.id).unwrap();
    assert!(conversations::load(&conv.meta.id).is_err());
}

#[test]
fn export_markdown() {
    let conv = sample_conv();
    let md = conversations::to_markdown(&conv);
    assert!(md.contains("# Test Chat"));
    assert!(md.contains("hello"));
    assert!(md.contains("read_file"));
}

#[test]
fn auto_title_from_first_user_message() {
    let mut conv = conversations::new_conversation(None);
    conv.messages
        .push(Message::user_text("what is the meaning of life?"));
    conversations::auto_title(&mut conv);
    assert!(conv.meta.title.contains("meaning of life"));
}

#[test]
fn path_sanitization_in_conv_id() {
    // conv_path sanitizes; load of weird id should not traverse.
    let _ = conversations::load("../../etc/passwd").unwrap_err();
}
