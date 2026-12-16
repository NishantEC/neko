//! Gemini CLI as the third runtime (protocol 59, docs/knowledge/gemini.md): the shapes that are new.

use neko_protocol::*;

#[test]
fn gemini_as_the_third_runtime_round_trips() {
    assert_eq!(PROTOCOL_VERSION, 59);
    let add = ClientMessage { id: 1, request: Request::AddAccount { name: "Work".into(), folder: None, runtime: Some("gemini".into()) } };
    let json = r#"{"id":1,"type":"add_account","name":"Work","runtime":"gemini"}"#;
    assert_eq!(serde_json::to_string(&add).unwrap(), json);
    assert_eq!(serde_json::from_str::<ClientMessage>(json).unwrap(), add);
    assert_eq!(accounts::default_of("gemini"), Some("gemini-default"));
    assert_eq!(accounts::runtime_words("gemini"), "Gemini");
    assert_eq!(accounts::proposed_folder_for("gemini", "Work", "/Users/example"), "/Users/example/.gemini-work");
    let own = accounts::Account { id: accounts::GEMINI_DEFAULT.into(), name: "Gemini".into(), runtime: "gemini".into(), folder: None, signed_in: None, login: None, threads: 0, out_until_ms: None, created_ms: 0, projects: Vec::new(), cats: Vec::new() };
    assert!(own.is_default(), "Gemini's own account has no folder of Neko's, like the other two");
}
