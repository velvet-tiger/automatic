//! Repairs for a skill a project names that the library no longer has. The
//! problems check reports them, see `sync::check_project_problems`.

use crate::activity::{self, ActivityEvent};
use crate::core;

use super::project_sweeps::{ensure_not_being_deleted, hold_library_writes};
use super::projects::{ensure_writable, sync_configured_project};
use super::skills::queue_skill_sweep;

/// Put a missing skill back in the library from the project's own copy, and
/// sync the projects that name it. `name` is the project's identifier.
///
/// Allowed for a read-only or archived project, whose folder is only read.
/// See [`core::restore_missing_skill`] for what is refused. An error after
/// the restore says that the skill is back.
#[tauri::command(async)]
pub fn restore_missing_skill(name: &str, skill_name: &str) -> Result<(), String> {
    ensure_not_being_deleted(&format!("skill:{skill_name}"), skill_name)?;
    let writes = hold_library_writes();
    let ident = core::canonical_project_ident(name)?;
    let mut project = read_project(&ident)?;
    core::restore_missing_skill(&project, skill_name)?;
    activity::log(
        &ident,
        ActivityEvent::SkillAdded,
        "Skill restored to the library",
        skill_name,
    );
    // Synced here as well as in the sweep, so a failure reaches the user.
    let synced = match ensure_writable(&ident) {
        Ok(()) => sync_configured_project(&mut project),
        Err(_) => Ok(()),
    };
    drop(writes);
    // Other projects may name the skill too.
    queue_skill_sweep(skill_name);
    synced.map_err(|e| {
        format!("Skill '{skill_name}' is back in the library, but the project could not be synced: {e}")
    })
}

/// Take a missing skill out of the project's list, and sync the project.
/// The sync deletes the project's own copy. An archived project is saved but
/// not synced. Refused when the project is read-only, when the skill is not
/// missing, or when a profile or integration would put the name back.
#[tauri::command(async)]
pub fn remove_missing_skill(name: &str, skill_name: &str) -> Result<(), String> {
    let _writes = hold_library_writes();
    ensure_writable(name)?;
    let ident = core::canonical_project_ident(name)?;
    let mut project = read_project(&ident)?;
    core::ensure_missing(&project, skill_name)?;
    ensure_not_provided(&project, skill_name)?;

    project.skills.retain(|skill| skill != skill_name);
    project.updated_at = chrono::Utc::now().to_rfc3339();
    let data = serde_json::to_string_pretty(&project).map_err(|e| e.to_string())?;
    core::save_project(&ident, &data)?;
    activity::log(
        &ident,
        ActivityEvent::SkillRemoved,
        "Missing skill removed from project",
        skill_name,
    );
    sync_configured_project(&mut project).map_err(|e| {
        format!("Skill '{skill_name}' was removed from the project, but the project could not be synced: {e}")
    })
}

fn read_project(ident: &str) -> Result<core::Project, String> {
    serde_json::from_str(&core::read_project(ident)?)
        .map_err(|e| format!("Invalid project data: {}", e))
}

/// Refuse a skill that a profile or an integration provides: the next
/// reconcile would put it back.
fn ensure_not_provided(project: &core::Project, skill_name: &str) -> Result<(), String> {
    let quoted = |names: Vec<String>| {
        names.iter().map(|name| format!("'{name}'")).collect::<Vec<_>>().join(", ")
    };
    let profiles = core::profiles_providing_skill(project, skill_name);
    if !profiles.is_empty() {
        return Err(format!(
            "Skill '{skill_name}' comes from the profile {}. Remove it from the profile instead.",
            quoted(profiles)
        ));
    }
    let integrations: Vec<String> = project
        .integration_contributions
        .iter()
        .filter(|(_, provided)| provided.skills.iter().any(|skill| skill == skill_name))
        .map(|(id, _)| id.clone())
        .collect();
    if !integrations.is_empty() {
        return Err(format!(
            "Skill '{skill_name}' comes from the integration {}. Detach the integration instead.",
            quoted(integrations)
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::projects::propagation_tests::{make_project, read_back, with_temp_home};
    use crate::sync::{check_project_problems, ProjectProblemKind};
    use std::fs;
    use std::path::Path;

    fn write_copy(dir: &Path) {
        let copy = dir.join(".agents/skills/lost");
        fs::create_dir_all(copy.join("references")).expect("mkdir");
        fs::write(copy.join("SKILL.md"), "# Lost\n").expect("write");
        fs::write(copy.join("references/a.md"), "# More\n").expect("write");
    }

    fn provide_from_profile(project: &mut core::Project) {
        let provided = core::ProfileContribution {
            skills: vec!["lost".to_string()],
            ..Default::default()
        };
        project.profile_contributions.insert("team".to_string(), provided);
        project.profiles = vec!["team".to_string()];
    }

    fn save_team_profile() {
        let profile = core::ProjectProfile {
            name: "team".to_string(),
            skills: vec!["lost".to_string()],
            ..Default::default()
        };
        core::save_project_profile("team", &serde_json::to_string(&profile).unwrap())
            .expect("save profile");
    }

    #[test]
    fn the_problems_check_reports_missing_skills_with_their_repairs() {
        with_temp_home(|_| {
            core::save_skill("present", "# Present\n").expect("save");
            save_team_profile();
            let (_keep, dir) = make_project("app", |p| {
                p.skills = ["present", "lost", "gone", "mine"].map(String::from).to_vec();
                p.custom_skills = Some(vec![core::CustomSkill {
                    name: "mine".to_string(),
                    content: "# Mine\n".to_string(),
                }]);
                provide_from_profile(p);
            });
            write_copy(&dir);

            let report = check_project_problems(&read_back("app")).expect("check");
            let problems: Vec<_> = report
                .problems
                .iter()
                .filter(|p| p.kind == ProjectProblemKind::MissingSkills)
                .collect();
            assert_eq!(problems.len(), 1);
            let found: Vec<_> = problems[0]
                .missing_skills
                .iter()
                .map(|s| (s.name.as_str(), s.has_copy, s.profiles.clone()))
                .collect();
            assert_eq!(
                found,
                [("lost", true, vec!["team".to_string()]), ("gone", false, vec![])]
            );
        });
    }

    #[test]
    fn restore_brings_the_skill_back_and_clears_the_problem() {
        with_temp_home(|_| {
            let (_keep, dir) = make_project("app", |p| p.skills = vec!["lost".to_string()]);
            write_copy(&dir);
            restore_missing_skill("app", "lost").expect("restore");

            assert_eq!(core::read_skill_raw("lost").unwrap(), "# Lost\n");
            assert!(dir.join(".agents/skills/lost/references/a.md").is_file());
            assert!(dir.join(".claude/skills/lost").exists(), "the project was synced");
            let report = check_project_problems(&read_back("app")).expect("check");
            assert!(report.problems.iter().all(|p| p.kind != ProjectProblemKind::MissingSkills));
        });
    }

    #[test]
    fn restore_from_a_read_only_project_leaves_its_folder_alone() {
        with_temp_home(|_| {
            let (_keep, dir) = make_project("app", |p| p.skills = vec!["lost".to_string()]);
            write_copy(&dir);
            core::set_project_read_only("app", true).expect("read only");
            restore_missing_skill("app", "lost").expect("restore");
            assert_eq!(core::read_skill_raw("lost").unwrap(), "# Lost\n");
            assert!(!dir.join(".claude").exists(), "a read-only project is not synced");
        });
    }

    #[test]
    fn remove_takes_the_name_out_and_syncs() {
        with_temp_home(|_| {
            let (_keep, dir) = make_project("app", |p| {
                p.skills = vec!["lost".to_string(), "gone".to_string()];
            });
            write_copy(&dir);
            remove_missing_skill("app", "lost").expect("remove");
            assert_eq!(read_back("app").skills, ["gone"]);
            // The confirmation in the project editor says so.
            assert!(!dir.join(".agents/skills/lost").exists(), "the sync deletes the copy");
        });
    }

    #[test]
    fn remove_is_refused_when_it_would_not_last_or_may_not_write() {
        with_temp_home(|_| {
            core::save_skill("present", "# Present\n").expect("save");
            save_team_profile();
            let (_a, _) = make_project("provided", |p| {
                p.skills = vec!["lost".to_string(), "present".to_string()];
                provide_from_profile(p);
            });
            let error = remove_missing_skill("provided", "lost").unwrap_err();
            assert!(error.contains("profile 'team'"), "{error}");
            let error = remove_missing_skill("provided", "present").unwrap_err();
            assert!(error.contains("is not missing"), "{error}");
            let error = remove_missing_skill("provided", "unused").unwrap_err();
            assert!(error.contains("does not use"), "{error}");
            assert_eq!(read_back("provided").skills, ["lost", "present"]);

            let (_b, _) = make_project("locked", |p| p.skills = vec!["lost".to_string()]);
            core::set_project_read_only("locked", true).expect("read only");
            remove_missing_skill("locked", "lost").expect_err("read-only");
            assert_eq!(read_back("locked").skills, ["lost"]);
        });
    }
}
