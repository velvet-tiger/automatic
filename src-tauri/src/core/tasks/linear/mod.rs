//! Linear, used with a personal API key.
//!
//! - `client` sends the requests and turns every failure into a `TaskError`.
//! - `queries` holds the fixed requests and maps the answers.
//! - `rate_limit` works out how long to wait and remembers it.

mod client;
mod queries;
mod rate_limit;

pub use client::{LinearClient, LinearProjects};
pub(crate) use client::Reached;
#[cfg(test)]
pub(crate) use client::MAX_READ_AGE;

use serde::Serialize;

use crate::core::integrations::{self, ApiKey, KeyAccount, KeyAccounts};
use crate::core::run_blocking;

use super::settings::projects_using_account;
use super::types::TaskError;
use rate_limit::Waits;

/// The integration every Linear account belongs to.
const INTEGRATION: &str = "linear";

/// What removing an account did.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RemovedKeyAccount {
    /// The names of the projects that use it. They need another account.
    pub projects: Vec<String>,
    /// Why `projects` is not known. The account and its key are gone anyway.
    pub warning: Option<String>,
}

/// The Linear accounts that have an API key, oldest first. A damaged record
/// does not say what it is for, so every damaged one is included.
pub fn list_key_accounts() -> Result<KeyAccounts, TaskError> {
    let mut listed = integrations::list_key_accounts()?;
    listed.accounts.retain(|account| account.integration == INTEGRATION);
    Ok(listed)
}

/// Ask Linear whose key `key` is, then save it as a new account. A key Linear
/// refuses is not saved. Without a `label` the account gets the workspace's
/// name.
pub async fn add_api_key(
    client: &LinearClient,
    key: &str,
    label: Option<&str>,
) -> Result<KeyAccount, TaskError> {
    let key = ApiKey::parse(key)?;
    let owner = client.key_owner(&key).await?;
    let label = label.map(str::to_string);
    let added = run_blocking(move || {
        integrations::add_key_account(INTEGRATION, &key, owner, label.as_deref())
    });
    Ok(added.await.map_err(TaskError::failed)??)
}

/// Give the account `id` another key for the same workspace. The old key
/// stays in place unless Linear accepts the new one and it can be saved.
pub async fn replace_api_key(
    client: &LinearClient,
    id: &str,
    key: &str,
) -> Result<KeyAccount, TaskError> {
    integrations::read_key_account(id)?;
    let key = ApiKey::parse(key)?;
    let owner = client.key_owner(&key).await?;
    let account_id = id.to_string();
    let replaced =
        run_blocking(move || integrations::replace_account_key(&account_id, &key, owner));
    let account = replaced.await.map_err(TaskError::failed)??;
    client.forget_wait(id);
    Ok(account)
}

/// Delete the key and the record of the account `id`. The settings of the
/// projects that use it stay, so the next read of their tasks says that the
/// account is missing.
///
/// Needs no [`LinearClient`]: a connection that cannot be set up must not
/// keep a credential in place.
///
/// It can wait for a keychain dialog, so do not call it on an async thread.
pub fn remove_api_key(id: &str) -> Result<RemovedKeyAccount, TaskError> {
    integrations::remove_key_account(id)?;
    Waits::shared().clear(id);
    // After the key is gone: a project list that cannot be read must not keep
    // a credential in place.
    Ok(match projects_using_account(id) {
        Ok(projects) => RemovedKeyAccount { projects, warning: None },
        Err(e) => RemovedKeyAccount { projects: Vec::new(), warning: Some(e.message) },
    })
}

#[cfg(test)]
pub(crate) mod test_server;
