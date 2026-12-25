//! MCP Proxy — transparent stdio-to-HTTP bridge with keychain-backed auth.
//!
//! Launched via `automatic mcp-proxy <server-name>`.
//! Reads the server URL from `~/.automatic/mcp_servers/<name>.json`,
//! loads the OAuth bearer token from the system keychain, and relays
//! JSON-RPC messages between stdin/stdout and the remote HTTP server.
//! The token never touches any file on disk.

use reqwest::header::{HeaderMap, HeaderName, HeaderValue, ACCEPT, AUTHORIZATION, CONTENT_TYPE};
use serde_json::Value;
use std::collections::HashMap;
use std::io::{self, BufRead, Write};
use std::sync::{Arc, Mutex, OnceLock};

// ── Constants ────────────────────────────────────────────────────────────────

const SESSION_HEADER: &str = "mcp-session-id";
const MCP_PROTOCOL_VERSION_HEADER: &str = "mcp-protocol-version";
const MCP_PROTOCOL_VERSION: &str = "2025-06-18";

// ── Keychain helpers ─────────────────────────────────────────────────────────
//
// All entries go through `core::secret_store`, which keeps them under one
// keychain service name (debug: "automatic_desktop_dev", release:
// "automatic_desktop"). This avoids a macOS keyring issue where dynamic
// service names pass
// `set_password` but fail `get_password`. Entries are differentiated by the
// *user* field instead.
//
// An OAuth secret is filed under the server's name and the URL it was issued
// for. Every function here takes both, so a secret is only ever found for
// that pair. The proxy reads the saved URL, asks for the token for that URL,
// and sends it there. A token issued for another URL is not found, whatever
// happened to the server's config in between. Deleting and moving entries
// when a server changes is tidying. Nothing depends on it for safety.

use crate::core::secret_store;
use crate::core::store_reads::{FailedReads, StoreRead};
use sha2::{Digest, Sha256};

/// The store entries for one server at one URL.
struct OAuthEntries {
    /// The bearer token.
    token: String,
    /// The credentials blob, which holds the refresh token.
    credentials: String,
}

/// The entries for `server_name` at `url`.
///
/// The URL is hashed in the form [`crate::core::comparable_mcp_url`] gives
/// it, so the same URL written two ways has one entry, and the URL does not
/// show in the keychain's list. A server name cannot contain `/`, so these
/// names never collide with the entries of [`legacy_oauth_entries`].
///
/// An error means the URL is empty. A server with no URL has no OAuth secrets.
fn oauth_entries(server_name: &str, url: &str) -> Result<OAuthEntries, String> {
    let url = crate::core::comparable_mcp_url(url).ok_or_else(|| {
        format!(
            "MCP server '{}' has no URL, so it has no OAuth secrets",
            server_name
        )
    })?;
    let url_key = hex::encode(Sha256::digest(url.as_bytes()));
    Ok(OAuthEntries {
        token: format!("mcp_oauth_token_{}/{}", server_name, url_key),
        credentials: format!("mcp_oauth_creds_{}/{}", server_name, url_key),
    })
}

/// The entries older versions used, filed under the server's name alone.
///
/// Nothing is stored under these any more. [`find_oauth_token`] moves what it
/// finds to the entries for the server's URL.
fn legacy_oauth_entries(server_name: &str) -> OAuthEntries {
    OAuthEntries {
        token: format!("mcp_oauth_token_{}", server_name),
        credentials: format!("mcp_oauth_creds_{}", server_name),
    }
}

/// The store entry of a server's token at `url`, for a test that gives the
/// store a fault.
#[cfg(test)]
pub(crate) fn oauth_token_entry(server_name: &str, url: &str) -> String {
    oauth_entries(server_name, url).expect("a url").token
}

/// Test support: leave an HTTP server at `url` in the registry with a token
/// in the store, and return the token's store entry.
///
/// Both are written directly. A save or a sign-in would leave an answer in
/// the presence cache, and a test that gives the store a fault needs the next
/// check to read the store. Call it inside a test home.
#[cfg(test)]
pub(crate) fn leave_signed_in_server(server_name: &str, url: &str) -> String {
    let dir = crate::core::get_mcp_servers_dir().expect("registry dir");
    std::fs::create_dir_all(&dir).expect("create the registry");
    let config = serde_json::json!({ "type": "http", "url": url }).to_string();
    std::fs::write(dir.join(format!("{}.json", server_name)), config).expect("write the server");
    let entry = oauth_token_entry(server_name, url);
    secret_store::store_secret(&entry, "access-token").expect("store the token");
    entry
}

/// Remembers, per token entry, whether an OAuth token is present in the
/// keychain.
///
/// Presence can only be established by reading the token, and sync walks every
/// server of every project on each run. On macOS each read is a separate access
/// check that can raise its own password dialog, so the answer is kept for the
/// life of the process and invalidated whenever this process stores or deletes
/// a token.
fn token_presence_cache() -> &'static Mutex<HashMap<String, bool>> {
    static CACHE: OnceLock<Mutex<HashMap<String, bool>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

/// The token presence reads that failed, for [`StoreRead::Background`]
/// checks.
fn failed_token_reads() -> &'static FailedReads {
    static FAILED: OnceLock<FailedReads> = OnceLock::new();
    FAILED.get_or_init(FailedReads::default)
}

/// Remembers OAuth token values, per token entry, for the life of the
/// process.
///
/// The MCP server list checks every signed-in server in the background, and
/// the detail panel checks one again when it opens. On macOS each keychain
/// read is a separate access check that can raise its own password dialog,
/// so reading the token on every check would prompt over and over. A value is
/// read from the store once per run and kept here.
///
/// Every place that changes what [`token_presence_cache`] knows also drops
/// the value here: a store, a delete, a discard, a rename and a refresh, all
/// of which go through [`set_cached_token_presence`] or
/// [`remember_discarded_token`]. A store then puts the new value back. A token
/// another process changes is not seen until restart, as for presence, except
/// that a check the server refuses drops the value through
/// [`forget_cached_oauth_token_value`]. Only this process's memory holds the
/// values. They are never written anywhere.
///
/// Each entry also has a generation, which every change to the entry moves
/// on. A read records the generation before it asks the store, and its answer
/// is kept only if the generation is unchanged when it returns. A read that
/// races a revoke or a refresh therefore cannot put back the old token.
fn token_value_cache() -> &'static Mutex<TokenValues> {
    static CACHE: OnceLock<Mutex<TokenValues>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(TokenValues::default()))
}

#[derive(Default)]
struct TokenValues {
    values: HashMap<String, String>,
    generations: HashMap<String, u64>,
}

impl TokenValues {
    fn generation(&self, token_entry: &str) -> u64 {
        self.generations.get(token_entry).copied().unwrap_or(0)
    }

    /// Forget the value under `token_entry` and refuse reads that started
    /// before now.
    fn invalidate(&mut self, token_entry: &str) {
        self.values.remove(token_entry);
        *self.generations.entry(token_entry.to_string()).or_insert(0) += 1;
    }
}

/// The generation of `token_entry`, to record before a store read.
fn token_generation(token_entry: &str) -> u64 {
    token_value_cache()
        .lock()
        .map(|cache| cache.generation(token_entry))
        .unwrap_or(0)
}

fn cached_token_value(token_entry: &str) -> Option<String> {
    token_value_cache()
        .lock()
        .ok()
        .and_then(|cache| cache.values.get(token_entry).cloned())
}

/// Remember what a store read found, unless the entry changed since the read
/// started at `generation`. `present` is the presence answer to keep, if
/// any, and `token` the value. Returns whether anything was kept.
///
/// The value lock is held while the presence cache is written, so a change
/// cannot slip between the generation check and the writes.
fn remember_read_if_current(
    token_entry: &str,
    generation: u64,
    present: Option<bool>,
    token: Option<&str>,
) -> bool {
    let Ok(mut values) = token_value_cache().lock() else {
        return false;
    };
    if values.generation(token_entry) != generation {
        return false;
    }
    if let Some(present) = present {
        if let Ok(mut cache) = token_presence_cache().lock() {
            cache.insert(token_entry.to_string(), present);
        }
    }
    if let Some(token) = token {
        values.values.insert(token_entry.to_string(), token.to_string());
    }
    true
}

fn drop_cached_token_value(token_entry: &str) {
    if let Ok(mut cache) = token_value_cache().lock() {
        cache.invalidate(token_entry);
    }
}

/// Drop the remembered token value of a server at `url`, so the next read
/// asks the store. For a check the server refused: another process, such as
/// an agent's proxy, may have refreshed the token since this one read it.
pub(crate) fn forget_cached_oauth_token_value(server_name: &str, url: &str) {
    if let Ok(entries) = oauth_entries(server_name, url) {
        drop_cached_token_value(&entries.token);
    }
}

/// Record what this process just did to the token under `token_entry`:
/// `Some(present)` when the store confirmed it, `None` when the outcome is
/// not known and the next check must read the store.
///
/// The generation bump and the presence are written under the value lock in
/// one step, so no other change can come between them.
fn record_token_change(token_entry: &str, present: Option<bool>) {
    let Ok(mut values) = token_value_cache().lock() else {
        return;
    };
    values.invalidate(token_entry);
    if let Ok(mut cache) = token_presence_cache().lock() {
        match present {
            Some(present) => {
                cache.insert(token_entry.to_string(), present);
            }
            None => {
                cache.remove(token_entry);
            }
        }
    }
}

fn set_cached_token_presence(token_entry: &str, present: bool) {
    record_token_change(token_entry, Some(present));
}

/// Remember what a discard left of the token under `token_entry`.
///
/// "No token" is only remembered when the store confirmed that the token is
/// gone. After a discard that failed, the token may still be stored, so no
/// answer is kept and the next check reads the store.
fn remember_discarded_token(token_entry: &str, gone: bool) {
    record_token_change(token_entry, gone.then_some(false));
}

/// Store the OAuth bearer token issued to a server for `url`.
pub fn store_oauth_token(server_name: &str, url: &str, token: &str) -> Result<(), String> {
    let entries = oauth_entries(server_name, url)?;
    let started = begin_token_store(&entries.token);
    secret_store::store_secret(&entries.token, token)?;
    finish_token_store(&entries.token, started, token);
    Ok(())
}

/// Drop what is remembered under `token_entry` before a store write, and
/// return the generation the write starts from.
///
/// The remembered value is out of date once the store is asked to change,
/// even if the store then fails.
fn begin_token_store(token_entry: &str) -> u64 {
    let Ok(mut values) = token_value_cache().lock() else {
        return 0;
    };
    values.invalidate(token_entry);
    values.generation(token_entry)
}

/// Remember `token` as stored under `token_entry`, unless the entry changed
/// since the write began at `started`.
///
/// A revoke can run whole between the store write and this call. Its delete
/// may then have removed this token, so the order of the two in the store is
/// unknown. In that case nothing is remembered for the entry, and the next
/// check reads the store. Otherwise the generation bump, the presence and the
/// value are written in one step under the value lock, which also turns away
/// a read that began before the write finished.
fn finish_token_store(token_entry: &str, started: u64, token: &str) {
    let Ok(mut values) = token_value_cache().lock() else {
        return;
    };
    let unchanged = values.generation(token_entry) == started;
    values.invalidate(token_entry);
    if unchanged {
        values
            .values
            .insert(token_entry.to_string(), token.to_string());
    }
    if let Ok(mut cache) = token_presence_cache().lock() {
        if unchanged {
            cache.insert(token_entry.to_string(), true);
        } else {
            cache.remove(token_entry);
        }
    }
}

/// Load the OAuth bearer token issued to a server for `url`.
///
/// Returns an error when none is stored for that URL, as well as when the
/// store fails.
pub fn load_oauth_token(server_name: &str, url: &str) -> Result<String, String> {
    let entries = oauth_entries(server_name, url)?;
    find_oauth_token(server_name, url, &entries)?.ok_or_else(|| {
        format!(
            "no OAuth token is stored for MCP server '{}' at its URL",
            server_name
        )
    })
}

/// What a look for a server's token found.
struct TokenLookup {
    token: Option<String>,
    /// False when the record of old URLs could not be read. An old token may
    /// then be adopted by a later look, so "no token" is this look's answer
    /// only and must not be remembered.
    settled: bool,
}

/// The token in `entries`, or the one an older version stored for the server.
///
/// `url` is the URL `entries` are for. The older token is only looked for
/// when that is the URL it was issued for, as [`adopt_legacy_secrets`]
/// explains.
fn find_oauth_token(
    server_name: &str,
    url: &str,
    entries: &OAuthEntries,
) -> Result<Option<String>, String> {
    if let Some(token) = cached_token_value(&entries.token) {
        return Ok(Some(token));
    }
    let generation = token_generation(&entries.token);
    let token = look_for_oauth_token(server_name, url, entries)?.token;
    if let Some(token) = &token {
        remember_read_if_current(&entries.token, generation, None, Some(token));
    }
    Ok(token)
}

fn look_for_oauth_token(
    server_name: &str,
    url: &str,
    entries: &OAuthEntries,
) -> Result<TokenLookup, String> {
    let settled = |token| TokenLookup { token, settled: true };
    if let Some(token) = secret_store::load_secret_if_present(&entries.token)? {
        return Ok(settled(Some(token)));
    }
    // The record of old URLs is a file, not the secret store. When it cannot
    // be read, the old secrets go unused, as `legacy_oauth_url_is` says. An
    // error here would stop every sync of a server that has no token, with
    // nothing in the app to repair the file.
    match crate::core::legacy_oauth_url_is(server_name, url) {
        Ok(true) => adopt_legacy_secrets(server_name, entries).map(settled),
        Ok(false) => Ok(settled(None)),
        Err(e) => {
            // This look is repeated on every check while the record stays
            // unreadable, so the warning is given once for each server.
            if first_warning_about_url_record(server_name) {
                eprintln!(
                    "warning: could not tell whether an older version stored a token for MCP server '{}', so any such token is not used: {}",
                    server_name, e
                );
            }
            Ok(TokenLookup {
                token: None,
                settled: false,
            })
        }
    }
}

/// Whether this process has not yet warned that the record of old URLs
/// could not be read for `server_name`.
fn first_warning_about_url_record(server_name: &str) -> bool {
    static WARNED: OnceLock<Mutex<std::collections::HashSet<String>>> = OnceLock::new();
    WARNED
        .get_or_init(Default::default)
        .lock()
        .map(|mut warned| warned.insert(server_name.to_string()))
        .unwrap_or(true)
}

/// Move the secrets an older version stored under the server's name alone to
/// `entries`, and return the token. `None` when there is no such token.
///
/// The old entries do not say which URL they were issued for. The caller has
/// checked that `entries` are for the URL the server had when this version
/// first ran, which [`crate::core::legacy_oauth_url_is`] records. A server
/// whose URL has changed since, or that was created since, adopts nothing.
///
/// The new entries are written first, so a second process asking at the same
/// moment finds the token in one place or the other. The old token is then
/// deleted, and the adoption is undone unless the store confirms that delete.
/// An old token is so adopted at most once.
///
/// The old credentials move with the token and are never adopted alone.
/// Without that, credentials left behind could later refresh into a token
/// for another URL.
///
/// A store that fails part way through is an error, never "no token". The
/// old token is still stored, and the next call tries again. Old credentials
/// that cannot be read stop the adoption: going on would delete them unread,
/// and the token could then never refresh.
///
/// The adoption runs under [`lock_oauth_secrets`]. A revoke between the read
/// of the old token and the write of the new one would otherwise delete
/// both, and the write would then put the token back.
fn adopt_legacy_secrets(
    server_name: &str,
    entries: &OAuthEntries,
) -> Result<Option<String>, String> {
    let _lock = lock_oauth_secrets()?;
    let legacy = legacy_oauth_entries(server_name);
    let Some(token) = secret_store::load_secret_if_present(&legacy.token)? else {
        // Another process may have adopted the token while this one waited
        // for the lock. Its caller read the new entry before that.
        return secret_store::load_secret_if_present(&entries.token);
    };
    #[cfg(test)]
    tests::pause_adoption_if_asked(server_name);
    let credentials = secret_store::load_secret_if_present(&legacy.credentials).map_err(|e| {
        format!(
            "the OAuth credentials an older version stored for MCP server '{}' could not be read, so its token was not used: {}",
            server_name, e
        )
    })?;

    if let Some(credentials) = &credentials {
        secret_store::store_secret(&entries.credentials, credentials)?;
    }
    secret_store::store_secret(&entries.token, &token)?;
    if let Some(problem) = remove_secret(&legacy.token).problem() {
        discard_secret(&entries.credentials, "the OAuth credentials", server_name);
        discard_secret(&entries.token, "the OAuth token", server_name);
        return Err(format!(
            "the OAuth token of MCP server '{}' is in an old store entry that could not be deleted, so it was not used: {}",
            server_name, problem
        ));
    }
    discard_secret(&legacy.credentials, "the old OAuth credentials", server_name);
    Ok(Some(token))
}

/// The file [`lock_oauth_secrets`] locks, in the Automatic config folder.
const OAUTH_SECRETS_LOCK_FILE: &str = "oauth-secrets.lock";

thread_local! {
    static OAUTH_SECRETS_LOCK_HELD: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// An exclusive hold on the OAuth secrets lock. Dropping it releases the lock.
struct OAuthSecretsLock {
    // Closing the file releases the lock.
    _file: std::fs::File,
}

impl Drop for OAuthSecretsLock {
    fn drop(&mut self) {
        OAUTH_SECRETS_LOCK_HELD.with(|held| held.set(false));
    }
}

/// Take the lock that serialises the adoption of an older version's secrets
/// against the deletes that revoke or forget a server's secrets.
///
/// An adoption reads the old token, then writes it under the new entry. It
/// can run in the GUI and in each agent's `mcp-proxy` at once, so an
/// in-process mutex is not enough. The lock is advisory and lives on its own
/// file, as `with_sources_lock` in `core::remote_sources` does. A nested
/// call on the same thread would wait on itself forever, so it is refused
/// with an error instead.
fn lock_oauth_secrets() -> Result<OAuthSecretsLock, String> {
    if OAUTH_SECRETS_LOCK_HELD.with(|held| held.get()) {
        return Err("the OAuth secrets lock is already held on this thread".to_string());
    }
    let dir = crate::core::get_automatic_dir()?;
    std::fs::create_dir_all(&dir)
        .map_err(|e| format!("Failed to create {}: {}", dir.display(), e))?;
    let lock_path = dir.join(OAUTH_SECRETS_LOCK_FILE);
    let file = std::fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .open(&lock_path)
        .map_err(|e| format!("Failed to open {}: {}", lock_path.display(), e))?;
    file.lock()
        .map_err(|e| format!("Failed to lock {}: {}", lock_path.display(), e))?;
    OAUTH_SECRETS_LOCK_HELD.with(|held| held.set(true));
    Ok(OAuthSecretsLock { _file: file })
}

/// Delete every OAuth secret of a server, for a revoke.
///
/// The secrets are the ones filed under `url`, and any an older version
/// stored under the server's name alone. The token for `url` goes last, so a
/// failure leaves it in place for a retry. Returns an error when no token is
/// stored for `url`, after removing everything else.
///
/// The deletes run under [`lock_oauth_secrets`], so an adoption running at
/// the same time finishes first and its token is then deleted, or starts
/// after and finds nothing to adopt.
pub fn revoke_oauth_secrets(server_name: &str, url: &str) -> Result<(), String> {
    let _lock = lock_oauth_secrets()?;
    delete_legacy_oauth_secrets(server_name)?;
    delete_oauth_credentials(server_name, url)?;
    delete_oauth_token(server_name, url)
}

/// Store what a sign-in or a refresh brought back, unless it is out of date.
///
/// Both take time, and the user can disconnect the account, delete the server
/// or point it elsewhere meanwhile. `store` runs only while the entry still
/// has `url` and still belongs to `account`, the integration connection it
/// belonged to at the start. It runs under [`lock_oauth_secrets`], which every
/// delete of these secrets takes too.
pub(crate) fn store_if_current<T>(
    server_name: &str,
    url: &str,
    account: Option<&str>,
    store: impl FnOnce() -> Result<T, String>,
) -> Result<T, String> {
    let _lock = lock_oauth_secrets()?;
    let same_account = crate::core::integrations::account_of_server(server_name)?.as_deref() == account;
    if !same_account || !crate::core::mcp_server_url_is(server_name, url)? {
        return Err(format!(
            "MCP server '{}' was changed or disconnected meanwhile, so this sign-in was not kept. Sign in again.",
            server_name
        ));
    }
    store()
}

/// Delete every OAuth secret of a server, for an account being disconnected.
///
/// Like [`revoke_oauth_secrets`], and a server that is already signed out is
/// a success, so a disconnect that stopped half way can run again. A store
/// that cannot confirm the secrets are gone is an error.
pub(crate) fn remove_oauth_sign_in(server_name: &str, url: &str) -> Result<(), String> {
    let _lock = lock_oauth_secrets()?;
    delete_legacy_oauth_secrets(server_name)?;
    delete_oauth_credentials(server_name, url)?;
    let entries = oauth_entries(server_name, url)?;
    let problem = remove_secret(&entries.token).problem();
    remember_discarded_token(&entries.token, problem.is_none());
    match problem {
        None => Ok(()),
        Some(problem) => Err(format!(
            "could not delete the OAuth token for '{}': {}",
            server_name, problem
        )),
    }
}

/// Delete the OAuth bearer token issued to a server for `url`.
///
/// Returns an error when none is stored, matching the store. A revoke relies
/// on that.
pub fn delete_oauth_token(server_name: &str, url: &str) -> Result<(), String> {
    let entries = oauth_entries(server_name, url)?;
    drop_cached_token_value(&entries.token);
    secret_store::delete_secret(&entries.token)?;
    set_cached_token_presence(&entries.token, false);
    Ok(())
}

/// The OAuth bearer token issued to a server for `url`, or `None` when none
/// is stored for that URL.
///
/// A store that cannot be read is an error, never `None`. A server with no
/// URL has no token.
pub fn load_oauth_token_if_present(server_name: &str, url: &str) -> Result<Option<String>, String> {
    let Ok(entries) = oauth_entries(server_name, url) else {
        return Ok(None);
    };
    find_oauth_token(server_name, url, &entries)
}

/// Check whether an OAuth token is stored for a server at `url`.
///
/// The result is cached for the life of the process. A token added or removed
/// by another process is therefore not observed until restart.
///
/// A store that cannot be read is an error. Sync chooses between the proxy
/// stub and the server's own URL on this answer, so "could not read" must not
/// pass as "no token". The error is not cached, and the next call reads the
/// store again.
pub fn has_oauth_token(server_name: &str, url: &str) -> Result<bool, String> {
    oauth_token_presence(server_name, url, StoreRead::Now)
}

/// [`has_oauth_token`] for a caller that says who is asking. A background
/// check reports a recent failed read again without asking the store, as
/// [`StoreRead`] explains.
pub(crate) fn oauth_token_presence(
    server_name: &str,
    url: &str,
    read: StoreRead,
) -> Result<bool, String> {
    let Ok(entries) = oauth_entries(server_name, url) else {
        return Ok(false);
    };
    if let Ok(cache) = token_presence_cache().lock() {
        if let Some(present) = cache.get(&entries.token) {
            return Ok(*present);
        }
    }
    if let Some(error) = failed_token_reads().remembered(&entries.token, read) {
        return Err(error);
    }

    let generation = token_generation(&entries.token);
    let lookup = look_for_oauth_token(server_name, url, &entries).map_err(|e| {
        format!(
            "could not check for an OAuth token for MCP server '{}': {}",
            server_name, e
        )
    });
    failed_token_reads().record(&entries.token, &lookup);
    let lookup = lookup?;
    let present = lookup.token.is_some();
    remember_read_if_current(
        &entries.token,
        generation,
        lookup.settled.then_some(present),
        lookup.token.as_deref(),
    );
    Ok(present)
}

/// Store OAuth credentials (client_id + token JSON) for refresh support.
pub fn store_oauth_credentials(
    server_name: &str,
    url: &str,
    credentials_json: &str,
) -> Result<(), String> {
    secret_store::store_secret(&oauth_entries(server_name, url)?.credentials, credentials_json)
}

/// Whether refresh credentials with a refresh token are stored for a server
/// at `url`. Anything that cannot be read or parsed counts as no.
pub(crate) fn has_oauth_refresh_token(server_name: &str, url: &str) -> bool {
    let Ok(entries) = oauth_entries(server_name, url) else {
        return false;
    };
    let Ok(Some(json)) = secret_store::load_secret_if_present(&entries.credentials) else {
        return false;
    };
    serde_json::from_str::<crate::oauth::StoredOAuthCredentials>(&json)
        .map(|creds| creds.refresh_token.is_some_and(|t| !t.is_empty()))
        .unwrap_or(false)
}

/// Load the stored OAuth credentials JSON for a server at `url`.
pub fn load_oauth_credentials(server_name: &str, url: &str) -> Result<String, String> {
    secret_store::load_secret(&oauth_entries(server_name, url)?.credentials)
}

/// Delete the stored OAuth credentials, which hold the refresh token.
///
/// A missing entry is success. Authorising stores the credentials after the
/// token and carries on when that store fails, so a server can have a token
/// and no credentials. Revoking it must still work.
///
/// The call succeeds only when the store confirms that nothing is left. A
/// read that fails is an error, because the credentials may still be there.
/// A revoke is the user asking for the secrets to be gone, so it must not
/// report success on a guess.
pub fn delete_oauth_credentials(server_name: &str, url: &str) -> Result<(), String> {
    let entries = oauth_entries(server_name, url)?;
    match remove_secret(&entries.credentials).problem() {
        None => Ok(()),
        Some(problem) => Err(format!(
            "could not delete the OAuth credentials for '{}': {}",
            server_name, problem
        )),
    }
}

/// What became of a secret that was to be deleted.
pub(crate) enum Removal {
    /// Nothing is stored under the entry now.
    Gone,
    /// The store answered, and the secret is still there.
    StillStored { delete_err: String },
    /// The delete failed, and the store could not be read to see whether the
    /// secret is there.
    Unconfirmed { delete_err: String, read_err: String },
}

impl Removal {
    /// Why the secret may still be stored, or `None` when it is gone.
    pub(crate) fn problem(&self) -> Option<String> {
        match self {
            Removal::Gone => None,
            Removal::StillStored { delete_err } => {
                Some(format!("the store still holds it ({})", delete_err))
            }
            Removal::Unconfirmed { delete_err, read_err } => Some(format!(
                "the store could not be read to check ({}; delete failed with: {})",
                read_err, delete_err
            )),
        }
    }
}

/// Delete the secret under `entry`.
///
/// `delete_secret` reports a missing entry and a failed delete the same way,
/// so a failed delete is checked by reading the entry back. The delete is
/// tried first, so a secret that exists is removed without being read.
pub(crate) fn remove_secret(entry: &str) -> Removal {
    let Err(delete_err) = secret_store::delete_secret(entry) else {
        return Removal::Gone;
    };
    match secret_store::load_secret_if_present(entry) {
        Ok(None) => Removal::Gone,
        Ok(Some(_)) => Removal::StillStored { delete_err },
        Err(read_err) => Removal::Unconfirmed { delete_err, read_err },
    }
}

/// Delete a secret that nothing should use any more, and say whether the
/// store confirmed that it is gone. A failure is logged and not returned as
/// an error.
///
/// This is tidying. A secret left behind is still filed under its server name
/// and URL, so it can only ever be found for that pair. Failing the caller
/// would stop a delete, rename or save wherever the store cannot be reached,
/// which on Linux with no Secret Service is always.
fn discard_secret(entry: &str, what: &str, server_name: &str) -> bool {
    discard_secret_reporting(entry, what, server_name).is_none()
}

/// Like [`discard_secret`], and return a description of the failure, for a
/// caller that reports it to the user.
fn discard_secret_reporting(entry: &str, what: &str, server_name: &str) -> Option<String> {
    let problem = remove_secret(entry).problem()?;
    let message = format!(
        "could not delete {} of MCP server '{}': {}",
        what, server_name, problem
    );
    eprintln!("warning: {}", message);
    Some(message)
}

/// Delete the OAuth secrets a server holds for `url`, and any that an older
/// version stored under its name alone. Failures are logged, as
/// [`discard_secret`] explains.
///
/// Call this when a server is deleted or stops using `url`. The old entries
/// go too. They were issued for a URL the server no longer has, so nothing
/// will use them.
pub fn forget_oauth_secrets(server_name: &str, url: &str) {
    forget_oauth_secrets_reporting(server_name, url);
}

/// Like [`forget_oauth_secrets`], and return a description of each secret
/// the store would not delete.
pub fn forget_oauth_secrets_reporting(server_name: &str, url: &str) -> Vec<String> {
    let mut problems = Vec::new();
    // Taken for the reason `revoke_oauth_secrets` gives. Forgetting is
    // tidying, so a lock that cannot be taken is logged and the deletes go
    // ahead without it.
    let _lock = lock_oauth_secrets()
        .map_err(|e| {
            eprintln!(
                "warning: deleting the OAuth secrets of MCP server '{}' without the secrets lock: {}",
                server_name, e
            );
        })
        .ok();
    if let Ok(entries) = oauth_entries(server_name, url) {
        problems.extend(discard_secret_reporting(
            &entries.credentials,
            "the OAuth credentials",
            server_name,
        ));
        let token_problem =
            discard_secret_reporting(&entries.token, "the OAuth token", server_name);
        remember_discarded_token(&entries.token, token_problem.is_none());
        problems.extend(token_problem);
    }
    problems.extend(forget_legacy_oauth_secrets_reporting(server_name));
    problems
}

/// Delete the OAuth secrets an older version stored under a server's name
/// alone. Failures are logged.
pub fn forget_legacy_oauth_secrets(server_name: &str) {
    forget_legacy_oauth_secrets_reporting(server_name);
}

/// Like [`forget_legacy_oauth_secrets`], and return a description of each
/// secret the store would not delete.
pub fn forget_legacy_oauth_secrets_reporting(server_name: &str) -> Vec<String> {
    let legacy = legacy_oauth_entries(server_name);
    let mut problems = Vec::new();
    problems.extend(discard_secret_reporting(
        &legacy.credentials,
        "the old OAuth credentials",
        server_name,
    ));
    problems.extend(discard_secret_reporting(
        &legacy.token,
        "the old OAuth token",
        server_name,
    ));
    problems
}

/// Delete the OAuth secrets an older version stored under a server's name
/// alone, and fail unless the store confirms they are gone.
///
/// A revoke uses this. An old token left behind would be adopted again the
/// next time the token is asked for, and the server would be signed back in.
pub fn delete_legacy_oauth_secrets(server_name: &str) -> Result<(), String> {
    let legacy = legacy_oauth_entries(server_name);
    for (entry, what) in [(&legacy.credentials, "credentials"), (&legacy.token, "token")] {
        if let Some(problem) = remove_secret(entry).problem() {
            return Err(format!(
                "could not delete the old OAuth {} for '{}': {}",
                what, server_name, problem
            ));
        }
    }
    Ok(())
}

/// Move the OAuth secrets a server holds for `url` from `old_name` to
/// `new_name`, for a server that is being renamed.
///
/// Anything already stored for `new_name` at that URL is replaced or deleted,
/// so the renamed server never pairs its token with credentials left by
/// another. A failure is logged and the renamed server is signed out. The
/// rename itself does not depend on this.
pub fn move_oauth_secrets(old_name: &str, new_name: &str, url: &str) {
    let (Ok(old), Ok(new)) = (oauth_entries(old_name, url), oauth_entries(new_name, url)) else {
        return;
    };
    forget_legacy_oauth_secrets(new_name);

    let secrets = find_oauth_token(old_name, url, &old).and_then(|token| {
        let credentials = secret_store::load_secret_if_present(&old.credentials)?;
        Ok((token, credentials))
    });
    let (token, credentials) = match secrets {
        Ok(secrets) => secrets,
        Err(e) => {
            eprintln!(
                "warning: could not read the OAuth secrets of MCP server '{}', so '{}' is signed out: {}",
                old_name, new_name, e
            );
            discard_secret(&new.credentials, "a leftover OAuth secret", new_name);
            let gone = discard_secret(&new.token, "a leftover OAuth secret", new_name);
            remember_discarded_token(&new.token, gone);
            return;
        }
    };

    let started = begin_token_store(&new.token);
    let stored = write_moved_secrets(&new, new_name, credentials.as_deref(), token.as_deref());
    if let Err(e) = stored {
        eprintln!(
            "warning: could not store the OAuth secrets of MCP server '{}' under '{}', so it is signed out: {}",
            old_name, new_name, e
        );
        // Half a pair is not worth keeping.
        discard_secret(&new.credentials, "the OAuth credentials", new_name);
        let gone = discard_secret(&new.token, "the OAuth token", new_name);
        remember_discarded_token(&new.token, gone);
        return;
    }
    if let Some(token) = &token {
        // Through the store guard: a revoke of `new_name` that ran since
        // `started` wins, and nothing is cached for it.
        finish_token_store(&new.token, started, token);
    }

    forget_oauth_secrets(old_name, url);
}

/// Write the secrets moved from another name to `new`. A secret that is
/// `None` is deleted under `new` instead, so nothing left there pairs with
/// the moved ones.
///
/// The caller has called [`begin_token_store`] for `new.token`, and calls
/// [`finish_token_store`] once a token is written.
fn write_moved_secrets(
    new: &OAuthEntries,
    new_name: &str,
    credentials: Option<&str>,
    token: Option<&str>,
) -> Result<(), String> {
    [(&new.credentials, credentials), (&new.token, token)]
        .into_iter()
        .try_for_each(|(entry, secret)| match secret {
            Some(secret) => secret_store::store_secret(entry, secret),
            None => {
                let gone = discard_secret(entry, "a leftover OAuth secret", new_name);
                if entry == &new.token {
                    remember_discarded_token(entry, gone);
                }
                Ok(())
            }
        })
}

// ── Server config helpers ────────────────────────────────────────────────────

/// Read the config of a named MCP server from the Automatic registry.
fn read_server_config(server_name: &str) -> Result<Value, String> {
    let raw = crate::core::read_mcp_server_config(server_name)?;
    serde_json::from_str(&raw).map_err(|e| format!("invalid server config JSON: {}", e))
}

/// The `url` of a server config.
fn config_url(server_name: &str, config: &Value) -> Result<String, String> {
    config
        .get("url")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
        .ok_or_else(|| format!("server config '{}' has no 'url' field", server_name))
}

/// Fail unless an agent running in `folder` may use the stored server
/// `server_name`.
///
/// Any repository can commit an agent config that runs the proxy, so the
/// stub's arguments prove nothing. The check uses the working directory the
/// agent starts the proxy in. A plain copied config does not carry it. An
/// agent that reads a `cwd` field from its config (Codex, VS Code) lets a
/// config name another folder, so this check cannot stop a config that
/// names the absolute path of an accepted checkout.
///
/// A project server is served only to the registered checkout around
/// `folder`, and only when that checkout accepted its id's project servers.
/// Global servers are open to every folder. The scope is read from the raw
/// file, so a refusal comes before any secret is read, including the
/// encrypted env values. Every error refuses.
///
/// A server that an integration created for an account has a second check: see
/// [`ensure_account_may_be_used`].
///
/// Returns the scope it checked, so the caller can confirm the config it
/// reads next still carries it.
pub(crate) fn ensure_proxy_may_use(
    server_name: &str,
    folder: Option<&std::path::Path>,
) -> Result<Option<String>, String> {
    let scope = ensure_scope_allows(server_name, folder)?;
    ensure_account_may_be_used(server_name, folder)?;
    Ok(scope)
}

/// Fail when `server_name` was created for an integration's account and the
/// registered checkout around `folder` has not picked that account.
///
/// Sync leaves such a server out of the checkout's files. A repository can
/// still commit a config that runs the proxy, which only this check stops.
fn ensure_account_may_be_used(
    server_name: &str,
    folder: Option<&std::path::Path>,
) -> Result<(), String> {
    let refuse = |why: String| {
        format!("The proxy will not start for MCP server '{}': {}", server_name, why)
    };
    let created = crate::core::integrations::created_account(server_name)
        .map_err(|e| refuse(format!("its account could not be checked: {}", e)))?;
    let Some(account) = created else {
        return Ok(());
    };
    let folder = folder.ok_or_else(|| refuse("the agent's folder is not known.".into()))?;
    let summaries = crate::core::get_project_summaries()
        .map_err(|e| refuse(format!("the project registry could not be read: {}", e)))?;
    let Some(checkout) = crate::core::reading_checkout_of(Some(folder), &summaries) else {
        return Err(refuse(format!(
            "it holds an account, and '{}' is not in a project registered in Automatic. Add the project, then attach the integration to it.",
            folder.display()
        )));
    };
    // Without a key the checkout could only be found by name, which another
    // checkout may share.
    let picked = !checkout.local_key.is_empty()
        && crate::core::checkout_uses_account(&checkout.local_key, &account.integration, &account.id)
            .map_err(|e| refuse(format!("the project registry could not be read: {}", e)))?;
    if picked {
        return Ok(());
    }
    Err(refuse(format!(
        "project '{}' does not use this account. Attach the integration '{}' to the project in the Automatic app.",
        checkout.name, account.integration
    )))
}

/// The project scope half of [`ensure_proxy_may_use`].
fn ensure_scope_allows(
    server_name: &str,
    folder: Option<&std::path::Path>,
) -> Result<Option<String>, String> {
    let refuse = |why: String| {
        format!(
            "The proxy will not start for project MCP server '{}': {}",
            server_name, why
        )
    };
    let owner = match crate::core::read_mcp_server_scope(server_name) {
        Ok(None) => return Ok(None),
        Ok(Some(owner)) => owner,
        // The scope is unknown here, so the message does not call it a
        // project server.
        Err(e) => {
            return Err(format!(
                "The proxy will not start for MCP server '{}': it could not be checked: {}",
                server_name, e
            ))
        }
    };
    let folder = folder.ok_or_else(|| refuse("the agent's folder is not known.".into()))?;
    let summaries = crate::core::get_project_summaries()
        .map_err(|e| refuse(format!("the project registry could not be read: {}", e)))?;
    let Some(checkout) = crate::core::reading_checkout_of(Some(folder), &summaries) else {
        return Err(refuse(format!(
            "'{}' is not in a project registered in Automatic.",
            folder.display()
        )));
    };
    if checkout.id != owner {
        return Err(refuse(format!(
            "it belongs to another project, not '{}'. Make it available to all projects to \
             use it here.",
            checkout.name
        )));
    }
    // Without a key the checkout could only be found by name, which another
    // checkout may share, so it counts as not accepted.
    let accepted = if checkout.local_key.is_empty() {
        None
    } else {
        crate::core::checkout_accepted_mcp_scope_id(&checkout.local_key)
            .map_err(|e| refuse(format!("the project registry could not be read: {}", e)))?
    };
    if accepted.as_deref() == Some(owner.as_str()) {
        return Ok(Some(owner));
    }
    Err(refuse(format!(
        "project '{}' has not accepted its project MCP servers. Open it in the Automatic app \
         and accept them.",
        checkout.name
    )))
}

// ── Protocol version ─────────────────────────────────────────────────────────
//
// MCP says a client sends the protocol version the server agreed in
// `initialize`. Until the answer arrives, the version is the one the client
// asked for. The proxy keeps the version in shared state, as it keeps the
// session id, and sends MCP_PROTOCOL_VERSION while no version is known.

/// Sets the protocol version to the one an `initialize` request asks for.
///
/// Other requests leave the version alone, and so does an `initialize`
/// request without a string `params.protocolVersion`.
fn track_requested_protocol_version(protocol_version: &Mutex<Option<String>>, request: &Value) {
    if request.get("method").and_then(Value::as_str) != Some("initialize") {
        return;
    }
    if let Some(version) = request
        .pointer("/params/protocolVersion")
        .and_then(Value::as_str)
    {
        *protocol_version.lock().unwrap() = validated_protocol_version(version.to_string());
    }
}

/// Replaces the protocol version with the one a successful `initialize`
/// answer agreed.
///
/// Call this only for a successful answer. Other requests, and answers that
/// name no version, leave the version alone.
fn track_negotiated_protocol_version(
    protocol_version: &Mutex<Option<String>>,
    request: &Value,
    body: &str,
    content_type: &str,
) {
    if request.get("method").and_then(Value::as_str) != Some("initialize") {
        return;
    }
    if let Some(version) = negotiated_version_in(body, content_type) {
        *protocol_version.lock().unwrap() = validated_protocol_version(version);
    }
}

/// Checks that HTTP can carry `version` in a header.
///
/// Returns `None` for a version it cannot carry, and logs that once to
/// stderr, because stdout carries the JSON-RPC relay. Each stored version
/// passes through here once, so a bad value logs once. The send path then
/// falls back to MCP_PROTOCOL_VERSION without logging.
pub(crate) fn validated_protocol_version(version: String) -> Option<String> {
    match HeaderValue::from_str(&version) {
        Ok(_) => Some(version),
        Err(e) => {
            eprintln!(
                "mcp-proxy: ignoring protocol version {:?}, which is not a valid header value: {}",
                version, e
            );
            None
        }
    }
}

/// The protocol version an `initialize` answer carries.
///
/// Reads a JSON body, or the `data:` events of an SSE body. Returns `None`
/// when no message has a string `result.protocolVersion`.
pub(crate) fn negotiated_version_in(body: &str, content_type: &str) -> Option<String> {
    let messages = if content_type.contains("text/event-stream") {
        parse_sse_events(body)
    } else {
        vec![body.to_string()]
    };
    messages.iter().find_map(|message| {
        let value: Value = serde_json::from_str(message.trim()).ok()?;
        value
            .pointer("/result/protocolVersion")?
            .as_str()
            .map(str::to_string)
    })
}

/// The `mcp-protocol-version` header value for `version`.
///
/// `None` gives MCP_PROTOCOL_VERSION. So does a value HTTP cannot carry. A
/// stored version is already checked by [`validated_protocol_version`], so
/// this fallback only guards a value that was not checked.
pub(crate) fn protocol_version_header_value(version: Option<&str>) -> HeaderValue {
    version
        .and_then(|v| HeaderValue::from_str(v).ok())
        .unwrap_or_else(|| HeaderValue::from_static(MCP_PROTOCOL_VERSION))
}

// ── Request helper ───────────────────────────────────────────────────────────

/// Send a single JSON-RPC request to the remote MCP server and return the response.
async fn send_request(
    client: &reqwest::Client,
    url: &str,
    token: &str,
    session_id: &Arc<Mutex<Option<String>>>,
    protocol_version: &Arc<Mutex<Option<String>>>,
    body: &str,
) -> Result<reqwest::Response, Box<dyn std::error::Error>> {
    let mut headers = HeaderMap::new();
    headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
    headers.insert(
        ACCEPT,
        HeaderValue::from_static("application/json, text/event-stream"),
    );
    headers.insert(
        AUTHORIZATION,
        HeaderValue::from_str(&format!("Bearer {}", token))
            .map_err(|e| format!("invalid token: {}", e))?,
    );
    let version = protocol_version.lock().unwrap().clone();
    headers.insert(
        HeaderName::from_static(MCP_PROTOCOL_VERSION_HEADER),
        protocol_version_header_value(version.as_deref()),
    );

    if let Some(ref sid) = *session_id.lock().unwrap() {
        if let Ok(val) = HeaderValue::from_str(sid) {
            headers.insert(HeaderName::from_static(SESSION_HEADER), val);
        }
    }

    Ok(client
        .post(url)
        .headers(headers)
        .body(body.to_string())
        .send()
        .await?)
}

/// Write a successful response (JSON or SSE) to a writer.
fn write_response<W: io::Write>(
    response_body: &str,
    content_type: &str,
    out: &mut W,
) -> Result<(), Box<dyn std::error::Error>> {
    if content_type.contains("text/event-stream") {
        for event_data in parse_sse_events(response_body) {
            if !event_data.trim().is_empty() {
                writeln!(out, "{}", event_data)?;
            }
        }
    } else if !response_body.trim().is_empty() {
        writeln!(out, "{}", response_body.trim())?;
    }
    out.flush()?;
    Ok(())
}

/// Check whether an HTTP status code indicates an expired/revoked token
/// that should trigger a refresh attempt.
fn is_token_expired(status_code: u16) -> bool {
    status_code == 401 || status_code == 403
}

// ── Proxy entry point ────────────────────────────────────────────────────────

/// What the proxy says when a server has no OAuth token at its saved URL.
fn no_oauth_token_message(server_name: &str) -> String {
    format!(
        "No OAuth token found for '{}'. Authenticate first in the Automatic app.",
        server_name
    )
}

/// What the proxy says when the store could not be read for a server's
/// token. Signing in again would not help, so the message does not ask for
/// it. It carries the store's own error.
fn unreadable_oauth_token_message(server_name: &str, error: &str) -> String {
    format!(
        "Could not read the OAuth token for '{}' from the secret store: {}",
        server_name, error
    )
}

/// The token stored for `server_name` at `url`, or the message the proxy
/// ends with.
fn stored_token_or_error(server_name: &str, url: &str) -> Result<String, String> {
    match load_oauth_token_if_present(server_name, url) {
        Ok(Some(token)) => Ok(token),
        Ok(None) => Err(no_oauth_token_message(server_name)),
        Err(e) => Err(unreadable_oauth_token_message(server_name, &e)),
    }
}

/// Run the MCP proxy for `server_name`.
///
/// Reads JSON-RPC from stdin, relays to the remote server over HTTP with the
/// stored bearer token, and writes responses to stdout.  Runs until stdin is
/// closed or the remote connection fails.
///
/// When the remote server returns 401/403 (expired token), the proxy
/// automatically attempts a token refresh and retries the request once.
///
/// A project MCP server is refused, before its token is read, unless the
/// working directory is in a checkout that may use it. See
/// [`ensure_proxy_may_use`].
pub async fn run_proxy(server_name: &str) -> Result<(), Box<dyn std::error::Error>> {
    run_proxy_in(server_name, crate::core::detect_reading_folder().as_deref()).await
}

/// [`run_proxy`] for an agent running in `folder`.
pub(crate) async fn run_proxy_in(
    server_name: &str,
    folder: Option<&std::path::Path>,
) -> Result<(), Box<dyn std::error::Error>> {
    let checked = ensure_proxy_may_use(server_name, folder)?;
    let config = read_server_config(server_name)?;
    // The file is read twice. A save between the reads must not slip a
    // different scope past the check.
    if crate::core::config_scope(&config) != checked.as_deref() {
        return Err(format!(
            "MCP server '{}' changed while the proxy started. Start the agent again.",
            server_name
        )
        .into());
    }
    let url = config_url(server_name, &config)?;
    let mut token = stored_token_or_error(server_name, &url)?;

    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(120))
        .build()?;

    let session_id: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
    let protocol_version: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));

    let stdin = io::stdin();
    let stdout = io::stdout();

    for line in stdin.lock().lines() {
        let line = line?;
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }

        // Validate it's JSON before sending.
        let request: Value =
            serde_json::from_str(trimmed).map_err(|e| format!("invalid JSON on stdin: {}", e))?;
        track_requested_protocol_version(&protocol_version, &request);

        let mut response =
            send_request(&client, &url, &token, &session_id, &protocol_version, trimmed).await?;

        // On 401/403, attempt a silent token refresh and retry once.
        if is_token_expired(response.status().as_u16()) {
            if let Ok(new_token) = crate::oauth::refresh_token(server_name, &url).await {
                token = new_token;
                response =
                    send_request(&client, &url, &token, &session_id, &protocol_version, trimmed)
                        .await?;
            }
        }

        // Capture session ID from response headers.
        if let Some(sid) = response.headers().get(SESSION_HEADER) {
            if let Ok(s) = sid.to_str() {
                *session_id.lock().unwrap() = Some(s.to_string());
            }
        }

        let status = response.status();
        let content_type = response
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .to_string();

        if !status.is_success() {
            let body = response.text().await.unwrap_or_default();
            let error_msg = format!("HTTP {} from remote: {}", status.as_u16(), body);
            let id = serde_json::from_str::<Value>(trimmed)
                .ok()
                .and_then(|v| v.get("id").cloned())
                .unwrap_or(Value::Null);
            let error_response = serde_json::json!({
                "jsonrpc": "2.0",
                "id": id,
                "error": {
                    "code": -(status.as_u16() as i64),
                    "message": error_msg,
                }
            });
            let mut out = stdout.lock();
            writeln!(out, "{}", error_response)?;
            out.flush()?;
            continue;
        }

        let body = response.text().await?;
        track_negotiated_protocol_version(&protocol_version, &request, &body, &content_type);
        let mut out = stdout.lock();
        write_response(&body, &content_type, &mut out)?;
    }

    Ok(())
}

// ── SSE parsing ──────────────────────────────────────────────────────────────

/// Parse a raw SSE text body into individual `data:` payloads.
fn parse_sse_events(body: &str) -> Vec<String> {
    let mut events = Vec::new();
    let mut current_data = String::new();

    for line in body.lines() {
        if let Some(data) = line.strip_prefix("data: ") {
            if !current_data.is_empty() {
                current_data.push('\n');
            }
            current_data.push_str(data);
        } else if line.strip_prefix("data:").is_some() {
            // `data:` with no space — the rest of the line is the value
            let data = line.strip_prefix("data:").unwrap();
            if !current_data.is_empty() {
                current_data.push('\n');
            }
            current_data.push_str(data);
        } else if line.is_empty() {
            // Empty line = event boundary.
            if !current_data.is_empty() {
                events.push(current_data.clone());
                current_data.clear();
            }
        }
        // Ignore `event:`, `id:`, `retry:` lines — we only care about data.
    }

    // Flush any trailing data without a terminating blank line.
    if !current_data.is_empty() {
        events.push(current_data);
    }

    events
}

#[cfg(test)]
mod tests {
    use super::*;

    // Each test below uses server names no other test uses. The test secret
    // store and the token presence cache are shared by the whole test process.

    use crate::core::secret_store::{set_test_fault, TestFault};
    use crate::core::{save_mcp_server_config, with_test_home};

    const URL: &str = "https://mcp.example.com/mcp";
    const OTHER_URL: &str = "https://other.example/mcp";
    const CREDENTIALS: &str = r#"{"refresh_token":"refresh"}"#;

    #[test]
    fn oauth_entry_names_match_the_pinned_url_hash() {
        // The keychain entry names hold the OAuth secrets. A changed name
        // would orphan them.
        let entries = oauth_entries("github", URL).unwrap();
        assert_eq!(entries.token, "mcp_oauth_token_github/7a930d27a3f5c4643da88c179444484068237d328d99eae2f4cfe1939416d3cf");
        assert_eq!(entries.credentials, "mcp_oauth_creds_github/7a930d27a3f5c4643da88c179444484068237d328d99eae2f4cfe1939416d3cf");
    }

    fn entries(server: &str, url: &str) -> OAuthEntries {
        oauth_entries(server, url).expect("a url")
    }

    fn stored(entry: &str) -> Option<String> {
        secret_store::load_secret_if_present(entry).expect("read the test store")
    }

    /// Save an HTTP server at `url` in a home of its own, then run `test`.
    fn with_saved_server(server: &str, url: &str, test: impl FnOnce()) {
        let home = tempfile::tempdir().expect("tempdir");
        with_test_home(home.path().to_path_buf(), || {
            let config = serde_json::json!({ "type": "http", "url": url }).to_string();
            save_mcp_server_config(server, &config).expect("save");
            test();
        });
    }

    /// Leave an HTTP server at `url` in a home of its own as an older version
    /// would have, then run `test`. The file is written directly. A save
    /// through this version would first record that the server did not
    /// exist before.
    fn with_server_from_an_older_version(server: &str, url: &str, test: impl FnOnce()) {
        let home = tempfile::tempdir().expect("tempdir");
        with_test_home(home.path().to_path_buf(), || {
            leave_server_from_an_older_version(server, url);
            test();
        });
    }

    /// Write the server file of [`with_server_from_an_older_version`] in the
    /// current test home.
    fn leave_server_from_an_older_version(server: &str, url: &str) {
        let dir = crate::core::get_mcp_servers_dir().expect("dir");
        std::fs::create_dir_all(&dir).expect("create the registry");
        let config = serde_json::json!({ "type": "http", "url": url }).to_string();
        std::fs::write(dir.join(format!("{}.json", server)), config).expect("write");
    }

    #[test]
    fn oauth_token_presence_follows_store_and_delete() {
        let server = "proxy-test-presence-fixture";
        assert_eq!(has_oauth_token(server, URL), Ok(false));

        store_oauth_token(server, URL, "token").unwrap();
        assert_eq!(has_oauth_token(server, URL), Ok(true));
        assert_eq!(load_oauth_token(server, URL).unwrap(), "token");

        delete_oauth_token(server, URL).unwrap();
        assert_eq!(has_oauth_token(server, URL), Ok(false));
    }

    #[test]
    fn a_token_value_is_read_from_the_store_once() {
        let server = "proxy-test-value-cache-fixture";
        let entry = oauth_token_entry(server, URL);
        secret_store::store_secret(&entry, "token").unwrap();

        assert_eq!(load_oauth_token(server, URL).unwrap(), "token");
        // A store that now fails is not asked again.
        set_test_fault(&entry, Some(TestFault::Unreadable));
        let again = load_oauth_token_if_present(server, URL);
        set_test_fault(&entry, None);
        assert_eq!(again, Ok(Some("token".to_string())));
    }

    #[test]
    fn the_token_value_cache_follows_store_delete_and_refusal() {
        let server = "proxy-test-value-invalidation-fixture";
        let entry = oauth_token_entry(server, URL);

        store_oauth_token(server, URL, "first").unwrap();
        assert_eq!(load_oauth_token(server, URL).unwrap(), "first");

        // A refresh stores the new token, which replaces the cached one.
        store_oauth_token(server, URL, "second").unwrap();
        assert_eq!(load_oauth_token(server, URL).unwrap(), "second");

        // Another process changed the token. A refused check drops the
        // cached value, so the next read sees the store.
        secret_store::store_secret(&entry, "third").unwrap();
        assert_eq!(load_oauth_token(server, URL).unwrap(), "second");
        forget_cached_oauth_token_value(server, URL);
        assert_eq!(load_oauth_token(server, URL).unwrap(), "third");

        // A revoke deletes the token, and the cached value goes with it.
        delete_oauth_token(server, URL).unwrap();
        assert_eq!(load_oauth_token_if_present(server, URL), Ok(None));

        // So does a discard, as on delete or a URL change.
        store_oauth_token(server, URL, "fourth").unwrap();
        forget_oauth_secrets(server, URL);
        assert_eq!(load_oauth_token_if_present(server, URL), Ok(None));
    }

    #[test]
    fn a_read_that_races_a_revoke_does_not_put_the_token_back() {
        let server = "proxy-test-value-race-revoke-fixture";
        let entry = oauth_token_entry(server, URL);
        secret_store::store_secret(&entry, "old").unwrap();

        // A background read starts, and a revoke finishes before it returns.
        let started = token_generation(&entry);
        delete_oauth_token(server, URL).unwrap();
        assert!(!remember_read_if_current(&entry, started, Some(true), Some("old")));

        assert_eq!(has_oauth_token(server, URL), Ok(false));
        assert_eq!(load_oauth_token_if_present(server, URL), Ok(None));
    }

    #[test]
    fn a_store_bumps_the_generation_once_and_keeps_the_stored_value() {
        let server = "proxy-test-value-store-step-fixture";
        let entry = oauth_token_entry(server, URL);
        store_oauth_token(server, URL, "first").unwrap();

        let before = token_generation(&entry);
        store_oauth_token(server, URL, "second").unwrap();
        // One bump to drop the old value before the store, one for the
        // change that writes the new value with it.
        assert_eq!(token_generation(&entry), before + 2);
        assert_eq!(cached_token_value(&entry).as_deref(), Some("second"));

        // A revoke after the store leaves nothing to serve.
        delete_oauth_token(server, URL).unwrap();
        assert_eq!(cached_token_value(&entry), None);
        assert_eq!(load_oauth_token_if_present(server, URL), Ok(None));
    }

    #[test]
    fn a_revoke_between_the_store_write_and_the_cache_update_is_not_undone() {
        let server = "proxy-test-value-store-revoke-race-fixture";
        let entry = oauth_token_entry(server, URL);

        // The steps of `store_oauth_token`, with a whole revoke between the
        // store write and the cache update.
        let started = begin_token_store(&entry);
        secret_store::store_secret(&entry, "raced").unwrap();
        delete_oauth_token(server, URL).unwrap();
        finish_token_store(&entry, started, "raced");

        assert_eq!(cached_token_value(&entry), None);
        assert_ne!(
            token_presence_cache().lock().unwrap().get(&entry).copied(),
            Some(true)
        );
        assert_eq!(load_oauth_token_if_present(server, URL), Ok(None));
    }

    #[test]
    fn a_read_that_races_a_refresh_does_not_put_the_old_token_back() {
        let server = "proxy-test-value-race-refresh-fixture";
        let entry = oauth_token_entry(server, URL);
        secret_store::store_secret(&entry, "old").unwrap();

        let started = token_generation(&entry);
        store_oauth_token(server, URL, "new").unwrap();
        assert!(!remember_read_if_current(&entry, started, Some(true), Some("old")));

        assert_eq!(load_oauth_token(server, URL).unwrap(), "new");
    }

    #[test]
    fn a_refresh_token_is_found_in_the_stored_credentials() {
        let server = "proxy-test-refresh-token-fixture";
        assert!(!has_oauth_refresh_token(server, URL));
        let creds = serde_json::json!({
            "client_id": "c",
            "client_secret": null,
            "access_token": "a",
            "refresh_token": "r",
            "token_endpoint": "https://auth.example/token",
            "expires_in": null,
            "acquired_at": 0
        });
        store_oauth_credentials(server, URL, &creds.to_string()).unwrap();
        assert!(has_oauth_refresh_token(server, URL));

        let without = serde_json::json!({
            "client_id": "c",
            "access_token": "a",
            "token_endpoint": "https://auth.example/token",
            "acquired_at": 0
        });
        store_oauth_credentials(server, URL, &without.to_string()).unwrap();
        assert!(!has_oauth_refresh_token(server, URL));
        delete_oauth_credentials(server, URL).unwrap();
    }

    #[test]
    fn a_token_that_cannot_be_read_is_an_error_and_is_not_remembered() {
        let server = "presence-unreadable-fixture";
        // Stored straight into the store, so the presence cache has no answer
        // and the check has to read.
        let entry = oauth_token_entry(server, URL);
        secret_store::store_secret(&entry, "token").unwrap();

        set_test_fault(&entry, Some(TestFault::Unreadable));
        let present = has_oauth_token(server, URL);
        let token = load_oauth_token_if_present(server, URL);
        set_test_fault(&entry, None);

        let err = present.expect_err("the store cannot be read");
        assert!(err.contains(server), "the error names the server: {err}");
        assert!(token.is_err(), "a failed read is not a missing token");

        // A cached "no token" would last for the life of the process.
        assert_eq!(has_oauth_token(server, URL), Ok(true));
        assert_eq!(load_oauth_token_if_present(server, URL), Ok(Some("token".to_string())));
    }

    #[test]
    fn a_token_that_is_not_stored_loads_as_none() {
        let server = "presence-absent-fixture";
        let home = tempfile::tempdir().expect("tempdir");
        with_test_home(home.path().to_path_buf(), || {
            assert_eq!(load_oauth_token_if_present(server, URL), Ok(None));
            assert_eq!(load_oauth_token_if_present(server, ""), Ok(None));
        });
    }

    // ── A secret is found only for its server name and URL ───────────────────

    #[test]
    fn a_token_is_found_only_for_the_url_it_was_stored_for() {
        let server = "filing-test-url-fixture";
        store_oauth_token(server, URL, "token").unwrap();
        store_oauth_credentials(server, URL, CREDENTIALS).unwrap();

        assert_eq!(has_oauth_token(server, URL), Ok(true));
        assert_eq!(has_oauth_token(server, OTHER_URL), Ok(false));
        assert!(load_oauth_token(server, OTHER_URL).is_err());
        assert!(load_oauth_credentials(server, OTHER_URL).is_err());
        // Another path on the same host is another URL.
        assert_eq!(has_oauth_token(server, "https://mcp.example.com/sse"), Ok(false));
    }

    #[test]
    fn a_token_is_found_only_under_the_name_it_was_stored_for() {
        store_oauth_token("filing-test-name-fixture", URL, "token").unwrap();

        assert_eq!(has_oauth_token("filing-test-other-name-fixture", URL), Ok(false));
        assert!(load_oauth_token("filing-test-other-name-fixture", URL).is_err());
    }

    #[test]
    fn a_url_written_two_ways_has_one_entry() {
        let server = "filing-test-forms-fixture";
        store_oauth_token(server, URL, "token").unwrap();

        assert_eq!(
            load_oauth_token(server, " HTTPS://MCP.Example.com:443/mcp ").unwrap(),
            "token"
        );
    }

    #[test]
    fn a_server_with_no_url_has_no_secrets() {
        let server = "filing-test-no-url-fixture";

        assert!(store_oauth_token(server, "", "token").is_err());
        assert!(store_oauth_credentials(server, " ", CREDENTIALS).is_err());
        assert_eq!(has_oauth_token(server, ""), Ok(false));
        assert!(load_oauth_token(server, "").is_err());
    }

    #[test]
    fn an_entry_is_named_for_the_server_and_a_hash_of_the_url() {
        let entries = entries("amplitude-eu", URL);

        let hash = entries
            .token
            .strip_prefix("mcp_oauth_token_amplitude-eu/")
            .expect("token entry prefix");
        assert_eq!(hash.len(), 64);
        assert!(hash.chars().all(|c| c.is_ascii_hexdigit()));
        assert_eq!(entries.credentials, format!("mcp_oauth_creds_amplitude-eu/{}", hash));
        assert!(!entries.token.contains("mcp.example.com"));

        let legacy = legacy_oauth_entries("amplitude-eu");
        assert_eq!(legacy.token, "mcp_oauth_token_amplitude-eu");
        assert_eq!(legacy.credentials, "mcp_oauth_creds_amplitude-eu");
    }

    // ── Tidying ──────────────────────────────────────────────────────────────

    #[test]
    fn forget_removes_the_secrets_for_one_url_and_leaves_the_others() {
        let server = "forget-test-both-fixture";
        store_oauth_token(server, URL, "token").unwrap();
        store_oauth_credentials(server, URL, CREDENTIALS).unwrap();
        store_oauth_token(server, OTHER_URL, "other-token").unwrap();
        assert_eq!(has_oauth_token(server, URL), Ok(true));

        forget_oauth_secrets(server, URL);

        assert_eq!(stored(&entries(server, URL).token), None);
        assert_eq!(stored(&entries(server, URL).credentials), None);
        assert_eq!(has_oauth_token(server, URL), Ok(false));
        assert_eq!(load_oauth_token(server, OTHER_URL).unwrap(), "other-token");
    }

    #[test]
    fn forget_removes_secrets_an_older_version_stored() {
        let server = "forget-test-legacy-fixture";
        let legacy = legacy_oauth_entries(server);
        secret_store::store_secret(&legacy.token, "old-token").unwrap();
        secret_store::store_secret(&legacy.credentials, CREDENTIALS).unwrap();

        forget_oauth_secrets(server, URL);

        assert_eq!(stored(&legacy.token), None);
        assert_eq!(stored(&legacy.credentials), None);
    }

    #[test]
    fn forget_does_nothing_when_nothing_is_stored() {
        let server = "forget-test-empty-fixture";

        forget_oauth_secrets(server, URL);
        forget_legacy_oauth_secrets(server);

        assert_eq!(has_oauth_token(server, URL), Ok(false));
    }

    #[test]
    fn forget_carries_on_when_the_store_refuses_and_the_token_stays_with_its_url() {
        let server = "fault-test-forget-refused-fixture";
        store_oauth_token(server, URL, "token").unwrap();
        set_test_fault(&entries(server, URL).token, Some(TestFault::DeleteRefused));

        forget_oauth_secrets(server, URL);

        assert_eq!(stored(&entries(server, URL).token), Some("token".to_string()));
        assert!(load_oauth_token(server, OTHER_URL).is_err());
    }

    #[test]
    fn forget_carries_on_when_the_store_cannot_be_read() {
        let server = "fault-test-forget-unreadable-fixture";
        set_test_fault(&entries(server, URL).token, Some(TestFault::Unreadable));
        set_test_fault(&entries(server, URL).credentials, Some(TestFault::Unreadable));

        forget_oauth_secrets(server, URL);

        // The forget did not stop, and it did not leave "no token" behind
        // either. The token may still be stored, so the next check reads the
        // store and reports that it cannot.
        assert!(has_oauth_token(server, URL).is_err());
    }

    #[test]
    fn a_forget_the_store_confirms_is_remembered_as_no_token() {
        let server = "fault-test-forget-confirmed-fixture";
        store_oauth_token(server, URL, "token").unwrap();

        forget_oauth_secrets(server, URL);

        // The answer comes from the cache: a fault now makes no difference.
        set_test_fault(&entries(server, URL).token, Some(TestFault::Unreadable));
        let present = has_oauth_token(server, URL);
        set_test_fault(&entries(server, URL).token, None);
        assert_eq!(present, Ok(false));
    }

    #[test]
    fn a_rename_that_cannot_read_the_old_token_leaves_no_answer_for_the_new_name() {
        let old = "fault-test-rename-unreadable-old-fixture";
        let new = "fault-test-rename-unreadable-new-fixture";
        let home = tempfile::tempdir().expect("tempdir");
        with_test_home(home.path().to_path_buf(), || {
            store_oauth_token(old, URL, "token").unwrap();
            set_test_fault(&entries(old, URL).token, Some(TestFault::Unreadable));
            set_test_fault(&entries(new, URL).token, Some(TestFault::Unreadable));

            move_oauth_secrets(old, new, URL);

            // Nothing could be read or deleted, so nothing is known about
            // the new name. A remembered "no token" would make sync write
            // the server's URL over its proxy stub.
            let present = has_oauth_token(new, URL);
            set_test_fault(&entries(old, URL).token, None);
            set_test_fault(&entries(new, URL).token, None);
            assert!(present.is_err());
        });
    }

    #[test]
    fn a_url_record_that_cannot_be_read_leaves_old_secrets_unused_and_does_not_stop_the_check() {
        let server = "legacy-test-broken-record-fixture";
        with_server_from_an_older_version(server, URL, || {
            secret_store::store_secret(&legacy_oauth_entries(server).token, "old-token").unwrap();
            let home = crate::core::get_automatic_dir().expect("automatic dir");
            std::fs::create_dir_all(&home).expect("create the data dir");
            std::fs::write(home.join("mcp_oauth_legacy_urls.json"), "{ not json").expect("write");

            assert_eq!(has_oauth_token(server, URL), Ok(false));
            assert_eq!(load_oauth_token_if_present(server, URL), Ok(None));
            assert_eq!(
                stored(&legacy_oauth_entries(server).token),
                Some("old-token".to_string()),
                "the old token is left where it was"
            );

            // "No token" was this look's answer only. With the record
            // readable again the old token is adopted, in the same process.
            std::fs::remove_file(home.join("mcp_oauth_legacy_urls.json")).expect("remove");
            assert_eq!(has_oauth_token(server, URL), Ok(true));
        });
    }

    #[test]
    fn a_revoke_does_not_report_success_when_the_store_cannot_be_read() {
        let server = "fault-test-revoke-fixture";
        set_test_fault(&entries(server, URL).credentials, Some(TestFault::Unreadable));

        let err = delete_oauth_credentials(server, URL).expect_err("must not guess");

        assert!(err.contains("could not be read"), "unexpected error: {err}");
    }

    #[test]
    fn a_revoke_fails_when_the_store_still_holds_the_credentials() {
        let server = "fault-test-revoke-refused-fixture";
        store_oauth_credentials(server, URL, CREDENTIALS).unwrap();
        set_test_fault(&entries(server, URL).credentials, Some(TestFault::DeleteRefused));

        let err = delete_oauth_credentials(server, URL).expect_err("still stored");

        assert!(err.contains("still holds"), "unexpected error: {err}");
    }

    // ── Moving on a rename ───────────────────────────────────────────────────

    #[test]
    fn move_carries_both_secrets_to_the_new_name() {
        let (old, new) = ("move-test-both-old-fixture", "move-test-both-new-fixture");
        store_oauth_token(old, URL, "token").unwrap();
        store_oauth_credentials(old, URL, CREDENTIALS).unwrap();
        // Prime the cache with the answers a sync would have recorded.
        assert_eq!(has_oauth_token(old, URL), Ok(true));
        assert_eq!(has_oauth_token(new, URL), Ok(false));

        move_oauth_secrets(old, new, URL);

        assert_eq!(load_oauth_token(new, URL).unwrap(), "token");
        assert_eq!(load_oauth_credentials(new, URL).unwrap(), CREDENTIALS);
        assert_eq!(stored(&entries(old, URL).token), None);
        assert_eq!(stored(&entries(old, URL).credentials), None);
        assert_eq!(has_oauth_token(new, URL), Ok(true));
        assert_eq!(has_oauth_token(old, URL), Ok(false));
    }

    #[test]
    fn a_revoke_of_the_new_name_during_a_move_is_not_undone() {
        let new = "move-test-revoke-race-new-fixture";
        let new_entries = entries(new, URL);

        // The steps of `move_oauth_secrets` after the old secrets are read,
        // with a whole revoke of the new name between the store write and
        // the cache update.
        let started = begin_token_store(&new_entries.token);
        write_moved_secrets(&new_entries, new, Some(CREDENTIALS), Some("token")).unwrap();
        delete_oauth_token(new, URL).unwrap();
        finish_token_store(&new_entries.token, started, "token");

        assert_eq!(cached_token_value(&new_entries.token), None);
        assert_ne!(
            token_presence_cache().lock().unwrap().get(&new_entries.token).copied(),
            Some(true)
        );
        assert_eq!(load_oauth_token_if_present(new, URL), Ok(None));
        assert_eq!(has_oauth_token(new, URL), Ok(false));
    }

    #[test]
    fn move_with_no_secrets_leaves_none_under_either_name() {
        let (old, new) = ("move-test-empty-old-fixture", "move-test-empty-new-fixture");
        // Secrets left under the new name by a server that no longer exists.
        store_oauth_token(new, URL, "stale-token").unwrap();
        store_oauth_credentials(new, URL, r#"{"refresh_token":"stale"}"#).unwrap();
        secret_store::store_secret(&legacy_oauth_entries(new).token, "older-token").unwrap();
        assert_eq!(has_oauth_token(new, URL), Ok(true));

        move_oauth_secrets(old, new, URL);

        assert_eq!(stored(&entries(new, URL).token), None);
        assert_eq!(stored(&entries(new, URL).credentials), None);
        assert_eq!(stored(&legacy_oauth_entries(new).token), None);
        assert_eq!(has_oauth_token(new, URL), Ok(false));
        assert_eq!(has_oauth_token(old, URL), Ok(false));
    }

    #[test]
    fn move_of_a_token_alone_deletes_credentials_left_under_the_new_name() {
        let (old, new) = ("move-test-token-old-fixture", "move-test-token-new-fixture");
        store_oauth_token(old, URL, "token").unwrap();
        store_oauth_credentials(new, URL, r#"{"refresh_token":"stale"}"#).unwrap();

        move_oauth_secrets(old, new, URL);

        assert_eq!(load_oauth_token(new, URL).unwrap(), "token");
        assert_eq!(stored(&entries(new, URL).credentials), None);
        assert_eq!(stored(&entries(old, URL).token), None);
    }

    #[test]
    fn a_move_that_cannot_read_the_old_secrets_leaves_the_new_name_signed_out() {
        let (old, new) = ("fault-test-move-unreadable-old-fixture", "fault-test-move-unreadable-new-fixture");
        // Left under the new name by a server that no longer exists.
        store_oauth_token(new, URL, "stale-token").unwrap();
        store_oauth_credentials(new, URL, r#"{"refresh_token":"stale"}"#).unwrap();
        set_test_fault(&entries(old, URL).token, Some(TestFault::Unreadable));

        move_oauth_secrets(old, new, URL);

        assert_eq!(stored(&entries(new, URL).token), None);
        assert_eq!(stored(&entries(new, URL).credentials), None);
        assert_eq!(has_oauth_token(new, URL), Ok(false));
    }

    #[test]
    fn a_move_that_cannot_store_both_secrets_leaves_none_under_the_new_name() {
        let (old, new) = ("fault-test-move-store-old-fixture", "fault-test-move-store-new-fixture");
        store_oauth_token(old, URL, "token").unwrap();
        store_oauth_credentials(old, URL, CREDENTIALS).unwrap();
        // The credentials are stored first, then the token store fails.
        set_test_fault(&entries(new, URL).token, Some(TestFault::Unreadable));

        move_oauth_secrets(old, new, URL);

        assert_eq!(stored(&entries(new, URL).credentials), None);
        assert_eq!(load_oauth_token(old, URL).unwrap(), "token");
        assert_eq!(load_oauth_credentials(old, URL).unwrap(), CREDENTIALS);
    }

    // ── Secrets an older version stored under the name alone ─────────────────

    fn seed_legacy_secrets(server: &str) -> OAuthEntries {
        let legacy = legacy_oauth_entries(server);
        secret_store::store_secret(&legacy.token, "old-token").unwrap();
        secret_store::store_secret(&legacy.credentials, CREDENTIALS).unwrap();
        legacy
    }

    type AdoptionPause = Box<dyn FnOnce() + Send>;

    /// Pauses to run once, by server name, between an adoption's read of the
    /// old token and its write of the new one.
    fn adoption_pauses() -> &'static Mutex<HashMap<String, AdoptionPause>> {
        static PAUSES: OnceLock<Mutex<HashMap<String, AdoptionPause>>> = OnceLock::new();
        PAUSES.get_or_init(Default::default)
    }

    /// Run the pause a test set for `server_name`, if any. The pause is taken
    /// out of the map first, so the map is not locked while it runs.
    pub(super) fn pause_adoption_if_asked(server_name: &str) {
        let pause = adoption_pauses()
            .lock()
            .expect("adoption pauses")
            .remove(server_name);
        if let Some(pause) = pause {
            pause();
        }
    }

    #[test]
    fn a_revoke_during_an_adoption_leaves_no_token_behind() {
        use std::sync::mpsc;
        use std::thread;
        use std::time::Duration;

        let server = "legacy-test-adopt-revoke-lock-fixture";
        // Each thread installs this home. The test home is per thread.
        let home_dir = tempfile::tempdir().expect("tempdir");
        let home = home_dir.path().to_path_buf();
        with_test_home(home.clone(), || {
            leave_server_from_an_older_version(server, URL);
            let legacy = seed_legacy_secrets(server);

            let (read_tx, read_rx) = mpsc::channel::<()>();
            let (resume_tx, resume_rx) = mpsc::channel::<()>();
            adoption_pauses().lock().expect("adoption pauses").insert(
                server.to_string(),
                Box::new(move || {
                    read_tx.send(()).expect("tell the test the old token was read");
                    resume_rx.recv().expect("wait for the test");
                }),
            );

            let adopter = thread::spawn({
                let home = home.clone();
                move || with_test_home(home, || load_oauth_token_if_present(server, URL))
            });
            read_rx
                .recv_timeout(Duration::from_secs(10))
                .expect("the adoption read the old token");

            let revoker =
                thread::spawn(move || with_test_home(home, || revoke_oauth_secrets(server, URL)));
            // Without the lock, the revoke runs to the end in this time,
            // before the adoption writes the new entries.
            thread::sleep(Duration::from_millis(300));
            resume_tx.send(()).expect("let the adoption go on");

            let adopted = adopter.join().expect("the adoption thread");
            let revoked = revoker.join().expect("the revoke thread");
            assert_eq!(adopted, Ok(Some("old-token".to_string())));
            assert_eq!(revoked, Ok(()), "the revoke found the adopted token");
            let new = entries(server, URL);
            assert_eq!(stored(&new.token), None, "the token is not written back");
            assert_eq!(stored(&new.credentials), None);
            assert_eq!(stored(&legacy.token), None);
            assert_eq!(stored(&legacy.credentials), None);
        });
    }

    #[test]
    fn an_adoption_waiting_on_another_finds_the_token_it_adopted() {
        let server = "legacy-test-adopted-while-waiting-fixture";
        with_server_from_an_older_version(server, URL, || {
            let new = entries(server, URL);
            // As another process leaves it: the old entries gone, the token
            // under the new one.
            secret_store::store_secret(&new.token, "old-token").unwrap();

            assert_eq!(adopt_legacy_secrets(server, &new), Ok(Some("old-token".to_string())));
        });
    }

    #[test]
    fn the_oauth_secrets_lock_refuses_a_nested_hold() {
        let home = tempfile::tempdir().expect("tempdir");
        with_test_home(home.path().to_path_buf(), || {
            let held = lock_oauth_secrets().expect("first hold");
            assert!(lock_oauth_secrets().is_err(), "a nested hold would deadlock");
            drop(held);
            lock_oauth_secrets().expect("free again once released");
        });
    }

    #[test]
    fn an_older_token_is_adopted_for_the_url_the_server_had() {
        let server = "legacy-test-adopt-fixture";
        with_server_from_an_older_version(server, URL, || {
            let legacy = seed_legacy_secrets(server);

            assert_eq!(has_oauth_token(server, URL), Ok(true));

            assert_eq!(load_oauth_token(server, URL).unwrap(), "old-token");
            assert_eq!(stored(&entries(server, URL).token), Some("old-token".to_string()));
            assert_eq!(load_oauth_credentials(server, URL).unwrap(), CREDENTIALS);
            assert_eq!(stored(&legacy.token), None);
            assert_eq!(stored(&legacy.credentials), None);
        });
    }

    #[test]
    fn a_revoke_during_an_adoption_is_not_undone_by_the_cache() {
        let server = "legacy-test-adopt-revoke-race-fixture";
        with_server_from_an_older_version(server, URL, || {
            seed_legacy_secrets(server);
            let entries = entries(server, URL);

            // The steps of `oauth_token_presence`, with a whole revoke between
            // the adoption's store write and the cache update.
            let generation = token_generation(&entries.token);
            let lookup = look_for_oauth_token(server, URL, &entries).unwrap();
            assert_eq!(lookup.token.as_deref(), Some("old-token"));
            delete_oauth_token(server, URL).unwrap();
            assert!(!remember_read_if_current(
                &entries.token,
                generation,
                Some(true),
                lookup.token.as_deref(),
            ));

            assert_eq!(cached_token_value(&entries.token), None);
            assert_eq!(has_oauth_token(server, URL), Ok(false));
        });
    }

    #[test]
    fn an_older_token_is_not_adopted_for_another_url() {
        let server = "legacy-test-other-url-fixture";
        with_server_from_an_older_version(server, URL, || {
            let legacy = seed_legacy_secrets(server);

            assert_eq!(has_oauth_token(server, OTHER_URL), Ok(false));
            assert!(load_oauth_token(server, OTHER_URL).is_err());

            assert_eq!(stored(&legacy.token), Some("old-token".to_string()));
            assert_eq!(stored(&entries(server, OTHER_URL).token), None);
        });
    }

    #[test]
    fn an_older_token_does_not_follow_its_server_to_a_new_url() {
        let server = "legacy-test-url-change-fixture";
        with_server_from_an_older_version(server, URL, || {
            let legacy = seed_legacy_secrets(server);
            // The save cannot delete the old token, so it is still there.
            set_test_fault(&legacy.token, Some(TestFault::DeleteRefused));

            let config = serde_json::json!({ "type": "http", "url": OTHER_URL }).to_string();
            save_mcp_server_config(server, &config).expect("save the new url");

            assert_eq!(stored(&legacy.token), Some("old-token".to_string()));
            assert!(load_oauth_token(server, OTHER_URL).is_err());
            assert_eq!(stored(&entries(server, OTHER_URL).token), None);
        });
    }

    #[test]
    fn an_older_token_does_not_follow_a_save_under_another_case_of_the_name() {
        let server = "legacy-test-case-fixture";
        with_server_from_an_older_version(server, URL, || {
            let legacy = seed_legacy_secrets(server);
            // Where the filesystem ignores case, this writes the server's own
            // file, and tidies under a name its old token is not filed as.
            let config = serde_json::json!({ "type": "http", "url": OTHER_URL }).to_string();
            save_mcp_server_config(&server.to_uppercase(), &config).expect("save");

            assert!(load_oauth_token(server, OTHER_URL).is_err());
            assert!(load_oauth_token(&server.to_uppercase(), OTHER_URL).is_err());
            assert_eq!(stored(&legacy.token), Some("old-token".to_string()));
        });
    }

    #[test]
    fn a_server_created_by_this_version_does_not_adopt_an_older_token() {
        let server = "legacy-test-new-server-fixture";
        with_saved_server(server, URL, || {
            // Left under the name by a server deleted long ago.
            let legacy = legacy_oauth_entries(server);
            secret_store::store_secret(&legacy.token, "old-token").unwrap();

            assert!(load_oauth_token(server, URL).is_err());

            assert_eq!(stored(&legacy.token), Some("old-token".to_string()));
        });
    }

    #[test]
    fn an_older_token_is_not_adopted_for_a_server_that_is_not_stored() {
        let server = "legacy-test-unsaved-fixture";
        let home = tempfile::tempdir().expect("tempdir");
        with_test_home(home.path().to_path_buf(), || {
            let legacy = seed_legacy_secrets(server);

            assert!(load_oauth_token(server, URL).is_err());

            assert_eq!(stored(&legacy.token), Some("old-token".to_string()));
        });
    }

    #[test]
    fn an_older_token_that_cannot_be_deleted_is_not_adopted() {
        let server = "legacy-test-refused-fixture";
        with_server_from_an_older_version(server, URL, || {
            let legacy = seed_legacy_secrets(server);
            set_test_fault(&legacy.token, Some(TestFault::DeleteRefused));

            // The token is stored and was not used. That is an error, and
            // not "no token": sync would write the server's URL over its
            // proxy stub on that answer.
            let err = has_oauth_token(server, URL).expect_err("the old token is still stored");
            assert!(err.contains("could not be deleted"), "unexpected error: {err}");
            assert!(load_oauth_token(server, URL).is_err());
            assert_eq!(stored(&entries(server, URL).token), None);

            // Nothing was remembered, so the adoption works once the store
            // lets the old token go.
            set_test_fault(&legacy.token, None);
            assert_eq!(has_oauth_token(server, URL), Ok(true));
        });
    }

    #[test]
    fn older_credentials_that_cannot_be_read_stop_the_adoption_and_are_kept() {
        let server = "legacy-test-unreadable-creds-fixture";
        with_server_from_an_older_version(server, URL, || {
            let legacy = seed_legacy_secrets(server);
            set_test_fault(&legacy.credentials, Some(TestFault::Unreadable));

            let err = has_oauth_token(server, URL).expect_err("the credentials cannot be read");
            set_test_fault(&legacy.credentials, None);

            assert!(err.contains("could not be read"), "unexpected error: {err}");
            assert_eq!(stored(&entries(server, URL).token), None, "nothing was adopted");
            assert_eq!(stored(&legacy.token), Some("old-token".to_string()));
            assert!(stored(&legacy.credentials).is_some(), "the credentials were not deleted");

            // With the store readable again the token and its credentials
            // move together.
            assert_eq!(has_oauth_token(server, URL), Ok(true));
            assert!(stored(&entries(server, URL).credentials).is_some());
        });
    }

    #[test]
    fn a_background_check_does_not_read_a_store_that_just_failed() {
        let server = "presence-background-fixture";
        let entry = oauth_token_entry(server, URL);
        secret_store::store_secret(&entry, "token").unwrap();
        set_test_fault(&entry, Some(TestFault::Unreadable));
        assert!(has_oauth_token(server, URL).is_err());
        set_test_fault(&entry, None);

        // The store would answer now. The background check does not ask it,
        // so a locked keychain is not prompted for on every drift check.
        assert!(oauth_token_presence(server, URL, StoreRead::Background).is_err());

        // A check the user asked for reads, and its answer is then used by
        // background checks too.
        assert_eq!(has_oauth_token(server, URL), Ok(true));
        assert_eq!(oauth_token_presence(server, URL, StoreRead::Background), Ok(true));
    }

    #[test]
    fn an_adoption_that_cannot_delete_the_old_token_leaves_nothing_behind() {
        let server = "legacy-test-undo-fixture";
        with_server_from_an_older_version(server, URL, || {
            let legacy = seed_legacy_secrets(server);
            set_test_fault(&legacy.token, Some(TestFault::DeleteRefused));

            assert!(load_oauth_token(server, URL).is_err());

            assert_eq!(stored(&entries(server, URL).token), None);
            assert_eq!(stored(&entries(server, URL).credentials), None);
            assert_eq!(stored(&legacy.token), Some("old-token".to_string()));
        });
    }

    #[test]
    fn the_strict_delete_of_older_secrets_fails_while_one_is_still_stored() {
        let server = "legacy-test-strict-fixture";
        let legacy = seed_legacy_secrets(server);
        set_test_fault(&legacy.token, Some(TestFault::DeleteRefused));

        let err = delete_legacy_oauth_secrets(server).expect_err("still stored");

        assert!(err.contains("old OAuth token"), "unexpected error: {err}");
        set_test_fault(&legacy.token, None);
        delete_legacy_oauth_secrets(server).expect("now it can be deleted");
        assert_eq!(stored(&legacy.token), None);
        delete_legacy_oauth_secrets(server).expect("nothing stored is success");
    }

    // ── The proxy asks for the token filed under the saved URL ───────────────

    #[test]
    fn the_proxy_reports_a_store_that_cannot_be_read_and_does_not_ask_for_sign_in() {
        let server = "run-proxy-unreadable-fixture";
        let home = tempfile::tempdir().expect("tempdir");
        with_test_home(home.path().to_path_buf(), || {
            let entry = leave_signed_in_server(server, URL);
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("runtime");

            set_test_fault(&entry, Some(TestFault::Unreadable));
            let result = runtime.block_on(run_proxy(server));
            set_test_fault(&entry, None);

            let err = result.expect_err("the token cannot be read").to_string();
            assert!(err.contains("Could not read the OAuth token"), "unexpected error: {err}");
            assert!(err.contains("test fault"), "the store's own error is kept: {err}");
            assert!(!err.contains("Authenticate first"), "unexpected error: {err}");
        });
    }

    #[test]
    fn the_proxy_does_not_start_for_a_server_whose_token_is_filed_under_another_url() {
        let server = "run-proxy-other-url-fixture";
        with_saved_server(server, URL, || {
            store_oauth_token(server, OTHER_URL, "token").unwrap();
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("runtime");

            let err = runtime
                .block_on(run_proxy(server))
                .expect_err("no token for the saved url")
                .to_string();

            assert!(err.contains("No OAuth token found"), "unexpected error: {err}");
        });
    }

    #[test]
    fn older_credentials_are_not_adopted_without_a_token() {
        let server = "legacy-test-creds-only-fixture";
        with_server_from_an_older_version(server, URL, || {
            let legacy = legacy_oauth_entries(server);
            secret_store::store_secret(&legacy.credentials, CREDENTIALS).unwrap();

            assert_eq!(has_oauth_token(server, URL), Ok(false));
            assert!(load_oauth_credentials(server, URL).is_err());
            assert_eq!(stored(&entries(server, URL).credentials), None);
        });
    }

    #[test]
    fn a_rename_carries_an_older_token_to_the_new_name() {
        let (old, new) = ("legacy-test-move-old-fixture", "legacy-test-move-new-fixture");
        with_server_from_an_older_version(old, URL, || {
            let legacy = seed_legacy_secrets(old);

            move_oauth_secrets(old, new, URL);

            assert_eq!(load_oauth_token(new, URL).unwrap(), "old-token");
            assert_eq!(load_oauth_credentials(new, URL).unwrap(), CREDENTIALS);
            assert_eq!(stored(&legacy.token), None);
            assert_eq!(stored(&entries(old, URL).token), None);
        });
    }

    #[test]
    fn test_parse_sse_events_basic() {
        let body = "data: {\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{}}\n\n";
        let events = parse_sse_events(body);
        assert_eq!(events.len(), 1);
        assert!(events[0].contains("jsonrpc"));
    }

    #[test]
    fn test_parse_sse_events_multiple() {
        let body = "data: {\"a\":1}\n\ndata: {\"b\":2}\n\n";
        let events = parse_sse_events(body);
        assert_eq!(events.len(), 2);
    }

    #[test]
    fn test_parse_sse_events_multiline_data() {
        let body = "data: line1\ndata: line2\n\n";
        let events = parse_sse_events(body);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0], "line1\nline2");
    }

    #[test]
    fn test_parse_sse_events_with_event_and_id() {
        let body = "event: message\nid: 42\ndata: {\"hello\":true}\n\n";
        let events = parse_sse_events(body);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0], "{\"hello\":true}");
    }

    #[test]
    fn test_is_token_expired_401() {
        assert!(is_token_expired(401));
    }

    #[test]
    fn test_is_token_expired_403() {
        assert!(is_token_expired(403));
    }

    #[test]
    fn test_is_token_expired_200_not_expired() {
        assert!(!is_token_expired(200));
    }

    #[test]
    fn test_is_token_expired_500_not_expired() {
        assert!(!is_token_expired(500));
    }

    #[test]
    fn test_write_response_json() {
        let mut buf = Vec::new();
        write_response(
            "{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{}}",
            "application/json",
            &mut buf,
        )
        .unwrap();
        let output = String::from_utf8(buf).unwrap();
        assert_eq!(
            output.trim(),
            "{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{}}"
        );
    }

    #[test]
    fn test_write_response_json_trims_whitespace() {
        let mut buf = Vec::new();
        write_response("  {\"a\":1}  \n", "application/json", &mut buf).unwrap();
        let output = String::from_utf8(buf).unwrap();
        assert_eq!(output.trim(), "{\"a\":1}");
    }

    #[test]
    fn test_write_response_empty_body_writes_nothing() {
        let mut buf = Vec::new();
        write_response("   ", "application/json", &mut buf).unwrap();
        assert!(buf.is_empty());
    }

    #[test]
    fn test_write_response_sse() {
        let mut buf = Vec::new();
        let sse_body = "data: {\"a\":1}\n\ndata: {\"b\":2}\n\n";
        write_response(sse_body, "text/event-stream", &mut buf).unwrap();
        let output = String::from_utf8(buf).unwrap();
        let lines: Vec<&str> = output.lines().collect();
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0], "{\"a\":1}");
        assert_eq!(lines[1], "{\"b\":2}");
    }

    #[test]
    fn test_write_response_sse_skips_empty_events() {
        let mut buf = Vec::new();
        let sse_body = "data: {\"a\":1}\n\ndata:   \n\ndata: {\"b\":2}\n\n";
        write_response(sse_body, "text/event-stream", &mut buf).unwrap();
        let output = String::from_utf8(buf).unwrap();
        let lines: Vec<&str> = output.lines().collect();
        assert_eq!(lines.len(), 2);
    }

    // ── Protocol version ──

    #[test]
    fn requested_version_is_tracked_only_for_initialize() {
        let slot: Mutex<Option<String>> = Mutex::new(None);
        let ping: Value = serde_json::from_str(
            r#"{"jsonrpc":"2.0","id":3,"method":"ping","params":{"protocolVersion":"2025-03-26"}}"#,
        )
        .unwrap();
        track_requested_protocol_version(&slot, &ping);
        assert!(slot.lock().unwrap().is_none());

        let initialize: Value = serde_json::from_str(
            r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-03-26"}}"#,
        )
        .unwrap();
        track_requested_protocol_version(&slot, &initialize);
        assert_eq!(slot.lock().unwrap().as_deref(), Some("2025-03-26"));
    }

    #[test]
    fn negotiated_version_is_read_from_json_and_sse_answers() {
        let json = r#"{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":"2025-03-26"}}"#;
        assert_eq!(
            negotiated_version_in(json, "application/json").as_deref(),
            Some("2025-03-26")
        );

        let sse = format!("event: message\ndata: {}\n\n", json);
        assert_eq!(
            negotiated_version_in(&sse, "text/event-stream; charset=utf-8").as_deref(),
            Some("2025-03-26")
        );

        let no_version = r#"{"jsonrpc":"2.0","id":1,"result":{}}"#;
        assert_eq!(negotiated_version_in(no_version, "application/json"), None);
    }

    #[test]
    fn protocol_version_header_falls_back_to_the_constant_when_unusable() {
        assert_eq!(protocol_version_header_value(Some("2025-03-26")), "2025-03-26");
        assert_eq!(protocol_version_header_value(None), MCP_PROTOCOL_VERSION);
        // A newline is not allowed in a header value, so HTTP cannot carry it.
        assert_eq!(
            protocol_version_header_value(Some("2025-03-26\nX: y")),
            MCP_PROTOCOL_VERSION
        );
    }

    #[test]
    fn an_unusable_negotiated_version_is_not_kept() {
        let slot: Mutex<Option<String>> = Mutex::new(Some("2025-11-25".to_string()));
        let initialize: Value = serde_json::from_str(
            r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25"}}"#,
        )
        .unwrap();
        // The JSON escape makes the agreed version contain a newline.
        let answer = r#"{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":"2025-03-26\nX: y"}}"#;
        track_negotiated_protocol_version(&slot, &initialize, answer, "application/json");
        assert!(slot.lock().unwrap().is_none());
        let sent = protocol_version_header_value(slot.lock().unwrap().as_deref());
        assert_eq!(sent, MCP_PROTOCOL_VERSION);
    }

    /// The `mcp-protocol-version` value of a raw HTTP request, if it has one.
    fn sent_protocol_version(request: &str) -> Option<String> {
        request.lines().find_map(|line| {
            let (name, value) = line.split_once(':')?;
            name.trim()
                .eq_ignore_ascii_case(MCP_PROTOCOL_VERSION_HEADER)
                .then(|| value.trim().to_string())
        })
    }

    /// Read one HTTP request: its headers, then a body of `Content-Length` bytes.
    fn read_http_request(stream: &mut std::net::TcpStream) -> String {
        use std::io::Read;
        let mut buf = Vec::new();
        let mut chunk = [0u8; 4096];
        loop {
            let n = stream.read(&mut chunk).unwrap();
            if n == 0 {
                break;
            }
            buf.extend_from_slice(&chunk[..n]);
            if let Some(end) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                let head = String::from_utf8_lossy(&buf[..end]).to_string();
                let length = head
                    .lines()
                    .find_map(|line| {
                        let (name, value) = line.split_once(':')?;
                        name.trim()
                            .eq_ignore_ascii_case("content-length")
                            .then(|| value.trim().parse::<usize>().ok())?
                    })
                    .unwrap_or(0);
                if buf.len() >= end + 4 + length {
                    break;
                }
            }
        }
        String::from_utf8_lossy(&buf).to_string()
    }

    /// Answer one connection per entry of `responses`, in order, on a thread.
    /// Returns the URL and a channel that receives the raw text of every
    /// request once all of them are answered.
    fn serve_in_order(
        responses: Vec<String>,
    ) -> (String, std::sync::mpsc::Receiver<Vec<String>>) {
        use std::io::Write;
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let (sender, receiver) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let mut requests = Vec::new();
            for response in responses {
                let (mut stream, _) = listener.accept().unwrap();
                requests.push(read_http_request(&mut stream));
                stream.write_all(response.as_bytes()).unwrap();
            }
            let _ = sender.send(requests);
        });
        (format!("http://{}/mcp", addr), receiver)
    }

    /// A 202 answer with no body, as a notification gets.
    fn http_accepted() -> String {
        "HTTP/1.1 202 Accepted\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_string()
    }

    /// A 200 answer with a JSON `body`.
    fn http_json(body: &str) -> String {
        format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\
             Connection: close\r\n\r\n{}",
            body.len(),
            body
        )
    }

    #[tokio::test]
    async fn negotiated_protocol_version_is_sent_on_every_later_request() {
        // The client asks for 2025-11-25 and the server agrees 2025-03-26.
        // Neither is the constant, and each stage shows which value it sends.
        let initialize_answer =
            r#"{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":"2025-03-26","capabilities":{}}}"#;
        let (url, received) = serve_in_order(vec![
            http_accepted(),
            http_json(initialize_answer),
            http_accepted(),
            http_accepted(),
        ]);
        let lines = [
            r#"{"jsonrpc":"2.0","id":0,"method":"ping"}"#,
            r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"test","version":"1"}}}"#,
            r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
            r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#,
        ];

        let client = reqwest::Client::new();
        let session_id: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
        let protocol_version: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
        for line in lines {
            let request: Value = serde_json::from_str(line).unwrap();
            track_requested_protocol_version(&protocol_version, &request);
            let response =
                send_request(&client, &url, "token", &session_id, &protocol_version, line)
                    .await
                    .unwrap();
            let content_type = response
                .headers()
                .get(CONTENT_TYPE)
                .and_then(|v| v.to_str().ok())
                .unwrap_or("")
                .to_string();
            let body = response.text().await.unwrap();
            track_negotiated_protocol_version(&protocol_version, &request, &body, &content_type);
        }

        let requests = received
            .recv_timeout(std::time::Duration::from_secs(5))
            .expect("the stub server received every request");
        let sent: Vec<Option<String>> = requests.iter().map(|r| sent_protocol_version(r)).collect();
        assert_eq!(
            sent,
            vec![
                Some(MCP_PROTOCOL_VERSION.to_string()),
                Some("2025-11-25".to_string()),
                Some("2025-03-26".to_string()),
                Some("2025-03-26".to_string()),
            ]
        );
    }
}
