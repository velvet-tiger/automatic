//! Repairs for a skill a project names that the library no longer has. The
//! problems check reports them, see `sync::check_project_problems`.

use serde::Serialize;

use crate::activity::{self, ActivityEvent};
use crate::core;

use super::project_sweeps::{ensure_not_being_deleted, hold_library_writes};
use super::projects::{
    ensure_writable, sync_configured_project, with_each_project_mut,
};
use super::skills::queue_skill_sweep;

/// What [`restore_missing_skill`] did.
#[derive(Debug, Serialize, PartialEq, Eq)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum SkillRestore {
    /// The skill is back in the library. `sync_error` says why this project
    /// could not be synced afterwards, if it could not.
    Restored { sync_error: Option<String> },
    /// Nothing changed. The restore would replace different content for the
    /// skill in other `projects`, or in this project's own agent folders,
    /// given in `own_folders` by path. Call again with the keys and paths to
    /// go on.
    NeedsConfirmation {
        projects: Vec<AffectedProject>,
        own_folders: Vec<String>,
    },
}

/// A project whose own content for a skill a restore would replace.
#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct AffectedProject {
    /// Its unique identifier. Names can repeat.
    pub key: String,
    pub name: String,
}

/// What [`remove_missing_skill`] did: the name is out of the project's list.
/// `sync_error` says why the project could not be synced, if it could not.
#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct SkillRemoval {
    pub sync_error: Option<String>,
}

/// Put a missing skill back in the library from the project's own copy, and
/// sync the projects that name it. `name` is the project's identifier.
///
/// That sync replaces the copies other projects hold, and those in this
/// project's own agent folders, such as `.claude/skills/<name>`. When one
/// differs and is not in `acknowledged` (project keys) or
/// `acknowledged_folders` (paths), nothing changes and the reply names every
/// such copy, see [`SkillRestore::NeedsConfirmation`].
///
/// Allowed for a read-only or archived project, whose folder is only read.
/// See [`core::stage_missing_skill`] for what is refused. An error means that
/// nothing was restored.
#[tauri::command(async)]
pub fn restore_missing_skill(
    name: &str,
    skill_name: &str,
    acknowledged: Vec<String>,
    acknowledged_folders: Vec<String>,
) -> Result<SkillRestore, String> {
    ensure_not_being_deleted(&format!("skill:{skill_name}"), skill_name)?;
    let writes = hold_library_writes();
    let ident = core::canonical_project_ident(name)?;
    let mut project = read_project(&ident)?;
    let staged = core::stage_missing_skill(&project, skill_name)?;
    let projects = projects_with_other_content(&ident, skill_name, &staged);
    let writable = ensure_writable(&ident).is_ok();
    let own_folders: Vec<String> = if writable {
        staged.replaced_agent_folders(&project).iter().map(|f| f.display().to_string()).collect()
    } else {
        Vec::new()
    };
    if projects.iter().any(|other| !acknowledged.contains(&other.key))
        || own_folders.iter().any(|folder| !acknowledged_folders.contains(folder))
    {
        return Ok(SkillRestore::NeedsConfirmation { projects, own_folders });
    }
    staged.publish()?;
    activity::log(
        &ident,
        ActivityEvent::SkillAdded,
        "Skill restored to the library",
        skill_name,
    );
    // Synced here as well as in the sweep, so a failure reaches the user.
    let synced = if writable { sync_configured_project(&mut project) } else { Ok(()) };
    drop(writes);
    // Other projects may name the skill too.
    queue_skill_sweep(skill_name);
    Ok(SkillRestore::Restored { sync_error: synced.err() })
}

/// The projects other than `ident` that name the skill, that the sweep after
/// a restore writes to, and whose content for it differs from `staged`.
fn projects_with_other_content(
    ident: &str,
    skill_name: &str,
    staged: &core::StagedSkill,
) -> Vec<AffectedProject> {
    let mut affected = Vec::new();
    with_each_project_mut(|key, project| {
        if key != ident
            && project.skills.iter().any(|skill| skill == skill_name)
            && staged.replaces_other_content(project)
        {
            affected.push(AffectedProject { key: key.to_string(), name: project.name.clone() });
        }
    });
    affected
}

/// Take a missing skill out of the project's list, and sync the project.
/// The sync deletes the project's own copy. An archived project is saved but
/// not synced. Refused when the project is read-only, when the skill is not
/// missing, or when a profile or integration would put the name back. An
/// error means that the project's list did not change.
#[tauri::command(async)]
pub fn remove_missing_skill(name: &str, skill_name: &str) -> Result<SkillRemoval, String> {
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
    Ok(SkillRemoval { sync_error: sync_configured_project(&mut project).err() })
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
    let integrations = core::integrations_providing_skill(project, skill_name);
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

    /// Restore as the first click does, with nothing acknowledged.
    fn restore(name: &str) -> Result<SkillRestore, String> {
        restore_missing_skill(name, "lost", Vec::new(), Vec::new())
    }

    const RESTORED: SkillRestore = SkillRestore::Restored { sync_error: None };

    fn missing_in_report(name: &str) -> Vec<crate::sync::MissingSkill> {
        check_project_problems(&read_back(name))
            .expect("check")
            .problems
            .into_iter()
            .flat_map(|problem| problem.missing_skills)
            .collect()
    }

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
            assert_eq!(restore("app"), Ok(RESTORED));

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
            assert_eq!(restore("app"), Ok(RESTORED));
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

    #[test]
    fn a_skill_an_integration_provides_is_reported_and_not_removed() {
        with_temp_home(|_| {
            let (_keep, _) = make_project("app", |p| {
                p.skills = vec!["lost".to_string()];
                let provided = core::ProfileContribution {
                    skills: vec!["lost".to_string()],
                    ..Default::default()
                };
                p.integration_contributions.insert("tracker".to_string(), provided);
            });
            assert_eq!(missing_in_report("app")[0].integrations, ["tracker"]);
            let error = remove_missing_skill("app", "lost").unwrap_err();
            assert!(error.contains("integration 'tracker'"), "{error}");
            assert_eq!(read_back("app").skills, ["lost"]);
        });
    }

    #[test]
    fn the_report_says_when_a_removal_deletes_a_copy_that_cannot_be_restored() {
        with_temp_home(|_| {
            let (_keep, dir) = make_project("app", |p| p.skills = vec!["lost".to_string()]);
            let only_copy = dir.join(".claude/skills/lost");
            fs::create_dir_all(&only_copy).expect("mkdir");
            fs::write(only_copy.join("SKILL.md"), "# Lost\n").expect("write");
            let missing = missing_in_report("app");
            assert!(!missing[0].has_copy);
            assert!(missing[0].removal_deletes);

            assert_eq!(remove_missing_skill("app", "lost"), Ok(SkillRemoval { sync_error: None }));
            assert!(!only_copy.exists(), "the sync deletes what the report warns about");
        });
    }

    #[test]
    fn the_report_says_when_a_library_folder_is_in_the_way() {
        with_temp_home(|_| {
            let (_keep, dir) = make_project("app", |p| p.skills = vec!["lost".to_string()]);
            write_copy(&dir);
            assert_eq!(missing_in_report("app")[0].restore_blocked, None);
            let taken = core::get_library_skills_dir().expect("dir").join("lost");
            fs::create_dir_all(&taken).expect("mkdir");
            let missing = missing_in_report("app");
            let blocked = missing[0].restore_blocked.as_deref().expect("blocked");
            assert!(blocked.contains("is in the way"), "{blocked}");
            let error = restore("app").unwrap_err();
            assert!(error.contains(blocked), "{error}");
        });
    }

    #[test]
    fn missing_skills_are_reported_for_a_project_with_no_agents() {
        with_temp_home(|_| {
            let (_keep, _) = make_project("app", |p| {
                p.skills = vec!["lost".to_string()];
                p.agents.clear();
            });
            assert_eq!(missing_in_report("app").len(), 1);
        });
    }

    #[test]
    fn restore_asks_before_it_replaces_other_content_in_other_projects() {
        with_temp_home(|_| {
            let project = |name: &str, text: Option<&str>| {
                let (keep, dir) = make_project(name, |p| p.skills = vec!["lost".to_string()]);
                write_copy(&dir);
                if let Some(text) = text {
                    fs::write(dir.join(".agents/skills/lost/SKILL.md"), text).expect("write");
                }
                (keep, dir, read_back(name).local_key)
            };
            let (_a, ..) = project("app", None);
            let (_b, ..) = project("same", None);
            let (_c, first, first_key) = project("first", Some("# First\n"));
            let (_d, second, second_key) = project("second", None);
            let (_e, locked, _) = project("locked", Some("# Locked\n"));
            core::set_project_read_only("locked", true).expect("read only");
            let (_f, archived, _) = project("archived", Some("# Archived\n"));
            core::set_project_archived("archived", true).expect("archive");
            let text = |dir: &Path| {
                fs::read_to_string(dir.join(".agents/skills/lost/SKILL.md")).expect("read")
            };
            let affected = |key: &str, name: &str| AffectedProject {
                key: key.to_string(),
                name: name.to_string(),
            };

            assert_eq!(
                restore("app"),
                Ok(SkillRestore::NeedsConfirmation {
                    projects: vec![affected(&first_key, "first")],
                    own_folders: Vec::new(),
                })
            );
            assert_eq!(core::read_skill_raw("lost").unwrap(), "", "nothing changed");
            assert_eq!(text(&first), "# First\n");
            let library = core::get_library_skills_dir().expect("dir");
            assert_eq!(fs::read_dir(library).expect("read").count(), 0, "no staging folder is left");

            // Another project differs by the time the user confirms.
            fs::write(second.join(".agents/skills/lost/SKILL.md"), "# Second\n").expect("write");
            let again =
                restore_missing_skill("app", "lost", vec![first_key.clone()], Vec::new()).unwrap();
            let SkillRestore::NeedsConfirmation { projects, .. } = again else {
                panic!("must ask again: {again:?}");
            };
            assert_eq!(projects.len(), 2);
            assert!(projects.contains(&affected(&second_key, "second")));
            assert_eq!(text(&second), "# Second\n");

            assert_eq!(
                restore_missing_skill("app", "lost", vec![first_key, second_key], Vec::new()),
                Ok(RESTORED)
            );
            assert_eq!((text(&first), text(&second)), ("# Lost\n".into(), "# Lost\n".into()));
            assert_eq!(text(&locked), "# Locked\n");
            assert_eq!(text(&archived), "# Archived\n");
        });
    }

    #[test]
    fn restore_asks_before_it_replaces_this_projects_own_agent_copy() {
        with_temp_home(|_| {
            let (_keep, dir) = make_project("app", |p| p.skills = vec!["lost".to_string()]);
            write_copy(&dir);
            let own = dir.join(".claude/skills/lost");
            fs::create_dir_all(&own).expect("mkdir");
            fs::write(own.join("SKILL.md"), "# Edited\n").expect("write");
            fs::write(own.join("extra.md"), "mine").expect("write");
            let folder = own.display().to_string();

            assert_eq!(
                restore("app"),
                Ok(SkillRestore::NeedsConfirmation {
                    projects: Vec::new(),
                    own_folders: vec![folder.clone()],
                })
            );
            assert_eq!(core::read_skill_raw("lost").unwrap(), "", "nothing changed");
            assert_eq!(fs::read_to_string(own.join("SKILL.md")).unwrap(), "# Edited\n");
            assert!(own.join("extra.md").exists());

            assert_eq!(
                restore_missing_skill("app", "lost", Vec::new(), vec![folder]),
                Ok(RESTORED)
            );
            assert_eq!(fs::read_to_string(own.join("SKILL.md")).unwrap(), "# Lost\n");
        });
    }

    #[test]
    fn restore_does_not_ask_about_own_copies_that_no_sync_would_touch() {
        for stop in ["read-only", "archived", "no agents"] {
            with_temp_home(|_| {
                let (_keep, dir) = make_project("app", |p| {
                    p.skills = vec!["lost".to_string()];
                    if stop == "no agents" {
                        p.agents.clear();
                    }
                });
                write_copy(&dir);
                let own = dir.join(".claude/skills/lost");
                fs::create_dir_all(&own).expect("mkdir");
                fs::write(own.join("SKILL.md"), "# Edited\n").expect("write");
                match stop {
                    "read-only" => drop(core::set_project_read_only("app", true).expect("set")),
                    "archived" => core::set_project_archived("app", true).expect("set"),
                    _ => {}
                }
                assert_eq!(restore("app"), Ok(RESTORED), "{stop}");
                assert_eq!(fs::read_to_string(own.join("SKILL.md")).unwrap(), "# Edited\n");
            });
        }
    }

    #[test]
    fn restore_asks_about_a_copy_whose_name_is_also_a_custom_skill() {
        with_temp_home(|_| {
            let (_a, dir) = make_project("app", |p| p.skills = vec!["lost".to_string()]);
            write_copy(&dir);
            let (_b, other) = make_project("other", |p| {
                p.skills = vec!["lost".to_string()];
                p.custom_skills = Some(vec![core::CustomSkill {
                    name: "lost".to_string(),
                    content: "# Mine\n".to_string(),
                }]);
            });
            write_copy(&other);
            let copy = other.join(".agents/skills/lost/SKILL.md");
            fs::write(&copy, "# Mine\n").expect("write");

            let SkillRestore::NeedsConfirmation { projects, .. } = restore("app").unwrap() else {
                panic!("must ask");
            };
            assert_eq!(projects[0].name, "other");
            // The library wins over the custom skill, which is why it asks.
            let keys = projects.into_iter().map(|project| project.key).collect();
            assert_eq!(restore_missing_skill("app", "lost", keys, Vec::new()), Ok(RESTORED));
            assert_eq!(fs::read_to_string(&copy).unwrap(), "# Lost\n");
        });
    }

    #[test]
    fn a_failed_sync_is_told_apart_from_a_failed_repair() {
        with_temp_home(|_| {
            let (_keep, dir) = make_project("app", |p| {
                p.skills = vec!["lost".to_string(), "gone".to_string()];
            });
            write_copy(&dir);
            // A file where the sync needs a folder.
            fs::write(dir.join(".claude"), "in the way").expect("write");

            let SkillRestore::Restored { sync_error } = restore("app").expect("restored") else {
                panic!("nothing to confirm");
            };
            assert!(sync_error.is_some());
            assert_eq!(core::read_skill_raw("lost").unwrap(), "# Lost\n");

            let removal = remove_missing_skill("app", "gone").expect("removed");
            assert!(removal.sync_error.is_some());
            assert_eq!(read_back("app").skills, ["lost"]);
            remove_missing_skill("app", "gone").expect_err("nothing left to remove");
        });
    }
}
