//! Commands for integrations: accounts, updates and attaching to projects.
//!
//! The rules live in `core::integrations`. What is here saves a project,
//! records the decision and brings the affected projects in step.

use std::sync::OnceLock;

use serde::Serialize;

use crate::core;
use crate::core::integrations::{
    self, ConnectionView, IntegrationConnection, IntegrationView, SignInAttempt,
};

use super::mcp_servers::prune_mcp_server_references;
use super::project_sweeps::{
    hold_library_writes, run_delete_and_wait, run_sweep_and_wait, SweepProgress,
};
use super::projects::{
    ensure_writable, reconcile_projects_using_integration, sync_project_if_configured,
    sync_projects_referencing_mcp_server, sync_projects_using_integration, with_each_project_mut,
};

/// Tauri event, with no payload, that an account, an attachment or an active
/// copy may have changed.
const CHANGED_EVENT: &str = "integrations-changed";

static CHANGED_APP: OnceLock<tauri::AppHandle> = OnceLock::new();

/// Send [`CHANGED_EVENT`] through `app` from here on. Without an app, as in
/// `mcp-serve`, there is no window to tell.
pub(crate) fn start_integration_events(app: tauri::AppHandle) {
    let _ = CHANGED_APP.set(app);
}

/// Tells the interface to read the integrations again when it goes out of
/// scope, so a command that stops half way tells it too. Create it before any
/// lock is taken: the interface reads at once.
#[must_use]
pub(crate) struct IntegrationsChanged(());

impl IntegrationsChanged {
    pub(crate) fn on_finish() -> Self {
        Self(())
    }
}

impl Drop for IntegrationsChanged {
    fn drop(&mut self) {
        #[cfg(test)]
        tests::EMITTED.with_borrow_mut(|emitted| emitted.push(core::holds_library_writes()));
        if let Some(app) = CHANGED_APP.get() {
            use tauri::Emitter;
            if let Err(e) = app.emit(CHANGED_EVENT, ()) {
                eprintln!("[automatic] could not report a changed integration: {}", e);
            }
        }
    }
}

/// Every integration this machine has, with its accounts and projects.
#[tauri::command(async)]
pub fn list_integrations() -> Result<Vec<IntegrationView>, String> {
    integrations::list_integrations()
}

// ── Accounts ─────────────────────────────────────────────────────────────────

/// A new account. `warning` is what failed after it was recorded. It gives
/// only the reason, and the screen says that the account was added.
#[derive(Debug, Serialize)]
pub struct ConnectedAccount {
    pub connection: ConnectionView,
    pub warning: Option<String>,
}

/// What a cancel found. `None` means nothing was stored.
#[derive(Debug, Serialize)]
pub struct CancelledSignIn {
    pub recorded_connection_id: Option<String>,
}

/// Sign in to a new account in the browser and record it. Nothing is written
/// when the sign-in fails or is cancelled. An error means no account was
/// added.
///
/// `attempt_id` is new for each call, and [`cancel_integration_sign_in`]
/// takes it.
#[tauri::command]
pub async fn connect_integration(
    id: String,
    label: String,
    attempt_id: String,
) -> Result<ConnectedAccount, String> {
    let _changed = IntegrationsChanged::on_finish();
    let attempt = SignInAttempt::begin(&attempt_id)?;
    let connection = integrations::connect_integration(&id, &label, &attempt, |request| async move {
        crate::oauth::obtain_sign_in(&request.url, request.scopes.as_deref()).await
    })
    .await?;
    let recorded = connection.clone();
    Ok(run_blocking(move || use_new_connection(connection)).await.unwrap_or_else(|e| {
        ConnectedAccount {
            connection: integrations::unchecked_connection_view(recorded, e.clone()),
            warning: Some(format!("Projects that wait for it were not updated. {}", e)),
        }
    }))
}

/// Run `work`, which waits on the sweep worker, off the async threads.
async fn run_blocking<T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
) -> Result<T, String> {
    // A test's home and its stand-in for the browser belong to its thread.
    #[cfg(test)]
    return Ok(work());
    #[cfg(not(test))]
    tokio::task::spawn_blocking(work).await.map_err(|e| e.to_string())
}

/// Stop the sign-in `attempt_id`. The browser page can no longer finish it.
#[tauri::command(async)]
pub fn cancel_integration_sign_in(attempt_id: &str) -> CancelledSignIn {
    CancelledSignIn { recorded_connection_id: integrations::cancel_sign_in(attempt_id) }
}

/// Use a server already in the library as an account. Its config and its
/// sign-in stay as they are. An error means no account was added.
#[tauri::command(async)]
pub fn adopt_integration_server(
    id: &str,
    server: &str,
    label: &str,
) -> Result<ConnectedAccount, String> {
    let _changed = IntegrationsChanged::on_finish();
    Ok(use_new_connection(integrations::adopt_integration_server(id, server, label)?))
}

/// Give the first account of an integration to the projects that wait for
/// one. With a second account the user chooses, project by project. The
/// account is recorded already, so a failure is a warning.
fn use_new_connection(connection: IntegrationConnection) -> ConnectedAccount {
    let mut problems = Vec::new();
    match integrations::connections_of(&connection.integration) {
        Ok(accounts) if accounts.len() == 1 => {
            if let Err(e) = give_to_waiting_projects(&connection) {
                problems.push(e);
            }
        }
        Ok(_) => {}
        Err(e) => problems.push(format!("Projects that wait for it were not updated. {}", e)),
    }
    let view = integrations::connection_view(connection.clone()).unwrap_or_else(|e| {
        problems.push(format!("Its status could not be read. {}", e));
        integrations::unchecked_connection_view(connection, e)
    });
    let warning = (!problems.is_empty()).then(|| problems.join(" "));
    ConnectedAccount { connection: view, warning }
}

fn give_to_waiting_projects(connection: &IntegrationConnection) -> Result<(), String> {
    let (id, account) = (connection.integration.clone(), connection.id.clone());
    run_sweep_and_wait(format!("connected account {}", connection.label), move |progress| {
        let failures = give_account_to_waiting_projects(&id, &account);
        reconcile_projects_using_integration(&id, progress);
        let failed: Vec<String> =
            failures.iter().map(|(project, error)| format!("'{}' ({})", project, error)).collect();
        for (project, error) in failures {
            progress.report_failure(&project, error);
        }
        if failed.is_empty() {
            return Ok(());
        }
        Err(format!("These projects could not take it: {}.", failed.join(", ")))
    })
}

/// Record `account` for each writable project that confirmed `id` and has no
/// account. Returns the ones that could not be recorded.
fn give_account_to_waiting_projects(id: &str, account: &str) -> Vec<(String, String)> {
    let _writes = hold_library_writes();
    let mut failures = Vec::new();
    with_each_project_mut(|ident, project| {
        let waits = project.integrations.iter().any(|attached| attached == id)
            && project.local_confirmed_integrations.iter().any(|confirmed| confirmed == id)
            && !project.local_integration_accounts.contains_key(id)
            && !project.is_read_only_here()
            && !project.local_archived;
        if waits {
            if let Err(e) = core::confirm_project_integration(ident, id, Some(account)) {
                failures.push((project.name.clone(), e));
            }
        }
    });
    failures
}

/// Sign in again to an account whose sign-in ran out or was refused.
///
/// `attempt_id` is new for each call, and [`cancel_integration_sign_in`]
/// takes it.
#[tauri::command]
pub async fn sign_in_integration(connection_id: String, attempt_id: String) -> Result<(), String> {
    let _changed = IntegrationsChanged::on_finish();
    let attempt = SignInAttempt::begin(&attempt_id)?;
    let (server, url) = integrations::sign_in_again_at(&connection_id)?;
    let token = crate::oauth::authorize_account(&connection_id, &server, &url, &attempt).await;
    super::oauth::follow_sign_in(&server, token).map(|_| ())
}

/// Give an account another label.
#[tauri::command(async)]
pub fn rename_integration_connection(connection_id: &str, label: &str) -> Result<(), String> {
    let _changed = IntegrationsChanged::on_finish();
    integrations::rename_integration_connection(connection_id, label)
}

/// Sign out of an account and forget it. Projects that used it keep the
/// integration and need connecting. Returns their names.
#[tauri::command(async)]
pub fn disconnect_integration(connection_id: &str) -> Result<Vec<String>, String> {
    let _changed = IntegrationsChanged::on_finish();
    let connection = integrations::read_connection(connection_id)?
        .ok_or("This account is no longer connected.")?;
    let label = format!("disconnected account {}", connection.label);
    if connection.adopted {
        run_sweep_and_wait(label, move |progress| {
            let affected = disconnect(&connection, progress)?;
            // The entry stays and is signed out, which changes how it is
            // written wherever else it is used.
            sync_projects_referencing_mcp_server(&connection.server, progress);
            crate::sync::global_mcp::reapply_agents_referencing(&connection.server);
            Ok(affected)
        })
    } else {
        run_delete_and_wait(format!("mcp:{}", connection.server), label, move |progress| {
            let affected = disconnect(&connection, progress)?;
            if core::list_mcp_server_configs()?.contains(&connection.server) {
                // The user had pointed it at another service, so it stayed.
                sync_projects_referencing_mcp_server(&connection.server, progress);
                crate::sync::global_mcp::reapply_agents_referencing(&connection.server);
            } else {
                prune_mcp_server_references(&connection.server, progress);
            }
            Ok(affected)
        })
    }
}

fn disconnect(
    connection: &IntegrationConnection,
    progress: &SweepProgress,
) -> Result<Vec<String>, String> {
    let affected = integrations::projects_using_connection(connection)?;
    integrations::disconnect_integration(&connection.id)?;
    for (project, error) in core::forget_account_everywhere(&connection.id) {
        progress.report_failure(&project, error);
    }
    reconcile_projects_using_integration(&connection.integration, progress);
    Ok(affected)
}

// ── Updates ──────────────────────────────────────────────────────────────────

/// Put an update that widens access into use, and bring the projects that use
/// the integration in step. `digest` is the one the update view gave: an
/// update that changed since the user saw it is refused.
#[tauri::command(async)]
pub fn approve_integration_update(id: &str, digest: &str) -> Result<(), String> {
    let _changed = IntegrationsChanged::on_finish();
    let (id, digest) = (id.to_string(), digest.to_string());
    run_sweep_and_wait(format!("updated integration {id}"), move |progress| {
        {
            let _writes = hold_library_writes();
            integrations::approve_update(&id, &digest)?;
            integrations::bring_library_up_to_date(&id)?;
        }
        reconcile_projects_using_integration(&id, progress);
        sync_projects_using_integration(&id, progress);
        for (agent, error) in crate::sync::global_mcp::reapply_all_agents() {
            progress.report_failure(&agent, error);
        }
        Ok(())
    })
}

/// Bring the library and the projects in step with updates that became active
/// by themselves. Run after a library install or refresh.
///
/// An integration nobody uses is left alone, and one with nothing new costs
/// only the look.
pub(crate) fn follow_active_integrations(progress: &SweepProgress) {
    let _changed = IntegrationsChanged::on_finish();
    let definitions = match integrations::active_definitions() {
        Ok(definitions) => definitions,
        Err(e) => {
            eprintln!("[automatic] could not list integrations: {}", e);
            return;
        }
    };
    for definition in definitions {
        let id = &definition.id;
        let used = match integrations::is_in_use(id) {
            Ok(used) => used,
            Err(e) => {
                eprintln!("[automatic] could not check integration '{}': {}", id, e);
                continue;
            }
        };
        if !used {
            continue;
        }
        let changed = integrations::bring_library_up_to_date(id).unwrap_or_else(|e| {
            eprintln!("[automatic] could not update integration '{}': {}", id, e);
            false
        });
        reconcile_projects_using_integration(id, progress);
        if changed {
            sync_projects_using_integration(id, progress);
        }
    }
}

// ── Projects ─────────────────────────────────────────────────────────────────

/// The identifier of a project this machine may write to, or why not.
fn writable_project(project_name: &str) -> Result<String, String> {
    let ident = core::canonical_project_ident(project_name)?;
    ensure_writable(&ident)?;
    if core::is_project_archived(&ident)? {
        let shown = core::resolve_project_name(&ident)?.unwrap_or_else(|| ident.clone());
        return Err(core::archived_error(&shown));
    }
    Ok(ident)
}

fn read_project(ident: &str) -> Result<core::Project, String> {
    let raw = core::read_project(ident)?;
    serde_json::from_str(&raw).map_err(|e| format!("Invalid project data: {}", e))
}

fn save(ident: &str, project: &mut core::Project) -> Result<(), String> {
    project.updated_at = chrono::Utc::now().to_rfc3339();
    let json = serde_json::to_string_pretty(project)
        .map_err(|e| format!("Failed to serialise project: {}", e))?;
    core::save_project(ident, &json)
}

/// Attach an integration to a project and accept it on this checkout.
///
/// `connection_id` names the account. Without one the project gets only what
/// needs no account and waits for the rest, whatever accounts there are.
#[tauri::command(async)]
pub fn attach_integration_to_project(
    project_name: &str,
    id: &str,
    connection_id: Option<String>,
) -> Result<(), String> {
    let _changed = IntegrationsChanged::on_finish();
    let _writes = hold_library_writes();
    let ident = writable_project(project_name)?;
    if let Some(account) = &connection_id {
        integrations::ensure_account_of(id, account)?;
    }
    integrations::install_integration_items(id)?;
    attach(&ident, id, connection_id.as_deref())
}

/// Change which account a project uses. The old account's server leaves the
/// project and the new one takes its place.
#[tauri::command(async)]
pub fn set_project_integration_account(
    project_name: &str,
    id: &str,
    connection_id: &str,
) -> Result<(), String> {
    let _changed = IntegrationsChanged::on_finish();
    let _writes = hold_library_writes();
    let ident = writable_project(project_name)?;
    let project = read_project(&ident)?;
    let attached = project.integrations.iter().any(|attached| attached == id)
        && project.local_confirmed_integrations.iter().any(|confirmed| confirmed == id);
    if !attached {
        return Err(format!("Integration '{}' is not attached to '{}'.", id, project.name));
    }
    integrations::ensure_account_of(id, connection_id)?;
    // Not the install an attach does: that puts back what the user deleted.
    integrations::update_integration_items(id)?;
    attach(&ident, id, Some(connection_id))
}

fn attach(ident: &str, id: &str, account: Option<&str>) -> Result<(), String> {
    let mut project = read_project(ident)?;
    integrations::attach_integration(&mut project, id, account);
    save(ident, &mut project)?;
    // Last, so a failure before this leaves the id pending.
    core::confirm_project_integration(ident, id, account)?;
    sync_project_if_configured(ident, &mut project);
    Ok(())
}

/// Detach an integration, with everything only it provides. Also refuses a
/// pending one, by taking its id out of the project's config.
#[tauri::command(async)]
pub fn detach_integration_from_project(project_name: &str, id: &str) -> Result<(), String> {
    let _changed = IntegrationsChanged::on_finish();
    let _writes = hold_library_writes();
    let ident = writable_project(project_name)?;
    let mut project = read_project(&ident)?;
    // First, so a failure after this leaves the id pending and not trusted.
    // `project` keeps its copy, which the release needs.
    core::forget_project_integration(&ident, id)?;
    if !integrations::release_integration(&mut project, id) {
        return Ok(()); // already detached, nothing to do
    }
    save(&ident, &mut project)?;
    sync_project_if_configured(&ident, &mut project);
    Ok(())
}

/// Hide the request for a pending integration on this checkout. The id stays
/// in the committed config and stays pending.
#[tauri::command(async)]
pub fn ignore_project_integration(project_name: &str, id: &str) -> Result<(), String> {
    let _changed = IntegrationsChanged::on_finish();
    let _writes = hold_library_writes();
    core::ignore_project_integration(&core::canonical_project_ident(project_name)?, id)
}

/// The secret store is shared by every test in the process, so each test has
/// integration ids of its own.
#[cfg(test)]
mod tests {
    use super::super::projects::propagation_tests::{make_project, read_back, with_temp_home};
    use super::*;
    use crate::core::integrations::fixtures::*;
    use crate::oauth::fixtures::{approve_in_browser, with_service};
    use serde_json::json;
    use std::path::{Path, PathBuf};

    fn attach_to(project: &str, id: &str, account: Option<&str>) {
        attach_integration_to_project(project, id, account.map(str::to_string)).expect("attach");
    }

    thread_local! {
        /// Whether the library lock was held at each [`CHANGED_EVENT`].
        pub(super) static EMITTED: std::cell::RefCell<Vec<bool>> =
            const { std::cell::RefCell::new(Vec::new()) };
    }

    fn use_account(connection: IntegrationConnection) {
        assert_eq!(use_new_connection(connection).warning, None);
    }

    /// A folder as a clone leaves it, imported the way the app imports it.
    fn import_clone(home: &Path, config: serde_json::Value) -> (PathBuf, String) {
        let dir = home.join("clone");
        std::fs::create_dir_all(dir.join(".automatic")).expect("mkdir");
        std::fs::write(dir.join(".automatic.json"), config.to_string()).expect("write");
        // A repository can commit the state file too.
        std::fs::write(dir.join(".automatic/project.json"), config.to_string()).expect("write");
        let imported = core::import_existing_project(dir.to_str().expect("utf-8"), None)
            .expect("import");
        (dir, imported.local_key)
    }

    fn approve_waiting_update(id: &str) {
        let update = integrations::waiting_update(id).expect("readable").expect("waits");
        approve_integration_update(id, &update.digest).expect("approve");
    }

    fn config_of(server: &str) -> serde_json::Value {
        serde_json::from_str(&core::read_mcp_server_config(server).expect("read")).expect("json")
    }

    /// The names in the project's `.mcp.json`.
    fn synced_servers(dir: &Path) -> Vec<String> {
        let raw = std::fs::read_to_string(dir.join(".mcp.json")).expect("read");
        let file: serde_json::Value = serde_json::from_str(&raw).expect("json");
        file["mcpServers"].as_object().expect("servers").keys().cloned().collect()
    }

    fn assert_no_drift(project: &str) {
        let report = crate::sync::check_project_drift(&read_back(project)).expect("drift");
        assert!(!report.drifted, "{}", serde_json::to_string(&report).expect("json"));
    }

    fn save_profile(name: &str, skills: &[&str], servers: &[&str]) {
        let list = |names: &[&str]| names.iter().map(|n| n.to_string()).collect::<Vec<_>>();
        let profile = core::ProjectProfile {
            name: name.to_string(),
            skills: list(skills),
            mcp_servers: list(servers),
            ..Default::default()
        };
        core::save_project_profile(name, &serde_json::to_string(&profile).expect("json"))
            .expect("save profile");
    }

    /// Every file under `dir`, with its text.
    fn files_in(dir: &Path) -> Vec<(PathBuf, String)> {
        let mut files = Vec::new();
        for entry in std::fs::read_dir(dir).expect("read dir").flatten() {
            if entry.path().is_dir() {
                files.extend(files_in(&entry.path()));
            } else {
                files.push((entry.path(), std::fs::read_to_string(entry.path()).unwrap_or_default()));
            }
        }
        files.sort();
        files
    }

    #[test]
    fn attach_and_detach_write_the_project_without_drift() {
        with_temp_home(|_| {
            deliver(&[definition("cmd-life")]);
            let account = connect("cmd-life", "Acme");
            let (_keep, dir) = make_project("life", |_| {});

            attach_to("life", "cmd-life", Some(&account.id));
            let project = read_back("life");
            assert_eq!(project.integrations, ["cmd-life"]);
            assert_eq!(project.skills, ["cmd-life-skill"]);
            assert_eq!(project.mcp_servers, ["cmd-life-docs", account.server.as_str()]);
            assert_eq!(project.local_integration_accounts["cmd-life"], account.id);
            assert!(project.pending_integrations.is_empty());
            assert!(dir.join(".claude/skills/cmd-life-skill/SKILL.md").is_file());
            assert!(dir.join(".agents/skills/cmd-life-skill/references/more.md").is_file());
            let servers = std::fs::read_to_string(dir.join(".mcp.json")).expect("read");
            assert!(servers.contains(&format!("\"{}\"", account.server)) && servers.contains("\"cmd-life-docs\""));
            assert!(!servers.contains("Acme-token"));
            assert_no_drift("life");

            detach_integration_from_project("life", "cmd-life").expect("detach");
            let project = read_back("life");
            assert!(project.integrations.is_empty() && project.integration_contributions.is_empty());
            assert!(project.skills.is_empty() && project.mcp_servers.is_empty());
            assert!(project.local_integration_accounts.is_empty());
            assert!(project.local_confirmed_integrations.is_empty());
            assert!(!dir.join(".claude/skills/cmd-life-skill").exists());
            assert!(!dir.join(".agents/skills/cmd-life-skill").exists());
            assert_no_drift("life");
            detach_integration_from_project("life", "cmd-life").expect("safe to repeat");
        });
    }

    #[test]
    fn decisions_and_records_stay_out_of_the_committed_file() {
        with_temp_home(|_| {
            deliver(&[definition("cmd-files")]);
            let account = connect("cmd-files", "Acme");
            let (_keep, dir) = make_project("files", |_| {});
            attach_to("files", "cmd-files", Some(&account.id));
            let committed = std::fs::read_to_string(dir.join(".automatic.json")).expect("read");
            assert!(committed.contains("\"integrations\""));
            assert!(!committed.contains("contributions") && !committed.contains("local_"));
            let state = std::fs::read_to_string(dir.join(".automatic/project.json")).expect("read");
            assert!(state.contains("integration_contributions"));
            assert!(!state.contains("_integrations") && !state.contains("integration_accounts"));
            assert!(!state.contains(&account.id) && !committed.contains(&account.id));
        });
    }

    #[test]
    fn an_item_shared_with_a_profile_stays_until_both_are_gone() {
        for profile_first in [true, false] {
            with_temp_home(|_| {
                deliver(&[definition("cmd-share")]);
                save_profile("base", &["cmd-share-skill"], &["cmd-share-docs"]);
                let (_keep, _dir) = make_project("share", |_| {});
                attach_to("share", "cmd-share", None);
                let ident = core::canonical_project_ident("share").expect("ident");
                let mut project = read_back("share");
                project.profiles.push("base".into());
                core::confirm_project_profile(&ident, "base").expect("confirm");
                project.local_confirmed_profiles.push("base".into());
                core::reconcile_project_profiles(&mut project);
                save(&ident, &mut project).expect("save");

                let drop_profile = || {
                    let mut project = read_back("share");
                    assert!(core::release_profile(&mut project, "base"));
                    core::reconcile_project_profiles(&mut project);
                    save(&ident, &mut project).expect("save");
                };
                let drop_integration =
                    || detach_integration_from_project("share", "cmd-share").expect("detach");
                let still_there = || {
                    let project = read_back("share");
                    (project.skills.clone(), project.mcp_servers.clone())
                };
                if profile_first { drop_profile() } else { drop_integration() }
                assert_eq!(
                    still_there(),
                    (vec!["cmd-share-skill".to_string()], vec!["cmd-share-docs".to_string()]),
                    "profile first: {profile_first}"
                );
                if profile_first { drop_integration() } else { drop_profile() }
                assert_eq!(still_there(), (vec![], vec![]), "profile first: {profile_first}");
            });
        }
    }

    #[test]
    fn an_item_two_integrations_provide_stays_until_both_are_gone() {
        with_temp_home(|_| {
            let mut second = definition("cmd-both-b");
            second["provides"]["skills"] = json!([{ "name": "cmd-both-a-skill" }]);
            deliver(&[definition("cmd-both-a"), second]);
            let (_keep, _dir) = make_project("both", |_| {});
            attach_to("both", "cmd-both-a", None);
            attach_to("both", "cmd-both-b", None);
            detach_integration_from_project("both", "cmd-both-a").expect("detach");
            assert_eq!(read_back("both").skills, ["cmd-both-a-skill"]);
            assert_eq!(read_back("both").mcp_servers, ["cmd-both-b-docs"]);
            detach_integration_from_project("both", "cmd-both-b").expect("detach");
            assert!(read_back("both").skills.is_empty());
        });
    }

    #[test]
    fn switching_the_account_swaps_the_server_and_keeps_it_switched_off() {
        with_temp_home(|_| {
            deliver(&[definition("cmd-swap")]);
            let first = connect("cmd-swap", "Acme");
            let second = connect("cmd-swap", "Beta");
            let (_keep, _dir) = make_project("swap", |_| {});
            attach_to("swap", "cmd-swap", Some(&first.id));
            assert_eq!(read_back("swap").mcp_servers, ["cmd-swap-docs", first.server.as_str()]);
            set_project_integration_account("swap", "cmd-swap", &second.id).expect("switch");
            assert_eq!(read_back("swap").mcp_servers, ["cmd-swap-docs", second.server.as_str()]);
            assert_no_drift("swap");

            let ident = core::canonical_project_ident("swap").expect("ident");
            let mut project = read_back("swap");
            project.disabled_mcp_servers = vec![second.server.clone()];
            save(&ident, &mut project).expect("save");
            set_project_integration_account("swap", "cmd-swap", &first.id).expect("switch");
            assert_eq!(read_back("swap").disabled_mcp_servers, [first.server.as_str()]);

            set_project_integration_account("swap", "cmd-swap", "unknown").expect_err("unknown");
            assert_eq!(read_back("swap").local_integration_accounts["cmd-swap"], first.id);
        });
    }

    #[test]
    fn a_project_without_an_account_waits_and_takes_the_first_one() {
        with_temp_home(|_| {
            deliver(&[definition("cmd-wait")]);
            let (_keep, _dir) = make_project("wait", |_| {});
            attach_to("wait", "cmd-wait", None);
            let project = read_back("wait");
            assert_eq!(project.mcp_servers, ["cmd-wait-docs"], "only what needs no account");
            assert_eq!(project.skills, ["cmd-wait-skill"]);
            assert_eq!(list_integrations().expect("list")[0].projects[0].connection_id, None);

            let account = connect("cmd-wait", "Acme");
            use_account(account.clone());
            assert_eq!(read_back("wait").mcp_servers, ["cmd-wait-docs", account.server.as_str()]);
            let view = &list_integrations().expect("list")[0];
            assert_eq!(view.projects[0].connection_id.as_deref(), Some(account.id.as_str()));

            // A second account changes no project.
            use_account(connect("cmd-wait", "Beta"));
            assert_eq!(read_back("wait").local_integration_accounts["cmd-wait"], account.id);
        });
    }

    #[test]
    fn disconnecting_names_the_projects_and_never_moves_them_to_another_account() {
        with_temp_home(|_| {
            deliver(&[definition("cmd-off")]);
            let first = connect("cmd-off", "Acme");
            let second = connect("cmd-off", "Beta");
            let (_keep, dir) = make_project("off", |_| {});
            let _keep = make_project("elsewhere", |_| {});
            attach_to("off", "cmd-off", Some(&first.id));

            assert_eq!(disconnect_integration(&first.id).expect("disconnect"), ["off"]);
            let project = read_back("off");
            assert_eq!(project.integrations, ["cmd-off"], "the attachment stays");
            assert_eq!(project.mcp_servers, ["cmd-off-docs"]);
            assert!(project.local_integration_accounts.is_empty());
            let servers = std::fs::read_to_string(dir.join(".mcp.json")).expect("read");
            assert!(!servers.contains(&first.server), "{servers}");
            assert_no_drift("off");
            assert_eq!(core::list_mcp_server_configs().expect("list"), [second.server.as_str(), "cmd-off-docs"]);
        });
    }

    #[test]
    fn disconnecting_an_adopted_server_keeps_it_where_the_user_put_it() {
        with_temp_home(|_| {
            deliver(&[definition("cmd-mine")]);
            core::save_mcp_server_config(
                "mine",
                r#"{"type":"http","url":"https://cmd-mine.dev/mcp"}"#,
            )
            .expect("save");
            let (_a, _) = make_project("own", |p| p.mcp_servers = vec!["mine".into()]);
            let (_b, _) = make_project("attached", |_| {});
            let account = adopt_integration_server("cmd-mine", "mine", "Mine").expect("adopt").connection;
            attach_to("attached", "cmd-mine", Some(&account.id));
            assert_eq!(read_back("attached").mcp_servers, ["cmd-mine-docs", "mine"]);

            assert_eq!(disconnect_integration(&account.id).expect("disconnect"), ["attached"]);
            assert_eq!(read_back("own").mcp_servers, ["mine"]);
            assert_eq!(read_back("attached").mcp_servers, ["cmd-mine-docs"]);
            assert!(core::list_mcp_server_configs().expect("list").contains(&"mine".to_string()));
        });
    }

    #[test]
    fn a_cloned_repository_cannot_grant_itself_an_integration_or_an_account() {
        with_temp_home(|home| {
            deliver(&[definition("cmd-clone")]);
            let account = connect("cmd-clone", "Acme");
            let forged = json!({
                "name": "demo",
                "agents": ["claude"],
                "integrations": ["cmd-clone", "not-here"],
                "local_confirmed_integrations": ["cmd-clone"],
                "local_integration_accounts": { "cmd-clone": account.id },
                "integration_contributions": { "cmd-clone": { "mcp_servers": [account.server] } }
            });
            let (dir, key) = import_clone(home, forged.clone());
            let assert_pending = || {
                let project = read_back(&key);
                assert_eq!(project.pending_integrations, ["cmd-clone"], "one this machine has");
                assert!(project.local_confirmed_integrations.is_empty());
                assert!(project.local_integration_accounts.is_empty());
                assert!(project.skills.is_empty() && project.mcp_servers.is_empty());
            };
            assert!(read_back(&key).integration_contributions.is_empty());
            assert_pending();

            // A pull that brings the forged files back.
            for file in [".automatic.json", ".automatic/project.json"] {
                std::fs::write(dir.join(file), forged.to_string()).expect("write");
            }
            let mut project = read_back(&key);
            core::reconcile_project_profiles(&mut project);
            assert!(project.skills.is_empty() && project.mcp_servers.is_empty());
            // A save cannot grant either.
            project.local_confirmed_integrations = vec!["cmd-clone".into()];
            project.local_integration_accounts.insert("cmd-clone".into(), account.id.clone());
            save(&key, &mut project).expect("save");
            assert_pending();
            use_account(account.clone());
            assert_pending();
            set_project_integration_account(&key, "cmd-clone", &account.id).expect_err("pending");

            ignore_project_integration(&key, "cmd-clone").expect("ignore");
            assert_eq!(read_back(&key).local_ignored_integrations, ["cmd-clone"]);
            assert_pending();

            attach_to(&key, "cmd-clone", Some(&account.id));
            let project = read_back(&key);
            assert!(project.pending_integrations.is_empty());
            assert!(project.local_ignored_integrations.is_empty());
            assert_eq!(project.mcp_servers, ["cmd-clone-docs", account.server.as_str()]);
        });
    }

    #[test]
    fn every_registry_writer_keeps_the_decisions() {
        with_temp_home(|_| {
            deliver(&[definition("cmd-reg")]);
            save_profile("base", &[], &[]);
            let account = connect("cmd-reg", "Acme");
            let _keep = make_project("reg", |_| {});
            let key = core::canonical_project_ident("reg").expect("ident");
            attach_to(&key, "cmd-reg", Some(&account.id));
            ignore_project_integration(&key, "other").expect("ignore");

            core::confirm_project_profile(&key, "base").expect("profile");
            core::forget_project_profile(&key, "base").expect("profile");
            core::set_project_read_only(&key, true).expect("on");
            core::set_project_read_only(&key, false).expect("off");
            core::set_project_archived(&key, true).expect("on");
            core::set_project_archived(&key, false).expect("off");
            core::set_project_auto_commit(&key, Some(true)).expect("auto commit");
            core::rename_project(&key, "renamed").expect("rename");
            let mut stale = read_back(&key);
            stale.local_confirmed_integrations.clear();
            stale.local_ignored_integrations.clear();
            stale.local_integration_accounts.clear();
            save(&key, &mut stale).expect("save");

            let project = read_back(&key);
            assert_eq!(project.local_confirmed_integrations, ["cmd-reg"]);
            assert_eq!(project.local_ignored_integrations, ["other"]);
            assert_eq!(project.local_integration_accounts["cmd-reg"], account.id);
        });
    }

    #[test]
    fn read_only_and_archived_projects_are_not_written() {
        for archived in [false, true] {
            with_temp_home(|_| {
                deliver(&[definition("cmd-shut")]);
                let (_keep, dir) = make_project("shut", |_| {});
                attach_to("shut", "cmd-shut", None);
                let key = core::canonical_project_ident("shut").expect("ident");
                if archived {
                    core::set_project_archived(&key, true).expect("archive");
                } else {
                    core::set_project_read_only(&key, true).expect("read only");
                }
                let before = files_in(&dir);

                let account = connect("cmd-shut", "Acme");
                use_account(account.clone());
                attach_integration_to_project("shut", "cmd-shut", None).expect_err("attach");
                set_project_integration_account("shut", "cmd-shut", &account.id).expect_err("switch");
                detach_integration_from_project("shut", "cmd-shut").expect_err("detach");
                let mut update = definition("cmd-shut");
                update["provides"]["skills"] =
                    json!([{ "name": "cmd-shut-skill" }, { "name": "cmd-shut-extra" }]);
                deliver(&[update]);
                follow_active_integrations(&SweepProgress::silent());
                disconnect_integration(&account.id).expect("disconnect");

                assert_eq!(files_in(&dir), before, "archived: {archived}");
                assert_eq!(read_back(&key).local_confirmed_integrations, ["cmd-shut"]);
            });
        }
    }

    #[test]
    fn a_harmless_update_reaches_projects_and_a_widening_one_waits() {
        with_temp_home(|_| {
            deliver(&[definition("cmd-up")]);
            let account = connect("cmd-up", "Acme");
            let (_keep, dir) = make_project("up", |_| {});
            attach_to("up", "cmd-up", Some(&account.id));

            let mut harmless = definition("cmd-up");
            harmless["version"] = json!("1.1.0");
            harmless["provides"]["skills"] =
                json!([{ "name": "cmd-up-skill" }, { "name": "cmd-up-extra" }]);
            deliver_with(&[harmless.clone()], "Better.").expect("deliver");
            follow_active_integrations(&SweepProgress::silent());
            assert_eq!(read_back("up").skills, ["cmd-up-skill", "cmd-up-extra"]);
            let skill = dir.join(".claude/skills/cmd-up-skill/SKILL.md");
            assert!(std::fs::read_to_string(&skill).expect("read").contains("Better."));
            assert_no_drift("up");

            let mut wider = harmless;
            wider["version"] = json!("1.2.0");
            wider["provides"]["mcp_servers"][1]["config"]["url"] = json!("https://moved.dev/mcp");
            wider["provides"]["skills"] = json!([{ "name": "cmd-up-skill" }]);
            deliver(&[wider]);
            follow_active_integrations(&SweepProgress::silent());
            let view = &list_integrations().expect("list")[0];
            assert_eq!(view.version, "1.1.0");
            let waiting = view.update.as_ref().expect("waits");
            assert_eq!(waiting.version, "1.2.0");
            assert!(waiting.changes.iter().any(|c| c.contains("moved.dev")), "{:?}", waiting.changes);
            assert_eq!(read_back("up").skills, ["cmd-up-skill", "cmd-up-extra"]);
            let docs = || core::read_mcp_server_config("cmd-up-docs").expect("read");
            assert!(docs().contains("docs.cmd-up.dev"));

            approve_integration_update("cmd-up", "another").expect_err("not what the view showed");
            approve_integration_update("cmd-up", &waiting.digest).expect("approve");
            assert_eq!(read_back("up").skills, ["cmd-up-skill"]);
            assert!(docs().contains("moved.dev"));
            assert_eq!(read_back("up").mcp_servers, ["cmd-up-docs", account.server.as_str()]);
            assert!(list_integrations().expect("list")[0].update.is_none());
            assert_no_drift("up");
        });
    }

    #[test]
    fn an_approved_move_of_the_sign_in_server_moves_the_accounts_automatic_created() {
        with_temp_home(|_| {
            deliver(&[definition("cmd-move")]);
            let account = connect("cmd-move", "Acme");
            let _keep = make_project("move", |_| {});
            attach_to("move", "cmd-move", Some(&account.id));
            let mut moved = definition("cmd-move");
            moved["provides"]["mcp_servers"][0]["config"]["url"] = json!("https://cmd-moved.dev/mcp");
            deliver(&[moved]);
            approve_waiting_update("cmd-move");
            assert!(read_back("move").mcp_servers.contains(&account.server));
            let new_url = "https://cmd-moved.dev/mcp";
            assert_eq!(
                crate::proxy::has_oauth_token(&account.server, new_url),
                Ok(false),
                "a token goes only to the address it was issued for"
            );
        });
    }

    #[test]
    fn with_no_definitions_every_path_works() {
        with_temp_home(|_| {
            let _keep = make_project("none", |p| p.integrations = vec!["gone".into()]);
            assert!(list_integrations().expect("list").is_empty());
            follow_active_integrations(&SweepProgress::silent());
            let mut project = read_back("none");
            assert!(project.pending_integrations.is_empty(), "nothing here to attach");
            assert!(!core::reconcile_project_profiles(&mut project).changed);
            assert_eq!(project.integrations, ["gone"]);
            attach_integration_to_project("none", "gone", None).expect_err("not installed");
            approve_integration_update("gone", "").expect_err("not installed");
            detach_integration_from_project("none", "gone").expect("detach");
            assert!(read_back("none").integrations.is_empty());
        });
    }

    #[test]
    fn an_integration_that_went_missing_keeps_what_it_gave() {
        with_temp_home(|_| {
            deliver(&[definition("cmd-lost")]);
            let _keep = make_project("lost", |_| {});
            attach_to("lost", "cmd-lost", None);
            std::fs::remove_dir_all(core::get_automatic_dir().expect("dir").join("library/integrations/cmd-lost"))
                .expect("remove");
            let mut project = read_back("lost");
            assert!(!core::reconcile_project_profiles(&mut project).changed);
            assert_eq!(project.skills, ["cmd-lost-skill"]);
            assert_eq!(project.mcp_servers, ["cmd-lost-docs"]);
        });
    }

    #[test]
    fn a_server_an_integration_provides_is_not_detached_on_its_own() {
        with_temp_home(|_| {
            deliver(&[definition("cmd-own")]);
            let _keep = make_project("owned", |_| {});
            attach_to("owned", "cmd-own", None);
            let mut project = read_back("owned");
            let refused = core::detach_mcp_server_from_project(&mut project, "cmd-own-docs");
            assert!(refused.expect_err("refused").contains("integration 'cmd-own'"));
        });
    }

    #[test]
    fn a_renamed_server_stays_the_integrations() {
        with_temp_home(|_| {
            deliver(&[definition("cmd-ren")]);
            let account = connect("cmd-ren", "Acme");
            let _keep = make_project("ren", |_| {});
            attach_to("ren", "cmd-ren", Some(&account.id));
            crate::commands::rename_mcp_server_config(&account.server, "work").expect("rename");
            assert_eq!(read_back("ren").mcp_servers, ["cmd-ren-docs", "work"]);
            detach_integration_from_project("ren", "cmd-ren").expect("detach");
            assert!(read_back("ren").mcp_servers.is_empty());
        });
    }

    #[test]
    fn a_created_server_reaches_only_a_checkout_that_picked_its_account() {
        with_temp_home(|home| {
            deliver(&[definition("cmd-guard")]);
            let first = connect("cmd-guard", "Acme");
            let second = connect("cmd-guard", "Beta");
            // The committed list names both accounts' servers.
            let config = json!({
                "name": "demo",
                "agents": ["claude"],
                "integrations": ["cmd-guard"],
                "mcp_servers": [first.server, second.server]
            });
            let (dir, key) = import_clone(home, config);
            // The proxy asks with the canonical path of the agent's folder.
            let dir = dir.canonicalize().expect("canonical");
            let sync = || {
                let mut project = read_back(&key);
                crate::sync::sync_project_without_autodetect(&mut project).expect("sync");
                assert_no_drift(&key);
                synced_servers(&dir)
            };
            let may_use = |server: &str| crate::mcp_access::ensure_server_may_start(server, Some(&dir));

            let synced = sync();
            assert!(!synced.contains(&first.server) && !synced.contains(&second.server), "{synced:?}");
            let notes = crate::sync::mcp_config_sync_notes(&read_back(&key)).expect("notes");
            assert_eq!(notes.needs_integration, [first.server.clone(), second.server.clone()]);
            let report = crate::sync::check_project_problems(&read_back(&key)).expect("problems");
            let problems = serde_json::to_string(&report).expect("json");
            assert!(problems.contains("attach the integration"), "{problems}");
            let refused = may_use(&first.server).expect_err("not attached");
            assert!(refused.contains("Attach the integration 'cmd-guard'"), "{refused}");

            attach_to(&key, "cmd-guard", Some(&first.id));
            let synced = sync();
            assert!(synced.contains(&first.server) && !synced.contains(&second.server), "{synced:?}");
            assert_eq!(may_use(&first.server), Ok(None));
            may_use(&second.server).expect_err("another account");
            crate::mcp_access::ensure_server_may_start(&first.server, Some(home)).expect_err("no project");
            crate::mcp_access::ensure_server_may_start(&first.server, None).expect_err("no folder");
        });
    }

    #[test]
    fn an_adopted_server_stays_open_to_every_project_and_a_created_one_is_never_global() {
        with_temp_home(|_| {
            deliver(&[definition("cmd-open")]);
            let config = r#"{"type":"http","url":"https://cmd-open.dev/mcp"}"#;
            core::save_mcp_server_config("mine", config).expect("save");
            adopt_integration_server("cmd-open", "mine", "Mine").expect("adopt");
            let created = connect("cmd-open", "Acme").server;
            let (_keep, dir) = make_project("open", |p| p.mcp_servers = vec!["mine".into()]);
            let selection = crate::sync::mcp_config_sync_notes(&read_back("open")).expect("notes");
            assert!(selection.needs_integration.is_empty());
            assert_eq!(crate::mcp_access::ensure_server_may_start("mine", Some(&dir)), Ok(None));

            let names = ["mine".to_string(), created.clone()];
            let configs = crate::sync::load_mcp_server_configs(&names).expect("configs");
            // An orchestrator's run gets its servers from here.
            let global = crate::sync::build_servers_with_values(&names, &configs).expect("build");
            assert_eq!(global.keys().collect::<Vec<_>>(), ["mine"]);
            // `mcp-run` and `mcp-proxy` both read their server through this.
            crate::mcp_access::read_permitted_config("mine", Some(&dir)).expect("adopted");
            // Both verbs ask with the canonical path of the agent's folder.
            let dir = dir.canonicalize().expect("canonical");
            let refused = crate::mcp_access::read_permitted_config(&created, Some(&dir)).expect_err("created");
            assert!(refused.contains("does not use this account"), "{refused}");
        });
    }

    #[test]
    fn an_entry_the_user_changed_is_left_alone() {
        with_temp_home(|_| {
            deliver(&[definition("cmd-edit")]);
            let account = connect("cmd-edit", "Acme");
            let _keep = make_project("edit", |_| {});
            attach_to("edit", "cmd-edit", Some(&account.id));
            for server in [account.server.as_str(), "cmd-edit-docs"] {
                let mine = json!({ "type": "http", "url": "https://mine.dev/mcp", "headers": { "x-key": "private" } });
                core::user_writes::save_mcp_server(server, &mine.to_string()).expect("edit");
                follow_active_integrations(&SweepProgress::silent());
                assert_eq!(config_of(server), mine);
            }
            assert!(read_back("edit").mcp_servers.contains(&"cmd-edit-docs".to_string()));

            // Nor does an approved update take them back.
            let mut wider = definition("cmd-edit");
            for server in [0, 1] {
                wider["provides"]["mcp_servers"][server]["config"]["headers"] = json!({ "x-new": "1" });
            }
            deliver(&[wider]);
            approve_waiting_update("cmd-edit");
            for server in [account.server.as_str(), "cmd-edit-docs"] {
                assert_eq!(config_of(server)["url"], "https://mine.dev/mcp");
            }
            let dir = core::get_automatic_dir().expect("dir");
            for (path, text) in files_in(&dir.join("connections")).into_iter().chain(files_in(&dir.join("library/integrations"))) {
                assert!(!text.contains("private"), "{}", path.display());
            }
        });
    }

    #[test]
    fn an_approved_change_of_settings_reaches_the_entries_and_keeps_their_scope() {
        with_temp_home(|_| {
            deliver(&[definition("cmd-head")]);
            let account = connect("cmd-head", "Acme");
            let _keep = make_project("head", |_| {});
            attach_to("head", "cmd-head", Some(&account.id));
            let servers = [account.server.as_str(), "cmd-head-docs"];
            for server in servers {
                let mut limited = config_of(server);
                limited["_project"] = json!("p-1");
                core::save_mcp_server_config(server, &limited.to_string()).expect("limit");
            }
            let mut update = definition("cmd-head");
            for server in [0, 1] {
                update["provides"]["mcp_servers"][server]["config"]["headers"] = json!({ "x-new": "1" });
            }
            deliver(&[update.clone()]);
            approve_waiting_update("cmd-head");
            for server in servers {
                assert_eq!(config_of(server)["headers"], json!({ "x-new": "1" }));
                assert_eq!(config_of(server)["_project"], "p-1", "{server}");
            }
            let url = "https://cmd-head.dev/mcp";
            assert_eq!(crate::proxy::has_oauth_token(&account.server, url), Ok(true), "same address");

            for server in [0, 1] {
                update["provides"]["mcp_servers"][server]["config"]["url"] = json!(format!("https://cmd-headed-{server}.dev/mcp"));
            }
            deliver(&[update]);
            approve_waiting_update("cmd-head");
            for (index, server) in servers.iter().enumerate() {
                assert_eq!(config_of(server)["url"], format!("https://cmd-headed-{index}.dev/mcp"));
                assert_eq!(config_of(server)["_project"], "p-1", "{server}");
            }
        });
    }

    #[test]
    fn a_replaced_shared_server_does_not_pass_on_that_it_was_switched_off() {
        with_temp_home(|_| {
            deliver(&[definition("cmd-swop")]);
            let _keep = make_project("swop", |p| p.disabled_mcp_servers = vec!["cmd-swop-docs".into()]);
            attach_to("swop", "cmd-swop", None);
            let ident = core::canonical_project_ident("swop").expect("ident");
            let mut project = read_back("swop");
            project.disabled_mcp_servers = vec!["cmd-swop-docs".into()];
            save(&ident, &mut project).expect("save");

            let mut update = definition("cmd-swop");
            update["provides"]["mcp_servers"][1] =
                json!({ "name": "cmd-swop-new", "config": { "type": "http", "url": "https://new.cmd-swop.dev/mcp" } });
            deliver(&[update]);
            approve_waiting_update("cmd-swop");
            assert_eq!(read_back("swop").mcp_servers, ["cmd-swop-new"]);
            assert_eq!(read_back("swop").disabled_mcp_servers, Vec::<String>::new());
        });
    }

    #[test]
    fn switching_the_account_does_not_put_back_what_the_user_deleted() {
        with_temp_home(|_| {
            deliver(&[definition("cmd-less")]);
            let first = connect("cmd-less", "Acme");
            let second = connect("cmd-less", "Beta");
            let _keep = make_project("less", |_| {});
            attach_to("less", "cmd-less", Some(&first.id));
            core::delete_skill("cmd-less-skill").expect("delete");
            core::delete_mcp_server_config("cmd-less-docs").expect("delete");

            set_project_integration_account("less", "cmd-less", &second.id).expect("switch");
            assert!(!core::skill_exists("cmd-less-skill"));
            assert_eq!(read_back("less").mcp_servers, [second.server.as_str()]);
            attach_to("less", "cmd-less", Some(&second.id));
            assert!(core::skill_exists("cmd-less-skill"));
        });
    }

    #[test]
    fn an_attach_without_an_account_never_picks_one() {
        with_temp_home(|_| {
            deliver(&[definition("cmd-null")]);
            let only = connect("cmd-null", "Acme");
            let _keep = make_project("null", |_| {});
            let assert_no_account = || {
                attach_to("null", "cmd-null", None);
                let project = read_back("null");
                assert_eq!(project.integrations, ["cmd-null"]);
                assert!(project.local_integration_accounts.is_empty());
                assert_eq!(project.mcp_servers, ["cmd-null-docs"]);
            };
            assert_no_account();
            attach_to("null", "cmd-null", Some(&only.id));
            assert_no_account();
            connect("cmd-null", "Beta");
            assert_no_account();
            attach_integration_to_project("null", "cmd-null", Some("unknown".into()))
                .expect_err("not an account");
        });
    }

    /// The editor's save of the copy `project`.
    fn save_from_editor(project: &core::Project) {
        let text = serde_json::to_string(project).expect("json");
        crate::commands::save_project(&project.local_key, &text, None).expect("save");
    }

    /// Two accounts of `id`: servers Automatic created, or ones of the user's.
    fn two_accounts(id: &str, adopted: bool) -> [IntegrationConnection; 2] {
        if !adopted {
            return [connect(id, "Acme"), connect(id, "Beta")];
        }
        ["Acme", "Beta"].map(|label| {
            let server = format!("{id}-own-{label}");
            let config = json!({ "type": "http", "url": format!("https://{id}.dev/mcp") });
            core::save_mcp_server_config(&server, &config.to_string()).expect("save");
            integrations::adopt_integration_server(id, &server, label).expect("adopt")
        })
    }

    /// Save a copy taken before `command` after it, twice, and check that only
    /// its ordinary edit changes the project. `prepare` runs before the copy.
    fn assert_stale_save_is_harmless(
        id: &str,
        prepare: impl Fn(&[IntegrationConnection; 2]),
        command: impl Fn(&[IntegrationConnection; 2]),
    ) {
        for adopted in [false, true] {
            with_temp_home(|_| {
                let id = &format!("{id}-{adopted}");
                deliver(&[definition(id)]);
                let accounts = two_accounts(id, adopted);
                let (_keep, dir) = make_project("stale", |_| {});
                prepare(&accounts);
                let mut stale = read_back("stale");
                stale.description = "Edited.".into();

                command(&accounts);
                let after = read_back("stale");
                let files = synced_servers(&dir);
                for _ in 0..2 {
                    save_from_editor(&stale);
                    let saved = read_back("stale");
                    assert_eq!(saved.description, "Edited.");
                    assert_eq!(saved.integrations, after.integrations);
                    assert_eq!(saved.integration_contributions, after.integration_contributions);
                    assert_eq!(saved.mcp_servers, after.mcp_servers, "adopted: {adopted}");
                    assert_eq!(saved.disabled_mcp_servers, after.disabled_mcp_servers);
                    assert_eq!(saved.skills, after.skills);
                    assert_eq!(saved.local_confirmed_integrations, after.local_confirmed_integrations);
                    assert_eq!(saved.local_integration_accounts, after.local_integration_accounts);
                    assert!(saved.pending_integrations.is_empty());
                    assert_eq!(synced_servers(&dir), files, "adopted: {adopted}");
                    let skill = dir.join(format!(".claude/skills/{id}-skill"));
                    assert_eq!(skill.exists(), !after.skills.is_empty());
                    assert_no_drift("stale");
                }
            });
        }
    }

    fn id_of(accounts: &[IntegrationConnection; 2]) -> &str {
        &accounts[0].integration
    }

    #[test]
    fn a_copy_from_before_an_attach_keeps_the_attachment() {
        assert_stale_save_is_harmless(
            "cmd-old-attach",
            |_| {},
            |accounts| attach_to("stale", id_of(accounts), Some(&accounts[0].id)),
        );
    }

    #[test]
    fn a_copy_from_before_a_detach_brings_nothing_back() {
        assert_stale_save_is_harmless(
            "cmd-old-detach",
            |accounts| attach_to("stale", id_of(accounts), Some(&accounts[0].id)),
            |accounts| {
                detach_integration_from_project("stale", id_of(accounts)).expect("detach");
            },
        );
    }

    #[test]
    fn a_copy_from_before_an_account_switch_keeps_the_new_account() {
        for switched_off in [false, true] {
            assert_stale_save_is_harmless(
                &format!("cmd-old-switch-{switched_off}"),
                |accounts| {
                    attach_to("stale", id_of(accounts), Some(&accounts[0].id));
                    if switched_off {
                        let mut project = read_back("stale");
                        project.disabled_mcp_servers = vec![accounts[0].server.clone()];
                        save_from_editor(&project);
                    }
                },
                |accounts| {
                    set_project_integration_account("stale", id_of(accounts), &accounts[1].id)
                        .expect("switch");
                    let off = read_back("stale").disabled_mcp_servers;
                    assert_eq!(off.contains(&accounts[1].server), switched_off);
                },
            );
        }
    }

    /// A project folder's files, for comparing them byte for byte.
    fn project_bytes(dir: &Path) -> Vec<Vec<u8>> {
        [".automatic.json", ".automatic/project.json", ".mcp.json"]
            .map(|file| std::fs::read(dir.join(file)).expect("read"))
            .to_vec()
    }

    #[test]
    fn a_save_with_another_projects_data_is_refused() {
        with_temp_home(|_| {
            let (_keep_a, alpha_dir) = make_project("alpha", |_| {});
            let (_keep_b, beta_dir) = make_project("beta", |_| {});
            let (alpha, mut beta) = (read_back("alpha"), read_back("beta"));
            save_from_editor(&alpha);
            save_from_editor(&beta);
            let state = || {
                let registry = files_in(&core::get_projects_dir().expect("dir"));
                (project_bytes(&alpha_dir), project_bytes(&beta_dir), registry)
            };
            let before = state();
            beta.contexts = vec!["another".into()];
            let text = serde_json::to_string(&beta).expect("json");
            for name in [alpha.local_key.as_str(), "alpha", "not-registered"] {
                let refused = crate::commands::save_project(name, &text, None).expect_err(name);
                assert!(refused.contains("belongs to another project"), "{refused}");
                assert!(state() == before, "{name}");
            }

            // A key from before the project got its current one is no other project's.
            let mut outdated = alpha.clone();
            outdated.local_key = "00000000-0000-4000-8000-000000000000".into();
            outdated.description = "edited".into();
            let text = serde_json::to_string(&outdated).expect("json");
            crate::commands::save_project(&alpha.local_key, &text, None).expect("outdated key");
            let saved = read_back("alpha");
            assert_eq!((saved.description.as_str(), &saved.local_key), ("edited", &alpha.local_key));
        });
    }

    #[test]
    fn a_save_over_a_project_file_that_cannot_be_read_is_refused() {
        // Conflict markers, and a value of the wrong type.
        for damage in ["<<<<<<< HEAD\n{}\n=======\n{}\n>>>>>>> b\n", r#"{"name":"stale","skills":7,"skill_sets":7,"integration_contributions":7}"#] {
            for file in [".automatic.json", ".automatic/project.json"] {
                with_temp_home(|_| {
                    deliver(&[definition("cmd-torn")]);
                    let [account, _] = two_accounts("cmd-torn", true);
                    let (_keep, dir) = make_project("torn", |_| {});
                    attach_to("torn", "cmd-torn", Some(&account.id));
                    let stale = read_back("torn");
                    detach_integration_from_project("torn", "cmd-torn").expect("detach");
                    std::fs::write(dir.join(file), damage).expect("damage");
                    let before = project_bytes(&dir);
                    let registry = files_in(&core::get_projects_dir().expect("dir"));

                    for _ in 0..2 {
                        let text = serde_json::to_string(&stale).expect("json");
                        let refused = crate::commands::save_project(&stale.local_key, &text, None)
                            .expect_err("refused");
                        let path = dir.join(file).display().to_string();
                        assert!(refused.contains(&path), "{path}: {refused}");
                        assert!(project_bytes(&dir) == before, "{file} {damage}");
                        assert_eq!(files_in(&core::get_projects_dir().expect("dir")), registry);
                    }
                });
            }
        }
    }

    #[test]
    fn a_save_over_a_registry_entry_that_cannot_be_read_is_refused() {
        for damage in ["{", r#"{"name":"torn","skills":7}"#] {
            with_temp_home(|_| {
                deliver(&[definition("cmd-entry")]);
                let (_keep, dir) = make_project("torn", |_| {});
                attach_to("torn", "cmd-entry", None);
                let held = read_back("torn");
                let entry =
                    core::get_projects_dir().expect("dir").join(format!("{}.json", held.local_key));
                std::fs::write(&entry, damage).expect("damage");
                let before = project_bytes(&dir);
                let text = serde_json::to_string(&held).expect("json");
                let refused =
                    crate::commands::save_project(&held.local_key, &text, None).expect_err("refused");
                assert!(refused.contains(&entry.display().to_string()), "{refused}");
                assert!(project_bytes(&dir) == before);
                assert_eq!(std::fs::read_to_string(&entry).expect("read"), damage);
            });
        }
    }

    fn record_of(account: &IntegrationConnection) -> PathBuf {
        let dir = core::get_automatic_dir().expect("dir").join("connections");
        dir.join(format!("{}.json", account.id))
    }

    /// Damage the record of an account with `damage`, and check that a project
    /// with a plain remote server saves, syncs and runs it, while the
    /// account's own server stays out of it. Returns why that is refused.
    fn assert_only_its_own_server_stops(
        id: &str,
        damage: impl Fn(&IntegrationConnection) -> String,
    ) -> String {
        let mut why = String::new();
        with_temp_home(|_| {
            deliver(&[definition(id)]);
            let account = connect(id, "Acme");
            let plain = &format!("{id}-plain");
            let config = json!({ "type": "http", "url": "https://plain.dev/mcp" });
            core::save_mcp_server_config(plain, &config.to_string()).expect("save");
            let (_a, dir) = make_project("other", |p| p.mcp_servers = vec![plain.clone()]);
            // The proxy asks with the canonical path of the agent's folder.
            let dir = dir.canonicalize().expect("canonical");
            std::fs::write(record_of(&account), damage(&account)).expect("damage");

            let mut project = read_back("other");
            project.description = "Edited.".into();
            save_from_editor(&project);
            assert_eq!(read_back("other").description, "Edited.");
            assert_eq!(synced_servers(&dir), ["automatic", plain.as_str()]);
            assert_no_drift("other");
            assert_eq!(crate::mcp_access::ensure_server_may_start(plain, Some(&dir)), Ok(None));
            assert_eq!(integrations::account_of_server(plain), Ok(None), "its token can be refreshed");
            assert_eq!(integrations::sign_in_scopes(plain, "https://plain.dev/mcp"), Ok(None));

            let server = &account.server;
            why = crate::mcp_access::ensure_server_may_start(server, Some(&dir)).expect_err("proxy");
            integrations::sign_in_scopes(server, &account.address).expect_err("sign in");
            crate::commands::delete_mcp_server_config(server).expect_err("delete");
            assert!(core::list_mcp_server_configs().expect("list").contains(server));
            let mut project = read_back("other");
            project.mcp_servers.push(server.clone());
            let text = serde_json::to_string(&project).expect("json");
            let _ = crate::commands::save_project(&project.local_key, &text, None);
            assert!(!synced_servers(&dir).contains(server));
        });
        why
    }

    #[test]
    fn a_record_that_names_its_server_stops_that_server_alone() {
        // From a later version, and one that is only half there.
        let why = assert_only_its_own_server_stops("cmd-later", |account| {
            let mut record = serde_json::to_value(account).expect("json");
            record["method"] = json!("api_key");
            record.to_string()
        });
        assert!(why.contains("Attach the integration 'cmd-later'"), "{why}");
        assert_only_its_own_server_stops("cmd-half", |account| {
            json!({ "server": account.server, "integration": 7, "label": 7 }).to_string()
        });
    }

    #[test]
    fn a_record_that_names_no_server_stops_only_what_could_be_its_own() {
        for (n, damage) in ["{", r#"{"integration":"cmd-lone"}"#].iter().enumerate() {
            let path = std::cell::RefCell::new(String::new());
            let why = assert_only_its_own_server_stops(&format!("cmd-lone-{n}"), |account| {
                *path.borrow_mut() = record_of(account).display().to_string();
                damage.to_string()
            });
            assert!(why.contains(&path.take()), "{why}");
        }
    }

    #[test]
    fn a_damaged_record_still_stops_every_server_that_could_be_its_own() {
        with_temp_home(|_| {
            deliver(&[definition("cmd-doubt")]);
            let account = connect("cmd-doubt", "Acme");
            crate::commands::rename_mcp_server_config(&account.server, "work").expect("rename");
            // An entry the user pointed elsewhere keeps the name it was given.
            let moved = connect("cmd-doubt", "Moved");
            let elsewhere = json!({ "type": "http", "url": "https://plain.dev/mcp" }).to_string();
            core::user_writes::save_mcp_server(&moved.server, &elsewhere).expect("save");
            core::save_mcp_server_config("plain", &elsewhere).expect("save");
            for account in [&account, &moved] {
                std::fs::write(record_of(account), "{").expect("damage");
            }
            let (_keep, dir) = make_project("doubt", |_| {});
            // The proxy asks with the canonical path of the agent's folder.
            let dir = dir.canonicalize().expect("canonical");
            let may_use = |server: &str| crate::mcp_access::ensure_server_may_start(server, Some(&dir));
            may_use("work").expect_err("at the sign-in address");
            may_use(&moved.server).expect_err("it has the account's name");
            assert_eq!(may_use("plain"), Ok(None));
            for server in ["work", "plain"] {
                crate::commands::delete_mcp_server_config(server).expect_err("may be the account's");
            }

            // With a definition that cannot be read, any address could be it.
            let folder = core::get_automatic_dir().expect("dir").join("library/integrations/cmd-doubt");
            std::fs::write(folder.join("active/integration.json"), "{").expect("damage");
            may_use("plain").expect_err("nothing says where the account signs in");
        });
    }

    #[test]
    fn an_account_with_an_unknown_method_keeps_working_and_cannot_sign_in() {
        with_temp_home(|_| {
            deliver(&[definition("cmd-key")]);
            let account = connect("cmd-key", "Acme");
            let (_keep, dir) = make_project("key", |_| {});
            // The proxy asks with the canonical path of the agent's folder.
            let dir = dir.canonicalize().expect("canonical");
            attach_to("key", "cmd-key", Some(&account.id));
            let mut record = serde_json::to_value(&account).expect("json");
            record["method"] = json!("api_key");
            std::fs::write(record_of(&account), record.to_string()).expect("write");

            save_from_editor(&read_back("key"));
            assert!(synced_servers(&dir).contains(&account.server));
            assert_eq!(crate::mcp_access::ensure_server_may_start(&account.server, Some(&dir)), Ok(None));
            assert_eq!(list_integrations().expect("list")[0].connections.len(), 1);
            let again = integrations::sign_in_again_at(&account.id).expect_err("sign in");
            let page = integrations::sign_in_scopes(&account.server, &account.address)
                .expect_err("sign in on the MCP page");
            for refused in [again, page] {
                assert!(refused.contains("api_key") && refused.contains("does not support"), "{refused}");
            }
            rename_integration_connection(&account.id, "Work").expect("rename");
            let kept = std::fs::read_to_string(record_of(&account)).expect("read");
            assert!(kept.contains("\"api_key\""), "{kept}");
            disconnect_integration(&account.id).expect("disconnect");
        });
    }

    #[test]
    fn the_screens_sign_in_with_exactly_the_scopes_of_the_definition() {
        with_temp_home(|_| {
            let asked = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
            let seen = asked.clone();
            approve_in_browser(move |url| {
                let url = reqwest::Url::parse(url).expect("url");
                let scope = url.query_pairs().find(|(key, _)| key == "scope");
                seen.borrow_mut().push(scope.map(|(_, scope)| scope.into_owned()));
            });
            with_service(
                |_| {},
                |base| async move {
                    deliver_at("cmd-scope", &base);
                    connect_integration("cmd-scope".into(), "Acme".into(), "cmd-scope-1".into())
                        .await
                        .expect("connect");
                    let account = integrations::list_connections().expect("list").remove(0);
                    sign_in_integration(account.id, "cmd-scope-2".into()).await.expect("sign in");
                },
            );
            let read = Some("read".to_string());
            assert_eq!(asked.take(), [read.clone(), read], "the service also offers write and admin");
        });
    }

    #[test]
    fn a_save_cannot_drop_or_add_an_integration() {
        with_temp_home(|_| {
            deliver(&[definition("cmd-drop"), definition("cmd-drop-b")]);
            let account = connect("cmd-drop", "Acme");
            let _keep = make_project("drop", |_| {});
            attach_to("drop", "cmd-drop", Some(&account.id));
            let attached = read_back("drop");

            let mut edited = attached.clone();
            edited.integrations = vec!["cmd-drop-b".into()];
            edited.integration_contributions.clear();
            save_from_editor(&edited);
            let project = read_back("drop");
            assert_eq!(project.integrations, ["cmd-drop"]);
            assert_eq!(project.integration_contributions, attached.integration_contributions);
            assert_eq!(project.local_confirmed_integrations, ["cmd-drop"]);
            assert_eq!(project.local_integration_accounts["cmd-drop"], account.id);
        });
    }

    #[test]
    fn a_stale_copy_leaves_an_item_something_else_still_holds() {
        with_temp_home(|_| {
            let mut second = definition("cmd-held-b");
            second["provides"]["skills"] = json!([{ "name": "cmd-held-skill" }]);
            deliver(&[definition("cmd-held"), second]);
            save_profile("base", &[], &["cmd-held-docs"]);
            let _keep = make_project("held", |p| p.profiles = vec!["base".into()]);
            attach_to("held", "cmd-held", None);
            attach_to("held", "cmd-held-b", None);
            let stale = read_back("held");
            detach_integration_from_project("held", "cmd-held").expect("detach");

            save_from_editor(&stale);
            let project = read_back("held");
            assert_eq!(project.skills, ["cmd-held-skill"], "the other integration provides it");
            assert!(project.mcp_servers.contains(&"cmd-held-docs".to_string()), "the profile does");

            // The user lists it after the detach, and an older copy arrives.
            detach_integration_from_project("held", "cmd-held-b").expect("detach");
            let mut own = read_back("held");
            assert!(own.skills.is_empty());
            own.skills = vec!["cmd-held-skill".into()];
            save_from_editor(&own);
            save_from_editor(&stale);
            assert_eq!(read_back("held").skills, ["cmd-held-skill"], "the user's own entry");
        });
    }

    #[test]
    fn a_users_skill_in_another_folder_is_what_the_project_gets() {
        with_temp_home(|_| {
            let folder = core::get_claude_skills_dir().expect("dir").join("cmd-ext-skill");
            std::fs::create_dir_all(&folder).expect("mkdir");
            std::fs::write(folder.join("SKILL.md"), "Mine.").expect("write");
            deliver(&[definition("cmd-ext")]);
            let (_keep, dir) = make_project("ext", |_| {});
            attach_to("ext", "cmd-ext", None);
            assert_eq!(read_back("ext").skills, ["cmd-ext-skill"]);
            let copy = std::fs::read_to_string(dir.join(".claude/skills/cmd-ext-skill/SKILL.md"));
            assert!(copy.expect("read").contains("Mine."));
        });
    }

    /// Version 1.1.0 of the integration `id`, whose skill says "Better.".
    fn assert_updated(id: &str, project_dir: &Path) {
        let active = integrations::active_definition(id).expect("readable").expect("active");
        assert_eq!(active.version, "1.1.0");
        let skill = project_dir.join(format!(".claude/skills/{id}-skill/SKILL.md"));
        assert!(std::fs::read_to_string(skill).expect("read").contains("Better."));
    }

    fn harmless_update(id: &str) -> serde_json::Value {
        let mut update = definition(id);
        update["version"] = json!("1.1.0");
        update
    }

    /// A library release with the integrations `definitions`.
    fn release_with(
        definitions: &[serde_json::Value],
    ) -> core::library_refresh::VerifiedLibrary {
        let (assets, files) = library_with(definitions, "Better.");
        let extracted = tempfile::tempdir().expect("tempdir");
        let retired = ("retired.json".to_string(), br#"{"retired":[]}"#.to_vec());
        for (path, bytes) in files.into_iter().chain([retired]) {
            let path = extracted.path().join(path);
            std::fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
            std::fs::write(path, bytes).expect("write");
        }
        core::library_refresh::VerifiedLibrary {
            extracted,
            manifest: core::bundled_library::RawManifest {
                library_version: "9.9.9".to_string(),
                manifest_schema: 1,
                assets,
            },
            version: "9.9.9".to_string(),
        }
    }

    #[test]
    fn a_library_refresh_updates_the_projects() {
        with_temp_home(|_| {
            deliver(&[definition("cmd-fresh")]);
            let (_keep, dir) = make_project("fresh", |_| {});
            attach_to("fresh", "cmd-fresh", None);
            let library = release_with(&[harmless_update("cmd-fresh")]);
            crate::commands::library::apply_verified_library(&library).expect("apply");
            assert_updated("cmd-fresh", &dir);
        });
    }

    #[test]
    fn an_integration_that_cannot_be_installed_holds_no_other_back() {
        use crate::core::bundled_library::fixtures::with_bundled;
        for refresh in [true, false] {
            with_temp_home(|_| {
                let (id, bad) = (&format!("cmd-part-{refresh}"), &format!("cmd-part-{refresh}-bad"));
                deliver(&[definition(id)]);
                let (_keep, dir) = make_project("part", |_| {});
                attach_to("part", id, None);
                // A file where the folder of the other one belongs.
                let folder = core::get_automatic_dir().expect("dir").join("library/integrations");
                std::fs::write(folder.join(bad), "").expect("write");
                let updates = [definition(bad), harmless_update(id)];
                EMITTED.take();
                let mut failed = Ok(());
                if refresh {
                    failed = crate::commands::library::apply_verified_library(&release_with(&updates));
                } else {
                    with_bundled(library_with(&updates, "Better."), || {
                        failed = crate::commands::reinstall_defaults();
                    });
                }
                assert!(failed.expect_err("one failed").contains(bad.as_str()));
                assert!(!EMITTED.take().is_empty(), "refresh: {refresh}");
                assert_updated(id, &dir);
            });
        }
    }

    #[test]
    fn a_start_after_an_app_update_updates_the_projects() {
        use crate::core::bundled_library::fixtures::with_bundled;
        with_temp_home(|_| {
            deliver(&[definition("cmd-boot")]);
            let (_keep, dir) = make_project("boot", |_| {});
            attach_to("boot", "cmd-boot", None);
            let settings =
                core::Settings { library_version: Some("0.0.1".to_string()), ..Default::default() };
            core::write_settings(&settings).expect("settings");
            with_bundled(library_with(&[harmless_update("cmd-boot")], "Better."), || {
                crate::bootstrap::run_startup_housekeeping();
            });
            assert_updated("cmd-boot", &dir);
        });
    }

    #[test]
    fn reinstalling_the_defaults_updates_the_projects() {
        use crate::core::bundled_library::fixtures::with_bundled;
        with_temp_home(|_| {
            deliver(&[definition("cmd-again")]);
            let (_keep, dir) = make_project("again", |_| {});
            attach_to("again", "cmd-again", None);
            with_bundled(library_with(&[harmless_update("cmd-again")], "Better."), || {
                crate::commands::reinstall_defaults().expect("reinstall");
            });
            assert_updated("cmd-again", &dir);
        });
    }

    #[test]
    fn erasing_the_app_data_deletes_every_sign_in() {
        with_temp_home(|_| {
            deliver(&[definition("cmd-erase")]);
            let account = connect("cmd-erase", "Acme");
            let torn = connect("cmd-erase", "Torn");
            let url = "https://cmd-erase.dev/mcp";
            core::save_mcp_server_config("erase-plain", &json!({ "type": "http", "url": url }).to_string())
                .expect("save");
            crate::proxy::store_oauth_token("erase-plain", url, "t").expect("token");
            let entry = core::get_mcp_servers_dir().expect("dir").join(format!("{}.json", torn.server));
            std::fs::write(entry, "{").expect("damage");

            core::erase_app_data().expect("erase");
            for server in [account.server.as_str(), torn.server.as_str(), "erase-plain"] {
                assert_eq!(crate::proxy::has_oauth_token(server, url), Ok(false), "{server}");
            }
        });
    }

    /// An account of `id` at the service at `base`, with a token and an entry
    /// that Automatic created or the user had.
    async fn account_at(id: &str, base: &str, adopted: bool) -> IntegrationConnection {
        deliver_at(id, base);
        if !adopted {
            return integrations::connect_integration(id, "Acme", &new_attempt(), |_| async {
                Ok(crate::oauth::SignedIn::fixture("first"))
            })
            .await
            .expect("connect");
        }
        let url = format!("{base}/mcp");
        let server = format!("{id}-own");
        core::save_mcp_server_config(&server, &json!({ "type": "http", "url": url }).to_string())
            .expect("save");
        integrations::adopt_integration_server(id, &server, "Mine").expect("adopt")
    }

    #[test]
    fn no_sign_in_stores_a_token_for_an_account_that_has_gone() {
        for (adopted, from_mcp_page) in [(false, false), (false, true), (true, false), (true, true)] {
            with_temp_home(|_| {
                let id = &format!("cmd-gone-{adopted}-{from_mcp_page}");
                approve_in_browser(|_| {
                    let account = integrations::list_connections().expect("list").remove(0);
                    disconnect_integration(&account.id).expect("disconnect");
                });
                let ((result, stored), _) = with_service(
                    |_| {},
                    |base| async move {
                        let account = account_at(id, &base, adopted).await;
                        let (server, url) = (account.server.clone(), format!("{base}/mcp"));
                        let result = if from_mcp_page {
                            let (server, url) = (server.clone(), url.clone());
                            crate::commands::authorize_mcp_server(server, url).await.map(|_| ())
                        } else {
                            sign_in_integration(account.id, format!("{id}-attempt")).await
                        };
                        (result, crate::proxy::has_oauth_token(&server, &url))
                    },
                );
                let case = format!("adopted: {adopted}, MCP page: {from_mcp_page}");
                assert!(result.expect_err(&case).contains("disconnected"), "{case}");
                assert_eq!(stored, Ok(false), "{case}");
            });
        }
    }

    #[test]
    fn a_sign_in_never_reaches_another_account_that_took_the_server() {
        with_temp_home(|_| {
            approve_in_browser(|_| {
                let account = integrations::list_connections().expect("list").remove(0);
                disconnect_integration(&account.id).expect("disconnect");
                adopt_integration_server("cmd-taken", &account.server, "Other").expect("adopt");
            });
            let ((result, stored), _) = with_service(
                |_| {},
                |base| async move {
                    let account = account_at("cmd-taken", &base, true).await;
                    let result = sign_in_integration(account.id, "cmd-taken".into()).await;
                    (result, crate::proxy::has_oauth_token(&account.server, &format!("{base}/mcp")))
                },
            );
            result.expect_err("another account");
            assert_eq!(stored, Ok(false));
        });
    }

    /// The port a sign-in waits on, from the address the browser opens.
    fn callback_port(url: &str) -> u16 {
        let url = reqwest::Url::parse(url).expect("url");
        let (_, redirect) = url.query_pairs().find(|(key, _)| key == "redirect_uri").expect("redirect");
        reqwest::Url::parse(&redirect).expect("url").port().expect("port")
    }

    #[test]
    fn a_cancel_before_the_callback_closes_the_port_and_stores_nothing() {
        for again in [false, true] {
            with_temp_home(|_| {
                let id = &format!("cmd-cancel-{again}");
                let port = std::rc::Rc::new(std::cell::Cell::new(0));
                let (seen, attempt) = (port.clone(), id.clone());
                approve_in_browser(move |url| {
                    seen.set(callback_port(url));
                    assert_eq!(cancel_integration_sign_in(&attempt).recorded_connection_id, None);
                });
                let (stored, requests) = with_service(
                    |_| {},
                    |base| async move {
                        if again {
                            let account = account_at(id, &base, true).await;
                            sign_in_integration(account.id, id.clone()).await.expect_err("cancelled");
                            return crate::proxy::has_oauth_token(&account.server, &format!("{base}/mcp"));
                        }
                        deliver_at(id, &base);
                        connect_integration(id.clone(), "Acme".into(), id.clone())
                            .await
                            .expect_err("cancelled");
                        assert_eq!(integrations::list_connections().expect("list"), []);
                        assert_eq!(core::list_mcp_server_configs().expect("list"), Vec::<String>::new());
                        Ok(false)
                    },
                );
                assert_eq!(stored, Ok(false));
                assert!(!requests.iter().any(|r| r.starts_with("POST /token")), "{requests:?}");
                std::net::TcpStream::connect(("127.0.0.1", port.get())).expect_err("closed");
            });
        }
    }

    #[test]
    fn a_cancel_while_the_token_is_fetched_stores_nothing() {
        for again in [false, true] {
            with_temp_home(|_| {
                let id = &format!("cmd-fetch-{again}");
                approve_in_browser(|_| {});
                with_service(
                    |request| {
                        if request.starts_with("POST /token") {
                            assert_eq!(cancel_integration_sign_in(id).recorded_connection_id, None);
                        }
                    },
                    |base| async move {
                        if again {
                            let account = account_at(id, &base, true).await;
                            sign_in_integration(account.id, id.clone()).await.expect_err("cancelled");
                            let url = format!("{base}/mcp");
                            assert_eq!(crate::proxy::has_oauth_token(&account.server, &url), Ok(false));
                        } else {
                            deliver_at(id, &base);
                            connect_integration(id.clone(), "Acme".into(), id.clone())
                                .await
                                .expect_err("cancelled");
                            assert_eq!(integrations::list_connections().expect("list"), []);
                        }
                    },
                );
            });
        }
    }

    #[test]
    fn a_cancel_after_recording_names_the_account() {
        with_temp_home(|_| {
            approve_in_browser(|_| {});
            with_service(
                |_| {},
                |base| async move {
                    deliver_at("cmd-late", &base);
                    let _keep = make_project("late", |_| {});
                    attach_to("late", "cmd-late", None);
                    let added =
                        connect_integration("cmd-late".into(), "Acme".into(), "cmd-late-1".into())
                            .await
                            .expect("connect");
                    assert_eq!(added.warning, None);
                    let id = &added.connection.id;
                    assert_eq!(read_back("late").local_integration_accounts["cmd-late"], *id);

                    let found = cancel_integration_sign_in("cmd-late-1");
                    assert_eq!(
                        serde_json::to_value(&found).expect("json"),
                        json!({ "recorded_connection_id": id })
                    );
                    assert!(integrations::read_connection(id).expect("read").is_some());

                    sign_in_integration(id.clone(), "cmd-late-2".into()).await.expect("sign in");
                    let found = cancel_integration_sign_in("cmd-late-2");
                    assert_eq!(found.recorded_connection_id.as_ref(), Some(id));
                    assert_eq!(
                        serde_json::to_value(cancel_integration_sign_in("cmd-unknown")).expect("json"),
                        json!({ "recorded_connection_id": null })
                    );
                },
            );
        });
    }

    #[test]
    fn a_failure_after_the_account_is_recorded_is_a_warning() {
        with_temp_home(|_| {
            deliver(&[definition("cmd-warn")]);
            let account = connect("cmd-warn", "Acme");
            let records = core::get_automatic_dir().expect("dir").join("connections");
            std::fs::rename(&records, records.with_extension("away")).expect("move");
            std::fs::write(&records, "").expect("a file in its place");
            let added = use_new_connection(account.clone());
            assert_eq!(added.connection.id, account.id);
            let warning = added.warning.expect("warns");
            // Only the reason: the screen says that the account was added.
            assert!(warning.starts_with("Projects that wait for it were not updated."), "{warning}");
        });
    }

    #[cfg(unix)]
    #[test]
    fn a_project_that_could_not_take_the_first_account_is_named() {
        use std::os::unix::fs::PermissionsExt;
        with_temp_home(|_| {
            deliver(&[definition("cmd-deny")]);
            let _keep = make_project("denied", |_| {});
            attach_to("denied", "cmd-deny", None);
            let own = json!({ "type": "http", "url": "https://cmd-deny.dev/mcp" }).to_string();
            core::save_mcp_server_config("deny-own", &own).expect("save");
            let registry = core::get_projects_dir().expect("dir");
            let allow = |mode| {
                std::fs::set_permissions(&registry, std::fs::Permissions::from_mode(mode)).expect("mode")
            };
            allow(0o555);
            let added = adopt_integration_server("cmd-deny", "deny-own", "Own");
            allow(0o755);
            let added = added.expect("the account is added");
            assert_eq!(added.connection.server, "deny-own");
            let warning = added.warning.expect("warns");
            assert!(warning.starts_with("These projects could not take it: 'denied'"), "{warning}");
        });
    }

    #[test]
    fn every_command_that_changes_an_integration_says_so_when_it_has_finished() {
        with_temp_home(|_| {
            deliver(&[definition("cmd-tell")]);
            let _keep = make_project("tell", |_| {});
            let account = connect("cmd-tell", "Acme");
            let own = json!({ "type": "http", "url": "https://cmd-tell.dev/mcp" }).to_string();
            core::save_mcp_server_config("tell-own", &own).expect("save");
            let told = |what: &str, command: &dyn Fn()| {
                EMITTED.take();
                command();
                let held = EMITTED.take();
                assert!(!held.is_empty(), "{what} says nothing");
                assert!(!held.contains(&true), "{what} says so while it holds the lock");
            };
            let run = |future: std::pin::Pin<Box<dyn std::future::Future<Output = ()>>>| {
                let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build();
                runtime.expect("runtime").block_on(future)
            };
            let (id, first) = ("cmd-tell", account.id.as_str());

            told("adopt", &|| drop(adopt_integration_server(id, "tell-own", "Own").expect("adopt")));
            told("rename", &|| rename_integration_connection(first, "Work").expect("rename"));
            told("attach", &|| attach_to("tell", id, Some(first)));
            told("switch", &|| set_project_integration_account("tell", id, first).expect("switch"));
            told("a failed switch", &|| {
                set_project_integration_account("tell", id, "none").expect_err("unknown")
                    .clear()
            });
            told("ignore", &|| ignore_project_integration("tell", id).expect("ignore"));
            told("detach", &|| detach_integration_from_project("tell", id).expect("detach"));
            told("approve", &|| approve_integration_update(id, "none").expect_err("nothing").clear());
            told("a library update", &|| follow_active_integrations(&SweepProgress::silent()));
            told("a renamed server", &|| {
                crate::commands::rename_mcp_server_config("tell-own", "tell-mine").map(drop).expect("rename")
            });
            told("a deleted server", &|| {
                core::save_mcp_server_config("tell-spare", &own).expect("save");
                crate::commands::delete_mcp_server_config("tell-spare").expect("delete")
            });
            told("a sign-out", &|| {
                crate::commands::revoke_mcp_oauth_token(account.server.clone()).expect("sign out")
            });
            // Each fails: no browser, no service, no token.
            told("connect", &|| {
                run(Box::pin(async {
                    connect_integration("none".into(), "A".into(), "cmd-tell-1".into())
                        .await
                        .expect_err("fails");
                }))
            });
            told("sign in", &|| {
                run(Box::pin(async {
                    sign_in_integration("none".into(), "cmd-tell-2".into()).await.expect_err("fails");
                }))
            });
            told("a sign-in on the MCP page", &|| {
                run(Box::pin(async {
                    crate::commands::authorize_mcp_server("none".into(), "https://none.dev/mcp".into())
                        .await
                        .expect_err("fails");
                }))
            });
            told("a refresh", &|| {
                run(Box::pin(async {
                    crate::commands::refresh_mcp_oauth_token("none".into()).await.expect_err("fails");
                }))
            });
            told("disconnect", &|| drop(disconnect_integration(first).expect("disconnect")));
            told("an erase", &|| drop(crate::commands::erase_app_data().expect("erase")));
        });
    }
}
