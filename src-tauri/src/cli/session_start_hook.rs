//! `automatic projects session-start-hook`: the SessionStart hook of
//! Automatic's Claude Code plugin (see `core::plugins`).
//!
//! A worktree made with `git worktree add` while the app is closed has no
//! agent config, and the app's worktree poll is not running to copy it in.
//! This action copies it at the start of the first agent session there.
//!
//! Claude Code reads CLAUDE.md, `.mcp.json` and skills before SessionStart
//! hooks run (checked with Claude Code 2.1.332), so the session that runs
//! the hook does not see the files it wrote. The hook output asks Claude
//! Code to rescan skills (`reloadSkills`) and tells the agent to read the
//! instructions and to ask for a restart for the MCP servers.
//!
//! The session folder is `CLAUDE_PROJECT_DIR`, then the hook input's `cwd`,
//! then the current folder: the plugin script checks the same folder first.
//!
//! On Windows the plugin script turns a `C:\...` folder into a Unix-style
//! path with Git Bash's `cygpath`, and does nothing where `cygpath` is
//! missing. Only a stand-in `cygpath` on Unix has tested that path.
//!
//! The plugin is user-level, so the hook runs in every folder. Outside an
//! unsynced linked worktree of a registered project it prints nothing. It
//! never fails: the session must start whatever happens here.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::sync::{self, WorktreeSync};

/// The fields of Claude Code's SessionStart hook input this action reads.
#[derive(Debug, Deserialize)]
struct HookInput {
    cwd: Option<String>,
}

/// Read the hook input on stdin, sync the session folder when it is an
/// unsynced linked worktree, and print the hook output. Always succeeds.
pub fn run() {
    let mut input = String::new();
    // An unreadable stdin leaves `input` empty, so the current folder is used.
    let _ = std::io::stdin().read_to_string(&mut input);
    let project_dir = std::env::var_os("CLAUDE_PROJECT_DIR").map(PathBuf::from);
    let current = std::env::current_dir().ok();
    let Some(dir) = session_dir(project_dir, &input, current.as_deref()) else {
        return;
    };
    let Some(worktree) = sync::unsynced_linked_worktree(&dir) else {
        return;
    };
    let result = sync::sync_linked_worktree(&worktree);
    if let Some(output) = hook_output(&result, &crate::core::automatic_binary_path()) {
        let mut stdout = std::io::stdout();
        // Nothing to do if Claude Code stopped reading: the files are synced.
        let _ = stdout.write_all(output.as_bytes());
        let _ = stdout.flush();
    }
}

/// The session folder: `project_dir` (`CLAUDE_PROJECT_DIR`), else `cwd`
/// from the hook input, else `current`. Empty values are skipped. `None`
/// when none is known.
fn session_dir(project_dir: Option<PathBuf>, input: &str, current: Option<&Path>) -> Option<PathBuf> {
    project_dir
        .filter(|dir| !dir.as_os_str().is_empty())
        .or_else(|| {
            serde_json::from_str::<HookInput>(input)
                .ok()
                .and_then(|parsed| parsed.cwd)
                .filter(|cwd| !cwd.is_empty())
                .map(PathBuf::from)
        })
        .or_else(|| current.map(Path::to_path_buf))
}

/// The SessionStart hook output for a worktree sync's `result`, as JSON.
/// `None` when the sync wrote nothing (the parent uses no agents), because
/// the session is then missing nothing. `binary` is the Automatic binary
/// named in the retry command after a failure.
fn hook_output(result: &Result<WorktreeSync, String>, binary: &str) -> Option<String> {
    let (context, reload_skills) = match result {
        Ok(synced) if synced.written.is_empty() => return None,
        Ok(synced) => (synced_context(synced), true),
        Err(e) => (failed_context(e, binary), false),
    };
    let output = serde_json::json!({
        "hookSpecificOutput": {
            "hookEventName": "SessionStart",
            "additionalContext": context,
            "reloadSkills": reload_skills,
        }
    });
    Some(output.to_string())
}

fn synced_context(synced: &WorktreeSync) -> String {
    let count = synced.written.len();
    let mut lines = vec![
        format!(
            "Automatic copied the agent config of the project '{}' into this git worktree \
             ({} file{}) when this session started. Claude Code reads project instructions, \
             skills and MCP servers before that, so any of them that were not already in the \
             worktree are missing from this session.",
            synced.project,
            count,
            if count == 1 { "" } else { "s" }
        ),
        "Skills have been reloaded.".to_string(),
    ];
    if let Some(file) = instruction_file(&synced.written) {
        lines.push(format!(
            "If the project instructions are not in your context, read {file} now and follow \
             it, along with any rules folder it points to."
        ));
    }
    lines.push(
        "MCP servers, including Automatic's, load only when a session starts. If a server \
         this project uses is missing, ask the user to restart the session in this folder."
            .to_string(),
    );
    let problems = synced.problems();
    if !problems.is_empty() {
        lines.push(format!("Sync warnings: {}", problems.join("; ")));
    }
    lines.join("\n")
}

/// The instruction file Claude Code reads among the files a sync `written`:
/// CLAUDE.md, else AGENTS.md. In Silent mode sync writes neither where
/// Claude Code looks, so there is none to name.
fn instruction_file(written: &[String]) -> Option<&str> {
    ["CLAUDE.md", "AGENTS.md"].into_iter().find_map(|name| {
        written
            .iter()
            .find(|path| {
                let path = Path::new(path.as_str());
                path.file_name().is_some_and(|f| f == name)
                    && !path.components().any(|c| c.as_os_str() == ".automatic")
            })
            .map(String::as_str)
    })
}

fn failed_context(error: &str, binary: &str) -> String {
    format!(
        "Automatic could not copy its project's agent config into this git worktree, so this \
         session may be missing project instructions, skills and MCP servers. The error was: \
         {error}\nTell the user. They can retry with `\"{binary}\" projects sync-worktree` in \
         this folder, then restart the session."
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_dir_prefers_claude_project_dir() {
        let current = Path::new("/current");
        let input = r#"{"cwd":"/repo/wt","session_id":"x"}"#;
        assert_eq!(
            session_dir(Some(PathBuf::from("/project")), input, Some(current)),
            Some(PathBuf::from("/project"))
        );
        assert_eq!(
            session_dir(Some(PathBuf::new()), input, Some(current)),
            Some(PathBuf::from("/repo/wt"))
        );
        assert_eq!(session_dir(None, input, Some(current)), Some(PathBuf::from("/repo/wt")));
        // Missing, empty or unparsable input falls back to the current folder.
        for input in ["", "not json", r#"{"session_id":"x"}"#, r#"{"cwd":""}"#] {
            assert_eq!(session_dir(None, input, Some(current)), Some(current.to_path_buf()), "{input}");
        }
        assert_eq!(session_dir(None, "", None), None);
    }

    fn parse(output: &str) -> serde_json::Value {
        serde_json::from_str(output).expect("hook output is JSON")
    }

    #[test]
    fn a_sync_that_wrote_files_reloads_skills_and_explains_what_is_missing() {
        let synced = WorktreeSync {
            worktree: "/repo/wt".into(),
            project: "demo".into(),
            written: vec!["/repo/wt/.mcp.json".into(), "/repo/wt/CLAUDE.md".into()],
            warnings: vec!["a warning".into()],
            ..Default::default()
        };
        let value = parse(&hook_output(&Ok(synced), "/bin/automatic").expect("output"));
        let specific = &value["hookSpecificOutput"];
        assert_eq!(specific["hookEventName"], "SessionStart");
        assert_eq!(specific["reloadSkills"], true);
        let context = specific["additionalContext"].as_str().unwrap();
        assert!(context.contains("project 'demo'"), "{context}");
        assert!(context.contains("(2 files)"), "{context}");
        assert!(context.contains("read /repo/wt/CLAUDE.md now"), "{context}");
        assert!(context.contains("restart"), "{context}");
        assert!(context.contains("a warning"), "{context}");
    }

    #[test]
    fn a_sync_that_wrote_nothing_prints_nothing() {
        assert_eq!(hook_output(&Ok(WorktreeSync::default()), "/bin/automatic"), None);
    }

    #[test]
    fn the_instruction_file_is_named_only_where_claude_code_reads_it() {
        let written = |paths: &[&str]| paths.iter().map(|p| p.to_string()).collect::<Vec<_>>();
        assert_eq!(
            instruction_file(&written(&["/wt/AGENTS.md", "/wt/CLAUDE.md"])),
            Some("/wt/CLAUDE.md")
        );
        assert_eq!(instruction_file(&written(&["/wt/AGENTS.md"])), Some("/wt/AGENTS.md"));
        // Silent mode writes under .automatic/silent, which Claude Code never reads.
        assert_eq!(instruction_file(&written(&["/wt/.automatic/silent/CLAUDE.md"])), None);
        assert_eq!(instruction_file(&written(&["/wt/.mcp.json"])), None);
    }

    #[test]
    fn a_failed_sync_says_how_to_retry() {
        let value = parse(&hook_output(&Err("boom".into()), "/Apps/automatic").expect("output"));
        let specific = &value["hookSpecificOutput"];
        assert_eq!(specific["reloadSkills"], false);
        let context = specific["additionalContext"].as_str().unwrap();
        assert!(context.contains("boom"), "{context}");
        assert!(context.contains("`\"/Apps/automatic\" projects sync-worktree`"), "{context}");
    }
}
