//! What every app test shares: a headless runtime of the real app on a scene, and walking the accessibility tree.
#![allow(dead_code)]

#[path = "../../../../tests/support/scratch.rs"]
pub mod scratch;

use neko_app::state::App;
use neko_protocol::{Changes, Part, PartBody, PartId, RunId, RunUndo, ToolState, UndoState};
use rune::{Env, Key, KeyEvent, Mods, Runtime};

/// The window shapes every scene is checked at: wide, and the smallest (where the sidebar has folded).
pub const SIZES: [(f32, f32); 2] = [(1200.0, 800.0), (760.0, 560.0)];

/// The real app, headless, at `size`, in light or dark, with `scene` applied and the layout settled.
pub fn runtime(size: (f32, f32), dark: bool, scene: fn(&mut App)) -> Runtime<App> {
    let mut rt = neko_app::test_app().headless_runtime(size, Env::new(dark, 2.0));
    rt.update(move |s, _| scene(s));
    settle(&mut rt);
    rt
}

/// A new Neko has no cats (store 37). A test of what cats do starts from the store an older Neko left, with miso, mochi and tofu in it:
/// the debug daemon puts them there (`--seed-starter-cats`) before the app starts it.
pub fn seed_starter_cats(daemon: &std::path::Path, data: &std::path::Path) {
    let done = std::process::Command::new(daemon).arg("--data-dir").arg(data).arg("--seed-starter-cats").output().expect("the daemon seeds the starter cats");
    assert!(done.status.success(), "{}", String::from_utf8_lossy(&done.stderr));
}

pub fn settle(rt: &mut Runtime<App>) {
    for _ in 0..4 {
        rt.frame(0.0);
    }
}

pub fn scenes() -> &'static [neko_app::scenes::Scene] {
    neko_app::scenes::SCENES
}

/// How many tests a sweep over every scene is cut into (`scene_shards!`): the sweeps are CPU-bound, so as one test each would keep a
/// single core busy for as long as the whole sweep takes while the rest of the machine idles; as eight they run side by side.
pub const SHARDS: usize = 8;

/// The scenes of shard `k` of [`SHARDS`]: scene `i` belongs to shard `i % SHARDS`, so every scene is in exactly one.
pub fn shard(k: usize) -> impl Iterator<Item = &'static neko_app::scenes::Scene> + Clone {
    scenes().iter().skip(k).step_by(SHARDS)
}

/// The names of every scene across all the shards, for the test that the shards cover the scenes exactly once.
pub fn sharded_names() -> Vec<&'static str> {
    (0..SHARDS).flat_map(|k| shard(k).map(|s| s.0)).collect()
}

/// A sweep over the scenes as `SHARDS` tests (`name::shard_0` ... `name::shard_7`), each running `fn name(shard: usize)` over its own
/// slice (`for &(name, scene) in shard(k)`) with the same assertions per scene, and `name::shards_cover_every_scene_exactly_once`,
/// which holds that nothing is left out or run twice. Under nextest each is a process of its own, spread over every core.
#[macro_export]
macro_rules! scene_shards {
    ($name:ident) => {
        #[allow(non_snake_case)]
        mod $name {
            #[test]
            fn shard_0() {
                super::$name(0)
            }
            #[test]
            fn shard_1() {
                super::$name(1)
            }
            #[test]
            fn shard_2() {
                super::$name(2)
            }
            #[test]
            fn shard_3() {
                super::$name(3)
            }
            #[test]
            fn shard_4() {
                super::$name(4)
            }
            #[test]
            fn shard_5() {
                super::$name(5)
            }
            #[test]
            fn shard_6() {
                super::$name(6)
            }
            #[test]
            fn shard_7() {
                super::$name(7)
            }
            #[test]
            fn shards_cover_every_scene_exactly_once() {
                const _: () = assert!($crate::support::SHARDS == 8, "scene_shards! writes eight shard tests");
                let mut seen = $crate::support::sharded_names();
                let all: Vec<&str> = $crate::support::scenes().iter().map(|s| s.0).collect();
                assert_eq!(seen.len(), all.len(), "a scene is in no shard or in two");
                seen.sort_unstable();
                let mut want = all;
                want.sort_unstable();
                assert_eq!(seen, want, "the shards hold exactly the scenes");
                assert!(want.windows(2).all(|w| w[0] != w[1]), "scene names are unique, so a name says which scene failed");
            }
        }
    };
}

pub fn press(rt: &mut Runtime<App>, key: Key, mods: Mods) {
    rt.key(KeyEvent { key, mods });
    rt.frame(0.0);
    rt.frame(0.0);
}

pub fn tab(rt: &mut Runtime<App>, back: bool) {
    press(rt, Key::Tab, Mods { shift: back, ..Mods::default() });
}

pub fn click(rt: &mut Runtime<App>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no element keyed {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.0);
    rt.frame(0.0);
}

/// Every node of the accessibility tree, with its parent's index.
pub fn nodes(tree: &serde_json::Value) -> Vec<(Option<usize>, serde_json::Value)> {
    fn walk(v: &serde_json::Value, parent: Option<usize>, out: &mut Vec<(Option<usize>, serde_json::Value)>) {
        let me = out.len();
        let mut flat = v.clone();
        if let Some(o) = flat.as_object_mut() {
            o.remove("children");
        }
        out.push((parent, flat));
        for c in v.get("children").and_then(|c| c.as_array()).into_iter().flatten() {
            walk(c, Some(me), out);
        }
    }
    let mut out = Vec::new();
    walk(tree, None, &mut out);
    out
}

/// What every element says of itself to VoiceOver beyond its name (a menu row's hint, a row's count): the tree's descriptions.
pub fn descriptions(rt: &Runtime<App>) -> Vec<String> {
    nodes(&rt.accessibility_json()).iter().map(|(_, n)| str_of(n, "description").to_owned()).filter(|d| !d.is_empty()).collect()
}

pub fn str_of<'a>(v: &'a serde_json::Value, k: &str) -> &'a str {
    v.get(k).and_then(|x| x.as_str()).unwrap_or("")
}

pub fn has(v: &serde_json::Value, list: &str, item: &str) -> bool {
    v.get(list).and_then(|a| a.as_array()).is_some_and(|a| a.iter().any(|x| x.as_str() == Some(item)))
}

/// The thread of the scene open now made `runs` runs long: each a line of the person's, a thought, a step and an answer.
pub fn long_book(s: &mut App, runs: i64) {
    let id = s.open.clone().expect("a scene with a thread open");
    let now = s.now_ms;
    let book = s.books.get_mut(&id).expect("its book");
    let template = book.runs[0].clone();
    book.runs.clear();
    book.parts.clear();
    let t0 = now - runs * 120_000;
    let mut seq = 0;
    for i in 0..runs {
        let at = t0 + i * 120_000;
        let run_id = RunId(format!("run_{i}"));
        let mut run = template.clone();
        run.id = run_id.clone();
        run.started_ms = at;
        run.ended_ms = Some(at + 60_000);
        run.undo = Some(RunUndo { state: UndoState::Applied, why: None, changes: Some(Changes { files: 2, added: 9, removed: 3, generated: 0 }), commits: 0, committed: false, head: None });
        run.changes = Some(Changes { files: 2, added: 9, removed: 3, generated: 0 });
        book.runs.push(run);
        let bodies = [
            PartBody::Person { text: format!("Step {i}: tidy the notes.") },
            PartBody::Thinking { text: "Looking at the notes first.".into(), done: true },
            PartBody::Tool { call: format!("call_{i}"), name: "Read".into(), summary: "notes.md".into(), input: "{}".into(), output: Some("# Notes".into()), state: ToolState::Done, exit: None },
            PartBody::Agent { text: format!("Tidied the notes of step {i}."), done: true },
        ];
        for (k, body) in bodies.into_iter().enumerate() {
            seq += 1;
            let at_ms = at + k as i64 * 10_000;
            book.parts.push(Part { id: PartId(format!("part_{i}_{k}")), task: id.clone(), run: Some(run_id.clone()), seq, at_ms, ended_ms: Some(at_ms + 1000), body });
        }
    }
}
