# Profiles

A profile is the live counterpart of a project template. A template is applied once and forgotten. A profile stays attached: saving it brings every attached project back in step and re-syncs them.

## What a profile holds

Profiles hold library references and optional native Codex plugin settings. Instruction text and project files stay template-only.

Stored at `~/.automatic/library/profiles/{name}.json` (`~/.automatic-dev/` in debug builds). The `name` field always follows the file stem.

## Codex plugins

1. Install the plugins you want in Codex. Automatic lists the IDs configured in the `[plugins]` tables of `$CODEX_HOME/config.toml` (normally `~/.codex/config.toml`). It reads the configured defaults without changing them.
2. Open **Library → Profiles → Codex plugins**. Choose **On**, **Off** or **Inherit** for each plugin. Save. A saved ID stays editable if it disappears from the local inventory.
3. Enable **Codex CLI** on the project or in a profile. Attach the profile under **Configuration → Profiles**. Confirm profiles from a new checkout before use. Open a new Codex session in the trusted project after syncing.

For example, set the game plugin to **Off** in a shared base profile, then set it to **On** in a games profile. Attach both to games and only the base to other projects. **On** wins across profiles, regardless of attachment order. **Inherit** makes no request, so globally enabled plugins can still load.

The optional `codex_plugins` map stores explicit choices, for example `{"game-studio@openai-api-curated":true}`. Sync writes the enabled flags in the project's `.codex/config.toml` alongside normal Automatic MCP and feature settings. Silent mode uses the existing silent output directory. Keep the `automatic:codex-plugin` comments so the last removal can restore the previous value or remove a generated field. To change a managed choice edit the profile. Inline plugin tables must be converted to standard TOML sections before management.

This feature does not install plugins, change sign-in or override workspace policy. Preview the project diff before sharing local settings with a team.

## Claude Code plugins

1. Install the plugins you want in Claude Code. **Library → Profiles → Claude Code plugins** lists installed IDs and user defaults from the Claude Code configuration directory (normally `~/.claude`). Previously saved IDs remain editable.
2. Choose **On**, **Off** or **Inherit** and save. Include Claude Code in the project's agents, either directly or through a profile. Attach and confirm the profile, sync the project and start a new Claude Code session.
3. To keep a globally enabled plugin out of other projects, set it to **Off** in a base profile attached to those projects. **On** wins if profiles disagree. **Inherit** removes this profile's choice. Codex choices remain independent even for identical plugin IDs.

The optional `claude_plugins` map stores explicit choices by `plugin@marketplace` ID. Sync merges these into `enabledPlugins` in [Claude Code's project-local settings](https://code.claude.com/docs/en/plugins/install) at `.claude/settings.local.json`. Silent mode stages the file under `.automatic/silent/`. Automatic leaves user and shared settings alone and refuses to overwrite tracked, linked or malformed local settings.

Edit managed choices in the profile. Automatic remembers the previous local values, including version pins, in its own data directory. Removing the last choice and syncing restores those values or removes entries that were absent. Automatic does not install or uninstall plugins.

## Other native plugin and extension switches

In **Library → Profiles**, expand the tool you use. Choose **On**, **Off** or **Inherit**, save and attach the profile. Include the corresponding agent in the project, confirm the profile and sync before starting a new session. **On** wins across confirmed profiles. Removing the last choice restores the previous value or removes the directive Automatic added. Edit managed choices in the profile.

| Agent | Project scope | Limits |
| --- | --- | --- |
| [Droid](https://docs.factory.com/harness/plugins) | `enabledPlugins` in `.factory/settings.local.json` | Lists installed and configured IDs. Droid may install enabled plugins from configured marketplaces. Organization policy still applies. Keep this file untracked. |
| [Gemini CLI](https://geminicli.com/docs/extensions/reference/) | An exact project-root rule in the user's `.gemini/extensions/extension-enablement.json` | Launch from the project root. Nested workspaces and user defaults keep their own rules. Silent sync skips these rules. Detach before moving the folder. |
| [OpenCode 2](https://opencode.ai/docs/plugins/) | Ordered `plugins` directives in `opencode.json` | Supports `opencode.plan` and `opencode.agent`. Turning off the latter removes the default group including Build. Keep an agent available. Version 1.19.6 ignored these directives. No package names or wildcard controls are added. |
| [Pi](https://github.com/earendil-works/pi/blob/main/packages/coding-agent/docs/settings.md) and ThinkRail | Shared `extensions` in `.pi/settings.json` | Trusted projects only. Supports the built-ins `mcp`, `codemode`, `tool-search` and `llama.cpp`. This includes the switch for Pi's MCP client. ThinkRail depends on its bundled Pi version. |

Review changes to shared files before committing them. Silent mode stages project files under `.automatic/silent/`. Automatic preserves unrelated settings and rejects malformed managed entries. Profile JSON uses optional `droid_plugins`, `gemini_plugins`, `opencode_plugins` and `pi_plugins` maps.

### Remaining agents

The following adapters keep their existing resource support. Automatic does not change their native plugin state. These limits describe what this integration can verify.

| Agents | Why there is no switch here |
| --- | --- |
| [Junie](https://junie.jetbrains.com/docs/junie-cli-extensions.html), [Cline](https://docs.cline.bot/getting-started/config), [Kilo Code](https://kilo.ai/docs/automate/extending/plugins) | Project extension references, directories or installation scopes do not establish an override that disables an inherited plugin. |
| [GitHub Copilot](https://docs.github.com/en/copilot/how-tos/copilot-cli/customize-copilot/plugins-finding-installing), [Antigravity](https://antigravity.google/docs/plugins/), [Kimi Code](https://moonshotai.github.io/kimi-code/en/) | No verified project-only toggle that preserves personal defaults and managed policy. |
| Cursor, [Kiro](https://kiro.dev/docs/powers/), [Z Code](https://zcode.z.ai/en/docs/plugin), [Zed](https://zed.dev/docs/reference/all-settings) | No verified settings format for safely adding and reverting per-workspace plugin overrides. |
| [Goose](https://goose-docs.ai/docs/), [Warp](https://docs.warp.dev/) | No verified per-project plugin override. Profile resources and global integration settings remain separate. |

## How a profile reaches a project

Profiles write their references into the project's own lists in `.automatic.json`. Nothing else in Automatic changes: save triggers sync, drift compares the lists with disk, autodetect finds the entries already present, and the `sync_projects_referencing_*` sweeps see them.

Two fields on `Project` carry the link:

- `profiles`: attached profile names, in attach order.
- `profile_contributions`: per profile, the entries that profile provides. Every entry the profile lists is recorded, whether the profile added it or the project already had it. Entries no attached profile lists stay the project's own. This record is machine-local, so it lives in `.automatic/project.json`, not in `.automatic.json`.

`core::reconcile_project_profiles` is the one operation. It runs on every `save_project` command, on attach and detach, and in the sweep that follows a profile save, delete, or rename:

1. Profiles recorded in `profile_contributions` but no longer in `profiles` are detached. Their recorded entries are removed.
2. For each attached profile: entries it no longer lists are removed; every entry it lists is recorded as its contribution. Missing entries are added to the project. Entries the project already had are adopted in place, keeping their position and spelling.
3. An entry another attached profile already records stays with that profile. An entry another attached profile still lists is never removed. Its record moves to that profile.
4. `rules` go to `file_rules["_project"]`. MCP server names match without case.

A profile whose file is missing is reported and otherwise ignored, so nothing disappears because a file went missing.

## Confirming a name on each checkout

`profiles` is committed, so a repository can name any profile in your library. A name applies only after this checkout accepts it, or a group this checkout joined provides it. Until then it is pending, and reconcile treats it like a missing profile: nothing is added, removed or rewritten. This covers a fresh clone, a `git pull` that adds a name, and every sweep. A pending name does not follow later edits to the profile.

- **Where the decisions live.** `local_confirmed_profiles`, `local_ignored_profiles`, `local_confirmed_groups`, `local_departed_groups` and `local_releasing_profiles` are stored only in the registry pointer (`~/.automatic/projects/<local_key>.json`), like `local_read_only`. No file in a repository can set them, and a save keeps the stored values. `pending_profiles` is computed on each read and never stored. The code is in `core/profile_confirmation.rs`.
- **Confirming.** Attaching in the app, or with `automatic_attach_profile`, confirms the name after the attach is saved. Names chosen while creating a project are confirmed. A one-time migration, recorded by the `profiles_confirmed_migrated` marker file, confirmed the names and recorded the group memberships of projects that existed before this feature. A project whose folder could not be read then shows its names as pending. A checkout whose `id` another registered checkout shares joins only the groups its own state already records, because a repository chooses its `id`. Records from a state file copied from another checkout are cleared first and count for nothing. Any other checkout sharing an `id` uses the Join group action. A project an agent registered and the user has not kept is skipped, and does not count as sharing an `id`. As an accepted cost, a clone that already held a record before the upgrade stays joined.
- **Groups.** Groups store members by project `id`, and a repository chooses its committed `id`. A group therefore provides profiles and contexts, and shows its peers, only to a checkout that joined it on this machine. A clone that carries a group's context slugs in its committed `contexts` keeps them in the file, but they are not offered to agents until it joins. A committed context slug is confirmed per checkout the same way as a profile name: `local_confirmed_contexts` and `local_ignored_contexts` live only in the registry pointer, `pending_contexts` is computed on each read, and the project editor asks with Attach and Ignore. A group grants a slug only while it lists it, and a record alone grants nothing. Attaching in the app and an MCP attach of a context that server process created confirm a slug, at the click or the call. A save never confirms: it carries a whole list, which can be stale. Attach works on a read-only project, because it writes only the pointer. Detaching forgets the slug, and so does a save that removes it, ahead of the save. Deleting a context forgets it everywhere, and renaming carries the decision. Both run first and stop on a failure, and a failed rename restores the decisions. Both leave a committed config where the slug is pending alone. A read-only project keeps its list, so its decision stays on the old slug, and agents see it reported as missing. `automatic_read_project` leaves out the pending lists and the decisions, so committing guesses cannot show which contexts or profiles exist. A one-time migration confirmed every slug already attached, except slugs a group records or lists, so a slug a hostile repository named before the upgrade stays confirmed on that checkout. A clone that shares an `id` and holds no group record gets no join from the migration, so it receives no group contexts and no group slugs are confirmed for it. It is one decision: the `contexts_confirmed_migrated` marker is written first with every slug by `local_key`, and entries clear as they succeed. A retry confirms only slugs still listed and still in the library, and a detach, delete or rename takes a slug out of it. MCP context and project reads are also limited by the folder the server runs in, not by `AUTOMATIC_PROJECT` or the `project` argument. The add paths name the checkouts being added, and only those join. The join is written before the group file. A checkout listed through a shared `id` shows as not joined in the editor's Groups tab, with a Join group action. Attach still confirms a name one at a time. `group_profile_contributions` proves nothing, because a repository can commit `.automatic/project.json`. Names in a record with no decision behind them are dropped without being released. That covers a group never joined, and a name a joined group does not list unless the group marked it as releasing (`local_releasing_profiles`). A record of a group this checkout did not join can still release a name this checkout confirmed. The repository could remove that name anyway.
- **Ignoring.** Ignore hides the notice for that name on this checkout. The name stays pending and the committed config stays as it is.
- **Detaching and deleting.** Detaching forgets the decision first, so a failure leaves the name pending and not trusted. Deleting a profile forgets it on every project, so a later profile with the same name is not trusted. Renaming a profile carries decisions to the new name. Delete and rename leave a pending project's committed config alone. A join of a group that no longer lists the checkout is dropped after the reconcile. If the project still records what the group provided, because the sweep failed or the project is read-only, the group moves to `local_departed_groups`. It provides nothing from there, and the next reconcile releases its names. A later group of the same name is not trusted.
- **What this does not cover.** `mcp_servers`, `hooks` and the other lists in `.automatic.json` still name library entries directly. A name that a repository removes and later adds back stays confirmed.

## What this means in practice

- A profile owns every entry it lists on an attached project, including entries the project had before the profile was attached. Detaching the profile removes all of them. Entries no attached profile lists are the project's own and are never touched.
- Removing a profile-owned entry through a path that does not lock it (an MCP tool, a hand edit of `.automatic.json`) is undone on the next save. Edit or detach the profile instead.
- Deleting a library asset prunes it from every profile as well as every project. Renaming an MCP server or command renames it in profiles too.
- Profiles are local to each machine, and two people can hold different profiles under one name. The record stays local for that reason: each person's reconcile removes only entries their own record lists, never a teammate's. The committed lists settle on the union of both versions.
- A fresh clone has no record until its first reconcile, so the editor shows no `Profile: name` badges or locks before the first save. Detaching a profile on such a checkout reconciles first (`core::release_profile`), so the profile's entries still go. The exception is a profile with no file on this machine: nothing says what it provides, so its entries stay. An entry removed by hand before then comes back on that save.
- A checkout created before the record moved keeps its record. If `.automatic/project.json` exists and has no `profile_contributions` key, the attached profiles' records in `.automatic.json` are read and move on the next write. Every write includes that key, even when empty, so this happens once. The write also removes the key from `.automatic.json`, which shows as a one-time git diff. A fresh clone ignores a committed record. The managed `.gitignore` block is opt-in, so a repository can track `.automatic/project.json`. A state file whose `local_key` is not this checkout's has its profile and group records dropped, and the next reconcile rebuilds them. A teammate on an older version writes the record back, so the diff can repeat until everyone upgrades.
- Per-project disabling of a profile-provided MCP server is not available. The editor hides the toggle on inherited servers.

## Group profiles

A project group can list profiles. Every member project receives them. A group may list several.

Two fields carry the link:

- `ProjectGroup.profiles`: profile names attached to the group, stored in `~/.automatic/groups/{name}.json`.
- `Project.group_profile_contributions`: per group, the entries in the project's `profiles` list that the group provides.

The group writes profile names into the project's own `profiles` list. There is no overlay at resolve time. From there the profile behaves like one attached by hand.

`core::reconcile_group_profiles` brings `profiles` in step with the project's groups. It always runs before `core::reconcile_project_profiles`. The first decides which profiles are attached. The second turns them into entries.

1. A group the project no longer belongs to releases every profile it recorded.
2. A member group releases profiles it no longer lists and records every profile it lists. A missing profile is added. A profile the project already had is adopted.
3. A profile another member group already records stays with that group. A released profile another member group still lists is kept, and its record moves to that group.

A released profile leaves `profiles` only. The profile reconcile that follows removes its entries.

Ownership:

- A group owns every profile it lists on a member, including one the project attached itself before. Removing it from the group removes it from the project.
- A group-provided profile cannot be detached on the project. `detach_profile_from_project` and `automatic_detach_profile` refuse and name the group.
- `group_profile_contributions` is machine-local state. Groups exist only on this machine, so the record lives in `.automatic/project.json`, not in `.automatic.json`. The profile name itself stays in the committed `profiles` list.

When it runs:

- `save_project` reconciles group profiles on every save.
- `save_group` and `delete_group` reconcile every project that was a member before or is a member after, and re-sync the ones that changed. Group edits did not sync projects before.
- Deleting a profile removes it from every group. Renaming a profile renames it in every group and in every record.
- Deleting or renaming a project needs no sweep. Group membership follows the project `id`.

Tauri commands: `attach_profile_to_group(group_name, profile_name)`, `detach_profile_from_group(group_name, profile_name)`, `get_groups_referencing_profile(profile_name)`. Attach fails when the profile or the group does not exist. Attach and detach are idempotent and re-sync the members that changed.

## In the app

- Library, Profiles: create and edit profiles, see which projects use one, attach one to a project.
- Project editor, Configuration, Profiles: attach and detach profiles for one project. A pending profile shows Attach and Ignore, and no Detach.
- Project editor: a notice lists what each pending profile would add, with Attach and Ignore. The notice is hidden while the project is read-only, because Attach would be refused.
- Import dialog: lists the library profiles the config asks for.
- Entries a profile provides carry a `Profile: name` badge and have no remove, edit, or toggle control in the Skills, MCP, Rules, Hooks, Agents, Commands, and Providers tabs.

## MCP tools

`automatic_list_profiles`, `automatic_read_profile`, `automatic_attach_profile`, `automatic_detach_profile`. `automatic_read_project` returns `profiles`, `profile_contributions`, `group_profile_contributions` and, when there are any, `pending_profiles`.

Attach and detach take `project`, `group`, or neither for the current project. On a project they do not sync; call `automatic_sync_project` afterwards. On a group they reconcile every member and sync the ones that changed. Detaching a group-provided profile from a project is refused.

## Not yet covered

- Cloud library sync does not carry profiles. The sync contract spans the webapp and needs a change on both sides.
- The `automatic-cli` engine on `2.0-dev` has not received this work yet.
- Cloud library sync does not carry a group's `profiles` either.
- The rule migrations in `core/rules.rs` do not walk profile files.
