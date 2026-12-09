# Working with the Automatic MCP Service

Automatic manages this project. It provides skills, rules, hooks, memory, contexts and MCP server configs through its MCP server, which is always available here. Each tool's description says what it does, what it accepts and when it refuses. This rule covers how to use the tools well.

Omit the `project` argument (`name` on `automatic_read_project` and `automatic_sync_project`) to act on this project. Pass it only to act on another project in a group this project joined.

## Before you assume

- **Conventions, architecture, product behaviour or wording:** call `automatic_list_contexts` and read what the task needs. A context wins over your assumptions and over general best practice. If a context and the code disagree, tell the user. If a read fails, tell the user and carry on.
- **Past decisions and pitfalls:** call `automatic_search_memories` with keywords from the task.
- **Specialised guidance:** check `automatic_list_skills`, then `automatic_search_skills`.
- **Sibling projects:** call `automatic_get_related_projects` before searching the filesystem or asking the user. Related projects are not written into this file.

## Changing configuration

- Attach, detach and enable calls do not write to disk. Call `automatic_sync_project` afterwards. Contexts need no sync.
- An entry an attached profile provides belongs to that profile. Edit or detach the profile instead. A profile or context a group provides is detached from the group.
- Attach or detach contexts, and link or remove context sources, only when the user asks.
- When `automatic_register_project` is refused, ask the user how to proceed.

## Writing

- **Context pages:** write only when the user asks, or to record something durable the user agreed, such as a decision. Search the existing pages first and update one instead of adding a near-duplicate.
- **Memory:** use hierarchical keys such as `conventions/naming` or `decisions/auth-approach`, and set `source`. `automatic_read_claude_memory` shows what Claude Code already learned, so you can promote durable items.
- **Never** call `automatic_clear_memories` without the user's explicit confirmation. It cannot be undone.

## Session end

Before you finish, call `automatic_store_memory` for any new rules, pitfalls, setup steps or decisions from this session.
