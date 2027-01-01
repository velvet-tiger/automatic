//! Accounts that sign in with an API key the user pasted.
//!
//! One JSON file for each in `~/.automatic/connections/api-keys/`. It never
//! holds the key, which is in the secret store under the account's id.
//!
//! They are kept apart from the accounts in `connections`, which each belong
//! to an MCP server. The checks there treat a record that names no server as
//! damaged, and a damaged record stops MCP servers from being deleted. Those
//! checks read only the files directly in `connections/`.

use std::collections::HashMap;
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::definition::is_valid_integration_id;
use super::items::same_name;
use crate::core::paths::get_automatic_dir;
use crate::core::settings::write_atomically;
use crate::core::{hold_library_writes, now_iso8601, secret_store};

/// The sign-in method, as a record names it.
const API_KEY: &str = "api_key";
/// Far longer than any real key, and short enough for a header.
const MAX_KEY_CHARS: usize = 512;

/// An API key. It cannot be serialized, and `Debug` does not show it.
#[derive(Clone, PartialEq, Eq)]
pub struct ApiKey(String);

impl ApiKey {
    /// The key in `text`, without outer spaces. Refuses text that no service
    /// uses as a key, such as text with a space or a line break in it.
    pub fn parse(text: &str) -> Result<Self, ApiKeyError> {
        let key = text.trim();
        let usable = !key.is_empty()
            && key.len() <= MAX_KEY_CHARS
            && key.bytes().all(|byte| byte.is_ascii_graphic());
        usable.then(|| Self(key.to_string())).ok_or(ApiKeyError::Invalid)
    }

    /// The key itself, for the request header and the secret store only.
    pub(crate) fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for ApiKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ApiKey([hidden])")
    }
}

/// Something at the service, with its name for people.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NamedId {
    pub id: String,
    pub name: String,
}

/// Whose key it is, as the service answered for that key. Having one means
/// that the service accepted the key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyOwner {
    pub workspace: NamedId,
    pub user: NamedId,
}

/// One account that signs in with a key.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyAccount {
    pub id: String,
    pub integration: String,
    /// The user's name for the account.
    pub label: String,
    pub method: String,
    pub workspace: NamedId,
    pub user: NamedId,
    pub created_at: String,
    /// Fields this version does not know, kept for a later one.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// An account whose record cannot be read. It can only be removed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DamagedKeyAccount {
    pub id: String,
}

/// Every account that has a record.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct KeyAccounts {
    /// Oldest first.
    pub accounts: Vec<KeyAccount>,
    /// Their keys are still in the secret store until they are removed.
    pub damaged: Vec<DamagedKeyAccount>,
}

/// Why an account could not be used or changed. The text never holds a key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ApiKeyError {
    /// The text cannot be a key.
    Invalid,
    /// `label` names the account that has the same user and workspace.
    AlreadyAdded { label: String },
    /// `workspace` is the one the account is for.
    DifferentWorkspace { workspace: String },
    AccountMissing,
    /// The record is there and cannot be read.
    Damaged,
    /// The account is there and has no usable key.
    KeyMissing,
    Label(String),
    SecretStore(String),
    /// The records could not be listed or written.
    Record(String),
}

impl fmt::Display for ApiKeyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Invalid => f.write_str("This is not an API key. Copy the whole key and paste it again."),
            Self::AlreadyAdded { label } => write!(
                f,
                "The account '{label}' already uses this workspace and user. Replace its key instead."
            ),
            Self::DifferentWorkspace { workspace } => write!(
                f,
                "This key is for another workspace. The account needs a key for '{workspace}'."
            ),
            Self::AccountMissing => f.write_str("This account was removed. Choose another one."),
            Self::Damaged => f.write_str(
                "Automatic cannot read the details it saved for this account. Remove the account, then add it again.",
            ),
            Self::KeyMissing => f.write_str("This account has no API key saved. Add a new key."),
            Self::Label(message) | Self::Record(message) => f.write_str(message),
            Self::SecretStore(detail) => {
                write!(f, "Automatic could not use the system secret store: {detail}")
            }
        }
    }
}

// ── Keys ─────────────────────────────────────────────────────────────────────

/// The keys this process has read, by account id. A list refreshes every
/// minute, and on macOS each read of the keychain can show a dialog.
///
/// The lock is held across the secret store call, so a read cannot put back a
/// key that was replaced or removed meanwhile.
fn known_keys() -> MutexGuard<'static, HashMap<String, ApiKey>> {
    static KNOWN: OnceLock<Mutex<HashMap<String, ApiKey>>> = OnceLock::new();
    // Each change is one map call, so a panic elsewhere leaves it whole.
    KNOWN.get_or_init(Mutex::default).lock().unwrap_or_else(PoisonError::into_inner)
}

/// Forget the key of `id`, as a process that has not read it yet.
#[cfg(test)]
pub(crate) fn forget_known_key(id: &str) {
    known_keys().remove(id);
}

fn secret_name(id: &str) -> String {
    format!("connection:{id}:{API_KEY}")
}

/// The key of `id`, or `None` when none is stored. Stored text that cannot be
/// a key counts as none, so the user is asked for a new one.
fn load_key(id: &str) -> Result<Option<ApiKey>, ApiKeyError> {
    let mut known = known_keys();
    if let Some(key) = known.get(id) {
        return Ok(Some(key.clone()));
    }
    let stored = secret_store::load_secret_if_present(&secret_name(id))
        .map_err(ApiKeyError::SecretStore)?;
    let key = stored.and_then(|text| ApiKey::parse(&text).ok());
    if let Some(key) = &key {
        known.insert(id.to_string(), key.clone());
    }
    Ok(key)
}

fn store_key(id: &str, key: &ApiKey) -> Result<(), ApiKeyError> {
    let mut known = known_keys();
    // A store that fails may have changed the secret or not.
    known.remove(id);
    secret_store::store_secret(&secret_name(id), key.expose()).map_err(ApiKeyError::SecretStore)?;
    known.insert(id.to_string(), key.clone());
    Ok(())
}

/// Delete the key of `id`. One that is already gone is fine.
fn delete_key(id: &str) -> Result<(), ApiKeyError> {
    let mut known = known_keys();
    known.remove(id);
    let name = secret_name(id);
    secret_store::delete_secret(&name).or_else(|error| match secret_store::load_secret_if_present(&name) {
        Ok(None) => Ok(()),
        _ => Err(ApiKeyError::SecretStore(error)),
    })
}

// ── Records ──────────────────────────────────────────────────────────────────

fn records_dir() -> Result<PathBuf, ApiKeyError> {
    let dir = get_automatic_dir().map_err(ApiKeyError::Record)?;
    Ok(dir.join("connections").join("api-keys"))
}

fn record_path(id: &str) -> Result<PathBuf, ApiKeyError> {
    // A registry pointer names the id, so check it before it becomes a path.
    if !is_valid_integration_id(id) {
        return Err(ApiKeyError::AccountMissing);
    }
    Ok(records_dir()?.join(format!("{id}.json")))
}

/// The account `id`. One whose record cannot be read is an error of its own,
/// so nobody takes it for removed.
pub fn read_key_account(id: &str) -> Result<KeyAccount, ApiKeyError> {
    let path = record_path(id)?;
    let raw = match fs::read_to_string(&path) {
        Ok(raw) => raw,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Err(ApiKeyError::AccountMissing),
        Err(e) => return Err(damaged(&path, &e)),
    };
    let mut account: KeyAccount = serde_json::from_str(&raw).map_err(|e| damaged(&path, &e))?;
    // The file name is the id everything else uses.
    account.id = id.to_string();
    Ok(account)
}

/// Log why the record at `path` cannot be read. The user gets a sentence that
/// says what to do.
fn damaged(path: &Path, why: &dyn fmt::Display) -> ApiKeyError {
    eprintln!("[automatic] could not read {}: {}", path.display(), why);
    ApiKeyError::Damaged
}

fn write_record(account: &KeyAccount) -> Result<(), ApiKeyError> {
    let text = serde_json::to_string_pretty(account).map_err(|e| ApiKeyError::Record(e.to_string()))?;
    write_atomically(&record_path(&account.id)?, &text)
        .map_err(|e| ApiKeyError::Record(format!("The account could not be saved: {e}")))
}

/// The id of every record, readable or not.
fn record_ids() -> Result<Vec<String>, ApiKeyError> {
    let dir = records_dir()?;
    let unreadable =
        |e: std::io::Error| ApiKeyError::Record(format!("Failed to read {}: {}", dir.display(), e));
    let entries = match fs::read_dir(&dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(unreadable(e)),
    };
    let mut ids = Vec::new();
    for entry in entries {
        let path = entry.map_err(unreadable)?.path();
        let id = path.file_stem().and_then(|stem| stem.to_str()).unwrap_or_default();
        if path.extension().is_some_and(|ext| ext == "json") && is_valid_integration_id(id) {
            ids.push(id.to_string());
        }
    }
    Ok(ids)
}

/// Every account. One whose record cannot be read is listed apart, so it
/// hides no other and the user can still remove it.
pub fn list_key_accounts() -> Result<KeyAccounts, ApiKeyError> {
    let mut listed = KeyAccounts::default();
    for id in record_ids()? {
        match read_key_account(&id) {
            Ok(account) => listed.accounts.push(account),
            // Removed just now.
            Err(ApiKeyError::AccountMissing) => {}
            Err(_) => listed.damaged.push(DamagedKeyAccount { id }),
        }
    }
    listed.accounts.sort_by(|a, b| (&a.created_at, &a.id).cmp(&(&b.created_at, &b.id)));
    listed.damaged.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(listed)
}

// ── Changes ──────────────────────────────────────────────────────────────────

/// Save `key`, which the service said belongs to `owner`, as a new account of
/// `integration`. A failure leaves nothing behind.
pub fn add_key_account(
    integration: &str,
    key: &ApiKey,
    owner: KeyOwner,
    label: Option<&str>,
) -> Result<KeyAccount, ApiKeyError> {
    let _writes = hold_library_writes();
    let mut others = list_key_accounts()?.accounts;
    others.retain(|other| other.integration == integration);
    refuse_same_owner(&others, &owner)?;
    let account = KeyAccount {
        id: uuid::Uuid::new_v4().to_string(),
        integration: integration.to_string(),
        label: new_label(&others, &owner, label)?,
        method: API_KEY.to_string(),
        workspace: owner.workspace,
        user: owner.user,
        created_at: now_iso8601(),
        extra: Map::new(),
    };
    store_key(&account.id, key)?;
    if let Err(error) = write_record(&account) {
        if let Err(e) = delete_key(&account.id) {
            eprintln!("[automatic] could not take back an API key: {}", e);
        }
        return Err(error);
    }
    Ok(account)
}

/// Give the account `id` another `key`, which the service said belongs to
/// `owner`. On an error the old key is still in place.
///
/// The key goes last. The old one is then never needed to undo a failure, so
/// one that is damaged or cannot be read does not stop its own replacement.
pub fn replace_account_key(
    id: &str,
    key: &ApiKey,
    owner: KeyOwner,
) -> Result<KeyAccount, ApiKeyError> {
    let _writes = hold_library_writes();
    // Read now: the account may have been removed while the key was checked.
    let old = read_key_account(id)?;
    if old.workspace.id != owner.workspace.id {
        // The ids in the projects' settings mean nothing in another workspace.
        return Err(ApiKeyError::DifferentWorkspace { workspace: old.workspace.name });
    }
    let mut others = list_key_accounts()?.accounts;
    others.retain(|other| other.integration == old.integration && other.id != id);
    refuse_same_owner(&others, &owner)?;
    let account =
        KeyAccount { workspace: owner.workspace, user: owner.user, ..old.clone() };
    write_record(&account)?;
    if let Err(error) = store_key(id, key) {
        if let Err(e) = write_record(&old) {
            eprintln!("[automatic] could not put back the record of an account: {}", e);
        }
        return Err(error);
    }
    Ok(account)
}

/// Delete the key of the account `id`, then its record. The record goes last,
/// so a failure leaves an account the user can remove again.
pub fn remove_key_account(id: &str) -> Result<(), ApiKeyError> {
    let _writes = hold_library_writes();
    let path = record_path(id)?;
    // `exists` would also be false for a folder that cannot be read, and the
    // user would take an account that is still there for a removed one.
    match fs::symlink_metadata(&path) {
        Ok(_) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Err(ApiKeyError::AccountMissing),
        Err(e) => {
            return Err(ApiKeyError::Record(format!(
                "Automatic cannot read the folder that holds this account, so nothing was removed: {e}"
            )))
        }
    }
    delete_key(id)?;
    fs::remove_file(&path)
        .map_err(|e| ApiKeyError::Record(format!("Could not remove {}: {}", path.display(), e)))
}

/// The key of the account `id` of `integration`.
pub(crate) fn load_account_key(integration: &str, id: &str) -> Result<ApiKey, ApiKeyError> {
    let account = read_key_account(id)?;
    // A key goes only to the service it is for.
    if account.integration != integration || account.method != API_KEY {
        return Err(ApiKeyError::AccountMissing);
    }
    load_key(id)?.ok_or(ApiKeyError::KeyMissing)
}

/// Delete every key, for an erase of the app's data, and return what could
/// not be deleted. Covers an account whose record cannot be read.
pub(super) fn forget_every_key() -> Vec<String> {
    match record_ids() {
        Ok(ids) => ids
            .iter()
            .filter_map(|id| delete_key(id).err())
            .map(|error| format!("could not delete an API key: {error}"))
            .collect(),
        Err(error) => vec![error.to_string()],
    }
}

fn refuse_same_owner(others: &[KeyAccount], owner: &KeyOwner) -> Result<(), ApiKeyError> {
    let same = others
        .iter()
        .find(|other| other.workspace.id == owner.workspace.id && other.user.id == owner.user.id);
    match same {
        Some(other) => Err(ApiKeyError::AlreadyAdded { label: other.label.clone() }),
        None => Ok(()),
    }
}

/// The name of a new account: the one the user gave, or else the workspace's,
/// with the user's name when another account has it.
fn new_label(
    others: &[KeyAccount],
    owner: &KeyOwner,
    given: Option<&str>,
) -> Result<String, ApiKeyError> {
    let taken = |label: &str| others.iter().any(|other| same_name(&other.label, label));
    let given = given.map(str::trim).filter(|label| !label.is_empty());
    let Some(label) = given else {
        let workspace = &owner.workspace.name;
        let with_user = format!("{} ({})", workspace, owner.user.name);
        return Ok([workspace.clone(), with_user.clone()]
            .into_iter()
            .chain((2..).map(|n| format!("{with_user} {n}")))
            .find(|label| !taken(label))
            .unwrap_or(with_user));
    };
    if label.chars().any(char::is_control) {
        return Err(ApiKeyError::Label("Give the account a name.".to_string()));
    }
    if taken(label) {
        return Err(ApiKeyError::Label(format!("There is already an account named '{label}'.")));
    }
    Ok(label.to_string())
}

/// The accounts are tested in `core::tasks`, with the service that checks
/// their keys.
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_does_not_show_in_debug_output() {
        let key = ApiKey::parse("lin_api_MARKER").expect("key");
        assert_eq!(format!("{:?}", Some(key)), "Some(ApiKey([hidden]))");
    }
}
