// ── Cloud Sync Commands ──────────────────────────────────────────────────────
//
// Tauri command bindings for the desktop ↔ webapp library sync flow.
// See `crate::core::cloud_sync` for the underlying delta-sync implementation.
//
// Gated behind the `cloud_sync` feature flag (see src-tauri/src/core/flags.rs).
// When the flag is off the commands are still registered — so the frontend's
// `invoke()` call does not throw "command not found" — but they short-circuit
// so a production build without the flag cannot upload library data.
//
// The command *names* stay stable across the v1→v2 transition so the frontend
// doesn't have to branch; only the return shapes have changed.

use crate::core::cloud_sync::{asset_exists, DeletedAsset, SyncPreview, SyncSummary};

use super::project_sweeps::{run_sweep_and_wait, SweepProgress};
use super::remote_sources::prune_removed_resource;

const FLAG: &str = "cloud_sync";

fn flag_enabled() -> bool {
    crate::core::get_feature_flags().contains_key(FLAG)
}

fn disabled_error() -> String {
    "Cloud sync is disabled in this build.".to_string()
}

/// Compute what the next sync would send — counts of upserts and tombstones
/// broken down by kind — without making any network calls or mutating state.
/// Used by the UI for a pre-flight preview.
#[tauri::command]
pub fn cloud_build_bundle() -> Result<SyncPreview, String> {
    if !flag_enabled() {
        return Err(disabled_error());
    }
    crate::core::cloud_sync::preview_sync()
}

/// Run a full bidirectional sync: diff local state against the server's last
/// `seen` snapshot, POST the delta, apply the server's merged response, and
/// persist the updated client state. Returns per-kind accept/reject counts
/// plus remote change totals. An asset the sync deleted here is also taken
/// out of the projects and profiles that name it.
#[tauri::command]
pub async fn cloud_sync_library() -> Result<SyncSummary, String> {
    if !flag_enabled() {
        return Err(disabled_error());
    }
    let run = crate::core::cloud_sync::run_sync().await?;
    let deleted = run.deleted;
    // The sweep waits its turn in the queue, so it must not hold up a thread
    // of the async runtime. The sync itself is done whatever happens here.
    match tauri::async_runtime::spawn_blocking(move || prune_deleted_assets(deleted)).await {
        Ok(Ok(())) => {}
        Ok(Err(e)) => eprintln!("[automatic] could not finish the update after a cloud sync: {e}"),
        Err(e) => eprintln!("[automatic] the update after a cloud sync stopped: {e}"),
    }
    run.summary
}

/// Run the reference clean-up of a normal delete for each asset a sync
/// deleted. Blocks until the sweep queue has run it.
///
/// Nothing stops the user from saving or restoring an asset between the
/// delete and the end of this job. See [`prune_assets`] for what that keeps.
fn prune_deleted_assets(deleted: Vec<DeletedAsset>) -> Result<(), String> {
    if deleted.is_empty() {
        return Ok(());
    }
    run_sweep_and_wait("items deleted by a cloud sync".to_string(), move |progress| {
        prune_assets(&deleted, progress);
        Ok(())
    })
}

/// Take each asset out of what names it, one project or step at a time.
///
/// Before each one, under the library write lock, the asset is looked up
/// again. Once it is back, the projects and shared files still to come keep
/// their references. Those already handled do not get theirs back. The lock
/// is released between them, so other writes get a turn.
///
/// Some saves, such as `save_skill`, do not take the lock. An asset saved
/// after the look-up can still lose its reference in the one project, or the
/// one step over the profiles, templates or global servers, that is being
/// updated at that moment.
fn prune_assets(deleted: &[DeletedAsset], progress: &SweepProgress) {
    for asset in deleted {
        match asset_exists(asset) {
            Ok(false) => {}
            Ok(true) => continue,
            Err(e) => {
                progress.report_failure(
                    &asset.name,
                    format!("Could not check whether '{}' is still deleted: {e}", asset.name),
                );
                continue;
            }
        }
        let wanted = asset.clone();
        // An asset that cannot be looked up may be back.
        let gone = move || matches!(asset_exists(&wanted), Ok(false));
        progress.run_while(gone, || {
            prune_removed_resource(resource_type(&asset.kind), &asset.name, progress)
        });
    }
}

/// The remote source type for a kind in the sync contract. Only sub-agents
/// have another name there.
fn resource_type(kind: &str) -> &str {
    match kind {
        "sub_agent" => "agent",
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::projects::propagation_tests::{make_project, read_back, with_temp_home};
    use crate::core;
    use crate::core::cloud_sync::apply_sync_response;
    use crate::core::cloud_sync_reconcile::{RemoteTombstoneRecord, ServerSyncResponse};
    use crate::core::cloud_sync_state::CloudSyncState;

    /// Apply a response that deletes `assets`, as a sync does after the
    /// upload, then prune. Returns what was deleted.
    fn sync_deletes(assets: &[(&str, &str)]) -> Vec<DeletedAsset> {
        let deleted = apply_remote_deletes(assets);
        prune_deleted_assets(deleted.clone()).expect("prune");
        deleted
    }

    fn apply_remote_deletes(assets: &[(&str, &str)]) -> Vec<DeletedAsset> {
        let response = ServerSyncResponse {
            remote_tombstones: assets
                .iter()
                .map(|(kind, name)| RemoteTombstoneRecord {
                    kind: kind.to_string(),
                    machine_name: name.to_string(),
                    deleted_at: "2026-02-02T00:00:00Z".to_string(),
                })
                .collect(),
            server_time: "2026-02-02T00:00:01Z".to_string(),
            ..Default::default()
        };
        let mut state = CloudSyncState::new_for_this_install();
        apply_sync_response(&mut state, &[], &response)
    }

    /// Brings a skill back when the first project is done, as a user could.
    struct SaveAfterFirstProject {
        reports: std::sync::Mutex<Vec<bool>>,
    }

    impl crate::commands::project_sweeps::SweepReporter for SaveAfterFirstProject {
        fn report(&self, event: &crate::commands::project_sweeps::SweepEvent) {
            if event.done == 0 {
                return;
            }
            if event.done == 1 {
                core::save_skill("cloud-mid-skill", "# Skill\n").expect("skill");
            }
            self.reports.lock().unwrap().push(core::holds_library_writes());
        }
    }

    #[test]
    fn an_asset_that_is_back_during_the_prune_stays_in_the_projects_still_to_come() {
        with_temp_home(|_| {
            core::save_skill("cloud-mid-skill", "# Skill\n").expect("skill");
            let names = ["one", "two", "three"];
            let _keep: Vec<_> = names
                .iter()
                .map(|name| {
                    make_project(name, |p| p.skills = vec!["cloud-mid-skill".to_string()])
                })
                .collect();
            let deleted = apply_remote_deletes(&[("skill", "cloud-mid-skill")]);

            let reporter = std::sync::Arc::new(SaveAfterFirstProject { reports: Default::default() });
            prune_assets(&deleted, &SweepProgress::reporting(reporter.clone()));

            let kept = names.iter().filter(|name| !read_back(name).skills.is_empty()).count();
            assert_eq!(kept, 2, "only the first project was handled before it came back");
            let locked = reporter.reports.lock().unwrap().clone();
            assert_eq!(locked, [false; 3], "the lock is released between projects");
        });
    }

    #[test]
    fn a_prune_that_no_longer_applies_changes_no_profile_template_project_or_global_server() {
        with_temp_home(|_| {
            let one = |name: &str| vec![name.to_string()];
            core::save_mcp_server_config("cloud-off-server", r#"{"type":"stdio","command":"echo"}"#)
                .expect("server");
            core::save_rule("cloud-off-rule", "Rule", "Body\n").expect("rule");
            let profile = core::ProjectProfile {
                name: "cloud-off-profile".to_string(),
                skills: one("cloud-off-skill"),
                mcp_servers: one("cloud-off-server"),
                rules: one("cloud-off-rule"),
                user_commands: one("cloud-off-command"),
                user_agents: one("cloud-off-agent"),
                ..Default::default()
            };
            core::save_project_profile(&profile.name, &serde_json::to_string(&profile).unwrap())
                .expect("profile");
            let template = core::ProjectTemplate {
                name: "cloud-off-template".to_string(),
                unified_rules: one("cloud-off-rule"),
                ..Default::default()
            };
            core::save_template(&template.name, &serde_json::to_string(&template).unwrap())
                .expect("template");
            crate::sync::global_mcp::apply_global_mcp("claude", one("cloud-off-server"))
                .expect("global");
            let (_keep, _) = make_project("app", |p| p.skills = one("cloud-off-skill"));

            let progress = SweepProgress::silent();
            for (kind, name) in [
                ("skill", "cloud-off-skill"),
                ("rule", "cloud-off-rule"),
                ("agent", "cloud-off-agent"),
                ("command", "cloud-off-command"),
                ("mcp_server", "cloud-off-server"),
            ] {
                progress.run_while(|| false, || prune_removed_resource(kind, name, &progress));
            }
            assert!(progress.still_applies(), "the condition ends with the work");

            let after = core::read_project_profile_parsed(&profile.name).expect("profile");
            assert_eq!(after.skills, profile.skills);
            assert_eq!(after.mcp_servers, profile.mcp_servers);
            assert_eq!(after.rules, profile.rules);
            assert_eq!(after.user_commands, profile.user_commands);
            assert_eq!(after.user_agents, profile.user_agents);
            let after: core::ProjectTemplate =
                serde_json::from_str(&core::read_template(&template.name).unwrap()).unwrap();
            assert_eq!(after.unified_rules, template.unified_rules);
            let global = core::global_mcp::load_global_mcp_state().expect("state");
            assert_eq!(global.agents["claude"].selected, one("cloud-off-server"));
            assert_eq!(read_back("app").skills, one("cloud-off-skill"));
        });
    }

    #[test]
    fn an_asset_that_is_back_before_the_prune_keeps_its_references() {
        with_temp_home(|_| {
            let save_all = || {
                core::save_skill("cloud-back-skill", "# Skill\n").expect("skill");
                core::save_rule("cloud-back-rule", "Rule", "Body\n").expect("rule");
                core::save_subagent("cloud-back-agent", "Agent", "---\nname: a\n---\nBody\n")
                    .expect("agent");
                core::save_user_command("cloud-back-command", "# Command\n").expect("command");
                core::save_mcp_server_config(
                    "cloud-back-server",
                    r#"{"type":"stdio","command":"echo"}"#,
                )
                .expect("server");
            };
            save_all();
            let one = |name: &str| vec![name.to_string()];
            let (_keep, _) = make_project("app", |p| {
                p.skills = one("cloud-back-skill");
                p.mcp_servers = one("cloud-back-server");
                p.user_agents = one("cloud-back-agent");
                p.user_commands = one("cloud-back-command");
                p.file_rules.insert("_unified".to_string(), one("cloud-back-rule"));
            });
            let before = read_back("app");

            let deleted = apply_remote_deletes(&[
                ("skill", "cloud-back-skill"),
                ("rule", "cloud-back-rule"),
                ("sub_agent", "cloud-back-agent"),
                ("command", "cloud-back-command"),
                ("mcp_server", "cloud-back-server"),
            ]);
            assert_eq!(deleted.len(), 5, "{deleted:?}");
            save_all();
            prune_deleted_assets(deleted).expect("prune");

            let after = read_back("app");
            assert_eq!(after.skills, before.skills);
            assert_eq!(after.mcp_servers, before.mcp_servers);
            assert_eq!(after.user_agents, before.user_agents);
            assert_eq!(after.user_commands, before.user_commands);
            assert_eq!(after.file_rules, before.file_rules);
        });
    }

    #[test]
    fn a_remote_delete_takes_each_kind_out_of_projects_and_profiles() {
        with_temp_home(|_| {
            // `cloud-prune-` keeps the server's secrets apart from other tests.
            core::save_skill("cloud-prune-skill", "# Skill\n").expect("skill");
            core::save_rule("cloud-prune-rule", "Rule", "Body\n").expect("rule");
            core::save_subagent("cloud-prune-agent", "Agent", "---\nname: a\n---\nBody\n")
                .expect("agent");
            core::save_user_command("cloud-prune-command", "# Command\n").expect("command");
            core::save_mcp_server_config("cloud-prune-server", r#"{"type":"stdio","command":"echo"}"#)
                .expect("server");
            let one = |name: &str| vec![name.to_string()];
            let profile = core::ProjectProfile {
                name: "cloud-prune-profile".to_string(),
                skills: one("cloud-prune-skill"),
                mcp_servers: one("cloud-prune-server"),
                rules: one("cloud-prune-rule"),
                user_commands: one("cloud-prune-command"),
                user_agents: one("cloud-prune-agent"),
                ..Default::default()
            };
            core::save_project_profile(&profile.name, &serde_json::to_string(&profile).unwrap())
                .expect("profile");
            let (_a, _) = make_project("cloud-attached", |p| p.profiles = vec![profile.name.clone()]);
            crate::commands::projects::reconcile_projects_referencing_profile(
                &profile.name,
                &crate::commands::project_sweeps::SweepProgress::silent(),
            );
            assert_eq!(read_back("cloud-attached").user_agents, ["cloud-prune-agent"]);
            let (_b, _) = make_project("cloud-own", |p| p.skills = one("cloud-prune-skill"));

            let deleted = sync_deletes(&[
                ("skill", "cloud-prune-skill"),
                ("rule", "cloud-prune-rule"),
                ("sub_agent", "cloud-prune-agent"),
                ("command", "cloud-prune-command"),
                ("mcp_server", "cloud-prune-server"),
            ]);

            assert_eq!(deleted.len(), 5, "{deleted:?}");
            assert!(read_back("cloud-own").skills.is_empty());
            let project = read_back("cloud-attached");
            assert!(project.skills.is_empty(), "{:?}", project.skills);
            assert!(project.file_rules.values().all(|rules| rules.is_empty()));
            assert!(project.user_agents.is_empty(), "{:?}", project.user_agents);
            assert!(project.user_commands.is_empty(), "{:?}", project.user_commands);
            assert!(project.mcp_servers.is_empty(), "{:?}", project.mcp_servers);
            let profile = core::read_project_profile_parsed(&profile.name).expect("profile");
            assert!(profile.skills.is_empty() && profile.rules.is_empty());
        });
    }

    #[cfg(unix)]
    #[test]
    fn a_failed_delete_prunes_nothing() {
        use std::os::unix::fs::PermissionsExt;
        with_temp_home(|_| {
            core::save_skill("cloud-prune-skill", "# Skill\n").expect("skill");
            let (_keep, _) =
                make_project("app", |p| p.skills = vec!["cloud-prune-skill".to_string()]);
            let folder = core::get_library_skills_dir().expect("dir").join("cloud-prune-skill");
            let set_mode = |mode| {
                std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(mode))
                    .expect("chmod")
            };
            set_mode(0o555);
            let deleted = sync_deletes(&[("skill", "cloud-prune-skill")]);
            set_mode(0o755);
            assert!(deleted.is_empty(), "{deleted:?}");
            assert_eq!(read_back("app").skills, ["cloud-prune-skill"]);
        });
    }

    #[test]
    fn a_skill_never_held_here_or_shipped_with_automatic_stays_in_projects() {
        with_temp_home(|_| {
            let bundled = "automatic-debugging";
            core::install_default_skills_inner(true).expect("install bundled skills");
            let skills = vec![bundled.to_string(), "from-teammate".to_string()];
            let (_keep, _) = make_project("app", |p| p.skills = skills.clone());
            let deleted = sync_deletes(&[("skill", bundled), ("skill", "from-teammate")]);
            assert!(deleted.is_empty(), "{deleted:?}");
            assert_eq!(read_back("app").skills, skills);
        });
    }
}
