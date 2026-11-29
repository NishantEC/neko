//! Neko's bundled Telegram channel (docs/knowledge/channels.md): the Bot API over the system `curl`, no TLS library of our own, and a
//! fake Bot API server (`fake`) for tests and the QA rig. The daemon's `channels::telegram` does the pairing, the sending and the
//! answers; this crate only speaks to Telegram and reads what comes back.
//!
//! **The token never leaves curl's standard input.** A URL on a command line is readable by any process of the same user while curl
//! runs, and the token is in the URL (`/bot<token>/method`). So curl is started with `--config -` and gets its URL, headers and body
//! on standard input, where nothing but curl reads them.

pub mod api;
pub mod fake;

pub use api::{Api, ApiError, Me, Update};
