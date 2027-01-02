# Plugin System

**Date:** 2026-03-12  
**Status:** Active

---

## Overview

Automatic supports bundled plugins that contribute tool definitions and UI panels to the application. A plugin is a self-contained unit consisting of:

- A **manifest** declared in `core/app_plugins.rs` — the plugin's identity, description, and tool declaration.
- A **Rust backend** in `src-tauri/src/plugins/<name>/` — business logic and command dispatch.
- A **React frontend** in `src/plugins/<name>/` — the panel rendered in the Tools tab.

Plugins are enabled or disabled by the user from Settings > Plugins. Enabling a plugin registers its tool in `~/.automatic/tools/`. Disabling removes it.

---

## Architecture Decision: Generic Command Dispatch

### Context

Each plugin needs to expose commands to the frontend (e.g. "list features", "get status"). Tauri commands are registered by name in `generate_handler![]` in `lib.rs`. The naive approach registers each plugin command directly:

```rust
// naive — every plugin adds names to lib.rs
tauri::generate_handler![list_my_tool_items, get_my_tool_status, ...]
```

This was the initial implementation. It had two problems:

1. Every new plugin command required editing `lib.rs` and `commands/mod.rs` — two files with no plugin-specific business and no natural reason to change.
2. Tauri's `generate_handler![]` is a proc-macro. It cannot compose with nested macros, and the `__cmd__` helper macros it generates internally cannot be imported by absolute path (Rust issue [#52234](https://github.com/rust-lang/rust/issues/52234)). There is no way to make `lib.rs` free of plugin command names while still using per-command Tauri registration.

### Decision

All plugin commands flow through a single generic Tauri command, `invoke_tool_command`, defined in `commands/tools.rs`:

```rust
#[tauri::command]
pub fn invoke_tool_command(
    tool: String,
    command: String,
    payload: serde_json::Value,
) -> Result<serde_json::Value, String>
```

`lib.rs` registers this one command once. When a new plugin is added, `lib.rs` does not change.

The dispatch table in `commands/tools.rs` maps tool names to plugin dispatch functions:

```rust
match tool.as_str() {
    "my-tool" => crate::plugins::my_tool::dispatch(&command, payload),
    other => Err(format!("Unknown tool: '{}'", other)),
}
```

Each plugin implements a `pub fn dispatch(command: &str, payload: serde_json::Value) -> Result<serde_json::Value, String>` that handles its own command routing and type conversion internally.

### Consequences

- `lib.rs` and `commands/mod.rs` never change when a plugin is added. Only `commands/tools.rs` (one line in the match) and the plugin folder itself change.
- Plugin commands lose Tauri's compile-time typed argument checking. Type safety is enforced at the plugin's `dispatch` boundary instead, with `serde_json::Value` crossing the plugin boundary.
- The frontend calls one generic command regardless of which plugin it is talking to, with a consistent `{ tool, command, payload }` shape.

### Rejected alternatives

**Per-plugin Tauri commands with `pub use` re-exports** — `commands/mod.rs` re-exported plugin commands, and `lib.rs` listed them in `generate_handler![]`. This was an improvement over direct naming in `lib.rs` (plugin commands came into scope via `use commands::*` rather than being named directly), but `lib.rs` still had to list each command by name. Rejected because it still couples `lib.rs` to plugin internals.

**Moving `generate_handler![]` into `commands/mod.rs`** — Attempted. Fails because `generate_handler![]` needs `__cmd__<name>` macros in scope, and macros expanded by `#[tauri::command]` in a submodule cannot be referenced by absolute path from a different module (Rust issue #52234).

---

## File Layout

```
src-tauri/src/
├── core/
│   ├── app_plugins.rs          # Plugin manifests + PluginToolDeclaration
│   └── tools.rs                # ToolDefinition, detection logic (generic)
├── commands/
│   └── tools.rs                # invoke_tool_command + dispatch table
└── plugins/
    └── <plugin-name>/
        ├── mod.rs              # pub use commands::*
        └── commands.rs         # dispatch() + business logic

src/
└── plugins/
    └── <plugin-name>/
        └── <PluginPanel>.tsx   # React panel rendered in the Tools tab
```

The dispatch table in `commands/tools.rs` is the only file outside the plugin folder that names a plugin.

`Projects.tsx` contains the frontend dispatch — a `switch` on tool name that renders the correct panel component. This is the frontend equivalent of `commands/tools.rs`.

---

## How to Add a New Plugin

### 1. Create the Rust plugin

Create `src-tauri/src/plugins/my_tool/commands.rs` with the business logic and a `dispatch` entry point:

```rust
use serde::{Deserialize, Serialize};

// Types returned to the frontend
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MyToolResult {
    pub name: String,
}

// Plugin dispatch entry point — called by invoke_tool_command
pub fn dispatch(command: &str, payload: serde_json::Value) -> Result<serde_json::Value, String> {
    match command {
        "list_items" => {
            let project_dir: String = payload
                .get("projectDir")
                .and_then(|v| v.as_str())
                .ok_or("missing field: projectDir")?
                .to_string();
            let result = list_items(project_dir)?;
            serde_json::to_value(result).map_err(|e| e.to_string())
        }
        other => Err(format!("Unknown my-tool command: '{}'", other)),
    }
}

fn list_items(project_dir: String) -> Result<Vec<MyToolResult>, String> {
    // business logic here
    Ok(vec![])
}
```

Create `src-tauri/src/plugins/my_tool/mod.rs`. The plugin owns its manifest — all identity data lives here, not in core:

```rust
mod commands;
pub use commands::*;

use crate::core::{PluginCategory, PluginManifest, PluginToolDeclaration};
use crate::core::tools::ToolKind;

/// The manifest that describes this plugin to the Automatic registry.
/// Called by `core::app_plugins::bundled_plugins()`.
pub fn manifest() -> PluginManifest {
    PluginManifest {
        id: "my-tool".to_string(),
        name: "My Tool".to_string(),
        description: "What this tool does.".to_string(),
        version: "1.0.0".to_string(),
        category: PluginCategory::Integrations,
        enabled_by_default: false,
        tool: Some(PluginToolDeclaration {
            name: "my-tool".to_string(),
            display_name: "My Tool".to_string(),
            description: "Short description shown in the Tools tab.".to_string(),
            url: "https://github.com/example/my-tool".to_string(),
            github_repo: Some("example/my-tool".to_string()),
            kind: ToolKind::Cli,
            detect_binary: Some("my-tool".to_string()),   // optional
            detect_dir: Some(".my-tool-data".to_string()), // optional; takes precedence over detect_binary
        }),
    }
}
```

Use `detect_dir` when the tool initialises a directory inside the project (e.g. `.my-tool-data/`). This prevents false positives from version manager shims on `$PATH`. See `core/tools.rs` for the detection precedence rules.

Register the module in `src-tauri/src/plugins/mod.rs`:

```rust
pub mod my_tool;    // add this
```

### 2. Register in the two dispatch tables

**Backend** — in `src-tauri/src/commands/tools.rs`, add one line to `invoke_tool_command`:

```rust
match tool.as_str() {
    "my-tool" => crate::plugins::my_tool::dispatch(&command, payload),   // add this
    other => Err(format!("Unknown tool: '{}'", other)),
}
```

**Plugin registry** — in `src-tauri/src/core/app_plugins.rs`, add one line to `bundled_plugins()`:

```rust
fn bundled_plugins() -> Vec<PluginManifest> {
    vec![
        crate::plugins::my_tool::manifest(),    // add this
    ]
}
```

These are the only two changes required outside the plugin folder.

### 4. Create the React panel

Create `src/plugins/my-tool/MyToolPanel.tsx`:

```tsx
import { useState, useEffect } from "react";
import { invoke } from "@tauri-apps/api/core";

interface MyToolResult {
  name: string;
}

interface Props {
  projectDir: string;
  sidebar?: React.ReactNode;
}

export function MyToolPanel({ projectDir, sidebar }: Props) {
  const [items, setItems] = useState<MyToolResult[]>([]);

  useEffect(() => {
    invoke<MyToolResult[]>("invoke_tool_command", {
      tool: "my-tool",
      command: "list_items",
      payload: { projectDir },
    }).then(setItems).catch(console.error);
  }, [projectDir]);

  return (
    <div className="flex gap-6 items-start">
      <section className="flex-1 min-w-0">
        {items.map((item) => (
          <div key={item.name}>{item.name}</div>
        ))}
      </section>
      {sidebar && <aside>{sidebar}</aside>}
    </div>
  );
}
```

### 5. Wire the panel into Projects.tsx

In `src/Projects.tsx`, add the import at the top:

```tsx
import { MyToolPanel } from "./plugins/my-tool/MyToolPanel";
```

In the `ProjectToolDetailPanel` render function, add a branch to the tool name switch:

```tsx
if (entry.name === "my-tool") {
  return (
    <MyToolPanel
      projectDir={project.directory ?? ""}
      sidebar={<ToolInfoSidebar entry={entry} />}
    />
  );
}
```

### 6. Verify

```bash
# Rust
cd src-tauri && cargo check

# Frontend
npm run build
```

---

## Detection: detect_dir vs detect_binary

`ToolDefinition` supports two detection signals:

| Field | What it checks | When to use |
|-------|---------------|-------------|
| `detect_dir` | `<project_dir>/<value>` exists on disk | The tool initialises a directory inside the project (e.g. `kitty-specs/`, `.my-tool/`) |
| `detect_binary` | `which <value>` finds the binary on `$PATH` | The tool has no project-level directory marker |

**`detect_dir` takes precedence.** When both are set, only `detect_dir` is evaluated for project-level detection. This prevents version manager shims (pyenv, rbenv, etc.) from triggering false positives: a shim on `$PATH` does not mean the tool has been initialised in this project.

When neither field is set, the tool is never auto-detected.

---

## Existing Plugins

_No bundled plugins currently declare runtime commands via `invoke_tool_command`. See `src-tauri/src/plugins/` for the current set of bundled plugins and their manifests._

## Scripts

Scripts (`src-tauri/src/plugins/scripts/`, `src/plugins/scripts/`) lists the commands of a project that run once and end. Dev Servers holds the ones that keep running. The plugin is off by default and declares no project tool, so it applies to every project while it is on.

**Two kinds of script**

- **Saved** scripts are the user's own. They live in `~/.automatic/scripts/<local_key>.json`, on this machine only, so a cloned repository cannot add one.
- **Found** scripts are read from the project's root folder each time: `package.json`, `Makefile`, `justfile`, `Taskfile.yml`, `deno.json`, `composer.json`, `Cargo.toml`, and `pyproject.toml` beside a `uv.lock` or `poetry.lock`. The user can hide one, or save a changed copy.

**Safety rules**

- Automatic only reads project files. It never runs a tool to ask for its targets.
- A found script becomes a line for the user's shell. `is_plain_command` in `found.rs` drops every line with a character outside its allow list.
- A saved command must pass `checked_command` in `src-tauri/src/terminal/shell.rs`, the same rules the terminal applies.
- A project file that is a link out of the folder is refused, and a TOML error never quotes the file. Agents read these messages.
- A saved script's folder must stay inside the project. `check_run_folder` in `registry.rs` checks it on save and again before each run, because a link can replace the folder in between.

**Where a script runs:** always in a new terminal tab. The Scripts area uses the project folder. The Scripts chip in an agent session uses the session's folder, so a worktree session runs its worktree's scripts.

**Agents** read the list with the `automatic_list_scripts` MCP tool. It leaves out hidden scripts, covers only the folder's own project, runs nothing, and is refused while the plugin is off. Scripts run with the terminal's Node, not the version chosen by "Use nvm for Dev Servers".

## Tasks

The Tasks plugin adds a **Tasks** area to each project. It shows the project's Linear tasks in a list, a table or a board, and can change their status. A session can be linked to one task, and its agent can then read that task. The plugin is off by default. While it is off, nothing is read from Linear or sent to it.

**Where the code is**

- `src-tauri/src/core/tasks/`: the reads, and which Linear project a project uses. `status_rules.rs` has the rules for a status change, and `status_change.rs` makes one.
- `src-tauri/src/core/integrations/api_keys.rs`: the accounts and their keys.
- `src-tauri/src/agent_sessions/task_links.rs`: links between sessions and tasks, and the linked task for an agent.
- `src-tauri/src/agent_sessions/session_work.rs`: whether a session's work is merged.
- `src-tauri/src/commands/session_tasks.rs`: the commands for both.
- `src-tauri/src/agent_sessions/task_moves.rs`: status changes when a session starts, opens a pull request or merges. `task_move_log.rs` beside it is what the transcript keeps, and `task_press.rs` reads git for the Merge button.
- `src-tauri/src/commands/task_status.rs`: the commands for status changes, and the calls from the three events.
- `src/plugins/tasks/`: the screens. `tasksStore.ts` decides when to read. `sessionLogic.ts` holds the rules for tasks and their sessions. `taskLinks.ts` changes links and holds the one change that Undo takes back. `statusChanges.ts` does the same for statuses changed by hand. `moveWords.ts` has the words for every result and reason. `boardLogic.ts` and `useCardDrag.ts` are the Board's.
- `src/pages/utilities/agent-sessions/task/`: the box beside Merge, the results and the pull request question in a session.
- `src/pages/utilities/agent-sessions/rail/TaskPanel.tsx`: the Task panel in a session. `chips.tsx` beside it has the chip.
- `src/components/integrations/LinearKeys.tsx`: adding, replacing and removing a key.

**Keys are managed in Library > Integrations**, with the plugin on or off. Linear always has one row there. While Linear's integration is not in the library, or the user has not added it, the app supplies the row. The key is separate from Linear's browser sign-in, which agents use through Linear's MCP server. Removing one leaves the other.

**Rules to keep**

- Tasks are held in memory only. No text of a task is written to disk or browser storage. Only the last layout (List, Table or Board) and the link on a session are saved.
- A failed read keeps the last list, with its age and the reason. It never shows as an empty list. This includes a failed read of the project's tracker setting.
- Automatic reads when Tasks opens, when the window gets focus, on Refresh, and every minute while Tasks shows. It does not read before a rate limit ends. After a keychain failure, only the user starts the next read, because a read can show the keychain dialog again.
- A session also reads the task it is linked to: when the session opens, when its Task panel opens, when the window gets focus, and when a rate limit ends. It reads in the background, so the session does not wait for it. It reads only when the last read is over a minute old, and never while any project with the same account has a hold. A link of another tracker or account is not read. Until the read works, the chip shows the key alone.
- The list is also read when a session is offered tasks to link to, under the same rules.
- These session reads run one at a time for each account. The next one then sees that the user refused the keychain dialog, and does not show it again.
- Only a key of the plain form, such as `SHOP-142`, can start or link a session, because the key goes into the first message. `isTaskKey` and `src-tauri/src/core/tasks/link.rs` hold the same rule.
- An answer for a tracker, account or key that is no longer in use is dropped.
- `integrations-changed` is sent when a key command fails too. It may only reload the list of accounts.
- A key exists in the screens only as the value of one password field. Never put it in React state, a store, a log, an error or a URL. `toTaskError` replaces every error it does not know, because Tauri's own text can repeat an argument.
- Task text is untrusted. Show it with `LimitedMarkdown` and `webLinksOnly`: no raw HTML, no images loaded, and links only to `http` and `https`, in the system browser. The app's CSP allows remote images, so this component is the only barrier. A task's comments share one size limit, so many costly ones cannot freeze the window. Text over the limit shows as written.

### Sessions linked to a task

`taskLink` on a session's record holds the tracker, the account, the task's id and its key, such as `SHOP-142`. A session has at most one task, and a task can have many sessions. The link is separate from `externalRef`, which names a pull request. Only the user makes or removes a link. The transcript records it as `taskLinkChanged`, with the same four fields.

- A link needs the plugin on, and the tracker and account the project uses now. Removing one always works. Runs of an orchestrator cannot be linked.
- Nothing about the task goes into the session's instructions. A first message may name the key, never the task's text.
- **Start session** on a task opens the new session screen with the task and a first message. The start sends the link. The link goes to that one start only. Starting without the task, or moving to another project, drops it.
- An unchanged first message goes with the task, and the text typed before it comes back as it was. If the user changed the message, all of the text stays and only the link goes.
- The links on screen come from the session list. So do the sessions in a task's detail, archived ones included.
- While agents are off, links still show and can be changed. Everything that needs an agent is hidden: opening or starting a session, and the `no_session` reason.

**Out of step.** `project_task_sessions` compares the tasks a screen shows with the project's sessions. `src-tauri/src/core/tasks/out_of_step.rs` holds the rules. They use the kind of a status, never its name, and nothing is stored.

| In the tracker | In Automatic | Reason |
|---|---|---|
| Started | At least one linked session is merged, and no other holds it back | `merged` |
| Started and assigned to the user | No linked session, archived ones included | `no_session` |
| Done or canceled | A linked session that is not archived has unmerged work | `session_open` |

- The Tasks area compares after each read of its list, and when a session's link, archive state or work state changes. Nothing compares while Tasks is not showing, except the Task panel of a session.
- The Task panel compares its one task and keeps the answer itself. It never goes into `tasksStore.ts`, where it would replace the project's comparison.
- A result counts only while the task's status and links are still those that were compared. When a comparison fails, or is still running after a second, the screen says so. The Task panel waits for a turn to end before it compares. No screen says that everything is in step.
- A session with unmerged or unknown work holds `merged` back, archived or not. A session with no work holds it back until it is archived.
- A status type this version does not know gives no result.
- Work that cannot be read, or whose branch is gone without proof of a merge, is unknown. Unknown work is never reported as merged.
- While the session's branch exists, its work is merged only when the main branch has every commit the branch was ever at. Commits that a reset, an amend or a rebase took off the branch make it unknown, even when their replacements are merged. The branch the worktree was made on counts too, when another one is checked out.
- Once the branch is gone, the proof is a merge Automatic recorded in the session, or the reflog of the branch it merged into. Git keeps the reflog for 90 days by default. The merge must still be in that branch's history. A saved work state of merged is no proof.
- A resume makes a branch that is gone again, under the same name. Each earlier version of the branch then needs its own proof, or the session's work is unknown. A merge made after the branch was made again proves nothing about an earlier version.
- Work committed before the session started counts only when the main branch got it after the start. When git does not say, it is unknown.
- The merge time is when the main branch got the last commit that added work. For a merge that was undone with a reset and made again, it is the second time. It is left out when it is not known.
- Only tasks in the list are compared. The list stops at a fixed number of finished tasks and says when there are more. An open session linked to a finished task past that number is missing from "Out of step". It is not in "Sessions with no task" either, because it has one. Its own Task panel still compares it.

Known limits. This list may not be complete, because git does not record which session did what. A merged result is a suggestion: nothing may change a task's status from it alone.

- Commits added to a branch after its merge, and then force-deleted with it, still read as merged.
- Work that a reset or a rebase took off a branch can show as merged. This happens once a later merge of that branch is cleaned up, because git deletes the branch's reflog with the branch.
- When a branch was made again more than once, or is gone again, only merges Automatic recorded in the session prove its versions. The reflog does not say which version a merge was of. So versions merged by hand, and a last version with no work, are then unknown.
- A resume that makes the branch again and then stops, such as for a trust review, leaves no record of it. While the branch exists, its age shows that it was made again. Once it is gone, or was made again once more, one merge can stand for the work of two versions. The same holds in a repository that was added to the session later, even while the branch exists.
- Squash merges do not count as merged. The session shows unmerged work while its branch exists, and unknown work after that.
- A merge undone with `git revert` still reads as merged, because it stays in the history. One undone with a reset does not.
- Git can drop the record of commits taken off a branch after 30 days. They are not noticed after that.
- Work committed straight to the main branch counts as no work. So does work on a branch that is no longer checked out in the project folder, on another branch than the worktree's first and current ones, or in the project a session was moved from. The session can then show as merged while that work is not.
- A session in the project folder is judged by one worktree: of those made since it started, the one with the latest commit. The user or another session may have made that worktree. Unmerged work in the other worktrees, uncommitted files in the project folder, and the unmerged branch of a removed worktree are not noticed. The session can then show as merged while its own work is not, or when it did none.
- Some unfinished work is not read: worktrees made by the subagents of a session that has its own worktree, stashes, work inside a submodule, files git ignores, and uncommitted changes to agent config files Automatic manages. The session can show as merged while it has such work.
- Work of others can count as the session's: a branch it merged into its own, or a branch it has checked out that others worked on, merged or pulled into the main branch during the session. The session can then show as merged with no work of its own.
- Once the session's branch is gone, a merge of any branch with the same name counts, such as one made again by hand or a new one. The session can then show as merged while its own work was lost.

**`read_task`.** An agent reads its session's task with this tool of the `automatic-sessions` MCP server. Every session that gets `start_session` gets it. It takes no arguments, so it reads no other task, and it asks the user nothing.

- The task is JSON between two lines with a random code made for that reply, so text in the task cannot end or fake the marking. Characters that do not show are escaped. `src-tauri/src/core/tasks/agent_text.rs` builds it.
- One reply is at most 40,000 bytes. The newest comments are kept, and the reply says what was cut.
- A failed read gives a fixed sentence. It never repeats the tracker's answer, a key or a path.
- After a keychain failure, agents do not read with that account until the user's own read works. Each session can read 60 times an hour.

### Changing a task's status

The user can set a status by hand. Three events can also move a linked task: a session starts for it, the session's pull request opens, or its work merges. A whole team sees the result, so every doubt ends without a change. No agent tool changes a status.

**Settings.** Each project has Offer (the default), Always or Never, and a target for each event: the default status, no change, or one status for each team. They are in `status_updates`, beside the tracker in this machine's registry pointer, and never read from the repository. Another account removes them. Settings this version cannot read stop every change.

| Event | Default status |
|---|---|
| Session starts | The first status of the kind started |
| Pull request opens | The status of the team's own Linear rule for a review, for all branches. Without one, no change |
| Work merges | The first status of the kind completed |

**Every change**

- It reads the task right before it writes, and sends nothing when that read is over 10 seconds old. It holds a lock for the task from the read to the end.
- It never sends twice. When the answer is unclear, it reads the task to find out. When that does not settle it, the change stays "unconfirmed" until the user tries again. Trying again reads first. When it finds that Automatic's own change had arrived, the change is done and can be undone. It asks instead of writing when the user never saw the status, or when other open work they did not accept holds the task back.
- `set_status` in `linear/queries.rs` is the only mutation. It sends a task id and a status id.

**A change by an event**

- It only moves a task forward, by the kind of its status and its order in the team. Names are never compared. A done, canceled or archived task stays where it is.
- With Offer, it happens only when the user ticked the box of that button. For a pull request, which has no button, the session asks. A draft waits until it is ready for review.
- Another linked session whose work is not known to be merged makes the box start unticked, and stops Always. For a merge, work the session itself has left does the same.
- It happens once for each session and task, and for a merge once for each merge. `taskStatusUpdated` in the transcript records each step, with ids and the names of statuses only. "Sending" is saved and read back before the write, so a restart never sends again.
- A pull request counts only when it was opened, or marked ready, after the link was made and the settings were last changed.
- Undo puts the old status back while the task still has the one Automatic set. There is no time limit.

**The screens**

- No screen works out a status. The targets come with `project_task_statuses`, and a box sends the `moveTask` of the offer that was on screen. `targets.merged` is where "Move to Done" on a merged task goes. It follows the project's choice, also with Never, and uses the default when that choice is no change.
- The teams' statuses are read once for each tracker and key, after the tasks, and again on Refresh and after the settings change. They follow the same rules for holds as the tasks. Without them the tasks still show, and the status list and the Board say why they cannot be used.
- A change by hand shows at once. A second one of the same task is refused while it runs. A read that started before the tracker confirmed the change does not bring the old status back (`underChange` in `tasksStore.ts`).
- The last change by hand of each task can be undone from the task, also after its message closed. It is kept in memory only. It cannot be undone after the project's Linear project, account or user changed.
- The Board has a column for each status of a team, in the team's order, and a row for each team. A card moves inside its own team only. It uses pointer events, because the app's window takes the browser's drag and drop. The status list is the way in for the keyboard. A drop counts only in the column that is marked, in the part of the board that shows.
- Saving the status settings forgets at once where merged tasks go. They show "Open in Linear" until the engine has given the new status. A failed read of the statuses is tried again by the next automatic one.
- The box beside Merge shows only while the session has commits to merge, and not while it is queued. The bar sends `mergePress` with "Merge", "Commit and merge" and "Ask the agent instead", ticked or not, because Always needs it. Squash and merge never sends it. An untick stays when a new offer is read, and when the user leaves the session and comes back. It is kept in memory only. A tick stays only while the offer is the same.
- "Changes Automatic made" in the task settings reads the transcripts of the sessions that are linked to a task now. Changes of deleted sessions, and of sessions linked to another tracker's task or unlinked since, are missing.

**What counts as a merge.** A merge Automatic made and recorded, by its own button or the merge queue, that names a new commit. Or a press of the bar's Merge button, which asks the agent to merge. `session_work.rs` and a next step of merged never change a status alone.

A press is saved with the commits that were not in the main branch yet, and the name of that branch for each. When there were none, nothing can prove a later merge. A ticked box then leaves a skipped step with the reason `nothingToMerge`, or `workUnread` when git could not say. Without a tick nothing is saved. The session saves a press right after its own message, and only when it takes that message, so no later message is taken for it. The task moves once every one of those commits, in every repository, is in the history of the branch named there. A change of the merge branch setting or of the branch checked out does not change that. A press without a name, or whose branch is gone, moves nothing. That is read from the main checkout, so it works after the worktree and the branch are gone. It is checked after each turn of the session, each time the next step is read, and once after the app starts. A press stops counting when:

- the user presses Merge again, with or without the tick
- any other message goes to the agent, except one Automatic, a pause or the session's own queue sends
- Automatic makes a merge of its own, or one of its merges stops
- an orchestrator starts to merge the session's branch
- the link, the project or the settings change
- 24 hours pass.

Commits made after the press hold it until they are merged too. `isWaiting` from `session_task_moves` says whether a press still counts. Its step stays `pressed` when it does not.

**A ticked box that changes nothing** leaves a skipped or failed step in the session, with the reason. This covers settings that refuse the change, git that cannot be read at the press, and a merge that Automatic cannot prove is its own, such as one from just before the app closed. After an unproven merge the user can try again. Without a tick, the transcript says nothing.

**A change by hand** can go in any direction, also out of done or canceled. It changes nothing when the task no longer has the status the screen showed, and says so. Undo is the same command with the two statuses swapped.

Known limits:

- A change someone makes in the gap between the read and the write is overwritten. Linear has no way to change a task only while it is as it was read.
- Two running copies of the app do not share the lock.
- Pull requests are seen only while the Pull Requests plugin is on and its list refreshes.
- Squash merges do not move a task. Nor does a merge after a typed message, by an orchestrator, or on GitHub, also with Always.
- "Commit and merge" shows no box while the session has no commits yet, because no commit could prove the merge. With Always, that merge does not move the task either.
- Try again after an unclear result can take a teammate's identical change for Automatic's own, and then offer Undo.
- A ticked box is not answered when the session's task link is removed before the change.
- An older version of the app skips `taskStatusUpdated` and shows the rest of the session. When it saves a session, it drops the time of the link, and that session's pull request then moves nothing until the task is linked again.

## Dev Servers: agent sessions

An agent session can use the project's saved servers through the `automatic-sessions` MCP server: `list_dev_servers`, `start_dev_server`, `stop_dev_server` and `read_dev_server_log`. That server runs inside the app, where the processes are tracked. The `automatic` server is a separate process and cannot see them.

- A saved server often runs a script from the checkout, such as `npm run dev`, and the agent can edit that file. So a start asks the user with a card in the chat, in every permission mode except Allow all. The card shows the command and folder, and the start is refused when either changed since.
- Stopping a server and reading its log need no approval. An agent cannot add or edit a server.
- Start and stop are refused in the Plan and Read only modes. Orchestrator runs and their workers do not get the tools.
- A server starts in the session's worktree by default, or in the main checkout when the agent asks. Each saved server runs once at a time.
- Restart keeps a server in the checkout it ran in. Removing a session's worktree first stops the servers running in it.

The app's side is `src-tauri/src/commands/session_servers.rs`.

## Dev Servers: Node version selection

Dev Servers run `npm`, `pnpm` or `yarn` directly, with the `PATH` captured once at startup by `src-tauri/src/path_env.rs`. That `PATH` comes from the user's login shell in their home directory. It does not follow a project's `.nvmrc`.

Settings → App → **Use nvm for Dev Servers** turns on per-project selection. It is off by default and stored as `nvm_enabled` in `~/.automatic/settings.json`.

When it is on, `src-tauri/src/node_runtime.rs` runs before each start:

1. It looks for `.nvmrc`, then `.node-version`. The search starts in the server's folder and moves up, stopping at the project root.
2. It resolves the version against nvm's installs in `$NVM_DIR`, or `~/.nvm` when `NVM_DIR` is unset. It reads nvm's folders and alias files directly and never runs the `nvm` shell function.
3. It puts that version's `bin` folder first on the child's `PATH`. The first log line names the version, e.g. `Using Node v24.19.0 from nvm (.nvmrc)`.

Accepted values: exact (`24.19.0`, `v24.19.0`), partial (`24`, `24.19`; the highest installed match wins), `node` or `stable`, `system`, and nvm aliases such as `default` or `lts/*`.

A server does not start when the file asks for a version nvm has not installed. The error names the file and the `nvm install` command to run. Projects without a version file run exactly as they do with the setting off.

Only nvm is supported. Volta, mise and asdf use shims that already pick a version from the working directory. fnm is not supported yet.
