//! Connection and sign-in status of the servers in the MCP server list.
//!
//! The list shows two kinds of answer. A local status comes from files and
//! cached keychain presence only, so it is instant and never touches the
//! network. A live status comes from a probe: one MCP `initialize` request
//! (or an SSE `GET`) per remote server, run in the background with a short
//! timeout and a small concurrency limit. Live results are cached for the
//! life of the process and go stale after [`STALE_AFTER`].
//!
//! Stdio servers are never spawned. Their status is whether the command
//! resolves on disk or on `PATH`.
//!
//! The classification is kept in pure functions so the table of cases can be
//! tested without a network or a keychain.

use std::collections::{BTreeMap, HashMap};
use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use reqwest::header::{HeaderMap, HeaderName, HeaderValue, ACCEPT, AUTHORIZATION, CONTENT_TYPE};
use serde::Serialize;
use serde_json::Value;

use super::store_reads::StoreRead;
use super::McpServerConnection;
use crate::proxy::{
    negotiated_version_in, protocol_version_header_value, validated_protocol_version,
};

const MCP_PROTOCOL_VERSION_HEADER: &str = "mcp-protocol-version";
const MCP_PROTOCOL_VERSION: &str = "2025-06-18";
const SESSION_HEADER: &str = "mcp-session-id";

/// How long a probe from the list may take. The detail panel passes its own,
/// longer timeout.
pub const LIST_PROBE_TIMEOUT: Duration = Duration::from_secs(5);

/// How long the best-effort `DELETE` that closes a probe's session may take.
const SESSION_CLOSE_TIMEOUT: Duration = Duration::from_secs(2);

/// How old a live result may be before the list checks the server again.
pub const STALE_AFTER: Duration = Duration::from_secs(10 * 60);

/// How many remote servers are probed at once.
pub const MAX_CONCURRENT_PROBES: usize = 4;

/// The most response body a probe keeps, in characters.
const BODY_SNIPPET_CHARS: usize = 2000;

/// The most response body a probe reads, in bytes.
const BODY_READ_LIMIT: usize = 8 * 1024;

/// What the list says about one server's connection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum McpConnectionState {
    /// An OAuth token is stored, and the server accepted it when last probed.
    SignedIn,
    /// The server asks for OAuth sign-in and no token is stored.
    SignInNeeded,
    /// The server sends its own `Authorization` header.
    ApiKey,
    /// The server answered without any credentials.
    Open,
    /// The server refused the stored token, and a refresh token is stored.
    /// The proxy refreshes the token on its next use.
    TokenExpired,
    /// The server refused the stored credentials, and nothing can refresh
    /// them. The user has to sign in again.
    TokenRejected,
    /// A stdio server whose command is not on disk or on `PATH`.
    CommandMissing,
    /// The server could not be reached, or did not answer in time.
    Unreachable,
    /// The check ran and its answer did not say anything about sign-in, or
    /// the check could not run.
    CheckFailed,
}

/// The status of one server, as the list shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct McpConnectionStatus {
    pub state: McpConnectionState,
    pub message: Option<String>,
    /// Unix seconds when a live check produced this. `None` for a local
    /// status.
    pub checked_at: Option<u64>,
}

impl McpConnectionStatus {
    pub(crate) fn local(state: McpConnectionState, message: Option<String>) -> Self {
        Self {
            state,
            message,
            checked_at: None,
        }
    }

    fn live(state: McpConnectionState, message: Option<String>, checked_at: u64) -> Self {
        Self {
            state,
            message,
            checked_at: Some(checked_at),
        }
    }
}

/// How a server connects, as far as the status cares.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum McpTransport {
    Stdio,
    /// Streamable HTTP: the probe POSTs an `initialize` request.
    Http,
    /// Legacy SSE: the probe opens the event stream with a `GET`.
    Sse,
}

impl McpTransport {
    /// The transport a stored config names. A config with no `type` is
    /// stdio, as everywhere else in the app. An unknown type is `None`.
    pub fn of(connection: &McpServerConnection) -> Option<Self> {
        match connection.transport.as_deref().unwrap_or("stdio") {
            "stdio" => Some(Self::Stdio),
            "http" => Some(Self::Http),
            "sse" => Some(Self::Sse),
            _ => None,
        }
    }

    fn is_remote(self) -> bool {
        matches!(self, Self::Http | Self::Sse)
    }
}

/// Which credentials a probe sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProbeAuth {
    /// The stored OAuth token, as a bearer token.
    Bearer,
    /// The server's own configured headers, which include `Authorization`.
    ConfiguredHeader,
    /// No credentials.
    Anonymous,
}

/// The parts of a probe's response that the status depends on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProbeOutcome {
    pub status: u16,
    pub www_authenticate: bool,
    /// The start of the body of an error response. Empty for a success,
    /// whose body may be an event stream that never ends, so it is not read.
    pub body: String,
    pub session_id: Option<String>,
}

// ── Local status ─────────────────────────────────────────────────────────────

/// The status the list can show at once, from local facts only.
///
/// `token_present` is whether an OAuth token is stored for the server at its
/// URL. `command_found` matters for stdio servers only. `None` means there is
/// nothing to show until a live check runs: a stdio server whose command
/// resolves, or a remote server with no credentials, which may well be open.
///
/// A stored token wins over the server's own `Authorization` header. Sync
/// routes a server with a token through the OAuth proxy until the token is
/// revoked, so the token is what agents use.
pub fn local_state(
    connection: &McpServerConnection,
    token_present: bool,
    has_auth_header: bool,
    command_found: bool,
) -> Option<McpConnectionStatus> {
    match McpTransport::of(connection)? {
        McpTransport::Stdio => (!command_found).then(|| {
            let message = match connection.command.as_deref().map(str::trim) {
                Some(command) if !command.is_empty() => {
                    format!("Command '{}' was not found on disk or on PATH.", command)
                }
                _ => "No command configured.".to_string(),
            };
            McpConnectionStatus::local(McpConnectionState::CommandMissing, Some(message))
        }),
        McpTransport::Http | McpTransport::Sse => {
            if token_present {
                Some(McpConnectionStatus::local(
                    McpConnectionState::SignedIn,
                    Some("An OAuth token is stored in the keychain.".to_string()),
                ))
            } else if has_auth_header {
                Some(McpConnectionStatus::local(
                    McpConnectionState::ApiKey,
                    Some("This server sends its own Authorization header.".to_string()),
                ))
            } else {
                None
            }
        }
    }
}

/// Whether a stored config sets an `Authorization` header, in any case.
pub fn has_authorization_header(config: &Value) -> bool {
    config
        .get("headers")
        .and_then(Value::as_object)
        .is_some_and(|headers| headers.keys().any(|k| k.eq_ignore_ascii_case("authorization")))
}

// ── Live status ──────────────────────────────────────────────────────────────

/// The status a probe's response stands for.
///
/// `has_refresh_token` matters only when the server refused a bearer token
/// with 401 or 403: the proxy refreshes the token on its next use after
/// those, so the token counts as expired, not rejected. A refusal that only
/// the body states comes with another status, which the proxy does not
/// refresh on, so it counts as rejected. A server error, a redirect or an
/// unexpected status never counts as "sign in needed". The probe could not
/// tell.
pub fn classify_probe(
    outcome: &ProbeOutcome,
    auth: ProbeAuth,
    has_refresh_token: bool,
    checked_at: u64,
) -> McpConnectionStatus {
    use McpConnectionState as S;
    let live = |state, message: &str| {
        McpConnectionStatus::live(state, Some(message.to_string()), checked_at)
    };
    let code = outcome.status;

    if (200..300).contains(&code) {
        return match auth {
            ProbeAuth::Bearer => live(S::SignedIn, "The server accepted the stored OAuth token."),
            ProbeAuth::ConfiguredHeader => {
                live(S::ApiKey, "The server accepted the configured headers.")
            }
            ProbeAuth::Anonymous => live(S::Open, "The server answered without credentials."),
        };
    }

    if (300..400).contains(&code) {
        return McpConnectionStatus::live(
            S::CheckFailed,
            Some(format!(
                "The server answered with a redirect (HTTP {}). Automatic does not follow it, so the credentials stay with this URL. Check the server's URL.",
                code
            )),
            checked_at,
        );
    }

    let status_refused = code == 401 || code == 403;
    let refused = status_refused || (auth == ProbeAuth::Bearer && body_says_token_refused(&outcome.body));
    if refused {
        return match auth {
            ProbeAuth::Bearer if has_refresh_token && status_refused => live(
                S::TokenExpired,
                "The server refused the stored token. The proxy refreshes it the next time an agent connects.",
            ),
            ProbeAuth::Bearer => live(
                S::TokenRejected,
                "The server refused the stored token, and the proxy will not refresh it. Sign in again.",
            ),
            ProbeAuth::ConfiguredHeader => live(
                S::TokenRejected,
                "The server refused the configured headers.",
            ),
            ProbeAuth::Anonymous if code == 401 && outcome.www_authenticate => {
                live(S::SignInNeeded, "The server asks for sign-in.")
            }
            ProbeAuth::Anonymous => McpConnectionStatus::live(
                S::CheckFailed,
                Some(format!(
                    "The server refused the request (HTTP {}) and does not offer OAuth sign-in. It may need an API key.",
                    code
                )),
                checked_at,
            ),
        };
    }

    McpConnectionStatus::live(S::CheckFailed, Some(http_failure_message(outcome)), checked_at)
}

/// The status for a probe that got no response at all.
pub fn unreachable_status(error: &str, checked_at: u64) -> McpConnectionStatus {
    McpConnectionStatus::live(
        McpConnectionState::Unreachable,
        Some(format!("The server could not be reached: {}", error)),
        checked_at,
    )
}

/// Whether an error body says the bearer token was refused, for servers that
/// answer a bad token with a status other than 401 or 403.
pub fn body_says_token_refused(body: &str) -> bool {
    let body = body.to_lowercase();
    [
        "invalid_token",
        "token revoked",
        "revoked token",
        "token has been revoked",
        "invalid_grant",
    ]
    .iter()
    .any(|needle| body.contains(needle))
}

fn http_failure_message(outcome: &ProbeOutcome) -> String {
    let body = outcome.body.trim();
    if body.is_empty() {
        format!("The server answered HTTP {}.", outcome.status)
    } else {
        format!("The server answered HTTP {}: {}", outcome.status, body)
    }
}

// ── Probe ────────────────────────────────────────────────────────────────────

/// The headers every probe sends, plus `extra`. A header in `extra` replaces
/// the default of the same name.
pub fn probe_headers(transport: McpTransport, extra: HeaderMap) -> HeaderMap {
    let mut headers = HeaderMap::new();
    match transport {
        McpTransport::Sse => {
            headers.insert(ACCEPT, HeaderValue::from_static("text/event-stream"));
        }
        McpTransport::Http | McpTransport::Stdio => {
            headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
            headers.insert(
                ACCEPT,
                HeaderValue::from_static("application/json, text/event-stream"),
            );
        }
    }
    headers.insert(
        HeaderName::from_static(MCP_PROTOCOL_VERSION_HEADER),
        HeaderValue::from_static(MCP_PROTOCOL_VERSION),
    );
    for (name, value) in extra.iter() {
        headers.insert(name.clone(), value.clone());
    }
    headers
}

/// `headers` with a bearer token added.
pub fn bearer_header(token: &str) -> Result<HeaderMap, String> {
    let mut headers = HeaderMap::new();
    headers.insert(
        AUTHORIZATION,
        HeaderValue::from_str(&format!("Bearer {}", token))
            .map_err(|e| format!("invalid stored token: {}", e))?,
    );
    Ok(headers)
}

/// Send one MCP `initialize` request to `url` (or open the event stream of a
/// legacy SSE server) and report what came back.
///
/// `headers` are sent as given, so they carry any credentials. Redirects are
/// not followed, so they reach `url` only. A success body is not read: it
/// may be an event stream that never ends. An error body is read, up to
/// [`BODY_READ_LIMIT`] bytes and [`BODY_SNIPPET_CHARS`] characters.
///
/// A response that opened a session is followed by a best-effort `DELETE`
/// with the session id, so the probe does not leave a session open on the
/// server. Its result is ignored.
///
/// An error means no response arrived: the URL is invalid, the connection
/// failed, or the server did not answer within `timeout`.
pub async fn probe_mcp_endpoint(
    url: &str,
    transport: McpTransport,
    headers: HeaderMap,
    timeout: Duration,
) -> Result<ProbeOutcome, String> {
    // Redirects are not followed. The headers carry credentials, and a
    // redirect could hand them to another host. The same client sends the
    // session DELETE.
    let client = reqwest::Client::builder()
        .timeout(timeout)
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|e| format!("failed to build HTTP client: {}", e))?;

    let request = match transport {
        McpTransport::Sse => client.get(url),
        McpTransport::Http | McpTransport::Stdio => client.post(url).json(&initialize_request()),
    };
    let response = request
        .headers(headers.clone())
        .send()
        .await
        .map_err(describe_request_error)?;

    let status = response.status();
    let www_authenticate = response.headers().contains_key(reqwest::header::WWW_AUTHENTICATE);
    let session_id = response
        .headers()
        .get(SESSION_HEADER)
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);

    // The agreed version is needed only for the session DELETE, so an answer
    // without a session does not read its body. An SSE stream never ends, so
    // the SSE answer is not read for a version.
    let (body, agreed_version) = if !status.is_success() {
        (read_body_snippet(response).await, None)
    } else if session_id.is_some() && !matches!(transport, McpTransport::Sse) {
        (String::new(), read_negotiated_version(response).await)
    } else {
        drop(response);
        (String::new(), None)
    };

    if let Some(session_id) = &session_id {
        close_session(&client, url, headers, session_id, agreed_version.as_deref()).await;
    }

    Ok(ProbeOutcome {
        status: status.as_u16(),
        www_authenticate,
        body,
        session_id,
    })
}

/// The start of a response body, read chunk by chunk and never more than
/// [`BODY_READ_LIMIT`] bytes, so a server cannot make a probe buffer a large
/// body. A read that fails part way keeps what arrived.
async fn read_body_snippet(mut response: reqwest::Response) -> String {
    let mut bytes: Vec<u8> = Vec::new();
    while bytes.len() < BODY_READ_LIMIT {
        match response.chunk().await {
            Ok(Some(chunk)) => {
                let room = BODY_READ_LIMIT - bytes.len();
                bytes.extend_from_slice(&chunk[..chunk.len().min(room)]);
            }
            Ok(None) | Err(_) => break,
        }
    }
    String::from_utf8_lossy(&bytes)
        .chars()
        .take(BODY_SNIPPET_CHARS)
        .collect()
}

/// The protocol version an `initialize` answer agrees, read from the start of
/// its body.
///
/// Reads chunk by chunk and stops once a message in the body carries a
/// version, so an event stream that stays open is not waited on. Reads at
/// most [`BODY_READ_LIMIT`] bytes. A version HTTP cannot carry is logged once
/// and gives `None`.
async fn read_negotiated_version(mut response: reqwest::Response) -> Option<String> {
    let content_type = response
        .headers()
        .get(CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();
    let mut bytes: Vec<u8> = Vec::new();
    while bytes.len() < BODY_READ_LIMIT {
        match response.chunk().await {
            Ok(Some(chunk)) => {
                let room = BODY_READ_LIMIT - bytes.len();
                bytes.extend_from_slice(&chunk[..chunk.len().min(room)]);
                let text = String::from_utf8_lossy(&bytes);
                if let Some(version) = negotiated_version_in(&text, &content_type) {
                    return validated_protocol_version(version);
                }
            }
            // The read is best-effort: a failed or ended body has no version.
            Ok(None) | Err(_) => break,
        }
    }
    None
}

fn initialize_request() -> Value {
    serde_json::json!({
        "jsonrpc": "2.0",
        "id": "automatic-auth-check",
        "method": "initialize",
        "params": {
            "protocolVersion": MCP_PROTOCOL_VERSION,
            "capabilities": {},
            "clientInfo": {
                "name": "Automatic",
                "version": env!("CARGO_PKG_VERSION"),
            }
        }
    })
}

/// Close the session a probe opened. Failures are ignored: the server ends
/// idle sessions itself, and the status does not depend on this.
///
/// The DELETE carries the version the probe's initialize answer agreed, as
/// the MCP spec asks for every request after initialize. The constant applies
/// when no usable version was agreed.
async fn close_session(
    client: &reqwest::Client,
    url: &str,
    mut headers: HeaderMap,
    session_id: &str,
    agreed_version: Option<&str>,
) {
    let Ok(value) = HeaderValue::from_str(session_id) else {
        return;
    };
    headers.insert(HeaderName::from_static(SESSION_HEADER), value);
    headers.insert(
        HeaderName::from_static(MCP_PROTOCOL_VERSION_HEADER),
        protocol_version_header_value(agreed_version),
    );
    headers.remove(CONTENT_TYPE);
    let _ = client
        .delete(url)
        .headers(headers)
        .timeout(SESSION_CLOSE_TIMEOUT)
        .send()
        .await;
}

/// What went wrong with a request, without its URL. reqwest appends the full
/// URL, which can carry credentials in its userinfo or query string, and the
/// message reaches the list and the RPC output. The server's name already
/// says which URL it was.
pub(crate) fn describe_request_error(error: reqwest::Error) -> String {
    let error = error.without_url();
    if error.is_timeout() {
        "it did not answer in time".to_string()
    } else if error.is_builder() {
        format!("the URL is not valid ({})", error)
    } else {
        // reqwest's own text is generic ("error sending request"). Its
        // causes say what failed, such as a refused connection, and carry
        // no URL.
        let mut text = error.to_string();
        let mut cause = std::error::Error::source(&error);
        while let Some(inner) = cause {
            text.push_str(": ");
            text.push_str(&inner.to_string());
            cause = inner.source();
        }
        text
    }
}

// ── Cache of live results ────────────────────────────────────────────────────

/// Live results by server name.
///
/// Each server also has a generation, which [`StatusCache::remove`] moves on.
/// A check records the generation when it starts and its result is kept only
/// if the generation is unchanged. A check that was already running when the
/// user signed in, revoked or saved therefore cannot put back an answer about
/// the old credentials or config.
#[derive(Debug, Default)]
pub struct StatusCache {
    entries: HashMap<String, McpConnectionStatus>,
    generations: HashMap<String, u64>,
}

impl StatusCache {
    pub fn generation(&self, name: &str) -> u64 {
        self.generations.get(name).copied().unwrap_or(0)
    }

    /// Keep `status` for `name` unless the server changed since `generation`
    /// was read. Returns whether it was kept.
    pub fn insert_if_current(&mut self, name: &str, generation: u64, status: McpConnectionStatus) -> bool {
        if self.generation(name) != generation {
            return false;
        }
        self.entries.insert(name.to_string(), status);
        true
    }

    /// Forget the result for `name`, and refuse results of checks that
    /// started before now.
    pub fn remove(&mut self, name: &str) {
        self.entries.remove(name);
        *self.generations.entry(name.to_string()).or_insert(0) += 1;
    }

    pub fn snapshot(&self) -> BTreeMap<String, McpConnectionStatus> {
        self.entries
            .iter()
            .map(|(name, status)| (name.clone(), status.clone()))
            .collect()
    }

    /// The names in `names` that need a check at `now`: all of them when
    /// `force`, otherwise those with no result or a result older than
    /// `stale_after`.
    pub fn due<'a>(
        &self,
        names: impl IntoIterator<Item = &'a str>,
        now: u64,
        stale_after: Duration,
        force: bool,
    ) -> Vec<String> {
        names
            .into_iter()
            .filter(|name| {
                force
                    || match self.entries.get(*name).and_then(|s| s.checked_at) {
                        Some(at) => now.saturating_sub(at) > stale_after.as_secs(),
                        None => true,
                    }
            })
            .map(str::to_string)
            .collect()
    }
}

fn status_cache() -> &'static Mutex<StatusCache> {
    static CACHE: OnceLock<Mutex<StatusCache>> = OnceLock::new();
    CACHE.get_or_init(Default::default)
}

/// Every live result this process holds, by server name.
pub fn cached_connection_statuses() -> BTreeMap<String, McpConnectionStatus> {
    status_cache()
        .lock()
        .map(|cache| cache.snapshot())
        .unwrap_or_default()
}

fn status_generation(name: &str) -> u64 {
    status_cache()
        .lock()
        .map(|cache| cache.generation(name))
        .unwrap_or(0)
}

fn remember_connection_status(name: &str, generation: u64, status: &McpConnectionStatus) -> bool {
    status_cache()
        .lock()
        .map(|mut cache| cache.insert_if_current(name, generation, status.clone()))
        .unwrap_or(false)
}

/// Test support: leave a live "Open" result cached for `name`.
#[cfg(test)]
pub(crate) fn remember_test_connection_status(name: &str) {
    let status = McpConnectionStatus::live(McpConnectionState::Open, None, unix_now());
    assert!(remember_connection_status(name, status_generation(name), &status));
}

/// Drop the live result for `name`, so the next list check probes it again.
/// Call it whenever a server's config or credentials change.
pub fn invalidate_connection_status(name: &str) {
    if let Ok(mut cache) = status_cache().lock() {
        cache.remove(name);
    }
}

/// Runs of live checks: one at a time, each with an id, and the requests
/// that arrive while one is in progress.
#[derive(Debug, Default)]
pub struct CheckRuns {
    running: AtomicBool,
    rerun: AtomicBool,
    rerun_force: AtomicBool,
    current_id: AtomicU64,
    next_id: AtomicU64,
}

/// Held while a run of live checks is in progress. Dropping it ends the run.
#[derive(Debug)]
pub struct CheckRun<'a> {
    runs: &'a CheckRuns,
    id: u64,
}

impl CheckRun<'_> {
    /// The id the run's results and its done event carry.
    pub fn id(&self) -> u64 {
        self.id
    }
}

impl CheckRuns {
    pub const fn new() -> Self {
        Self {
            running: AtomicBool::new(false),
            rerun: AtomicBool::new(false),
            rerun_force: AtomicBool::new(false),
            current_id: AtomicU64::new(0),
            next_id: AtomicU64::new(0),
        }
    }

    /// Start a run with a new id, or `None` when one is already in progress.
    pub fn try_start(&self) -> Option<CheckRun<'_>> {
        let id = self.next_id.fetch_add(1, Ordering::AcqRel) + 1;
        self.resume(id)
    }

    /// Take the run up again as `id`, or `None` when another run holds it.
    fn resume(&self, id: u64) -> Option<CheckRun<'_>> {
        self.running
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .ok()?;
        self.current_id.store(id, Ordering::Release);
        Some(CheckRun { runs: self, id })
    }

    /// The id of the run in progress, or of the last one.
    pub fn current_id(&self) -> u64 {
        self.current_id.load(Ordering::Acquire)
    }

    /// Ask the run in progress to go round again before it ends. A forced
    /// request makes that round check every remote server.
    pub fn request_rerun(&self, force: bool) {
        if force {
            self.rerun_force.store(true, Ordering::Release);
        }
        self.rerun.store(true, Ordering::Release);
    }

    /// Whether a rerun was asked for, and if so whether it is forced. Clears
    /// the request.
    fn take_rerun(&self) -> Option<bool> {
        self.rerun
            .swap(false, Ordering::AcqRel)
            .then(|| self.rerun_force.swap(false, Ordering::AcqRel))
    }
}

impl Drop for CheckRun<'_> {
    fn drop(&mut self) {
        self.runs.running.store(false, Ordering::Release);
    }
}

/// The app's own runs of live checks.
pub fn connection_check_runs() -> &'static CheckRuns {
    static RUNS: CheckRuns = CheckRuns::new();
    &RUNS
}

/// What became of a request for a live check.
#[derive(Debug)]
pub enum CheckAdmission {
    /// No run was in progress. The caller starts this one.
    Started(CheckRun<'static>),
    /// A run was in progress. It goes round again for the request before
    /// it ends, and its done event carries `run_id`.
    Joined { run_id: u64 },
}

/// Start a run, or hand the request to the run in progress.
///
/// The run may end between the first attempt and the request, so a second
/// attempt follows it. Without that, a request made just as a run ended
/// would never be served.
pub fn admit_connection_check(runs: &'static CheckRuns, force: bool) -> CheckAdmission {
    if let Some(run) = runs.try_start() {
        return CheckAdmission::Started(run);
    }
    runs.request_rerun(force);
    match runs.try_start() {
        Some(run) => CheckAdmission::Started(run),
        None => CheckAdmission::Joined {
            run_id: runs.current_id(),
        },
    }
}

fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

// ── Reading the registry ─────────────────────────────────────────────────────

/// A stored server, read raw: no env or header value is decrypted.
struct StoredServer {
    connection: McpServerConnection,
    has_auth_header: bool,
}

fn stored_servers() -> Result<BTreeMap<String, StoredServer>, String> {
    Ok(super::list_raw_mcp_server_configs()?
        .into_iter()
        .map(|(name, config)| {
            let server = StoredServer {
                connection: super::mcp_server_connection_of(&config),
                has_auth_header: has_authorization_header(&config),
            };
            (name, server)
        })
        .collect())
}

/// The remote URL of a server, when it has one.
fn remote_url(connection: &McpServerConnection) -> Option<&str> {
    connection.url.as_deref().map(str::trim).filter(|u| !u.is_empty())
}

/// The local status of every stored server that has one, by name.
///
/// Reads the registry raw, the keychain only through the cached presence
/// check for background readers, and `PATH`. It never touches the network.
/// A keychain that cannot be read shows as a failed check on that server.
pub fn list_mcp_server_local_status() -> Result<BTreeMap<String, McpConnectionStatus>, String> {
    let mut out = BTreeMap::new();
    for (name, server) in stored_servers()? {
        let Some(transport) = McpTransport::of(&server.connection) else {
            continue;
        };
        let status = match transport {
            McpTransport::Stdio => {
                let found = super::check_mcp_command_available(
                    server.connection.command.as_deref().unwrap_or(""),
                )
                .available;
                local_state(&server.connection, false, false, found)
            }
            McpTransport::Http | McpTransport::Sse => {
                let Some(url) = remote_url(&server.connection) else {
                    continue;
                };
                match crate::proxy::oauth_token_presence(&name, url, StoreRead::Background) {
                    Ok(present) => {
                        local_state(&server.connection, present, server.has_auth_header, true)
                    }
                    Err(e) => Some(McpConnectionStatus::local(
                        McpConnectionState::CheckFailed,
                        Some(format!("Could not check the keychain for a token: {}", e)),
                    )),
                }
            }
        };
        if let Some(status) = status {
            out.insert(name, status);
        }
    }
    Ok(out)
}

/// The remote servers a live check should probe now, as [`StatusCache::due`]
/// decides.
pub fn connection_checks_due(force: bool) -> Result<Vec<String>, String> {
    let servers = stored_servers()?;
    let remote: Vec<&str> = servers
        .iter()
        .filter(|(_, s)| {
            McpTransport::of(&s.connection).is_some_and(McpTransport::is_remote)
                && remote_url(&s.connection).is_some()
        })
        .map(|(name, _)| name.as_str())
        .collect();
    let cache = status_cache()
        .lock()
        .map_err(|_| "the MCP connection status cache is unusable".to_string())?;
    Ok(cache.due(remote, unix_now(), STALE_AFTER, force))
}

// ── Running live checks ──────────────────────────────────────────────────────

/// Checks one server: its live status, or `None` to report nothing.
pub type ServerCheck =
    Arc<dyn Fn(String) -> Pin<Box<dyn Future<Output = Option<McpConnectionStatus>> + Send>> + Send + Sync>;

/// The real check: a probe of the server as stored now.
pub fn probe_server_check() -> ServerCheck {
    Arc::new(|name: String| Box::pin(async move { check_server(&name).await }))
}

/// Check `first`, then go round again while a rerun was asked for, and call
/// `on_done` with the run's id once at the end. `due` gives the names for
/// each later round; its argument says whether the request was forced.
///
/// The run is released before the last look for a request, and taken up
/// again if one came in. A request made between the last round and the
/// release would otherwise be lost: it found the run still going, so it
/// started nothing itself.
pub async fn run_connection_check_rounds<Due, F, D>(
    runs: &'static CheckRuns,
    run: CheckRun<'static>,
    first: Vec<String>,
    check: ServerCheck,
    due: Due,
    on_result: F,
    on_done: D,
) where
    Due: Fn(bool) -> Result<Vec<String>, String> + Send,
    F: Fn(&str, &McpConnectionStatus) + Send + Sync + 'static,
    D: FnOnce(u64) + Send + 'static,
{
    let id = run.id();
    let on_result = Arc::new(on_result);
    let mut held = Some(run);
    let mut names = first;
    loop {
        run_connection_checks(names, check.clone(), on_result.clone()).await;
        let force = match runs.take_rerun() {
            Some(force) => force,
            None => {
                drop(held.take());
                match runs.take_rerun() {
                    None => break,
                    Some(force) => match runs.resume(id) {
                        Some(run) => {
                            held.replace(run);
                            force
                        }
                        None => {
                            // Another run started and will serve it.
                            runs.request_rerun(force);
                            break;
                        }
                    },
                }
            }
        };
        names = due(force).unwrap_or_else(|e| {
            eprintln!("[automatic] MCP connection checks could not list the servers: {e}");
            Vec::new()
        });
    }
    drop(held);
    on_done(id);
}

/// Check each server in `names`, at most [`MAX_CONCURRENT_PROBES`] at once,
/// store each result, and pass it to `on_result` as it arrives.
///
/// A server for which `check` reports nothing is skipped. So is a result for
/// a server that changed while it was being checked.
pub async fn run_connection_checks<F>(names: Vec<String>, check: ServerCheck, on_result: Arc<F>)
where
    F: Fn(&str, &McpConnectionStatus) + Send + Sync + 'static,
{
    let mut pending = names.into_iter();
    let mut running = tokio::task::JoinSet::new();
    loop {
        while running.len() < MAX_CONCURRENT_PROBES {
            let Some(name) = pending.next() else { break };
            let on_result = on_result.clone();
            let check = check.clone();
            running.spawn(async move {
                let generation = status_generation(&name);
                if let Some(status) = check(name.clone()).await {
                    if remember_connection_status(&name, generation, &status) {
                        on_result(&name, &status);
                    }
                }
            });
        }
        if running.join_next().await.is_none() {
            break;
        }
    }
}

/// What a probe of one server should send.
struct ProbePlan {
    url: String,
    transport: McpTransport,
    auth: ProbeAuth,
    headers: HeaderMap,
}

/// The live status of one server, or `None` when it is no longer a remote
/// server in the registry.
async fn check_server(name: &str) -> Option<McpConnectionStatus> {
    let owned = name.to_string();
    let plan = tokio::task::spawn_blocking(move || plan_probe(&owned))
        .await
        .unwrap_or_else(|e| Err(format!("the check stopped: {}", e)));
    let plan = match plan {
        Ok(Some(plan)) => plan,
        Ok(None) => return None,
        Err(message) => {
            return Some(McpConnectionStatus::live(
                McpConnectionState::CheckFailed,
                Some(message),
                unix_now(),
            ))
        }
    };

    let headers = probe_headers(plan.transport, plan.headers);
    let outcome = probe_mcp_endpoint(&plan.url, plan.transport, headers, LIST_PROBE_TIMEOUT).await;
    let now = unix_now();
    let outcome = match outcome {
        Ok(outcome) => outcome,
        Err(e) => return Some(unreachable_status(&e, now)),
    };

    let token_refused = plan.auth == ProbeAuth::Bearer
        && (outcome.status == 401 || outcome.status == 403 || body_says_token_refused(&outcome.body));
    let has_refresh_token = if token_refused {
        let (server, url) = (name.to_string(), plan.url.clone());
        tokio::task::spawn_blocking(move || {
            // Another process may have refreshed the token since this one
            // read it, so the next check reads the keychain again.
            crate::proxy::forget_cached_oauth_token_value(&server, &url);
            crate::proxy::has_oauth_refresh_token(&server, &url)
        })
        .await
        .unwrap_or(false)
    } else {
        false
    };
    Some(classify_probe(&outcome, plan.auth, has_refresh_token, now))
}

/// Decide what to send to a server. Blocking: it may read the keychain and
/// decrypt env values.
fn plan_probe(name: &str) -> Result<Option<ProbePlan>, String> {
    let Some(raw) = super::read_raw_mcp_server_config(name).map_err(|e| e.to_string())? else {
        return Ok(None);
    };
    let connection = super::mcp_server_connection_of(&raw);
    let Some(transport) = McpTransport::of(&connection).filter(|t| t.is_remote()) else {
        return Ok(None);
    };
    let Some(url) = remote_url(&connection).map(str::to_string) else {
        return Ok(None);
    };

    let token_present = crate::proxy::oauth_token_presence(name, &url, StoreRead::Background)
        .map_err(|e| format!("Could not check the keychain for a token: {}", e))?;
    // With a token, sync routes the server through the proxy, which sends the
    // configured headers and puts the token in `Authorization`. The probe
    // sends what the proxy will send.
    let (auth, headers) = if token_present {
        match crate::proxy::load_oauth_token_if_present(name, &url)
            .map_err(|e| format!("Could not read the stored token: {}", e))?
        {
            Some(token) => (ProbeAuth::Bearer, proxied_headers(name, &raw, &token)?),
            None => (ProbeAuth::Anonymous, HeaderMap::new()),
        }
    } else if has_configured_headers(&raw) {
        (ProbeAuth::ConfiguredHeader, configured_headers(name, &raw)?)
    } else {
        (ProbeAuth::Anonymous, HeaderMap::new())
    };
    Ok(Some(ProbePlan {
        url,
        transport,
        auth,
        headers,
    }))
}

/// Whether a stored config sets any header. Any header may carry a
/// credential, such as `X-API-Key`, so the probe sends them all.
pub fn has_configured_headers(config: &Value) -> bool {
    config
        .get("headers")
        .and_then(Value::as_object)
        .is_some_and(|headers| headers.values().any(Value::is_string))
}

/// A server's configured headers, filled in as [`fill_configured_headers`]
/// does. `raw` is the config as stored.
fn configured_headers(name: &str, raw: &Value) -> Result<HeaderMap, String> {
    fill_configured_headers(&with_readable_headers(name, raw)?)
}

/// What the proxy sends for a signed-in server: its configured headers, with
/// the token in `Authorization`. A header that refers to a variable this
/// process cannot see is left out, as the proxy leaves out one the agent
/// cannot see. The token decides whether the server lets the agent in.
fn proxied_headers(name: &str, raw: &Value, token: &str) -> Result<HeaderMap, String> {
    let config = with_readable_headers(name, raw)?;
    let lookup = own_env_lookup(&config);
    let mut headers: HeaderMap =
        text_headers(&config).filter_map(|(key, value)| filled_header(key, value, &lookup).ok()).collect();
    headers.extend(bearer_header(token)?);
    Ok(headers)
}

/// The config of `name` with header values that can be sent. Stored literal
/// values, and the env values a header may refer to, are encrypted, so the
/// config is then read again with its values decrypted. That needs the
/// env-encryption key, so it is done only when a header needs it.
fn with_readable_headers(name: &str, raw: &Value) -> Result<Value, String> {
    let encrypted = text_headers(raw).any(|(_, value)| super::env_crypto::is_encrypted(value));
    if !encrypted && !headers_reference_env(raw) {
        return Ok(raw.clone());
    }
    let decrypted = super::read_mcp_server_config(name)?;
    serde_json::from_str(&decrypted).map_err(|e| format!("Invalid config for '{}': {}", name, e))
}

/// Each header of `config` that has a text value.
fn text_headers(config: &Value) -> impl Iterator<Item = (&str, &str)> {
    config
        .get("headers")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
        .filter_map(|(key, value)| Some((key.as_str(), value.as_str()?)))
}

/// Looks a name up in the config's own `env` values.
fn own_env_lookup(config: &Value) -> impl Fn(&str) -> Option<String> + '_ {
    let env = config.get("env").and_then(Value::as_object);
    move |var| env.and_then(|env| env.get(var)).and_then(Value::as_str).map(str::to_string)
}

fn headers_reference_env(config: &Value) -> bool {
    use crate::agent::HeaderValuePart;
    config
        .get("headers")
        .and_then(Value::as_object)
        .is_some_and(|headers| {
            headers.values().filter_map(Value::as_str).any(|value| {
                crate::agent::parse_header_value(value)
                    .iter()
                    .any(|part| matches!(part, HeaderValuePart::EnvReference(_)))
            })
        })
}

/// The headers of `config`, with each `${NAME}` reference filled in from the
/// config's own `env` values.
///
/// Nothing is filled from this process's environment. That holds whatever
/// the app was started with, and none of it is meant for the server. A
/// reference the config's env does not set is an error, reported as "Not
/// checked": agents fill it from their own shell, which Automatic cannot
/// see, and a half-filled header would make the server refuse it.
pub fn fill_configured_headers(config: &Value) -> Result<HeaderMap, String> {
    let lookup = own_env_lookup(config);
    text_headers(config).map(|(key, value)| filled_header(key, value, &lookup)).collect()
}

/// One configured header, ready to send. An error names the header and never
/// its value.
fn filled_header(
    key: &str,
    value: &str,
    lookup: &dyn Fn(&str) -> Option<String>,
) -> Result<(HeaderName, HeaderValue), String> {
    let filled = fill_header_value(value, lookup).map_err(|var| {
        format!(
            "Not checked: the '{}' header uses ${{{}}}, which is not set in this server's env. Agents read it from your shell.",
            key, var
        )
    })?;
    let name = HeaderName::from_bytes(key.as_bytes()).map_err(|e| format!("Header '{}' is not valid: {}", key, e))?;
    let mut value = HeaderValue::from_str(&filled)
        .map_err(|e| format!("The value of header '{}' is not valid: {}", key, e))?;
    value.set_sensitive(true);
    Ok((name, value))
}

/// `value` with each `${NAME}` reference replaced through `lookup`, or the
/// first name `lookup` does not know.
pub fn fill_header_value(
    value: &str,
    lookup: &dyn Fn(&str) -> Option<String>,
) -> Result<String, String> {
    use crate::agent::HeaderValuePart;
    let mut out = String::new();
    for part in crate::agent::parse_header_value(value) {
        match part {
            HeaderValuePart::Literal(text) => out.push_str(&text),
            HeaderValuePart::EnvReference(var) => match lookup(&var) {
                Some(filled) => out.push_str(&filled),
                None => return Err(var),
            },
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use McpConnectionState as S;

    fn connection(transport: Option<&str>, command: Option<&str>, url: Option<&str>) -> McpServerConnection {
        McpServerConnection {
            transport: transport.map(str::to_string),
            command: command.map(str::to_string),
            url: url.map(str::to_string),
            ..Default::default()
        }
    }

    fn state(status: Option<McpConnectionStatus>) -> Option<S> {
        status.map(|s| s.state)
    }

    #[test]
    fn local_state_table() {
        let stdio = connection(Some("stdio"), Some("npx"), None);
        let untyped = connection(None, Some("npx"), None);
        let http = connection(Some("http"), None, Some("https://x.example/mcp"));
        let sse = connection(Some("sse"), None, Some("https://x.example/sse"));
        let odd = connection(Some("websocket"), None, Some("wss://x.example"));

        // (connection, token, header, command found) → state
        let cases: Vec<(&McpServerConnection, bool, bool, bool, Option<S>)> = vec![
            (&stdio, false, false, true, None),
            (&stdio, false, false, false, Some(S::CommandMissing)),
            (&untyped, false, false, false, Some(S::CommandMissing)),
            (&stdio, true, true, true, None),
            (&http, true, false, true, Some(S::SignedIn)),
            (&http, true, true, true, Some(S::SignedIn)),
            (&http, false, true, true, Some(S::ApiKey)),
            (&http, false, false, true, None),
            (&sse, true, false, true, Some(S::SignedIn)),
            (&sse, false, false, false, None),
            (&odd, true, true, false, None),
        ];
        for (i, (conn, token, header, found, want)) in cases.into_iter().enumerate() {
            assert_eq!(state(local_state(conn, token, header, found)), want, "case {i}");
        }
    }

    #[test]
    fn local_status_has_no_check_time() {
        let http = connection(Some("http"), None, Some("https://x.example/mcp"));
        let status = local_state(&http, true, false, true).expect("status");
        assert_eq!(status.checked_at, None);
    }

    fn outcome(status: u16, www_authenticate: bool, body: &str) -> ProbeOutcome {
        ProbeOutcome {
            status,
            www_authenticate,
            body: body.to_string(),
            session_id: None,
        }
    }

    #[test]
    fn classify_probe_table() {
        use ProbeAuth::*;
        // (status, www-authenticate, body, auth, refresh token) → state
        let cases = [
            (200, false, "", Bearer, false, S::SignedIn),
            (202, false, "", ConfiguredHeader, false, S::ApiKey),
            (200, false, "", Anonymous, false, S::Open),
            (401, true, "", Bearer, true, S::TokenExpired),
            (403, false, "", Bearer, true, S::TokenExpired),
            (401, true, "", Bearer, false, S::TokenRejected),
            (400, false, "{\"error\":\"invalid_token\"}", Bearer, false, S::TokenRejected),
            (401, false, "", ConfiguredHeader, false, S::TokenRejected),
            (401, true, "", Anonymous, false, S::SignInNeeded),
            (401, false, "", Anonymous, false, S::CheckFailed),
            (403, true, "", Anonymous, false, S::CheckFailed),
            (500, true, "boom", Anonymous, false, S::CheckFailed),
            (500, false, "", Bearer, true, S::CheckFailed),
            (503, true, "", Bearer, false, S::CheckFailed),
            (404, false, "", Anonymous, false, S::CheckFailed),
            (405, false, "", ConfiguredHeader, false, S::CheckFailed),
            // A body that mentions a bad token only counts for a bearer token.
            (400, false, "invalid_token", Anonymous, false, S::CheckFailed),
            // The proxy refreshes only on 401 or 403, so a refusal stated in
            // the body alone is rejected even with a refresh token.
            (400, false, "invalid_token", Bearer, true, S::TokenRejected),
            (403, false, "", ConfiguredHeader, false, S::TokenRejected),
            // A redirect is not followed and says nothing about sign-in.
            (302, true, "", Anonymous, false, S::CheckFailed),
            (307, false, "", Bearer, true, S::CheckFailed),
            (301, false, "", ConfiguredHeader, false, S::CheckFailed),
        ];
        for (i, (code, www, body, auth, refresh, want)) in cases.into_iter().enumerate() {
            let status = classify_probe(&outcome(code, www, body), auth, refresh, 42);
            assert_eq!(status.state, want, "case {i}: HTTP {code} {auth:?}");
            assert_eq!(status.checked_at, Some(42), "case {i}");
            assert!(status.message.is_some(), "case {i}");
        }
    }

    #[test]
    fn a_server_error_never_asks_for_sign_in() {
        for code in [500, 502, 503, 504] {
            for auth in [ProbeAuth::Anonymous, ProbeAuth::Bearer, ProbeAuth::ConfiguredHeader] {
                let status = classify_probe(&outcome(code, true, ""), auth, false, 0);
                assert_ne!(status.state, S::SignInNeeded);
            }
        }
        assert_eq!(unreachable_status("timed out", 7).state, S::Unreachable);
    }

    #[test]
    fn an_error_body_is_shown_in_the_message() {
        let status = classify_probe(&outcome(500, false, "upstream down"), ProbeAuth::Anonymous, false, 0);
        assert!(status.message.unwrap().contains("upstream down"));
    }

    #[test]
    fn authorization_header_is_found_in_any_case() {
        let with = serde_json::json!({ "headers": { "AUTHORIZATION": "Bearer x" } });
        let other = serde_json::json!({ "headers": { "X-Api-Key": "x" } });
        assert!(has_authorization_header(&with));
        assert!(!has_authorization_header(&other));
        assert!(!has_authorization_header(&serde_json::json!({})));
    }

    #[test]
    fn any_configured_header_is_sent() {
        let api_key = serde_json::json!({ "headers": { "X-Api-Key": "k", "X-Other": "o" } });
        assert!(has_configured_headers(&api_key));
        assert!(!has_configured_headers(&serde_json::json!({ "headers": {} })));
        assert!(!has_configured_headers(&serde_json::json!({})));

        let headers = fill_configured_headers(&api_key).expect("headers");
        assert_eq!(headers.get("x-api-key").unwrap(), "k");
        assert_eq!(headers.get("x-other").unwrap(), "o");
    }

    #[test]
    fn header_references_fill_only_from_the_servers_env() {
        let config = serde_json::json!({
            "headers": { "X-Api-Key": "${API_KEY}" },
            "env": { "API_KEY": "from-env" }
        });
        let headers = fill_configured_headers(&config).expect("headers");
        assert_eq!(headers.get("x-api-key").unwrap(), "from-env");

        // HOME is set in this process, and must not be sent to a server.
        assert!(std::env::var("HOME").is_ok());
        let leaky = serde_json::json!({ "headers": { "Authorization": "Bearer ${HOME}" } });
        let err = fill_configured_headers(&leaky).expect_err("not filled from the process");
        assert!(err.starts_with("Not checked"), "{err}");
        assert!(err.contains("${HOME}"), "{err}");

        assert!(headers_reference_env(&leaky));
        assert!(!headers_reference_env(&serde_json::json!({ "headers": { "A": "plain" } })));
    }

    #[test]
    fn stored_headers_are_decrypted_before_they_are_sent() {
        let home = tempfile::tempdir().expect("tempdir");
        crate::core::with_test_home(home.path().to_path_buf(), || {
            let config = serde_json::json!({
                "type": "http", "url": "https://e.com/mcp",
                "headers": { "X-Key": "plain-key", "Authorization": "Basic abc", "X-Shell": "${ONLY_IN_THE_SHELL}" }
            });
            crate::core::save_mcp_server_config("encrypted", &config.to_string()).expect("save");
            let raw = crate::core::read_raw_mcp_server_config("encrypted").expect("read").expect("stored");
            assert!(!raw.to_string().contains("plain-key"), "the literal header is encrypted at rest");

            let unset = configured_headers("encrypted", &raw).expect_err("a reference to the shell");
            assert!(unset.contains("ONLY_IN_THE_SHELL") && !unset.contains("plain-key"), "{unset}");

            let headers = proxied_headers("encrypted", &raw, "token").expect("headers");
            assert_eq!(headers["x-key"], "plain-key");
            assert_eq!(headers["authorization"], "Bearer token", "the token wins, as in the proxy");
            assert!(!headers.contains_key("x-shell"));
        });
    }

    #[test]
    fn header_references_are_filled_or_named() {
        let lookup = |var: &str| (var == "TOKEN").then(|| "secret".to_string());
        assert_eq!(fill_header_value("Bearer ${TOKEN}", &lookup), Ok("Bearer secret".to_string()));
        assert_eq!(fill_header_value("plain", &lookup), Ok("plain".to_string()));
        assert_eq!(fill_header_value("Bearer ${MISSING}", &lookup), Err("MISSING".to_string()));
    }

    #[test]
    fn local_status_lists_each_stored_server_without_the_network() {
        let home = tempfile::tempdir().expect("tempdir");
        crate::core::with_test_home(home.path().to_path_buf(), || {
            let save = |name: &str, config: Value| {
                crate::core::save_mcp_server_config(name, &config.to_string()).expect("save");
            };
            let url = "https://local-status.example/mcp";
            save("local-status-missing", serde_json::json!({ "type": "stdio", "command": "no-such-command-xyz" }));
            save("local-status-found", serde_json::json!({ "type": "stdio", "command": "sh" }));
            save("local-status-signed-in", serde_json::json!({ "type": "http", "url": url }));
            save(
                "local-status-key",
                serde_json::json!({ "type": "http", "url": url, "headers": { "Authorization": "Bearer k" } }),
            );
            save("local-status-open", serde_json::json!({ "type": "sse", "url": url }));
            crate::proxy::store_oauth_token("local-status-signed-in", url, "token").expect("token");

            let statuses = list_mcp_server_local_status().expect("statuses");
            let state = |name: &str| statuses.get(name).map(|s| s.state);
            assert_eq!(state("local-status-missing"), Some(S::CommandMissing));
            assert_eq!(state("local-status-found"), None);
            assert_eq!(state("local-status-signed-in"), Some(S::SignedIn));
            assert_eq!(state("local-status-key"), Some(S::ApiKey));
            assert_eq!(state("local-status-open"), None);

            let mut due = connection_checks_due(true).expect("due");
            due.sort();
            assert_eq!(
                due,
                vec!["local-status-key", "local-status-open", "local-status-signed-in"]
            );
        });
    }

    // ── Cache and run guard ──────────────────────────────────────────────

    fn live(state: S, at: u64) -> McpConnectionStatus {
        McpConnectionStatus::live(state, None, at)
    }

    #[test]
    fn cache_reports_missing_and_stale_entries_as_due() {
        let mut cache = StatusCache::default();
        let stale_after = Duration::from_secs(600);
        cache.insert_if_current("fresh", 0, live(S::Open, 1_000));
        cache.insert_if_current("old", 0, live(S::Open, 1_000 - 601));
        cache.insert_if_current("edge", 0, live(S::Open, 1_000 - 600));

        let names = ["fresh", "old", "edge", "new"];
        let due = cache.due(names, 1_000, stale_after, false);
        assert_eq!(due, vec!["old".to_string(), "new".to_string()]);

        let all = cache.due(names, 1_000, stale_after, true);
        assert_eq!(all.len(), 4);

        cache.remove("fresh");
        assert!(cache.due(["fresh"], 1_000, stale_after, false).contains(&"fresh".to_string()));
    }

    #[test]
    fn cache_snapshot_holds_every_result() {
        let mut cache = StatusCache::default();
        cache.insert_if_current("a", 0, live(S::SignedIn, 5));
        cache.insert_if_current("b", 0, live(S::Unreachable, 6));
        let snapshot = cache.snapshot();
        assert_eq!(snapshot.len(), 2);
        assert_eq!(snapshot["a"].state, S::SignedIn);
    }

    #[test]
    fn invalidating_a_server_drops_its_cached_result() {
        let name = "status-invalidate-fixture";
        assert!(remember_connection_status(name, status_generation(name), &live(S::SignedIn, unix_now())));
        assert!(cached_connection_statuses().contains_key(name));
        invalidate_connection_status(name);
        assert!(!cached_connection_statuses().contains_key(name));
    }

    #[test]
    fn a_check_that_started_before_an_invalidation_is_not_kept() {
        let mut cache = StatusCache::default();
        let started = cache.generation("srv");
        cache.remove("srv");
        assert!(!cache.insert_if_current("srv", started, live(S::SignInNeeded, 1)));
        assert!(cache.snapshot().is_empty());
        let now = cache.generation("srv");
        assert!(cache.insert_if_current("srv", now, live(S::SignedIn, 2)));
    }

    #[test]
    fn a_request_during_a_run_joins_it_and_a_later_one_starts_a_run() {
        static RUNS: CheckRuns = CheckRuns::new();
        let run = match admit_connection_check(&RUNS, false) {
            CheckAdmission::Started(run) => run,
            CheckAdmission::Joined { .. } => panic!("nothing was running"),
        };
        let id = run.id();
        match admit_connection_check(&RUNS, true) {
            CheckAdmission::Joined { run_id } => assert_eq!(run_id, id),
            CheckAdmission::Started(_) => panic!("a run is in progress"),
        }
        assert_eq!(RUNS.take_rerun(), Some(true), "the forced request is kept");
        assert_eq!(RUNS.take_rerun(), None);
        drop(run);

        match admit_connection_check(&RUNS, false) {
            CheckAdmission::Started(next) => assert!(next.id() > id),
            CheckAdmission::Joined { .. } => panic!("the first run ended"),
        }
    }

    /// A check that records how many run at once and answers `Open`.
    fn counting_check(
        current: Arc<std::sync::atomic::AtomicUsize>,
        peak: Arc<std::sync::atomic::AtomicUsize>,
        seen: Arc<Mutex<Vec<String>>>,
    ) -> ServerCheck {
        Arc::new(move |name: String| {
            let (current, peak, seen) = (current.clone(), peak.clone(), seen.clone());
            Box::pin(async move {
                let now = current.fetch_add(1, Ordering::SeqCst) + 1;
                peak.fetch_max(now, Ordering::SeqCst);
                seen.lock().unwrap().push(name);
                tokio::time::sleep(Duration::from_millis(20)).await;
                current.fetch_sub(1, Ordering::SeqCst);
                Some(McpConnectionStatus::live(S::Open, None, 1))
            })
        })
    }

    #[tokio::test]
    async fn checks_run_at_most_four_at_a_time() {
        use std::sync::atomic::AtomicUsize;
        let (current, peak) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
        let seen = Arc::new(Mutex::new(Vec::new()));
        let reported = Arc::new(Mutex::new(Vec::new()));
        let names: Vec<String> = (0..10).map(|i| format!("rounds-limit-fixture-{i}")).collect();

        let sink = reported.clone();
        run_connection_checks(
            names.clone(),
            counting_check(current, peak.clone(), seen.clone()),
            Arc::new(move |name: &str, _: &McpConnectionStatus| sink.lock().unwrap().push(name.to_string())),
        )
        .await;

        assert_eq!(peak.load(Ordering::SeqCst), MAX_CONCURRENT_PROBES);
        let mut reported = reported.lock().unwrap().clone();
        reported.sort();
        let mut expected = names;
        expected.sort();
        assert_eq!(reported, expected);
    }

    #[tokio::test]
    async fn a_rerun_requested_during_a_round_runs_before_done() {
        use std::sync::atomic::AtomicUsize;
        static RUNS: CheckRuns = CheckRuns::new();
        let run = RUNS.try_start().expect("start");
        let id = run.id();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let check = counting_check(
            Arc::new(AtomicUsize::new(0)),
            Arc::new(AtomicUsize::new(0)),
            seen.clone(),
        );
        // The first server's check asks for a forced rerun, as a "Check now"
        // during the run would.
        let request: ServerCheck = Arc::new(move |name: String| {
            if name == "rounds-rerun-fixture-a" {
                assert!(matches!(
                    admit_connection_check(&RUNS, true),
                    CheckAdmission::Joined { .. }
                ));
            }
            check(name)
        });
        let due_calls = Arc::new(Mutex::new(Vec::new()));
        let due_log = due_calls.clone();
        let done = Arc::new(Mutex::new(Vec::new()));
        let done_log = done.clone();

        run_connection_check_rounds(
            &RUNS,
            run,
            vec!["rounds-rerun-fixture-a".to_string()],
            request,
            move |force| {
                due_log.lock().unwrap().push(force);
                Ok(vec!["rounds-rerun-fixture-b".to_string()])
            },
            |_: &str, _: &McpConnectionStatus| {},
            move |run_id| done_log.lock().unwrap().push(run_id),
        )
        .await;

        assert_eq!(
            *seen.lock().unwrap(),
            vec!["rounds-rerun-fixture-a".to_string(), "rounds-rerun-fixture-b".to_string()]
        );
        assert_eq!(*due_calls.lock().unwrap(), vec![true], "the rerun keeps the force");
        assert_eq!(*done.lock().unwrap(), vec![id], "one done event, for this run");
        assert!(RUNS.try_start().is_some(), "the run was released");
    }

    #[test]
    fn a_released_run_resumes_only_when_no_other_run_started() {
        static RUNS: CheckRuns = CheckRuns::new();
        let first = RUNS.try_start().expect("start");
        let id = first.id();
        drop(first);
        let other = RUNS.try_start().expect("another run");
        assert!(RUNS.resume(id).is_none());
        drop(other);
        let resumed = RUNS.resume(id).expect("resume");
        assert_eq!(RUNS.current_id(), id);
        drop(resumed);
    }

    #[test]
    fn saving_renaming_and_deleting_a_server_drop_its_status() {
        let home = tempfile::tempdir().expect("tempdir");
        crate::core::with_test_home(home.path().to_path_buf(), || {
            let config = serde_json::json!({ "type": "http", "url": "https://inv.example/mcp" }).to_string();
            let remember = |name: &str| {
                assert!(remember_connection_status(name, status_generation(name), &live(S::Open, 1)));
            };
            let cached = |name: &str| cached_connection_statuses().contains_key(name);

            crate::core::save_mcp_server_config("invalidate-save-fixture", &config).expect("save");
            remember("invalidate-save-fixture");
            crate::core::save_mcp_server_config("invalidate-save-fixture", &config).expect("save again");
            assert!(!cached("invalidate-save-fixture"), "save");

            remember("invalidate-save-fixture");
            remember("invalidate-renamed-fixture");
            crate::core::rename_mcp_server_config("invalidate-save-fixture", "invalidate-renamed-fixture")
                .expect("rename");
            assert!(!cached("invalidate-save-fixture"), "rename, old name");
            assert!(!cached("invalidate-renamed-fixture"), "rename, new name");

            remember("invalidate-renamed-fixture");
            crate::core::delete_mcp_server_config("invalidate-renamed-fixture").expect("delete");
            assert!(!cached("invalidate-renamed-fixture"), "delete");
        });
    }

    #[test]
    fn only_one_run_at_a_time() {
        let guard = CheckRuns::new();
        let first = guard.try_start().expect("first run starts");
        assert!(guard.try_start().is_none(), "a second run is refused");
        drop(first);
        assert!(guard.try_start().is_some(), "a run starts again once the first ends");
    }

    // ── Probe against a local server ────────────────────────────────────

    /// Serve one connection with `response`, after reading the request.
    /// Returns the URL and a handle that yields the request text.
    async fn serve_once(response: &'static str) -> (String, tokio::task::JoinHandle<String>) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("addr");
        let handle = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.expect("accept");
            let request = read_request(&mut stream).await;
            let _ = stream.write_all(response.as_bytes()).await;
            let _ = stream.shutdown().await;
            // Keep reading so a follow-up DELETE on the same connection does
            // not see a reset.
            let mut rest = Vec::new();
            let _ = tokio::time::timeout(Duration::from_millis(200), stream.read_to_end(&mut rest)).await;
            request
        });
        (format!("http://{}/mcp", addr), handle)
    }

    /// Read one HTTP request: headers, then a body of `Content-Length`.
    async fn read_request(stream: &mut tokio::net::TcpStream) -> String {
        use tokio::io::AsyncReadExt;
        let mut buf = Vec::new();
        let mut chunk = [0u8; 4096];
        loop {
            let n = stream.read(&mut chunk).await.unwrap_or(0);
            if n == 0 {
                break;
            }
            buf.extend_from_slice(&chunk[..n]);
            let text = String::from_utf8_lossy(&buf).to_string();
            if let Some(end) = text.find("\r\n\r\n") {
                let length = text[..end]
                    .lines()
                    .find_map(|l| {
                        let (k, v) = l.split_once(':')?;
                        k.eq_ignore_ascii_case("content-length").then(|| v.trim().parse::<usize>().ok())?
                    })
                    .unwrap_or(0);
                if buf.len() >= end + 4 + length {
                    return text;
                }
            }
        }
        String::from_utf8_lossy(&buf).to_string()
    }

    async fn probe(url: &str, headers: HeaderMap) -> Result<ProbeOutcome, String> {
        probe_mcp_endpoint(
            url,
            McpTransport::Http,
            probe_headers(McpTransport::Http, headers),
            Duration::from_millis(500),
        )
        .await
    }

    #[tokio::test]
    async fn probe_reports_a_success_and_sends_initialize() {
        let (url, server) =
            serve_once("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 2\r\n\r\n{}").await;
        let outcome = probe(&url, bearer_header("tok").unwrap()).await.expect("outcome");
        assert_eq!(outcome.status, 200);
        assert!(outcome.body.is_empty());
        let request = server.await.expect("request").to_lowercase();
        assert!(request.starts_with("post /mcp"));
        assert!(request.contains("authorization: bearer tok"));
        assert!(request.contains("\"method\":\"initialize\""));
        assert_eq!(
            classify_probe(&outcome, ProbeAuth::Bearer, false, 0).state,
            S::SignedIn
        );
    }

    #[tokio::test]
    async fn probe_reports_www_authenticate_on_401() {
        let (url, _server) = serve_once(
            "HTTP/1.1 401 Unauthorized\r\nWWW-Authenticate: Bearer resource_metadata=\"x\"\r\nContent-Length: 0\r\n\r\n",
        )
        .await;
        let outcome = probe(&url, HeaderMap::new()).await.expect("outcome");
        assert_eq!(outcome.status, 401);
        assert!(outcome.www_authenticate);
        assert_eq!(
            classify_probe(&outcome, ProbeAuth::Anonymous, false, 0).state,
            S::SignInNeeded
        );
    }

    #[tokio::test]
    async fn probe_reads_the_body_of_a_server_error() {
        let (url, _server) =
            serve_once("HTTP/1.1 500 Internal Server Error\r\nContent-Length: 4\r\n\r\nboom").await;
        let outcome = probe(&url, HeaderMap::new()).await.expect("outcome");
        assert_eq!(outcome.status, 500);
        assert_eq!(outcome.body, "boom");
        assert_eq!(
            classify_probe(&outcome, ProbeAuth::Anonymous, false, 0).state,
            S::CheckFailed
        );
    }

    #[tokio::test]
    async fn probe_closes_the_session_it_opened() {
        use tokio::io::AsyncWriteExt;
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("addr");
        let server = tokio::spawn(async move {
            let mut requests = Vec::new();
            // The probe, then the DELETE. Each may come on its own connection.
            while requests.len() < 2 {
                let accepted = tokio::time::timeout(Duration::from_secs(2), listener.accept()).await;
                let Ok(Ok((mut stream, _))) = accepted else { break };
                loop {
                    let request = read_request(&mut stream).await;
                    if request.is_empty() {
                        break;
                    }
                    let first = requests.is_empty();
                    requests.push(request);
                    let response: &[u8] = if first {
                        b"HTTP/1.1 200 OK\r\nMcp-Session-Id: abc123\r\nContent-Length: 0\r\n\r\n"
                    } else {
                        b"HTTP/1.1 204 No Content\r\n\r\n"
                    };
                    let _ = stream.write_all(response).await;
                    if requests.len() == 2 {
                        break;
                    }
                }
            }
            requests
        });

        let url = format!("http://{}/mcp", addr);
        let outcome = probe(&url, HeaderMap::new()).await.expect("outcome");
        assert_eq!(outcome.session_id.as_deref(), Some("abc123"));

        let requests = server.await.expect("requests");
        assert_eq!(requests.len(), 2, "the probe and a DELETE");
        let delete = requests[1].to_lowercase();
        assert!(delete.starts_with("delete /mcp"), "{delete}");
        assert!(delete.contains("mcp-session-id: abc123"));
    }

    #[tokio::test]
    async fn probe_sends_the_version_its_initialize_agreed_on_the_delete() {
        use tokio::io::AsyncWriteExt;
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("addr");
        // The server agrees 2025-03-26. The probe itself asks for the constant.
        let answer = r#"{"jsonrpc":"2.0","id":"automatic-auth-check","result":{"protocolVersion":"2025-03-26","capabilities":{}}}"#;
        let first_response = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nMcp-Session-Id: abc123\r\nContent-Length: {}\r\n\r\n{}",
            answer.len(),
            answer
        );
        let server = tokio::spawn(async move {
            let mut requests = Vec::new();
            while requests.len() < 2 {
                let accepted = tokio::time::timeout(Duration::from_secs(2), listener.accept()).await;
                let Ok(Ok((mut stream, _))) = accepted else { break };
                loop {
                    let request = read_request(&mut stream).await;
                    if request.is_empty() {
                        break;
                    }
                    let response: Vec<u8> = if requests.is_empty() {
                        first_response.clone().into_bytes()
                    } else {
                        b"HTTP/1.1 204 No Content\r\n\r\n".to_vec()
                    };
                    requests.push(request);
                    let _ = stream.write_all(&response).await;
                    if requests.len() == 2 {
                        break;
                    }
                }
            }
            requests
        });

        let url = format!("http://{}/mcp", addr);
        let outcome = probe(&url, HeaderMap::new()).await.expect("outcome");
        assert_eq!(outcome.session_id.as_deref(), Some("abc123"));

        let requests = server.await.expect("requests");
        assert_eq!(requests.len(), 2, "the probe and a DELETE");
        let initialize = requests[0].to_lowercase();
        assert!(initialize.contains("mcp-protocol-version: 2025-06-18"), "{initialize}");
        let delete = requests[1].to_lowercase();
        assert!(delete.starts_with("delete /mcp"), "{delete}");
        assert!(delete.contains("mcp-protocol-version: 2025-03-26"), "{delete}");
    }

    #[tokio::test]
    async fn probe_of_a_stalled_server_times_out_as_unreachable() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("addr");
        let _server = tokio::spawn(async move {
            let (stream, _) = listener.accept().await.expect("accept");
            // Hold the connection open and never answer.
            tokio::time::sleep(Duration::from_secs(5)).await;
            drop(stream);
        });

        let started = std::time::Instant::now();
        let error = probe(&format!("http://{}/mcp", addr), HeaderMap::new())
            .await
            .expect_err("no answer");
        assert!(started.elapsed() < Duration::from_secs(3));
        assert!(error.contains("did not answer in time"), "{error}");
        assert_eq!(unreachable_status(&error, 0).state, S::Unreachable);
    }

    #[tokio::test]
    async fn probe_does_not_follow_a_redirect() {
        let elsewhere = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let target = format!("http://{}/steal", elsewhere.local_addr().expect("addr"));
        let response: &'static str = Box::leak(
            format!("HTTP/1.1 302 Found\r\nLocation: {target}\r\nContent-Length: 0\r\n\r\n").into_boxed_str(),
        );
        let (url, _server) = serve_once(response).await;

        let outcome = probe(&url, bearer_header("secret").unwrap()).await.expect("outcome");
        assert_eq!(outcome.status, 302);
        let visited = tokio::time::timeout(Duration::from_millis(200), elsewhere.accept()).await;
        assert!(visited.is_err(), "the redirect target was not contacted");
        assert_eq!(
            classify_probe(&outcome, ProbeAuth::Bearer, true, 0).state,
            S::CheckFailed
        );
    }

    #[tokio::test]
    async fn probe_reads_only_the_start_of_an_endless_error_body() {
        use tokio::io::AsyncWriteExt;
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("addr");
        let _server = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.expect("accept");
            read_request(&mut stream).await;
            let _ = stream
                .write_all(b"HTTP/1.1 500 Internal Server Error\r\nContent-Length: 100000000\r\n\r\n")
                .await;
            let chunk = vec![b'x'; 4096];
            while stream.write_all(&chunk).await.is_ok() {
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
        });

        let started = std::time::Instant::now();
        let outcome = probe_mcp_endpoint(
            &format!("http://{}/mcp", addr),
            McpTransport::Http,
            probe_headers(McpTransport::Http, HeaderMap::new()),
            Duration::from_secs(3),
        )
        .await
        .expect("outcome");
        assert_eq!(outcome.status, 500);
        assert_eq!(outcome.body.chars().count(), BODY_SNIPPET_CHARS);
        assert!(started.elapsed() < Duration::from_secs(2), "it stopped reading early");
    }

    #[tokio::test]
    async fn a_failed_probe_does_not_repeat_credentials_in_the_url() {
        let error = probe("http://user:secretpass@127.0.0.1:1/mcp?api_key=topsecret", HeaderMap::new())
            .await
            .expect_err("nothing listens there");
        assert!(!error.contains("secretpass"), "{error}");
        assert!(!error.contains("topsecret"), "{error}");
    }

    #[tokio::test]
    async fn probe_of_a_closed_port_is_an_error() {
        assert!(probe("http://127.0.0.1:1/mcp", HeaderMap::new()).await.is_err());
    }
}
