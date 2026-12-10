//! Managed `.worktreeinclude` block for Claude Code.
//!
//! `git worktree add` checks out tracked files only, so a new worktree of a
//! project that ignores its agent config (see `core::gitignore`) starts with
//! no instructions, skills or MCP config. Claude Code reads `.worktreeinclude`
//! at the project root when it creates a worktree (`claude --worktree`,
//! sub-agents with `isolation: worktree`, desktop parallel sessions). It
//! copies every gitignored file that matches a pattern into the new worktree
//! before the session starts. Worktrees made any other way are synced by
//! `sync::worktrees` instead.
//!
//! The block uses the same markers and file rules as the `.gitignore` block.
//! It is kept while the project manages its `.gitignore` and Claude Code is
//! one of its agents. Otherwise it is removed.
//!
//! The patterns are the `.gitignore` patterns with one change. Claude Code
//! applies `.gitignore` rules, where `!` cannot re-include a path whose parent
//! folder is excluded. So a folder that holds worktrees is written as
//! `/<folder>/*` followed by `!/<folder>/worktrees/`. Without that, every
//! worktree under `.claude/worktrees/` would be copied into each new one.
//! Checked against Claude Code 2.1.332.

use std::path::{Path, PathBuf};

use super::gitignore::{self, BlockFile, BlockOnDisk};
use super::Project;

/// File name at the project root.
pub const FILE_NAME: &str = ".worktreeinclude";

const WORKTREEINCLUDE: BlockFile = BlockFile {
    name: FILE_NAME,
    header: "# Ignored files Claude Code copies into new worktrees. Managed by Automatic; regenerated on sync.",
};

/// Folders that hold linked worktrees in a `worktrees/` subfolder: Claude
/// Code's own, and Automatic's agent-session worktrees.
const WORKTREE_PARENTS: &[&str] = &[".claude", ".automatic"];

/// Agent id of Claude Code, the only agent that reads `.worktreeinclude`.
const CLAUDE_AGENT_ID: &str = "claude";

/// `true` when sync keeps the block for `project`: it manages its
/// `.gitignore` and Claude Code is one of its agents.
pub fn applies(project: &Project) -> bool {
    project.manage_gitignore && project.agents.iter().any(|id| id == CLAUDE_AGENT_ID)
}

/// Turn `.gitignore` block patterns into `.worktreeinclude` patterns.
///
/// Each pattern is kept, except a folder in [`WORKTREE_PARENTS`]. That one
/// becomes its contents plus a negation for its `worktrees/` subfolder.
pub fn include_patterns(gitignore_patterns: &[String]) -> Vec<String> {
    let mut out = Vec::with_capacity(gitignore_patterns.len());
    for pattern in gitignore_patterns {
        let folder = pattern
            .strip_prefix('/')
            .and_then(|p| p.strip_suffix('/'))
            .filter(|name| WORKTREE_PARENTS.contains(name));
        match folder {
            Some(name) => {
                out.push(format!("/{name}/*"));
                out.push(format!("!/{name}/worktrees/"));
            }
            None => out.push(pattern.clone()),
        }
    }
    out
}

/// The `.worktreeinclude` patterns for `project`. Sync and drift detection
/// both call this. `project_dir` is the project root.
pub fn project_patterns(project_dir: &Path, project: &Project) -> Vec<String> {
    include_patterns(&gitignore::project_patterns(project_dir, project))
}

/// Render the managed block (markers included) from a pattern list.
pub fn render_block(patterns: &[String]) -> String {
    gitignore::render_block_in(&WORKTREEINCLUDE, patterns)
}

/// Read the managed block in `<project_dir>/.worktreeinclude`. Read-only.
pub fn read_managed_block(project_dir: &Path) -> Result<BlockOnDisk, String> {
    gitignore::read_managed_block_in(&WORKTREEINCLUDE, project_dir)
}

/// Write or replace the managed block in `<project_dir>/.worktreeinclude`.
/// The user's own lines outside the block are kept. Returns the path written.
pub fn write_managed_block(project_dir: &Path, patterns: &[String]) -> Result<PathBuf, String> {
    gitignore::write_managed_block_in(&WORKTREEINCLUDE, project_dir, patterns)
}

/// Remove the managed block from `<project_dir>/.worktreeinclude`, deleting
/// the file when nothing else is left. A no-op when there is no block.
pub fn remove_managed_block(project_dir: &Path) -> Result<(), String> {
    gitignore::remove_managed_block_in(&WORKTREEINCLUDE, project_dir)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::tempdir;

    fn strings(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn worktree_parent_folders_keep_their_worktrees_out() {
        let patterns = include_patterns(&strings(&[
            "/.agents/",
            "/.automatic/",
            "/.claude/",
            "/.mcp.json",
            "/CLAUDE.md",
        ]));
        assert_eq!(
            patterns,
            strings(&[
                "/.agents/",
                "/.automatic/*",
                "!/.automatic/worktrees/",
                "/.claude/*",
                "!/.claude/worktrees/",
                "/.mcp.json",
                "/CLAUDE.md",
            ])
        );
    }

    #[test]
    fn surgical_paths_inside_worktree_parents_are_kept_as_they_are() {
        let patterns = include_patterns(&strings(&["/.claude/settings.local.json"]));
        assert_eq!(patterns, strings(&["/.claude/settings.local.json"]));
    }

    fn project(agents: &[&str], manage_gitignore: bool) -> Project {
        Project {
            name: "wti".to_string(),
            agents: strings(agents),
            manage_gitignore,
            ..Default::default()
        }
    }

    #[test]
    fn applies_only_to_claude_projects_that_manage_gitignore() {
        assert!(applies(&project(&["claude"], true)));
        assert!(applies(&project(&["codex", "claude"], true)));
        assert!(!applies(&project(&["claude"], false)));
        assert!(!applies(&project(&["codex"], true)));
    }

    #[test]
    fn gitignore_lists_worktreeinclude_only_when_the_block_is_kept() {
        let dir = tempdir().unwrap();
        let with = gitignore::project_patterns(dir.path(), &project(&["claude"], true));
        assert!(with.contains(&"/.worktreeinclude".to_string()), "{with:?}");
        let without = gitignore::project_patterns(dir.path(), &project(&["codex"], true));
        assert!(
            !without.contains(&"/.worktreeinclude".to_string()),
            "{without:?}"
        );
    }

    #[test]
    fn write_keeps_user_lines_and_remove_restores_them() {
        let dir = tempdir().unwrap();
        let path = dir.path().join(FILE_NAME);
        fs::write(&path, ".env\n").unwrap();

        let patterns = strings(&["/.claude/*", "!/.claude/worktrees/"]);
        write_managed_block(dir.path(), &patterns).unwrap();
        let text = fs::read_to_string(&path).unwrap();
        assert!(
            text.starts_with(".env\n\n# BEGIN Automatic-managed\n"),
            "{text}"
        );
        assert!(text.contains("!/.claude/worktrees/\n"), "{text}");
        assert_eq!(
            read_managed_block(dir.path()).unwrap(),
            BlockOnDisk::Present(render_block(&patterns))
        );

        remove_managed_block(dir.path()).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), ".env\n");
    }

    #[test]
    fn remove_deletes_a_file_that_held_only_the_block() {
        let dir = tempdir().unwrap();
        write_managed_block(dir.path(), &strings(&["/.mcp.json"])).unwrap();
        remove_managed_block(dir.path()).unwrap();
        assert!(!dir.path().join(FILE_NAME).exists());
    }
}
