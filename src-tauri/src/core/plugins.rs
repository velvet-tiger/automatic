use std::fs;
use std::path::PathBuf;

use super::git_guard::console_free_command;
use super::paths::get_automatic_dir;

// ── Plugins ──────────────────────────────────────────────────────────────────

pub fn get_plugins_dir() -> Result<PathBuf, String> {
    Ok(get_automatic_dir()?.join("plugins"))
}

pub fn get_sessions_path() -> Result<PathBuf, String> {
    Ok(get_automatic_dir()?.join("sessions.json"))
}

/// The name used in marketplace.json and for `claude plugin` commands.
const MARKETPLACE_NAME: &str = "automatic-plugins";

/// Current plugin version — bump when plugin content changes so Claude Code
/// picks up updates via its cache.
const PLUGIN_VERSION: &str = "0.2.0";

// ── Plugin file contents ────────────────────────────────────────────────────

const HOOKS_JSON: &str = r#"
{
  "hooks": {
    "SessionStart": [
      {
        "hooks": [
          {
            "type": "command",
            "command": "${CLAUDE_PLUGIN_ROOT}/scripts/register-session.sh"
          },
          {
            "type": "command",
            "command": "${CLAUDE_PLUGIN_ROOT}/scripts/sync-worktree.sh",
            "timeout": 30
          }
        ]
      }
    ],
    "SessionEnd": [
      {
        "hooks": [
          {
            "type": "command",
            "command": "${CLAUDE_PLUGIN_ROOT}/scripts/deregister-session.sh"
          }
        ]
      }
    ]
  }
}
"#;

const REGISTER_SESSION_SH: &str = r#"#!/usr/bin/env bash
# register-session.sh — Called by the SessionStart hook.
# Reads hook JSON from stdin, writes an entry to the Automatic sessions file.
# Uses .automatic-dev in debug builds (detected via AUTOMATIC_DEV env var),
# otherwise uses .automatic.
set -euo pipefail

if [ "${AUTOMATIC_DEV:-0}" = "1" ]; then
  SESSIONS_FILE="$HOME/.automatic-dev/sessions.json"
else
  SESSIONS_FILE="$HOME/.automatic/sessions.json"
fi

# Read the full hook input from stdin
INPUT=$(cat)

SESSION_ID=$(echo "$INPUT" | jq -r '.session_id // empty')
CWD=$(echo "$INPUT"        | jq -r '.cwd // empty')
MODEL=$(echo "$INPUT"       | jq -r '.model // "unknown"')
SOURCE=$(echo "$INPUT"      | jq -r '.source // "unknown"')

# Nothing to do without a session id
if [ -z "$SESSION_ID" ]; then
  exit 0
fi

# Portable UTC timestamp
TIMESTAMP=$(date -u +"%Y-%m-%dT%H:%M:%SZ")

# Ensure the store file exists
if [ ! -f "$SESSIONS_FILE" ]; then
  mkdir -p "$(dirname "$SESSIONS_FILE")"
  echo '{}' > "$SESSIONS_FILE"
fi

# Add / update this session (atomic via temp file)
TMPFILE=$(mktemp)
jq --arg id "$SESSION_ID" \
   --arg cwd "$CWD" \
   --arg model "$MODEL" \
   --arg source "$SOURCE" \
   --arg ts "$TIMESTAMP" \
   '.[$id] = {
      "session_id": $id,
      "cwd":        $cwd,
      "model":      $model,
      "source":     $source,
      "started_at": $ts,
      "last_seen":  $ts
    }' \
   "$SESSIONS_FILE" > "$TMPFILE" && mv "$TMPFILE" "$SESSIONS_FILE"

# Prune stale sessions (started > 24 h ago).
# macOS uses -v, GNU date uses -d.  Skip cleanup if neither works.
CUTOFF=$(date -u -v-24H +"%Y-%m-%dT%H:%M:%SZ" 2>/dev/null \
      || date -u -d '24 hours ago' +"%Y-%m-%dT%H:%M:%SZ" 2>/dev/null \
      || echo "")

if [ -n "$CUTOFF" ]; then
  TMPFILE=$(mktemp)
  jq --arg cutoff "$CUTOFF" \
     'with_entries(select(.value.started_at >= $cutoff))' \
     "$SESSIONS_FILE" > "$TMPFILE" && mv "$TMPFILE" "$SESSIONS_FILE"
fi

exit 0
"#;

const DEREGISTER_SESSION_SH: &str = r#"#!/usr/bin/env bash
# deregister-session.sh — Called by the SessionEnd hook.
# Removes the session entry from the Automatic sessions file.
# Uses .automatic-dev in debug builds (detected via AUTOMATIC_DEV env var),
# otherwise uses .automatic.
set -euo pipefail

if [ "${AUTOMATIC_DEV:-0}" = "1" ]; then
  SESSIONS_FILE="$HOME/.automatic-dev/sessions.json"
else
  SESSIONS_FILE="$HOME/.automatic/sessions.json"
fi

INPUT=$(cat)
SESSION_ID=$(echo "$INPUT" | jq -r '.session_id // empty')

if [ -z "$SESSION_ID" ] || [ ! -f "$SESSIONS_FILE" ]; then
  exit 0
fi

TMPFILE=$(mktemp)
jq --arg id "$SESSION_ID" 'del(.[$id])' \
   "$SESSIONS_FILE" > "$TMPFILE" && mv "$TMPFILE" "$SESSIONS_FILE"

exit 0
"#;

/// Placeholder in [`SYNC_WORKTREE_SH`] for the shell-quoted path of the
/// Automatic binary, filled in when the plugin is written.
const BINARY_PLACEHOLDER: &str = "__AUTOMATIC_BINARY__";

const SYNC_WORKTREE_SH: &str = r#"#!/usr/bin/env bash
# sync-worktree.sh — Called by the SessionStart hook.
# A linked git worktree made while the Automatic app was closed has no agent
# config. This copies its parent project's config in and tells the session.
# The plugin is user-level, so this runs in every folder. It must stay fast
# and silent elsewhere, and must never fail the session: every path exits 0.

# Written by the app when it writes this plugin. Never looked up on $PATH:
# that can find a different Automatic, such as one that opens the app.
AUTOMATIC_BIN=__AUTOMATIC_BINARY__
__DEV_GUARD__
# A relative path would run a file from the session folder, which may be an
# untrusted repository.
case "$AUTOMATIC_BIN" in /*|[A-Za-z]:*) ;; *) exit 0 ;; esac

INPUT=$(cat)

# Only a linked worktree has a `.git` file instead of a folder. Anywhere else
# stop here, without starting the binary. The binary checks the same folder.
dir="${CLAUDE_PROJECT_DIR:-$PWD}"
# On Windows, Claude Code gives a path such as C:\Users\me\proj, and dirname
# does not split it. Git Bash's cygpath turns it into /c/Users/me/proj.
case "$dir" in
  [A-Za-z]:*)
    command -v cygpath >/dev/null 2>&1 || exit 0
    dir=$(cygpath -u "$dir" 2>/dev/null) || exit 0
    ;;
esac
case "$dir" in /*) ;; *) exit 0 ;; esac
while [ ! -e "$dir/.git" ]; do
  parent=$(dirname "$dir")
  [ "$parent" = "$dir" ] && exit 0
  dir=$parent
done
[ -f "$dir/.git" ] || exit 0

# The app may have moved since it wrote this file.
[ -x "$AUTOMATIC_BIN" ] || exit 0

printf '%s' "$INPUT" | "$AUTOMATIC_BIN" projects session-start-hook 2>/dev/null || true
exit 0
"#;

/// `value` as one single-quoted shell word.
fn shell_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

/// Placeholder in [`SYNC_WORKTREE_SH`] for the line that limits a debug
/// build's hook to sessions run with `AUTOMATIC_DEV=1`.
const DEV_GUARD_PLACEHOLDER: &str = "__DEV_GUARD__";

/// A debug build reads the `~/.automatic-dev` registry. Without this guard,
/// once `npm run tauri dev` installs the plugin, every session would be
/// synced from the dev registry, as `register-session.sh` assumes only with
/// `AUTOMATIC_DEV=1`.
const DEV_GUARD: &str = r#"[ "${AUTOMATIC_DEV:-0}" = "1" ] || exit 0  # debug build"#;

/// [`SYNC_WORKTREE_SH`] with `binary` as the Automatic binary to run.
/// `debug_build` adds [`DEV_GUARD`].
///
/// On Windows `automatic_binary_path` returns a verbatim path
/// (`\\?\C:\...`), which the script's absolute-path check refuses, so a
/// drive path loses the prefix here. A verbatim UNC path is kept, and the
/// script then skips the hook.
fn sync_worktree_script(binary: &str, debug_build: bool) -> String {
    let binary = super::project_discovery::verbatim_drive_rest(binary).unwrap_or(binary);
    SYNC_WORKTREE_SH
        .replacen(BINARY_PLACEHOLDER, &shell_quote(binary), 1)
        .replacen(DEV_GUARD_PLACEHOLDER, if debug_build { DEV_GUARD } else { "" }, 1)
}

// ── Sessions reader ─────────────────────────────────────────────────────────

/// Read active sessions from the store file.  Returns the raw JSON string
/// (an object keyed by session_id).  Returns "{}" if the file doesn't exist.
pub fn list_sessions() -> Result<String, String> {
    let path = get_sessions_path()?;
    if path.exists() {
        fs::read_to_string(&path).map_err(|e| e.to_string())
    } else {
        Ok("{}".into())
    }
}

// ── Plugin writer ───────────────────────────────────────────────────────────

/// Helper: create a directory if it doesn't exist.
fn ensure_dir(path: &std::path::Path) -> Result<(), String> {
    if !path.exists() {
        fs::create_dir_all(path)
            .map_err(|e| format!("Failed to create {}: {}", path.display(), e))?;
    }
    Ok(())
}

/// Helper: write a file and return its path string.
fn write_file(path: &std::path::Path, content: &str) -> Result<(), String> {
    fs::write(path, content).map_err(|e| format!("Failed to write {}: {}", path.display(), e))
}

/// Helper: make a file executable (Unix only).
#[cfg(unix)]
fn make_executable(path: &std::path::Path) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    let mut perms = fs::metadata(path)
        .map_err(|e| format!("Failed to read metadata for {}: {}", path.display(), e))?
        .permissions();
    perms.set_mode(0o755);
    fs::set_permissions(path, perms)
        .map_err(|e| format!("Failed to chmod {}: {}", path.display(), e))
}

#[cfg(not(unix))]
fn make_executable(_path: &std::path::Path) -> Result<(), String> {
    Ok(()) // no-op on Windows
}

/// Write the full Automatic plugin to disk. `binary` is the Automatic binary
/// the worktree sync hook runs (see [`super::automatic_binary_path`]).
fn write_automatic_plugin(plugin_dir: &std::path::Path, binary: &str) -> Result<(), String> {
    // .claude-plugin/plugin.json
    let manifest_dir = plugin_dir.join(".claude-plugin");
    ensure_dir(&manifest_dir)?;

    let plugin_json = serde_json::json!({
        "name": "automatic",
        "description": "Automatic desktop app integration — session tracking and MCP tools",
        "version": PLUGIN_VERSION
    });
    write_file(
        &manifest_dir.join("plugin.json"),
        &serde_json::to_string_pretty(&plugin_json).map_err(|e| format!("JSON error: {}", e))?,
    )?;

    // NOTE: No .mcp.json here — the Automatic MCP server is registered
    // per-project via agent sync (e.g. claude_code.rs) with the correct
    // AUTOMATIC_PROJECT env var.  A plugin-level .mcp.json would create a
    // duplicate "automatic" server without project context, causing Claude
    // Code to deduplicate and drop tools.
    //
    // Older builds DID write a plugin-level .mcp.json, and the binary path
    // captured in it can be dead — e.g. an ephemeral App Translocation path
    // from a quarantined first launch.  Because plugin installs copy this
    // directory verbatim into the agent's plugin cache, a stale file here
    // resurfaces on every reinstall and agents keep trying to spawn a binary
    // that no longer exists.  Actively remove it.
    let stale_mcp_json = plugin_dir.join(".mcp.json");
    if stale_mcp_json.exists() {
        std::fs::remove_file(&stale_mcp_json)
            .map_err(|e| format!("Failed to remove stale plugin .mcp.json: {}", e))?;
    }

    // hooks/hooks.json
    let hooks_dir = plugin_dir.join("hooks");
    ensure_dir(&hooks_dir)?;
    write_file(&hooks_dir.join("hooks.json"), HOOKS_JSON)?;

    // scripts/
    let scripts_dir = plugin_dir.join("scripts");
    ensure_dir(&scripts_dir)?;

    let register_path = scripts_dir.join("register-session.sh");
    write_file(&register_path, REGISTER_SESSION_SH)?;
    make_executable(&register_path)?;

    let deregister_path = scripts_dir.join("deregister-session.sh");
    write_file(&deregister_path, DEREGISTER_SESSION_SH)?;
    make_executable(&deregister_path)?;

    let sync_worktree_path = scripts_dir.join("sync-worktree.sh");
    write_file(
        &sync_worktree_path,
        &sync_worktree_script(binary, cfg!(debug_assertions)),
    )?;
    make_executable(&sync_worktree_path)?;

    Ok(())
}

/// Ensure the local plugin marketplace directory exists with a valid
/// marketplace.json and the full Automatic plugin.
///
/// Layout:
///   ~/.automatic[-dev]/plugins/
///   ├── .claude-plugin/
///   │   └── marketplace.json
///   └── automatic/
///       ├── .claude-plugin/
///       │   └── plugin.json
///       ├── hooks/
///       │   └── hooks.json
///       └── scripts/
///           ├── register-session.sh
///           ├── deregister-session.sh
///           └── sync-worktree.sh
pub fn ensure_plugin_marketplace() -> Result<PathBuf, String> {
    let plugins_dir = get_plugins_dir()?;

    // ── marketplace manifest ────────────────────────────────────────────
    let manifest_dir = plugins_dir.join(".claude-plugin");
    ensure_dir(&manifest_dir)?;

    let marketplace_json = serde_json::json!({
        "name": MARKETPLACE_NAME,
        "owner": { "name": "Automatic" },
        "metadata": {
            "description": "Plugins bundled with the Automatic desktop app"
        },
        "plugins": [
            {
                "name": "automatic",
                "source": "./automatic",
                "description": "Automatic desktop app integration — session tracking via hooks",
                "version": PLUGIN_VERSION
            }
        ]
    });
    write_file(
        &manifest_dir.join("marketplace.json"),
        &serde_json::to_string_pretty(&marketplace_json)
            .map_err(|e| format!("JSON error: {}", e))?,
    )?;

    // ── automatic plugin ─────────────────────────────────────────────────
    write_automatic_plugin(&plugins_dir.join("automatic"), &super::automatic_binary_path())?;

    Ok(plugins_dir)
}

/// Locate the `claude` CLI binary.
///
/// On macOS, Tauri apps launched from the Dock inherit a minimal PATH that
/// often does not include `~/.local/bin` or `/opt/homebrew/bin` where Claude
/// Code installs itself.  This function tries the well-known install locations
/// before falling back to a plain `claude` on PATH.
fn find_claude_binary() -> Option<std::path::PathBuf> {
    // The real CLI would create `~/.claude` and make a bare profile look like
    // a Claude Code user.
    if super::is_fresh_run() {
        return None;
    }

    // 1. Try bare `claude` first (works in terminal / CI).
    if console_free_command("claude")
        .arg("--version")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
    {
        return Some(std::path::PathBuf::from("claude"));
    }

    // 2. Check well-known install paths.
    let home = std::env::var("HOME").unwrap_or_default();
    let candidates: &[&str] = &[
        "~/.local/bin/claude",
        "/usr/local/bin/claude",
        "/opt/homebrew/bin/claude",
    ];

    for candidate in candidates {
        let path = if candidate.starts_with('~') {
            std::path::PathBuf::from(candidate.replacen('~', &home, 1))
        } else {
            std::path::PathBuf::from(candidate)
        };

        if path.exists() {
            if console_free_command(&path)
                .arg("--version")
                .output()
                .map(|o| o.status.success())
                .unwrap_or(false)
            {
                return Some(path);
            }
        }
    }

    None
}

/// Shell out to the `claude` CLI to register the local marketplace and
/// install plugins.  Skips silently if `claude` is not on PATH (the user
/// may not have Claude Code installed yet).
pub fn install_plugin_marketplace() -> Result<String, String> {
    let plugins_dir = ensure_plugin_marketplace()?;
    let plugins_path = plugins_dir
        .to_str()
        .ok_or("Plugin path contains invalid UTF-8")?;

    // The CLI changes the real Claude Code of whoever runs the tests.
    if cfg!(test) {
        return Ok("skipped in tests".into());
    }

    // Locate the claude CLI — skip silently if not installed yet.
    let claude = match find_claude_binary() {
        Some(p) => p,
        None => return Ok("claude CLI not found — skipping plugin marketplace install".into()),
    };

    // Remove the marketplace first so that a stale registration pointing to a
    // different path (e.g. a release build path when running as a dev build)
    // does not cause the subsequent `plugin install` to fail.  Ignore errors
    // here — if it wasn't registered the remove is a no-op.
    let _ = console_free_command(&claude)
        .args(["plugin", "marketplace", "remove", MARKETPLACE_NAME])
        .output();

    // Register the marketplace with the current (correct) path.
    let add_result = console_free_command(&claude)
        .args(["plugin", "marketplace", "add", plugins_path])
        .output()
        .map_err(|e| format!("Failed to run claude plugin marketplace add: {}", e))?;

    if !add_result.status.success() {
        let stderr = String::from_utf8_lossy(&add_result.stderr);
        return Err(format!("claude plugin marketplace add failed: {}", stderr));
    }

    // Uninstall any previously installed version so that a stale plugin entry
    // (pointing at the old marketplace path) does not block reinstall.
    // Ignore errors — the plugin may not be installed yet.
    let _ = console_free_command(&claude)
        .args(["plugin", "uninstall", "automatic"])
        .output();

    // Install the automatic plugin from the freshly registered marketplace.
    let install_result = console_free_command(&claude)
        .args([
            "plugin",
            "install",
            &format!("automatic@{}", MARKETPLACE_NAME),
        ])
        .output()
        .map_err(|e| format!("Failed to run claude plugin install: {}", e))?;

    if !install_result.status.success() {
        let stderr = String::from_utf8_lossy(&install_result.stderr);
        return Err(format!("claude plugin install failed: {}", stderr));
    }

    Ok("Plugin marketplace registered and plugins installed".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hooks_json_runs_the_worktree_sync_at_session_start_with_a_timeout() {
        let hooks: serde_json::Value = serde_json::from_str(HOOKS_JSON).expect("hooks.json parses");
        let session_start = hooks["hooks"]["SessionStart"][0]["hooks"]
            .as_array()
            .expect("SessionStart hooks");
        let command = |c: &serde_json::Value| c["command"].as_str().unwrap_or_default().to_string();
        assert!(session_start
            .iter()
            .any(|h| command(h).ends_with("/scripts/register-session.sh")));
        let sync = session_start
            .iter()
            .find(|h| command(h) == "${CLAUDE_PLUGIN_ROOT}/scripts/sync-worktree.sh")
            .expect("the worktree sync hook");
        assert_eq!(sync["type"], "command");
        let timeout = sync["timeout"].as_u64().expect("a timeout in seconds");
        assert!((1..=60).contains(&timeout), "{timeout}");
    }

    #[test]
    fn the_script_names_the_binary_as_one_quoted_word() {
        let script = sync_worktree_script("/Apps/It's here/automatic", false);
        assert!(script.contains("AUTOMATIC_BIN='/Apps/It'\\''s here/automatic'\n"), "{script}");
        assert!(!script.contains(BINARY_PLACEHOLDER));
        assert!(!script.contains(DEV_GUARD_PLACEHOLDER));
        assert!(!script.contains("AUTOMATIC_DEV"));
        // A Windows verbatim drive path loses its prefix, so the script's
        // `[A-Za-z]:*` check accepts it.
        let script = sync_worktree_script(r"\\?\C:\Program Files\Automatic\automatic.exe", false);
        assert!(
            script.contains(r"AUTOMATIC_BIN='C:\Program Files\Automatic\automatic.exe'"),
            "{script}"
        );
        let unc = sync_worktree_script(r"\\?\UNC\server\share\automatic.exe", false);
        assert!(unc.contains(r"AUTOMATIC_BIN='\\?\UNC\server\share\automatic.exe'"), "{unc}");
        // A debug build's hook runs only with AUTOMATIC_DEV=1.
        assert!(sync_worktree_script("/a", true).contains(DEV_GUARD));
        // The binary is never looked up on PATH.
        assert!(script.contains("\"$AUTOMATIC_BIN\" projects session-start-hook"));
    }

    #[cfg(unix)]
    mod script {
        use super::super::*;
        use std::io::Write;
        use std::path::Path;
        use std::process::{Command, Stdio};

        /// A stand-in Automatic binary that records its arguments and input
        /// in `log` and prints `HOOK-OUTPUT`, exiting with `code`.
        fn fake_binary(dir: &Path, log: &Path, code: i32) -> std::path::PathBuf {
            let path = dir.join("automatic");
            fs::write(
                &path,
                format!(
                    "#!/bin/sh\necho \"$@\" > '{log}'\ncat >> '{log}'\nprintf HOOK-OUTPUT\nexit {code}\n",
                    log = log.display()
                ),
            )
            .unwrap();
            make_executable(&path).unwrap();
            path
        }

        /// Run the plugin's sync-worktree.sh with `project_dir` as
        /// `CLAUDE_PROJECT_DIR`, from the folder `cwd`. Tests are debug
        /// builds, so the script needs `AUTOMATIC_DEV=1` to do anything.
        fn run_hook(plugin: &Path, project_dir: &Path, cwd: &Path) -> (i32, String) {
            run_hook_with_dev(plugin, project_dir, cwd, true)
        }

        fn run_hook_with_dev(plugin: &Path, project_dir: &Path, cwd: &Path, dev: bool) -> (i32, String) {
            run_hook_with_env(plugin, project_dir, cwd, dev, None)
        }

        /// [`run_hook_with_dev`] with `path_prefix` put before `PATH`.
        fn run_hook_with_env(
            plugin: &Path,
            project_dir: &Path,
            cwd: &Path,
            dev: bool,
            path_prefix: Option<&Path>,
        ) -> (i32, String) {
            let mut command = Command::new(plugin.join("scripts").join("sync-worktree.sh"));
            if let Some(prefix) = path_prefix {
                let path = std::env::var("PATH").unwrap_or_default();
                command.env("PATH", format!("{}:{}", prefix.display(), path));
            }
            if dev {
                command.env("AUTOMATIC_DEV", "1");
            } else {
                command.env_remove("AUTOMATIC_DEV");
            }
            let mut child = command
                .env("CLAUDE_PROJECT_DIR", project_dir)
                .current_dir(cwd)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .spawn()
                .expect("run the hook script");
            child
                .stdin
                .take()
                .unwrap()
                .write_all(br#"{"cwd":"x"}"#)
                .unwrap();
            let output = child.wait_with_output().unwrap();
            (
                output.status.code().unwrap_or(-1),
                String::from_utf8_lossy(&output.stdout).into_owned(),
            )
        }

        #[test]
        fn the_script_starts_the_binary_only_in_a_linked_worktree() {
            let tmp = tempfile::tempdir().unwrap();
            let base = fs::canonicalize(tmp.path()).unwrap();
            let log = base.join("calls.log");
            let binary = fake_binary(&base, &log, 0);
            let plugin = base.join("plugin");
            write_automatic_plugin(&plugin, binary.to_str().unwrap()).unwrap();

            // A main checkout, and a folder outside any repository.
            let main = base.join("main");
            fs::create_dir_all(main.join(".git")).unwrap();
            let plain = base.join("plain");
            fs::create_dir_all(&plain).unwrap();
            for dir in [&main, &plain] {
                assert_eq!(run_hook(&plugin, dir, dir), (0, String::new()), "{}", dir.display());
                assert!(!log.exists(), "the binary ran in {}", dir.display());
            }

            // A folder inside a linked worktree.
            let worktree = base.join("wt");
            fs::create_dir_all(worktree.join("sub")).unwrap();
            fs::write(worktree.join(".git"), "gitdir: ../main/.git/worktrees/wt\n").unwrap();
            assert_eq!(
                run_hook(&plugin, &worktree.join("sub"), &worktree.join("sub")),
                (0, "HOOK-OUTPUT".to_string())
            );
            let calls = fs::read_to_string(&log).unwrap();
            assert_eq!(calls, "projects session-start-hook\n{\"cwd\":\"x\"}");
        }

        #[test]
        fn the_script_skips_a_debug_binary_without_automatic_dev_or_a_relative_binary() {
            let tmp = tempfile::tempdir().unwrap();
            let base = fs::canonicalize(tmp.path()).unwrap();
            let worktree = base.join("wt");
            fs::create_dir_all(&worktree).unwrap();
            fs::write(worktree.join(".git"), "gitdir: elsewhere\n").unwrap();
            let log = base.join("calls.log");
            let binary = fake_binary(&worktree, &log, 0);

            let plugin = base.join("plugin");
            write_automatic_plugin(&plugin, binary.to_str().unwrap()).unwrap();
            assert_eq!(run_hook_with_dev(&plugin, &worktree, &worktree, false), (0, String::new()));
            assert!(!log.exists(), "a debug build's hook ran without AUTOMATIC_DEV");

            // `automatic` in the session folder is never run.
            let relative = base.join("relative");
            write_automatic_plugin(&relative, "automatic").unwrap();
            assert_eq!(run_hook(&relative, &worktree, &worktree), (0, String::new()));
            assert!(!log.exists(), "a relative binary path ran a file in the session folder");
        }

        /// A Windows session folder goes through cygpath, as in Git Bash.
        /// Without cygpath the script stops quietly.
        #[test]
        fn the_script_converts_a_windows_folder_with_cygpath() {
            let tmp = tempfile::tempdir().unwrap();
            let base = fs::canonicalize(tmp.path()).unwrap();
            let log = base.join("calls.log");
            let binary = fake_binary(&base, &log, 0);
            let plugin = base.join("plugin");
            write_automatic_plugin(&plugin, binary.to_str().unwrap()).unwrap();
            let worktree = base.join("wt");
            fs::create_dir_all(worktree.join("sub")).unwrap();
            fs::write(worktree.join(".git"), "gitdir: elsewhere\n").unwrap();
            let windows_dir = Path::new(r"C:\Users\me\wt\sub");

            // No cygpath: nothing runs.
            assert_eq!(run_hook(&plugin, windows_dir, &base), (0, String::new()));
            assert!(!log.exists(), "the binary ran without cygpath");

            // A stand-in cygpath that maps the Windows folder to the worktree.
            let tools = base.join("tools");
            fs::create_dir_all(&tools).unwrap();
            let cygpath = tools.join("cygpath");
            fs::write(
                &cygpath,
                format!(
                    "#!/bin/sh\n[ \"$1\" = -u ] && [ \"$2\" = '{}' ] && echo '{}'\n",
                    windows_dir.display(),
                    worktree.join("sub").display()
                ),
            )
            .unwrap();
            make_executable(&cygpath).unwrap();
            assert_eq!(
                run_hook_with_env(&plugin, windows_dir, &base, true, Some(&tools)),
                (0, "HOOK-OUTPUT".to_string())
            );
            assert!(log.exists(), "the binary did not run for the converted folder");
        }

        #[test]
        fn the_script_stops_at_once_for_a_folder_that_is_not_absolute() {
            let tmp = tempfile::tempdir().unwrap();
            let base = fs::canonicalize(tmp.path()).unwrap();
            let log = base.join("calls.log");
            let binary = fake_binary(&base, &log, 0);
            let plugin = base.join("plugin");
            write_automatic_plugin(&plugin, binary.to_str().unwrap()).unwrap();
            let started = std::time::Instant::now();
            assert_eq!(run_hook(&plugin, Path::new("relative/dir"), &base), (0, String::new()));
            assert!(started.elapsed() < std::time::Duration::from_secs(5));
            assert!(!log.exists());
        }

        #[test]
        fn the_script_never_fails_the_session() {
            let tmp = tempfile::tempdir().unwrap();
            let base = fs::canonicalize(tmp.path()).unwrap();
            let worktree = base.join("wt");
            fs::create_dir_all(&worktree).unwrap();
            fs::write(worktree.join(".git"), "gitdir: elsewhere\n").unwrap();

            // The binary fails.
            let failing = fake_binary(&base, &base.join("calls.log"), 3);
            let plugin = base.join("plugin");
            write_automatic_plugin(&plugin, failing.to_str().unwrap()).unwrap();
            assert_eq!(run_hook(&plugin, &worktree, &worktree).0, 0);

            // The binary is gone.
            let moved = base.join("moved");
            write_automatic_plugin(&moved, base.join("missing").to_str().unwrap()).unwrap();
            assert_eq!(run_hook(&moved, &worktree, &worktree), (0, String::new()));
        }
    }
}
