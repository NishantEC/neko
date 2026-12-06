//! The JSON shapes of attachments and mentions (protocol 49).

use neko_protocol::attach::{AttachmentIn, Described, Mentions};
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
fn attachments_and_mentions_round_trip() {
    pinned(
        ClientMessage {
            id: 3,
            request: Request::FollowUpAttached {
                task: TaskId("task_1".into()),
                words: "See Image #1".into(),
                mode: None,
                attachments: vec![AttachmentIn { name: "shot.png".into(), path: None, data: Some("AAEC".into()) }, AttachmentIn { name: "a.txt".into(), path: Some("/Users/example/a.txt".into()), data: None }],
            },
        },
        r##"{"id":3,"type":"follow_up_attached","task":"task_1","words":"See Image #1","attachments":[{"name":"shot.png","data":"AAEC"},{"name":"a.txt","path":"/Users/example/a.txt"}]}"##,
    );
    pinned(ClientMessage { id: 4, request: Request::GetMentions { task: Some(TaskId("task_1".into())), workspace: None, query: "comp".into() } }, r#"{"id":4,"type":"get_mentions","task":"task_1","query":"comp"}"#);
    pinned(
        Reply::Mentions { mentions: Mentions { project: true, files: vec!["src/main.rs".into()], file_count: 3, skills: vec![], commands: vec![Described { name: "review".into(), description: "Review the diff".into(), source: "project".into() }] } },
        r#"{"type":"mentions","mentions":{"project":true,"files":["src/main.rs"],"file_count":3,"commands":[{"name":"review","description":"Review the diff","source":"project"}]}}"#,
    );
}
