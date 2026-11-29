//! The Bot API client against the fake Bot API on 127.0.0.1, through the real system curl. Never the real Telegram.

use neko_plugin_telegram::fake::FakeBot;
use neko_plugin_telegram::{Api, ApiError, Update};

const TOKEN: &str = "123456:ABC-placeholder-token";

#[test]
fn get_me_send_edit_poll_and_answer_work_through_curl() {
    let fake = FakeBot::start(TOKEN, None).unwrap();
    let api = Api::new(&fake.addr(), TOKEN).unwrap();
    let me = api.get_me().unwrap();
    assert_eq!(me.username, "neko_test_bot");

    let rows = vec![vec![("Allow once".to_owned(), "a".to_owned()), ("Deny".to_owned(), "d".to_owned())]];
    let mid = api.send_message(1001, "Fix login\nWants to run \"cargo test\" and a \\ too", &rows).unwrap();
    let sent = fake.sent_to("sendMessage");
    assert_eq!(sent[0]["text"], "Fix login\nWants to run \"cargo test\" and a \\ too", "quotes, newlines and backslashes survive the config");
    assert_eq!(sent[0]["reply_markup"]["inline_keyboard"][0][1]["callback_data"], "d");

    api.edit_message(1001, mid, "Answered.", &vec![]).unwrap();
    assert_eq!(fake.message(mid).unwrap()["text"], "Answered.");
    assert_eq!(fake.message(mid).unwrap()["reply_markup"]["inline_keyboard"].as_array().unwrap().len(), 0);

    fake.say(1001, "Asha", "hello", None);
    assert!(fake.press(1001, None, "a"));
    let ups = api.get_updates(0, 1, None).unwrap();
    assert_eq!(ups.len(), 2);
    assert!(matches!(&ups[0], Update::Message { text: Some(t), private: true, .. } if t == "hello"));
    let Update::Callback { id, data, message_id, .. } = &ups[1] else { panic!("{:?}", ups[1]) };
    assert_eq!((data.as_str(), *message_id), ("a", mid));
    api.answer_callback(id, "Allowed once.").unwrap();
    // The offset confirms: nothing comes again.
    assert!(api.get_updates(ups[1].id() + 1, 0, None).unwrap().is_empty());
}

#[test]
fn a_wrong_token_is_refused_and_a_dead_address_is_unreachable() {
    let fake = FakeBot::start(TOKEN, None).unwrap();
    let wrong = Api::new(&fake.addr(), "999999:ABC-another-token").unwrap();
    let e = wrong.get_me().unwrap_err();
    assert!(e.token_refused(), "{e:?}");
    let dead = Api::new("http://127.0.0.1:9", TOKEN).unwrap();
    assert!(matches!(dead.get_me(), Err(ApiError::Unreachable(_))));
    let long = "x".repeat(5000);
    let api = Api::new(&fake.addr(), TOKEN).unwrap();
    assert!(matches!(api.send_message(1, &long, &vec![]), Err(ApiError::Refused { code: 400, .. })), "Telegram refuses a message past 4096");
}

#[test]
fn a_long_poll_wakes_when_an_update_arrives() {
    let fake = FakeBot::start(TOKEN, None).unwrap();
    let api = Api::new(&fake.addr(), TOKEN).unwrap();
    let t = std::time::Instant::now();
    let h = std::thread::spawn({
        let fake_addr = fake.addr();
        move || Api::new(&fake_addr, TOKEN).unwrap().get_updates(0, 20, None).unwrap()
    });
    std::thread::sleep(std::time::Duration::from_millis(300));
    fake.say(1001, "Asha", "now", None);
    let ups = h.join().unwrap();
    assert_eq!(ups.len(), 1);
    assert!(t.elapsed().as_secs() < 3, "it did not wait out the poll");
    let _ = api;
}
