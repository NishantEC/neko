//! The JSON shapes of recipes and house rules (protocol 52).

use neko_protocol::recipes::{HOUSE_RULES, HouseRules, Recipe};
use neko_protocol::{Choices, PROTOCOL_VERSION, Reply, Request};

#[test]
fn recipes_have_their_words_and_their_json() {
    assert_eq!(PROTOCOL_VERSION, 53);
    assert_eq!(serde_json::to_string(&Recipe::PlanBuildReview).unwrap(), "\"plan_build_review\"");
    assert_eq!(Recipe::default(), Recipe::JustBuild);
    assert!(Recipe::BuildReview.reviews() && !Recipe::JustBuild.reviews() && Recipe::PlanBuildReview.plans() && !Recipe::BuildReview.plans());
    // A thread from before has none, and says nothing of it.
    assert_eq!(serde_json::to_string(&Choices::default()).unwrap(), "{}");
    let c = Choices { recipe: Some(Recipe::BuildReview), ..Default::default() };
    assert_eq!(serde_json::to_string(&c).unwrap(), r#"{"recipe":"build_review"}"#);
    assert!(!c.is_empty());
    let old: Request = serde_json::from_str(r#"{"type":"set_choices","task":"task_1"}"#).unwrap();
    assert!(matches!(old, Request::SetChoices { recipe: None, .. }));
}

#[test]
fn house_rules_are_on_with_neko_text_and_eight_sentences() {
    let r = HouseRules::default();
    assert!(r.on && !r.edited && r.text == HOUSE_RULES);
    assert_eq!(r.for_run(), Some(HOUSE_RULES));
    assert_eq!(HouseRules { on: false, ..r.clone() }.for_run(), None);
    assert_eq!(HouseRules { text: "  ".into(), ..r }.for_run(), None);
    let reply: Reply = serde_json::from_str(&serde_json::to_string(&Reply::HouseRules { rules: HouseRules::default() }).unwrap()).unwrap();
    assert!(matches!(reply, Reply::HouseRules { .. }));
}
