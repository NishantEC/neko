//! Telegram as a channel in the real daemon (docs/knowledge/channels.md), with the fake CLI as `claude` and a fake Bot API on 127.0.0.1
//! in this test's own process (`NEKO_TELEGRAM_API`): the real Telegram is never called. Off by default; a token goes to the secrets
//! file (standing in for the Keychain) and nowhere else; one code pairs one chat; every other sender is dropped; a card answered in
//! the chat is the same record as an answer in the app; destructive requests are not answerable from the chat; off stops it;
//! unpairing and removing leave nothing behind.

mod support;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use neko_plugin_telegram::fake::FakeBot;
use neko_protocol::client::Client;
use neko_protocol::*;
use support::*;

const T: Duration = Duration::from_secs(30);
const TOKEN: &str = "123456:ABC-placeholder-token";
const ASHA: i64 = 1001;
const STRANGER: i64 = 2002;

fn until(what: &str, mut ok: impl FnMut() -> bool) {
    let end = Instant::now() + T;
    while !ok() {
        assert!(Instant::now() < end, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(40));
    }
}

struct Rig {
    d: Daemon,
    fake: FakeBot,
    secrets: PathBuf,
}

fn rig(name: &str, extra: &[(&str, &str)]) -> Rig {
    let dir = temp_dir(name);
    let fake = FakeBot::start(TOKEN, None).unwrap();
    let secrets = dir.join("secrets-test.json");
    let (addr, s) = (fake.addr(), secrets.to_string_lossy().into_owned());
    let mut env = vec![("NEKO_TELEGRAM_API", addr.as_str()), ("NEKO_SECRETS_FILE", s.as_str()), ("NEKO_TELEGRAM_POLL_SECS", "1")];
    env.extend_from_slice(extra);
    Rig { d: Daemon::start_with(dir, &env), fake, secrets }
}

impl Rig {
    fn client(&self) -> Client {
        let mut c = self.d.client();
        assert!(matches!(c.request(Request::Subscribe).unwrap(), Reply::Subscribed { .. }));
        c
    }
}

fn channel(c: &mut Client, r: Request) -> ChannelInfo {
    match c.request(r).unwrap() {
        Reply::Channel { channel } => channel,
        r => panic!("channel: {r:?}"),
    }
}

fn get(c: &mut Client) -> ChannelInfo {
    channel(c, Request::GetChannel { channel: "telegram".into() })
}

fn on(c: &mut Client, on: bool) -> ChannelInfo {
    channel(c, Request::SetChannelOn { channel: "telegram".into(), on })
}

fn token(c: &mut Client, t: &str) -> Reply {
    c.request(Request::SetChannelToken { channel: "telegram".into(), token: t.into() }).unwrap()
}

/// On, with the token, paired with Asha (chat 1001).
fn paired(r: &Rig, c: &mut Client) {
    assert!(on(c, true).on);
    let info = match token(c, TOKEN) {
        Reply::Channel { channel } => channel,
        r => panic!("token: {r:?}"),
    };
    assert_eq!(info.state, ChannelState::Pairing);
    r.fake.say(ASHA, "Asha", &info.code.expect("a code"), None);
    until("the pairing", || get(c).state == ChannelState::Paired);
}

fn create(c: &mut Client, words: &str) -> Task {
    match c.request(Request::CreateTask { crew: None, words: words.into(), workspace: None, in_folder: false, from_branch: None, choices: Default::default() }).unwrap() {
        Reply::Task { task } => task,
        r => panic!("create: {r:?}"),
    }
}

fn needs(c: &mut Client) -> Vec<NeedsItem> {
    match c.request(Request::ListNeeds).unwrap() {
        Reply::Needs { items } => items,
        r => panic!("list_needs: {r:?}"),
    }
}

/// The messages the bot sent so far: id, text and the labels of its buttons.
fn cards(f: &FakeBot) -> Vec<(i64, String, Vec<String>)> {
    f.sent_to("sendMessage")
        .iter()
        .map(|p| {
            let labels = p["reply_markup"]["inline_keyboard"].as_array().map(|rows| rows.iter().flat_map(|r| r.as_array().cloned().unwrap_or_default()).map(|b| b["text"].as_str().unwrap_or("").to_owned()).collect()).unwrap_or_default();
            (p["message_id"].as_i64().unwrap(), p["text"].as_str().unwrap_or("").to_owned(), labels)
        })
        .collect()
}

fn card_with(f: &FakeBot, needle: &str) -> (i64, String, Vec<String>) {
    let mut found = None;
    until(&format!("a message with {needle:?}"), || {
        found = cards(f).into_iter().find(|c| c.1.contains(needle));
        found.is_some()
    });
    found.unwrap()
}

fn person_words(c: &mut Client, t: &TaskId) -> Vec<String> {
    match c.request(Request::GetTranscript { task: t.clone() }).unwrap() {
        Reply::Transcript { transcript } => transcript.parts.iter().filter_map(|p| if let PartBody::Person { text } = &p.body { Some(text.clone()) } else { None }).collect(),
        r => panic!("{r:?}"),
    }
}

fn set_mode(c: &mut Client, m: PermissionMode) {
    let s = Settings { runtime: "claude".into(), permission_mode: m, own_mcp: false, queue_first: false, ask_first_subagent: false, cattains_by_hand: false, mac_may_sleep: false, resume_after_restart: false, settle_after_done: false };
    assert_eq!(c.request(Request::SetSettings { settings: s.clone() }).unwrap(), Reply::Settings { settings: s });
}

#[test]
fn it_is_off_until_turned_on_and_a_token_waits_for_the_switch() {
    let r = rig("channels-off", &[]);
    let mut c = r.client();
    let info = get(&mut c);
    assert_eq!((info.on, info.state, info.bot.clone(), info.code.clone()), (false, ChannelState::Off, None, None));
    assert!(matches!(token(&mut c, TOKEN), Reply::Error { code: ErrorCode::Refused, .. }), "a token is not taken while the switch is off");
    assert!(matches!(c.request(Request::GetChannel { channel: "slack".into() }).unwrap(), Reply::Error { code: ErrorCode::NotFound, .. }));
    // A task that needs the person: nothing is sent anywhere while it is off.
    create(&mut c, "Run the tests [fake:permission]");
    until("the request", || !needs(&mut c).is_empty());
    std::thread::sleep(Duration::from_millis(1500));
    assert!(r.fake.sent().is_empty(), "off: nothing is polled or sent: {:?}", r.fake.sent());
    assert!(!r.secrets.exists() || !std::fs::read_to_string(&r.secrets).unwrap().contains("telegram"));
    assert_eq!(on(&mut c, true).state, ChannelState::NeedsToken);
}

#[test]
fn a_token_is_checked_kept_in_the_keychain_only_and_one_code_pairs_one_chat() {
    let r = rig("channels-pair", &[]);
    let mut c = r.client();
    assert_eq!(on(&mut c, true).state, ChannelState::NeedsToken);
    // A token that is not a token, and one Telegram refuses: words, and nothing is kept.
    assert!(matches!(token(&mut c, "hello"), Reply::Error { code: ErrorCode::BadRequest, .. }));
    let Reply::Error { message, .. } = token(&mut c, "999999:ABC-another-token") else { panic!("a wrong token must be refused") };
    assert!(message.contains("did not accept that token"), "{message}");
    assert!(!r.secrets.exists() || !std::fs::read_to_string(&r.secrets).unwrap().contains("bot_token"));
    assert_eq!(get(&mut c).state, ChannelState::NeedsToken);

    let info = match token(&mut c, &format!("  {TOKEN} ")) {
        Reply::Channel { channel } => channel,
        r => panic!("{r:?}"),
    };
    assert_eq!((info.state, info.bot.as_deref()), (ChannelState::Pairing, Some("@neko_test_bot")));
    let code = info.code.clone().expect("a one-time code while pairing");
    // The token is in the secrets file under the plugin account, and in no other file of the data folder.
    let kept = std::fs::read_to_string(&r.secrets).unwrap();
    assert!(kept.contains("telegram/bot_token") && kept.contains(TOKEN));
    for entry in std::fs::read_dir(&r.d.dir).unwrap().flatten() {
        let p = entry.path();
        if p.is_file() && p != r.secrets {
            let bytes = std::fs::read(&p).unwrap();
            assert!(!bytes.windows(TOKEN.len()).any(|w| w == TOKEN.as_bytes()), "the token is in {}", p.display());
        }
    }
    assert!(!format!("{info:?}").contains(TOKEN), "a reply never carries the token");

    // A stranger who says something, and one who guesses: dropped and counted, never answered.
    r.fake.say(STRANGER, "Lee", "hello", None);
    r.fake.say(STRANGER, "Lee", "AAAA-AAAA", None);
    until("both to be dropped", || get(&mut c).dropped == 2);
    assert!(r.fake.sent_to("sendMessage").is_empty(), "a stranger is told nothing");
    assert_eq!(get(&mut c).state, ChannelState::Pairing);

    // The code from the right chat pairs it; the push tells the app.
    r.fake.say(ASHA, "Asha", &code.to_lowercase().replace('-', " "), None);
    let end = Instant::now() + T;
    let mut seen = None;
    while seen.is_none() && Instant::now() < end {
        if let Some(ServerMessage::Event { change: Change::ChannelChanged { channel }, .. }) = c.next_event(Duration::from_millis(200)).unwrap()
            && channel.state == ChannelState::Paired
        {
            seen = Some(channel);
        }
    }
    let paired = seen.expect("a channel_changed push when paired");
    assert_eq!((paired.owner.as_deref(), paired.code), (Some("Asha"), None));
    assert!(cards(&r.fake).iter().any(|c| c.1.starts_with("Paired.")), "the chat is told");

    // Once paired, a stranger with the same code, and the owner's old code, mean nothing.
    r.fake.say(STRANGER, "Lee", &code, None);
    until("the stranger to be dropped", || get(&mut c).dropped == 3);
    assert_eq!(get(&mut c).owner.as_deref(), Some("Asha"));
}

#[test]
fn a_request_in_the_chat_is_answered_by_a_button_and_it_is_the_same_record_as_the_app() {
    let r = rig("channels-allow", &[]);
    let mut c = r.client();
    paired(&r, &mut c);
    let task = create(&mut c, "Run the tests [fake:permission]");
    let (mid, text, buttons) = card_with(&r.fake, "Wants to run");
    assert!(text.contains("Run the tests") && text.contains("cargo test"), "{text}");
    assert_eq!(buttons, ["Allow once", "Deny"]);
    // A stranger pressing the owner's button does nothing.
    assert!(r.fake.press(STRANGER, Some(mid), "a"));
    until("the stranger's press to be dropped", || get(&mut c).dropped >= 1);
    assert_eq!(needs(&mut c).len(), 1, "still waiting");
    // The owner's press answers it.
    assert!(r.fake.press(ASHA, Some(mid), "a"));
    until("the request to leave Needs you", || needs(&mut c).is_empty());
    until("the card to be closed", || r.fake.message(mid).is_some_and(|m| m["text"].as_str().unwrap_or("").contains("Allowed once. (from Telegram)")));
    assert_eq!(r.fake.message(mid).unwrap()["reply_markup"]["inline_keyboard"].as_array().map(Vec::len), Some(0), "its buttons are gone");
    let Reply::Transcript { transcript } = c.request(Request::GetTranscript { task: task.id.clone() }).unwrap() else { panic!() };
    assert!(transcript.permissions.iter().all(|p| p.state == PermissionState::Allowed), "the app's own record says allowed: {:?}", transcript.permissions);
    // A press on the same card again is answered, not done twice.
    assert!(r.fake.press(ASHA, Some(mid), "d"));
    until("a toast", || r.fake.sent_to("answerCallbackQuery").iter().any(|p| p["text"] == "That was already answered."));
}

#[test]
fn an_answer_in_the_app_closes_the_card_in_the_chat() {
    let r = rig("channels-app-first", &[]);
    let mut c = r.client();
    paired(&r, &mut c);
    create(&mut c, "Run the tests [fake:permission]");
    let (mid, _, _) = card_with(&r.fake, "Wants to run");
    let item = needs(&mut c).remove(0);
    let Need::Permission { permission } = item.need else { panic!() };
    assert_eq!(c.request(Request::AnswerPermission { permission: permission.id, decision: Decision::Deny, answers: vec![], note: None }).unwrap(), Reply::Ok);
    until("the card to say it is no longer waiting", || r.fake.message(mid).is_some_and(|m| m["text"].as_str().unwrap_or("").ends_with("No longer waiting.")));
    // Nothing is sent twice.
    std::thread::sleep(Duration::from_millis(600));
    assert_eq!(cards(&r.fake).iter().filter(|c| c.1.contains("Wants to run")).count(), 1);
}

#[test]
fn a_destructive_request_is_not_answerable_from_the_chat() {
    let r = rig("channels-destructive", &[]);
    let mut c = r.client();
    set_mode(&mut c, PermissionMode::Ask);
    paired(&r, &mut c);
    create(&mut c, "Tidy the branch [fake:destructive]");
    let (mid, text, buttons) = card_with(&r.fake, "Open Neko to answer this.");
    assert!(buttons.is_empty(), "no button on a request that deletes: {buttons:?}");
    assert!(text.contains("deletes or overwrites"), "{text}");
    // Even a made-up press does nothing, and the request still waits.
    assert!(r.fake.press(ASHA, Some(mid), "a"));
    until("the toast", || r.fake.sent_to("answerCallbackQuery").iter().any(|p| p["text"] == "That was already answered." || p["text"] == "Open Neko to answer this."));
    assert_eq!(needs(&mut c).len(), 1);
    // And a reply to it is refused in words.
    r.fake.say(ASHA, "Asha", "yes do it", Some(mid));
    until("the refusal", || cards(&r.fake).iter().any(|c| c.1.contains("waiting for Allow once or Deny") || c.1.contains("Open Neko")) && r.fake.sent_to("sendMessage").len() >= 2);
    assert_eq!(needs(&mut c).len(), 1, "still waiting");
}

#[test]
fn a_question_is_answered_by_a_reply_and_a_reply_to_a_thread_goes_into_it() {
    let r = rig("channels-question", &[]);
    let mut c = r.client();
    paired(&r, &mut c);
    let task = create(&mut c, "Rename the button [fake:question]");
    let (mid, text, _) = card_with(&r.fake, "Should I rename all four");
    assert!(text.contains("Has a question") && text.contains("Reply to this message"), "{text}");
    r.fake.say(ASHA, "Asha", "All four.", Some(mid));
    until("the answer to reach the thread", || person_words(&mut c, &task.id) == ["All four."]);
    until("the card to be closed", || r.fake.message(mid).is_some_and(|m| m["text"].as_str().unwrap_or("").contains("Answered. (from Telegram)")));
    // The thread is a thread again: a reply to its old card is a plain message into it.
    until("the thread to rest", || {
        let Reply::Task { task: t } = c.request(Request::GetTask { task: task.id.clone() }).unwrap() else { return false };
        t.status != TaskStatus::Working
    });
    r.fake.say(ASHA, "Asha", "Thanks, one more thing", Some(mid));
    until("the second message to reach the thread", || person_words(&mut c, &task.id).len() == 2);
    assert_eq!(person_words(&mut c, &task.id)[1], "Thanks, one more thing");
    // Words that are not a reply get the help; a stranger's words get nothing.
    let before = r.fake.sent_to("sendMessage").len();
    r.fake.say(ASHA, "Asha", "hello?", None);
    until("the help", || r.fake.sent_to("sendMessage").len() > before);
    assert!(cards(&r.fake).last().unwrap().1.contains("Reply to one of my messages"));
}

#[test]
fn a_plan_is_approved_or_kept_and_one_question_is_picked() {
    let r = rig("channels-plan", &[]);
    let mut c = r.client();
    paired(&r, &mut c);
    create(&mut c, "Plan it [fake:plan]");
    let (mid, text, buttons) = card_with(&r.fake, "1. Rename the Settings button");
    assert!(text.contains("Has a plan for you to approve"), "{text}");
    assert_eq!(buttons, ["Approve", "Keep planning"]);
    r.fake.say(ASHA, "Asha", "Smaller steps, please", Some(mid));
    until("the plan to go back with the note", || r.fake.message(mid).is_some_and(|m| m["text"].as_str().unwrap_or("").contains("Sent back to keep planning.")));
    until("the list to empty", || needs(&mut c).is_empty());

    create(&mut c, "Which one [fake:askq]");
    let (mid, text, buttons) = card_with(&r.fake, "Which branch should it go on?");
    assert!(text.contains("Has a question"), "{text}");
    assert_eq!(buttons, ["main", "release"]);
    assert!(r.fake.press(ASHA, Some(mid), "o1"));
    until("the pick to close the card", || r.fake.message(mid).is_some_and(|m| m["text"].as_str().unwrap_or("").contains("Answered. (from Telegram)")));
    until("the list to empty", || needs(&mut c).is_empty());
}

#[test]
fn off_stops_the_channel_and_on_again_sends_what_waits() {
    let r = rig("channels-off-again", &[]);
    let mut c = r.client();
    paired(&r, &mut c);
    assert!(!on(&mut c, false).on);
    let before = r.fake.sent().len();
    create(&mut c, "Run the tests [fake:permission]");
    until("the request", || !needs(&mut c).is_empty());
    std::thread::sleep(Duration::from_millis(1500));
    assert_eq!(r.fake.sent().len(), before, "off: nothing is sent, nothing is read");
    // A message in the chat while it is off is not read either.
    r.fake.say(ASHA, "Asha", "hello", None);
    std::thread::sleep(Duration::from_millis(1200));
    assert_eq!(r.fake.sent().len(), before);
    let again = on(&mut c, true);
    assert_eq!(again.state, ChannelState::Paired, "the pairing was kept");
    card_with(&r.fake, "Wants to run");
}

#[test]
fn unpairing_forgets_the_chat_and_removing_leaves_nothing_behind() {
    let r = rig("channels-remove", &[]);
    let mut c = r.client();
    paired(&r, &mut c);
    create(&mut c, "Run the tests [fake:permission]");
    card_with(&r.fake, "Wants to run");
    let info = channel(&mut c, Request::UnpairChannel { channel: "telegram".into() });
    assert_eq!((info.state, info.owner.clone(), info.bot.as_deref()), (ChannelState::Pairing, None, Some("@neko_test_bot")));
    assert!(info.code.is_some(), "a new code, for pairing again");
    assert!(std::fs::read_to_string(&r.secrets).unwrap().contains(TOKEN), "unpairing keeps the token");
    // Asha is a stranger now.
    r.fake.say(ASHA, "Asha", "hello", None);
    until("Asha to be dropped", || get(&mut c).dropped >= 1);

    let gone = channel(&mut c, Request::RemoveChannel { channel: "telegram".into() });
    assert_eq!((gone.on, gone.state, gone.bot, gone.owner, gone.code), (false, ChannelState::Off, None, None, None));
    assert!(!std::fs::read_to_string(&r.secrets).unwrap().contains("telegram"), "the token is out of the Keychain");
    drop(c);
    let mut d = r.d;
    assert!(d.stop().success());
    let store = neko_core::Store::open(&d.dir.join("neko.sqlite3")).unwrap();
    assert_eq!(store.channel_row("telegram").unwrap(), neko_core::channel::Row::default());
    assert!(store.sent_need_ids("telegram").unwrap().is_empty());
    assert!(!store.bundled_on("telegram").unwrap());
}

#[test]
fn the_pairing_and_what_was_sent_survive_a_restart_and_nothing_is_sent_twice() {
    let dir = temp_dir("channels-restart");
    let fake = FakeBot::start(TOKEN, None).unwrap();
    let secrets = dir.join("secrets-test.json");
    let (addr, s) = (fake.addr(), secrets.to_string_lossy().into_owned());
    let env = [("NEKO_TELEGRAM_API", addr.as_str()), ("NEKO_SECRETS_FILE", s.as_str()), ("NEKO_TELEGRAM_POLL_SECS", "1")];
    let mut d = Daemon::start_with(dir.clone(), &env);
    d.keep_dir = true;
    let r = Rig { d, fake, secrets };
    let mut c = r.client();
    paired(&r, &mut c);
    create(&mut c, "Run the tests [fake:permission]");
    card_with(&r.fake, "Wants to run");
    drop(c);
    let Rig { mut d, fake, .. } = r;
    assert!(d.stop().success());
    drop(d);
    let d = Daemon::start_with(dir.clone(), &env);
    let mut c = d.client();
    until("it to be paired again, from the store", || get(&mut c).state == ChannelState::Paired);
    std::thread::sleep(Duration::from_millis(1500));
    assert_eq!(cards(&fake).iter().filter(|c| c.1.contains("Wants to run")).count(), 1, "the same card is not sent again");
    drop(c);
    drop(d);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_morning_briefing_is_one_message_to_the_paired_chat() {
    let r = rig("channels-briefing", &[("NEKO_TELEGRAM_MORNING_NOW", "1")]);
    let mut c = r.client();
    // News first: a finished thread.
    create(&mut c, "Say hi [fake:plain]");
    until("the thread to finish", || {
        let Reply::Tasks { tasks } = c.request(Request::ListTasks).unwrap() else { return false };
        tasks.iter().any(|t| t.status == TaskStatus::Done)
    });
    paired(&r, &mut c);
    let (_, text, buttons) = card_with(&r.fake, "Good morning.");
    assert!(buttons.is_empty() && text.contains("Finished") && text.contains("Say hi"), "{text}");
    std::thread::sleep(Duration::from_millis(1500));
    assert_eq!(cards(&r.fake).iter().filter(|c| c.1.starts_with("Good morning.")).count(), 1, "once");
}
