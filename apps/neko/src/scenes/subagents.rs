//! The subagent scenes (docs/knowledge/app-shell.md, "Kittens in the app"): a thread that started two subagents, one working and one
//! queued; a thread woken by their reports, the note closed and open; a thread that waits on them, with its sidebar row; a subagent
//! opened on its own, read-only, and one asking for a permission; and Needs you with a subagent's request. Placeholder data only.

use neko_protocol::{PartBody, PermissionState, RunStatus, SubPlace, SubagentOf, Task, TaskStatus, ToolState};

use super::{Script, cat_name, diff_file, permission_item, run, start, task, with_workspaces};
use crate::state::{App, Book};

const FOLDER: &str = "/Users/example/acme-api";

/// "Fix login", in acme-api.
fn thread(status: TaskStatus) -> Task {
    let mut t = task(30, "Fix login\n\nThe sign-in page turns away a valid password once the session has expired. Check the links and the images on it while you are in there.", 14);
    t.workspace = "ws_acme".into();
    t.folder = Some(FOLDER.into());
    t.cat = None;
    t.status = status;
    t
}

/// A subagent of `thread`: numbered, no name, the thread's folder.
fn sub(n: u32, of: &Task, number: &str, title: &str, words: &str, status: TaskStatus, minutes: i64) -> Task {
    let mut t = task(40 + n, words, minutes);
    t.title = title.into();
    t.workspace = of.workspace.clone();
    t.folder = of.folder.clone();
    t.cat = of.cat.clone();
    t.status = status;
    t.subagent = Some(SubagentOf::new(of.id.clone(), number, of.id.clone()));
    t
}

/// The sample workspaces with the thread and its subagents in them, and the thread open.
fn stage(s: &mut App, thread: Task, subs: Vec<Task>) {
    with_workspaces(s);
    s.tasks.push(thread.clone());
    s.tasks.extend(subs);
    s.tasks.sort_by_key(|t| std::cmp::Reverse(t.created_ms));
    s.open = Some(thread.id);
}

/// The agent's call that started a kitten, with the words the tool answered it (the number is in them).
fn start_tool(sc: &mut Script, number: &str, title: &str, secs: i64) {
    let said = format!("Kitten {number} (\"{title}\") is started. It is working now. Neko wakes you with its report when it ends. Do not poll or wait. If you have nothing else to do, end your turn now.");
    sc.tool("mcp__neko__start_subagent", title, &format!("{{\n  \"title\": \"{title}\"\n}}"), &said, ToolState::Done, secs);
}

fn card(sc: &mut Script, of: &Task, number: &str) {
    sc.part(PartBody::Subagent { subagent: of.id.clone(), number: number.into(), title: of.title.clone() }, 0, true);
}

/// A subagent's own transcript: its run, and what it did.
fn sub_book(s: &mut App, t: &Task, status: RunStatus, build: impl FnOnce(&mut Script)) {
    let id = format!("run_{}", t.id.0);
    let mut sc = Script::new(t, &id, start(s) + 3 * 60_000);
    build(&mut sc);
    let mut r = run(&id, t, status, start(s) + 3 * 60_000, 40);
    r.changes = None;
    r.branch = None;
    let mut book = Book { runs: vec![r], loaded: true, ..Book::default() };
    book.parts.extend(sc.parts);
    book.permissions.extend(sc.perms);
    s.books.insert(t.id.clone(), book);
}

fn links_work(sc: &mut Script, done: bool) {
    sc.tool("Grep", "href=", "{\n  \"pattern\": \"href=\"\n}", "docs/setup.md:14\ndocs/faq.md:3", ToolState::Done, 2);
    sc.tool("Bash", "npx linkcheck docs/", "npx linkcheck docs/", "docs/setup.md:14 404\ndocs/faq.md:3 404", ToolState::Done, 6);
    if done {
        sc.say("Two links are dead: docs/setup.md line 14 and docs/faq.md line 3. Both point at the old site, and I changed them to the new addresses.", true);
    } else {
        sc.say("Two links are dead so far: docs/setup.md line 14 and docs/faq.md line 3. Checking the rest of the pages", false);
    }
}

fn images_work(sc: &mut Script) {
    sc.tool("Glob", "public/images/**", "{\n  \"pattern\": \"public/images/**\"\n}", "public/images/hero.png\npublic/images/team.jpg", ToolState::Done, 1);
    sc.say("Every image has alt text. Two of them, the hero and the team photo, are over 400 KB.", true);
}

/// The first turn of the thread: it read the handler, started two subagents and went on (`ended`: it ended its turn).
fn first_turn(sc: &mut Script, subs: &[&Task], ended: bool) {
    sc.tool("Read", "src/auth.rs", "{\n  \"file_path\": \"src/auth.rs\"\n}", "pub fn sign_in() {}", ToolState::Done, 1);
    sc.say("The handler checks the session before it checks the password. I will have two helpers check the page's links and images while I fix the order.", true);
    start_tool(sc, "1", "Check links", 1);
    card(sc, subs[0], "1");
    start_tool(sc, "2", "Check images", 1);
    card(sc, subs[1], "2");
    if ended {
        sc.say("Both are started. I will pick this up when their reports arrive.", true);
    } else {
        sc.tool("Edit", "src/auth.rs", "{\n  \"file_path\": \"src/auth.rs\"\n}", "", ToolState::Running, 0);
    }
}

fn open_thread(s: &mut App, t: &Task, runs: Vec<neko_protocol::Run>, scripts: Vec<Script>) {
    let mut book = Book { runs, loaded: true, ..Book::default() };
    for sc in scripts {
        book.parts.extend(sc.parts);
        book.permissions.extend(sc.perms);
    }
    s.books.insert(t.id.clone(), book);
}

/// The thread at work: two cards in one stack, Kitten 1 working with its last line, Kitten 2 queued.
pub fn cards(s: &mut App) {
    let th = thread(TaskStatus::Working);
    let a = sub(1, &th, "1", "Check links", "Look at the links on the docs site and say which are dead", TaskStatus::Working, 8);
    let b = sub(2, &th, "2", "Check images", "Look at the images on the docs site and say which are too big", TaskStatus::New, 8);
    stage(s, th.clone(), vec![a.clone(), b.clone()]);
    let mut sc = Script::new(&th, "run_1", start(s));
    first_turn(&mut sc, &[&a, &b], false);
    let r = run("run_1", &th, RunStatus::Running, start(s), 0);
    open_thread(s, &th, vec![r], vec![sc]);
    sub_book(s, &a, RunStatus::Running, |sc| links_work(sc, false));
}

/// The thread's first turn ended and it rests: both subagents work, the waiting line is its last line.
pub fn waiting(s: &mut App) {
    let th = thread(TaskStatus::Waiting);
    let a = sub(1, &th, "1", "Check links", "Look at the links on the docs site and say which are dead", TaskStatus::Working, 8);
    let b = sub(2, &th, "2", "Check images", "Look at the images on the docs site and say which are too big", TaskStatus::Working, 8);
    stage(s, th.clone(), vec![a.clone(), b.clone()]);
    let mut sc = Script::new(&th, "run_1", start(s));
    first_turn(&mut sc, &[&a, &b], true);
    let mut r = run("run_1", &th, RunStatus::Done, start(s), 31);
    r.changes = None;
    open_thread(s, &th, vec![r], vec![sc]);
    sub_book(s, &a, RunStatus::Running, |sc| links_work(sc, false));
    sub_book(s, &b, RunStatus::Running, |sc| {
        sc.tool("Glob", "public/images/**", "{\n  \"pattern\": \"public/images/**\"\n}", "", ToolState::Running, 0);
    });
}

/// The thread woken by both reports and done: two notes (the first report is open in `wake_open`).
pub fn wake(s: &mut App) {
    let th = thread(TaskStatus::Done);
    let a = sub(1, &th, "1", "Check links", "Look at the links on the docs site and say which are dead", TaskStatus::Done, 8);
    let b = sub(2, &th, "2", "Check images", "Look at the images on the docs site and say which are too big", TaskStatus::Done, 8);
    stage(s, th.clone(), vec![a.clone(), b.clone()]);
    let mut sc = Script::new(&th, "run_1", start(s));
    first_turn(&mut sc, &[&a, &b], true);
    let mut first = run("run_1", &th, RunStatus::Done, start(s), 31);
    first.changes = None;
    let mut sc2 = Script::new(&th, "run_2", start(s) + 12 * 60_000);
    sc2.seq = sc.seq;
    sc2.part(
        PartBody::Wake {
            number: "1".into(),
            title: "Check links".into(),
            status: "done".into(),
            summary: "Two links are dead: `docs/setup.md` line 14 and `docs/faq.md` line 3. Both pointed at the old site, and I changed them to the new addresses.\n\n- The setup page now links to the new install guide\n- The FAQ now links to the new pricing page".into(),
            files: vec!["docs/setup.md +1 -1".into(), "docs/faq.md +1 -1".into()],
            branch: Some("neko/k3x9p1".into()),
            question: None,
        },
        0,
        true,
    );
    sc2.part(
        PartBody::Wake { number: "2".into(), title: "Check images".into(), status: "done".into(), summary: "Every image has alt text. Two of them are over 400 KB: the hero and the team photo.".into(), files: Vec::new(), branch: None, question: None },
        0,
        true,
    );
    sc2.tool("Edit", "src/auth.rs", "{\n  \"file_path\": \"src/auth.rs\"\n}", "The file was edited.", ToolState::Done, 3);
    sc2.say("Both reports are in. The two dead links are fixed, and the sign-in handler now checks the password before the session. The hero and the team photo are over 400 KB; I left them for you.", true);
    let mut second = run("run_2", &th, RunStatus::Done, start(s) + 12 * 60_000, 48);
    second.changes = None;
    open_thread(s, &th, vec![first, second], vec![sc, sc2]);
    sub_book(s, &a, RunStatus::Done, |sc| links_work(sc, true));
    sub_book(s, &b, RunStatus::Done, images_work);
}

/// [`wake`] with the first report open.
pub fn wake_open(s: &mut App) {
    wake(s);
    let seq = s.books.values().flat_map(|b| b.parts.iter()).find(|p| matches!(&p.body, PartBody::Wake { number, .. } if number == "1")).map(|p| p.seq).expect("the first wake");
    s.open_folds.insert(format!("wake-report-{seq}"));
}

/// A subagent opened on its own: the breadcrumb, its transcript, no composer, Back and Stop.
pub fn view(s: &mut App) {
    let th = thread(TaskStatus::Waiting);
    let a = sub(1, &th, "1", "Check links", "Look at the links on the docs site and say which are dead", TaskStatus::Working, 8);
    let b = sub(2, &th, "2", "Check images", "Look at the images on the docs site and say which are too big", TaskStatus::Working, 8);
    stage(s, th.clone(), vec![a.clone(), b.clone()]);
    sub_book(s, &a, RunStatus::Running, |sc| links_work(sc, false));
    sub_book(s, &b, RunStatus::Running, |_| {});
    s.open = Some(a.id.clone());
}

/// A subagent asking for a permission, answered in its own conversation, led by its number and no face.
pub fn asks(s: &mut App) {
    let th = thread(TaskStatus::Waiting);
    let a = sub(1, &th, "1", "Check links", "Look at the links on the docs site and say which are dead", TaskStatus::NeedsYou, 8);
    let b = sub(2, &th, "2", "Check images", "Look at the images on the docs site and say which are too big", TaskStatus::Working, 8);
    stage(s, th.clone(), vec![a.clone(), b]);
    sub_book(s, &a, RunStatus::Running, |sc| {
        sc.tool("Grep", "href=", "{\n  \"pattern\": \"href=\"\n}", "docs/setup.md:14\ndocs/faq.md:3", ToolState::Done, 2);
        sc.ask("Run a command", "Commands can change anything on this Mac.", "npx linkcheck docs/", false, PermissionState::Pending);
    });
    s.open = Some(a.id.clone());
}

/// Needs you with a subagent's request among the others: "Kitten 1 asks", in the thread's title.
pub fn needs(s: &mut App) {
    let th = thread(TaskStatus::Waiting);
    let a = sub(1, &th, "1", "Check links", "Look at the links on the docs site and say which are dead", TaskStatus::NeedsYou, 8);
    let b = sub(2, &th, "2", "Check images", "Look at the images on the docs site and say which are too big", TaskStatus::Working, 8);
    stage(s, th.clone(), vec![a.clone(), b]);
    let mut item = permission_item(s, &a, "Run a command", "npx linkcheck docs/", false, 4);
    item.title = th.title.clone();
    item.cat = th.cat.clone().unwrap_or_default();
    item.cat_name = cat_name(s, &th.cat);
    item.subagent = Some("1".into());
    s.needs.push(item);
    s.needs.sort_by_key(|i| i.since_ms);
    s.open_needs();
}

// ---- The right pane ---------------------------------------------------------------------------------------------------------------------

/// The thread's overview as the daemon says it, for the scenes: its folder, its branch and the two files the kittens changed.
fn overview(th: &Task) -> neko_protocol::Overview {
    let files = vec![diff_file("docs/setup.md", neko_protocol::FileStatus::Modified, 1, 1), diff_file("docs/faq.md", neko_protocol::FileStatus::Modified, 1, 1), diff_file("src/auth.rs", neko_protocol::FileStatus::Modified, 12, 6)];
    let (added, removed) = (files.iter().map(|f| f.added).sum(), files.iter().map(|f| f.removed).sum());
    let changes = neko_protocol::DiffSummary { task: th.id.clone(), run: None, source: neko_protocol::DiffSource::Thread, root: FOLDER.into(), files, added, removed };
    neko_protocol::Overview { task: th.id.clone(), folder: Some(FOLDER.into()), branch: Some("neko/4f2a".into()), changes: Some(changes), uncommitted: None, uncommitted_files: vec![], committed: None, land: None, landed: None, ready: None }
}

fn open_pane(s: &mut App, th: &Task, tab: crate::pane::Tab) {
    s.pane.choice = Some(true);
    s.pane.sheet = true;
    s.pane.overview.insert(th.id.clone(), overview(th));
    s.pane.tab.insert(th.id.clone(), tab);
}

/// The thread at rest on its kittens: a request from Kitten 1 first, the tree (Kitten 1.1 under Kitten 1), what it waits on, the
/// changes so far, the folder and the usage.
pub fn pane_kittens(s: &mut App) {
    let th = thread(TaskStatus::Waiting);
    let a = sub(1, &th, "1", "Check links", "Look at the links on the docs site and say which are dead", TaskStatus::NeedsYou, 8);
    let b = sub(2, &th, "2", "Check images", "Look at the images on the docs site and say which are too big", TaskStatus::Working, 8);
    let mut c = sub(3, &th, "1.1", "Read the redirects", "Read the redirect file and say where each old link goes", TaskStatus::Done, 6);
    if let Some(o) = &mut c.subagent {
        o.parent = a.id.clone();
    }
    stage(s, th.clone(), vec![a.clone(), b.clone(), c.clone()]);
    let mut sc = Script::new(&th, "run_1", start(s));
    first_turn(&mut sc, &[&a, &b], true);
    let mut r = run("run_1", &th, RunStatus::Done, start(s), 31);
    r.changes = None;
    open_thread(s, &th, vec![r], vec![sc]);
    sub_book(s, &a, RunStatus::Running, |sc| {
        sc.tool("Grep", "href=", "{\n  \"pattern\": \"href=\"\n}", "docs/setup.md:14\ndocs/faq.md:3", ToolState::Done, 2);
        sc.ask("Run a command", "Commands can change anything on this Mac.", "npx linkcheck docs/", false, PermissionState::Pending);
    });
    sub_book(s, &b, RunStatus::Running, |_| {});
    sub_book(s, &c, RunStatus::Done, |sc| {
        sc.say("The redirect file sends both old links to the new site.", true);
    });
    let mut item = permission_item(s, &a, "Run a command", "npx linkcheck docs/", false, 4);
    item.title = th.title.clone();
    item.cat = th.cat.clone().unwrap_or_default();
    item.cat_name = cat_name(s, &th.cat);
    item.subagent = Some("1".into());
    s.needs.push(item);
    open_pane(s, &th, crate::pane::Tab::Overview);
}

/// Kitten 1's own tab while it works: its brief folded, Stop and Open in main view, what it said and did so far.
pub fn pane_kitten_live(s: &mut App) {
    let th = thread(TaskStatus::Waiting);
    let a = sub(1, &th, "1", "Check links", "Look at the links on the docs site and say which are dead", TaskStatus::Working, 8);
    let b = sub(2, &th, "2", "Check images", "Look at the images on the docs site and say which are too big", TaskStatus::Working, 8);
    stage(s, th.clone(), vec![a.clone(), b.clone()]);
    let mut sc = Script::new(&th, "run_1", start(s));
    first_turn(&mut sc, &[&a, &b], true);
    let mut r = run("run_1", &th, RunStatus::Done, start(s), 31);
    r.changes = None;
    open_thread(s, &th, vec![r], vec![sc]);
    sub_book(s, &a, RunStatus::Running, |sc| links_work(sc, false));
    sub_book(s, &b, RunStatus::Running, |_| {});
    s.pane.kittens.insert(th.id.clone(), vec![a.id.clone()]);
    open_pane(s, &th, crate::pane::Tab::Kitten(a.id.clone()));
}

/// Kitten 1's tab once it is done: its report first.
pub fn pane_kitten_done(s: &mut App) {
    let th = thread(TaskStatus::Done);
    let a = sub(1, &th, "1", "Check links", "Look at the links on the docs site and say which are dead", TaskStatus::Done, 8);
    let b = sub(2, &th, "2", "Check images", "Look at the images on the docs site and say which are too big", TaskStatus::Done, 8);
    stage(s, th.clone(), vec![a.clone(), b.clone()]);
    let mut sc = Script::new(&th, "run_1", start(s));
    first_turn(&mut sc, &[&a, &b], true);
    let mut r = run("run_1", &th, RunStatus::Done, start(s), 31);
    r.changes = None;
    open_thread(s, &th, vec![r], vec![sc]);
    sub_book(s, &a, RunStatus::Done, |sc| links_work(sc, true));
    sub_book(s, &b, RunStatus::Done, images_work);
    s.pane.kittens.insert(th.id.clone(), vec![a.id.clone(), b.id.clone()]);
    open_pane(s, &th, crate::pane::Tab::Kitten(a.id.clone()));
}

// ---- Own copy, stacking, drafts, depth, limits (S6) ---------------------------------------------------------------------------------------

/// `t` works in a copy of its own on `branch`.
fn in_copy(mut t: Task, branch: &str) -> Task {
    if let Some(o) = &mut t.subagent {
        o.placement = SubPlace::OwnCopy;
        o.branch = Some(branch.into());
    }
    t
}

/// `t` starts after the kitten numbered `n`.
fn after(mut t: Task, n: &str) -> Task {
    if let Some(o) = &mut t.subagent {
        o.after = Some(n.into());
    }
    t
}

/// `t` is written down for the person to start.
fn as_draft(mut t: Task) -> Task {
    if let Some(o) = &mut t.subagent {
        o.draft = true;
    }
    t
}

const MIGRATION: &str = "Write the migration that adds the sessions table: id, user, expires_at, and an index on expires_at. Follow the style of the existing migrations, and commit it on your branch.";
const TESTS: &str = "Update the sign-in tests for the new sessions table. Start from the migration on the branch you follow. Commit on your branch.";

/// A thread that split its work three ways: two writers each in a copy of their own, the second stacked on the first, and a reader in
/// the shared folder.
pub fn kittens_placement(s: &mut App) {
    let th = thread(TaskStatus::Working);
    let a = in_copy(sub(1, &th, "1", "Write the migration", MIGRATION, TaskStatus::Working, 8), "neko/4f2a-1");
    let b = after(in_copy(sub(2, &th, "2", "Update the tests", TESTS, TaskStatus::New, 8), "neko/4f2a-2"), "1");
    let c = sub(3, &th, "3", "Read the docs", "Read the docs folder and list every page that mentions sessions.", TaskStatus::Working, 8);
    stage(s, th.clone(), vec![a.clone(), b.clone(), c.clone()]);
    let mut sc = Script::new(&th, "run_1", start(s));
    sc.tool("Read", "src/auth.rs", "{\n  \"file_path\": \"src/auth.rs\"\n}", "pub fn sign_in() {}", ToolState::Done, 1);
    sc.say("The sign-in needs a sessions table. The migration and the tests that follow it write files, so each gets a copy of the project of its own; the docs only need reading.", true);
    start_tool(&mut sc, "1", "Write the migration", 1);
    card(&mut sc, &a, "1");
    start_tool(&mut sc, "2", "Update the tests", 1);
    card(&mut sc, &b, "2");
    start_tool(&mut sc, "3", "Read the docs", 1);
    card(&mut sc, &c, "3");
    sc.tool("Edit", "src/auth.rs", "{\n  \"file_path\": \"src/auth.rs\"\n}", "", ToolState::Running, 0);
    let r = run("run_1", &th, RunStatus::Running, start(s), 0);
    open_thread(s, &th, vec![r], vec![sc]);
    sub_book(s, &a, RunStatus::Running, |sc| {
        sc.tool("Write", "migrations/0004_sessions.sql", "{\n  \"file_path\": \"migrations/0004_sessions.sql\"\n}", "", ToolState::Running, 0);
    });
    sub_book(s, &c, RunStatus::Running, |sc| {
        sc.tool("Grep", "sessions", "{\n  \"pattern\": \"sessions\"\n}", "docs/auth.md:12", ToolState::Done, 2);
    });
}

/// The thread ended its turn after writing two drafts: nothing waits on them, and each has its prompt to change, Start and Discard.
pub fn kittens_drafts(s: &mut App) {
    let th = thread(TaskStatus::Done);
    let a = as_draft(in_copy(sub(1, &th, "1", "Write the migration", MIGRATION, TaskStatus::New, 8), "neko/4f2a-1"));
    let b = as_draft(after(in_copy(sub(2, &th, "2", "Update the tests", TESTS, TaskStatus::New, 8), "neko/4f2a-2"), "1"));
    stage(s, th.clone(), vec![a.clone(), b.clone()]);
    s.draft_follows(&a);
    s.draft_follows(&b);
    let mut sc = Script::new(&th, "run_1", start(s));
    sc.tool("Read", "src/auth.rs", "{\n  \"file_path\": \"src/auth.rs\"\n}", "pub fn sign_in() {}", ToolState::Done, 1);
    sc.say("The sign-in needs a sessions table. I wrote down two kittens for it and left them as drafts, so you can read what each will be told before anything starts.", true);
    sc.tool("mcp__neko__start_subagent", "Write the migration", "{\n  \"draft\": true,\n  \"title\": \"Write the migration\"\n}", "Kitten 1 (\"Write the migration\") is saved as a draft. It does not run until the person starts it or you call start_drafts.", ToolState::Done, 1);
    card(&mut sc, &a, "1");
    sc.tool("mcp__neko__start_subagent", "Update the tests", "{\n  \"draft\": true,\n  \"title\": \"Update the tests\"\n}", "Kitten 2 (\"Update the tests\") is saved as a draft. It does not run until the person starts it or you call start_drafts.", ToolState::Done, 1);
    card(&mut sc, &b, "2");
    sc.say("Start the first one when you are ready; the second follows it.", true);
    let mut r = run("run_1", &th, RunStatus::Done, start(s), 31);
    r.changes = None;
    open_thread(s, &th, vec![r], vec![sc]);
}

/// A thread that waits on five kittens: three work, two wait their turn. The sidebar row, the activity bar (open) and the cards say so.
pub fn kittens_limits(s: &mut App) {
    let th = thread(TaskStatus::Waiting);
    let mk = |n: u32, title: &str, st: TaskStatus| sub(n, &th, &n.to_string(), title, "Check one section of the docs site and say what is wrong.", st, 8);
    let ks = vec![mk(1, "Check setup", TaskStatus::Working), mk(2, "Check faq", TaskStatus::Working), mk(3, "Check pricing", TaskStatus::Working), mk(4, "Check blog", TaskStatus::New), mk(5, "Check changelog", TaskStatus::New)];
    stage(s, th.clone(), ks.clone());
    let mut sc = Script::new(&th, "run_1", start(s));
    sc.tool("Read", "docs/index.md", "{\n  \"file_path\": \"docs/index.md\"\n}", "# Docs", ToolState::Done, 1);
    sc.say("Five sections to check, and they do not depend on each other. I will start one kitten for each.", true);
    for (i, k) in ks.iter().enumerate() {
        start_tool(&mut sc, &(i + 1).to_string(), &k.title, 1);
        card(&mut sc, k, &(i + 1).to_string());
    }
    sc.say("All five are started. I will pick this up when their reports arrive.", true);
    let mut r = run("run_1", &th, RunStatus::Done, start(s), 31);
    r.changes = None;
    open_thread(s, &th, vec![r], vec![sc]);
    for k in ks.iter().filter(|k| k.status == TaskStatus::Working) {
        sub_book(s, k, RunStatus::Running, |sc| {
            sc.tool("Grep", "href=", "{\n  \"pattern\": \"href=\"\n}", "docs/a.md:4", ToolState::Done, 2);
        });
    }
    s.composer.activity_open = true;
}

/// The right pane's Overview with kittens three levels deep (1, 1.1, 1.1.1, 1.2), one in the shared folder, one stacked and queued, one
/// draft, and the thread waiting on them.
pub fn pane_kittens_deep(s: &mut App) {
    let th = thread(TaskStatus::Waiting);
    let a = in_copy(sub(1, &th, "1", "Write the migration", MIGRATION, TaskStatus::Waiting, 8), "neko/4f2a-1");
    let mut b = in_copy(sub(2, &th, "1.1", "Seed the table", "Write the seed data the tests need.", TaskStatus::Waiting, 7), "neko/4f2a-1-1");
    let mut c = sub(3, &th, "1.1.1", "List the columns", "Read the schema and list every column of the users table.", TaskStatus::Working, 6);
    let mut d = after(in_copy(sub(4, &th, "1.2", "Index the table", "Add the index.", TaskStatus::New, 6), "neko/4f2a-1-2"), "1.1");
    let e = sub(5, &th, "2", "Read the docs", "Read the docs folder and list every page that mentions sessions.", TaskStatus::Done, 8);
    let f = as_draft(in_copy(sub(6, &th, "3", "Write the changelog", "Add a changelog entry for the sessions table.", TaskStatus::New, 4), "neko/4f2a-3"));
    let (aid, bid) = (a.id.clone(), b.id.clone());
    for (t, parent) in [(&mut b, aid.clone()), (&mut c, bid), (&mut d, aid)] {
        if let Some(o) = &mut t.subagent {
            o.parent = parent;
        }
    }
    stage(s, th.clone(), vec![a.clone(), b.clone(), c.clone(), d.clone(), e.clone(), f.clone()]);
    s.draft_follows(&f);
    let mut sc = Script::new(&th, "run_1", start(s));
    sc.tool("Read", "src/auth.rs", "{\n  \"file_path\": \"src/auth.rs\"\n}", "pub fn sign_in() {}", ToolState::Done, 1);
    sc.say("Three parts. I will start them and pick this up when they report.", true);
    start_tool(&mut sc, "1", "Write the migration", 1);
    card(&mut sc, &a, "1");
    let mut r = run("run_1", &th, RunStatus::Done, start(s), 31);
    r.changes = None;
    open_thread(s, &th, vec![r], vec![sc]);
    for k in [&a, &b, &c, &e] {
        sub_book(s, k, if k.status == TaskStatus::Done { RunStatus::Done } else { RunStatus::Running }, |_| {});
    }
    open_pane(s, &th, crate::pane::Tab::Overview);
}

// ---- Questions go up (S7) ------------------------------------------------------------------------------------------------------------

const DB_Q: &str = "Which database should the migration target: SQLite or Postgres? The project has drivers for both.";

/// `t` waits on its answer to `text`, with `with`.
fn asking(mut t: Task, text: &str, chain: &[&str], with: neko_protocol::QuestionWith) -> Task {
    t.status = TaskStatus::Asked;
    if let Some(o) = &mut t.subagent {
        o.question = Some(neko_protocol::KittenQuestion { text: text.into(), chain: chain.iter().map(|c| (*c).to_owned()).collect(), with });
    }
    t
}

/// The thread's first turn for the migration: it reads the schema and starts two kittens, then rests.
fn migration_turn(sc: &mut Script, subs: &[&Task]) {
    sc.tool("Read", "migrations/", "{\n  \"file_path\": \"migrations/\"\n}", "0001_users.sql\n0002_sessions.sql", ToolState::Done, 1);
    sc.say("The sign-in needs the sessions table moved. One kitten writes the migration in a copy of its own; another counts the rows that would move.", true);
    start_tool(sc, "1", "Write the migration", 1);
    card(sc, subs[0], "1");
    start_tool(sc, "2", "Count the sessions", 1);
    card(sc, subs[1], "2");
    sc.say("Both are started. I will pick this up when they report.", true);
}

/// A kitten's own run that ended on its question to the agent (`ask_parent`).
fn asked_work(sc: &mut Script) {
    sc.tool("Read", "src/db.rs", "{\n  \"file_path\": \"src/db.rs\"\n}", "pub enum Driver { Sqlite, Postgres }", ToolState::Done, 2);
    let input = format!("{{\n  \"question\": \"{DB_Q}\"\n}}");
    sc.tool("mcp__neko__ask_parent", "", &input, "Your question is with the agent that started you. End your turn now: Neko resumes you with the answer as your next message.", ToolState::Done, 1);
    sc.say("I asked which database the migration should target, and stopped there rather than guess.", true);
}

fn question_wake(sc: &mut Script) {
    sc.part(
        PartBody::Wake { number: "1".into(), title: "Write the migration".into(), status: "asked".into(), summary: "I asked which database the migration should target, and stopped there rather than guess.".into(), files: Vec::new(), branch: None, question: Some(DB_Q.into()) },
        0,
        true,
    );
}

fn migration_kittens(th: &Task, one: TaskStatus) -> (Task, Task) {
    let a = in_copy(sub(1, th, "1", "Write the migration", "Write the migration that moves sessions to their own table.", one, 9), "neko/4f2a-1");
    let b = sub(2, th, "2", "Count the sessions", "Count the session rows the migration would move.", TaskStatus::Working, 9);
    (a, b)
}

/// Kitten 1 asked the agent: its card says so, while Kitten 2 works on. The thread is woken by it in a moment.
pub fn question_card(s: &mut App) {
    let th = thread(TaskStatus::Waiting);
    let (a, b) = migration_kittens(&th, TaskStatus::Asked);
    let a = asking(a, DB_Q, &[], neko_protocol::QuestionWith::Parent);
    stage(s, th.clone(), vec![a.clone(), b.clone()]);
    let mut sc = Script::new(&th, "run_1", start(s));
    migration_turn(&mut sc, &[&a, &b]);
    let mut r = run("run_1", &th, RunStatus::Done, start(s), 31);
    r.changes = None;
    open_thread(s, &th, vec![r], vec![sc]);
    sub_book(s, &a, RunStatus::Done, asked_work);
    sub_book(s, &b, RunStatus::Running, |sc| {
        sc.tool("Bash", "sqlite3 dev.db 'select count(*) from sessions'", "sqlite3 dev.db 'select count(*) from sessions'", "", ToolState::Running, 0);
    });
}

/// The question woke the thread, which answered it from what the person said: the note "The agent answered Kitten 1", and Kitten 1 works
/// again. `open`: the question's fold and the answer's are open.
pub fn question_answered(s: &mut App, open: bool) {
    let th = thread(TaskStatus::Waiting);
    let (a, b) = migration_kittens(&th, TaskStatus::Working);
    stage(s, th.clone(), vec![a.clone(), b.clone()]);
    let mut sc = Script::new(&th, "run_1", start(s));
    migration_turn(&mut sc, &[&a, &b]);
    let mut first = run("run_1", &th, RunStatus::Done, start(s), 31);
    first.changes = None;
    let mut sc2 = Script::new(&th, "run_2", start(s) + 6 * 60_000);
    sc2.seq = sc.seq;
    question_wake(&mut sc2);
    let answer = "Postgres. The person said production runs on Postgres, and the tests start one in CI. Keep the SQLite path working for local runs.";
    sc2.tool("mcp__neko__message_subagent", "1", &format!("{{\n  \"id\": \"1\",\n  \"text\": \"{answer}\"\n}}"), "Kitten 1 has your answer and is working again.", ToolState::Done, 1);
    sc2.part(PartBody::ToSubagent { number: "1".into(), text: answer.into(), answer: true }, 0, true);
    sc2.say("Kitten 1 asked which database to target. You said production runs on Postgres, so I told it Postgres, with SQLite kept for local runs.", true);
    let mut second = run("run_2", &th, RunStatus::Done, start(s) + 6 * 60_000, 14);
    second.changes = None;
    open_thread(s, &th, vec![first, second], vec![sc, sc2]);
    sub_book(s, &a, RunStatus::Running, |sc| {
        asked_work(sc);
        sc.tool("Write", "migrations/0003_sessions_table.sql", "{\n  \"file_path\": \"migrations/0003_sessions_table.sql\"\n}", "", ToolState::Running, 0);
    });
    sub_book(s, &b, RunStatus::Running, |_| {});
    if open {
        for (seq, p) in s.books.get(&th.id).map(|b| b.parts.iter().map(|p| (p.seq, p.body.clone())).collect::<Vec<_>>()).unwrap_or_default() {
            match p {
                PartBody::Wake { .. } => {
                    s.open_folds.insert(format!("wake-report-{seq}"));
                }
                PartBody::ToSubagent { .. } => {
                    s.open_folds.insert(format!("to-kitten-{seq}"));
                }
                _ => {}
            }
        }
    }
}

/// The thread could not answer Kitten 1 (only the person knows), so it asked them: the conversation ends on "Kitten 1 asks (via the
/// agent)", the composer waits for the answer, and the card says the person has it.
pub fn question_to_person(s: &mut App) {
    let th = thread(TaskStatus::Asked);
    let (a, b) = migration_kittens(&th, TaskStatus::Asked);
    let a = asking(a, DB_Q, &[], neko_protocol::QuestionWith::Person);
    stage(s, th.clone(), vec![a.clone(), b.clone()]);
    let mut sc = Script::new(&th, "run_1", start(s));
    migration_turn(&mut sc, &[&a, &b]);
    let mut first = run("run_1", &th, RunStatus::Done, start(s), 31);
    first.changes = None;
    let mut sc2 = Script::new(&th, "run_2", start(s) + 6 * 60_000);
    sc2.seq = sc.seq;
    question_wake(&mut sc2);
    let q = "Which database should the migration target: SQLite or Postgres? Production's database is not named anywhere in the project.";
    sc2.tool("mcp__neko__ask_person", "", &format!("{{\n  \"question\": \"{q}\",\n  \"subagent\": \"1\"\n}}"), "The person has Kitten 1's question in Needs you.", ToolState::Done, 1);
    sc2.say("Kitten 1 needs to know which database to target, and nothing in the project says which one production uses, so I passed its question to you.", true);
    let mut second = run("run_2", &th, RunStatus::Done, start(s) + 6 * 60_000, 9);
    second.changes = None;
    second.ask = Some(neko_protocol::RunAsk { to: neko_protocol::AskTo::Person, text: q.into(), chain: vec!["1".into()], unanswered: false, options: vec![] });
    open_thread(s, &th, vec![first, second], vec![sc, sc2]);
    sub_book(s, &a, RunStatus::Done, asked_work);
    sub_book(s, &b, RunStatus::Running, |_| {});
    let item = question_item(s, &th, "run_2", q, "1", &[], false, 1);
    s.needs.push(item);
}

fn question_item(s: &App, th: &Task, run: &str, question: &str, kitten: &str, via: &[&str], unanswered: bool, minutes: i64) -> neko_protocol::NeedsItem {
    neko_protocol::NeedsItem {
        id: format!("question:{run}"),
        task: th.id.clone(),
        workspace: th.workspace.clone(),
        title: th.title.clone(),
        cat: th.cat.clone().unwrap_or_default(),
        cat_name: cat_name(s, &th.cat),
        since_ms: s.now_ms - minutes * 60_000,
        need: neko_protocol::Need::Question { run: neko_protocol::RunId(run.into()), question: question.into(), kitten: Some(kitten.into()), via: via.iter().map(|v| (*v).to_owned()).collect(), unanswered, options: vec![] },
        subagent: None,
    }
}

/// Needs you with kittens' questions passed up: "Kitten 1 asks (via the agent)", one that came up two levels and that the agent did not
/// answer, and a kitten's request beside them (which never goes through the agent).
pub fn question_needs(s: &mut App) {
    let th = thread(TaskStatus::Asked);
    let (a, b) = migration_kittens(&th, TaskStatus::Asked);
    let a = asking(a, DB_Q, &[], neko_protocol::QuestionWith::Person);
    let b = { let mut b = b; b.status = TaskStatus::NeedsYou; b };
    let mut other = task(31, "Tidy the release notes\n\nGroup them by area.", 20);
    other.workspace = "ws_acme".into();
    other.folder = Some(FOLDER.into());
    other.cat = None;
    other.status = TaskStatus::Asked;
    stage(s, th.clone(), vec![a.clone(), b.clone(), other.clone()]);
    s.needs.push(question_item(s, &th, "run_2", "Which database should the migration target: SQLite or Postgres? Production's database is not named anywhere in the project.", "1", &[], false, 6));
    s.needs.push(question_item(s, &other, "run_9", "May I publish the notes to the public changelog, or keep them as a draft for now?", "1.2", &["1"], true, 12));
    let mut item = permission_item(s, &b, "Run a command", "psql -c 'select count(*) from sessions'", false, 3);
    item.title = th.title.clone();
    item.cat = th.cat.clone().unwrap_or_default();
    item.cat_name = cat_name(s, &th.cat);
    item.subagent = Some("2".into());
    s.needs.push(item);
    s.needs.sort_by_key(|i| i.since_ms);
    s.open_needs();
}

/// Kitten 1's tab while it waits: its question at the end of its conversation, and that the agent passed it to the person.
pub fn question_kitten_tab(s: &mut App) {
    question_to_person(s);
    let th = s.open.clone().expect("the thread");
    let a = s.tasks.iter().find(|t| t.subagent.as_ref().is_some_and(|o| o.number == "1")).map(|t| t.id.clone()).expect("Kitten 1");
    s.pane.kittens.insert(th.clone(), vec![a.clone()]);
    let task = s.tasks.iter().find(|t| t.id == th).cloned().expect("the thread");
    open_pane(s, &task, crate::pane::Tab::Kitten(a));
}

/// Kitten 1's tab once it has its answer: the agent's words in their well ("From the agent"), and its second run going.
pub fn question_kitten_answered(s: &mut App) {
    question_answered(s, false);
    let th = s.open.clone().expect("the thread");
    let a = s.tasks.iter().find(|t| t.subagent.as_ref().is_some_and(|o| o.number == "1")).cloned().expect("Kitten 1");
    let answer = "Postgres. The person said production runs on Postgres, and the tests start one in CI. Keep the SQLite path working for local runs.";
    let mut sc = Script::new(&a, &format!("run_{}", a.id.0), start(s) + 3 * 60_000);
    asked_work(&mut sc);
    let mut first = run(&format!("run_{}", a.id.0), &a, RunStatus::Done, start(s) + 3 * 60_000, 40);
    first.changes = None;
    first.branch = None;
    first.ask = Some(neko_protocol::RunAsk { to: neko_protocol::AskTo::Parent, text: DB_Q.into(), chain: Vec::new(), unanswered: false, options: vec![] });
    let id2 = format!("run_{}_2", a.id.0);
    let mut sc2 = Script::new(&a, &id2, start(s) + 7 * 60_000);
    sc2.seq = sc.seq;
    sc2.person(answer);
    sc2.tool("Write", "migrations/0003_sessions_table.sql", "{\n  \"file_path\": \"migrations/0003_sessions_table.sql\"\n}", "", ToolState::Running, 0);
    let mut second = run(&id2, &a, RunStatus::Running, start(s) + 7 * 60_000, 0);
    second.changes = None;
    second.branch = None;
    let mut book = Book { runs: vec![first, second], loaded: true, ..Book::default() };
    book.parts.extend(sc.parts);
    book.parts.extend(sc2.parts);
    s.books.insert(a.id.clone(), book);
    s.pane.kittens.insert(th.clone(), vec![a.id.clone()]);
    let task = s.tasks.iter().find(|t| t.id == th).cloned().expect("the thread");
    open_pane(s, &task, crate::pane::Tab::Kitten(a.id.clone()));
}

// ---- Landing (roast fix batch 8) ---------------------------------------------------------------------------------------------------

use neko_protocol::land::{MergeKitten, MergeState};
use neko_protocol::{Land, Need, NeedsItem};

/// The thread woken by both reports, with the merge card Neko put after them.
fn merge_staged(s: &mut App, state: MergeState) -> Task {
    wake(s);
    let th = s.open.clone().and_then(|id| s.tasks.iter().find(|t| t.id == id).cloned()).expect("the thread");
    let kittens = vec![MergeKitten { number: "1".into(), branch: "neko/4f2a-1".into(), commits: 2 }, MergeKitten { number: "2".into(), branch: "neko/4f2a-2".into(), commits: 1 }];
    let book = s.books.get_mut(&th.id).expect("its book");
    let seq = book.parts.iter().map(|p| p.seq).max().unwrap_or(0) + 1;
    let at = book.runs.last().and_then(|r| r.ended_ms).unwrap_or(0);
    book.parts.push(neko_protocol::Part { id: neko_protocol::PartId("part_merge".into()), task: th.id.clone(), run: None, seq, body: PartBody::KittenMerge { kittens, state }, at_ms: at, ended_ms: Some(at) });
    for r in &mut book.runs {
        r.branch = Some("neko/4f2a".into());
    }
    th
}

pub fn merge_ready(s: &mut App) {
    merge_staged(s, MergeState::Ready);
}

pub fn merge_conflict(s: &mut App) {
    merge_staged(s, MergeState::Conflict { number: "2".into(), files: vec!["src/auth.rs".into(), "docs/setup.md".into()] });
}

pub fn merge_done(s: &mut App) {
    merge_staged(s, MergeState::Merged { before: "1a2b3c4".into(), head: "5d6e7f8".into() });
}

pub fn merge_confirm(s: &mut App) {
    let th = merge_staged(s, MergeState::Ready);
    s.confirm = Some(crate::state::Confirm::MergeKittens { task: th.id, part: neko_protocol::PartId("part_merge".into()), branches: vec!["neko/4f2a-1".into(), "neko/4f2a-2".into()], into: "neko/4f2a".into() });
}

/// Needs you with the merge conflict among the others.
pub fn merge_needs(s: &mut App) {
    let th = merge_staged(s, MergeState::Conflict { number: "2".into(), files: vec!["src/auth.rs".into(), "docs/setup.md".into()] });
    s.needs.push(NeedsItem {
        id: "merge:part_merge".into(),
        task: th.id.clone(),
        workspace: th.workspace.clone(),
        title: th.title.clone(),
        cat: String::new(),
        cat_name: String::new(),
        since_ms: start(s) + 20 * 60_000,
        need: Need::MergeConflict { part: neko_protocol::PartId("part_merge".into()), kitten: "2".into(), branch: "neko/4f2a-2".into(), files: vec!["src/auth.rs".into(), "docs/setup.md".into()] },
        subagent: None,
    });
    s.open_needs();
}

fn land(ahead: u32, conflicts: Vec<String>, why: Option<&str>) -> Land {
    Land { task: neko_protocol::TaskId(String::new()), branch: "neko/4f2a".into(), base: "main".into(), ahead, conflicts, why: why.map(str::to_owned) }
}

fn land_staged(s: &mut App, tab: crate::pane::Tab, l: Land) {
    let th = thread(TaskStatus::Done);
    stage(s, th.clone(), Vec::new());
    let mut sc = Script::new(&th, "run_1", start(s));
    sc.say("Fixed the order in the sign-in handler and the two dead links. Three commits are on the branch.", true);
    let mut r = run("run_1", &th, RunStatus::Done, start(s), 90);
    r.branch = Some("neko/4f2a".into());
    r.changes = None;
    open_thread(s, &th, vec![r], vec![sc]);
    let mut o = overview(&th);
    o.land = Some(Land { task: th.id.clone(), ..l });
    if tab == crate::pane::Tab::Changes {
        let mut r = crate::state::Review::new(th.id.clone(), neko_protocol::DiffSource::Thread, None, None);
        r.summary = o.changes.clone();
        s.review = Some(r);
    }
    s.pane.choice = Some(true);
    s.pane.sheet = true;
    s.pane.overview.insert(th.id.clone(), o);
    s.pane.tab.insert(th.id.clone(), tab);
}

pub fn land_overview(s: &mut App) {
    land_staged(s, crate::pane::Tab::Overview, land(3, Vec::new(), None));
}

pub fn land_changes(s: &mut App) {
    land_staged(s, crate::pane::Tab::Changes, land(3, Vec::new(), None));
}

pub fn land_conflicts(s: &mut App) {
    land_staged(s, crate::pane::Tab::Overview, land(3, vec!["src/auth.rs".into(), "docs/setup.md".into()], None));
}

pub fn land_confirm(s: &mut App) {
    land_staged(s, crate::pane::Tab::Overview, land(3, Vec::new(), None));
    let th = s.open.clone().expect("the thread");
    s.confirm = Some(crate::state::Confirm::Land { task: th, how: neko_protocol::LandHow::Squash, branch: "neko/4f2a".into(), base: "main".into() });
}

// ---- Commit and landing (core loop, deep slice 3) ---------------------------------------------------------------------------------

use neko_protocol::land::{LandUndoKind, LandedState};
use neko_protocol::{Changes, CommitPlan, DiffFile, FileStatus, LandHow, LandedNow, RunUndo, UndoState};

fn loose_files() -> Vec<DiffFile> {
    vec![diff_file("src/auth.rs", FileStatus::Modified, 12, 6), diff_file("docs/setup.md", FileStatus::Modified, 1, 1)]
}

fn applied(files: u32, committed: bool) -> Option<RunUndo> {
    let head = committed.then(|| neko_protocol::undo::CommitLine { id: "a1cfcc7".into(), subject: "Fix login".into() });
    Some(RunUndo { state: UndoState::Applied, why: None, changes: Some(Changes { files, added: 13, removed: 7, generated: 0 }), committed, commits: u32::from(committed), head })
}

/// A thread that ended with two files not committed: the card and the Overview offer Commit….
fn commit_staged(s: &mut App) -> Task {
    let th = thread(TaskStatus::Done);
    stage(s, th.clone(), Vec::new());
    let mut sc = Script::new(&th, "run_1", start(s));
    sc.say("Fixed the order in the sign-in handler and the stale link in the setup guide. Nothing is committed yet.", true);
    let mut r = run("run_1", &th, RunStatus::Done, start(s), 90);
    r.branch = Some("neko/4f2a".into());
    r.undo = applied(2, false);
    open_thread(s, &th, vec![r], vec![sc]);
    let mut o = overview(&th);
    if let Some(c) = &mut o.changes {
        c.files = loose_files();
        c.added = 13;
        c.removed = 7;
    }
    o.uncommitted = Some(Changes { files: 2, added: 13, removed: 7, generated: 2 });
    o.uncommitted_files = loose_files();
    s.pane.choice = Some(true);
    s.pane.sheet = true;
    s.pane.overview.insert(th.id.clone(), o);
    s.pane.tab.insert(th.id.clone(), crate::pane::Tab::Overview);
    let plan = CommitPlan { task: th.id.clone(), branch: "neko/4f2a".into(), own: true, message: "Fix login".into(), files: loose_files(), generated: 2, why: None };
    s.ship.plans.insert(th.id.clone(), Some(plan));
    th
}

pub fn commit_offer(s: &mut App) {
    commit_staged(s);
}

pub fn commit_sheet(s: &mut App) {
    let th = commit_staged(s);
    s.press_commit(&th.id);
}

pub fn commit_sheet_hook(s: &mut App) {
    let th = commit_staged(s);
    s.press_commit(&th.id);
    if let Some(sheet) = &mut s.ship.sheet {
        sheet.error = Some("git did not commit. It said:\n\nlint: src/auth.rs has no docstring\n\nNothing was committed. The files are still waiting.".into());
    }
}

pub fn commit_sheet_own_branch(s: &mut App) {
    let th = commit_staged(s);
    if let Some(Some(plan)) = s.ship.plans.get_mut(&th.id) {
        plan.own = false;
        plan.branch = "main".into();
    }
    s.press_commit(&th.id);
}

/// After Commit: the commit is a card line of its own, in order, and the first card's Undo waits for it.
/// The thread's whole diff when everything it changed is committed: two files, +13 −7 (what "Committed on …" says), and the two
/// compiled files a run left, if `generated`. The tab's badge counts the two files.
fn committed_diff(o: &mut neko_protocol::Overview, generated: bool) {
    let Some(c) = &mut o.changes else { return };
    c.files = vec![diff_file("docs/setup.md", neko_protocol::FileStatus::Modified, 1, 1), diff_file("src/auth.rs", neko_protocol::FileStatus::Modified, 12, 6)];
    if generated {
        c.files.extend([super::generated_file("__pycache__/auth.cpython-312.pyc"), super::generated_file("__pycache__/setup.cpython-312.pyc")]);
    }
    (c.added, c.removed) = (13, 7);
}

pub fn commit_done(s: &mut App) {
    let th = thread(TaskStatus::Done);
    stage(s, th.clone(), Vec::new());
    let mut sc = Script::new(&th, "run_1", start(s));
    sc.say("Fixed the order in the sign-in handler and the stale link in the setup guide. Nothing is committed yet.", true);
    let mut first = run("run_1", &th, RunStatus::Done, start(s), 90);
    first.branch = Some("neko/4f2a".into());
    first.undo = applied(2, false);
    let mut second = run("run_2", &th, RunStatus::Done, start(s) + 5 * 60_000, 1);
    second.runtime = "neko".into();
    second.model = None;
    second.branch = Some("neko/4f2a".into());
    second.undo = Some(RunUndo { state: UndoState::Applied, why: None, changes: Some(Changes::default()), committed: true, commits: 1, head: Some(neko_protocol::undo::CommitLine { id: "a1cfcc7".into(), subject: "Fix login".into() }) });
    open_thread(s, &th, vec![first, second], vec![sc]);
    let mut o = overview(&th);
    o.uncommitted = Some(Changes::default());
    committed_diff(&mut o, false);
    o.committed = Some(neko_protocol::undo::Committed { branch: "neko/4f2a".into(), changes: Changes { files: 2, added: 13, removed: 7, generated: 0 } });
    o.land = Some(Land { task: th.id.clone(), ..land(1, Vec::new(), None) });
    s.pane.choice = Some(true);
    s.pane.sheet = true;
    s.pane.overview.insert(th.id.clone(), o);
    s.pane.tab.insert(th.id.clone(), crate::pane::Tab::Overview);
    s.ship.plans.insert(th.id.clone(), None);
}

fn landed_staged(s: &mut App, state: LandedState, kind: Option<LandUndoKind>, how: LandHow) -> Task {
    let th = thread(TaskStatus::Done);
    stage(s, th.clone(), Vec::new());
    let mut sc = Script::new(&th, "run_1", start(s));
    sc.say("Fixed the order in the sign-in handler and the stale link in the setup guide.", true);
    let mut r = run("run_1", &th, RunStatus::Done, start(s), 90);
    r.branch = Some("neko/4f2a".into());
    r.undo = applied(2, false);
    // Neko's own commit, between the work and the landing.
    let mut commit = run("run_2", &th, RunStatus::Done, start(s) + 5 * 60_000, 1);
    commit.runtime = "neko".into();
    commit.model = None;
    commit.branch = Some("neko/4f2a".into());
    commit.undo = Some(RunUndo { state: UndoState::Applied, why: None, changes: Some(Changes::default()), committed: true, commits: 1, head: Some(neko_protocol::undo::CommitLine { id: "a1cfcc7".into(), subject: "Fix login".into() }) });
    open_thread(s, &th, vec![r, commit], vec![sc]);
    let at = start(s) + 30 * 60_000;
    let part = neko_protocol::Part {
        id: neko_protocol::PartId("part_landed".into()),
        task: th.id.clone(),
        run: None,
        seq: 90,
        at_ms: at,
        ended_ms: Some(at),
        body: PartBody::Landed { how, branch: "neko/4f2a".into(), base: "main".into(), before: "9d0e4aa5b6c7d8e9f0a1b2c3d4e5f60718293a4b".into(), after: "3f2c1ab0c9d8e7f6a5b4c3d2e1f00918273645ab".into(), state: state.clone() },
    };
    let book = s.books.get_mut(&th.id).expect("its book");
    book.parts.push(part);
    let mut o = overview(&th);
    o.uncommitted = Some(Changes { files: 0, added: 0, removed: 0, generated: 2 });
    // The thread's whole diff is what is committed (2 files) and the 2 generated files left in the folder: the badge counts the 2.
    committed_diff(&mut o, true);
    o.committed = Some(neko_protocol::undo::Committed { branch: "neko/4f2a".into(), changes: Changes { files: 2, added: 13, removed: 7, generated: 0 } });
    match state {
        LandedState::Landed => o.landed = Some(neko_protocol::LandedIn { base: "main".into(), how, id: "3f2c1ab0c9d8e7f6a5b4c3d2e1f00918273645ab".into() }),
        _ => o.land = Some(Land { task: th.id.clone(), ..land(2, Vec::new(), None) }),
    }
    s.pane.choice = Some(true);
    s.pane.sheet = true;
    s.pane.overview.insert(th.id.clone(), o);
    s.pane.tab.insert(th.id.clone(), crate::pane::Tab::Overview);
    s.ship.plans.insert(th.id.clone(), None);
    s.ship.landed.insert(th.id.clone(), vec![LandedNow { part: neko_protocol::PartId("part_landed".into()), kind, why: None }]);
    th
}

pub fn landed(s: &mut App) {
    landed_staged(s, LandedState::Landed, Some(LandUndoKind::Reset), LandHow::Squash);
}

/// Just landed: what Undo can do has not come back from the daemon yet. Undo is off and says "Checking…".
pub fn landed_checking(s: &mut App) {
    landed(s);
    if let Some(task) = s.open.clone() {
        s.ship.landed.remove(&task);
        s.ship_changed(&task);
    }
}

pub fn landed_merged(s: &mut App) {
    landed_staged(s, LandedState::Landed, Some(LandUndoKind::Reset), LandHow::Merge);
}

pub fn landed_moved(s: &mut App) {
    landed_staged(s, LandedState::Landed, Some(LandUndoKind::Revert), LandHow::Squash);
}

pub fn landed_blocked(s: &mut App) {
    let th = landed_staged(s, LandedState::Landed, None, LandHow::Squash);
    s.ship.landed.insert(th.id.clone(), vec![LandedNow { part: neko_protocol::PartId("part_landed".into()), kind: None, why: Some("main has changes that are not committed in your checkout. Commit or put them away first.".into()) }]);
}

pub fn landed_undone(s: &mut App) {
    landed_staged(s, LandedState::Undone, None, LandHow::Squash);
}

pub fn landed_reverted(s: &mut App) {
    landed_staged(s, LandedState::Reverted { id: "77aa1bc0c9d8e7f6a5b4c3d2e1f00918273645ab".into() }, None, LandHow::Squash);
}

pub fn landed_confirm(s: &mut App) {
    let th = landed_staged(s, LandedState::Landed, Some(LandUndoKind::Reset), LandHow::Squash);
    s.press_undo_land(&th.id, &neko_protocol::PartId("part_landed".into()), LandUndoKind::Reset);
}

pub fn landed_revert_confirm(s: &mut App) {
    let th = landed_staged(s, LandedState::Landed, Some(LandUndoKind::Revert), LandHow::Squash);
    s.press_undo_land(&th.id, &neko_protocol::PartId("part_landed".into()), LandUndoKind::Revert);
}

// ---- Pull requests (docs/knowledge/pull-requests.md) ------------------------------------------------------------------------------

use neko_protocol::pr::{PrChecks, PrPlan, PrReview, PrState, PullRequest};

fn pr_plan(th: &Task, why: Option<&str>) -> PrPlan {
    PrPlan {
        task: th.id.clone(),
        branch: "neko/4f2a".into(),
        remote: "origin".into(),
        repo: "acme/web".into(),
        base: "main".into(),
        bases: vec!["main".into(), "develop".into()],
        title: "Fix the sign-in order and the dead setup links".into(),
        body: "## Changes\n- Fix the order in the sign-in handler\n- Repair two dead links in the setup guide\n\n## Files\n- `src/auth.rs`\n- `docs/setup.md`\n- `docs/faq.md`\n\nOpened from Neko.".into(),
        draft: false,
        commits: 3,
        why: why.map(str::to_owned),
    }
}

fn card_of(state: PrState, checks: PrChecks) -> PullRequest {
    PullRequest {
        id: "pr_1".into(),
        repo: "acme/web".into(),
        number: 12,
        url: "https://github.com/acme/web/pull/12".into(),
        branch: "neko/4f2a".into(),
        base: "main".into(),
        state,
        checks,
        review: PrReview::None,
        conflicts: false,
        head: "3e9b07c".into(),
        failing: Vec::new(),
        watching: !state.over(),
        unpushed: 0,
        looked_ms: None,
        trouble: None,
        push_why: None,
    }
}

/// A thread whose branch is ahead of main: Land and Open pull request… in the Overview.
fn pr_staged(s: &mut App, plan: Option<PrPlan>) -> Task {
    let th = thread(TaskStatus::Done);
    stage(s, th.clone(), Vec::new());
    let mut sc = Script::new(&th, "run_1", start(s));
    sc.say("Fixed the order in the sign-in handler and the two dead links. Three commits are on the branch.", true);
    let mut r = run("run_1", &th, RunStatus::Done, start(s), 90);
    r.branch = Some("neko/4f2a".into());
    r.changes = None;
    open_thread(s, &th, vec![r], vec![sc]);
    let mut o = overview(&th);
    o.land = Some(Land { task: th.id.clone(), ..land(3, Vec::new(), None) });
    s.pane.choice = Some(true);
    s.pane.sheet = true;
    s.pane.overview.insert(th.id.clone(), o);
    s.pane.tab.insert(th.id.clone(), crate::pane::Tab::Overview);
    s.ship.pr.plans.insert(th.id.clone(), plan);
    s.ship.plans.insert(th.id.clone(), None);
    th
}

pub fn pr_offer(s: &mut App) {
    let th = pr_staged(s, None);
    let plan = pr_plan(&th, None);
    s.ship.pr.plans.insert(th.id.clone(), Some(plan));
}

pub fn pr_offer_blocked(s: &mut App) {
    let th = pr_staged(s, None);
    let plan = pr_plan(&th, Some("gh is not signed in: run gh auth login in Terminal."));
    s.ship.pr.plans.insert(th.id.clone(), Some(plan));
}

pub fn pr_sheet(s: &mut App) {
    pr_offer(s);
    let th = s.open.clone().expect("the thread");
    s.press_open_pr(&th);
}

pub fn pr_sheet_error(s: &mut App) {
    pr_sheet(s);
    if let Some(sheet) = &mut s.ship.pr.sheet {
        sheet.error = Some("gh did not open the pull request. It said:\n\nGraphQL: A pull request already exists for acme:neko/4f2a.\n\nThe branch neko/4f2a is pushed.".into());
    }
}

/// The card is in the thread, and the Overview row says how the pull request stands.
fn pr_card_staged(s: &mut App, pr: PullRequest, wake: Option<(&str, &str)>, fixed: bool) -> Task {
    let th = pr_staged(s, None);
    let at = start(s) + 20 * 60_000;
    let book = s.books.get_mut(&th.id).expect("its book");
    book.parts.push(neko_protocol::Part { id: neko_protocol::PartId("part_pr".into()), task: th.id.clone(), run: None, seq: 90, at_ms: at, ended_ms: Some(at), body: PartBody::PullRequest { pr } });
    if let Some((note, detail)) = wake {
        let mut sc = Script::new(&th, "run_2", at + 6 * 60_000);
        sc.seq = 91;
        sc.part(PartBody::EventWake { event: neko_protocol::EventKind::PullRequest, note: note.into(), detail: detail.into(), at_ms: None, from: "acme/web#12".into() }, 0, true);
        if fixed {
            sc.say("The multiply test expected 6 and got 5: the sign was flipped in the handler. I fixed it and committed. It needs a push to run again.", true);
        }
        let mut r = run("run_2", &th, RunStatus::Done, at + 6 * 60_000, 40);
        r.branch = Some("neko/4f2a".into());
        r.changes = None;
        let book = s.books.get_mut(&th.id).expect("its book");
        book.runs.push(r);
        book.parts.extend(sc.parts);
    }
    s.ship.pr.plans.insert(th.id.clone(), None);
    th
}

pub fn pr_open(s: &mut App) {
    pr_card_staged(s, card_of(PrState::Draft, PrChecks::Pending), None, false);
}

pub fn pr_failing(s: &mut App) {
    let mut pr = card_of(PrState::Open, PrChecks::Failing);
    pr.failing = vec!["test".into(), "lint".into()];
    pr_card_staged(s, pr, Some(("CI failing on #12 at 3e9b07c", "test failed (https://github.com/acme/web/actions/runs/99/job/1)\ntest_multiply ... FAILED\nassertion failed: multiply(2, 3) == 6")), true);
}

pub fn pr_push(s: &mut App) {
    let mut pr = card_of(PrState::Open, PrChecks::Failing);
    pr.failing = vec!["test".into()];
    pr.review = PrReview::ChangesRequested;
    pr.unpushed = 1;
    pr_card_staged(s, pr, Some(("New review comments on #12", "src/auth.rs:14 \u{2014} lee: Please rename this to sign_in_order")), true);
}

pub fn pr_conflicts(s: &mut App) {
    let mut pr = card_of(PrState::Open, PrChecks::Passing);
    pr.conflicts = true;
    pr.review = PrReview::Approved;
    pr_card_staged(s, pr, Some(("#12 conflicts with its base", "These files conflict with main:\nsrc/auth.rs")), false);
}

pub fn pr_merged(s: &mut App) {
    pr_card_staged(s, card_of(PrState::Merged, PrChecks::Passing), None, false);
}

pub fn pr_project(s: &mut App) {
    super::checks::project(s);
    s.ship.pr.settings.insert("ws_garden".into(), neko_protocol::PrSettings { draft: true, review: neko_protocol::pr::Reaction::Ignore, ..Default::default() });
}
