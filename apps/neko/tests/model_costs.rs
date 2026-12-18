//! The Model chip's menu says what each model has cost you (docs/knowledge/composer.md, "What each model has cost") and the Usage page
//! splits its Tokens card by model (docs/knowledge/usage.md). Drawn from scenes: no daemon.

mod support;
use neko_app::state::App;
use rune::Runtime;
use support::*;

fn scene(name: &str) -> fn(&mut App) {
    scenes().iter().find(|s| s.0 == name).unwrap_or_else(|| panic!("no scene {name}")).1
}

fn texts(rt: &Runtime<App>) -> Vec<String> {
    rt.elements().into_iter().filter_map(|e| e.text.clone()).collect()
}

fn has_key(rt: &Runtime<App>, key: &str) -> bool {
    rt.elements().iter().any(|e| e.key.as_deref() == Some(key))
}

#[test]
fn the_menu_shows_each_models_sentence_and_its_own_average_in_light_dark_and_narrow() {
    for (size, dark) in [((1200.0, 800.0), false), ((1200.0, 800.0), true), ((760.0, 560.0), false)] {
        let rt = runtime(size, dark, scene("model-menu"));
        let t = texts(&rt);
        // One line a row: the average at the row's right, the sentence and the whole figure said on hover and to VoiceOver.
        let d = descriptions(&rt);
        assert!(t.iter().any(|x| x == "$0.04"), "Sonnet's average at its right: {t:?}");
        assert!(d.iter().any(|x| x == "Strong at most work, and quick. About $0.04 a run \u{b7} 23 runs, last 30 days."), "{d:?}");
        assert_eq!(d.iter().filter(|x| x.ends_with("Not enough runs to say yet.")).count(), 2, "two runs of Opus and none of Haiku: {d:?}");
        assert!(!t.iter().any(|x| x.starts_with("Not enough runs")), "too few runs show no figure, not a line: {t:?}");
        assert!(d.iter().any(|x| x.ends_with("a subscription isn't charged per run.")), "the footnote, on Compare: {d:?}");
        assert!(has_key(&rt, "chip-model-compare"));
        let all = t.join("\n");
        assert!(!all.contains("per 1M") && !all.contains("$/MTok"), "no list price: {all}");
    }
}

#[test]
fn compare_opens_usage_on_thirty_days_with_the_split_by_model() {
    let mut rt = runtime((1200.0, 1400.0), false, scene("model-menu"));
    click(&mut rt, "chip-model-compare");
    settle(&mut rt);
    rt.update(|s, _| {
        assert!(s.usage_open, "Usage is open");
        assert_eq!(s.usage_range, neko_app::usage::Range::Month, "the same 30 days the menu's figures are from");
        assert!(s.composer.chip_open.is_none());
    });
}

#[test]
fn the_by_model_rows_add_up_to_the_totals_on_the_page() {
    let rt = runtime((1200.0, 1600.0), false, scene("usage"));
    assert!(has_key(&rt, "usage-by-model"), "the split is on the page");
    let (mut tokens, mut runs, mut cost) = (0u64, 0u32, 0.0f64);
    let mut report = None;
    let mut rt = rt;
    rt.update(|s, _| report = s.usage.clone());
    let report = report.unwrap();
    for m in &report.by_model {
        tokens += m.sum.total_tokens();
        runs += m.sum.runs;
        cost += m.sum.cost_usd.unwrap_or(0.0);
        assert!(has_key(&rt, &format!("usage-model-{}", m.model)), "a row for {}", m.model);
    }
    let side_runs = report.side.runs;
    let side_tokens = report.side.total_tokens();
    assert_eq!(runs, report.total.runs - side_runs, "side questions have no model of their own");
    assert_eq!(tokens, report.total.total_tokens() - side_tokens);
    let total_cost = report.total.cost_usd.unwrap() - report.side.cost_usd.unwrap_or(0.0);
    assert!((cost - total_cost).abs() < 1e-6, "{cost} vs {total_cost}");
}
