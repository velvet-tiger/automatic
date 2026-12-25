//! What an attached integration gives a project.
//!
//! `Project::integrations` is committed, so a repository can name any
//! integration. One is applied only once this checkout confirmed it, and only
//! this machine knows which account it uses. Both live in the registry
//! pointer, as `core::profile_confirmation` explains.
//!
//! Records work as they do for profiles, with one difference: several
//! integrations, and a profile, may record the same item. It stays until the
//! last of them stops providing it.

use super::connections::{
    connection_using_server, connections_of, created_accounts, has_usable_server, read_connection,
    IntegrationConnection,
};
use super::definition::{is_valid_integration_id, IntegrationDefinition};
use super::items::{same_name, shared_server_entries, usable_skill};
use super::store::active_definition;
use crate::core::{
    get_rules_dir, ProfileContribution, ProfileResourceKind, Project, ProjectProfile,
};

/// Ids in `project.integrations` that this checkout has not confirmed.
fn is_unconfirmed(project: &Project, id: &str) -> bool {
    !project.local_confirmed_integrations.iter().any(|confirmed| confirmed == id)
}

/// Unconfirmed ids this machine has an integration for. One it does not have
/// is left out: there is nothing to attach.
pub(crate) fn pending_integration_ids(project: &Project) -> Vec<String> {
    project
        .integrations
        .iter()
        .filter(|id| is_unconfirmed(project, id) && is_available(id))
        .cloned()
        .collect()
}

fn is_available(id: &str) -> bool {
    active_definition(id).is_ok_and(|definition| definition.is_some())
}

/// The account `project` uses for `definition`: the one chosen on this
/// machine, while it is still connected and its server still points at the
/// integration. `None` means "Needs connecting". No other account stands in.
pub fn project_account(
    project: &Project,
    definition: &IntegrationDefinition,
) -> Result<Option<IntegrationConnection>, String> {
    let Some(chosen) = project.local_integration_accounts.get(&definition.id) else {
        return Ok(None);
    };
    let Some(connection) = read_connection(chosen)? else {
        return Ok(None);
    };
    let usable =
        connection.integration == definition.id && has_usable_server(&connection, definition)?;
    Ok(usable.then_some(connection))
}

/// Refuse `account` unless it is a connected account of the integration `id`.
pub fn ensure_account_of(id: &str, account: &str) -> Result<(), String> {
    if connections_of(id)?.iter().any(|connection| connection.id == account) {
        return Ok(());
    }
    Err("That account is not connected to this integration.".to_string())
}

/// The servers among `names` that `project` lists and may not use: Automatic
/// created each for an account, and this checkout has not confirmed the
/// integration with that account. The committed list can name any server, so
/// it is not enough on its own.
pub(crate) fn servers_needing_attachment(
    project: &Project,
    names: &[&str],
) -> Result<Vec<String>, String> {
    if names.is_empty() {
        return Ok(Vec::new());
    }
    let refused: Vec<String> = created_accounts(names)?
        .into_iter()
        .filter(|account| {
            is_unconfirmed(project, &account.integration)
                || project.local_integration_accounts.get(&account.integration) != Some(&account.id)
        })
        .map(|account| account.server)
        .collect();
    Ok(names
        .iter()
        .filter(|name| refused.iter().any(|server| same_name(server, name)))
        .map(|name| name.to_string())
        .collect())
}

/// What an integration gives a project now.
struct Wanted {
    items: ProfileContribution,
    /// The server of the project's account, which is also in `items`.
    account_server: Option<String>,
}

/// Everything `definition` gives `project` now. Only items that are there:
/// one the user deleted is not put back into projects.
fn wanted_items(project: &Project, definition: &IntegrationDefinition) -> Result<Wanted, String> {
    let rules_dir = get_rules_dir()?;
    let mut mcp_servers = shared_server_entries(definition)?;
    let account_server = project_account(project, definition)?.map(|account| account.server);
    mcp_servers.extend(account_server.clone());
    let mut skills = Vec::new();
    for skill in &definition.provides.skills {
        skills.extend(usable_skill(&skill.name)?);
    }
    let items = ProfileContribution {
        skills,
        rules: definition
            .provides
            .rules
            .iter()
            .filter(|rule| rules_dir.join(format!("{}.json", rule)).is_file())
            .cloned()
            .collect(),
        mcp_servers,
        ..ProfileContribution::default()
    };
    Ok(Wanted { items, account_server })
}

/// Bring `project`'s lists in step with its integrations. Returns whether
/// anything changed. `profiles` are the profiles this checkout applies.
///
/// `reconcile_project_profiles` calls this last, so every path that
/// reconciles profiles runs it too. An integration that is pending, missing
/// or unreadable keeps what it recorded, as a profile does.
pub(crate) fn reconcile_project_integrations(
    project: &mut Project,
    profiles: &[ProjectProfile],
) -> bool {
    let mut changed = drop_confirmed_duplicates(project);

    let detached: Vec<String> = project
        .integration_contributions
        .keys()
        .filter(|id| !project.integrations.contains(id))
        .cloned()
        .collect();
    for id in detached {
        let record = project.integration_contributions.remove(&id).unwrap_or_default();
        for (kind, item) in items_of(&record) {
            release(project, profiles, kind, &item);
        }
        changed = true;
    }

    for id in project.integrations.clone() {
        if !is_valid_integration_id(&id) || is_unconfirmed(project, &id) {
            continue;
        }
        let wanted = active_definition(&id).and_then(|definition| {
            definition.map(|definition| wanted_items(project, &definition)).transpose()
        });
        match wanted {
            Ok(Some(wanted)) => changed |= apply(project, profiles, &id, &wanted),
            Ok(None) => {}
            Err(e) => eprintln!("[automatic] skipped '{}' on '{}': {}", id, project.name, e),
        }
    }

    if project.file_rules.get("_project").is_some_and(Vec::is_empty) {
        project.file_rules.remove("_project");
    }
    changed
}

/// Drop repeated ids. A pending one is dropped in memory only, so a sweep
/// does not rewrite a committed config this checkout has not accepted.
fn drop_confirmed_duplicates(project: &mut Project) -> bool {
    let confirmed = project.local_confirmed_integrations.clone();
    let mut seen = std::collections::HashSet::new();
    let mut changed = false;
    project.integrations.retain(|id| {
        let first = seen.insert(id.clone());
        changed |= !first && confirmed.contains(id);
        first
    });
    changed
}

fn items_of(record: &ProfileContribution) -> Vec<(ProfileResourceKind, String)> {
    ProfileResourceKind::ALL
        .into_iter()
        .flat_map(|kind| kind.contribution(record).iter().map(move |item| (kind, item.clone())))
        .collect()
}

/// Make `id`'s record and the project's lists match `wanted`.
fn apply(
    project: &mut Project,
    profiles: &[ProjectProfile],
    id: &str,
    wanted: &Wanted,
) -> bool {
    let Wanted { items: wanted, account_server } = wanted;
    let previous = project.integration_contributions.remove(id).unwrap_or_default();
    let mut changed = false;
    // Whether the server of the account it used before was switched off.
    let mut account_was_off = false;
    for (kind, item) in items_of(&previous) {
        if !kind.contains(kind.contribution(wanted), &item) {
            let was_off = kind == ProfileResourceKind::McpServer
                && kind.contains(&project.disabled_mcp_servers, &item)
                && connection_using_server(&item)
                    .is_ok_and(|account| account.is_some_and(|a| a.integration == id));
            account_was_off |= release(project, profiles, kind, &item) && was_off;
            changed = true;
        }
    }

    let mut next = ProfileContribution::default();
    for (kind, item) in items_of(wanted) {
        let list = kind.project_list_mut(project);
        // The project's own spelling, so the record equals the list entry.
        let entry = match list.iter().find(|entry| kind.same(entry, &item)) {
            Some(existing) => existing.clone(),
            None => {
                list.push(item.clone());
                changed = true;
                // The account changed on a server the user had switched off.
                if kind == ProfileResourceKind::McpServer
                    && account_was_off
                    && account_server.as_ref() == Some(&item)
                {
                    project.disabled_mcp_servers.push(item.clone());
                }
                item
            }
        };
        kind.contribution_mut(&mut next).push(entry);
    }

    changed |= next != previous;
    if !next.is_empty() {
        project.integration_contributions.insert(id.to_string(), next);
    }
    changed
}

/// Take `item` out of the project unless something else still provides it.
/// Returns whether it was taken out. The caller has already removed the
/// record that held it.
fn release(
    project: &mut Project,
    profiles: &[ProjectProfile],
    kind: ProfileResourceKind,
    item: &str,
) -> bool {
    let provided = is_recorded(project, kind, item)
        || project
            .profile_contributions
            .values()
            .any(|record| kind.contains(kind.contribution(record), item))
        || profiles.iter().any(|profile| kind.contains(kind.profile_list(profile), item));
    if provided {
        return false;
    }
    kind.project_list_mut(project).retain(|entry| !kind.same(entry, item));
    if kind == ProfileResourceKind::McpServer {
        project.disabled_mcp_servers.retain(|entry| !kind.same(entry, item));
    }
    true
}

/// Give `incoming`, a copy a save carries, the integrations `stored` has.
/// Only the integration commands change them, and the copy may be from before
/// one of those ran.
///
/// An item the copy's own records name and the stored ones do not came from
/// the copy, so it leaves the lists, unless something else provides it or the
/// stored project lists it too. The reconcile that follows adds what the copy
/// does not know of yet. Reads no file.
pub(crate) fn keep_stored_integrations(incoming: &mut Project, stored: &Project) {
    incoming.integrations = stored.integrations.clone();
    let records = stored.integration_contributions.clone();
    let stale = std::mem::replace(&mut incoming.integration_contributions, records);

    let mut stored = stored.clone();
    for (kind, item) in stale.values().flat_map(items_of) {
        if !kind.contains(kind.project_list_mut(&mut stored), &item) {
            // No profiles: the reconcile puts back what an attached one lists.
            release(incoming, &[], kind, &item);
        }
    }

    // A server the copy does not know of cannot be switched off in it.
    let kind = ProfileResourceKind::McpServer;
    for server in stored.integration_contributions.values().flat_map(|r| &r.mcp_servers) {
        if kind.contains(&stored.disabled_mcp_servers, server)
            && !kind.contains(&incoming.mcp_servers, server)
            && !kind.contains(&incoming.disabled_mcp_servers, server)
        {
            incoming.disabled_mcp_servers.push(server.clone());
        }
    }
}

/// Whether an attached integration records `item`, so a profile that stops
/// providing it must leave it. A pending or missing one counts: its record
/// stays until this checkout decides.
pub(crate) fn is_recorded(project: &Project, kind: ProfileResourceKind, item: &str) -> bool {
    project
        .integration_contributions
        .iter()
        .filter(|(id, _)| project.integrations.contains(id))
        .any(|(_, record)| kind.contains(kind.contribution(record), item))
}

/// The attached integrations that provide the server `server` to `project`.
pub fn integrations_providing_mcp_server(project: &Project, server: &str) -> Vec<String> {
    let kind = ProfileResourceKind::McpServer;
    project
        .integration_contributions
        .iter()
        .filter(|(id, _)| project.integrations.contains(id))
        .filter(|(_, record)| kind.contains(kind.contribution(record), server))
        .map(|(id, _)| id.clone())
        .collect()
}

/// Attach `id` to the in-memory `project` with `account`, accept it and
/// reconcile. The caller saves the project, and then records the decision
/// with `confirm_project_integration`, so a failure in between leaves the id
/// pending.
pub fn attach_integration(project: &mut Project, id: &str, account: Option<&str>) {
    if !project.integrations.iter().any(|attached| attached == id) {
        project.integrations.push(id.to_string());
    }
    if is_unconfirmed(project, id) {
        project.local_confirmed_integrations.push(id.to_string());
    }
    match account {
        Some(account) => {
            project.local_integration_accounts.insert(id.to_string(), account.to_string());
        }
        None => {
            project.local_integration_accounts.remove(id);
        }
    }
    crate::core::reconcile_project_profiles(project);
}

/// Take `id` off the in-memory `project`, with everything only it provides.
/// Returns `false` when the project neither attaches nor records it.
///
/// Reconciles first, like `release_profile`: a checkout with no record yet
/// would otherwise keep the entries.
pub fn release_integration(project: &mut Project, id: &str) -> bool {
    let attached = project.integrations.iter().any(|other| other == id);
    if !attached && !project.integration_contributions.contains_key(id) {
        return false;
    }
    if attached {
        crate::core::reconcile_project_profiles(project);
    }
    project.integrations.retain(|other| other != id);
    project.local_integration_accounts.remove(id);
    crate::core::reconcile_project_profiles(project);
    true
}
