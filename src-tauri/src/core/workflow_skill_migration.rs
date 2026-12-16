use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use super::project_profiles::PROJECT_RULES_KEY;
use super::*;

// ── Workflow rule → skill migration ──────────────────────────────────────────
//
// Library 0.3.0 ships the sub-agent workflow as the `automatic-subagent-workflow`
// skill, and the `automatic-process` rule now points agents at that skill.
// The `automatic-workflow` rule still ships, but a later library release
// retires it. This one-shot startup migration moves users from the rule to
// the skill: saved profiles first, then each project's own entries. The
// project half and the re-sync run in `commands::projects`, which owns the
// project sweeps.
//
// A marker file records that it ran, so a user who attaches the rule again
// afterwards keeps it. The rule file in `~/.automatic/rules/` is left alone,
// because the library still ships it.

/// The rule the migration removes.
pub const WORKFLOW_RULE: &str = "automatic-workflow";
/// The skill that replaces it.
pub const WORKFLOW_SKILL: &str = "automatic-subagent-workflow";
const WORKFLOW_SKILL_MARKER: &str = "workflow_skill_migrated";
const WORKFLOW_SKILL_LOCK: &str = ".workflow-skill-migration.lock";
/// A lock older than this is left over from a process that died mid-run.
/// Generous, because the migration may sync every project it changes.
const WORKFLOW_SKILL_LOCK_STALE_AFTER: Duration = Duration::from_secs(600);

fn workflow_skill_marker_path() -> Result<PathBuf, String> {
    Ok(get_automatic_dir()?.join(WORKFLOW_SKILL_MARKER))
}

/// Whether the workflow migration has already run on this machine.
pub fn workflow_skill_migration_done() -> Result<bool, String> {
    Ok(workflow_skill_marker_path()?.exists())
}

/// Record that the workflow migration ran, so later starts skip it. A marker
/// another process wrote first counts as success.
pub fn record_workflow_skill_migration() -> Result<(), String> {
    let marker = workflow_skill_marker_path()?;
    match fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&marker)
    {
        Ok(_) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Ok(()),
        Err(e) => Err(format!("Could not write {}: {}", marker.display(), e)),
    }
}

/// Take the migration lock, or return `None` while another process holds
/// it. The GUI and every `mcp-serve` process run startup housekeeping, so
/// only the holder migrates. Dropping the lock removes its file.
pub(crate) fn lock_workflow_skill_migration() -> Result<Option<KeysLock>, String> {
    let dir = get_automatic_dir()?;
    fs::create_dir_all(&dir)
        .map_err(|e| format!("Failed to create {}: {}", dir.display(), e))?;
    try_acquire_lock(
        &dir.join(WORKFLOW_SKILL_LOCK),
        SystemTime::now(),
        WORKFLOW_SKILL_LOCK_STALE_AFTER,
    )
}

/// Whether the workflow skill is in the installed library. Without it, the
/// migration would leave projects pointing at a skill that does not exist.
pub fn workflow_skill_installed() -> Result<bool, String> {
    Ok(get_library_skills_dir()?
        .join(WORKFLOW_SKILL)
        .join("SKILL.md")
        .is_file())
}

/// Every readable saved profile, by name. An unreadable one is logged and
/// left out, as in [`swap_workflow_rule_in_profiles`].
pub fn saved_profiles_by_name() -> Result<BTreeMap<String, ProjectProfile>, String> {
    let mut profiles = BTreeMap::new();
    for name in list_project_profiles()? {
        match read_project_profile_parsed(&name) {
            Ok(profile) => {
                profiles.insert(name, profile);
            }
            Err(e) => eprintln!(
                "[automatic] workflow skill migration skipped profile '{}': {}",
                name, e
            ),
        }
    }
    Ok(profiles)
}

/// Whether an attached profile and the project's record of it disagree
/// about the workflow rule or skill: the record holds the rule the profile
/// no longer lists, or the profile lists the skill the record lacks. Such a
/// project needs the profile reconcile.
///
/// Decided from saved state, not from which profiles this run changed, so a
/// run that follows a partial one still finishes the job.
pub fn needs_workflow_reconcile(
    project: &Project,
    profiles: &BTreeMap<String, ProjectProfile>,
) -> bool {
    project.profiles.iter().any(|name| {
        let Some(profile) = profiles.get(name) else {
            return false;
        };
        let record = project.profile_contributions.get(name);
        let recorded_rules = record.map_or(&[][..], |c| c.rules.as_slice());
        let recorded_skills = record.map_or(&[][..], |c| c.skills.as_slice());
        let stale_rule = recorded_rules.iter().any(|r| r == WORKFLOW_RULE)
            && !profile.rules.iter().any(|r| r == WORKFLOW_RULE);
        let missing_skill = profile.skills.iter().any(|s| s == WORKFLOW_SKILL)
            && !recorded_skills.iter().any(|s| s == WORKFLOW_SKILL);
        stale_rule || missing_skill
    })
}

/// Replace the workflow rule with the workflow skill in `profile`. Returns
/// `true` when the profile listed the rule.
fn swap_workflow_rule_in_profile(profile: &mut ProjectProfile) -> bool {
    if !profile.rules.iter().any(|r| r == WORKFLOW_RULE) {
        return false;
    }
    profile.rules.retain(|r| r != WORKFLOW_RULE);
    if !profile.skills.iter().any(|s| s == WORKFLOW_SKILL) {
        profile.skills.push(WORKFLOW_SKILL.to_string());
    }
    true
}

/// Replace the workflow rule with the workflow skill in every saved profile
/// that lists the rule. Returns the names of the profiles that changed; the
/// caller reconciles and re-syncs the projects that attach them.
///
/// A profile file that cannot be read is logged and skipped: a retry would
/// fail the same way. A failed save is an error, so the caller does not mark
/// the migration done and the next start tries again.
pub fn swap_workflow_rule_in_profiles() -> Result<Vec<String>, String> {
    let _writes = hold_library_writes();
    let mut changed = Vec::new();
    for name in list_project_profiles()? {
        let mut profile = match read_project_profile_parsed(&name) {
            Ok(profile) => profile,
            Err(e) => {
                eprintln!(
                    "[automatic] workflow skill migration skipped profile '{}': {}",
                    name, e
                );
                continue;
            }
        };
        if !swap_workflow_rule_in_profile(&mut profile) {
            continue;
        }
        let data = serde_json::to_string_pretty(&profile)
            .map_err(|e| format!("Could not serialise profile '{}': {}", name, e))?;
        save_project_profile(&name, &data)
            .map_err(|e| format!("Could not save profile '{}': {}", name, e))?;
        changed.push(name);
    }
    Ok(changed)
}

/// Replace the project's own workflow rule entries with the workflow skill.
/// Removes the rule from every `file_rules` key and adds the skill to
/// `skills` when it is absent. Returns `true` when anything changed.
///
/// An entry in `file_rules["_project"]` that an attached profile still
/// records belongs to that profile, so it is left for the profile reconcile.
/// Run this after that reconcile: a migrated profile no longer records the
/// rule, so its entry is released there, not here.
pub fn swap_own_workflow_rule(project: &mut Project) -> bool {
    let profile_owned = project
        .profile_contributions
        .values()
        .any(|c| c.rules.iter().any(|r| r == WORKFLOW_RULE));

    let mut removed = false;
    for (key, rules) in project.file_rules.iter_mut() {
        if key == PROJECT_RULES_KEY && profile_owned {
            continue;
        }
        let before = rules.len();
        rules.retain(|r| r != WORKFLOW_RULE);
        removed |= rules.len() != before;
    }
    if !removed {
        return false;
    }

    // Keep `file_rules` tidy, as the profile reconcile and the Rules tab do.
    if project
        .file_rules
        .get(PROJECT_RULES_KEY)
        .is_some_and(|rules| rules.is_empty())
    {
        project.file_rules.remove(PROJECT_RULES_KEY);
    }
    if !project.skills.iter().any(|s| s == WORKFLOW_SKILL) {
        project.skills.push(WORKFLOW_SKILL.to_string());
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::paths::with_test_home;

    fn project_with_rules(key: &str, rules: &[&str]) -> Project {
        let mut project = Project::default();
        project.file_rules.insert(
            key.to_string(),
            rules.iter().map(|r| r.to_string()).collect(),
        );
        project
    }

    #[test]
    fn own_rule_is_removed_from_every_key_and_the_skill_added_once() {
        let mut project = project_with_rules("_project", &["automatic-code", WORKFLOW_RULE]);
        project
            .file_rules
            .insert("CLAUDE.md".to_string(), vec![WORKFLOW_RULE.to_string()]);

        assert!(swap_own_workflow_rule(&mut project));
        assert_eq!(project.file_rules["_project"], vec!["automatic-code"]);
        assert!(project.file_rules["CLAUDE.md"].is_empty());
        assert_eq!(project.skills, vec![WORKFLOW_SKILL]);

        assert!(!swap_own_workflow_rule(&mut project), "second run is a no-op");
        assert_eq!(project.skills, vec![WORKFLOW_SKILL]);
    }

    #[test]
    fn a_project_that_has_the_skill_gets_no_duplicate() {
        let mut project = project_with_rules("_project", &[WORKFLOW_RULE]);
        project.skills = vec![WORKFLOW_SKILL.to_string()];

        assert!(swap_own_workflow_rule(&mut project));
        assert_eq!(project.skills, vec![WORKFLOW_SKILL]);
        assert!(
            !project.file_rules.contains_key("_project"),
            "an emptied _project key is dropped"
        );
    }

    #[test]
    fn a_profile_entry_is_left_for_the_profile_reconcile() {
        let mut project = project_with_rules("_project", &[WORKFLOW_RULE]);
        project.profile_contributions.insert(
            "baseline".to_string(),
            ProfileContribution {
                rules: vec![WORKFLOW_RULE.to_string()],
                ..Default::default()
            },
        );

        assert!(!swap_own_workflow_rule(&mut project));
        assert_eq!(project.file_rules["_project"], vec![WORKFLOW_RULE]);
        assert!(project.skills.is_empty());
    }

    fn profile_map(profile: ProjectProfile) -> BTreeMap<String, ProjectProfile> {
        BTreeMap::from([(profile.name.clone(), profile)])
    }

    #[test]
    fn reconcile_is_needed_while_the_record_and_profile_disagree() {
        let migrated = profile_map(ProjectProfile {
            name: "baseline".to_string(),
            skills: vec![WORKFLOW_SKILL.to_string()],
            ..Default::default()
        });
        let mut project = Project {
            profiles: vec!["baseline".to_string()],
            ..Default::default()
        };
        project.profile_contributions.insert(
            "baseline".to_string(),
            ProfileContribution {
                rules: vec![WORKFLOW_RULE.to_string()],
                ..Default::default()
            },
        );
        assert!(needs_workflow_reconcile(&project, &migrated), "stale rule record");

        project.profile_contributions.insert(
            "baseline".to_string(),
            ProfileContribution {
                skills: vec![WORKFLOW_SKILL.to_string()],
                ..Default::default()
            },
        );
        assert!(!needs_workflow_reconcile(&project, &migrated), "in step");

        project.profile_contributions.clear();
        assert!(needs_workflow_reconcile(&project, &migrated), "skill not recorded");

        project.profiles.clear();
        assert!(!needs_workflow_reconcile(&project, &migrated), "not attached");
    }

    #[test]
    fn profiles_swap_the_rule_for_the_skill_and_others_are_untouched() {
        let temp = tempfile::tempdir().expect("tempdir");
        with_test_home(temp.path().to_path_buf(), || {
            let listed = ProjectProfile {
                name: "listed".to_string(),
                rules: vec!["automatic-code".to_string(), WORKFLOW_RULE.to_string()],
                skills: vec![WORKFLOW_SKILL.to_string()],
                ..Default::default()
            };
            let other = ProjectProfile {
                name: "other".to_string(),
                rules: vec!["automatic-code".to_string()],
                ..Default::default()
            };
            for profile in [&listed, &other] {
                let data = serde_json::to_string(profile).expect("json");
                save_project_profile(&profile.name, &data).expect("save");
            }

            assert_eq!(swap_workflow_rule_in_profiles().expect("swap"), vec!["listed"]);
            let read = read_project_profile_parsed("listed").expect("read");
            assert_eq!(read.rules, vec!["automatic-code"]);
            assert_eq!(read.skills, vec![WORKFLOW_SKILL], "no duplicate skill");
            let untouched = read_project_profile_parsed("other").expect("read");
            assert_eq!(untouched.rules, vec!["automatic-code"]);
            assert!(untouched.skills.is_empty());

            assert!(swap_workflow_rule_in_profiles().expect("again").is_empty());
        });
    }

    #[test]
    fn the_marker_records_the_run() {
        let temp = tempfile::tempdir().expect("tempdir");
        with_test_home(temp.path().to_path_buf(), || {
            fs::create_dir_all(get_automatic_dir().expect("dir")).expect("mkdir");
            assert!(!workflow_skill_migration_done().expect("check"));
            record_workflow_skill_migration().expect("record");
            assert!(workflow_skill_migration_done().expect("check"));
            record_workflow_skill_migration().expect("an existing marker is fine");
        });
    }
}
