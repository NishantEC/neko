//! Codex as the second runtime (protocol 58, docs/knowledge/codex.md): the shapes that are new.

use neko_protocol::*;
use serde::Serialize;
use serde::de::DeserializeOwned;

fn pinned<T: Serialize + DeserializeOwned + PartialEq + std::fmt::Debug>(value: T, json: &str) {
    assert_eq!(serde_json::to_string(&value).unwrap(), json);
    assert_eq!(serde_json::from_str::<T>(json).unwrap(), value);
}

#[test]
fn codex_as_the_second_runtime_round_trips() {
    assert_eq!(PROTOCOL_VERSION, 59);
    // An account is added on a runtime; none says Claude, as every older message did.
    pinned(ClientMessage { id: 1, request: Request::AddAccount { name: "Work".into(), folder: None, runtime: Some("codex".into()) } }, r#"{"id":1,"type":"add_account","name":"Work","runtime":"codex"}"#);
    pinned(ClientMessage { id: 2, request: Request::AddAccount { name: "Work".into(), folder: None, runtime: None } }, r#"{"id":2,"type":"add_account","name":"Work"}"#);
    // A runtime lists the models it has.
    pinned(
        RuntimeInfo {
            id: "codex".into(),
            name: "Codex".into(),
            found: true,
            version: Some("0.177.4".into()),
            signed_in: Some(true),
            login: None,
            sign_in: "codex login".into(),
            install: "npm install -g @openai/codex".into(),
            supported: true,
            rules: None,
            effort: true,
            models: vec![ModelChoice { id: "gpt-x".into(), name: "GPT-X".into(), line: String::new() }],
        },
        r#"{"id":"codex","name":"Codex","found":true,"version":"0.177.4","signed_in":true,"sign_in":"codex login","install":"npm install -g @openai/codex","supported":true,"effort":true,"models":[{"id":"gpt-x","name":"GPT-X"}]}"#,
    );
    assert_eq!(accounts::default_of("codex"), Some("codex-default"));
    assert_eq!(accounts::default_of("claude"), Some("default"));
    assert_eq!(accounts::default_of("unknown"), None);
    assert_eq!(accounts::proposed_folder_for("codex", "Work", "/Users/example"), "/Users/example/.codex-work");
    assert_eq!(accounts::proposed_folder("Work", "/Users/example"), "/Users/example/.claude-work");
}
