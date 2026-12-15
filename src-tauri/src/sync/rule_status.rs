//! Read-only check of whether one library rule is on disk in a project the
//! way sync writes it.
//!
//! The Rules page shows this per project and per rule.  It follows the same
//! routing as `sync_instruction_target_file` and the Cursor `.mdc` step in the
//! engine: the same resolved rule list (mandatory and gitignore rules
//! included), the same owner agent per instruction file, and the same target
//! for each mode.  Only the named rule is judged, so a stale copy of another
//! rule does not mark this rule out of date.  A check that drifts from the
//! writer reports projects as stale for ever, because a sync cannot change
//! what the check expects.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use super::engine::{resolve_rules_for_target, rules_placement, RulesPlacement};
use super::helpers::escaped_silent_dir;
use crate::agent;
use crate::core::{self, Project, ProjectMode, RuleFileKind};

/// One instruction file sync writes, and the agent whose rule routing
/// applies to it.  As in the engine, the first agent listed that uses a file
/// owns it.
struct RuleTarget {
    agent_id: String,
    filename: String,
}

fn rule_targets(project: &Project) -> Vec<RuleTarget> {
    let mut seen = HashSet::new();
    project
        .agents
        .iter()
        .filter_map(|id| agent::from_id(id).map(|a| (id, a)))
        .filter(|(_, a)| seen.insert(a.project_file_name().to_string()))
        .map(|(id, a)| RuleTarget {
            agent_id: id.clone(),
            filename: a.project_file_name().to_string(),
        })
        .collect()
}

fn uses_unified_rules(project: &Project) -> bool {
    project.instruction_mode == "unified"
}

/// Every library rule that sync places in this project's instruction files,
/// including the mandatory rules and the gitignore rule.  Empty when the
/// project has no known agents, since sync then writes no rules.
pub(crate) fn project_rule_names(project: &Project) -> Vec<String> {
    let unified = uses_unified_rules(project);
    let mut names: Vec<String> = Vec::new();
    for target in rule_targets(project) {
        for rule in resolve_rules_for_target(project, &target.filename, unified) {
            if !names.contains(&rule) {
                names.push(rule);
            }
        }
    }
    names
}

/// Returns `true` when `rule_name` is on disk in `project` the way sync writes
/// it.  Nothing is written.  Other rules in the project are not judged.
///
/// A project whose folder is missing is never current: sync cannot run.
pub(crate) fn project_rule_current(project: &Project, rule_name: &str) -> bool {
    let Some(effective_dir) = effective_rules_dir(project) else {
        return false;
    };
    let unified = uses_unified_rules(project);
    let targets = rule_targets(project);
    let targets_current = targets
        .iter()
        .all(|target| target_rule_current(project, &effective_dir, target, rule_name, unified));
    targets_current && own_rule_files_current(project, &effective_dir, rule_name, unified, &targets)
}

/// The folder sync writes instruction files in: the project folder, or
/// `.automatic/silent` in Silent mode.  `None` when sync cannot run there.
fn effective_rules_dir(project: &Project) -> Option<PathBuf> {
    if project.directory.is_empty() {
        return None;
    }
    let dir = PathBuf::from(&project.directory);
    if !dir.is_dir() {
        return None;
    }
    let effective = match project.mode {
        ProjectMode::Silent => dir.join(".automatic").join("silent"),
        ProjectMode::Normal => dir.clone(),
    };
    escaped_silent_dir(&dir, &effective)
        .is_none()
        .then_some(effective)
}

/// Whether one instruction file holds `rule` the way sync writes it for that
/// file's placement.  The rule's own managed file is checked separately.
fn target_rule_current(
    project: &Project,
    effective_dir: &Path,
    target: &RuleTarget,
    rule: &str,
    unified: bool,
) -> bool {
    let applies = resolve_rules_for_target(project, &target.filename, unified)
        .iter()
        .any(|r| r == rule);
    let path = effective_dir.join(&target.filename);
    let raw = match crate::sync::read_project_text(effective_dir, &path) {
        Ok(raw) => raw.unwrap_or_default(),
        Err(_) => return false,
    };
    // A rule with no content writes no text into the instruction file.
    let text = core::rule_text(rule);
    let in_file = text.as_deref().is_some_and(|t| raw.contains(t));
    match rules_placement(project, &target.agent_id, &target.filename) {
        // The agent's own folder holds the rule, so the file must not repeat it.
        RulesPlacement::AgentRulesDir => !in_file,
        // The file only imports AGENTS.md, which carries the rule.
        RulesPlacement::Imported => !in_file,
        RulesPlacement::RulesFolder => {
            core::rules_folder_block_lists(&raw, rule) == (applies && text.is_some()) && !in_file
        }
        RulesPlacement::Index => core::index_section_lists(&raw, rule) == applies && !in_file,
        RulesPlacement::Inline => text.is_none() || in_file == applies,
    }
}

/// Whether the managed files that hold `rule` match what sync writes.  A file
/// is checked only where sync owns one for the project's agents and modes, so
/// a leftover from an agent or mode no longer in use is not judged here.
fn own_rule_files_current(
    project: &Project,
    effective_dir: &Path,
    rule: &str,
    unified: bool,
    targets: &[RuleTarget],
) -> bool {
    let project_dir = Path::new(&project.directory);
    let applies_in = |filename: &str| {
        resolve_rules_for_target(project, filename, unified)
            .iter()
            .any(|r| r == rule)
    };

    // Claude's own folder, when Claude keeps its rules there.
    if let Some(file) = configured_file(project, "claude") {
        if core::project_uses_dot_claude_rules(project, &file)
            && !RuleFileKind::DotClaude.is_current(effective_dir, rule, applies_in(&file))
        {
            return false;
        }
    }

    // Cursor's `.cursor/rules/`: when Cursor owns its instruction file, or when
    // the shared-file option writes the sidecar `.mdc` files.
    if let Some(file) = configured_file(project, "cursor") {
        let option_on = project
            .agent_options
            .get("cursor")
            .is_some_and(|o| o.cursor_rules_in_dot_cursor);
        if (option_on || core::project_uses_cursor_mdc_rules(project, &file))
            && !RuleFileKind::CursorMdc.is_current(effective_dir, rule, applies_in(&file))
        {
            return false;
        }
    }

    // The rules folder holds one file per rule, shared by every target placed
    // there.  Sync prunes it, so it is judged even when no target uses it.
    let folder_wanted = targets.iter().any(|t| {
        matches!(
            rules_placement(project, &t.agent_id, &t.filename),
            RulesPlacement::RulesFolder
        ) && applies_in(&t.filename)
    });
    if !RuleFileKind::RulesFolder.is_current(project_dir, rule, folder_wanted) {
        return false;
    }

    // Index mode keeps one file per rule under `.automatic/instructions/`.
    if project.instructions_index_mode {
        let index_wanted = targets.iter().any(|t| {
            matches!(
                rules_placement(project, &t.agent_id, &t.filename),
                RulesPlacement::Index
            ) && applies_in(&t.filename)
        });
        if !RuleFileKind::Instructions.is_current(project_dir, rule, index_wanted) {
            return false;
        }
    }

    true
}

/// The instruction file an agent owns in this project, when the agent is
/// configured on the project.
fn configured_file(project: &Project, agent_id: &str) -> Option<String> {
    if !project.agents.iter().any(|a| a == agent_id) {
        return None;
    }
    agent::from_id(agent_id).map(|a| a.project_file_name().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::{CustomRule, Project};

    const RULE: &str = "team-style";
    const OTHER: &str = "other-style";

    fn project_in(dir: &Path) -> Project {
        let mut file_rules = std::collections::HashMap::new();
        file_rules.insert(
            "_project".to_string(),
            vec![RULE.to_string(), OTHER.to_string()],
        );
        Project {
            name: "rule-status".into(),
            directory: dir.display().to_string(),
            agents: vec![
                "claude".into(),
                "cursor".into(),
                "codex".into(),
                "opencode".into(),
            ],
            instruction_mode: "unified".into(),
            file_rules: file_rules.into_iter().collect(),
            manage_gitignore: true,
            custom_rules: vec![CustomRule {
                name: "House note".into(),
                content: "Keep it tidy.".into(),
            }],
            ..Default::default()
        }
    }

    type Configure = fn(&mut Project);

    /// Every mode the check must follow, with the setting that selects it.
    fn modes() -> Vec<(&'static str, Configure)> {
        vec![
            ("inline", |_| {}),
            ("dot-claude", |p| {
                p.agent_options
                    .entry("claude".into())
                    .or_default()
                    .claude_rules_in_dot_claude = true;
            }),
            ("cursor-shared", |p| {
                p.agent_options
                    .entry("cursor".into())
                    .or_default()
                    .cursor_rules_in_dot_cursor = true;
            }),
            ("cursor-only", |p| {
                p.agents = vec!["claude".into(), "cursor".into()];
                p.agent_options
                    .entry("cursor".into())
                    .or_default()
                    .cursor_rules_in_dot_cursor = true;
            }),
            ("index", |p| p.instructions_index_mode = true),
            ("rules-folder", |p| p.rules_folder = Some(true)),
            ("rules-folder-dot-claude", |p| {
                p.rules_folder = Some(true);
                p.agent_options
                    .entry("claude".into())
                    .or_default()
                    .claude_rules_in_dot_claude = true;
            }),
            ("rules-folder-silent", |p| {
                p.rules_folder = Some(true);
                p.instruction_mode = "per-agent".into();
                p.mode = ProjectMode::Silent;
            }),
            ("per-agent", |p| p.instruction_mode = "per-agent".into()),
            ("silent", |p| p.mode = ProjectMode::Silent),
            ("claude-imports-agents-md", |p| {
                p.agent_options
                    .entry("claude".into())
                    .or_default()
                    .claude_md_imports_agents_md = true;
            }),
            ("claude-imports-agents-md-per-agent", |p| {
                p.instruction_mode = "per-agent".into();
                p.agent_options
                    .entry("claude".into())
                    .or_default()
                    .claude_md_imports_agents_md = true;
            }),
        ]
    }

    /// Modes that keep each rule in its own managed file.  Inline modes keep
    /// the rule text in the instruction file and are not covered by the
    /// emptied-rule test, because the old text is not known once the rule is empty.
    const FILE_MODES: &[&str] = &[
        "dot-claude",
        "cursor-shared",
        "cursor-only",
        "index",
        "rules-folder",
        "rules-folder-dot-claude",
    ];

    /// Runs `body` on a fresh project folder and library, configured by `configure`.
    fn in_project(configure: Configure, body: impl FnOnce(&Project)) {
        let home = tempfile::tempdir().unwrap();
        let dir = tempfile::tempdir().unwrap();
        crate::core::with_test_home(home.path().to_path_buf(), || {
            let mut project = project_in(dir.path());
            configure(&mut project);
            let data = serde_json::to_string_pretty(&project).expect("serialise");
            crate::core::save_project(&project.name, &data).expect("save project");
            body(&project);
        });
    }

    #[test]
    fn every_mode_round_trips_the_rule() {
        for (label, configure) in modes() {
            in_project(configure, |project| {
                crate::core::save_rule(RULE, "Team style", "Use short names.").expect("save rule");
                crate::sync::sync_project(project).expect("sync");
                assert!(
                    project_rule_current(project, RULE),
                    "{label}: current after sync"
                );

                crate::core::save_rule(RULE, "Team style", "Use long names.").expect("edit rule");
                assert!(
                    !project_rule_current(project, RULE),
                    "{label}: stale after a rule edit"
                );

                crate::sync::sync_project(project).expect("resync");
                assert!(
                    project_rule_current(project, RULE),
                    "{label}: current after resync"
                );
            });
        }
    }

    #[test]
    fn a_stale_copy_of_another_rule_does_not_mark_this_rule_stale() {
        for (label, configure) in modes() {
            in_project(configure, |project| {
                crate::core::save_rule(RULE, "Team style", "Use short names.").expect("save rule");
                crate::core::save_rule(OTHER, "Other style", "Use plain words.")
                    .expect("save other");
                crate::sync::sync_project(project).expect("sync");
                assert!(
                    project_rule_current(project, RULE),
                    "{label}: {} current after sync",
                    RULE
                );
                assert!(
                    project_rule_current(project, OTHER),
                    "{label}: {} current after sync",
                    OTHER
                );

                crate::core::save_rule(OTHER, "Other style", "Use simple words.")
                    .expect("edit other");
                assert!(
                    project_rule_current(project, RULE),
                    "{label}: editing {} must not stale {}",
                    OTHER,
                    RULE
                );
                assert!(
                    !project_rule_current(project, OTHER),
                    "{label}: {} stale after its edit",
                    OTHER
                );

                crate::sync::sync_project(project).expect("resync");
                assert!(
                    project_rule_current(project, OTHER),
                    "{label}: {} current after resync",
                    OTHER
                );
            });
        }
    }

    #[test]
    fn an_emptied_rule_loses_its_file_on_sync() {
        for (label, configure) in modes().into_iter().filter(|(l, _)| FILE_MODES.contains(l)) {
            in_project(configure, |project| {
                crate::core::save_rule(RULE, "Team style", "Use short names.").expect("save rule");
                crate::sync::sync_project(project).expect("sync");
                assert!(
                    project_rule_current(project, RULE),
                    "{label}: current after sync"
                );

                crate::core::save_rule(RULE, "Team style", "").expect("empty rule");
                assert!(
                    !project_rule_current(project, RULE),
                    "{label}: stale while the emptied rule's file remains"
                );

                crate::sync::sync_project(project).expect("resync");
                assert!(
                    project_rule_current(project, RULE),
                    "{label}: current after resync"
                );
            });
        }
    }

    #[test]
    fn rule_names_include_implicit_rules() {
        let dir = tempfile::tempdir().unwrap();
        let names = project_rule_names(&project_in(dir.path()));
        assert!(names.iter().any(|n| n == RULE));
        assert!(names.iter().any(|n| n == core::MANDATORY_RULE));
        assert!(names.iter().any(|n| n == core::GITIGNORE_RULE));
    }

    #[test]
    fn missing_folder_is_not_current() {
        let dir = tempfile::tempdir().unwrap();
        let project = project_in(&dir.path().join("gone"));
        assert!(!project_rule_current(&project, RULE));
    }

    #[test]
    fn rules_folder_left_behind_is_stale_until_sync() {
        let home = tempfile::tempdir().unwrap();
        let dir = tempfile::tempdir().unwrap();
        crate::core::with_test_home(home.path().to_path_buf(), || {
            crate::core::save_rule(RULE, "Team style", "Use short names.").expect("save rule");
            let mut project = project_in(dir.path());
            project.rules_folder = Some(true);
            crate::sync::sync_project(&project).expect("sync on");
            assert!(project_rule_current(&project, RULE));

            // Turning the mode off leaves the folder and the block until
            // the next sync, and the check says so.
            project.rules_folder = Some(false);
            assert!(
                !project_rule_current(&project, RULE),
                "stale after switching off"
            );
            crate::sync::sync_project(&project).expect("sync off");
            assert!(project_rule_current(&project, RULE), "current after sync");
            assert!(!dir.path().join(".automatic/rules").exists());
        });
    }
}
