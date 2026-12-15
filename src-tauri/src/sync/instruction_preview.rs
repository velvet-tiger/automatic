//! Read-only preview of the instruction files sync writes.
//!
//! [`preview_instruction_files`] returns, for each instruction file the
//! project's agents use, the exact text the next sync leaves in it.  It runs
//! the same composition functions as the sync engine but writes nothing, so
//! it is safe for read-only projects and for projects that have never synced.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::agent;
use crate::core::{Project, ProjectMode};

use super::engine::{
    compose_instruction_target, instruction_targets, per_agent_user_content,
    resolve_unified_instruction_content, InstructionTarget, LEGACY_INSTRUCTION_MIGRATIONS,
};
use super::helpers::{
    collect_custom_asset_conflicts, conflicting_names, escaped_silent_dir, read_project_text,
    strip_legacy_skills_section, CustomAssetKind,
};

/// The preview of one instruction file.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct InstructionFilePreview {
    /// The file name relative to the folder sync writes to, e.g. `CLAUDE.md`.
    pub filename: String,
    /// Display names of the agents that read this file.
    pub agents: Vec<String>,
    /// The text sync writes, or `None` when sync leaves the file alone.
    pub content: Option<String>,
    /// Why sync leaves the file alone, when `content` is `None`.
    pub reason: Option<String>,
}

/// The preview of every instruction file a project's sync writes.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct InstructionPreview {
    pub files: Vec<InstructionFilePreview>,
    /// True in Silent mode, where the files go under `.automatic/silent/`.
    pub silent: bool,
    /// Plain-language notes about steps the next sync runs first that this
    /// preview does not show.
    pub notes: Vec<String>,
}

/// Unified-mode reason shown when sync will not copy the shared text.
const UNIFIED_SKIPPED: &str = "The instruction files have different text, or one was edited \
     outside Automatic. Sync leaves them unchanged until you resolve the conflict.";

/// Per-agent reason shown when sync will not replace CLAUDE.md with the
/// `@AGENTS.md` import.
const IMPORT_SKIPPED: &str = "This file has text that was added outside Automatic. Sync \
     leaves it unchanged until you resolve the conflict.";

/// Preview the instruction files the next sync writes for `project`.
///
/// Errors when the project has no folder, or the folder is missing.  A file
/// that cannot be read safely (a link out of the project, a FIFO) is
/// reported in that file's `reason` rather than failing the whole preview.
pub fn preview_instruction_files(project: &Project) -> Result<InstructionPreview, String> {
    if project.directory.is_empty() {
        return Err("Project has no directory configured".into());
    }
    let dir = PathBuf::from(&project.directory);
    if !dir.exists() {
        return Err(format!("Directory '{}' does not exist", project.directory));
    }

    let silent = project.mode == ProjectMode::Silent;
    let effective_dir = if silent {
        let silent_dir = dir.join(".automatic").join("silent");
        if let Some(reason) = escaped_silent_dir(&dir, &silent_dir) {
            return Err(format!("Preview refused: {reason}"));
        }
        silent_dir
    } else {
        dir.clone()
    };
    let write_dir = effective_dir
        .to_str()
        .map(|s| s.to_string())
        .unwrap_or_else(|| project.directory.clone());

    let targets = instruction_targets(project);
    let custom_scan = collect_custom_asset_conflicts(project, &effective_dir);
    let skip_custom_rules = conflicting_names(&custom_scan, CustomAssetKind::Rule);

    let files = if project.instruction_mode == "unified" {
        preview_unified(
            project,
            &effective_dir,
            &write_dir,
            &targets,
            &skip_custom_rules,
        )
    } else {
        targets
            .iter()
            .map(|t| preview_per_agent(project, &effective_dir, &write_dir, t, &skip_custom_rules))
            .collect()
    };

    Ok(InstructionPreview {
        files,
        silent,
        notes: legacy_migration_notes(project, &effective_dir),
    })
}

/// Read an instruction file as sync sees it at the instruction step: after
/// `clean_project_file` has removed any legacy skills section and
/// `inject_groups_into_project_file` has rewritten it.  Unified mode hashes
/// this text, so a step that changes it can turn a match into a conflict.
/// Sync skips the groups step for a `CLAUDE.md` that imports `AGENTS.md`.
fn read_as_synced(
    project: &Project,
    write_dir: &str,
    groups: &[crate::core::ProjectGroup],
    root: &Path,
    path: &Path,
) -> Result<Option<String>, String> {
    let imported = path
        .strip_prefix(root)
        .ok()
        .and_then(Path::to_str)
        .is_some_and(|name| crate::core::is_claude_import_target(project, name));
    Ok(read_project_text(root, path)?.map(|raw| {
        let cleaned = strip_legacy_skills_section(&raw).unwrap_or(raw);
        if imported {
            cleaned
        } else {
            crate::core::compose_with_groups(&cleaned, &project.name, write_dir, groups)
        }
    }))
}

fn preview_unified(
    project: &Project,
    effective_dir: &Path,
    write_dir: &str,
    targets: &[InstructionTarget],
    skip_custom_rules: &HashSet<String>,
) -> Vec<InstructionFilePreview> {
    let groups = crate::core::joined_groups(project).unwrap_or_default();
    let read = |root: &Path, path: &Path| read_as_synced(project, write_dir, &groups, root, path);
    let shared = resolve_unified_instruction_content(effective_dir, project, targets, &read);
    targets
        .iter()
        .map(|t| {
            // Sync never writes the import through a linked CLAUDE.md.
            let link_refusal = crate::core::is_claude_import_target(project, &t.filename)
                .then(|| crate::core::claude_import_link_refusal(effective_dir, &t.filename))
                .flatten();
            let (content, reason) = match &shared {
                _ if link_refusal.is_some() => (None, link_refusal),
                Some(user_content) => compose_result(compose_instruction_target(
                    project,
                    &t.agent_id,
                    &t.filename,
                    user_content,
                    true,
                    write_dir,
                    skip_custom_rules,
                )),
                None => (None, Some(UNIFIED_SKIPPED.to_string())),
            };
            file_preview(project, &t.filename, content, reason)
        })
        .collect()
}

fn preview_per_agent(
    project: &Project,
    effective_dir: &Path,
    write_dir: &str,
    target: &InstructionTarget,
    skip_custom_rules: &HashSet<String>,
) -> InstructionFilePreview {
    // Sync cleans only the file at an agent's own path, never the legacy
    // Cline path `read_project_file` can fall back to.
    let read_user = |name: &str| {
        let cleaned_path = effective_dir.join(name);
        let prepare = |path: &Path, raw: String| {
            if path == cleaned_path {
                strip_legacy_skills_section(&raw).unwrap_or(raw)
            } else {
                raw
            }
        };
        crate::core::read_project_file_prepared(write_dir, name, &prepare)
    };
    let groups = crate::core::joined_groups(project).unwrap_or_default();
    let read = |root: &Path, path: &Path| read_as_synced(project, write_dir, &groups, root, path);
    let user_content =
        per_agent_user_content(effective_dir, project, &target.filename, &read_user, &read);
    let (content, reason) = match user_content {
        // Sync treats an unreadable file as empty and writes over it, but
        // only after its earlier path check refuses links and FIFOs, so it
        // never reaches this step for such a file.
        Err(e) => (None, Some(e)),
        Ok(None) => (None, Some(IMPORT_SKIPPED.to_string())),
        Ok(Some(user_content)) => compose_result(compose_instruction_target(
            project,
            &target.agent_id,
            &target.filename,
            &user_content,
            false,
            write_dir,
            skip_custom_rules,
        )),
    };
    file_preview(project, &target.filename, content, reason)
}

fn compose_result(result: Result<String, String>) -> (Option<String>, Option<String>) {
    match result {
        Ok(content) => (Some(content), None),
        Err(e) => (None, Some(e)),
    }
}

fn file_preview(
    project: &Project,
    filename: &str,
    content: Option<String>,
    reason: Option<String>,
) -> InstructionFilePreview {
    let agents = project
        .agents
        .iter()
        .filter_map(|id| agent::from_id(id))
        .filter(|a| a.project_file_name() == filename)
        .map(|a| a.label().to_string())
        .collect();
    InstructionFilePreview {
        filename: filename.to_string(),
        agents,
        content,
        reason,
    }
}

/// A note for each legacy instruction file the next sync folds into the
/// current one.  The preview does not run that one-time move.
fn legacy_migration_notes(project: &Project, effective_dir: &Path) -> Vec<String> {
    LEGACY_INSTRUCTION_MIGRATIONS
        .iter()
        .filter(|spec| project.agents.iter().any(|a| a == spec.agent_id))
        .filter(|spec| effective_dir.join(spec.legacy).is_file())
        .map(|spec| {
            format!(
                "The next sync first moves the text in {} into {}. This preview does not \
                 include that move.",
                spec.legacy, spec.current
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::{AgentOptions, CustomRule};
    use std::fs;

    const USER_TEXT: &str = "# Project\n\nUse tabs.\n";

    fn project_in(dir: &Path, agents: &[&str]) -> Project {
        Project {
            name: "preview-project".to_string(),
            directory: dir.to_str().expect("utf-8").to_string(),
            agents: agents.iter().map(|a| a.to_string()).collect(),
            instruction_mode: "per-agent".to_string(),
            custom_rules: vec![CustomRule {
                name: "House Style".to_string(),
                content: "Write short sentences.".to_string(),
            }],
            ..Default::default()
        }
    }

    /// Every file sync writes, read back from disk.
    fn synced_files(project: &Project) -> Vec<(String, String)> {
        let mut synced = project.clone();
        crate::sync::sync_project_without_autodetect(&mut synced).expect("sync");
        let root = match project.mode {
            ProjectMode::Silent => PathBuf::from(&project.directory).join(".automatic/silent"),
            ProjectMode::Normal => PathBuf::from(&project.directory),
        };
        instruction_targets(project)
            .into_iter()
            .map(|t| {
                let text = fs::read_to_string(root.join(&t.filename)).expect("read synced file");
                (t.filename, text)
            })
            .collect()
    }

    fn previewed_files(project: &Project) -> Vec<(String, String)> {
        preview_instruction_files(project)
            .expect("preview")
            .files
            .into_iter()
            .map(|f| (f.filename, f.content.expect("preview content")))
            .collect()
    }

    /// Snapshot every file under `dir` so a test can prove nothing changed.
    fn tree(dir: &Path) -> Vec<(PathBuf, Vec<u8>)> {
        let mut out = Vec::new();
        let mut stack = vec![dir.to_path_buf()];
        while let Some(d) = stack.pop() {
            for entry in fs::read_dir(&d).expect("read dir") {
                let path = entry.expect("entry").path();
                if path.is_dir() {
                    stack.push(path);
                } else {
                    out.push((path.clone(), fs::read(&path).expect("read")));
                }
            }
        }
        out.sort();
        out
    }

    fn assert_preview_matches_sync(project: &Project) {
        let before = tree(Path::new(&project.directory));
        let preview = previewed_files(project);
        assert_eq!(
            before,
            tree(Path::new(&project.directory)),
            "the preview must not write anything"
        );
        assert_eq!(preview, synced_files(project));
    }

    #[test]
    fn preview_equals_sync_for_inline_rules_across_agents() {
        let _home = crate::core::temp_test_home();
        let dir = tempfile::tempdir().expect("tempdir");
        fs::write(dir.path().join("CLAUDE.md"), USER_TEXT).expect("seed");
        fs::write(dir.path().join("AGENTS.md"), "Agents text.\n").expect("seed");
        let project = project_in(dir.path(), &["claude", "codex", "opencode"]);

        let preview = preview_instruction_files(&project).expect("preview");
        let names: Vec<&str> = preview.files.iter().map(|f| f.filename.as_str()).collect();
        assert_eq!(names, vec!["CLAUDE.md", "AGENTS.md"]);
        assert_eq!(
            preview.files[1].agents.len(),
            2,
            "codex and opencode share AGENTS.md"
        );
        let claude = preview.files[0].content.as_deref().expect("content");
        assert!(claude.starts_with("# Project"));
        assert!(claude.contains("Write short sentences."));
        assert!(claude.contains("<!-- automatic:rules:start -->"));

        assert_preview_matches_sync(&project);
    }

    #[test]
    fn preview_equals_sync_for_index_mode() {
        let _home = crate::core::temp_test_home();
        let dir = tempfile::tempdir().expect("tempdir");
        fs::write(dir.path().join("AGENTS.md"), USER_TEXT).expect("seed");
        let mut project = project_in(dir.path(), &["codex"]);
        project.instructions_index_mode = true;

        assert_preview_matches_sync(&project);
        let preview = previewed_files(&project);
        assert!(preview[0].1.contains("<!-- automatic:index:start -->"));
    }

    #[test]
    fn preview_equals_sync_for_rules_folder_mode() {
        let _home = crate::core::temp_test_home();
        crate::core::save_rule("team-style", "Team style", "Use short names.").expect("rule");
        let dir = tempfile::tempdir().expect("tempdir");
        fs::write(dir.path().join("CLAUDE.md"), USER_TEXT).expect("seed");
        fs::write(dir.path().join("AGENTS.md"), USER_TEXT).expect("seed");
        let mut project = project_in(dir.path(), &["claude", "codex"]);
        project.rules_folder = Some(true);
        project
            .file_rules
            .insert("_project".to_string(), vec!["team-style".to_string()]);
        project.agent_options.insert(
            "claude".to_string(),
            AgentOptions {
                claude_rules_in_dot_claude: true,
                ..Default::default()
            },
        );

        assert_preview_matches_sync(&project);
        let preview = previewed_files(&project);
        assert!(!preview[0].1.contains("automatic:rules-folder"), "Claude keeps .claude/rules/");
        assert!(preview[1].1.contains("* .automatic/rules/team-style.md"));
        assert!(preview[1].1.contains("Write short sentences."));
    }

    #[test]
    fn preview_equals_sync_for_rules_folder_unified_and_silent() {
        let _home = crate::core::temp_test_home();
        crate::core::save_rule("team-style", "Team style", "Use short names.").expect("rule");
        let dir = tempfile::tempdir().expect("tempdir");
        let mut project = project_in(dir.path(), &["claude", "codex"]);
        project.rules_folder = Some(true);
        project.instruction_mode = "unified".to_string();
        project.mode = ProjectMode::Silent;
        project
            .file_rules
            .insert("_project".to_string(), vec!["team-style".to_string()]);

        assert_preview_matches_sync(&project);
    }

    #[test]
    fn preview_equals_sync_when_rules_folder_is_switched_off() {
        let _home = crate::core::temp_test_home();
        crate::core::save_rule("team-style", "Team style", "Use short names.").expect("rule");
        let dir = tempfile::tempdir().expect("tempdir");
        fs::write(dir.path().join("AGENTS.md"), USER_TEXT).expect("seed");
        let mut project = project_in(dir.path(), &["codex"]);
        project.rules_folder = Some(true);
        project
            .file_rules
            .insert("_project".to_string(), vec!["team-style".to_string()]);
        let mut synced = project.clone();
        crate::sync::sync_project_without_autodetect(&mut synced).expect("sync on");

        synced.rules_folder = Some(false);
        assert_preview_matches_sync(&synced);
        assert!(previewed_files(&synced)[0].1.contains("Use short names."));
    }

    #[test]
    fn preview_equals_sync_for_claude_rules_folder() {
        let _home = crate::core::temp_test_home();
        let dir = tempfile::tempdir().expect("tempdir");
        fs::write(dir.path().join("CLAUDE.md"), USER_TEXT).expect("seed");
        let mut project = project_in(dir.path(), &["claude"]);
        project.agent_options.insert(
            "claude".to_string(),
            AgentOptions {
                claude_rules_in_dot_claude: true,
                ..Default::default()
            },
        );

        assert_preview_matches_sync(&project);
    }

    #[test]
    fn preview_equals_sync_for_unified_mode_and_new_files() {
        let _home = crate::core::temp_test_home();
        let dir = tempfile::tempdir().expect("tempdir");
        let mut project = project_in(dir.path(), &["claude", "codex"]);
        project.instruction_mode = "unified".to_string();

        // Neither file exists yet: sync still writes both.
        assert_preview_matches_sync(&project);
    }

    #[test]
    fn preview_equals_sync_when_a_legacy_skills_section_is_cleaned() {
        let _home = crate::core::temp_test_home();
        let dir = tempfile::tempdir().expect("tempdir");
        fs::write(
            dir.path().join("AGENTS.md"),
            "Intro\n<!-- automatic:skills:start -->\nold\n<!-- automatic:skills:end -->\nOutro\n",
        )
        .expect("seed");
        let project = project_in(dir.path(), &["codex"]);

        assert_preview_matches_sync(&project);
    }

    #[test]
    fn preview_equals_sync_in_silent_mode() {
        let _home = crate::core::temp_test_home();
        let dir = tempfile::tempdir().expect("tempdir");
        let mut project = project_in(dir.path(), &["codex"]);
        project.mode = ProjectMode::Silent;

        let preview = preview_instruction_files(&project).expect("preview");
        assert!(preview.silent);
        assert!(
            !dir.path().join(".automatic").exists(),
            "the preview must not create the silent folder"
        );
        assert_preview_matches_sync(&project);
    }

    #[test]
    fn unified_conflict_reports_that_sync_leaves_the_files() {
        let _home = crate::core::temp_test_home();
        let dir = tempfile::tempdir().expect("tempdir");
        fs::write(dir.path().join("CLAUDE.md"), "One text.\n").expect("seed");
        fs::write(dir.path().join("AGENTS.md"), "Another text.\n").expect("seed");
        let mut project = project_in(dir.path(), &["claude", "codex"]);
        project.instruction_mode = "unified".to_string();

        let preview = preview_instruction_files(&project).expect("preview");
        for file in &preview.files {
            assert!(file.content.is_none());
            assert_eq!(file.reason.as_deref(), Some(UNIFIED_SKIPPED));
        }
    }

    #[test]
    fn legacy_instruction_file_is_noted() {
        let _home = crate::core::temp_test_home();
        let dir = tempfile::tempdir().expect("tempdir");
        fs::write(dir.path().join(".cursorrules"), "Old rules.\n").expect("seed");
        let project = project_in(dir.path(), &["cursor"]);

        let preview = preview_instruction_files(&project).expect("preview");
        assert_eq!(preview.notes.len(), 1);
        assert!(preview.notes[0].contains(".cursorrules"));
    }

    #[test]
    fn missing_folder_is_an_error() {
        let project = Project {
            name: "nowhere".to_string(),
            directory: "/definitely/not/a/real/folder".to_string(),
            agents: vec!["codex".to_string()],
            ..Default::default()
        };
        assert!(preview_instruction_files(&project).is_err());
        assert!(preview_instruction_files(&Project::default()).is_err());
    }

    #[test]
    fn unified_preview_matches_sync_when_an_old_groups_block_breaks_the_hash() {
        // Sync strips the groups block before it hashes the files, so the
        // stored hash no longer matches and sync leaves both files alone.
        let _home = crate::core::temp_test_home();
        let dir = tempfile::tempdir().expect("tempdir");
        let text =
            "Shared.\n\n<!-- automatic:groups:start -->\nold\n<!-- automatic:groups:end -->\n";
        fs::write(dir.path().join("CLAUDE.md"), text).expect("seed");
        fs::write(dir.path().join("AGENTS.md"), text).expect("seed");
        let mut project = project_in(dir.path(), &["claude", "codex"]);
        project.instruction_mode = "unified".to_string();
        for name in ["CLAUDE.md", "AGENTS.md"] {
            project
                .instruction_file_hashes
                .insert(name.to_string(), crate::core::compute_content_hash(text));
        }

        let preview = preview_instruction_files(&project).expect("preview");
        for file in &preview.files {
            assert!(
                file.content.is_none(),
                "sync leaves {} alone",
                file.filename
            );
            assert_eq!(file.reason.as_deref(), Some(UNIFIED_SKIPPED));
        }
        for (_, synced) in synced_files(&project) {
            assert!(!synced.contains("automatic:rules:start"));
        }
    }

    #[test]
    fn unified_preview_matches_sync_when_only_trailing_space_differs() {
        // Sync rewrites the file through the groups step before hashing,
        // which trims trailing blank lines back to the stored text.
        let _home = crate::core::temp_test_home();
        let dir = tempfile::tempdir().expect("tempdir");
        let mut project = project_in(dir.path(), &["claude", "codex"]);
        project.instruction_mode = "unified".to_string();
        fs::write(dir.path().join("CLAUDE.md"), USER_TEXT).expect("seed");
        fs::write(dir.path().join("AGENTS.md"), USER_TEXT).expect("seed");
        let mut synced = project.clone();
        crate::sync::sync_project_without_autodetect(&mut synced).expect("first sync");
        for name in ["CLAUDE.md", "AGENTS.md"] {
            let path = dir.path().join(name);
            let text = fs::read_to_string(&path).expect("read");
            fs::write(&path, format!("{text}\n\n")).expect("pad");
        }

        assert_preview_matches_sync(&synced);
    }

    fn with_import(mut project: Project) -> Project {
        project.agent_options.insert(
            "claude".to_string(),
            AgentOptions {
                claude_md_imports_agents_md: true,
                ..Default::default()
            },
        );
        project
    }

    #[test]
    fn preview_equals_sync_when_claude_md_imports_agents_md() {
        for (mode, silent) in [
            ("unified", false),
            ("per-agent", false),
            ("unified", true),
            ("per-agent", true),
        ] {
            let _home = crate::core::temp_test_home();
            let dir = tempfile::tempdir().expect("tempdir");
            let mut project = with_import(project_in(dir.path(), &["claude", "codex"]));
            project.instruction_mode = mode.to_string();
            if silent {
                project.mode = ProjectMode::Silent;
            } else {
                fs::write(dir.path().join("AGENTS.md"), USER_TEXT).expect("seed");
            }

            assert_preview_matches_sync(&project);
            let preview = previewed_files(&project);
            assert_eq!(preview[0].1, crate::core::AGENTS_MD_IMPORT, "{mode}");
            assert!(preview[1].1.contains("Write short sentences."), "{mode}");
        }
    }

    #[test]
    fn preview_equals_sync_after_the_import_is_switched_off() {
        for mode in ["unified", "per-agent"] {
            let _home = crate::core::temp_test_home();
            let dir = tempfile::tempdir().expect("tempdir");
            fs::write(dir.path().join("AGENTS.md"), USER_TEXT).expect("seed");
            let mut synced = with_import(project_in(dir.path(), &["claude", "codex"]));
            synced.instruction_mode = mode.to_string();
            crate::sync::sync_project_without_autodetect(&mut synced).expect("sync on");

            synced.agent_options.clear();
            assert_preview_matches_sync(&synced);
            assert!(
                previewed_files(&synced)[0].1.starts_with("# Project"),
                "{mode}"
            );
        }
    }

    #[test]
    fn per_agent_preview_reports_a_claude_md_sync_leaves_alone() {
        let _home = crate::core::temp_test_home();
        let dir = tempfile::tempdir().expect("tempdir");
        fs::write(dir.path().join("AGENTS.md"), USER_TEXT).expect("seed");
        let mut synced = with_import(project_in(dir.path(), &["claude", "codex"]));
        crate::sync::sync_project_without_autodetect(&mut synced).expect("sync");
        fs::write(dir.path().join("CLAUDE.md"), "@AGENTS.md\n\nMore.\n").expect("edit");

        let preview = preview_instruction_files(&synced).expect("preview");
        assert_eq!(preview.files[0].filename, "CLAUDE.md");
        assert!(preview.files[0].content.is_none());
        assert_eq!(preview.files[0].reason.as_deref(), Some(IMPORT_SKIPPED));
        crate::sync::sync_project_without_autodetect(&mut synced).expect("sync again");
        assert_eq!(
            fs::read_to_string(dir.path().join("CLAUDE.md")).expect("read"),
            "@AGENTS.md\n\nMore.\n"
        );
    }
}
