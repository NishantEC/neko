//! Attachments, `@` and `/` in the composer (docs/knowledge/composer.md, "Attachments, @ and /"), on scenes: chips and their names,
//! removal, drop and paste, the limits in words, the menus and their keys, and the words for No project. What reaches the agent is
//! checked against a real daemon in `crates/neko-daemon/tests/attach.rs`.

mod support;
use neko_app::attach::Insert;
use neko_app::scenes::attach::placeholder_png;
use neko_app::state::App;
use rune::{Key, Mods, Runtime};
use support::*;

fn scene(name: &str) -> fn(&mut App) {
    scenes().iter().find(|s| s.0 == name).unwrap_or_else(|| panic!("no scene {name}")).1
}

fn has_key(rt: &Runtime<App>, key: &str) -> bool {
    rt.elements().iter().any(|e| e.key.as_deref() == Some(key))
}

fn node(rt: &Runtime<App>, key: &str) -> serde_json::Value {
    nodes(&rt.accessibility_json()).into_iter().map(|(_, n)| n).find(|n| str_of(n, "key") == key).unwrap_or_else(|| panic!("{key} is not in the tree"))
}

fn plain() -> Mods {
    Mods::default()
}

fn temp(name: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("neko-attach-test-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn chips_have_names_and_removal_renumbers_the_pictures() {
    let mut rt = runtime((1200.0, 800.0), false, scene("attach-chips"));
    assert_eq!(str_of(&node(&rt, "attach-chip-1"), "name"), "Image 1, screenshot.png");
    assert_eq!(str_of(&node(&rt, "attach-chip-2"), "name"), "Image 2, after-change.jpg");
    assert_eq!(str_of(&node(&rt, "attach-chip-3"), "name"), "brief.pdf");
    assert_eq!(str_of(&node(&rt, "attach-remove-1"), "name"), "Image 1, screenshot.png, remove");
    assert!(has_key(&rt, "reply-attach"), "the + is in the toolbar");
    click(&mut rt, "attach-remove-1");
    assert_eq!(rt.state.drafts().len(), 2, "the first picture is gone");
    assert_eq!(str_of(&node(&rt, "attach-chip-2"), "name"), "Image 1, after-change.jpg", "the next picture is Image 1 now");
}

#[test]
fn the_larger_picture_shows_while_the_pointer_is_on_a_chip() {
    let rt = runtime((1200.0, 800.0), false, scene("attach-chip-hover"));
    assert!(has_key(&rt, "attach-preview"));
    assert!(!has_key(&runtime((1200.0, 800.0), false, scene("attach-chips")), "attach-preview"));
}

#[test]
fn a_drop_attaches_pictures_and_files_and_a_paste_attaches_a_picture() {
    let mut rt = runtime((1200.0, 800.0), false, scene("composer-idle"));
    let dir = temp("drop");
    let (png, txt) = (dir.join("shot.png"), dir.join("notes.txt"));
    std::fs::write(&png, placeholder_png(320, 200)).unwrap();
    std::fs::write(&txt, "notes").unwrap();
    rt.drop_files(vec![png.clone(), txt.clone()], Some((600.0, 300.0)));
    settle(&mut rt);
    let drafts = rt.state.drafts().to_vec();
    assert_eq!(drafts.len(), 2, "{drafts:?}");
    assert!(drafts[0].image && drafts[0].thumb.is_some(), "a dropped png has its picture");
    assert!(!drafts[1].image);
    assert_eq!(str_of(&node(&rt, "attach-chip-1"), "name"), "Image 1, shot.png");
    rt.update(|s, _| s.attach_png(&placeholder_png(64, 40)));
    settle(&mut rt);
    assert_eq!(str_of(&node(&rt, "attach-chip-3"), "name"), "Image 2, Pasted image.png");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn what_is_too_big_is_refused_in_words_and_never_becomes_a_chip() {
    let mut rt = runtime((1200.0, 800.0), false, scene("composer-idle"));
    let dir = temp("big");
    let huge = dir.join("huge.bin");
    std::fs::File::create(&huge).unwrap().set_len(neko_protocol::attach::MAX_FILE_BYTES + 1).unwrap();
    let big = dir.join("big.png");
    std::fs::File::create(&big).unwrap().set_len(neko_protocol::attach::MAX_IMAGE_BYTES + 1).unwrap();
    rt.update(|s, _| s.attach_paths(&[huge, big]));
    assert!(rt.state.drafts().is_empty());
    assert!(rt.state.notice.as_deref().is_some_and(|n| n.contains("5 MB")), "{:?}", rt.state.notice);
    let words = |rt: &mut Runtime<App>, f: &std::path::Path| {
        rt.update(|s, _| s.attach_paths(&[f.to_path_buf()]));
        rt.state.notice.clone().unwrap_or_default()
    };
    assert!(words(&mut rt, &dir.join("huge.bin")).contains("20 MB"));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_at_menu_lists_files_threads_and_skills_and_picking_makes_one_token() {
    let mut rt = runtime((1200.0, 800.0), false, scene("mention-menu"));
    let open = rt.state.attach_open().expect("the menu is open");
    let sections: Vec<&str> = open.items.iter().map(|i| i.section).collect();
    assert!(sections.contains(&"Files") && sections.contains(&"Skills"), "{sections:?}");
    assert_eq!(str_of(&node(&rt, "reply-mentions-list"), "role"), "list-box");
    assert_eq!(str_of(&node(&rt, "reply-mentions-0"), "role"), "list-box-option");
    press(&mut rt, Key::Down, plain());
    assert_eq!(rt.state.attach.highlight, 1, "Down moves");
    press(&mut rt, Key::Up, plain());
    assert_eq!(rt.state.attach.highlight, 0);
    press(&mut rt, Key::Enter, plain());
    assert!(rt.state.composer.sends.is_empty(), "Return picked: it did not send");
    let e = rt.state.reply_box().unwrap();
    assert_eq!(e.pills().count(), 1, "{:?}", e.text);
    assert_eq!(neko_app::attach::expand(e), "Look at @src/composer.rs ");
    assert!(rt.state.attach_open().is_none(), "the menu closed");
}

#[test]
fn escape_closes_the_menu_and_keeps_the_words() {
    let mut rt = runtime((1200.0, 800.0), false, scene("mention-menu"));
    press(&mut rt, Key::Escape, plain());
    assert!(rt.state.attach_open().is_none());
    assert_eq!(rt.state.reply_box().unwrap().text, "Look at @comp");
}

#[test]
fn with_no_project_files_and_skills_say_to_add_one_and_return_still_sends() {
    let mut rt = runtime((1200.0, 800.0), false, scene("mention-no-project"));
    let open = rt.state.attach_open().expect("the menu is open for threads");
    assert_eq!(open.note.as_deref(), Some(neko_app::attach::NO_PROJECT));
    assert!(open.items.iter().all(|i| i.section == "Threads"));
    assert!(has_key(&rt, "reply-mentions-note"));
    // Nothing of the daemon's to pick but threads: a menu with only a note takes no key.
    rt.update(|s, _| {
        s.attach.fetched.as_mut().unwrap().task.0.push('x');
        s.tasks.clear();
    });
    let open = rt.state.attach_open();
    assert!(open.is_none() || open.as_ref().unwrap().items.is_empty());
    rt.update(|s, _| {
        let k = rune::KeyEvent { key: Key::Enter, mods: Mods::default() };
        assert!(!s.attach_key(&k), "no row to pick: Return is the box's own");
    });
}

#[test]
fn the_slash_menu_lists_neko_commands_and_skills_and_picking_types_the_command() {
    let mut rt = runtime((1200.0, 800.0), false, scene("slash-menu"));
    let open = rt.state.attach_open().expect("open");
    let labels: Vec<String> = open.items.iter().map(|i| i.label.clone()).collect();
    assert_eq!(&labels[..2], ["plan", "side"], "Neko's own first: {labels:?}");
    assert!(labels.contains(&"review".to_owned()) && labels.contains(&"deploy".to_owned()), "{labels:?}");
    assert!(open.items.iter().all(|i| matches!(i.insert, Insert::Words(_))));
    assert!(open.items.iter().filter(|i| i.label == "review").all(|i| i.detail.as_deref() == Some("Review the diff like a careful colleague")), "each shows its line");
    press(&mut rt, Key::Down, plain());
    press(&mut rt, Key::Down, plain());
    press(&mut rt, Key::Enter, plain());
    assert_eq!(rt.state.reply_box().unwrap().text, "/review ");
    assert!(rt.state.attach_open().is_none(), "a typed command with its space closes the menu");
}

#[test]
fn menu_rows_keep_their_whole_name_and_wrap_a_long_description_to_two_lines() {
    for width in [760.0, 1200.0] {
        let rt = runtime((width, 800.0), false, scene("slash-menu"));
        let open = rt.state.attach_open().expect("open");
        let at = open.items.iter().position(|i| i.label == "compare-versions").expect("the long skill");
        let find = |k: String| rt.elements().into_iter().find(|e| e.key.as_deref() == Some(k.as_str())).unwrap_or_else(|| panic!("{k}"));
        let name = find(format!("reply-commands-{at}-name"));
        let detail = find(format!("reply-commands-{at}-detail"));
        // Not cut to one line: the description is two lines tall (about 2 x 18) and the name is one line, whole.
        assert!(detail.rect[3] > 30.0 && detail.rect[3] < 40.0, "two lines at {width}: height {}", detail.rect[3]);
        assert!(name.rect[3] < 26.0, "the name stays on one line at {width}: {}", name.rect[3]);
        assert!(name.text.as_deref() == Some("/compare-versions"), "the name is whole: {:?}", name.text);
        assert!(detail.rect[2] > 250.0, "the description has room: {}", detail.rect[2]);
    }
}

#[test]
fn an_unknown_slash_word_has_no_menu_so_return_sends_it_as_typed() {
    let mut rt = runtime((1200.0, 800.0), false, scene("slash-menu"));
    rt.update(|s, _| {
        let mut e = rune::TextEdit::new("/zzz");
        e.focused = true;
        let end = e.text.len();
        e.set_selection(end, end);
        let id = s.open.clone().unwrap();
        s.replies.insert(id, e);
    });
    settle(&mut rt);
    assert!(rt.state.attach_open().is_none(), "nothing matches: no menu");
    rt.update(|s, _| {
        let k = rune::KeyEvent { key: Key::Enter, mods: Mods::default() };
        assert!(!s.attach_key(&k));
    });
}

#[test]
fn a_token_stands_in_the_box_and_a_sent_picture_stands_under_its_words() {
    let rt = runtime((1200.0, 800.0), false, scene("mention-token"));
    assert_eq!(rt.state.reply_box().unwrap().pills().count(), 1);
    let sent = runtime((1200.0, 800.0), false, scene("attach-sent"));
    assert!(sent.elements().iter().any(|e| e.key.as_deref().is_some_and(|k| k.ends_with("-attachments"))), "the picture and file under the words");
    let texts: Vec<String> = nodes(&sent.accessibility_json()).into_iter().map(|(_, n)| str_of(&n, "name").to_owned()).collect();
    assert!(texts.iter().all(|t| !t.contains("[Image #1:")), "the attachment lines are not read as words");
}

#[test]
fn the_composer_keeps_its_room_with_chips_and_a_menu_at_every_size() {
    for size in SIZES {
        for name in ["attach-chips", "mention-menu", "slash-menu", "attach-sent"] {
            let rt = runtime(size, false, scene(name));
            assert!(has_key(&rt, "reply-submit"), "{name} at {size:?}");
        }
    }
}

#[test]
fn new_thread_takes_attachments_too() {
    let mut rt = runtime((1200.0, 800.0), false, scene("attach-new-thread"));
    assert_eq!(str_of(&node(&rt, "attach-chip-1"), "name"), "Image 1, screenshot.png");
    assert!(has_key(&rt, "reply-attach"), "the + is in New thread's box");
    assert!(rt.state.has_drafts());
    click(&mut rt, "attach-remove-1");
    assert_eq!(rt.state.drafts().len(), 1);
    // A drop attaches here as well.
    let dir = temp("home-drop");
    let png = dir.join("shot.png");
    std::fs::write(&png, placeholder_png(320, 200)).unwrap();
    rt.drop_files(vec![png], Some((600.0, 300.0)));
    settle(&mut rt);
    assert_eq!(rt.state.drafts().len(), 2);
    let _ = std::fs::remove_dir_all(dir);
    // The menu lists the chosen project's files and picking makes one token in the box.
    let mut rt = runtime((1200.0, 800.0), false, scene("mention-new-thread"));
    assert!(rt.state.attach_open().is_some_and(|o| o.items.iter().any(|i| i.section == "Files")));
    press(&mut rt, Key::Enter, plain());
    assert_eq!(rt.state.draft.pills().count(), 1, "{:?}", rt.state.draft.text);
    assert!(rt.state.creating.is_none(), "Return picked: it started nothing");
}

#[test]
fn a_jpeg_has_a_picture_on_its_chip_like_a_png() {
    let mut buf = Vec::new();
    let img = image::RgbImage::from_fn(300, 180, |x, y| image::Rgb([(x % 255) as u8, (y % 255) as u8, 90]));
    image::codecs::jpeg::JpegEncoder::new(&mut buf).encode_image(&img).unwrap();
    let th = neko_app::attach::thumb_of(&buf).expect("a JPEG is made small too");
    assert!(th.w <= 192 && th.h <= 192 && th.w > 100);
    assert!(neko_app::attach::thumb_of(b"not a picture").is_none());
}
