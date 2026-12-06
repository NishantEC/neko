//! The attachment and menu scenes (docs/knowledge/composer.md, "Attachments, @ and /"): chips above the box, the larger picture on
//! hover, the `@` menu over a project and over No project, the `/` menu, and a sent message with its picture. Placeholder data only: the
//! pictures are made here, drawn with flat shapes.

use neko_protocol::attach::{Described, Mentions};
use neko_protocol::{PartBody, TaskId};
use rune::TextEdit;

use crate::attach::{Draft, Fetched, Src, thumb_of};
use crate::state::App;

fn crc(bytes: &[u8]) -> u32 {
    let mut c = 0xffff_ffffu32;
    for b in bytes {
        c ^= u32::from(*b);
        for _ in 0..8 {
            c = if c & 1 == 1 { 0xedb8_8320 ^ (c >> 1) } else { c >> 1 };
        }
    }
    !c
}

fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    out.extend((data.len() as u32).to_be_bytes());
    let mut body = kind.to_vec();
    body.extend(data);
    out.extend(&body);
    out.extend(crc(&body).to_be_bytes());
}

/// A PNG of a placeholder window (a title bar, a sidebar, lines of text and a red button), `w` by `h`: what a pasted screenshot is in
/// the scenes and tests. Stored (not compressed), which is all a PNG needs to be one.
pub fn placeholder_png(w: u32, h: u32) -> Vec<u8> {
    let mut raw = Vec::with_capacity(((w * 4 + 1) * h) as usize);
    for y in 0..h {
        raw.push(0);
        for x in 0..w {
            let (fx, fy) = (x as f32 / w as f32, y as f32 / h as f32);
            let px = if fy < 0.12 {
                [0x2f, 0x3a, 0x4c, 255]
            } else if fx < 0.22 {
                [0xe6, 0xe9, 0xee, 255]
            } else if (0.72..0.9).contains(&fx) && (0.74..0.86).contains(&fy) {
                [0xd6, 0x45, 0x45, 255]
            } else if (fy * 14.0) as u32 % 3 == 1 && (0.3..0.7).contains(&fx) {
                [0x9a, 0xa3, 0xb2, 255]
            } else {
                [0xfa, 0xfb, 0xfc, 255]
            };
            raw.extend(px);
        }
    }
    encode_rgba(w, h, &raw)
}

/// A PNG from filtered scanlines (`raw`: a filter byte, then `w` RGBA pixels, for each row), stored uncompressed.
fn encode_rgba(w: u32, h: u32, raw: &[u8]) -> Vec<u8> {
    let mut z = vec![0x78, 0x01];
    let blocks: Vec<&[u8]> = raw.chunks(65_535).collect();
    for (i, b) in blocks.iter().enumerate() {
        z.push(u8::from(i + 1 == blocks.len()));
        z.extend((b.len() as u16).to_le_bytes());
        z.extend((!(b.len() as u16)).to_le_bytes());
        z.extend(*b);
    }
    let (mut a, mut bsum) = (1u32, 0u32);
    for v in raw {
        a = (a + u32::from(*v)) % 65_521;
        bsum = (bsum + a) % 65_521;
    }
    z.extend(((bsum << 16) | a).to_be_bytes());
    let mut png = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
    let mut head = Vec::new();
    head.extend(w.to_be_bytes());
    head.extend(h.to_be_bytes());
    head.extend([8, 6, 0, 0, 0]);
    chunk(&mut png, b"IHDR", &head);
    chunk(&mut png, b"IDAT", &z);
    chunk(&mut png, b"IEND", &[]);
    png
}

/// A red square with `word` in white block letters (A, C, E, M and the rest of a small set), for a check that a model can read it.
pub fn word_png(word: &str, side: u32) -> Vec<u8> {
    const FONT: &[(char, [&str; 7])] = &[
        ('A', ["01110", "10001", "10001", "11111", "10001", "10001", "10001"]),
        ('C', ["01110", "10001", "10000", "10000", "10000", "10001", "01110"]),
        ('E', ["11111", "10000", "10000", "11110", "10000", "10000", "11111"]),
        ('M', ["10001", "11011", "10101", "10101", "10001", "10001", "10001"]),
    ];
    let glyphs: Vec<&[&str; 7]> = word.chars().filter_map(|c| FONT.iter().find(|(f, _)| *f == c.to_ascii_uppercase()).map(|(_, g)| g)).collect();
    let scale = (side / (glyphs.len().max(1) as u32 * 6 + 2)).max(1);
    let (text_w, text_h) = (glyphs.len() as u32 * 6 * scale - scale, 7 * scale);
    let (x0, y0) = (side.saturating_sub(text_w) / 2, side.saturating_sub(text_h) / 2);
    let mut raw = Vec::with_capacity(((side * 4 + 1) * side) as usize);
    for y in 0..side {
        raw.push(0);
        for x in 0..side {
            let inside = x >= x0 && y >= y0 && x < x0 + text_w && y < y0 + text_h;
            let lit = inside && {
                let (cx, cy) = ((x - x0) / scale, (y - y0) / scale);
                let (glyph, col) = ((cx / 6) as usize, (cx % 6) as usize);
                glyphs.get(glyph).is_some_and(|g| col < 5 && g[cy as usize].as_bytes()[col] == b'1')
            };
            raw.extend(if lit { [255, 255, 255, 255] } else { [200, 30, 30, 255] });
        }
    }
    encode_rgba(side, side, &raw)
}

fn open_thread(s: &mut App) -> TaskId {
    super::task_done(s);
    s.runtimes = Some(super::agents(true, neko_protocol::PermissionMode::Follow));
    s.open.clone().unwrap_or(TaskId(String::new()))
}

fn say(s: &mut App, id: &TaskId, words: &str) {
    let mut e = TextEdit::new(words);
    e.focused = true;
    let end = e.text.len();
    e.set_selection(end, end);
    s.replies.insert(id.clone(), e);
}

fn draft(id: u64, name: &str, image: bool, png: Option<&[u8]>) -> Draft {
    let bytes = png.map(<[u8]>::to_vec).unwrap_or_default();
    Draft { id, name: name.into(), image, size: if png.is_some() { 340_000 } else { 52_000 }, src: Src::Bytes(std::sync::Arc::new(bytes.clone())), thumb: png.and_then(|_| thumb_of(&bytes)) }
}

/// Two pictures and a file waiting to be sent, with words that name the first.
pub fn chips(s: &mut App) {
    let id = open_thread(s);
    let shot = placeholder_png(640, 400);
    let list = vec![draft(1, "screenshot.png", true, Some(&shot)), draft(2, "after-change.jpg", true, None), draft(3, "brief.pdf", false, None)];
    s.attach.drafts.insert(id.clone(), list);
    say(s, &id, "What is wrong in Image #1? Image #2 is how it should look.");
}

/// An element pointed at in the Browser tab, waiting in the message with the words written beside it; hovered, its crop of the page.
pub fn element_chip(s: &mut App, hover: bool) {
    let id = open_thread(s);
    let (pick, rgba) = super::browser::sample_pick(&id);
    let el = pick.elements[2].clone();
    let thumb = crate::browser::crop_thumb(&rgba, &pick, &el);
    let picked = crate::attach::Picked { url: pick.url.clone(), el };
    s.add_element_chip(picked, thumb);
    say(s, &id, "Make this one say Save changes.");
    if hover {
        s.attach.hover = s.drafts().first().map(|d| d.id);
    }
}

pub fn chip_hover(s: &mut App) {
    chips(s);
    s.attach.hover = Some(1);
}

fn mentions(project: bool) -> Mentions {
    let d = |name: &str, description: &str, source: &str| Described { name: name.into(), description: description.into(), source: source.into() };
    Mentions {
        project,
        files: if project { vec!["src/composer.rs".into(), "docs/knowledge/composer.md".into(), "tests/composer_layout.rs".into(), "src/compose_menu.rs".into()] } else { Vec::new() },
        file_count: if project { 1_240 } else { 0 },
        skills: vec![d("compare-versions", "Compare two versions of a file and list what changed: renames, moved blocks and whitespace-only edits, then say how risky each is", "project"), d("deploy", "Deploy the app to staging", "project")],
        commands: vec![d("review", "Review the diff like a careful colleague", "project"), d("ship", "Ship the branch", "project"), d("standup", "Write my standup from yesterday's work", "yours")],
    }
}

fn fetched(s: &mut App, id: &TaskId, query: &str, project: bool) {
    s.attach.fetched = Some(Fetched { task: id.clone(), query: query.into(), mentions: mentions(project) });
}

pub fn mention_menu(s: &mut App) {
    let id = open_thread(s);
    say(s, &id, "Look at @comp");
    fetched(s, &id, "comp", true);
}

pub fn mention_no_project(s: &mut App) {
    let id = open_thread(s);
    say(s, &id, "Look at @");
    fetched(s, &id, "", false);
}

pub fn slash_menu(s: &mut App) {
    let id = open_thread(s);
    say(s, &id, "/");
    fetched(s, &id, "", true);
}

/// A token in the box: a file picked from the menu stands as one piece.
pub fn mention_token(s: &mut App) {
    let id = open_thread(s);
    let mut e = TextEdit::new("Look at  and fix the typo");
    e.replace_with_pill(8..8, "file:src/composer.rs", "@src/composer.rs");
    e.focused = true;
    s.replies.insert(id, e);
}

/// A sent message: its words, and the picture and the file it ended with, drawn under them.
pub fn sent(s: &mut App) {
    let id = open_thread(s);
    let dir = std::env::temp_dir().join(format!("neko-scene-attachments-{}", std::process::id())).join(".neko/attachments/ab12cd34");
    let _ = std::fs::create_dir_all(&dir);
    let png = dir.join("screenshot.png");
    let _ = std::fs::write(&png, placeholder_png(640, 400));
    let pdf = dir.join("brief.pdf");
    let _ = std::fs::write(&pdf, b"%PDF placeholder");
    let words = format!("What is wrong in Image #1? @src/composer.rs\n\n{}\n{}", neko_protocol::attach::line(Some(1), &png.to_string_lossy()), neko_protocol::attach::line(None, &pdf.to_string_lossy()));
    if let Some(b) = s.books.get_mut(&id) {
        let seq = b.parts.iter().map(|p| p.seq).max().unwrap_or(0) + 1;
        let at_ms = b.parts.iter().map(|p| p.at_ms).max().unwrap_or(0) + 1_000;
        b.parts.push(neko_protocol::Part { id: neko_protocol::PartId("part_attach".into()), task: id.clone(), run: None, seq, at_ms, ended_ms: Some(at_ms), body: PartBody::Person { text: words } });
    }
}

/// New thread's composer with a picture and a file waiting, and words naming the picture.
pub fn new_thread(s: &mut App) {
    super::new_thread_typed(s);
    let shot = placeholder_png(640, 400);
    s.attach.drafts.insert(TaskId(String::new()), vec![draft(1, "screenshot.png", true, Some(&shot)), draft(2, "brief.pdf", false, None)]);
    let mut e = TextEdit::new("What is wrong in Image #1?");
    e.focused = true;
    let end = e.text.len();
    e.set_selection(end, end);
    s.draft = e;
}

/// New thread's composer with the `@` menu open over the chosen project's files.
pub fn new_thread_menu(s: &mut App) {
    super::new_thread_typed(s);
    let mut e = TextEdit::new("Look at @comp");
    e.focused = true;
    let end = e.text.len();
    e.set_selection(end, end);
    s.draft = e;
    s.attach.fetched = Some(Fetched { task: TaskId(format!("ws:{}", Some(s.workspace.clone()).filter(|w| w != neko_protocol::GENERAL).unwrap_or_default())), query: "comp".into(), mentions: mentions(true) });
}
