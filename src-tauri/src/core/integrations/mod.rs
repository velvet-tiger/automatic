//! Integrations: one card for an outside service, holding its MCP servers,
//! its sign-in and the skills that go with it.
//!
//! - `definition` reads and checks an `integration.json`.
//! - `store` keeps two copies of each one. The library writes the available
//!   copy. Everything else uses the active copy, and an update that widens
//!   access waits for the user before it becomes active.
//! - `items` puts the skills and open servers of one in the library.
//! - `connections` records the accounts, one signed-in library server each.
//! - `api_keys` records the accounts that sign in with a pasted API key.
//! - `attempts` lets the user cancel a sign-in.
//! - `attachment` works out what one gives a project.
//! - `view` is what the interface shows.
//!
//! A library release holds the definitions, so there may be none at all.

mod api_keys;
mod attachment;
mod attempts;
mod connections;
mod definition;
mod items;
mod store;
mod view;

pub(crate) use api_keys::load_account_key;
#[cfg(test)]
pub(crate) use api_keys::forget_known_key;
pub use api_keys::{
    add_key_account, list_key_accounts, read_key_account, remove_key_account, replace_account_key,
    ApiKey, ApiKeyError, DamagedKeyAccount, KeyAccount, KeyAccounts, KeyOwner, NamedId,
};
pub use attachment::{
    attach_integration, ensure_account_of, integrations_providing_mcp_server, project_account,
    release_integration,
};
pub use attempts::{cancel_sign_in, SignInAttempt};
pub(crate) use attachment::{
    is_recorded, keep_stored_integrations, pending_integration_ids,
    reconcile_project_integrations, servers_needing_attachment,
};
pub(crate) use connections::{
    account_of_server, created_account, created_accounts, forget_every_sign_in,
};
pub use connections::{
    adopt_integration_server, adoptable_servers, connect_integration,
    connections_of, disconnect_integration, integration_guarding_server, list_connections,
    read_connection, rename_integration_connection, sign_in_again_at, sign_in_scopes,
    IntegrationConnection, SignInRequest,
};
pub use definition::{
    is_valid_integration_id, DefinedServer, DefinedSkill, IntegrationDefinition, Provides, SignIn,
    SignInMethod,
};
pub use items::{install_integration_items, update_integration_items};
pub use store::{
    approve_update, active_definition, active_definitions, install_bundled_integrations,
    install_integrations, waiting_update, IntegrationUpdate,
};
pub use view::{
    connection_view, list_integrations, projects_using_connection, unchecked_connection_view,
    AdoptableServer, ConnectionView, IntegrationView, ProjectUse, ServerView, SignInView, SkillView,
};

/// Whether `id` has an account or items in the library, so an update to it has
/// something to bring up to date.
pub fn is_in_use(id: &str) -> Result<bool, String> {
    Ok(items::has_installed_items(id)? || !connections_of(id)?.is_empty())
}

/// Bring the library entries of `id` in step with the copy in use: the servers
/// Automatic created, and the skills and open servers once they were
/// installed. What the user deleted stays deleted. Returns whether any changed.
pub fn bring_library_up_to_date(id: &str) -> Result<bool, String> {
    let _writes = crate::core::hold_library_writes();
    let definition =
        active_definition(id)?.ok_or_else(|| format!("There is no integration '{}'", id))?;
    let servers_changed = connections::update_created_servers(&definition)?;
    let items_changed = items::has_installed_items(id)? && items::update_integration_items(id)?;
    Ok(servers_changed || items_changed)
}

/// Follow a library server that is being renamed, in the account and the
/// integration records that name it. Swap the names to undo it. On an error
/// nothing has changed.
pub(crate) fn follow_server_rename(old: &str, new: &str) -> Result<(), String> {
    connections::rename_connection_server(old, new)?;
    if let Err(e) = items::rename_shared_server(old, new) {
        connections::rename_connection_server(new, old)?;
        return Err(e);
    }
    Ok(())
}

#[cfg(test)]
pub(crate) mod fixtures {
    pub(crate) use super::connections::fixtures::*;
    pub(crate) use super::store::fixtures::*;
}
