//! Accounts: which library MCP server holds the sign-in of which account.
//!
//! One JSON file for each in `~/.automatic/connections/`. The file names the
//! server entry and never holds a secret. The token stays in the secret
//! store, filed under that entry and its address.

use std::fs;
use std::future::Future;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::attempts::SignInAttempt;
use super::definition::{is_valid_integration_id, IntegrationDefinition};
use super::items::{
    config_digest, global_server_at, label_slug, same_name, update_created_entry,
};
use super::store::{active_definition, stored_ids};
use crate::core::mcp_servers::{
    comparable_mcp_url, create_mcp_server_config, mcp_server_url_is, remove_mcp_server_entry,
    saved_mcp_server_url,
};
use crate::core::paths::get_automatic_dir;
use crate::core::settings::write_atomically;
use crate::core::{hold_library_writes, now_iso8601};
use crate::oauth::SignedIn;

/// The sign-in method this version can run, as a record names it.
const MCP_OAUTH: &str = "mcp_oauth";

/// One account of one integration.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IntegrationConnection {
    pub id: String,
    pub integration: String,
    /// The user's name for the account.
    pub label: String,
    /// How it signs in. A later version may write one this version cannot run,
    /// so any text is accepted and [`ensure_can_sign_in`] decides.
    pub method: String,
    /// The library MCP server that holds the sign-in.
    pub server: String,
    pub created_at: String,
    /// Whether the server entry was there first. Disconnecting keeps it then.
    #[serde(default)]
    pub adopted: bool,
    /// The address the sign-in is for. The token is filed under it, and it is
    /// all that is left when the definition or the entry cannot be read.
    #[serde(default)]
    pub address: String,
    /// The digest of the config Automatic last wrote to the entry, or `None`
    /// for an adopted one. An entry that no longer matches is the user's to
    /// change. It covers only what Automatic wrote, never what a user added.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub written: Option<String>,
    /// Fields this version does not know, kept for a later one.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// What a sign-in must ask for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignInRequest {
    pub url: String,
    /// The exact scopes, or `None` to ask for what the server offers.
    pub scopes: Option<Vec<String>>,
}

// ── Records ──────────────────────────────────────────────────────────────────

fn connections_dir() -> Result<PathBuf, String> {
    Ok(get_automatic_dir()?.join("connections"))
}

fn record_path(id: &str) -> Result<PathBuf, String> {
    // Ids are UUIDs. A project's registry entry names one, so check it.
    if !is_valid_integration_id(id) {
        return Err(format!("'{}' is not a valid connection id", id));
    }
    Ok(connections_dir()?.join(format!("{}.json", id)))
}

/// The connection `id`, or `None` when there is none. One that is there and
/// cannot be read is an error, so nobody takes it for disconnected.
pub fn read_connection(id: &str) -> Result<Option<IntegrationConnection>, String> {
    let path = record_path(id)?;
    let raw = match fs::read_to_string(&path) {
        Ok(raw) => raw,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("Failed to read {}: {}", path.display(), e)),
    };
    let mut connection: IntegrationConnection =
        serde_json::from_str(&raw).map_err(|e| format!("Invalid {}: {}", path.display(), e))?;
    // The file name is the id everything else uses.
    connection.id = id.to_string();
    Ok(Some(connection))
}

fn existing_connection(id: &str) -> Result<IntegrationConnection, String> {
    read_connection(id)?.ok_or_else(|| "This account is no longer connected.".to_string())
}

/// The id of every record, readable or not.
fn record_ids() -> Result<Vec<String>, String> {
    let dir = connections_dir()?;
    let unreadable = |e: std::io::Error| format!("Failed to read {}: {}", dir.display(), e);
    let entries = match fs::read_dir(&dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(unreadable(e)),
    };
    let mut ids = Vec::new();
    for entry in entries {
        let path = entry.map_err(unreadable)?.path();
        let id = path.file_stem().and_then(|stem| stem.to_str()).unwrap_or_default();
        if path.extension().is_none_or(|ext| ext != "json") || !is_valid_integration_id(id) {
            continue;
        }
        ids.push(id.to_string());
    }
    Ok(ids)
}

/// Every connection, oldest first, for a list the user reads. An unreadable
/// record is logged and left out, so it hides no other.
///
/// A check that protects an account uses [`account_behind`].
pub fn list_connections() -> Result<Vec<IntegrationConnection>, String> {
    let mut connections = Vec::new();
    for id in record_ids()? {
        match read_connection(&id) {
            Ok(connection) => connections.extend(connection),
            Err(e) => eprintln!("[automatic] {}", e),
        }
    }
    connections.sort_by(|a, b| (&a.created_at, &a.id).cmp(&(&b.created_at, &b.id)));
    Ok(connections)
}

/// The connections of one integration, oldest first.
pub fn connections_of(integration: &str) -> Result<Vec<IntegrationConnection>, String> {
    let mut connections = list_connections()?;
    connections.retain(|connection| connection.integration == integration);
    Ok(connections)
}

/// What the guards need to know of a record. Each field is read on its own,
/// so one this version cannot read stops nothing that does not need it.
#[derive(Debug, Clone)]
pub(crate) struct ServerAccount {
    pub id: String,
    pub integration: String,
    pub server: String,
    /// `false` when the record does not say, which is the stricter reading.
    pub adopted: bool,
    method: String,
}

/// A record that does not say which server it is for.
struct DamagedRecord {
    id: String,
    /// Names the file.
    problem: String,
}

/// The accounts, as the guards see them.
#[derive(Default)]
struct ServerAccounts {
    known: Vec<ServerAccount>,
    damaged: Vec<DamagedRecord>,
}

impl ServerAccounts {
    fn read() -> Result<Self, String> {
        let mut accounts = Self::default();
        for id in record_ids()? {
            let path = record_path(&id)?;
            let read = match fs::read_to_string(&path) {
                // Disconnected just now.
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
                Err(e) => Err(format!("Failed to read {}: {}", path.display(), e)),
                Ok(raw) => server_account(&id, &raw)
                    .map_err(|why| format!("Invalid {}: {}", path.display(), why)),
            };
            match read {
                Ok(account) => accounts.known.push(account),
                Err(problem) => accounts.damaged.push(DamagedRecord { id, problem }),
            }
        }
        Ok(accounts)
    }

    /// The account behind `server`. An error when a damaged record could be
    /// for it.
    fn behind(&self, server: &str) -> Result<Option<&ServerAccount>, String> {
        if let Some(account) = self.known.iter().find(|account| same_name(&account.server, server)) {
            return Ok(Some(account));
        }
        match self.damaged.iter().find(|record| could_be_behind(record, server)) {
            Some(record) => Err(format!(
                "MCP server '{}' may hold an account whose record could not be read. Repair the record. {}",
                server, record.problem
            )),
            None => Ok(None),
        }
    }
}

fn server_account(id: &str, raw: &str) -> Result<ServerAccount, String> {
    let record: Value = serde_json::from_str(raw).map_err(|e| e.to_string())?;
    let text = |field: &str| record.get(field).and_then(Value::as_str);
    let server = text("server")
        .filter(|server| !server.trim().is_empty())
        .ok_or("it does not name its MCP server")?;
    Ok(ServerAccount {
        id: id.to_string(),
        // Not a valid id, so it matches no integration.
        integration: text("integration").unwrap_or("(unknown)").to_string(),
        server: server.to_string(),
        adopted: record.get("adopted").and_then(Value::as_bool).unwrap_or(false),
        method: text("method").unwrap_or("(unknown)").to_string(),
    })
}

/// Whether `server` could hold the account of the damaged `record`: it has the
/// name Automatic gives that account's server, or an address where an
/// integration signs in. An address nobody can compare counts too. That covers
/// an entry the user adopted or renamed.
fn could_be_behind(record: &DamagedRecord, server: &str) -> bool {
    let named_for_it =
        server.to_lowercase().ends_with(&format!("-{}", unique_part(&record.id).to_lowercase()));
    named_for_it
        || match saved_mcp_server_url(server) {
            Ok(Some(url)) => is_sign_in_address(&url).unwrap_or(true),
            Ok(None) => false,
            Err(_) => true,
        }
}

/// Whether an integration on this machine signs in at `url`, in comparable
/// form. An error when a definition cannot be read.
fn is_sign_in_address(url: &str) -> Result<bool, String> {
    for id in stored_ids()? {
        let address = active_definition(&id)?
            .and_then(|definition| comparable_mcp_url(definition.sign_in_server()?.url()));
        if address.as_deref() == Some(url) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// The account that signs in through the library server `server`. An error
/// when a record that cannot be read could be for it. Other servers are not
/// held up by that record.
pub(crate) fn account_behind(server: &str) -> Result<Option<ServerAccount>, String> {
    Ok(ServerAccounts::read()?.behind(server)?.cloned())
}

/// The id of the connection behind the library server `server`.
pub(crate) fn account_of_server(server: &str) -> Result<Option<String>, String> {
    Ok(account_behind(server)?.map(|account| account.id))
}

/// The account behind `server` when Automatic created the server for it.
/// Such a server is only for the projects that picked the account. An
/// adopted one was the user's before, and stays open to every project.
pub(crate) fn created_account(server: &str) -> Result<Option<ServerAccount>, String> {
    Ok(account_behind(server)?.filter(|account| !account.adopted))
}

/// The accounts of the servers among `names` that Automatic created.
pub(crate) fn created_accounts(names: &[&str]) -> Result<Vec<ServerAccount>, String> {
    let accounts = ServerAccounts::read()?;
    let mut created = Vec::new();
    for name in names {
        created.extend(accounts.behind(name)?.filter(|account| !account.adopted).cloned());
    }
    Ok(created)
}

/// The name of the integration whose account keeps the library server
/// `server` from being deleted. `None` when no account uses it, and when the
/// definition cannot be used: Integrations shows no account then, so the
/// delete itself has to disconnect it.
///
/// A delete cannot be undone, so any record that does not name its server
/// stops it.
pub fn integration_guarding_server(server: &str) -> Result<Option<String>, String> {
    let accounts = ServerAccounts::read()?;
    match (accounts.behind(server)?, accounts.damaged.first()) {
        (Some(account), _) => {
            Ok(active_definition(&account.integration).ok().flatten().map(|d| d.name))
        }
        (None, Some(record)) => Err(format!(
            "An account record could not be read, so nothing was deleted. {}",
            record.problem
        )),
        (None, None) => Ok(None),
    }
}

/// Refuse to sign in to an account whose method this version cannot run.
fn ensure_can_sign_in(method: &str) -> Result<(), String> {
    if method == MCP_OAUTH {
        return Ok(());
    }
    Err(format!(
        "This account signs in with '{}', which this version of Automatic does not support.",
        method
    ))
}

fn write_connection(connection: &IntegrationConnection) -> Result<(), String> {
    let text = serde_json::to_string_pretty(connection).map_err(|e| e.to_string())?;
    write_atomically(&record_path(&connection.id)?, &text)
}

/// A record for an account at `address`. The caller sets what is particular
/// to a created entry or an adopted one.
fn new_connection(
    definition: &IntegrationDefinition,
    label: String,
    server: String,
    address: &str,
) -> IntegrationConnection {
    IntegrationConnection {
        id: uuid::Uuid::new_v4().to_string(),
        integration: definition.id.clone(),
        label,
        method: MCP_OAUTH.to_string(),
        server,
        created_at: now_iso8601(),
        adopted: false,
        address: address.to_string(),
        written: None,
        extra: Map::new(),
    }
}

/// The name of the entry Automatic creates for the connection `id`.
///
/// It ends with the start of the id, so no later account ever gets the same
/// name. A proxy that still runs, an old branch or a clone nobody registered
/// may name a server long after its account was disconnected.
fn created_server_name(base: &str, label: &str, id: &str) -> String {
    let unique = unique_part(id);
    match label_slug(label).as_str() {
        "" => format!("{}-{}", base, unique),
        slug => format!("{}-{}-{}", base, slug, unique),
    }
}

/// The part of the connection `id` that its server's name ends with.
fn unique_part(id: &str) -> String {
    id.chars().filter(char::is_ascii_alphanumeric).take(8).collect()
}

// ── Connect ──────────────────────────────────────────────────────────────────

fn connectable(id: &str) -> Result<IntegrationDefinition, String> {
    let definition =
        active_definition(id)?.ok_or_else(|| format!("There is no integration '{}'", id))?;
    if definition.sign_in_server().is_none() {
        return Err(format!("{} needs no account.", definition.name));
    }
    Ok(definition)
}

/// `label` without outer spaces, refused when it is empty or another account
/// of the integration has it. `except` is the account being renamed.
fn checked_label(integration: &str, label: &str, except: Option<&str>) -> Result<String, String> {
    let label = label.trim();
    if label.is_empty() || label.chars().any(char::is_control) {
        return Err("Give the account a name.".to_string());
    }
    let taken = connections_of(integration)?
        .into_iter()
        .any(|other| Some(other.id.as_str()) != except && same_name(&other.label, label));
    if taken {
        return Err(format!("There is already an account named '{}'.", label));
    }
    Ok(label.to_string())
}

/// Sign in to a new account of the integration `id` and record it.
///
/// `sign_in` runs first and nothing is written until it succeeds, so a failed
/// or cancelled sign-in, or an app that quits meanwhile, leaves nothing. No
/// lock is held while the user is in the browser. A cancel of `attempt` stops
/// the sign-in, or finds the account already recorded.
pub async fn connect_integration<F, Fut>(
    id: &str,
    label: &str,
    attempt: &SignInAttempt,
    sign_in: F,
) -> Result<IntegrationConnection, String>
where
    F: FnOnce(SignInRequest) -> Fut,
    Fut: Future<Output = Result<SignedIn, String>>,
{
    let request = {
        let definition = connectable(id)?;
        checked_label(id, label, None)?;
        sign_in_request(&definition)?
    };
    let signed_in = attempt.unless_cancelled(sign_in(request.clone())).await?;
    record_new_account(id, label, &request, &signed_in, attempt)
}

fn sign_in_request(definition: &IntegrationDefinition) -> Result<SignInRequest, String> {
    let server = definition
        .sign_in_server()
        .ok_or_else(|| format!("{} needs no account.", definition.name))?;
    Ok(SignInRequest {
        url: server.url().to_string(),
        scopes: definition.scopes().map(<[String]>::to_vec),
    })
}

/// Record a sign-in that succeeded as a new account, unless the user
/// cancelled `attempt`.
fn record_new_account(
    id: &str,
    label: &str,
    request: &SignInRequest,
    signed_in: &SignedIn,
    attempt: &SignInAttempt,
) -> Result<IntegrationConnection, String> {
    let _writes = hold_library_writes();
    // Read again: the user may have spent minutes in the browser.
    let definition = connectable(id)?;
    let label = checked_label(id, label, None)?;
    if sign_in_request(&definition)? != *request {
        return Err(format!("{} changed while you signed in. Connect again.", definition.name));
    }
    let server = definition.sign_in_server().ok_or("The sign-in server is gone.")?;
    let config = Value::Object(server.config.clone());
    let mut connection = new_connection(&definition, label, String::new(), &request.url);
    connection.server = created_server_name(&server.name, &connection.label, &connection.id);
    connection.written = Some(config_digest(&config));
    attempt.record(&connection.id, || write_account(&connection, &config, &request.url, signed_in))?;
    crate::core::invalidate_connection_status(&connection.server);
    Ok(connection)
}

/// Write the entry, the token and the record of `connection`. A failure takes
/// back the ones already written.
fn write_account(
    connection: &IntegrationConnection,
    config: &Value,
    url: &str,
    signed_in: &SignedIn,
) -> Result<(), String> {
    let name = &connection.server;
    create_mcp_server_config(name, &config.to_string())?;
    // The record is not written yet, so the server has no account.
    let stored = crate::oauth::store_sign_in(name, url, None, signed_in)
        .and_then(|()| write_connection(connection));
    if let Err(error) = stored {
        if let Err(e) = remove_mcp_server_entry(name) {
            eprintln!("[automatic] could not take back the MCP server '{}': {}", name, e);
        }
        return Err(error);
    }
    Ok(())
}

// ── Adopt ────────────────────────────────────────────────────────────────────

/// Library servers that could be an account of `definition` already: ones at
/// its sign-in address that every project may use and no account has.
pub fn adoptable_servers(definition: &IntegrationDefinition) -> Result<Vec<String>, String> {
    let Some(server) = definition.sign_in_server() else {
        return Ok(Vec::new());
    };
    let accounts = ServerAccounts::read()?;
    let mut free = Vec::new();
    for name in global_server_at(server.url())? {
        if accounts.behind(&name)?.is_none() {
            free.push(name);
        }
    }
    Ok(free)
}

/// Record the existing library server `server` as an account of `id`. Changes
/// neither the entry nor its token.
pub fn adopt_integration_server(
    id: &str,
    server: &str,
    label: &str,
) -> Result<IntegrationConnection, String> {
    let _writes = hold_library_writes();
    let definition = connectable(id)?;
    let label = checked_label(id, label, None)?;
    if let Some(other) = account_behind(server)? {
        let name = active_definition(&other.integration).ok().flatten().map(|d| d.name);
        return Err(format!(
            "MCP server '{}' already belongs to a {} account.",
            server,
            name.unwrap_or(other.integration)
        ));
    }
    let server = adoptable_servers(&definition)?
        .into_iter()
        .find(|name| same_name(name, server))
        .ok_or_else(|| {
            format!("MCP server '{}' does not connect to {}.", server, definition.name)
        })?;
    let address = sign_in_request(&definition)?.url;
    let mut connection = new_connection(&definition, label, server, &address);
    connection.adopted = true;
    write_connection(&connection)?;
    Ok(connection)
}

// ── Change ───────────────────────────────────────────────────────────────────

/// Give an account another label. Its server entry keeps its name.
pub fn rename_integration_connection(id: &str, label: &str) -> Result<(), String> {
    let _writes = hold_library_writes();
    let mut connection = existing_connection(id)?;
    connection.label = checked_label(&connection.integration, label, Some(id))?;
    write_connection(&connection)
}

/// The server entry and address to sign in at again for the connection `id`.
/// Refused when the entry no longer points at the integration: the scopes are
/// for that service, not for wherever the entry points now.
pub fn sign_in_again_at(id: &str) -> Result<(String, String), String> {
    let connection = existing_connection(id)?;
    ensure_can_sign_in(&connection.method)?;
    let request = sign_in_request(&connectable(&connection.integration)?)?;
    if !mcp_server_url_is(&connection.server, &request.url)? {
        return Err(format!(
            "MCP server '{}' is missing or no longer points at {}. Disconnect this account, then connect it again.",
            connection.server, request.url
        ));
    }
    Ok((connection.server, request.url))
}

/// The scopes a sign-in to the library server `server` at `url` asks for,
/// when it is an integration's account and its definition lists them.
///
/// An error when the server holds an account and its definition cannot say:
/// asking for everything the service offers would be wider than the account.
pub fn sign_in_scopes(server: &str, url: &str) -> Result<Option<Vec<String>>, String> {
    let Some(connection) = account_behind(server)? else {
        return Ok(None);
    };
    let unusable = |why: String| {
        format!(
            "MCP server '{}' holds an account of the integration '{}', so Automatic cannot sign in to it: {}",
            server, connection.integration, why
        )
    };
    let request = ensure_can_sign_in(&connection.method)
        .and_then(|()| connectable(&connection.integration))
        .and_then(|definition| sign_in_request(&definition))
        .map_err(unusable)?;
    let points_at_it = comparable_mcp_url(&request.url) == comparable_mcp_url(url);
    Ok(if points_at_it { request.scopes } else { None })
}

/// What disconnecting does with the server entry of an account.
enum Entry {
    /// It is still the account's, so its sign-in goes.
    Ours,
    /// The user pointed it at another service. That service's sign-in and the
    /// entry stay.
    PointsElsewhere,
}

fn entry_of(connection: &IntegrationConnection) -> Entry {
    // One that is gone or not valid JSON says nothing about its address, and
    // the token filed under the account's own must still go.
    let Ok(Some(url)) = saved_mcp_server_url(&connection.server) else {
        return Entry::Ours;
    };
    let defined = active_definition(&connection.integration)
        .ok()
        .flatten()
        .and_then(|definition| comparable_mcp_url(definition.sign_in_server()?.url()));
    if comparable_mcp_url(&connection.address) == Some(url.clone()) || defined == Some(url) {
        Entry::Ours
    } else {
        Entry::PointsElsewhere
    }
}

/// Remove the sign-in of the connection `id`, then its server entry when
/// Automatic created it, then its record. Returns the record.
///
/// An entry the user has since pointed at another service is theirs: only the
/// record goes. The definition may be missing.
///
/// The record goes last, so a failure leaves an account the user can
/// disconnect again. The caller takes the entry out of the projects. The
/// service is asked to end the sign-in too, in the background.
pub fn disconnect_integration(id: &str) -> Result<IntegrationConnection, String> {
    let _writes = hold_library_writes();
    let connection = existing_connection(id)?;
    let server = &connection.server;
    let ours = matches!(entry_of(&connection), Entry::Ours);
    let mut revocation = None;
    // The entry's own address too: an approved update may have moved it.
    let mut addresses = vec![];
    if ours {
        addresses.extend(comparable_mcp_url(&connection.address));
        addresses.extend(saved_mcp_server_url(server).ok().flatten());
        addresses.dedup();
        for address in &addresses {
            revocation = revocation.or_else(|| crate::oauth::stored_revocation(server, address));
            crate::proxy::remove_oauth_sign_in(server, address)?;
        }
        if !connection.adopted {
            remove_mcp_server_entry(server)?;
        }
    }
    let path = record_path(id)?;
    fs::remove_file(&path).map_err(|e| format!("Could not remove {}: {}", path.display(), e))?;
    // A token refresh that finished while this ran may have stored a new
    // token. None can from here on, because the record is gone.
    for address in &addresses {
        crate::proxy::forget_oauth_secrets(server, address);
    }
    crate::core::invalidate_connection_status(server);
    if let Some(revocation) = revocation {
        crate::oauth::revoke_in_background(revocation);
    }
    Ok(connection)
}

/// Delete the sign-in of every account, for an erase of the app's data, and
/// return what could not be deleted. Covers an account whose entry is gone or
/// not valid JSON, and the accounts with an API key.
pub(crate) fn forget_every_sign_in() -> Vec<String> {
    let mut kept = super::api_keys::forget_every_key();
    let connections = match list_connections() {
        Ok(connections) => connections,
        Err(e) => {
            kept.push(e);
            return kept;
        }
    };
    let tokens = connections
        .iter()
        .filter_map(|connection| Some((connection, comparable_mcp_url(&connection.address)?)))
        .flat_map(|(connection, address)| {
            crate::proxy::forget_oauth_secrets_reporting(&connection.server, &address)
        });
    kept.extend(tokens);
    kept
}

/// Bring the entries Automatic created for `definition` in step with it,
/// after an update that became active. An entry the user changed, and an
/// adopted one, stay as they are. Returns whether any entry changed.
///
/// A token was issued for one address, so an account whose address moved
/// needs to sign in again.
pub(super) fn update_created_servers(definition: &IntegrationDefinition) -> Result<bool, String> {
    let Some(server) = definition.sign_in_server() else {
        return Ok(false);
    };
    let mut any = false;
    for mut connection in connections_of(&definition.id)?.into_iter().filter(|c| !c.adopted) {
        let before = connection.clone();
        any |= update_created_entry(&connection.server, &mut connection.written, server)?;
        if mcp_server_url_is(&connection.server, server.url()).unwrap_or(false) {
            connection.address = server.url().to_string();
        }
        if connection != before {
            write_connection(&connection)?;
        }
    }
    Ok(any)
}

/// Follow a renamed library server in the connection that uses it. The names
/// are swapped to undo it.
pub(super) fn rename_connection_server(old: &str, new: &str) -> Result<(), String> {
    let Some(account) = account_behind(old)? else {
        return Ok(());
    };
    let mut connection = existing_connection(&account.id)?;
    connection.server = new.to_string();
    write_connection(&connection)
}

/// Whether the entry behind `connection` is still in the library at the
/// integration's address, so a project can use it.
pub(super) fn has_usable_server(
    connection: &IntegrationConnection,
    definition: &IntegrationDefinition,
) -> Result<bool, String> {
    match definition.sign_in_server() {
        Some(server) => mcp_server_url_is(&connection.server, server.url()),
        None => Ok(false),
    }
}

#[cfg(test)]
pub(crate) mod fixtures {
    use super::*;
    use crate::core::integrations::fixtures::{definition, deliver};
    use serde_json::json;

    pub(crate) fn new_attempt() -> std::sync::Arc<SignInAttempt> {
        SignInAttempt::begin(&uuid::Uuid::new_v4().to_string()).expect("attempt")
    }

    /// Deliver `id` with its sign-in server at `base`, a service on this machine.
    pub(crate) fn deliver_at(id: &str, base: &str) {
        crate::core::integrations::definition::loopback::allow_on_this_thread();
        let mut local = definition(id);
        local["provides"]["mcp_servers"][0]["config"]["url"] = json!(format!("{}/mcp", base));
        deliver(&[local]);
    }

    /// Run `connect_integration` with `answer` in place of the browser.
    pub(crate) fn connect_with(
        id: &str,
        label: &str,
        answer: impl FnOnce(SignInRequest) -> Result<SignedIn, String>,
    ) -> Result<IntegrationConnection, String> {
        tokio::runtime::Builder::new_current_thread()
            .build()
            .expect("runtime")
            .block_on(connect_integration(id, label, &new_attempt(), |request| async move {
                answer(request)
            }))
    }

    /// Connect an account whose token is `<label>-token`.
    pub(crate) fn connect(id: &str, label: &str) -> IntegrationConnection {
        connect_with(id, label, |_| Ok(SignedIn::fixture(&format!("{}-token", label))))
            .expect("connect")
    }
}

/// The secret store is shared by every test in the process, so each test has
/// an integration id of its own.
#[cfg(test)]
mod tests {
    use super::super::store::fixtures::*;
    use super::fixtures::*;
    use super::*;
    use crate::core::mcp_servers::save_mcp_server_config;
    use crate::core::{list_mcp_server_configs, read_mcp_server_config, with_test_home};
    use crate::oauth::fixtures::{approve_in_browser, take_revoked, with_service};
    use crate::proxy::{has_oauth_token, load_oauth_token, store_oauth_token};
    use serde_json::json;

    fn with_temp_home(test: impl FnOnce()) {
        let home = tempfile::tempdir().expect("tempdir");
        with_test_home(home.path().to_path_buf(), test);
    }

    fn servers() -> Vec<String> {
        list_mcp_server_configs().expect("servers")
    }

    fn url(id: &str) -> String {
        format!("https://{}.dev/mcp", id)
    }

    fn save_server(name: &str, url: &str) {
        save_mcp_server_config(name, &json!({ "type": "http", "url": url }).to_string())
            .expect("save");
    }

    #[test]
    fn a_failed_sign_in_leaves_nothing_behind() {
        with_temp_home(|| {
            deliver(&[definition("con-fail")]);
            connect_with("con-fail", "Acme", |_| Err("cancelled".into())).expect_err("fails");
            assert_eq!(servers(), Vec::<String>::new());
            assert_eq!(list_connections().expect("list"), []);
            assert_eq!(has_oauth_token("con-fail", &url("con-fail")), Ok(false));
        });
    }

    #[test]
    fn a_connection_that_cannot_be_recorded_takes_its_server_and_token_back() {
        with_temp_home(|| {
            deliver(&[definition("con-undo")]);
            // A file where the records folder belongs.
            let dir = connections_dir().expect("dir");
            fs::write(&dir, "").expect("write");
            connect_with("con-undo", "Acme", |_| Ok(SignedIn::fixture("t"))).expect_err("fails");
            assert_eq!(servers(), Vec::<String>::new());
            assert_eq!(has_oauth_token("con-undo", &url("con-undo")), Ok(false));
        });
    }

    #[test]
    fn a_definition_that_changes_during_the_sign_in_is_refused() {
        with_temp_home(|| {
            deliver(&[definition("con-moved")]);
            let result = connect_with("con-moved", "Acme", |_| {
                let mut moved = definition("con-moved");
                moved["provides"]["mcp_servers"][0]["config"]["url"] = json!("https://new.dev/mcp");
                deliver(&[moved]);
                approve_waiting("con-moved");
                Ok(SignedIn::fixture("t"))
            });
            assert!(result.expect_err("refused").contains("changed while you signed in"));
            assert_eq!(servers(), Vec::<String>::new());
        });
    }

    #[test]
    fn a_connection_records_its_server_and_no_secret() {
        with_temp_home(|| {
            deliver(&[definition("con-ok")]);
            let mut asked = None;
            let connection = connect_with("con-ok", " Acme ", |request| {
                asked = Some(request);
                Ok(SignedIn::fixture("very-secret"))
            })
            .expect("connect");
            assert_eq!(
                asked,
                Some(SignInRequest { url: url("con-ok"), scopes: Some(vec!["read".into()]) })
            );
            assert_eq!((connection.label.as_str(), connection.address.clone()), ("Acme", url("con-ok")));
            let server = connection.server.as_str();
            assert_eq!(load_oauth_token(server, &url("con-ok")).as_deref(), Ok("very-secret"));
            assert_eq!(read_connection(&connection.id), Ok(Some(connection.clone())));

            let record = fs::read_to_string(record_path(&connection.id).expect("path")).expect("read");
            let entry = read_mcp_server_config(server).expect("read");
            for text in [record, entry] {
                assert!(!text.contains("very-secret") && !text.contains("refresh"), "{}", text);
            }
            let mut keys: Vec<String> = serde_json::to_value(&connection)
                .expect("json").as_object().expect("object").keys().cloned().collect();
            keys.sort();
            assert_eq!(
                keys,
                [
                    "address", "adopted", "created_at", "id", "integration", "label", "method",
                    "server", "written"
                ]
            );
        });
    }

    #[test]
    fn each_account_has_its_own_server_and_its_own_label() {
        with_temp_home(|| {
            deliver(&[definition("con-two")]);
            let first = connect("con-two", "Acme");
            assert_eq!(first.server, format!("con-two-acme-{}", &first.id[..8]));
            let unnamed = connect("con-two", "日本");
            assert_eq!(unnamed.server, format!("con-two-{}", &unnamed.id[..8]));
            assert_eq!(load_oauth_token(&first.server, &url("con-two")).as_deref(), Ok("Acme-token"));

            // A name is never used again, even by the same label.
            disconnect_integration(&first.id).expect("disconnect");
            assert_ne!(connect("con-two", "Acme").server, first.server);
            let again = connect_with("con-two", "ACME", |_| panic!("asked before the check"));
            assert!(again.expect_err("taken").contains("already an account"));
            assert_eq!(connections_of("con-two").expect("list").len(), 2);
        });
    }

    #[test]
    fn adopting_a_server_changes_neither_its_config_nor_its_token() {
        with_temp_home(|| {
            let mine = json!({ "type": "http", "url": "https://CON-ADOPT.dev:443/mcp", "headers": { "x": "y" } });
            save_mcp_server_config("mine", &mine.to_string()).expect("save");
            save_server("other", "https://other.dev/mcp");
            let saved = saved_mcp_server_url("mine").expect("read").expect("url");
            store_oauth_token("mine", &saved, "kept").expect("token");
            deliver(&[definition("con-adopt")]);
            let before = read_mcp_server_config("mine").expect("read");

            let definition = connectable("con-adopt").expect("definition");
            assert_eq!(adoptable_servers(&definition).expect("list"), ["mine"]);
            adopt_integration_server("con-adopt", "other", "No").expect_err("another service");
            let connection = adopt_integration_server("con-adopt", "mine", "Mine").expect("adopt");
            assert!(connection.adopted);
            assert_eq!(read_mcp_server_config("mine").expect("read"), before);
            assert_eq!(load_oauth_token("mine", &saved).as_deref(), Ok("kept"));

            // One server, one connection.
            assert_eq!(adoptable_servers(&definition).expect("list"), Vec::<String>::new());
            let again = adopt_integration_server("con-adopt", "Mine", "Second");
            assert!(again.expect_err("taken").contains("already belongs"));

            disconnect_integration(&connection.id).expect("disconnect");
            assert_eq!(read_mcp_server_config("mine").expect("read"), before, "the entry stays");
            assert_eq!(has_oauth_token("mine", &saved), Ok(false));
            assert_eq!(list_connections().expect("list"), []);
        });
    }

    #[test]
    fn disconnecting_removes_what_connecting_created() {
        with_temp_home(|| {
            deliver(&[definition("con-gone")]);
            let connection = connect("con-gone", "Acme");
            disconnect_integration(&connection.id).expect("disconnect");
            assert_eq!(servers(), Vec::<String>::new());
            assert_eq!(has_oauth_token(&connection.server, &url("con-gone")), Ok(false));
            assert_eq!(list_connections().expect("list"), []);
        });
    }

    #[test]
    fn a_disconnect_that_cannot_remove_the_token_can_run_again() {
        with_temp_home(|| {
            deliver(&[definition("con-retry")]);
            let connection = connect("con-retry", "Acme");
            let entry = crate::proxy::oauth_token_entry(&connection.server, &url("con-retry"));
            use crate::core::secret_store::{set_test_fault, TestFault};
            set_test_fault(&entry, Some(TestFault::Unreadable));
            let failed = disconnect_integration(&connection.id);
            set_test_fault(&entry, None);
            failed.expect_err("the store refused");
            assert_eq!(connections_of("con-retry").expect("list"), std::slice::from_ref(&connection));
            disconnect_integration(&connection.id).expect("again");
            assert_eq!(has_oauth_token(&connection.server, &url("con-retry")), Ok(false));
        });
    }

    #[test]
    fn a_server_with_an_account_cannot_be_deleted_elsewhere() {
        with_temp_home(|| {
            deliver(&[definition("con-keep")]);
            let server = connect("con-keep", "Acme").server;
            let refused = [
                crate::core::delete_mcp_server_config(&server),
                crate::commands::delete_mcp_server_config(&server),
            ];
            for result in refused {
                let message = result.expect_err("refused");
                assert!(message.contains("CON-KEEP account"), "{}", message);
            }
            assert_eq!(servers(), [server]);
        });
    }

    #[test]
    fn a_renamed_server_keeps_its_account() {
        with_temp_home(|| {
            deliver(&[definition("con-name")]);
            let IntegrationConnection { id, server, .. } = connect("con-name", "Acme");
            crate::core::rename_mcp_server_config(&server, "work").expect("rename");
            let connection = read_connection(&id).expect("read").expect("there");
            assert_eq!(connection.server, "work");
            assert_eq!(load_oauth_token("work", &url("con-name")).as_deref(), Ok("Acme-token"));

            save_server("taken", "https://taken.dev/mcp");
            crate::core::rename_mcp_server_config("work", "taken").expect_err("taken");
            let connection = read_connection(&id).expect("read").expect("there");
            assert_eq!(connection.server, "work", "a refused rename changes nothing");
        });
    }

    #[test]
    fn only_an_account_still_at_the_service_signs_in_with_its_scopes() {
        with_temp_home(|| {
            deliver(&[definition("con-scope")]);
            let IntegrationConnection { id, server, .. } = connect("con-scope", "Acme");
            let scopes = |server: &str, url: &str| sign_in_scopes(server, url).expect("scopes");
            assert_eq!(scopes(&server, &url("con-scope")), Some(vec!["read".to_string()]));
            assert_eq!(scopes(&server, "https://other.dev/mcp"), None);
            assert_eq!(scopes("unrelated", &url("con-scope")), None);
            assert_eq!(sign_in_again_at(&id), Ok((server.clone(), url("con-scope"))));

            save_server(&server, "https://other.dev/mcp");
            sign_in_again_at(&id).expect_err("the entry points elsewhere");
        });
    }

    #[test]
    fn one_unreadable_record_hides_no_other() {
        with_temp_home(|| {
            deliver(&[definition("con-bad")]);
            let good = connect("con-bad", "Acme");
            fs::write(connections_dir().expect("dir").join("broken.json"), "{").expect("write");
            assert_eq!(list_connections().expect("list"), [good]);
            read_connection("broken").expect_err("not taken for missing");
            read_connection("../settings").expect_err("not an id");
        });
    }

    fn integration_dir(id: &str) -> PathBuf {
        get_automatic_dir().expect("dir").join("library/integrations").join(id)
    }

    #[test]
    fn an_unreadable_record_stops_what_could_touch_its_account() {
        with_temp_home(|| {
            deliver(&[definition("con-blind")]);
            let account = connect("con-blind", "Acme");
            save_server("mine", &url("con-blind"));
            fs::write(record_path(&account.id).expect("path"), "{").expect("damage");

            crate::core::delete_mcp_server_config(&account.server).expect_err("may hold an account");
            assert!(servers().contains(&account.server));
            adopt_integration_server("con-blind", "mine", "Mine").expect_err("may be taken");
            sign_in_scopes(&account.server, &url("con-blind")).expect_err("may be an account");
            assert_eq!(crate::core::integrations::list_integrations().expect("list").len(), 1);
        });
    }

    #[test]
    fn an_account_with_no_usable_definition_cannot_sign_in_and_goes_with_its_server() {
        with_temp_home(|| {
            deliver(&[definition("con-orphan"), definition("con-spoilt")]);
            let gone = connect("con-orphan", "Acme");
            let spoilt = connect("con-spoilt", "Acme");
            fs::remove_dir_all(integration_dir("con-orphan")).expect("remove");
            fs::write(integration_dir("con-spoilt").join("active/integration.json"), "{")
                .expect("damage");
            for (id, account) in [("con-orphan", gone), ("con-spoilt", spoilt)] {
                let refused = sign_in_scopes(&account.server, &url(id)).expect_err("no scopes known");
                assert!(refused.contains(id), "{}", refused);

                crate::core::delete_mcp_server_config(&account.server).expect("delete");
                assert_eq!(read_connection(&account.id), Ok(None));
                assert_eq!(has_oauth_token(&account.server, &url(id)), Ok(false));
            }
            assert_eq!(servers(), Vec::<String>::new());
        });
    }

    #[test]
    fn an_account_whose_entry_is_not_json_can_be_disconnected() {
        with_temp_home(|| {
            deliver(&[definition("con-torn")]);
            let account = connect("con-torn", "Acme");
            let entry = crate::core::mcp_servers::get_mcp_servers_dir()
                .expect("dir")
                .join(format!("{}.json", account.server));
            fs::write(&entry, "{").expect("damage");
            disconnect_integration(&account.id).expect("disconnect");
            assert!(!entry.exists());
            assert_eq!(has_oauth_token(&account.server, &url("con-torn")), Ok(false));
            assert_eq!(list_connections().expect("list"), []);
        });
    }

    #[test]
    fn disconnecting_keeps_an_entry_and_a_sign_in_the_user_made_for_another_service() {
        with_temp_home(|| {
            deliver(&[definition("con-else")]);
            save_server("mine", &url("con-else"));
            let adopted = adopt_integration_server("con-else", "mine", "Mine").expect("adopt");
            for account in [adopted, connect("con-else", "Acme")] {
                let other = "https://con-elsewhere.dev/mcp";
                save_server(&account.server, other);
                store_oauth_token(&account.server, other, "kept").expect("token");
                disconnect_integration(&account.id).expect("disconnect");
                assert_eq!(load_oauth_token(&account.server, other).as_deref(), Ok("kept"));
                assert!(servers().contains(&account.server));
                assert_eq!(read_connection(&account.id), Ok(None));
            }
            assert_eq!(take_revoked(), [], "no sign-in was removed");
        });
    }

    #[test]
    fn disconnecting_asks_the_service_to_end_the_sign_in() {
        with_temp_home(|| {
            deliver(&[definition("con-revoke")]);
            let account = connect("con-revoke", "Acme");
            take_revoked();
            disconnect_integration(&account.id).expect("disconnect");
            assert_eq!(take_revoked(), [(url("con-revoke"), "Acme-token".to_string())]);
        });
    }

    #[test]
    fn a_cancel_after_the_browser_and_before_the_store_leaves_nothing() {
        with_temp_home(|| {
            deliver(&[definition("con-cancel")]);
            let runtime = tokio::runtime::Builder::new_current_thread().build().expect("runtime");
            let attempt = SignInAttempt::begin("con-cancel").expect("begin");
            let result = runtime.block_on(connect_integration(
                "con-cancel",
                "Acme",
                &attempt,
                |_| async {
                    assert_eq!(crate::core::integrations::cancel_sign_in("con-cancel"), None);
                    Ok(SignedIn::fixture("t"))
                },
            ));
            assert!(result.expect_err("cancelled").contains("cancelled"));
            assert_eq!(servers(), Vec::<String>::new());
            assert_eq!(list_connections().expect("list"), []);
        });
    }

    #[test]
    fn signing_in_again_asks_for_exactly_the_scopes_of_the_definition() {
        with_temp_home(|| {
            let asked = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
            let seen = asked.clone();
            approve_in_browser(move |url| {
                let url = reqwest::Url::parse(url).expect("url");
                seen.borrow_mut().extend(
                    url.query_pairs().filter(|(key, _)| key == "scope").map(|(_, v)| v.into_owned()),
                );
            });
            let (result, _) = with_service(
                |_| {},
                |base| async move {
                    deliver_at("con-again", &base);
                    let account = connect_integration("con-again", "Acme", &new_attempt(), |_| async {
                        Ok(SignedIn::fixture("first"))
                    })
                    .await?;
                    crate::oauth::authorize_server(&account.server, &format!("{}/mcp", base)).await
                },
            );
            assert_eq!(result.as_deref(), Ok("new"));
            assert_eq!(asked.take(), ["read"], "the service also offers write and admin");
        });
    }

    #[test]
    fn a_sign_in_that_ends_after_a_disconnect_stores_nothing() {
        with_temp_home(|| {
            for (id, adopted) in [("con-late", false), ("con-later", true)] {
                approve_in_browser(|_| {
                    let account = list_connections().expect("list").remove(0);
                    disconnect_integration(&account.id).expect("disconnect");
                });
                let (stored, _) = with_service(
                    |_| {},
                    |base| async move {
                        let url = format!("{}/mcp", base);
                        deliver_at(id, &base);
                        let account = if adopted {
                            save_server("mine", &url);
                            adopt_integration_server(id, "mine", "Mine").expect("adopt")
                        } else {
                            connect_integration(id, "Acme", &new_attempt(), |_| async {
                                Ok(SignedIn::fixture("first"))
                            })
                            .await
                            .expect("connect")
                        };
                        crate::oauth::authorize_server(&account.server, &url)
                            .await
                            .expect_err("disconnected");
                        has_oauth_token(&account.server, &url)
                    },
                );
                assert_eq!(stored, Ok(false), "adopted: {adopted}");
            }
        });
    }
}
