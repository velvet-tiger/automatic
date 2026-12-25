# Automatic CLI

The `automatic` command-line interface ships inside the desktop app's binary.
It exposes a read-mostly subset of the configuration surface so you can list,
inspect, and sync projects from any shell, plus the bare minimum of mutations
needed for everyday work (memory writes and project sync).

The same Rust crate hosts the GUI, the MCP stdio server, and the CLI; all three
call the same `core::*` functions, so behaviour and data model are identical.

## Installing

Open the desktop app, navigate to **Settings → Command Line**, and click
**Install**. This creates a symlink from the bundled binary to a directory on
your `$PATH`:

| Platform | Preferred path | Fallback / extra |
| --- | --- | --- |
| macOS, Linux | `/usr/local/bin/automatic` (if writable) | `~/.local/bin/automatic` |
| Windows | `%LOCALAPPDATA%\Programs\automatic\bin\automatic.exe` (no admin needed) | dir is prepended to `HKCU\Environment\Path` |

If the macOS / Linux fallback `~/.local/bin` is not already on your `$PATH`,
the settings page surfaces a hint with the shell snippet to add.

On Windows, the install button copies the bundled `automatic-cli.exe`
console binary into the per-user bin directory and broadcasts
`WM_SETTINGCHANGE` so already-running shells refresh their `PATH`. Newly
opened terminals always see the change.

### Windows: two binaries, on purpose

The Windows GUI binary (`Automatic.exe`) is linked as a windows-subsystem
app so launching it from Explorer does not flash a console. That same
flag stops `cmd.exe` and PowerShell from waiting for it, which makes the
GUI binary unsuitable for direct CLI invocation: stdout would flush too
late and exit codes would not propagate.

The `automatic-cli.exe` binary built from `src/bin/automatic-cli.rs` is a
console-subsystem app that forwards directly to `automatic_lib::cli::run`.
The install action drops a copy of this binary on `PATH` so `automatic
<verb>` works end-to-end from any shell. Both binaries share the same Rust
crate and the same `cli::run` entry point, so behaviour matches the
single-binary install on macOS / Linux exactly.

## What opens the desktop app

On macOS and Linux the `automatic` command and the desktop app are the same
binary. The app opens only when the command has no arguments, or has one
`automatic://` link. Any other command line runs the CLI, including one that
starts with a global flag. A command or flag the CLI does not know prints an
error and exits with code 2.

Only one copy of the app runs at a time for each user. Opening it again brings
the open window to the front. If the open copy does not respond within 10
seconds, a message says so. A link opened in the second copy goes to the open
one. The CLI, `mcp-serve`, `mcp-proxy` and `mcp-run` run beside
the app.

## Commands agents start

Sync writes these commands into agent config files. You do not run them
yourself. Each takes the name of a server in the library and nothing else, and
reads the server's settings and keys from the library when the agent starts it.
A server limited to one project starts only in that project's folder.

| Command | Used for |
| --- | --- |
| `automatic mcp-run <server>` | A local server with an environment value of its own |
| `automatic mcp-proxy <server>` | A remote server with a header value of its own, or one you signed in to |

The agent must start both in the project's folder when the server is limited to
one project or uses `${workspaceFolder}`. For a server that uses
`${workspaceFolder}`, sync writes that folder into the entry of every agent
whose config can name it. In all other cases the project's problems list says
which servers depend on the folder.

The limit to one project is checked against the folder the command runs in. An
entry that names the folder of an accepted project passes the check from
anywhere on this machine. That includes a copy, in another folder, of an entry
sync wrote for a server that uses `${workspaceFolder}`. The copy starts the
server in the project it was written for.

`mcp-run` fills in `${NAME}` references in a server's command and arguments from
the environment the agent gives. When the server has a stored value for `NAME`
in its own environment settings, the reference stays as written, so the value is
never on a command line that other accounts can read. The server finds the value
in its environment. Tools such as `mcp-remote` fill in the reference themselves.
A server that does not gets the reference as text. A value that is only a
reference, such as `TOOLS` set to `${TOOLS}`, holds nothing stored and is followed.

`mcp-proxy` fills in references in the URL and headers. A value the server has
for `NAME` in its own environment settings comes first, and then the environment
the agent gives. The scheme, user name, host and port of the URL are stricter:
only the server's own settings can fill a reference there, because the agent's
environment can come from a file in a repository.

`mcp-proxy` ignores `SSL_CERT_FILE` and `SSL_CERT_DIR`, and uses `HTTPS_PROXY`
only for `https` URLs.

Errors go to stderr. They name the server and never show a value.

## Global flags

| Flag | Effect |
| --- | --- |
| `--json` | Emit machine-readable JSON. Shapes match the MCP server's responses. |
| `--quiet` | Suppress non-essential human output. No effect with `--json`. |
| `--help`, `-h` | Show help for the current command. |
| `--version`, `-V` | Print the Automatic version. |

`--json` and `--quiet` work before or after the command.

## Exit codes

| Code | Meaning |
| --- | --- |
| 0 | Success |
| 1 | Requested entry not found (project, skill, rule, memory key) |
| 2 | Usage error (bad flags or missing arguments) |
| 3 | I/O or configuration error |

## Commands

### Projects

```
automatic projects list
automatic projects show <name>
automatic projects sync <name>
automatic projects sync-worktree [<dir>]
```

`show` prints the full project config (registry plus the on-disk copy under
the project directory). `sync` writes agent config files into the project
directory and returns the list of files written.

`sync-worktree` copies a project's config into one of its linked git
worktrees. `<dir>` defaults to the current directory. The worktree's main
checkout must be a registered project, and the worktree must not be registered
as a project of its own. No registry entry is written.

A new worktree has only the files git tracks. Automatic's agent config is
usually ignored, so without this the worktree has no MCP config, skills or
agent folders. Every `projects sync` of the parent also syncs its linked
worktrees, so this command matters most for a worktree created after the
parent's last sync.

The copy uses the parent's config, not the `.automatic.json` on the
worktree's branch. Files git tracks in the worktree, such as `.gitignore` or a
committed `CLAUDE.md`, are left as the branch has them. The output lists them
under `kept_tracked`. Tracked files that changed and could not be put back are
listed under `changed_tracked`.

When the project manages `.gitignore`, the managed block is also written to the
repository's `.git/info/exclude`. Git applies that file to every worktree and
never commits it, so the synced files stay ignored on a branch whose
`.gitignore` has no block. Any synced file git still does not ignore is listed
under `unignored`.

### Skills

```
automatic skills list
automatic skills show <name>
automatic skills search <query>
```

`list` enumerates every skill discovered across the managed library and any
read-only external sources (e.g. `~/.agents/skills`, `~/.claude/skills`).
`show` prints the raw `SKILL.md` content. `search` filters by case-insensitive
substring on the skill name.

### MCP servers

```
automatic mcp list
```

Lists MCP server configs registered with Automatic. Use the GUI to add, edit,
or remove servers — the CLI is read-only here in v1.

### Memory

```
automatic memory list <project> [pattern]
automatic memory get <project> <key>
automatic memory set <project> <key> <value> [--source <tag>]
automatic memory search <project> <query>
```

`list` accepts an optional case-insensitive substring filter. `set` defaults
the `source` tag to `cli` so memories written from the terminal are
distinguishable from GUI- or agent-authored entries.

### Rules

```
automatic rules list
automatic rules show <machine-name>
```

### Init — apply a template to a directory

```
automatic init <template> [--directory <path>] [--name <name>]
```

Applies a project template to a directory and writes the same files
`automatic projects sync` would write — agent config files, skill copies,
hooks, instruction files, and any inline `project_files` from the template.

Unlike `projects sync`, **no project is created and no registry entry is
written**. The projects registry, the activity log, and the global MCP
server registry are all untouched. Use this when you want template-driven
setup for a directory that is not (and should not become) a tracked
Automatic project.

| Flag | Default | Description |
| --- | --- | --- |
| `--directory <path>` | `$PWD` | Target directory. Must exist. |
| `--name <name>` | directory basename, sanitised | Synthetic project name used internally for filename generation. |

Example:

```bash
mkdir my-app && cd my-app
automatic init software-defaults
# Wrote 7 files into ./ — CLAUDE.md, AGENTS.md, .agents/skills/*, .mcp.json, …
```

The `--json` form returns the list of paths written so a script can
verify the files or copy them elsewhere.

## Scripting

Combining `--json` with a JSON tool such as `jq` covers most automation
needs:

```bash
# Every project name as a newline-separated list
automatic projects list --json | jq -r '.[]'

# Skills that exist in the library but not in any external source
automatic skills list --json \
  | jq -r '.[] | select(.sources == ["library"]) | .name'

# Sync every project, exit non-zero on the first failure
automatic projects list --json \
  | jq -r '.[]' \
  | xargs -I{} automatic projects sync {} --quiet
```

The shapes returned by `--json` are the same Rust structs the MCP server
returns, so a script that targets one surface can move to the other without
reshaping.

## Out of scope in v1

The CLI deliberately does **not** include:

- Skill, rule, or MCP-server mutations (use the GUI).
- Interactive prompts or TTY-aware UI.
- Shell completions (`clap_complete` integration is queued for v2).

### Windows bundle wiring (deployment follow-up)

The Settings install action looks for `automatic-cli.exe` next to the
running GUI binary. For the bundled Windows MSI / NSIS installer to
actually place it there, `src-tauri/tauri.conf.json` needs an
`externalBin` entry pointing at the CLI binary, e.g.:

```jsonc
"bundle": {
  // ...
  "externalBin": ["../target/release/automatic-cli"]
}
```

`cargo tauri build` then expects `automatic-cli-x86_64-pc-windows-msvc.exe`
to exist; CI builds for Windows must build both `[[bin]]` entries
(`cargo build --release --bin automatic --bin automatic-cli`) before
invoking `tauri build`. The macOS / Linux bundle does not need this — the
GUI binary IS the install target on Unix.

This wiring cannot be validated from a macOS host. The install action
will return a descriptive error (`CLI binary not found at ...`) until the
bundle ships the CLI, so users on a pre-bundle build see a clean
failure rather than a partial install.
