//! The browser plugin's requests and replies on the wire (protocol 31): pinned JSON, so a screen and the daemon cannot drift.

use neko_protocol::*;
use serde::Serialize;
use serde::de::DeserializeOwned;

fn pinned<T: Serialize + DeserializeOwned + PartialEq + std::fmt::Debug>(value: T, json: &str) {
    let encoded = serde_json::to_string(&value).expect("encodes");
    assert_eq!(encoded, json, "the JSON shape of {value:?}");
    assert_eq!(serde_json::from_str::<T>(&encoded).expect("decodes"), value);
}

#[test]
fn the_browser_requests_and_replies_round_trip() {
    let t = || TaskId("task_1".into());
    pinned(ClientMessage { id: 1, request: Request::GetBrowser }, r#"{"id":1,"type":"get_browser"}"#);
    pinned(ClientMessage { id: 2, request: Request::SetBrowserOn { on: true } }, r#"{"id":2,"type":"set_browser_on","on":true}"#);
    pinned(ClientMessage { id: 3, request: Request::RemoveBrowser }, r#"{"id":3,"type":"remove_browser"}"#);
    pinned(ClientMessage { id: 4, request: Request::BrowserShot { task: t() } }, r#"{"id":4,"type":"browser_shot","task":"task_1"}"#);
    pinned(ClientMessage { id: 5, request: Request::BrowserTakeOver { task: t() } }, r#"{"id":5,"type":"browser_take_over","task":"task_1"}"#);
    pinned(ClientMessage { id: 6, request: Request::BrowserHandBack { task: t() } }, r#"{"id":6,"type":"browser_hand_back","task":"task_1"}"#);
    pinned(Reply::Browser { browser: BrowserInfo { on: false, chrome: Some("Google Chrome".into()), problem: None, profiles: 2 } }, r#"{"type":"browser","browser":{"on":false,"chrome":"Google Chrome","profiles":2}}"#);
    pinned(
        Reply::BrowserShot {
            shot: BrowserShot { task: t(), state: BrowserState::Taken, cat: Some("miso".into()), url: "https://example.com/".into(), title: "Example Domain".into(), png: Some("iVBOR".into()), at_ms: 9, notice: None },
        },
        r#"{"type":"browser_shot","shot":{"task":"task_1","state":"taken","cat":"miso","url":"https://example.com/","title":"Example Domain","png":"iVBOR","at_ms":9}}"#,
    );
    assert_eq!(PROTOCOL_VERSION, 53);
}
