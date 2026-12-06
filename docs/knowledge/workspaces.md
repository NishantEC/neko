# Workspaces (2026-11-26)

> The app now says **project** for what this page calls a workspace, and **No project** for General (`threads.md`). The protocol, the store and the code keep the old names.

A workspace is a folder the person added, with a name. Tasks are made in one and listed under it in the sidebar.

## How other tools do it, and where Neko differs

In Paseo a project is a repository and a workspace is one working folder inside it, usually a worktree. In T3 Code projects are
folders and conversations sit under their project. Neko is for any work on the computer, so a task with no folder stays a
first-class thing: it goes in **General**.

## The rules

1. A workspace is a folder the person added, with a name. The name starts as the folder's name and can be changed (one line, at
   most 80 characters, not empty). Nothing is scanned or found by itself.
2. One workspace per folder. Folders are compared with links resolved (`check_folder`: absolute, there, a folder, readable).
   Adding a folder again answers with its workspace (`existed`); adding a removed one's folder brings it back with its tasks. A
   folder inside another workspace's folder is a workspace of its own.
3. **General** is built in (id `default`): no folder, each task gets a scratch folder of its own. It cannot be renamed or removed.
4. A task belongs to exactly one workspace, chosen when it is made, never changed. In a git workspace it works in its own worktree
   on `neko/<id>`; in a plain folder it works there directly; in General in a scratch folder. In a git workspace the person may instead choose "In the folder" for a thread: it works in the project's own folder with no worktree (a plain place), or choose the local branch a worktree starts from (`threads.md`, protocol 14).
5. **Removing** a workspace takes it off the list only. Nothing on disk is touched. Its tasks stay readable under "Earlier, removed
   workspace", and no new task can be made in it. The app asks first, saying exactly that.
6. A workspace whose folder is gone shows "Folder not found" with Locate… and Remove. Its tasks stay readable. A new task in it is
   refused with a plain line. Locate… moves the workspace (and its tasks' folder) to where the folder is now and runs
   `git worktree repair` for their worktrees. A folder that goes away or comes back while Neko runs is noticed within a few seconds
   (`crates/neko-daemon/src/folders.rs`): while a screen is subscribed one thread looks at the folders every 3 s and pushes a
   `workspace_updated`; with no screen it sleeps with no timer. Measured idle, 60 s, one screen, two workspaces: 0 ms CPU before,
   7 ms (0.012 %) after (`tests/measure.rs`, `idle_with_a_screen_and_two_workspaces`).
7. Paths are stored absolute and shown with `~`.

## The tidy rule

The earlier project left 72 worktrees from 84 tasks. Now, after every run (`workplace::tidy`):

- A worktree whose branch has no commits the base lacks, no uncommitted changes (`git status --porcelain`, ignored files do not
  count) and is still on its own branch is removed with `git worktree remove` (no `--force`), and its branch is deleted only if it
  still points where it began (`git update-ref -d <ref> <base>`).
- An empty scratch folder is removed.
- Anything with work in it is kept. When git cannot say, nothing is deleted.
- A follow-up makes the folder again (`workplace::reopen`): the worktree on its branch, or a new branch from where it began.

A tidied worktree takes its undo checkpoints with it (`undo.md`): Neko's refs for that task go from the repository.

Measured (`crates/neko-daemon/tests/workspaces.rs`): after 20 finished tasks (10 in a repository, 10 in General), 0 worktree
folders, 0 scratch folders, 0 `neko/` branches, and git lists only the person's own checkout. A task that edited files keeps its
worktree.

A kitten in a copy of its own (`subagents.md`) has a worktree of its own on `neko/<thread>-<number>`, and the same rule: after its run it goes when its branch has no commits and nothing is uncommitted; otherwise it is kept. Removing the thread removes each copy that holds nothing unsaved; one with uncommitted work stops the removal ("Kitten 1 has work that is not saved…") and nothing is deleted; a branch with commits stays in the repository.

**Remove task** (the task's menu in the band) asks first, and is off while the agent works. It deletes the task's record. Its
worktree goes when nothing in it is uncommitted; a branch with commits keeps them in the repository. Uncommitted changes, or files
in a scratch folder, refuse the removal in plain words with Reveal in Finder: nothing is deleted.

## Screens

- **Sidebar:** New thread, then one section per workspace (General first, then the person's order, removed ones last while they
  have tasks). A header folds the section (remembered in the prefs, `folded-workspaces`) and shows a quiet count of what needs
  the person there (Needs you's items; not what is working). New task in this workspace and the menu (Rename…, Reveal in Finder, Locate…, Move up, Move down,
  Remove…) show on hover or focus. Eight tasks, then "Show N more". "Add workspace…" at the foot opens the folder panel.
- **Keys:** the sections and their rows are one list (`role list`, `focus_group`): one Tab stop, Up and Down move through headers
  and rows, typing a name goes to it. On a header, Left folds, Right opens, Return toggles, ⌥⌘↑ and ⌥⌘↓ move it. A header's own
  buttons are Tab stops of their own.
- **New thread:** the Project chip, a pop-up menu in the chip row under the composer (No project, the projects, "Add folder…"),
  remembered (`last-workspace`). ⌘N starts a thread in the project of the thread in view. For a git project the same row has the
  Its own copy / Your folder chip and the branch chip (`threads.md`).
- **Task band:** the workspace's name, then the folder and branch. **Window title:** "<task title> — <workspace name>".
- **Settings ▸ Projects:** each workspace with its folder and task count; Rename…, Reveal in Finder (or Locate…), Remove…;
  then "Storage used by undo" and "Clear undo history…" (`undo.md`).

## What a project brings, and its page (protocol 40)

Clicking a project's name in the sidebar opens its **Project page** (`projects.md`): what runs in it now, its cats, threads and rounds,
and **what it brings**, read from the folder and never scanned in the background:

- **Skills: N (from .claude/skills)**, **CLAUDE.md: yes**, **Project settings: yes (.claude/settings.json)**. They need no approval: Neko
  runs Claude Code in the project's folder without `--setting-sources`, so Claude Code loads them itself (a real run's init listed 463
  skills). Neko only counts them.
- **MCP servers: N (A approved, W waiting)**. A project's `.mcp.json` servers are plugins scoped to the project and wait for approval
  (`plugins.md`, "From your projects"): Neko passes `--strict-mcp-config`, so without that approval a project's `.mcp.json` never reaches a run.
- Removing a project removes its servers; adding the folder again asks again.

## Ready to run (protocol 41)

An own copy of a project (a thread's worktree, or a kitten's) starts ready to run. Right after `git worktree add`, Neko clones
into the new worktree what the source checkout has and git **ignores**, with the filesystem's copy-on-write (`clonefile(2)` through
`libc`, on APFS): the copy builds and runs at once and uses no extra disk until a file is changed. Code: `neko_core::ready`,
called from `workplace::prepare`, `prepare_copy` and `reopen`.

- **What is cloned** (one list, `ready::Kind`, so it can grow): `node_modules` folders (the top one, and those next to a
  `package.json` up to 3 levels down; never searched inside `node_modules`, `.git` or `target`) and `.env` / `.env.*` files (at the
  top, and next to a `package.json` up to 3 levels down). A path is cloned only when `git check-ignore` says the source ignores it
  (no `--no-index`, so a tracked file is never ignored), and only when the copy does not have it already. Tracked and merely
  untracked files are never cloned, so a clone can never be in Commit… or a checkpoint (both read git's ignore rules).
- **Never cloned:** `.venv` (absolute paths inside), `target/`, build output, caches.
- **Another disk.** When `clonefile` refuses (`EXDEV`: the copy is on another volume; `ENOTSUP`: not APFS) the path is skipped,
  never copied in full (node_modules can be gigabytes), and the reason is kept. Any other error is skipped too, logged on stderr.
  Nothing here can fail a thread: the worktree is made first and cloning never changes the outcome.
- **What is said:** one quiet line in the thread's Overview under "acme · its own copy": "Ready to run: node_modules and 2 .env
  files cloned"; for a skip, "node_modules not cloned (another disk)". Nothing is shown when nothing applied. The report is a small
  file, `<data>/ready/<short id>.json` (not under `worktrees/`), sent as `Overview.ready` (`{node_modules, env_files, skipped:
  [{what, why: other_disk | failed}]}`, `Ready::lines` makes the words); it goes when the worktree does (tidy, Remove task). A copy
  that comes back after tidying is cloned again.
- **Kittens.** Own copies get the same, from the folder they copy (a thread's worktree, so its clones clone again). A shared
  kitten has no copy of its own and gets nothing.
- **Secrets.** `.env` files hold secrets. The clone lives in Neko's data folder, on the same disk, with the file's own
  permissions (`clonefile` keeps them): no one gains access. The protected-paths rules (`permissions.md`) list `.envrc` but **not
  `.env`**, so an agent may read and edit `.env` in the copy as it may in the project's folder; that is the same as before this
  slice and is an open question for the owner, not something this slice changed.
- **Undo and Remove.** Checkpoints and Commit… never hold the clones (ignored files). Removing a thread or kitten, or tidying its
  worktree, deletes them with it, and as they are clones the disk comes back.

## Landing (roast fix batch 8, protocol 29)

A thread in a worktree works on `neko/<id>`; landing is how its work reaches the branch it began from. The Changes footer and the Overview show the **Land row** when the branch is ahead: "neko/4f2a · 3 commits ahead of main · Merge into main / Squash" (`Overview.land`, also `get_land`). The base is the thread's chosen branch (`from_branch`), else the branch the project's own checkout is on. The daemon (`land.rs`) first asks `git merge-tree --write-tree --name-only <base> <branch>`, which writes nothing to any folder: a conflict shows "Conflicts in 2 files" (named) and both buttons are off; a squash that landed it before (the merged tree equals the base's) hides the row. Merge or Squash asks first, naming both branches ("Squash neko/4f2a into main?"; `land {task, how, confirmed}` is refused without `confirmed`). Then:

- When the base is checked out somewhere (the person's checkout, usually) and has no uncommitted tracked change: in that folder `git merge --no-ff --no-edit -m "Merge neko/4f2a into main"`, or `git merge --squash` and `git commit` (one new commit with the thread's whole diff, its message the thread's title). A failure runs `git merge --abort` and `git reset --merge`, which only undo Neko's own half step.
- When the base is checked out nowhere: the commit is made in the object store (`git commit-tree` on the merge-tree's tree, parents the base and, for Merge, the branch) and the branch moves with `git update-ref refs/heads/<base> <new> <old>`, which fails if the branch moved meanwhile. No folder is touched.

**On a real clone** (a bare origin with history, cloned, main checked out; `crates/neko-daemon/tests/land.rs`, the `landed_*real_clone*` tests, and scenario `land-real-clone`) the daemon already saw the landing as landed: the row hides, the line has Undo. What the audit's screenshot showed was the app's own state from before the landing: on a big repository the Overview and the Undo answers take seconds, and for that time the Land row was offered again and every Undo was off. The landing line arriving now updates the held Overview at once (no Land row, "Landed in main") and asks again (`App::change`, `PartChanged`); a failed Undo answer is asked again after a second, never taken for "nothing can be done" (`ship.rs`).

Never forced, never a rebase, and the `neko/*` branch is kept. Nothing lands while the thread works. Open PR is not here yet.

## Reordering

By keyboard (⌥⌘↑ / ⌥⌘↓ on a header) and the menu's Move up / Move down. Dragging is not built yet.

## Not here yet, on purpose

Per-workspace rules and instructions, per-workspace permissions, connections, a dashboard on New thread, dragging to reorder.

## Landing and pull requests

While the thread has an open or draft pull request (`pull-requests.md`), Land is not offered and the daemon refuses it: the pull request is
merged on GitHub. A merged one leaves nothing to land; one closed without merging brings Land back.
