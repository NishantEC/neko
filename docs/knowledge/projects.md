# The Project page (2026-12-03, protocol 40, store 31; Checks 2026-12-06, protocol 45)

A project is a folder the person added (`workspaces.md`). Its page answers three questions at a glance: what is running in it now, which
cats work here, and what the folder brings to a run.

## Opening it

- **Click the project's name** on its card in the sidebar (Home). The chevron beside it folds the card (Left and Right on the name do
  too); the project's menu (a right-click on the card) has **Open project**; ⌘K lists each project and Return opens its page. "No
  project" (General) has no folder and no page.
- A page is a main view like Schedules or Catch up: opening a thread, Settings, Inbox, Schedules or New thread leaves it
  (`App.project_open`). The window's title is "acme-api — project".

## The sections, in this order

1. **Working.** Threads in this project that work or wait on the person, a timer or their kittens, each with the mark and the same
   status line the sidebar gives it ("Waiting for you · Run cargo test", the agent's latest words); then the cats that have work here, with their
   face and "working" or "waiting for you". A napping cat is not running: it is listed only under Cats here, "napping until 18:00" (the next time of a
   schedule of theirs in this project; another day keeps its day). Empty: "Nothing is
   running here."
2. **Cats here.** Every cat with a thread, a clowder thread or a schedule in the project (or whose own project it is). Empty: "No cat has
   worked here yet."
3. **Threads.** Recent threads (eight, then "Show N more"), newest activity first, and **New thread in this project**. Empty: "No threads in
   this project yet."
4. **Schedules here.** The schedules whose project this is, with their next time. Empty: "No schedules here. A schedule starts work by itself at the
   times you choose."
5. **Setup.** Skills: N (from .claude/skills); CLAUDE.md: yes or no; MCP servers: N (A approved, W waiting) with **Review and
   approve** (Settings ▸ Plugins, "From your projects"); Project settings: yes (.claude/settings.json) or no. One plain line: skills,
   CLAUDE.md and settings need no approval, Claude Code loads them itself from the folder; MCP servers run only after approval
   (`plugins.md`, "From your projects").

6. **Checks** (protocol 45, `checks.md`). Off until the person turns it on, with why in one line (they run commands from the project that
   were not written this minute). The master switch "Run checks after a run"; then each command Neko reads or the person wrote: its name,
   the command in mono, where it came from and a switch; **Add command…**, **Edit**, **Remove**, **Use what Neko reads** once the list is
   the person's own, and "Each check may run 10 min". Nothing found: "No checks found. Add a command to use as one." Reading never runs
   anything. Asked with `get_checks` when the page opens; every change answers with the list.

## Live, with no polling

Everything above the last section is derived from what the app already holds (its threads, cats, schedules and plugins), which the daemon
keeps current with its events, so a run that starts or ends moves its row at once (`project-page` scenario). Only what the folder holds is
asked for (`get_project_brings`): when the page opens and when one of the project's servers changes.

## Where

`apps/neko/src/project_view.rs` (the page), `apps/neko/src/projects.rs` (opening, asking), `crates/neko-core/src/projects.rs` (reading
the folder: `.claude/skills/*/SKILL.md` counted, `CLAUDE.md` or `.claude/CLAUDE.md`, `.claude/settings.json`, `.mcp.json`).
Scenes: `project-page-*`. QA: `project-page`, `project-brings`.

## Not here yet

Editing any of it (CLAUDE.md, skills), a project's own rules or permissions, a count of cost per project.
