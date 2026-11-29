//! A fake Chrome on its own, for trying the browser plugin's page code by hand: prints its debugging address and runs until its
//! standard input closes. Tests and the QA rig use `neko_plugin_browser::fake` in-process instead.

use std::io::Read;

fn main() {
    let url = std::env::args().nth(1);
    let fake = neko_plugin_browser::fake::FakeCdp::start(url.as_deref()).expect("a loopback port");
    println!("{}", fake.addr());
    let _ = std::io::stdin().read_to_end(&mut Vec::new());
}
