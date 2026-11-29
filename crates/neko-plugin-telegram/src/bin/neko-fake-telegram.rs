//! A fake Telegram Bot API on its own, for trying the channel by hand: prints its address and runs until its standard input closes.
//! Arguments: the token it accepts (default a placeholder) and a log file. Tests and the QA rig use `neko_plugin_telegram::fake`
//! in-process instead.

use std::io::Read;

fn main() {
    let token = std::env::args().nth(1).unwrap_or_else(|| "123456:ABC-placeholder-token".to_owned());
    let log = std::env::args().nth(2).map(std::path::PathBuf::from);
    let fake = neko_plugin_telegram::fake::FakeBot::start(&token, log).expect("a loopback port");
    println!("{}", fake.addr());
    let _ = std::io::stdin().read_to_end(&mut Vec::new());
}
