//! "Always" rules in the store: retired when saved for a whole program, one row for the same rule answered twice, and a removal
//! that takes every answer of the rule (docs/knowledge/permissions.md, "Rules by verb").

#[path = "../../../tests/support/scratch.rs"]
mod scratch;

use neko_core::{Core, FixedClock, SequentialIds};
use neko_protocol::{Permission, PermissionId, PermissionState, RunId, TaskId};

fn open(name: &str) -> (Core, std::path::PathBuf) {
    let dir = std::env::temp_dir().join(format!("neko-rules-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let c = Core::open(&dir.join("neko.sqlite3"), Box::new(FixedClock::new(1_764_000_000_000, 1000)), Box::new(SequentialIds::default())).unwrap();
    (c, dir)
}

fn answer(c: &mut Core, task: &TaskId, n: u32, rule: &str, words: &str) -> PermissionId {
    let p = Permission {
        id: PermissionId(format!("perm_{n}")),
        task: task.clone(),
        run: RunId("run_1".into()),
        tool: "Bash".into(),
        title: "Run a command".into(),
        why: String::new(),
        detail: "x".into(),
        destructive: false,
        always: words.into(),
        never: String::new(),
        removed: false,
        state: PermissionState::Pending,
        asked_ms: 1,
        answered_ms: None,
        person: None,
        draft: None,
    };
    c.store.insert_permission(&p, rule, 1).unwrap();
    c.store.settle_permission(&p.id, PermissionState::AlwaysAllowed, 2 + n as i64).unwrap();
    p.id
}

#[test]
fn a_rule_for_a_whole_program_is_retired_and_the_same_rule_twice_is_one() {
    let (mut c, dir) = open("a");
    let (t, _) = c.create_task("Fix it").unwrap();
    let old = answer(&mut c, &t.id, 1, "command:git", "git commands");
    let a = answer(&mut c, &t.id, 2, "command:git status\ncommand:cargo test", "git status and cargo test");
    let b = answer(&mut c, &t.id, 3, "command:cargo test\ncommand:git status", "cargo test and git status");
    let ls = answer(&mut c, &t.id, 4, "command:ls", "ls commands");
    // The old rule no longer applies, and it is not listed as one; the same rule answered twice is one row.
    assert_eq!(c.store.always_rules(&t.id).unwrap().len(), 3, "the retired rule does not apply");
    assert!(!c.store.always_rules(&t.id).unwrap().iter().any(|r| r == "command:git"));
    let listed: Vec<PermissionId> = c.store.rules_of(&t.id).unwrap().into_iter().map(|p| p.id).collect();
    assert_eq!(listed, [a.clone(), ls.clone()]);
    // Its own line says it was retired, and why.
    let line = c.store.get_permission(&old).unwrap().unwrap();
    assert!(line.removed && line.never.contains("retired"), "{line:?}");
    // Removing the rule takes both answers.
    let gone = c.store.remove_rule(&a, 99).unwrap();
    assert_eq!(gone.iter().map(|(p, _)| p.id.clone()).collect::<Vec<_>>(), [a, b]);
    assert!(gone.iter().all(|(p, _)| p.removed));
    assert_eq!(c.store.always_rules(&t.id).unwrap(), ["command:ls"]);
    assert!(c.store.remove_rule(&ls, 100).unwrap().len() == 1);
    assert!(c.store.remove_rule(&ls, 101).unwrap().is_empty(), "a removed rule is gone");
    drop(c);
    scratch::remove(&dir);
}
