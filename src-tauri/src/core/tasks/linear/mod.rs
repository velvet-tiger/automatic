//! Linear, read with a personal API key.
//!
//! - `client` sends the requests and turns every failure into a `TaskError`.
//! - `queries` holds the fixed queries and maps the answers.
//! - `rate_limit` works out how long to wait and remembers it.

mod client;
mod queries;
mod rate_limit;

pub use client::{LinearClient, LinearProjects};

use crate::core::integrations::{self, ApiKey, KeyAccount};

use super::settings::projects_using_account;
use super::types::TaskError;

/// The integration every Linear account belongs to.
const INTEGRATION: &str = "linear";

/// The Linear accounts that have an API key, oldest first.
pub fn list_key_accounts() -> Result<Vec<KeyAccount>, TaskError> {
    let mut accounts = integrations::list_key_accounts()?;
    accounts.retain(|account| account.integration == INTEGRATION);
    Ok(accounts)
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
    Ok(integrations::add_key_account(INTEGRATION, &key, owner, label)?)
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
    let account = integrations::replace_account_key(id, &key, owner)?;
    client.forget_wait(id);
    Ok(account)
}

/// Delete the key and the record of the account `id`, and return the names of
/// the projects that use it. Their settings stay, so the next read of their
/// tasks says that the account is missing.
pub fn remove_api_key(client: &LinearClient, id: &str) -> Result<Vec<String>, TaskError> {
    let affected = projects_using_account(id)?;
    integrations::remove_key_account(id)?;
    client.forget_wait(id);
    Ok(affected)
}

#[cfg(test)]
pub(super) mod test_server;
