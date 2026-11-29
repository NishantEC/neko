# 0003: Every feature is a plugin the person can add or remove

Date: 2026-11-29. Status: accepted. Amends 0002.

## Decision

Neko is built so that what it does beyond its kernel is a **plugin**: something the person can add, turn off, remove, ask Neko to
build, or build themselves with any other tool. A plugin is a folder with a manifest. The person approves the manifest and every file
it lists, by digest. A plugin reaches Neko only through a short, closed list of contribution points, and only through four locks the
kernel owns. Anything that sends, posts, pays or deletes for the person goes through the Outbox.

## What 0002 said, and what changes

| 0002 said | Now |
| --- | --- |
| A plugin is an MCP server. | That is one **tier** of four (below). It stays the simplest kind and nothing about it is withdrawn. |
| "No plugin is bundled": nothing the owner did not choose runs. | **Bundled plugins exist and are off.** Neko may ship a plugin inside the app (the browser, a chat channel, an engine). It does nothing until the person turns it on, it has a manifest, a digest compiled into the app (it cannot be swapped under the person), grants and a cap, and it can be removed. What 0002 protected, that nothing runs unchosen, still holds. |
| "A digest covers the manifest, not the files a command runs." | A format 2 manifest lists its files; the digest covers each file's path and SHA-256. A changed file makes the plugin `changed` and asks again. |
| "Later kinds: scripts, views, plugins written by cats, a registry." | Named here as tiers and contribution points. Each is built in its own slice; this decision builds none of them. |
| Nothing about what a plugin may touch. | **Grants** (what it may reach, run, read and ship) and **spend** (what it asks to cost) are in the manifest and on the approval card, in words. |

## Tiers

| Tier | What it is | Fence |
| --- | --- | --- |
| `data` | A manifest and data (views, round templates, cat templates). No code. | Checked against a schema. Cannot act alone. |
| `mcp` | A stdio or web MCP server Claude Code starts for a run (0002). | Not sandboxed: runs as the person. Said plainly on the card. The run guard kills what it starts. |
| `script` | Sandboxed Luau in the daemon, with a fixed host API. | Watchdog, memory cap, only granted hosts and folders. Not built yet. |
| `bundled` | Rust shipped in Neko.app. | Review, and a digest compiled in. Off until turned on. |

Provenance is stamped by Neko and never written in a manifest: `bundled`, `local` (the person's folder), `cat-made`, `catalog`.
Provenance caps the tier: a plugin a cat made is `data` or `script`, never `mcp`, until the person steps it up. A manifest from a
folder is never `bundled`.

## Contribution points

A closed list: **tools** (for runs), **settings**, **views**, **channels**, **triggers**, **rounds** (templates), **runtimes**
(engines), **commands** (⌘K). An unknown key is refused. A known point that is not built yet is refused with words ("“views” in
contributes is not available in this Neko yet") so a manifest never loads half. A plugin may not change a cat's prompt (it may ship a
skill or cat template the person adopts), veto a permission, add a permission mode, or change the store outside its own namespace.

## The four locks

Kernel-owned, never a plugin's: **grant** (the person said yes to this digest and this power), **scope** (this cat may use it),
**lease** (this run carries it), **budget** (the cap allows it now). Each is built in its own slice. The `mcp` tier cannot be held to
its grants by Neko yet; the card says so.

## The Outbox rule

Anything that sends, posts, pays or deletes for the person becomes a draft card answered only by the person's own tap, in every
permission mode, from no round, kitten, cat, webhook or plugin. In a manifest, `effects.send` is `outbox` or `off`; there is no `on`.
A plugin cannot own its own approval.

## Three ways to add a plugin

One page (Settings ▸ Plugins), one approval card at the end of each: **Catalog** (a short list that ships with Neko: bundled plugins,
off, and known third-party servers with pinned digests; no network), **Ask Neko** (a cat writes an inert plugin in a folder of its
own, a different agent reviews it, the person approves; a cat cannot approve its own plugin or widen its grants), and **From a
folder** (built with any other harness from the public contract, run through the same check). Only the folder way exists today.

## Consequences

- Manifest format 2 (`plugins.md`). Format 1 still reads, and every digest already approved stays the same.
- The approval card says in words what the plugin can touch, do, spend and send, and lists its files.
- Neko's own features can become removable plugins later, in order, each after its own slice. None is moved by this decision.
- The kernel stays: store, protocol, runner and run guard, permissions and the hook, the Outbox, checkpoints and Undo, Needs you,
  secrets, the data model, the scheduler, the spend and heat gate, and the plugin host itself.
