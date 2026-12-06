//! The JSON shapes of side questions and forks (protocol 51).

use neko_protocol::*;
use serde::Serialize;
use serde::de::DeserializeOwned;

fn pinned<T: Serialize + DeserializeOwned + PartialEq + std::fmt::Debug>(value: T, json: &str) {
    let encoded = serde_json::to_string(&value).expect("encodes");
    assert_eq!(encoded, json, "the JSON shape of {value:?}");
    let back: T = serde_json::from_str(&encoded).expect("decodes");
    assert_eq!(back, value);
}

#[test]
fn side_questions_and_forks_round_trip() {
    let t = || TaskId("task_1".into());
    pinned(ClientMessage { id: 1, request: Request::AskSide { task: t(), side: "side_1".into(), question: "Why?".into() } }, r#"{"id":1,"type":"ask_side","task":"task_1","side":"side_1","question":"Why?"}"#);
    pinned(ClientMessage { id: 2, request: Request::CloseSide { task: t(), side: "side_1".into() } }, r#"{"id":2,"type":"close_side","task":"task_1","side":"side_1"}"#);
    pinned(ClientMessage { id: 3, request: Request::ForkThread { task: t(), run: None, summary: false } }, r#"{"id":3,"type":"fork_thread","task":"task_1"}"#);
    pinned(ClientMessage { id: 3, request: Request::ForkThread { task: t(), run: Some(RunId("run_1".into())), summary: true } }, r#"{"id":3,"type":"fork_thread","task":"task_1","run":"run_1","summary":true}"#);
    pinned(Change::SideAnswer { task: t(), side: "side_1".into(), text: "Because.".into(), state: SideState::Done, note: None }, r#"{"type":"side_answer","task":"task_1","side":"side_1","text":"Because.","state":"done"}"#);
    pinned(Change::SideAnswer { task: t(), side: "s".into(), text: String::new(), state: SideState::Failed, note: Some("No.".into()) }, r#"{"type":"side_answer","task":"task_1","side":"s","text":"","state":"failed","note":"No."}"#);
    pinned(
        PartBody::Forked { into: false, thread: TaskId("task_2".into()), title: "Fix login".into(), run: Some(RunId("run_1".into())), at_ms: 5, summary: false, note: None, carried: None },
        r#"{"kind":"forked","into":false,"thread":"task_2","title":"Fix login","run":"run_1","at_ms":5}"#,
    );
    pinned(
        PartBody::Forked { into: true, thread: TaskId("task_2".into()), title: "Fix login".into(), run: None, at_ms: 5, summary: true, note: Some("n".into()), carried: None },
        r#"{"kind":"forked","into":true,"thread":"task_2","title":"Fix login","at_ms":5,"summary":true,"note":"n"}"#,
    );
    assert_eq!(PROTOCOL_VERSION, 53);
}
