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
    let current = std::env::current_dir().ok();
    let Some(dir) = session_dir(&input, current.as_deref()) else {
        return;
    };
    let Some(worktree) = sync::unsynced_linked_worktree(&dir) else {
        return;
    };
    let result = sync::sync_linked_worktree(&worktree);
    if let Some(output) = hook_output(&result) {
        let mut stdout = std::io::stdout();
        // Nothing to do if Claude Code stopped reading: the files are synced.
        let _ = stdout.write_all(output.as_bytes());
        let _ = stdout.flush();
    }
}

/// The session folder: `cwd` from the hook input, else `current`. `None`
/// when neither is known.
fn session_dir(input: &str, current: Option<&Path>) -> Option<PathBuf> {
    serde_json::from_str::<HookInput>(input)
        .ok()
        .and_then(|parsed| parsed.cwd)
        .filter(|cwd| !cwd.is_empty())
        .map(PathBuf::from)
        .or_else(|| current.map(Path::to_path_buf))
}

/// The SessionStart hook output for a worktree sync's `result`, as JSON.
/// `None` when the sync wrote nothing (the parent uses no agents), because
/// the session is then missing nothing.
fn hook_output(result: &Result<WorktreeSync, String>) -> Option<String> {
    let (context, reload_skills) = match result {
        Ok(synced) if synced.written.is_empty() => return None,
        Ok(synced) => (synced_context(synced), true),
        Err(e) => (failed_context(e), false),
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
        "If the project instructions are not in your context, read the instruction file in \
         the worktree root now (CLAUDE.md, or AGENTS.md if CLAUDE.md is missing) and follow \
         it, along with any rules folder it points to."
            .to_string(),
        "MCP servers, including Automatic's, load only when a session starts. If a server \
         this project uses is missing, ask the user to restart the session in this folder."
            .to_string(),
    ];
    let problems = synced.problems();
    if !problems.is_empty() {
        lines.push(format!("Sync warnings: {}", problems.join("; ")));
    }
    lines.join("\n")
}

fn failed_context(error: &str) -> String {
    format!(
        "Automatic could not copy its project's agent config into this git worktree, so this \
         session may be missing project instructions, skills and MCP servers. The error was: \
         {error}\nTell the user. They can retry with `automatic projects sync-worktree` in this \
         folder, then restart the session."
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_dir_prefers_the_hook_cwd() {
        let current = Path::new("/current");
        assert_eq!(
            session_dir(r#"{"cwd":"/repo/wt","session_id":"x"}"#, Some(current)),
            Some(PathBuf::from("/repo/wt"))
        );
        // Missing, empty or unparsable input falls back to the current folder.
        for input in ["", "not json", r#"{"session_id":"x"}"#, r#"{"cwd":""}"#] {
            assert_eq!(session_dir(input, Some(current)), Some(current.to_path_buf()), "{input}");
        }
        assert_eq!(session_dir("", None), None);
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
        let value = parse(&hook_output(&Ok(synced)).expect("output"));
        let specific = &value["hookSpecificOutput"];
        assert_eq!(specific["hookEventName"], "SessionStart");
        assert_eq!(specific["reloadSkills"], true);
        let context = specific["additionalContext"].as_str().unwrap();
        assert!(context.contains("project 'demo'"), "{context}");
        assert!(context.contains("(2 files)"), "{context}");
        assert!(context.contains("CLAUDE.md"), "{context}");
        assert!(context.contains("restart"), "{context}");
        assert!(context.contains("a warning"), "{context}");
    }

    #[test]
    fn a_sync_that_wrote_nothing_prints_nothing() {
        assert_eq!(hook_output(&Ok(WorktreeSync::default())), None);
    }

    #[test]
    fn a_failed_sync_says_how_to_retry() {
        let value = parse(&hook_output(&Err("boom".into())).expect("output"));
        let specific = &value["hookSpecificOutput"];
        assert_eq!(specific["reloadSkills"], false);
        let context = specific["additionalContext"].as_str().unwrap();
        assert!(context.contains("boom"), "{context}");
        assert!(context.contains("automatic projects sync-worktree"), "{context}");
    }
}
