use std::path::PathBuf;

use crate::agent::{self, RemovalEntry, RemovalMode};
use crate::core::Project;

use super::engine::{begin_auto_commit, sync_project_and_commit};

/// The project directory, when it is set and exists.
fn project_dir(project: &Project) -> Option<PathBuf> {
    if project.directory.is_empty() {
        return None;
    }
    let dir = PathBuf::from(&project.directory);
    dir.exists().then_some(dir)
}

fn remaining_agents(project: &Project, agent_id: &str) -> Vec<String> {
    project
        .agents
        .iter()
        .filter(|id| id.as_str() != agent_id)
        .cloned()
        .collect()
}

/// Names of MCP server entries Automatic wrote for this project.  Mirrors
/// [`sync::helpers::build_selected_servers`], which always injects
/// `"automatic"` alongside the project's registered servers.
fn managed_mcp_servers(project: &Project) -> Vec<String> {
    let mut names = Vec::with_capacity(project.mcp_servers.len() + 1);
    names.push("automatic".to_string());
    for name in &project.mcp_servers {
        if name != "automatic" {
            names.push(name.clone());
        }
    }
    names
}

/// Remove an agent from a project.
///
/// - [`RemovalMode::Keep`] takes the agent off `project.agents` and saves the
///   project.  No file on disk changes, and the remaining agents are not
///   re-synced, because a re-sync would rewrite shared files.
/// - [`RemovalMode::Remove`] also deletes the agent's config from the project
///   directory, as planned by [`agent::plan_agent_removal`], and then
///   re-syncs the remaining agents so shared files stay correct for them.
///
/// Returns what removal did, in the same shape as
/// [`get_agent_cleanup_preview`].  When some files could not be deleted the
/// agent is still taken off the list, and the error names those files.
pub fn remove_agent_from_project(
    project: &mut Project,
    agent_id: &str,
    mode: RemovalMode,
) -> Result<Vec<RemovalEntry>, String> {
    let remaining = remaining_agents(project, agent_id);
    // Before any file is deleted, so the deletions count as Automatic's
    // changes for a commit after the re-sync (see `core::auto_commit`).
    let auto_commit = (mode == RemovalMode::Remove).then(|| begin_auto_commit(project, &[]));

    let outcome = match mode {
        RemovalMode::Keep => Ok(vec![]),
        RemovalMode::Remove => {
            let dir = project_dir(project).ok_or_else(|| {
                format!(
                    "Project directory '{}' is not set or does not exist",
                    project.directory
                )
            })?;
            match agent::from_id(agent_id) {
                Some(agent_instance) => {
                    refuse_unsafe_agent_paths(agent_instance, &dir)?;
                    keep_imported_text_in_claude_md(project, &remaining)?;
                    let managed = managed_mcp_servers(project);
                    let plan =
                        agent::plan_agent_removal(agent_instance, &dir, &remaining, &managed)?;
                    agent::apply_removal_plan(agent_instance, &dir, &plan)
                }
                None => Ok(vec![]),
            }
        }
    };

    project.agents = remaining;
    project.updated_at = chrono::Utc::now().to_rfc3339();
    let project_str =
        serde_json::to_string_pretty(&project).map_err(|e| format!("Serialise error: {}", e))?;
    crate::core::save_project(crate::core::project_ident(project), &project_str)?;

    if let Some(auto_commit) = auto_commit {
        let removed: Vec<String> = match &outcome {
            Ok(entries) => entries.iter().map(|entry| entry.path.clone()).collect(),
            Err(_) => Vec::new(),
        };
        resync_after_removal(project, agent_id, auto_commit, &removed);
    }

    outcome
}

/// Write the `AGENTS.md` text into `CLAUDE.md` before a removal ends the
/// `@AGENTS.md` import.  When the last other agent that uses `AGENTS.md`
/// goes, Remove deletes `AGENTS.md`.  A `CLAUDE.md` that only imported it
/// would then import nothing, and the instructions would be lost.
///
/// Runs only when the import is in effect now and not after the removal,
/// and only when `CLAUDE.md` holds just the import line, so text the user
/// added there is never replaced.  Silent mode is skipped: there sync keeps
/// its own `AGENTS.md` under `.automatic/silent/`, which removal does not
/// delete, and the next sync copies it back.
fn keep_imported_text_in_claude_md(project: &Project, remaining: &[String]) -> Result<(), String> {
    let after = Project {
        agents: remaining.to_vec(),
        ..project.clone()
    };
    if project.mode != crate::core::ProjectMode::Normal
        || !crate::core::claude_imports_agents_md(project)
        || crate::core::claude_imports_agents_md(&after)
        || !after.agents.iter().any(|a| a == "claude")
    {
        return Ok(());
    }
    let claude_file = agent::from_id("claude")
        .map(|a| a.project_file_name())
        .unwrap_or("CLAUDE.md");
    let claude_md = crate::core::read_project_file(&project.directory, claude_file)?;
    let agents_md = crate::core::read_project_file(&project.directory, crate::core::AGENTS_MD)?;
    if !crate::core::is_agents_md_import(&claude_md) || agents_md.trim().is_empty() {
        return Ok(());
    }
    // With the import no longer in effect this writes the full text.
    crate::core::save_project_file_for_project(&after, claude_file, &agents_md)
}

/// Re-sync the agents left after removing `agent_id`, and commit the
/// removal's changes when committing is on. With no agent left there is no
/// sync, so only the deletions are committed.
fn resync_after_removal(
    project: &mut Project,
    agent_id: &str,
    auto_commit: crate::core::auto_commit::Before,
    removed: &[String],
) {
    // An archived project is not synced, so only the deletions are committed.
    if project.agents.is_empty() || project.local_archived {
        crate::core::auto_commit::after_sync(project, auto_commit, removed, &[]);
        return;
    }
    if let Err(e) = sync_project_and_commit(project, auto_commit, removed) {
        eprintln!(
            "[automatic] Re-sync after removing '{}' from '{}' failed: {}",
            agent_id, project.name, e
        );
    }
}

/// What [`remove_agent_from_project`] would do in `mode`.  Read-only; feeds
/// the confirmation dialog.  Keep changes no files, so its preview is empty,
/// as is the preview for a project without a directory on disk.
pub fn get_agent_cleanup_preview(
    project: &Project,
    agent_id: &str,
    mode: RemovalMode,
) -> Result<Vec<RemovalEntry>, String> {
    if mode == RemovalMode::Keep {
        return Ok(vec![]);
    }
    let Some(dir) = project_dir(project) else {
        return Ok(vec![]);
    };
    let Some(agent_instance) = agent::from_id(agent_id) else {
        return Ok(vec![]);
    };
    refuse_unsafe_agent_paths(agent_instance, &dir)?;
    let remaining = remaining_agents(project, agent_id);
    let managed = managed_mcp_servers(project);
    Ok(agent::plan_agent_removal(agent_instance, &dir, &remaining, &managed)?.entries())
}

/// Removal reads the agent's merged files for its preview and rewrites them
/// to strip Automatic's entries.  A committed link out of the project would
/// carry that rewrite to the user's own config, and a FIFO would hang the
/// preview, so both are refused before either runs.
fn refuse_unsafe_agent_paths(
    agent_instance: &dyn agent::Agent,
    dir: &std::path::Path,
) -> Result<(), String> {
    let refused = super::engine::refused_agent_paths(agent_instance, dir);
    if refused.is_empty() {
        return Ok(());
    }
    Err(format!(
        "Removal refused. Remove these links or special files, or point them inside the \
         project, then try again: {}",
        refused.join("; ")
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::tempdir;

    fn with_temp_home<T>(test: impl FnOnce() -> T) -> T {
        let home = tempdir().expect("temp home");
        crate::core::with_test_home(home.path().to_path_buf(), test)
    }

    fn project_in(dir: &std::path::Path, agents: &[&str]) -> Project {
        let project = Project {
            name: "removal-test".to_string(),
            directory: dir.display().to_string(),
            agents: agents.iter().map(|a| a.to_string()).collect(),
            ..Default::default()
        };
        let json = serde_json::to_string_pretty(&project).expect("project json");
        crate::core::save_project(&project.name, &json).expect("save project");
        project
    }

    /// Every file under `root`, with its bytes, so a test can prove nothing
    /// changed.  Skips the project's own config and state files: saving the
    /// project writes Automatic's record of the agent list there, which is the
    /// point.
    fn snapshot(root: &std::path::Path) -> Vec<(PathBuf, Vec<u8>)> {
        let records = [
            root.join(".automatic.json"),
            root.join(".automatic").join("project.json"),
        ];
        let mut out = Vec::new();
        let mut stack = vec![root.to_path_buf()];
        while let Some(dir) = stack.pop() {
            for entry in fs::read_dir(&dir).expect("read dir").flatten() {
                let path = entry.path();
                if records.contains(&path) {
                    continue;
                }
                if path.is_dir() {
                    stack.push(path);
                } else {
                    out.push((path.clone(), fs::read(&path).expect("read file")));
                }
            }
        }
        out.sort();
        out
    }

    #[test]
    fn keep_takes_the_agent_off_the_list_and_touches_no_file() {
        with_temp_home(|| {
            let project_dir = tempdir().unwrap();
            let root = project_dir.path();
            fs::create_dir_all(root.join(".claude/skills/demo")).unwrap();
            fs::write(root.join(".claude/skills/demo/SKILL.md"), "# Demo").unwrap();
            fs::write(root.join("CLAUDE.md"), "# Instructions").unwrap();
            fs::write(root.join(".mcp.json"), "{}").unwrap();
            fs::write(root.join("AGENTS.md"), "# Shared").unwrap();
            let mut project = project_in(root, &["claude", "codex"]);
            let before = snapshot(root);

            assert!(
                get_agent_cleanup_preview(&project, "claude", RemovalMode::Keep)
                    .unwrap()
                    .is_empty()
            );
            let result =
                remove_agent_from_project(&mut project, "claude", RemovalMode::Keep).unwrap();

            assert!(result.is_empty());
            assert_eq!(project.agents, vec!["codex".to_string()]);
            assert_eq!(snapshot(root), before, "Keep must not change any file");
            let saved: Project =
                serde_json::from_str(&crate::core::read_project("removal-test").unwrap()).unwrap();
            assert_eq!(saved.agents, vec!["codex".to_string()]);
        });
    }

    #[test]
    fn remove_deletes_what_the_preview_lists() {
        with_temp_home(|| {
            let project_dir = tempdir().unwrap();
            let root = project_dir.path();
            fs::create_dir_all(root.join(".claude/notes")).unwrap();
            fs::write(root.join(".claude/notes/mine.md"), "user file").unwrap();
            fs::write(root.join("CLAUDE.md"), "# Instructions").unwrap();
            fs::write(root.join(".mcp.json"), "{}").unwrap();
            let mut project = project_in(root, &["claude"]);

            let preview =
                get_agent_cleanup_preview(&project, "claude", RemovalMode::Remove).unwrap();
            let result =
                remove_agent_from_project(&mut project, "claude", RemovalMode::Remove).unwrap();

            assert_eq!(result, preview);
            assert!(!root.join(".claude").exists());
            assert!(!root.join("CLAUDE.md").exists());
            assert!(!root.join(".mcp.json").exists());
            assert!(project.agents.is_empty());
        });
    }

    #[test]
    fn remove_without_directory_is_an_error_but_keep_is_not() {
        with_temp_home(|| {
            let mut project = Project {
                name: "no-dir".to_string(),
                agents: vec!["claude".to_string()],
                ..Default::default()
            };
            assert!(
                remove_agent_from_project(&mut project.clone(), "claude", RemovalMode::Remove)
                    .is_err()
            );
            assert!(remove_agent_from_project(&mut project, "claude", RemovalMode::Keep).is_ok());
            assert!(project.agents.is_empty());
        });
    }

    /// Removing an agent whose merged config links out of the project is
    /// refused before the preview reads it or the cleanup rewrites it.
    #[cfg(unix)]
    #[test]
    fn removal_refuses_a_config_that_links_out_of_the_project() {
        with_temp_home(|| {
            let dir = tempdir().expect("tempdir");
            let outside = tempdir().expect("tempdir");
            let global = outside.path().join("settings.json");
            fs::write(&global, "{\"hooks\":{}}").expect("write global");
            fs::create_dir_all(dir.path().join(".claude")).expect("mkdir");
            std::os::unix::fs::symlink(&global, dir.path().join(".claude/settings.json"))
                .expect("link");
            let mut project = project_in(dir.path(), &["claude"]);

            assert!(get_agent_cleanup_preview(&project, "claude", RemovalMode::Remove).is_err());
            let removed = remove_agent_from_project(&mut project, "claude", RemovalMode::Remove);
            assert!(removed.is_err());
            assert_eq!(fs::read_to_string(&global).expect("read"), "{\"hooks\":{}}");
        });
    }

    #[test]
    fn removing_the_last_agents_md_agent_keeps_the_imported_text_in_claude_md() {
        for mode in ["unified", "per-agent"] {
            with_temp_home(|| {
                let project_dir = tempdir().unwrap();
                let root = project_dir.path();
                fs::write(root.join("AGENTS.md"), "# Shared\n\nUse tabs.\n").unwrap();
                let mut project = project_in(root, &["claude", "codex"]);
                project.instruction_mode = mode.to_string();
                project.agent_options.insert(
                    "claude".to_string(),
                    crate::core::AgentOptions {
                        claude_md_imports_agents_md: true,
                        ..Default::default()
                    },
                );
                crate::sync::sync_project_without_autodetect(&mut project).expect("sync");
                assert_eq!(
                    fs::read_to_string(root.join("CLAUDE.md")).unwrap(),
                    crate::core::AGENTS_MD_IMPORT
                );

                remove_agent_from_project(&mut project, "codex", RemovalMode::Remove).unwrap();

                assert!(
                    !root.join("AGENTS.md").exists(),
                    "{mode}: AGENTS.md removed"
                );
                let claude = fs::read_to_string(root.join("CLAUDE.md")).unwrap();
                assert!(claude.starts_with("# Shared"), "{mode}: {claude:?}");
                assert!(claude.contains("Use tabs."), "{mode}: {claude:?}");
                assert!(!claude.contains("@AGENTS.md"), "{mode}: {claude:?}");
            });
        }
    }
}
