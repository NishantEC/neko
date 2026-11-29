# The browser (Lane D, 2026-11-29)

A browser of its own for each cat: a bundled plugin, off until the person turns it on. Protocol 33, store 25 (Lane A took 32; main has store 24).
Behaviour taken from OpenMausBot (Apache-2.0: a Chromium profile per bot driven over CDP, watched, taken over for sign-in) and, as
behaviour only, from a closed product. No code was copied: the CDP client is written here.

## What the person can do

- **Settings ▸ Plugins ▸ Browser** (the card above the other plugins; `browser_view.rs`): a switch (off at first), which Chrome it uses
  or, with none on this Mac, "No Chrome was found on this Mac …", what it will and will not do, how many cats have a profile, and
  **Remove…**. Remove asks once more on the card and says what goes: "This deletes the browser profiles of 2 cats, with every sign-in
  in them." Then every browser is closed, `<data>/browser/` is deleted and the plugin is off. Off alone closes the browsers and keeps
  the profiles.
- **The Browser tab** of the right pane (only while the plugin is on): "mochi's browser", its state (Not open, Open, You have it), the
  page's title and address, the latest picture, **Take over**. While the cat works the picture follows each step; the tab asks for it
  every 1.5 s, one request at a time, only while it is on screen.
- **Take over** closes the cat's headless browser and opens the same profile in a window the person can use, on the page the cat was
  on. The tab says "You have it" and has one button, **I'm done**. The cat's browser tools answer "taken over; wait" and start
  nothing. **I'm done** closes the window (the profile is written out, so the sign-in stays) and the cat has its browser again, opened
  headless on that page.

## What a cat gets

While the plugin is on, Neko's own MCP server (`neko-daemon --mcp`) lists five more tools, `mcp__neko__browser_*`
(`neko_plugin_browser::tools`): `browser_open {url}`, `browser_read`, `browser_click {selector | text}`, `browser_type {selector | field,
text, submit}` and `browser_screenshot` (returned to the agent as an image too). Off, they are not listed and a call fails ("No such
tool"). A bundled plugin needs no manifest or digest approval: it is compiled in, so it cannot be swapped under the person.

- **Which browser.** One for each cat (the thread's cat; a thread with no cat has its own; a kitten uses its thread's). The profile is
  `<data>/browser/profiles/<cat id>/chrome`, the `--user-data-dir` of the Chrome it starts, so a sign-in belongs to one cat and the
  person's own Chrome (windows, tabs, extensions, sign-ins) is never touched.
- **When it runs.** Started by a cat's first browser tool, headless (`--headless=new`, 1280 by 800), closed after five idle minutes
  (the profile stays), and closed when the daemon stops. A browser a dead daemon left is stopped by its pid on the next start, only
  if its command line names that profile folder.
- **Permissions.** `browser_open` is `Action::Browse { url }` (`policy.rs`): it asks as "Open example.org in the cat's browser",
  rule `site:example.org`, in "Ask before risky steps" and when following Claude Code's rules, and goes ahead under Full access.
  "Always allow" covers that site for the rest of the thread. The other four tools are `Action::Internal`: they act on a page the
  person already allowed. Two daemon checks keep them to that: a redirect on open, or a click or typing that leaves the page for a
  site that was not opened (`www.` does not count as another site) is undone, the browser goes back, and the tool says so.
- **Passwords.** The model never types into a password or secret field. A field counts by `type=password`, by `autocomplete`
  (`current-password`, `new-password`, `one-time-code`) and by its name, id, label or placeholder (`password`, `pwd`, `pin`, `otp`,
  `cvv` …) (`js::IS_PASSWORD`), checked before focusing and again just before text goes in. The tool answers that the person takes
  over. A page read never returns any field's value, and a password field's label is not read at all.
- Only `http` and `https` addresses open (`clean_url`): never `file:`, `javascript:`, `data:` or `chrome:`.

## Parts

- `crates/neko-plugin-browser` (a crate, not a module: it has its own tests, a fake server and a binary, and takes no Neko state):
  `cdp.rs` (a small CDP client over one WebSocket with a deadline on every call, tungstenite, MIT; plus the debugging port's HTTP),
  `js.rs` (the page scripts, each with a `/*neko:KIND {args}*/` marker the fake reads), `page.rs` (open, read, click, type,
  screenshot against any `Cdp`), `chrome.rs` (finding Chrome, the arguments, the `Launcher` and `Running` traits, the real launcher,
  reaping), `fake.rs` (a fake CDP server and `FakeLauncher`), `tools.rs`.
- `crates/neko-daemon/src/browser.rs`: the hosts and profiles, the tools, the person's requests, the idle closer. A request that may
  wait on a browser is answered on a thread of its own (`is_slow`), so a connection never waits. A picture request never waits for a
  step: it reads the last picture and takes a fresh one only when the cat is not mid-step.
- `crates/neko-core/src/bundled.rs` and store 25 (`bundled_plugins`): the switch. No row means off.
- `apps/neko/src/browser.rs` (state, the poll, base64), `browser_view.rs` (the tab and the card), `pane.rs` and `pane_view.rs`
  (`Tab::Browser`).

## Chrome, and tests that never start one

The product launches the installed Chrome (also Chromium, Canary, Edge, Brave; `/Applications` then `~/Applications`) with
`--user-data-dir=<profile>`, `--remote-debugging-port=0` (it picks a free port and writes it to `DevToolsActivePort`, which is read
from there), `--use-mock-keychain` (no prompt from the login Keychain; the cookie key lives with the profile), `--no-first-run`. It
listens on loopback only and no `--remote-allow-origins` is given, so no web page can reach it. Quitting is `Browser.close` first
(cookies are written), then the process this launcher started, by its pid.

No test or scenario starts a real browser. `Launcher` is a trait; the crate's tests run the real launcher against a stand-in shell
script that writes `DevToolsActivePort` pointing at a fake CDP server. A debug daemon with `NEKO_BROWSER_FAKE=1` starts a fake server
in-process for each launch (`FakeLauncher`, which logs each `launch headed|headless` and `stop` to `<data>/browser-fake.log` and
leaves a `Default/Cookies` file in the profile); `NEKO_BROWSER_FAKE=none` says there is no Chrome. A release build reads neither.

## Tests and scenarios

`neko-plugin-browser` (CDP client, scripts, launcher, fake), `crates/neko-daemon/tests/browser.rs` (off by default; open, read and
picture; a new site asks; password and leaving-site guards; Take over and I'm done; Remove; no Chrome), `neko-protocol/tests/browser.rs`.
Scenarios (fake CLI, headless): `browser-off-by-default`, `browser-take-over`, `browser-remove`. `real-browser` is written and not run:
it starts the real Chrome and makes real model calls.

## What is not verified

- Not run against a real Chrome: the page scripts (`js.rs`) against real pages, `Page.captureScreenshot` with `clip.scale`, the
  headless profile's cookies surviving a restart (session cookies without an expiry do not), and that Take over brings the window
  in front (`Page.bringToFront` is sent; macOS may leave the new window behind other apps).
- A click is `element.click()`, not a real mouse event; some pages ignore it. Typing is `Input.insertText`.
- Neither shared Chrome nor any other was used to try the scripts, by the machine rule.

## Not here yet

Several tabs, downloads and uploads, saved logins filled without the model seeing them (the secret card), a frame rate better than one
picture every 1.5 s, the person typing into the picture in the pane, and the plugin host's own record of this plugin (Lane A's host
may take over `bundled_plugins` and the card).
