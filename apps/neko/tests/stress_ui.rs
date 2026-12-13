//! UI abuse (stress, 2026-12-13), headless: the Sidebar lab on Extreme with places, presets, counts, widths and looks flipped as fast
//! as frames go, closed mid-interaction; the window resized between 760 and 1600 points every frame; light and dark toggled
//! mid-animation. Nothing may panic, and no frame may take long.

mod support;
use std::time::Instant;

use neko_app::sidebar_lab::{Look, Preset};
use neko_app::state::App;
use rune::{Key, KeyEvent, Mods, Runtime};
use support::{runtime, scenes};

fn scene(name: &str) -> fn(&mut App) {
    scenes().iter().find(|s| s.0 == name).unwrap().1
}

/// A small, fixed pseudo-random sequence (no dependency, the same every run).
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n.max(1)
    }
}

fn frame(rt: &mut Runtime<App>, worst: &mut f64) {
    let t = Instant::now();
    rt.frame(0.016);
    *worst = worst.max(t.elapsed().as_secs_f64() * 1000.0);
}

#[test]
fn the_lab_survives_every_control_flipped_as_fast_as_frames_go_and_closing_mid_interaction() {
    let mut rt = runtime((1280.0, 800.0), false, scene("threads-pinned"));
    let mut rng = Rng(0x5eed_1ab);
    // Each place's first frame lays out text never seen before (0.8 to 2 s in a debug build, measured 2026-12-13): warm them first,
    // so the frames below measure the flipping.
    rt.update(|s, _| s.toggle_lab());
    for p in ["home", "cats", "needs-you", "threads"] {
        rt.update(move |s, _| {
            if let Some(l) = s.lab.as_mut() {
                l.apply_preset(Preset::Extreme);
                l.rail = p.to_owned();
            }
        });
        rt.frame(0.016);
    }
    rt.update(|s, _| s.toggle_lab());
    let mut worst = 0.0f64;
    let mut worst_at = String::new();
    let started = Instant::now();
    for round in 0..6 {
        rt.update(|s, _| {
            if s.lab.is_none() {
                s.toggle_lab();
            }
            if let Some(l) = s.lab.as_mut() {
                l.apply_preset(Preset::Extreme);
            }
        });
        for _ in 0..80 {
            let pick = rng.below(9);
            let (a, b) = (rng.next(), rng.next());
            rt.update(move |s, _| {
                match pick {
                    0 => {
                        if let Some(l) = s.lab.as_mut() {
                            l.rail = ["home", "cats", "needs-you", "threads", "project:acme-api"][(a % 5) as usize].to_owned();
                        }
                    }
                    1 => {
                        if let Some(l) = s.lab.as_mut() {
                            l.apply_preset(Preset::ALL[(a % 4) as usize]);
                        }
                    }
                    2 => {
                        if let Some(l) = s.lab.as_mut() {
                            l.counts.set((a % 8) as usize, (b % 120) as usize);
                            l.regenerate();
                        }
                    }
                    3 => {
                        if let Some(l) = s.lab.as_mut() {
                            // As far as the overlay's steppers go (20, 40, 8).
                            l.projects = (a % 21) as usize;
                            l.threads_per = (b % 41) as usize;
                            l.cats = (a % 9) as usize;
                            l.long_titles = b % 2 == 0;
                            l.regenerate();
                        }
                    }
                    4 => s.lab_width([760.0, 900.0, 1200.0, 1600.0][(a % 4) as usize]),
                    5 => s.lab_look([Look::Light, Look::Dark, Look::System][(a % 3) as usize]),
                    6 => {
                        if let Some(l) = s.lab.as_mut() {
                            let n = l.data.threads.len().max(1);
                            l.selected = Some(format!("t-{}", a as usize % n));
                            l.page = [None, Some(neko_app::sidebar::model::Place::Rounds), Some(neko_app::sidebar::model::Place::Usage)][(b % 3) as usize];
                            l.filter = ["all", "cats", "project:acme-api"][(a % 3) as usize].to_owned();
                            l.compact = b % 3 == 0;
                            l.toggle_fold(["project:acme-api", "more:acme-api", "clowder:miso", "rest", "all-threads"][(a % 5) as usize]);
                        }
                    }
                    7 => {
                        if let Some(l) = s.lab.as_mut() {
                            l.set_fold_all(a % 2 == 0);
                            l.seed = b;
                            l.regenerate();
                        }
                    }
                    _ => s.toggle_lab(),
                }
            });
            let before = worst;
            frame(&mut rt, &mut worst);
            if worst > before {
                worst_at = format!("action {pick} ({a}, {b}) in round {round}");
            }
        }
        // Close it mid-interaction, with the pointer held down over the sidebar.
        rt.pointer_down(120.0, 300.0);
        rt.key(KeyEvent { key: Key::Command('l'), mods: Mods { cmd: true, alt: true, shift: true, ..Mods::default() } });
        frame(&mut rt, &mut worst);
        rt.pointer_move(400.0, 500.0);
        rt.pointer_up(400.0, 500.0);
        frame(&mut rt, &mut worst);
        assert!(round < 100);
    }
    rt.update(|s, _| s.lab = None);
    for _ in 0..10 {
        frame(&mut rt, &mut worst);
    }
    assert!(rt.elements().iter().any(|e| e.key.as_deref() == Some("sidebar-root")), "the real sidebar is back");
    assert_eq!(rt.state.sends_tried.get(), 0, "the lab sent nothing");
    println!("lab: 500 changes in {:.1} s, worst frame {worst:.1} ms at {worst_at}", started.elapsed().as_secs_f64());
    assert!(worst < 1500.0, "worst frame {worst:.0} ms");
}

#[test]
fn resizing_between_760_and_1600_every_frame_and_flipping_dark_mid_animation_holds() {
    let mut worst = 0.0f64;
    let mut rng = Rng(0xd1ce);
    for name in ["task-working", "cat-suggested-needs", "threads-pinned", "review-open", "settings-cats"] {
        let Some(&(_, sc)) = scenes().iter().find(|s| s.0 == name) else { continue };
        let mut rt = runtime((1200.0, 800.0), false, sc);
        for i in 0..120 {
            let w = 760.0 + rng.below(841) as f32;
            let h = 520.0 + rng.below(500) as f32;
            rt.set_viewport((w, h), 2.0);
            if i % 7 == 0 {
                rt.set_system_dark(i % 14 == 0);
            }
            frame(&mut rt, &mut worst);
        }
        rt.set_viewport((760.0, 600.0), 2.0);
        for _ in 0..30 {
            frame(&mut rt, &mut worst);
        }
        let tree = rt.elements();
        assert!(!tree.is_empty(), "{name}: something is drawn");
    }
    println!("resize: worst frame {worst:.1} ms");
    assert!(worst < 1500.0, "worst frame {worst:.0} ms");
}

#[test]
#[ignore = "a measurement"]
fn measure_each_lab_place_first_and_again() {
    let mut rt = runtime((1280.0, 800.0), false, scene("threads-pinned"));
    rt.update(|s, _| {
        s.toggle_lab();
        if let Some(l) = s.lab.as_mut() {
            l.apply_preset(Preset::Extreme);
        }
    });
    for pass in 0..3 {
        for o in ["home", "cats", "needs-you", "threads"] {
            rt.update(move |s, _| {
                if let Some(l) = s.lab.as_mut() {
                    l.rail = o.to_owned();
                }
            });
            let mut w = 0.0;
            frame(&mut rt, &mut w);
            let mut w2 = 0.0;
            for _ in 0..5 {
                frame(&mut rt, &mut w2);
            }
            println!("pass {pass} place {o:?}: first frame {w:.0} ms, next five worst {w2:.0} ms");
        }
    }
}
