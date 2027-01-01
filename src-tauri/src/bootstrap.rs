//! Startup housekeeping shared between the desktop GUI and the standalone
//! `mcp-serve` process.
//!
//! Before this module existed, this logic only ran on a background thread
//! inside the Tauri GUI's `setup` hook. That meant it never ran when Claude
//! Code (or any other agent) launches `automatic mcp-serve` directly without
//! the GUI open — so a stale `automatic` binary path in a project's
//! `.mcp.json` (left behind by an app move or update) was never repaired,
//! and every MCP server proxied through that binary looked dead on the
//! agent's next restart. `mcp-serve` now calls this synchronously before it
//! starts serving; the GUI still runs it on a background thread so it never
//! blocks the window from opening.
//!
//! The housekeeping takes seconds, and an agent waits for its MCP servers
//! before its first turn. So the app marks the agent sessions it starts once
//! its own housekeeping is done ([`housekeeping_mark`]), and their
//! `mcp-serve` skips it ([`app_did_housekeeping`]).

use std::ffi::OsStr;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::{commands, core, sync};

/// Set for the agent CLIs the app starts, which pass it on to `mcp-serve`.
const HOUSEKEEPING_ENV: &str = "AUTOMATIC_HOUSEKEEPING_DONE";

/// The build that ran the housekeeping. Another version has other bundled
/// assets, and a debug build has another data folder, so neither counts.
const BUILD: &str = if cfg!(debug_assertions) {
    concat!(env!("CARGO_PKG_VERSION"), "-debug")
} else {
    env!("CARGO_PKG_VERSION")
};

static APP_HOUSEKEEPING_DONE: AtomicBool = AtomicBool::new(false);

/// Record that this app process finished its startup housekeeping.
pub fn mark_housekeeping_done() {
    APP_HOUSEKEEPING_DONE.store(true, Ordering::Release);
}

/// The variable to set for an agent CLI this process starts, or `None` while
/// the app's housekeeping still runs: `mcp-serve` then runs its own.
pub fn housekeeping_mark() -> Option<(&'static str, &'static str)> {
    APP_HOUSEKEEPING_DONE.load(Ordering::Acquire).then_some((HOUSEKEEPING_ENV, BUILD))
}

/// Whether the app that started this process's agent did the housekeeping,
/// and is the same build as this process.
pub fn app_did_housekeeping() -> bool {
    is_this_build(std::env::var_os(HOUSEKEEPING_ENV).as_deref())
}

fn is_this_build(mark: Option<&OsStr>) -> bool {
    mark.is_some_and(|mark| mark == BUILD)
}

/// Decide whether the bundled library must be re-seeded, given the version
/// currently recorded in settings and the version compiled into the binary.
///
/// - No installed version → treat as upgrade (reinstall).
/// - Installed < bundled → upgrade (reinstall).
/// - Installed >= bundled → the Phase 3 refresh may have moved the
///   installed library ahead of the binary; leave content alone.
/// - Non-semver strings on either side → treat as upgrade defensively.
fn needs_reinstall(installed: Option<&str>, bundled: &str) -> bool {
    let installed = match installed {
        Some(v) => v,
        None => return true,
    };
    match (
        semver::Version::parse(installed),
        semver::Version::parse(bundled),
    ) {
        (Ok(inst), Ok(bund)) => inst < bund,
        _ => true,
    }
}

/// Move Cloudflare AI Gateway tokens from settings.json, where older versions
/// kept them, to the secret store. Failures are reported to stderr, and the
/// next launch tries again.
///
/// The GUI runs this, and `run_startup_housekeeping` does not. That function
/// also runs in every `mcp-serve`, which would wait on a keychain dialog
/// nobody may answer before it serves, and on every launch while a move
/// keeps failing. Several of them starting together would also race to
/// rewrite settings.json.
pub fn move_gateway_tokens() {
    match core::migrate_gateway_tokens() {
        Ok(moved) if moved > 0 => {
            eprintln!("[automatic] moved {} gateway token(s) to the secret store", moved)
        }
        Ok(_) => {}
        Err(e) => eprintln!("[automatic] gateway token migration error: {}", e),
    }
}

/// Replace the MCP server values an older version wrote in plain text, in the
/// library and in agent config files. Failures are reported to stderr, and
/// the next launch tries again.
///
/// Only the GUI runs this, for the reasons [`move_gateway_tokens`] gives. It
/// runs after the housekeeping, which can still move projects and servers.
pub fn replace_plain_text_mcp_values() {
    match sync::replace_plain_text_values() {
        Ok(failures) => {
            for failure in failures {
                eprintln!("[automatic] plain-text MCP cleanup: {}", failure);
            }
        }
        Err(e) => eprintln!("[automatic] plain-text MCP cleanup stopped: {}", e),
    }
}

/// Run all startup housekeeping synchronously.
///
/// Idempotent: every step either no-ops when already done or safely
/// overwrites its own previous output. Failures are reported to stderr and
/// never abort the remaining steps, so one broken migration can't take the
/// whole app down with it.
pub fn run_startup_housekeeping() {
    // Version-gated default-asset reinstall: force a re-seed only when
    // the installed library version is *older* than the library shipped
    // in the binary. A newer installed version (e.g. picked up by the
    // Phase 3 background refresh) is left alone so we never roll back
    // to older bundled content on a subsequent boot.
    let library_version: &str = core::bundled_library::version();
    // `None` when settings cannot be read.
    let library_upgrade = core::read_settings()
        .ok()
        .map(|settings| needs_reinstall(settings.library_version.as_deref(), library_version));
    let force_reinstall = reinstall_force(library_upgrade);

    refresh_discover_files();

    // Legacy cleanup: a skill Automatic previously wrote to ~/.agents/skills/
    // (shared with OpenCode's global auto-load path) is moved into the managed
    // library, or removed when an identical library copy exists. A copy that
    // differs from the library is kept. Idempotent and safe to re-run.
    match core::migrate_agents_skills_to_library() {
        Ok(moved) if !moved.is_empty() => eprintln!(
            "[automatic] moved or removed {} legacy skill(s) in ~/.agents/skills/",
            moved.len()
        ),
        Ok(_) => {}
        Err(e) => eprintln!("[automatic] skill library migration error: {}", e),
    }

    // Move legacy top-level library directories under
    // `~/.automatic/library/`, renaming the three that didn't
    // match the user-facing UI labels (templates → instructions,
    // project_templates → templates, agents → subagents).
    // Idempotent and safe on every restart.
    match core::migrate_top_level_to_library() {
        Ok(moved) if !moved.is_empty() => {
            eprintln!("[automatic] migrated library layout: {:?}", moved)
        }
        Ok(_) => {}
        Err(e) => eprintln!("[automatic] library layout migration error: {}", e),
    }

    // Give every registered project a committed `id` and a machine-local
    // `local_key`, name its registry file by the `local_key`, and move
    // memory, features, groups, activity, recommendations and dev servers
    // from name keys to project keys (backed up first). Runs before the
    // group scrub below, which classifies members by id, and before
    // anything below re-syncs projects, so those saves already carry the
    // keys. Idempotent, and locked because the GUI and every `mcp-serve`
    // process run this at the same time.
    // Whether this process ran the backfill. A process that found the lock
    // held also skips the file refresh below: the holder is saving keys into
    // the same folders, and a refresh read before those saves would write
    // keyless files over them. The holder refreshes after it finishes.
    let mut backfill_ran = false;
    match core::ensure_project_keys() {
        Ok(core::ProjectKeyBackfill::LockHeld) => eprintln!(
            "[automatic] project key backfill skipped: another process holds the lock"
        ),
        Ok(core::ProjectKeyBackfill::Completed {
            updated,
            renamed,
            failed,
            stores,
        }) => {
            backfill_ran = true;
            if !updated.is_empty() {
                eprintln!("[automatic] minted project keys for: {:?}", updated);
            }
            if !renamed.is_empty() {
                eprintln!(
                    "[automatic] renamed project registry files to their local keys: {:?}",
                    renamed
                );
            }
            for (name, e) in failed {
                eprintln!("[automatic] project key backfill error for '{}': {}", name, e);
            }
            if stores.changed_anything() {
                eprintln!(
                    "[automatic] re-keyed project stores: {} memory file(s), {} feature row(s), \
                     {} activity row(s), {} recommendation row(s), {} group file(s), \
                     {} dev-server file(s), {} scripts file(s); backup in {}",
                    stores.memory_files,
                    stores.feature_rows,
                    stores.activity_rows,
                    stores.recommendation_rows,
                    stores.group_files,
                    stores.dev_server_files,
                    stores.script_files,
                    stores
                        .backup_dir
                        .as_ref()
                        .map_or_else(|| "(none)".to_string(), |d| d.display().to_string())
                );
            }
            for problem in stores.problems {
                eprintln!("[automatic] project store migration: {}", problem);
            }
        }
        Err(e) => eprintln!("[automatic] project key backfill error: {}", e),
    }

    // Drop group members that are project keys no registered project has
    // (references to deleted projects). Runs after the store migration
    // above, which turns member names into ids. Members it cannot
    // classify, such as names, are never removed. Idempotent.
    let scrubbed = {
        let _writes = core::hold_library_writes();
        core::scrub_orphan_project_references()
    };
    match scrubbed {
        Ok(affected) if !affected.is_empty() => eprintln!(
            "[automatic] scrubbed orphan project references from groups: {:?}",
            affected
        ),
        Ok(_) => {}
        Err(e) => eprintln!("[automatic] group scrub error: {}", e),
    }

    let installed = install_bundled_assets(force_reinstall);
    if persists_library_version(force_reinstall, installed) {
        // Persist the current library version so we don't reinstall next
        // launch. Older installs may still have `bundled_skills_version`
        // set; leave it untouched — Settings keeps it as a legacy field
        // for round-trip safety and it is no longer read by anything.
        match core::read_settings() {
            Ok(mut settings) => {
                settings.library_version = Some(library_version.to_string());
                if let Err(e) = core::write_settings(&settings) {
                    eprintln!("[automatic] failed to persist library_version: {}", e);
                }
            }
            Err(e) => eprintln!(
                "[automatic] failed to read settings after the library install: {}",
                e
            ),
        }
    }
    if let Err(e) = core::seed_default_profile() {
        eprintln!("[automatic] default profile error: {}", e);
    }
    if let Err(e) = core::confirm_attached_profiles_once() {
        eprintln!("[automatic] profile confirmation error: {}", e);
    }
    if let Err(e) = core::confirm_attached_contexts_once() {
        eprintln!("[automatic] context confirmation error: {}", e);
    }

    // Carry what a read resolves into each project folder: keys cached in
    // the registry, current enrichment and the legacy `project.json` split.
    // Reads write nothing, so this is where those reach disk outside a save.
    // Runs after the installs above so the enrichment snapshot reflects the
    // current library. Unchanged files are not rewritten.
    if backfill_ran {
        match core::refresh_all_project_files() {
            Ok(failed) => {
                for (ident, e) in failed {
                    eprintln!("[automatic] project file refresh error for '{}': {}", ident, e);
                }
            }
            Err(e) => eprintln!("[automatic] project file refresh error: {}", e),
        }
    }

    // Move users from the `automatic-workflow` rule to the
    // `automatic-subagent-workflow` skill (library 0.3.0), once. Runs after
    // the skill, rule and default-profile installs above, and only in the
    // process that ran the key backfill, for the same reason as the file
    // refresh: the holder may still be saving keys into these projects.
    if backfill_ran {
        match commands::migrate_workflow_rule_to_skill_once() {
            Ok(commands::WorkflowMigration::Done) => eprintln!(
                "[automatic] replaced the automatic-workflow rule with the \
                 automatic-subagent-workflow skill"
            ),
            Ok(commands::WorkflowMigration::AlreadyDone) => {}
            Ok(commands::WorkflowMigration::LockHeld) => eprintln!(
                "[automatic] workflow skill migration skipped: another process holds the lock"
            ),
            Ok(commands::WorkflowMigration::SkillMissing) => eprintln!(
                "[automatic] workflow skill migration skipped: the \
                 automatic-subagent-workflow skill is not installed"
            ),
            Err(e) => eprintln!("[automatic] workflow skill migration error: {}", e),
        }
    }

    // On an actual version upgrade the bundled skills, rules and
    // sub-agents in the library have just been overwritten with new
    // content. Re-sync every project *immediately*
    // after those writes — before MCP/plugin housekeeping — so the GUI's
    // early drift checks never see a window where the library is current
    // but project copies are still stale. Gated on `force_reinstall` so
    // this only runs once per upgrade.
    if force_reinstall {
        eprintln!(
            "[automatic] bundled assets refreshed; re-syncing all projects to propagate updates"
        );
        commands::resync_all_projects(&commands::project_sweeps::SweepProgress::silent());
        // Global agent configs are rewritten too, so an upgrade that changes
        // what Automatic writes there (VEL-458 removed the OAuth client
        // secret) reaches files written by the older version.
        for (agent, error) in crate::sync::global_mcp::reapply_all_agents() {
            eprintln!("[automatic] global MCP re-apply for '{}' failed: {}", agent, error);
        }
    }

    match core::install_plugin_marketplace() {
        Ok(msg) => eprintln!("[automatic] plugin startup: {}", msg),
        Err(e) => eprintln!("[automatic] plugin startup error: {}", e),
    }
    match core::ensure_automatic_in_global_mcp() {
        Ok(projects_to_sync) => {
            // Re-sync any project whose automatic entry was added or whose
            // binary path changed (dev→release or after an app update).
            // This keeps MCP config files and skill directories in sync
            // without requiring the user to press "Sync now".
            for project_name in projects_to_sync {
                let _writes = core::hold_library_writes();
                match core::read_project(&project_name) {
                    Ok(raw) => match serde_json::from_str::<core::Project>(&raw) {
                        Ok(mut project) => {
                            if let Err(e) = sync::sync_project_without_autodetect(&mut project) {
                                eprintln!(
                                    "[automatic] startup re-sync failed for '{}': {}",
                                    project_name, e
                                );
                            }
                        }
                        Err(e) => eprintln!(
                            "[automatic] failed to parse project '{}' for re-sync: {}",
                            project_name, e
                        ),
                    },
                    Err(e) => eprintln!(
                        "[automatic] failed to read project '{}' for re-sync: {}",
                        project_name, e
                    ),
                }
            }
        }
        Err(e) => eprintln!("[automatic] global MCP install error: {}", e),
    }
    // Reconcile tool/skill/rule registries with current plugin states.
    core::reconcile_plugin_resources_on_startup();
    // Then attach or detach plugin-owned rules and skills per project, so
    // projects follow their tools even when the tool was added before the
    // plugin declared those resources.
    commands::reconcile_plugin_resources_in_projects();
    // Last, after every install above, so projects follow an integration
    // update that became active by itself.
    commands::follow_active_integrations(&commands::project_sweeps::SweepProgress::silent());
}

/// Install the bundled library assets. With `force` (a library upgrade),
/// skills, rules and sub-agents are overwritten, so new content reaches
/// existing installs. Only bundled names are written, and the user save
/// paths refuse bundled rule and sub-agent names. Instructions are never
/// forced: users edit the bundled ones and nothing locks them.
///
/// Returns `true` when the skill, rule and sub-agent installs all succeeded.
/// Each runs even when an earlier one failed.
fn install_bundled_assets(force: bool) -> bool {
    let mut ok = true;
    if let Err(e) = core::install_default_skills_inner(force) {
        eprintln!("[automatic] skill install error: {}", e);
        ok = false;
    }
    if let Err(e) = core::install_default_instructions() {
        eprintln!("[automatic] instruction install error: {}", e);
    }
    if let Err(e) = core::install_default_rules_inner(force) {
        eprintln!("[automatic] rule install error: {}", e);
        ok = false;
    }
    if let Err(e) = core::install_default_subagents_inner(force) {
        eprintln!("[automatic] sub-agent install error: {}", e);
        ok = false;
    }
    // A definition this app refuses is reported by the install itself and is
    // not an error, or every start would force the whole library again.
    if let Err(e) = core::install_bundled_integrations(force) {
        eprintln!("[automatic] integration install error: {}", e);
        ok = false;
    }
    ok
}

/// Seed or refresh the Discover catalogue files in `~/.automatic/discover/`,
/// then remove what older versions stored for collections. The cleanup runs
/// second because the seeding first moves a `marketplace/` folder from before
/// the rename, with any collections in it, to `discover/`.
fn refresh_discover_files() {
    if let Err(e) = core::init_discover_files() {
        eprintln!("[automatic] discover init error: {}", e);
    }
    for problem in core::remove_stored_collections() {
        eprintln!("[automatic] collections cleanup error: {}", problem);
    }
}

/// Whether startup records the bundled library version as installed. Only
/// after a forced install whose forced writes all succeeded: otherwise the
/// next start forces again and finishes the job.
fn persists_library_version(force_reinstall: bool, installed: bool) -> bool {
    force_reinstall && installed
}

/// Whether bundled skills and their project copies are force-reinstalled.
/// Only a library upgrade forces it. Settings that cannot be read do not: the
/// new `library_version` could not be saved either, so every start would
/// reinstall again. The app shows a banner offering Reset instead.
fn reinstall_force(library_upgrade: Option<bool>) -> bool {
    library_upgrade.unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::{
        install_bundled_assets, needs_reinstall,
        persists_library_version, refresh_discover_files, reinstall_force,
    };
    use crate::core;

    #[test]
    fn only_a_mark_from_the_same_build_skips_the_housekeeping() {
        use super::{is_this_build, BUILD};
        assert!(is_this_build(Some(BUILD.as_ref())));
        for other in ["", "1", "0.0.1", "0.0.1-debug"] {
            assert!(!is_this_build(Some(other.as_ref())), "{other:?}");
        }
        assert!(!is_this_build(None), "an agent started outside the app");
    }

    #[test]
    fn sessions_are_marked_only_after_the_housekeeping() {
        use super::{housekeeping_mark, mark_housekeeping_done, BUILD, HOUSEKEEPING_ENV};
        assert_eq!(housekeeping_mark(), None);
        mark_housekeeping_done();
        assert_eq!(housekeeping_mark(), Some((HOUSEKEEPING_ENV, BUILD)));
    }

    #[test]
    fn the_library_version_is_recorded_only_after_a_complete_forced_install() {
        assert!(persists_library_version(true, true));
        assert!(!persists_library_version(true, false), "a failed install retries");
        assert!(!persists_library_version(false, true), "no upgrade, nothing to record");
    }

    /// A forced install refreshes edited bundled rules and sub-agents and
    /// keeps the user's edits to bundled instructions.
    #[test]
    fn a_forced_install_refreshes_rules_and_subagents_but_not_instructions() {
        let home = tempfile::tempdir().expect("tempdir");
        core::with_test_home(home.path().to_path_buf(), || {
            assert!(install_bundled_assets(false));

            let rule = core::get_rules_dir().expect("rules").join("automatic-general.json");
            let stale_rule = serde_json::json!({ "name": "Automatic: General", "content": "Stale.\n" });
            std::fs::write(&rule, stale_rule.to_string()).expect("edit rule");

            let agents = core::get_subagents_dir().expect("agents");
            let agent = std::fs::read_dir(&agents)
                .expect("list agents")
                .flatten()
                .map(|e| e.path())
                .find(|p| p.extension().is_some_and(|x| x == "md"))
                .expect("a bundled sub-agent");
            let bundled_agent = std::fs::read_to_string(&agent).expect("read agent");
            std::fs::write(&agent, "Stale.\n").expect("edit agent");

            let instruction = std::fs::read_dir(core::get_instructions_dir().expect("dir"))
                .expect("list instructions")
                .flatten()
                .map(|e| e.path())
                .find(|p| p.extension().is_some_and(|x| x == "md"))
                .expect("a bundled instruction");
            std::fs::write(&instruction, "Mine.\n").expect("edit instruction");

            assert!(install_bundled_assets(true));

            assert!(!std::fs::read_to_string(&rule).expect("rule").contains("Stale."));
            assert_eq!(std::fs::read_to_string(&agent).expect("agent"), bundled_agent);
            assert_eq!(std::fs::read_to_string(&instruction).expect("instruction"), "Mine.\n");
        });
    }

    #[test]
    fn startup_removes_collections_even_from_the_folder_used_before_the_rename() {
        let home = tempfile::tempdir().expect("tempdir");
        core::with_test_home(home.path().to_path_buf(), || {
            let dir = core::get_automatic_dir().expect("dir");
            let old = dir.join("marketplace");
            std::fs::create_dir_all(&old).expect("create folder");
            std::fs::write(old.join("collections.json"), "[]").expect("write catalogue");
            std::fs::write(old.join("featured-community.json"), "[1]").expect("write cache");

            refresh_discover_files();

            let discover = dir.join("discover");
            assert!(!discover.join("collections.json").exists());
            assert_eq!(
                std::fs::read_to_string(discover.join("featured-community.json")).expect("read"),
                "[1]"
            );
            assert!(discover.join("mcp-servers.json").exists());
        });
    }

    #[test]
    fn only_a_library_upgrade_forces_a_reinstall() {
        assert!(reinstall_force(Some(true)));
        assert!(!reinstall_force(Some(false)));
        assert!(!reinstall_force(None), "unreadable settings must not force");
    }

    #[test]
    fn missing_installed_version_forces_reinstall() {
        assert!(needs_reinstall(None, "0.1.0"));
    }

    #[test]
    fn older_installed_forces_reinstall() {
        assert!(needs_reinstall(Some("0.1.0"), "0.2.0"));
        assert!(needs_reinstall(Some("0.1.9"), "0.2.0"));
    }

    #[test]
    fn matching_installed_skips_reinstall() {
        assert!(!needs_reinstall(Some("0.1.0"), "0.1.0"));
    }

    #[test]
    fn newer_installed_does_not_roll_back() {
        // Refresh moved the disk ahead of the bundled snapshot; leave it.
        assert!(!needs_reinstall(Some("0.2.0"), "0.1.0"));
    }

    #[test]
    fn non_semver_defaults_to_reinstall() {
        assert!(needs_reinstall(Some("not-a-version"), "0.1.0"));
        assert!(needs_reinstall(Some("0.1.0"), "not-a-version"));
    }
}
