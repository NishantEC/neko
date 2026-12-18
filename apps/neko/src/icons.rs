//! Neko's own glyphs, drawn on rune-ui's 16 point grid and 1.5 stroke in `currentColor`, for what rune-ui's set lacks.

use rune::Icon;

/// A window with its sidebar: Show / Hide sidebar.
pub static SIDEBAR: Icon = Icon {
    name: "neko-sidebar",
    view: 16.0,
    body: r#"<rect x="2.25" y="3" width="11.5" height="10" rx="2.25" fill="none" stroke="currentColor" stroke-width="1.5"/><path d="M6.25 3.25v9.5" fill="none" stroke="currentColor" stroke-width="1.5"/>"#,
};

/// Two arrows chasing round: Rounds, work that starts by itself.
pub static ROUNDS: Icon = Icon {
    name: "neko-rounds",
    view: 16.0,
    body: r#"<path d="M2.75 7.25V7A3 3 0 0 1 5.75 4h6.5" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"/><path d="m10.25 1.75 2.25 2.25-2.25 2.25" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"/><path d="M13.25 8.75V9a3 3 0 0 1-3 3h-6.5" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"/><path d="m5.75 14.25-2.25-2.25 2.25-2.25" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"/>"#,
};

/// A dashed box with a pointer arrow: Point at an element in the Browser tab, and the chip it leaves in the composer.
pub static POINT: Icon = Icon {
    name: "neko-point",
    view: 16.0,
    body: r#"<path d="M2.75 6.5V4.5a1.75 1.75 0 0 1 1.75-1.75h2M9.5 2.75h2a1.75 1.75 0 0 1 1.75 1.75v2M2.75 9.5v2A1.75 1.75 0 0 0 4.5 13.25h1.5" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"/><path d="M8 7.25 13 9.4 10.7 10.5 9.6 12.8Z" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linejoin="round"/>"#,
};

/// An open eye: a watch, files a thread waits to see change.
pub static EYE: Icon = Icon {
    name: "neko-eye",
    view: 16.0,
    body: r#"<path d="M1.75 8s2.25-4.25 6.25-4.25S14.25 8 14.25 8 12 12.25 8 12.25 1.75 8 1.75 8z" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linejoin="round"/><circle cx="8" cy="8" r="1.75" fill="none" stroke="currentColor" stroke-width="1.5"/>"#,
};

/// A pencil over a page: New thread.
pub static COMPOSE: Icon = Icon {
    name: "neko-compose",
    view: 16.0,
    body: r#"<path d="M7.25 3H5a2.25 2.25 0 0 0-2.25 2.25v5.75A2.25 2.25 0 0 0 5 13.25h5.75A2.25 2.25 0 0 0 13 11V8.75" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"/><path d="M11.6 2.6a1.35 1.35 0 0 1 1.9 1.9L8.4 9.6l-2.4.5.5-2.4z" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linejoin="round"/>"#,
};

/// A folder with a plus: Add project….
pub static FOLDER_PLUS: Icon = Icon {
    name: "neko-folder-plus",
    view: 16.0,
    body: r#"<path d="M13.5 8V6.3c0-.8-.7-1.5-1.5-1.5H8L6.4 3H4c-.8 0-1.5.7-1.5 1.5v7c0 .8.7 1.5 1.5 1.5h4.5" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linejoin="round" stroke-linecap="round"/><path d="M12 10v4M10 12h4" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"/>"#,
};

/// A sun rising over a line: the Briefing, what happened while you were away.
pub static BRIEFING: Icon = Icon {
    name: "neko-briefing",
    view: 16.0,
    body: r#"<path d="M4.25 10.75a3.75 3.75 0 0 1 7.5 0" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"/><path d="M1.75 10.75h12.5M5 13.5h6M8 2.25v1.5M3.6 5.1l1 1M12.4 5.1l-1 1" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"/>"#,
};

/// Three lines of different lengths: View, how the threads are grouped.
pub static LIST: Icon = Icon {
    name: "neko-list",
    view: 16.0,
    body: r#"<path d="M2.75 4.25h10.5M2.75 8h7.5M2.75 11.75h4.5" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"/>"#,
};

/// A drawing pin: Pinned, the threads kept at the top.
pub static PIN: Icon = Icon {
    name: "neko-pin",
    view: 16.0,
    body: r#"<path d="M5.5 2.75h5M6.5 2.75v4L4.75 9.25h6.5L9.5 6.75v-4M8 9.25v4" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"/>"#,
};

/// A line that forks: the branch a new thread starts from.
pub static BRANCH: Icon = Icon {
    name: "neko-branch",
    view: 16.0,
    body: r#"<circle cx="4.75" cy="3.75" r="1.5" fill="none" stroke="currentColor" stroke-width="1.5"/><circle cx="4.75" cy="12.25" r="1.5" fill="none" stroke="currentColor" stroke-width="1.5"/><circle cx="11.25" cy="5.75" r="1.5" fill="none" stroke="currentColor" stroke-width="1.5"/><path d="M4.75 5.25v5.5M11.25 7.25c0 2.4-2 3.1-4.6 3.5" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"/>"#,
};

/// A cat's head, ears up: Settings ▸ Cattains.
pub static CAT: Icon = Icon {
    name: "neko-cat",
    view: 16.0,
    body: r#"<path d="M2.75 12.25V3.5l3 2.5h4.5l3-2.5v8.75a1 1 0 0 1-1 1h-8.5a1 1 0 0 1-1-1Z" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linejoin="round"/><circle cx="6" cy="9.25" r="0.9" fill="currentColor"/><circle cx="10" cy="9.25" r="0.9" fill="currentColor"/>"#,
};

/// A paw: Settings ▸ Kittens.
pub static PAW: Icon = Icon {
    name: "neko-paw",
    view: 16.0,
    body: r#"<path d="M8 8.25c-2 0-3.75 1.9-3.75 3.4 0 .95.75 1.6 1.7 1.6.75 0 1.3-.4 2.05-.4s1.3.4 2.05.4c.95 0 1.7-.65 1.7-1.6 0-1.5-1.75-3.4-3.75-3.4Z" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linejoin="round"/><circle cx="3.4" cy="6.9" r="1.2" fill="currentColor"/><circle cx="6.1" cy="4.1" r="1.2" fill="currentColor"/><circle cx="9.9" cy="4.1" r="1.2" fill="currentColor"/><circle cx="12.6" cy="6.9" r="1.2" fill="currentColor"/>"#,
};

/// A paper plane: Telegram, and what is sent to a chat.
pub static PLANE: Icon = Icon {
    name: "neko-plane",
    view: 16.0,
    body: r#"<path d="M13.5 2.5 2.5 6.9l4.1 1.8 1.8 4.8Z" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linejoin="round"/><path d="M6.6 8.7 13.5 2.5" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"/>"#,
};

/// A drive: Settings ▸ Storage.
pub static DRIVE: Icon = Icon {
    name: "neko-drive",
    view: 16.0,
    body: r#"<rect x="2.25" y="3.75" width="11.5" height="8.5" rx="2" fill="none" stroke="currentColor" stroke-width="1.5"/><path d="M2.5 8.75h11" fill="none" stroke="currentColor" stroke-width="1.5"/><circle cx="10.75" cy="10.5" r="0.85" fill="currentColor"/>"#,
};

/// Two bars: a thread or kitten that waits (on its subagents, its crew, or the agents above it). Still, because it is not busy.
pub static PAUSE: Icon = Icon {
    name: "neko-pause",
    view: 16.0,
    body: r#"<path d="M6 4.25v7.5M10 4.25v7.5" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"/>"#,
};

/// A dashed ring: queued, waiting its turn to start.
pub static QUEUED: Icon = Icon {
    name: "neko-queued",
    view: 16.0,
    body: r#"<path d="M8.48 2.52A5.5 5.5 0 0 1 10.75 3.24M12.21 4.46A5.5 5.5 0 0 1 13.31 6.58M13.48 8.48A5.5 5.5 0 0 1 12.76 10.75M11.54 12.21A5.5 5.5 0 0 1 9.42 13.31M7.52 13.48A5.5 5.5 0 0 1 5.25 12.76M3.79 11.54A5.5 5.5 0 0 1 2.69 9.42M2.52 7.52A5.5 5.5 0 0 1 3.24 5.25M4.46 3.79A5.5 5.5 0 0 1 6.58 2.69" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"/>"#,
};

/// Two arrows out to the corners: Expand (Review takes the conversation's area).
pub static EXPAND: Icon = Icon {
    name: "neko-expand",
    view: 16.0,
    body: r#"<path d="M9.5 2.75h3.75V6.5M13.25 2.75 9 7M6.5 13.25H2.75V9.5M2.75 13.25 7 9" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"/>"#,
};

/// Two arrows in from the corners: Collapse (Review goes back to the pane).
pub static COLLAPSE: Icon = Icon {
    name: "neko-collapse",
    view: 16.0,
    body: r#"<path d="M13.25 7H9V2.75M9 7l4.25-4.25M2.75 9H7v4.25M7 9l-4.25 4.25" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"/>"#,
};

/// The delete key (⌫), for a keycap: a key pointing left with a cross in it (rune-ui's Kbd draws ⌘ ⌥ ⇧ ⌃ ↩ only; an upstream ask).
pub static KEY_DELETE: Icon = Icon {
    name: "neko-key-delete",
    view: 16.0,
    body: r#"<path d="M5.6 3.75h6.4a1.75 1.75 0 0 1 1.75 1.75v5a1.75 1.75 0 0 1-1.75 1.75H5.6L2.25 8z" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linejoin="round"/><path d="m7.6 6.4 3.2 3.2m0-3.2-3.2 3.2" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round"/>"#,
};

/// An arrow into a tray: bring something in (Import from Claude Code).
pub static IMPORT: Icon = Icon {
    name: "neko-import",
    view: 16.0,
    body: r#"<path d="M8 2.5v7.25" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"/><path d="m5 7 3 3 3-3" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"/><path d="M2.75 10.25v1.5a1.5 1.5 0 0 0 1.5 1.5h7.5a1.5 1.5 0 0 0 1.5-1.5v-1.5" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"/>"#,
};

/// A pencil: Edit message.
pub static PENCIL: Icon = Icon {
    name: "neko-pencil",
    view: 16.0,
    body: r#"<path d="M10.6 3.1a1.4 1.4 0 0 1 2 0l.3.3a1.4 1.4 0 0 1 0 2L6.2 12.1l-3 .8.8-3z" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linejoin="round"/><path d="m9.4 4.4 2.2 2.2" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"/>"#,
};

/// A pull request: two ends joined by a line, the arrow into the base (a thread's PR in the Sidebar lab's rows).
pub static PULL_REQUEST: Icon = Icon {
    name: "neko-pull-request",
    view: 16.0,
    body: r#"<circle cx="4.5" cy="3.75" r="1.5" fill="none" stroke="currentColor" stroke-width="1.5"/><circle cx="4.5" cy="12.25" r="1.5" fill="none" stroke="currentColor" stroke-width="1.5"/><circle cx="11.5" cy="12.25" r="1.5" fill="none" stroke="currentColor" stroke-width="1.5"/><path d="M4.5 5.25v5.5M11.5 10.75V6.25a2 2 0 0 0-2-2H7.25" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"/><path d="m8.75 2.75-1.5 1.5 1.5 1.5" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"/>"#,
};

/// A merged pull request: two lines meeting (the lab's merged PR).
pub static MERGED: Icon = Icon {
    name: "neko-merged",
    view: 16.0,
    body: r#"<circle cx="4.5" cy="3.75" r="1.5" fill="none" stroke="currentColor" stroke-width="1.5"/><circle cx="4.5" cy="12.25" r="1.5" fill="none" stroke="currentColor" stroke-width="1.5"/><circle cx="11.5" cy="8.75" r="1.5" fill="none" stroke="currentColor" stroke-width="1.5"/><path d="M4.5 5.25v5.5M4.5 5.75c0 2 1.5 3 5.5 3" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"/>"#,
};

/// A funnel: Filter.
pub static FILTER: Icon = Icon {
    name: "neko-filter",
    view: 16.0,
    body: r#"<path d="M2.75 3.5h10.5L9.25 8.4v3.85l-2.5 1.25V8.4Z" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linejoin="round"/>"#,
};

/// A dial with its needle: Usage, the limits.
pub static GAUGE: Icon = Icon {
    name: "neko-gauge",
    view: 16.0,
    body: r#"<path d="M2.9 11.75a5.5 5.5 0 1 1 10.2 0" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"/><path d="m8 9 2.4-2.6" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"/><circle cx="8" cy="9" r="1" fill="currentColor"/>"#,
};

/// A question mark in a circle: Help.
pub static HELP: Icon = Icon {
    name: "neko-help",
    view: 16.0,
    body: r#"<circle cx="8" cy="8" r="5.75" fill="none" stroke="currentColor" stroke-width="1.5"/><path d="M6.4 6.4a1.65 1.65 0 0 1 3.2.55c0 1.1-1.6 1.4-1.6 2.3" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"/><circle cx="8" cy="11.1" r="0.85" fill="currentColor"/>"#,
};

/// A crescent moon: snoozed, back later.
pub static MOON: Icon = Icon {
    name: "neko-moon",
    view: 16.0,
    body: r#"<path d="M12.9 9.6A5.25 5.25 0 0 1 6.4 3.1a5.25 5.25 0 1 0 6.5 6.5Z" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linejoin="round"/>"#,
};

/// A box with its lid: Settled, put away.
pub static ARCHIVE_BOX: Icon = Icon {
    name: "neko-archive-box",
    view: 16.0,
    body: r#"<rect x="2.25" y="3" width="11.5" height="3" rx="1" fill="none" stroke="currentColor" stroke-width="1.5"/><path d="M3.25 6v5.75a1.25 1.25 0 0 0 1.25 1.25h7a1.25 1.25 0 0 0 1.25-1.25V6M6.5 8.75h3" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"/>"#,
};

/// A head and shoulders in a ring: a Claude account (Settings > Accounts, the Account chip).
pub static ACCOUNT: Icon = Icon {
    name: "neko-account",
    view: 16.0,
    body: r#"<circle cx="8" cy="8" r="6.25" fill="none" stroke="currentColor" stroke-width="1.5"/><circle cx="8" cy="6.5" r="2" fill="none" stroke="currentColor" stroke-width="1.5"/><path d="M4.25 12.5c.6-1.7 2-2.5 3.75-2.5s3.15.8 3.75 2.5" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"/>"#,
};

/// A painter's palette: Settings ▸ Appearance.
pub static PALETTE: Icon = Icon {
    name: "neko-palette",
    view: 16.0,
    body: r#"<path d="M8 2.25a5.75 5.75 0 1 0 0 11.5c.95 0 1.45-.6 1.45-1.3 0-.9-.7-1.1-.7-1.9 0-.7.55-1.15 1.25-1.15h1.5A2.5 2.5 0 0 0 14 7.05C14 4.3 11.4 2.25 8 2.25Z" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linejoin="round"/><circle cx="5" cy="7.6" r="0.9" fill="currentColor"/><circle cx="6.6" cy="4.9" r="0.9" fill="currentColor"/><circle cx="9.6" cy="4.9" r="0.9" fill="currentColor"/>"#,
};

/// A capital T with its serif: the text size.
pub static TEXT_SIZE: Icon = Icon {
    name: "neko-text-size",
    view: 16.0,
    body: r#"<path d="M3 4.75V3.25h10v1.5M8 3.5v9.25M6.25 12.75h3.5" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"/>"#,
};

/// A double arrow across: how wide a thing may run.
pub static WIDTH: Icon = Icon {
    name: "neko-width",
    view: 16.0,
    body: r#"<path d="M2.25 8h11.5M5 5.25 2.25 8 5 10.75M11 5.25 13.75 8 11 10.75" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"/>"#,
};

/// A ring half filled: contrast.
pub static CONTRAST: Icon = Icon {
    name: "neko-contrast",
    view: 16.0,
    body: r#"<circle cx="8" cy="8" r="5.6" fill="none" stroke="currentColor" stroke-width="1.5"/><path d="M8 2.4a5.6 5.6 0 0 1 0 11.2Z" fill="currentColor"/>"#,
};

/// Lines blown past: motion.
pub static MOTION: Icon = Icon {
    name: "neko-motion",
    view: 16.0,
    body: r#"<path d="M2.25 6.25h6.5a1.85 1.85 0 1 0-1.85-1.85M2.25 9.75h9.5a1.85 1.85 0 1 1-1.85 1.85M2.25 8h4.5" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"/>"#,
};

/// A sun: the Mac kept awake.
pub static SUN: Icon = Icon {
    name: "neko-sun",
    view: 16.0,
    body: r#"<circle cx="8" cy="8" r="2.5" fill="none" stroke="currentColor" stroke-width="1.5"/><path d="M8 2v1.5M8 12.5V14M2 8h1.5M12.5 8H14M3.75 3.75l1.05 1.05M11.2 11.2l1.05 1.05M3.75 12.25l1.05-1.05M11.2 4.8l1.05-1.05" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"/>"#,
};

/// An arrow leaving through the top right: opens something outside Neko (System Settings).
pub static ARROW_OUT: Icon = Icon {
    name: "neko-arrow-out",
    view: 16.0,
    body: r#"<path d="M5.25 10.75 10.75 5.25M6 5.25h4.75V10" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"/>"#,
};
