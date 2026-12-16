//! The shapes of the usage messages are pinned (protocol 45): a change here is a change to the contract's version.

use neko_protocol::*;
use serde::Serialize;
use serde::de::DeserializeOwned;

fn pinned<T: Serialize + DeserializeOwned + PartialEq + std::fmt::Debug>(value: T, json: &str) {
    let encoded = serde_json::to_string(&value).expect("encodes");
    assert_eq!(encoded, json, "the JSON shape of {value:?}");
    let back: T = serde_json::from_str(&encoded).expect("decodes");
    assert_eq!(back, value);
}

fn window() -> LimitWindow {
    LimitWindow { account: "default".into(), kind: "five_hour".into(), utilization: Some(0.62), status: "allowed".into(), resets_at_ms: Some(1_764_010_000_000), seen_ms: 1_764_000_000_000 }
}

const WINDOW_JSON: &str = r#"{"kind":"five_hour","utilization":0.62,"status":"allowed","resets_at_ms":1764010000000,"seen_ms":1764000000000}"#;

#[test]
fn the_requests_and_replies_have_these_shapes() {
    pinned(ClientMessage { id: 1, request: Request::GetUsage { from_ms: 5 } }, r#"{"id":1,"type":"get_usage","from_ms":5}"#);
    pinned(ClientMessage { id: 2, request: Request::GetThreadUsage { task: TaskId("task_a".into()) } }, r#"{"id":2,"type":"get_thread_usage","task":"task_a"}"#);
    pinned(ClientMessage { id: 3, request: Request::GetLimits }, r#"{"id":3,"type":"get_limits"}"#);
    pinned(Reply::Limits { limits: vec![window()] }, &format!(r#"{{"type":"limits","limits":[{WINDOW_JSON}]}}"#));
    pinned(
        ServerMessage::Event { revision: 4, change: Change::LimitsChanged { limits: vec![window()] } },
        &format!(r#"{{"kind":"event","revision":4,"change":{{"type":"limits_changed","limits":[{WINDOW_JSON}]}}}}"#),
    );
}

#[test]
fn a_window_that_only_gave_a_status_has_no_share_in_it() {
    let w = LimitWindow { utilization: None, resets_at_ms: None, status: "rejected".into(), ..window() };
    pinned(w, r#"{"kind":"five_hour","status":"rejected","seen_ms":1764000000000}"#);
}

#[test]
fn a_report_and_a_threads_totals() {
    let sum = UsageSum { runs: 2, input_tokens: 100, output_tokens: 50, cache_read_tokens: 900, cache_write_tokens: 10, cost_usd: Some(0.5), api_equivalent: true };
    let report = UsageReport {
        from_ms: 7,
        total: sum.clone(),
        kittens: UsageSum::default(),
        side: UsageSum::default(),
        projects: vec![ProjectUsage {
            workspace: "default".into(),
            name: "General".into(),
            threads: vec![ThreadUsage { task: TaskId("task_a".into()), title: "T".into(), own: sum.clone(), kittens: vec![KittenUsage { task: TaskId("task_b".into()), title: "K".into(), number: Some("1".into()), sum: UsageSum::default() }], side: UsageSum::default() }],
        }],
        limits: vec![],
        by_model: vec![],
    };
    let json = serde_json::to_string(&Reply::Usage { report: report.clone() }).unwrap();
    assert!(json.starts_with(r#"{"type":"usage","report":{"from_ms":7,"total":{"runs":2,"input_tokens":100,"output_tokens":50,"cache_read_tokens":900,"cache_write_tokens":10,"cost_usd":0.5,"api_equivalent":true}"#), "{json}");
    assert_eq!(serde_json::from_str::<Reply>(&json).unwrap(), Reply::Usage { report });
    let totals = ThreadTotals { task: TaskId("task_a".into()), sum, kittens: UsageSum::default(), side: UsageSum::default() };
    assert_eq!(serde_json::from_str::<Reply>(&serde_json::to_string(&Reply::ThreadUsage { totals: totals.clone() }).unwrap()).unwrap(), Reply::ThreadUsage { totals });
}

#[test]
fn the_model_costs_have_these_shapes() {
    pinned(ClientMessage { id: 1, request: Request::GetModelCosts { from_ms: 7 } }, r#"{"id":1,"type":"get_model_costs","from_ms":7}"#);
    let sum = UsageSum { runs: 3, input_tokens: 1, output_tokens: 2, cache_read_tokens: 0, cache_write_tokens: 0, cost_usd: Some(0.12), api_equivalent: true };
    let m = ModelUsage { model: "sonnet".into(), sum, costed_runs: 3 };
    pinned(
        Reply::ModelCosts { from_ms: 7, models: vec![m] },
        r#"{"type":"model_costs","from_ms":7,"models":[{"model":"sonnet","sum":{"runs":3,"input_tokens":1,"output_tokens":2,"cache_read_tokens":0,"cache_write_tokens":0,"cost_usd":0.12,"api_equivalent":true},"costed_runs":3}]}"#,
    );
}

#[test]
fn a_models_family_is_its_key_and_the_average_needs_three_costed_runs() {
    assert_eq!(usage::model_key("claude-sonnet-4-5-20250929"), "sonnet");
    assert_eq!(usage::model_key("Opus"), "opus");
    assert_eq!(usage::model_key("claude-haiku-4"), "haiku");
    assert_eq!(usage::model_key(" something-else "), "something-else");
    let mut m = ModelUsage { model: "haiku".into(), sum: UsageSum { runs: 4, cost_usd: Some(0.2), ..Default::default() }, costed_runs: 2 };
    assert_eq!(m.average_cost(), None, "four runs but only two said what they cost");
    m.costed_runs = 4;
    assert_eq!(m.average_cost(), Some(0.05));
    m.sum.cost_usd = None;
    assert_eq!(m.average_cost(), None, "no reported cost, no average");
}
