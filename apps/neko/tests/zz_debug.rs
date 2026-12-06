mod support;
use rune::{Key, Mods};
use support::*;
#[test]
fn dbg() {
    let mut rt = runtime((1200.0, 800.0), false, scenes().iter().find(|s| s.0 == "settings-shortcuts").unwrap().1);
    settle(&mut rt);
    click(&mut rt, "shortcut-neko-pin-edit");
    press(&mut rt, Key::Command('j'), Mods { cmd: true, ctrl: true, ..Mods::default() });
    settle(&mut rt);
    eprintln!("chord {:?} rec {:?}", rt.state.keymap.chord("neko-pin"), rt.state.keys_ui.recording);
    for e in rt.elements() {
        if let Some(k) = &e.key {
            if k.starts_with("shortcut-neko-pin") {
                eprintln!("{k} {:?}", e.rect);
            }
        }
    }
    click(&mut rt, "shortcut-neko-pin-reset");
    eprintln!("after {:?} confirm {:?}", rt.state.keymap.chord("neko-pin"), rt.state.confirm.is_some());
}
