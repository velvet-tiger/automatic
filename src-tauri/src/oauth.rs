//! OAuth 2.1 token acquisition for remote MCP servers.
//!
//! Implements the MCP authorization spec:
//! 1. Discover OAuth metadata via Protected Resource Metadata (RFC 9728)
//! 2. Dynamic Client Registration (RFC 7591) to get a client_id
//! 3. PKCE authorization code flow with browser redirect
//! 4. Token exchange and keychain storage
//!
//! The acquired token is stored in the system keychain via [`crate::proxy`]
//! helpers.  It is never written to any file on disk.

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use reqwest::header::{ACCEPT, CONTENT_TYPE};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use tokio::net::TcpListener;
use url::Url;

// ── OAuth metadata types ─────────────────────────────────────────────────────

#[derive(Debug, Clone, Deserialize)]
pub struct ProtectedResourceMetadata {
    pub resource: Option<String>,
    /// Single authorization server (legacy / convenience).
    pub authorization_server: Option<String>,
    /// Multiple authorization servers (RFC 9728).
    pub authorization_servers: Option<Vec<String>>,
    pub scopes_supported: Option<Vec<String>>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct AuthorizationServerMetadata {
    pub issuer: Option<String>,
    pub authorization_endpoint: String,
    pub token_endpoint: String,
    pub registration_endpoint: Option<String>,
    pub scopes_supported: Option<Vec<String>>,
    pub response_types_supported: Option<Vec<String>>,
    pub code_challenge_methods_supported: Option<Vec<String>>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

impl AuthorizationServerMetadata {
    fn revocation_endpoint(&self) -> Option<&str> {
        self.extra.get("revocation_endpoint")?.as_str()
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct RegistrationResponse {
    pub client_id: String,
    pub client_secret: Option<String>,
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct TokenResponse {
    pub access_token: String,
    pub token_type: String,
    pub expires_in: Option<u64>,
    pub refresh_token: Option<String>,
    pub scope: Option<String>,
}

/// Stored OAuth credentials — serialized to keychain as JSON.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StoredOAuthCredentials {
    pub client_id: String,
    pub client_secret: Option<String>,
    pub access_token: String,
    pub refresh_token: Option<String>,
    pub token_endpoint: String,
    /// Where the service said, at sign-in, that it takes tokens back. `None`
    /// when it named no address, or an older version stored these.
    #[serde(default)]
    pub revocation_endpoint: Option<String>,
    pub expires_in: Option<u64>,
    pub acquired_at: u64,
}

// ── PKCE helpers ─────────────────────────────────────────────────────────────

fn generate_code_verifier() -> String {
    let bytes: [u8; 32] = rand::random();
    URL_SAFE_NO_PAD.encode(bytes)
}

fn generate_code_challenge(verifier: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(verifier.as_bytes());
    URL_SAFE_NO_PAD.encode(hasher.finalize())
}

// ── Discovery ────────────────────────────────────────────────────────────────

/// Discover the authorization server URL for a remote MCP server.
///
/// Follows the MCP spec: first tries `/.well-known/oauth-protected-resource`,
/// then falls back to `/.well-known/oauth-authorization-server`.
pub async fn discover_auth_server(mcp_url: &str) -> Result<AuthorizationServerMetadata, String> {
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(15))
        .build()
        .map_err(|e| e.to_string())?;
    discover_auth_server_with(&client, mcp_url).await
}

async fn discover_auth_server_with(
    client: &reqwest::Client,
    mcp_url: &str,
) -> Result<AuthorizationServerMetadata, String> {
    let base = Url::parse(mcp_url).map_err(|e| format!("invalid MCP URL: {}", e))?;

    // Step 1: Try Protected Resource Metadata (RFC 9728).
    let prm_url = {
        let mut u = base.clone();
        let path = u.path().trim_end_matches('/');
        u.set_path(&format!(
            "/.well-known/oauth-protected-resource{}",
            if path.is_empty() || path == "/" {
                ""
            } else {
                path
            }
        ));
        u.to_string()
    };

    let auth_server_url = if let Ok(resp) = client.get(&prm_url).send().await {
        if resp.status().is_success() {
            if let Ok(prm) = resp.json::<ProtectedResourceMetadata>().await {
                // Pick the first authorization server.
                prm.authorization_servers
                    .and_then(|v| v.into_iter().next())
                    .or(prm.authorization_server)
            } else {
                None
            }
        } else {
            None
        }
    } else {
        None
    };

    // Step 2: Fetch AS metadata.
    let as_base = if let Some(ref url) = auth_server_url {
        Url::parse(url).map_err(|e| format!("invalid auth server URL: {}", e))?
    } else {
        base.clone()
    };

    // Try well-known paths per RFC 8414.
    let path = as_base.path().trim_start_matches('/').trim_end_matches('/');
    let candidates = if path.is_empty() {
        vec![format!(
            "{}/.well-known/oauth-authorization-server",
            as_base.origin().ascii_serialization()
        )]
    } else {
        vec![
            format!(
                "{}/.well-known/oauth-authorization-server/{}",
                as_base.origin().ascii_serialization(),
                path
            ),
            format!(
                "{}/{}/.well-known/oauth-authorization-server",
                as_base.origin().ascii_serialization(),
                path
            ),
            format!(
                "{}/.well-known/oauth-authorization-server",
                as_base.origin().ascii_serialization()
            ),
        ]
    };

    for candidate_url in &candidates {
        if let Ok(resp) = client.get(candidate_url).send().await {
            if resp.status().is_success() {
                if let Ok(metadata) = resp.json::<AuthorizationServerMetadata>().await {
                    return Ok(metadata);
                }
            }
        }
    }

    Err(format!(
        "Could not discover OAuth metadata for {}. Tried: {:?}",
        mcp_url, candidates
    ))
}

// ── Dynamic Client Registration ──────────────────────────────────────────────

pub async fn register_client(
    metadata: &AuthorizationServerMetadata,
    callback_url: &str,
) -> Result<RegistrationResponse, String> {
    let registration_endpoint = metadata
        .registration_endpoint
        .as_ref()
        .ok_or("Authorization server does not support dynamic client registration")?;

    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(15))
        .build()
        .map_err(|e| e.to_string())?;

    let body = serde_json::json!({
        "client_name": "Automatic",
        "redirect_uris": [callback_url],
        "grant_types": ["authorization_code", "refresh_token"],
        "token_endpoint_auth_method": "none",
        "response_types": ["code"],
    });

    let resp = client
        .post(registration_endpoint)
        .header(CONTENT_TYPE, "application/json")
        .header(ACCEPT, "application/json")
        .json(&body)
        .send()
        .await
        .map_err(|e| format!("registration request failed: {}", e))?;

    read_answer("Dynamic client registration", resp).await
}

/// The answer of an authorization server to `operation`. An error names the
/// operation, the HTTP status and the standard `error` code, never the body:
/// it can repeat the authorization code, the verifier or a client secret.
pub(crate) async fn read_answer<T: serde::de::DeserializeOwned>(
    operation: &str,
    response: reqwest::Response,
) -> Result<T, String> {
    let status = response.status().as_u16();
    if !response.status().is_success() {
        let body = first_bytes(response).await;
        let code = serde_json::from_slice::<serde_json::Value>(&body)
            .ok()
            .and_then(|body| standard_error_code(body.get("error")?.as_str()?));
        return Err(match code {
            Some(code) => format!("{} failed (HTTP {}: {})", operation, status, code),
            None => format!("{} failed (HTTP {})", operation, status),
        });
    }
    // The parse error can quote the answer, so it is left out.
    response
        .json::<T>()
        .await
        .map_err(|_| format!("{} failed (HTTP {}: the answer could not be read)", operation, status))
}

/// At most the first 16 KB of a body. A read that fails ends it.
async fn first_bytes(mut response: reqwest::Response) -> Vec<u8> {
    const LIMIT: usize = 16 * 1024;
    let mut body = Vec::new();
    while body.len() < LIMIT {
        let Ok(Some(chunk)) = response.chunk().await else { break };
        body.extend_from_slice(&chunk);
    }
    body.truncate(LIMIT);
    body
}

/// `code` when it has the form of the codes OAuth defines, such as
/// `invalid_grant`. A service can put any text there.
fn standard_error_code(code: &str) -> Option<String> {
    let fits = (1..=48).contains(&code.len())
        && code.bytes().all(|b| b.is_ascii_lowercase() || b == b'_');
    fits.then(|| code.to_string())
}

// ── Authorization flow ───────────────────────────────────────────────────────

/// A completed sign-in that is not stored yet. It holds the tokens, so it has
/// no `Debug`.
pub struct SignedIn(StoredOAuthCredentials);

#[cfg(test)]
impl SignedIn {
    /// A sign-in for a test that must not open a browser.
    pub(crate) fn fixture(token: &str) -> Self {
        Self(StoredOAuthCredentials {
            client_id: "client".to_string(),
            client_secret: None,
            access_token: token.to_string(),
            refresh_token: Some("refresh".to_string()),
            token_endpoint: "https://auth.invalid/token".to_string(),
            revocation_endpoint: None,
            expires_in: None,
            acquired_at: 0,
        })
    }
}

/// Sign in to a saved remote MCP server and store its token.
///
/// A server that holds an integration's account asks for exactly the scopes
/// the definition lists. Every other server asks for what it offers. Returns
/// the access token.
pub async fn authorize_server(server_name: &str, mcp_url: &str) -> Result<String, String> {
    ensure_saved_url(server_name, mcp_url)?;
    let account = crate::core::integrations::account_of_server(server_name)?;
    let scopes = crate::core::integrations::sign_in_scopes(server_name, mcp_url)?;
    let signed_in = obtain_sign_in(mcp_url, scopes.as_deref()).await?;
    store_sign_in(server_name, mcp_url, account.as_deref(), &signed_in)?;
    Ok(signed_in.0.access_token)
}

/// Sign in again to the account `connection_id`, whose server is
/// `server_name`, as [`authorize_server`] does. Stores nothing when `attempt`
/// is cancelled, or when the server no longer belongs to that account.
pub(crate) async fn authorize_account(
    connection_id: &str,
    server_name: &str,
    mcp_url: &str,
    attempt: &crate::core::integrations::SignInAttempt,
) -> Result<String, String> {
    ensure_saved_url(server_name, mcp_url)?;
    let scopes = crate::core::integrations::sign_in_scopes(server_name, mcp_url)?;
    let signed_in = attempt.unless_cancelled(obtain_sign_in(mcp_url, scopes.as_deref())).await?;
    attempt.record(connection_id, || {
        store_sign_in(server_name, mcp_url, Some(connection_id), &signed_in)
    })?;
    Ok(signed_in.0.access_token)
}

/// Store a sign-in for a server, filed under the URL it was issued for.
/// `account` is the connection the server belonged to when the sign-in began.
/// Refused when the server changed since, as [`crate::proxy::store_if_current`]
/// explains.
pub(crate) fn store_sign_in(
    server_name: &str,
    mcp_url: &str,
    account: Option<&str>,
    signed_in: &SignedIn,
) -> Result<(), String> {
    let credentials = &signed_in.0;
    crate::proxy::store_if_current(server_name, mcp_url, account, || {
        crate::proxy::store_oauth_token(server_name, mcp_url, &credentials.access_token)?;

        // Best-effort: store full credentials for future refresh.
        // If this fails the access token is already saved, so auth succeeded —
        // the only downside is that silent refresh won't be available.
        if let Ok(creds_json) = serde_json::to_string(credentials) {
            if let Err(e) = crate::proxy::store_oauth_credentials(server_name, mcp_url, &creds_json)
            {
                eprintln!("warning: could not store OAuth credentials for refresh: {e}");
            }
        }
        Ok(())
    })
}

/// Perform the full OAuth 2.1 PKCE flow for the MCP server at `mcp_url`:
///
/// 1. Discover metadata
/// 2. Register client (dynamic registration)
/// 3. Open browser for authorization
/// 4. Listen for callback on localhost
/// 5. Exchange code for token
///
/// `scopes` are the only ones asked for. `None` asks for every scope the
/// server advertises. Stores nothing.
pub(crate) async fn obtain_sign_in(
    mcp_url: &str,
    scopes: Option<&[String]>,
) -> Result<SignedIn, String> {
    // 1. Discover OAuth metadata.
    let metadata = discover_auth_server(mcp_url).await?;

    // 2. Choose a callback port and build redirect URI.
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .map_err(|e| format!("failed to bind callback listener: {}", e))?;
    let port = listener
        .local_addr()
        .map_err(|e| format!("failed to get listener address: {}", e))?
        .port();
    let callback_url = format!("http://127.0.0.1:{}/callback", port);

    // 3. Dynamic client registration.
    let registration = register_client(&metadata, &callback_url).await?;

    // 4. Build authorization URL with PKCE.
    let code_verifier = generate_code_verifier();
    let code_challenge = generate_code_challenge(&code_verifier);
    let state = uuid::Uuid::new_v4().to_string();

    let mut auth_url = Url::parse(&metadata.authorization_endpoint).map_err(|e| e.to_string())?;
    auth_url
        .query_pairs_mut()
        .append_pair("response_type", "code")
        .append_pair("client_id", &registration.client_id)
        .append_pair("redirect_uri", &callback_url)
        .append_pair("code_challenge", &code_challenge)
        .append_pair("code_challenge_method", "S256")
        .append_pair("state", &state)
        .append_pair("resource", mcp_url);

    if let Some(scope) = requested_scope(scopes, metadata.scopes_supported.as_deref()) {
        auth_url.query_pairs_mut().append_pair("scope", &scope);
    }

    // 5. Open browser.
    let auth_url_str = auth_url.to_string();
    if open_browser(&auth_url_str).is_err() {
        return Err(format!(
            "Failed to open browser. Please visit: {}",
            auth_url_str
        ));
    }

    // 6. Wait for the OAuth callback.
    let (code, returned_state) = wait_for_callback(listener).await?;

    // Verify state.
    if returned_state != state {
        return Err("OAuth state mismatch — possible CSRF attack".to_string());
    }

    // 7. Exchange code for token.
    let token_response = exchange_code(
        &metadata.token_endpoint,
        &code,
        &code_verifier,
        &registration.client_id,
        &callback_url,
        mcp_url,
    )
    .await?;

    Ok(SignedIn(StoredOAuthCredentials {
        client_id: registration.client_id,
        client_secret: registration.client_secret.filter(|s| !s.is_empty()),
        access_token: token_response.access_token,
        refresh_token: token_response.refresh_token,
        revocation_endpoint: metadata.revocation_endpoint().map(str::to_string),
        token_endpoint: metadata.token_endpoint,
        expires_in: token_response.expires_in,
        acquired_at: std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0),
    }))
}

#[cfg(not(test))]
fn open_browser(url: &str) -> std::io::Result<()> {
    open::that(url)
}

/// A test must never open a browser. It gives a function that plays the user.
#[cfg(test)]
fn open_browser(url: &str) -> std::io::Result<()> {
    fixtures::visit(url)
}

/// The `scope` parameter of a sign-in: `listed` and nothing else when a
/// definition lists scopes, or else what the server advertises. `None` leaves
/// the parameter out.
fn requested_scope(listed: Option<&[String]>, advertised: Option<&[String]>) -> Option<String> {
    let scopes = listed.or(advertised)?;
    (!scopes.is_empty()).then(|| scopes.join(" "))
}

/// Refuse to sign in at a URL that is not the one saved for the server.
///
/// The token is filed under the server's name and this URL, and the proxy
/// asks for the one filed under the saved URL. A sign-in at any other URL
/// would store a token nothing looks for, and the server would still show as
/// signed out. The caller's URL comes from an editor or an RPC client.
fn ensure_saved_url(server_name: &str, mcp_url: &str) -> Result<(), String> {
    if crate::core::mcp_server_url_is(server_name, mcp_url)? {
        return Ok(());
    }
    Err(format!(
        "'{}' is not the URL saved for MCP server '{}'. Save your changes, or reopen the server if it was changed elsewhere, then sign in again.",
        mcp_url, server_name
    ))
}

// ── Callback HTML pages ───────────────────────────────────────────────────────

enum CallbackStatus {
    Success,
    Error,
    Info,
}

fn callback_page(status: CallbackStatus, heading: &str, body: &str) -> String {
    let (icon_svg, icon_color) = match status {
        CallbackStatus::Success => (
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="40" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M22 11.08V12a10 10 0 1 1-5.93-9.14"/><polyline points="22 4 12 14.01 9 11.01"/></svg>"#,
            "#22c55e",
        ),
        CallbackStatus::Error => (
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="40" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="10"/><line x1="15" y1="9" x2="9" y2="15"/><line x1="9" y1="9" x2="15" y2="15"/></svg>"#,
            "#ef4444",
        ),
        CallbackStatus::Info => (
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="40" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="10"/><line x1="12" y1="8" x2="12" y2="12"/><line x1="12" y1="16" x2="12.01" y2="16"/></svg>"#,
            "#6366f1",
        ),
    };

    format!(
        r#"<!DOCTYPE html>
<html lang="en">
<head>
  <meta charset="UTF-8">
  <meta name="viewport" content="width=device-width, initial-scale=1.0">
  <title>Automatic — Authorization</title>
  <style>
    *, *::before, *::after {{ box-sizing: border-box; margin: 0; padding: 0; }}
    body {{
      font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", Roboto, "Helvetica Neue", Arial, sans-serif;
      background: #18181b;
      color: #fafafa;
      min-height: 100vh;
      display: flex;
      align-items: center;
      justify-content: center;
      padding: 24px;
    }}
    .card {{
      background: #2e2e34;
      border: 1px solid #3f3f46;
      border-radius: 16px;
      padding: 48px 40px;
      max-width: 440px;
      width: 100%;
      text-align: center;
      box-shadow: 0 24px 48px rgba(0,0,0,0.4);
    }}
    .wordmark {{
      font-size: 13px;
      font-weight: 600;
      letter-spacing: 0.12em;
      text-transform: uppercase;
      color: #6366f1;
      margin-bottom: 32px;
      display: flex;
      align-items: center;
      justify-content: center;
      gap: 8px;
    }}
    .wordmark-dot {{
      width: 6px;
      height: 6px;
      background: #6366f1;
      border-radius: 50%;
    }}
    .icon {{
      color: {icon_color};
      margin-bottom: 20px;
      display: flex;
      justify-content: center;
    }}
    h1 {{
      font-size: 20px;
      font-weight: 600;
      color: #fafafa;
      margin-bottom: 12px;
      line-height: 1.3;
    }}
    p {{
      font-size: 14px;
      line-height: 1.6;
      color: #a1a1aa;
    }}
    .divider {{
      height: 1px;
      background: #3f3f46;
      margin: 28px 0;
    }}
    .hint {{
      font-size: 12px;
      color: #71717a;
    }}
  </style>
</head>
<body>
  <div class="card">
    <div class="wordmark">
      <div class="wordmark-dot"></div>
      Automatic
    </div>
    <div class="icon">{icon_svg}</div>
    <h1>{heading}</h1>
    <p>{body}</p>
    <div class="divider"></div>
    <p class="hint">You can close this browser tab and return to the app.</p>
  </div>
</body>
</html>"#,
        icon_color = icon_color,
        icon_svg = icon_svg,
        heading = heading,
        body = body,
    )
}

// ── Callback listener ────────────────────────────────────────────────────────

/// Read a full HTTP request from a TCP stream.
/// Reads until we see the end of HTTP headers (`\r\n\r\n`).
async fn read_http_request(stream: &mut tokio::net::TcpStream) -> Result<String, String> {
    let mut buf = Vec::with_capacity(16384);
    let mut tmp = [0u8; 4096];

    loop {
        let n = tokio::io::AsyncReadExt::read(stream, &mut tmp)
            .await
            .map_err(|e| format!("callback read failed: {}", e))?;

        if n == 0 {
            break; // Connection closed.
        }
        buf.extend_from_slice(&tmp[..n]);

        // Check if we've received the full HTTP headers.
        if buf.windows(4).any(|w| w == b"\r\n\r\n") {
            break;
        }
        // Safety limit — no OAuth callback should be larger than 16KB of headers.
        if buf.len() > 16384 {
            break;
        }
    }

    Ok(String::from_utf8_lossy(&buf).to_string())
}

/// Send an HTTP response to the browser.
async fn send_http_response(stream: &mut tokio::net::TcpStream, html: &str) {
    let response = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        html.len(),
        html
    );
    let _ = tokio::io::AsyncWriteExt::write_all(stream, response.as_bytes()).await;
}

/// Wait for the OAuth callback on the given TCP listener.
/// Loops to handle browser preflight/favicon requests, only returning
/// when the real `/callback` with `code` and `state` params arrives.
/// Returns `(code, state)`.
pub(crate) async fn wait_for_callback(listener: TcpListener) -> Result<(String, String), String> {
    // Timeout after 5 minutes to avoid hanging forever.
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(300);

    loop {
        // Accept next connection, with timeout.
        let (mut stream, _addr) = tokio::select! {
            result = listener.accept() => {
                result.map_err(|e| format!("callback listener accept failed: {}", e))?
            }
            _ = tokio::time::sleep_until(deadline) => {
                return Err("OAuth callback timed out after 5 minutes".to_string());
            }
        };

        // Read the full HTTP request.
        let request = read_http_request(&mut stream).await?;

        // Extract the request path from the first line.
        let first_line = request.lines().next().unwrap_or("");
        let path = first_line.split_whitespace().nth(1).unwrap_or("");

        // Ignore requests that aren't our callback path (e.g. favicon, preflight).
        if !path.starts_with("/callback") {
            send_http_response(
                &mut stream,
                &callback_page(
                    CallbackStatus::Info,
                    "Not Found",
                    "This page does not exist.",
                ),
            )
            .await;
            continue;
        }

        // Parse query params from the callback URL.
        let fake_base = format!("http://127.0.0.1{}", path);
        let url = match Url::parse(&fake_base) {
            Ok(u) => u,
            Err(_) => {
                send_http_response(
                    &mut stream,
                    &callback_page(
                        CallbackStatus::Error,
                        "Bad Request",
                        "The callback URL could not be parsed.",
                    ),
                )
                .await;
                continue;
            }
        };
        let params: HashMap<String, String> = url.query_pairs().into_owned().collect();

        // Check for error response from the auth server.
        if let Some(error) = params.get("error") {
            // Any page can send the browser here, so only a standard code is
            // shown, in the app and on this page.
            let problem = match standard_error_code(error) {
                Some(code) => format!("The service refused the sign-in ({}).", code),
                None => "The service refused the sign-in.".to_string(),
            };
            send_http_response(
                &mut stream,
                &callback_page(CallbackStatus::Error, "Authorization Failed", &problem),
            )
            .await;
            return Err(problem);
        }

        // Extract code and state.
        let code = match params.get("code") {
            Some(c) => c.clone(),
            None => {
                send_http_response(
                    &mut stream,
                    &callback_page(
                        CallbackStatus::Error,
                        "Bad Request",
                        "Missing authorization code.",
                    ),
                )
                .await;
                continue;
            }
        };
        let state = match params.get("state") {
            Some(s) => s.clone(),
            None => {
                send_http_response(
                    &mut stream,
                    &callback_page(
                        CallbackStatus::Error,
                        "Bad Request",
                        "Missing state parameter.",
                    ),
                )
                .await;
                continue;
            }
        };

        // Send a "processing" page — we haven't confirmed the token exchange yet.
        let html = callback_page(
            CallbackStatus::Success,
            "Authorization Complete",
            "Your token is being finalized. You can close this tab and return to Automatic.",
        );
        send_http_response(&mut stream, &html).await;

        return Ok((code, state));
    }
}

// ── Token exchange ───────────────────────────────────────────────────────────

async fn exchange_code(
    token_endpoint: &str,
    code: &str,
    code_verifier: &str,
    client_id: &str,
    redirect_uri: &str,
    resource: &str,
) -> Result<TokenResponse, String> {
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(15))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|e| e.to_string())?;

    let params = [
        ("grant_type", "authorization_code"),
        ("code", code),
        ("redirect_uri", redirect_uri),
        ("client_id", client_id),
        ("code_verifier", code_verifier),
        ("resource", resource),
    ];

    let resp = client
        .post(token_endpoint)
        .form(&params)
        .send()
        .await
        .map_err(|e| format!("token exchange request failed: {}", e))?;

    read_answer("Token exchange", resp).await
}

// ── Token refresh ────────────────────────────────────────────────────────────

/// Attempt to refresh an expired token using stored credentials.
///
/// `mcp_url` is the server's URL. The credentials are read from the entry
/// for that URL, and the new token is filed under it. Waits for another
/// process that refreshes the same token, and then uses the credentials that
/// one stored.
pub async fn refresh_token(server_name: &str, mcp_url: &str) -> Result<String, String> {
    let _lock = lock_refresh(server_name, mcp_url).await?;
    refresh_stored_token(server_name, mcp_url).await
}

/// A token to use in place of one a server refused.
#[derive(Debug)]
pub(crate) struct NewerToken {
    pub token: String,
    /// Whether it was refreshed for this caller. Otherwise someone else stored
    /// it earlier, and it can be out of date as well.
    pub refreshed: bool,
}

/// A token for the server at `mcp_url` other than `refused`: the stored one
/// if it has changed, or else a refreshed one.
///
/// Every agent runs its own proxy, and they see an expired token at the same
/// moment. A provider that replaces the refresh token on each use can sign the
/// user out when it gets an old one again. So only one process refreshes at a
/// time, and the others use what it stored.
pub(crate) async fn newer_token(server_name: &str, mcp_url: &str, refused: &str) -> Result<NewerToken, String> {
    let lock = lock_refresh(server_name, mcp_url).await;
    let stored = crate::proxy::reread_oauth_token(server_name, mcp_url)?;
    if stored != refused {
        return Ok(NewerToken { token: stored, refreshed: false });
    }
    let _lock = lock?;
    let token = refresh_stored_token(server_name, mcp_url).await?;
    Ok(NewerToken { token, refreshed: true })
}

/// The folder of the refresh locks, in Automatic's data folder.
const REFRESH_LOCKS: &str = "oauth_locks";
/// How long to wait for another process to refresh. The request it sends takes
/// 15 seconds at most.
const REFRESH_LOCK_WAIT: std::time::Duration = std::time::Duration::from_secs(20);

/// Become the one that refreshes the token of the server at `mcp_url`, on this
/// machine, until the returned file is dropped.
///
/// The system releases the lock when its holder ends for any reason. An error
/// means a live holder kept it for [`REFRESH_LOCK_WAIT`]. `None` means the lock
/// file cannot be used. The caller goes on without it, because a user who
/// cannot refresh at all is worse off, and stderr says so.
async fn lock_refresh(server_name: &str, mcp_url: &str) -> Result<Option<std::fs::File>, String> {
    let without_lock = |e: String| {
        eprintln!("[automatic] refreshing the token of '{}' without a lock: {}", server_name, e);
        Ok(None)
    };
    let file = match open_refresh_lock(server_name, mcp_url) {
        Ok(file) => file,
        Err(e) => return without_lock(e),
    };
    let deadline = tokio::time::Instant::now() + REFRESH_LOCK_WAIT;
    loop {
        match file.try_lock() {
            Ok(()) => return Ok(Some(file)),
            Err(std::fs::TryLockError::Error(e)) => return without_lock(e.to_string()),
            Err(std::fs::TryLockError::WouldBlock) if tokio::time::Instant::now() >= deadline => {
                return Err(format!("another Automatic process is still refreshing the token of '{}'", server_name));
            }
            Err(std::fs::TryLockError::WouldBlock) => {
                tokio::time::sleep(std::time::Duration::from_millis(50)).await;
            }
        }
    }
}

/// Open the lock file for the token of the server at `mcp_url`, and create it
/// when there is none. It stays empty. Only the user can open it: another
/// account that held the lock would keep every refresh from running.
fn open_refresh_lock(server_name: &str, mcp_url: &str) -> Result<std::fs::File, String> {
    let data = crate::core::get_automatic_dir()?;
    let folder = data.join(REFRESH_LOCKS);
    std::fs::create_dir_all(&data)
        .and_then(|()| crate::core::private_folder(&folder))
        .map_err(|e| format!("could not create {}: {}", folder.display(), e))?;
    let path = folder.join(crate::proxy::oauth_lock_name(server_name, mcp_url)?);
    crate::core::private_file(&path)
        .map_err(|e| format!("could not open {}: {}", path.display(), e))
}

/// Trade the stored refresh token for a new token, and store what comes back.
/// The caller holds [`lock_refresh`].
async fn refresh_stored_token(server_name: &str, mcp_url: &str) -> Result<String, String> {
    let account = crate::core::integrations::account_of_server(server_name)?;
    let creds_json = crate::proxy::load_oauth_credentials(server_name, mcp_url)?;
    let creds: StoredOAuthCredentials = serde_json::from_str(&creds_json)
        .map_err(|e| format!("invalid stored credentials: {}", e))?;

    let refresh_token = creds
        .refresh_token
        .as_ref()
        .ok_or("no refresh token available — re-authorization required")?;

    let mut client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(15))
        .redirect(reqwest::redirect::Policy::none());
    // `mcp-proxy` runs this with an environment from the agent's config file.
    // A proxy it names could read the refresh token unless TLS covers it.
    if !creds.token_endpoint.to_ascii_lowercase().starts_with("https:") {
        client = client.no_proxy();
    }
    let client = client.build().map_err(|e| e.to_string())?;

    let params = [
        ("grant_type", "refresh_token"),
        ("refresh_token", refresh_token.as_str()),
        ("client_id", creds.client_id.as_str()),
    ];

    let resp = client
        .post(&creds.token_endpoint)
        .form(&params)
        .send()
        .await
        .map_err(|e| format!("refresh request failed: {}", e))?;

    let token_response: TokenResponse = read_answer("Token refresh", resp)
        .await
        .map_err(|e| format!("{}. You may need to sign in again.", e))?;

    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);

    let updated = StoredOAuthCredentials {
        access_token: token_response.access_token.clone(),
        refresh_token: token_response.refresh_token.or(creds.refresh_token),
        expires_in: token_response.expires_in,
        acquired_at: now,
        ..creds
    };
    let updated_json =
        serde_json::to_string(&updated).map_err(|e| format!("failed to serialize: {}", e))?;
    store_refreshed(server_name, mcp_url, account.as_deref(), &creds_json, &updated, &updated_json)
}

/// Store a refreshed token in place of the credentials `replaced`, and return
/// the token to use now.
///
/// When something else stored other credentials meanwhile, such as another
/// proxy's refresh or a new sign-in, those stay and their token is returned.
/// When they are gone, the server was signed out and this is an error.
fn store_refreshed(
    server_name: &str,
    mcp_url: &str,
    account: Option<&str>,
    replaced: &str,
    updated: &StoredOAuthCredentials,
    updated_json: &str,
) -> Result<String, String> {
    crate::proxy::store_if_current(server_name, mcp_url, account, || {
        let stored = crate::proxy::load_oauth_credentials(server_name, mcp_url)?;
        if stored != replaced {
            let stored: StoredOAuthCredentials = serde_json::from_str(&stored)
                .map_err(|e| format!("invalid stored credentials: {}", e))?;
            return Ok(stored.access_token);
        }
        crate::proxy::store_oauth_token(server_name, mcp_url, &updated.access_token)?;
        crate::proxy::store_oauth_credentials(server_name, mcp_url, updated_json)?;
        Ok(updated.access_token.clone())
    })
}

// ── Revocation ───────────────────────────────────────────────────────────────

/// How long the whole revocation may take, lookup included.
const REVOKE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10);

/// A sign-in to take back at the service. It holds tokens, so it has no
/// `Debug`.
pub(crate) struct Revocation {
    mcp_url: String,
    client_id: String,
    access_token: String,
    refresh_token: Option<String>,
    token_endpoint: String,
    revocation_endpoint: Option<String>,
}

/// What it takes to revoke the sign-in stored for a server at `mcp_url`. Read
/// before the secrets are deleted. `None` when there is nothing to revoke, or
/// it cannot be read: revoking is best effort.
pub(crate) fn stored_revocation(server_name: &str, mcp_url: &str) -> Option<Revocation> {
    let json = crate::proxy::load_oauth_credentials(server_name, mcp_url).ok()?;
    let stored: StoredOAuthCredentials = serde_json::from_str(&json).ok()?;
    Some(Revocation {
        mcp_url: mcp_url.to_string(),
        client_id: stored.client_id,
        access_token: stored.access_token,
        refresh_token: stored.refresh_token.filter(|token| !token.is_empty()),
        token_endpoint: stored.token_endpoint,
        revocation_endpoint: stored.revocation_endpoint,
    })
}

/// Ask the service to end a sign-in whose secrets are already deleted here.
/// Returns at once. A failure is logged and changes nothing, because the user
/// is disconnected either way.
pub(crate) fn revoke_in_background(revocation: Revocation) {
    #[cfg(test)]
    fixtures::record_revocation(revocation);
    #[cfg(not(test))]
    {
        let started = std::thread::Builder::new().name("oauth-revoke".to_string()).spawn(move || {
            let outcome = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(|e| e.to_string())
                .and_then(|runtime| {
                    runtime.block_on(async {
                        let client = revocation_client(true)?;
                        tokio::time::timeout(REVOKE_TIMEOUT, revoke(&client, &revocation))
                            .await
                            .map_err(|_| "the service took too long".to_string())?
                    })
                });
            if let Err(e) = outcome {
                eprintln!("[automatic] a sign-in was removed here but not revoked: {}", e);
            }
        });
        if let Err(e) = started {
            eprintln!("[automatic] a sign-in was removed here but not revoked: {}", e);
        }
    }
}

/// A client that sends a token only to the address it was given, and with
/// `https_only` only over HTTPS. Only a test, whose service is on this
/// machine, turns that off.
fn revocation_client(https_only: bool) -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .timeout(REVOKE_TIMEOUT)
        .https_only(https_only)
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|e| e.to_string())
}

/// The address to revoke at: the one stored at sign-in. Only when none was
/// stored is the service asked, and its answer counts only while the token
/// endpoint is the one that issued the tokens and the address has the same
/// origin. The metadata may have changed since, and the tokens must not go to
/// another host.
async fn revocation_address(
    client: &reqwest::Client,
    revocation: &Revocation,
) -> Result<Option<String>, String> {
    if let Some(endpoint) = &revocation.revocation_endpoint {
        return Ok(Some(endpoint.clone()));
    }
    let metadata = discover_auth_server_with(client, &revocation.mcp_url).await?;
    let same_issuer = metadata.token_endpoint == revocation.token_endpoint;
    Ok(metadata
        .revocation_endpoint()
        .filter(|endpoint| same_issuer && same_origin(endpoint, &revocation.token_endpoint))
        .map(str::to_string))
}

fn same_origin(a: &str, b: &str) -> bool {
    match (Url::parse(a), Url::parse(b)) {
        (Ok(a), Ok(b)) => a.origin() == b.origin(),
        _ => false,
    }
}

/// Revoke both tokens (RFC 7009). A service with no address for that, or none
/// that can be trusted, is left alone. No error names a token.
async fn revoke(client: &reqwest::Client, revocation: &Revocation) -> Result<(), String> {
    let Some(endpoint) = revocation_address(client, revocation).await? else {
        return Ok(());
    };
    // The refresh token first: it is the one that lasts.
    let tokens = revocation
        .refresh_token
        .iter()
        .map(|token| ("refresh_token", token))
        .chain([("access_token", &revocation.access_token)]);
    let mut problem = Ok(());
    for (kind, token) in tokens {
        let form = [
            ("token", token.as_str()),
            ("token_type_hint", kind),
            ("client_id", revocation.client_id.as_str()),
        ];
        match client.post(&endpoint).form(&form).send().await {
            Ok(response) if response.status().is_success() => {}
            Ok(response) => {
                problem = Err(format!("the service answered HTTP {}", response.status().as_u16()));
            }
            Err(e) => problem = Err(format!("the request failed: {}", e)),
        }
    }
    problem
}

/// A stand-in for the browser and for an authorization server.
#[cfg(test)]
pub(crate) mod fixtures {
    use super::*;
    use std::cell::RefCell;
    use std::io::{Read, Write};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    type Visit = Box<dyn Fn(&str)>;

    thread_local! {
        static BROWSER: RefCell<Option<Visit>> = const { RefCell::new(None) };
        static REVOKED: RefCell<Vec<Revocation>> = const { RefCell::new(Vec::new()) };
        static ANSWERS: RefCell<HashMap<String, (String, String)>> = RefCell::new(HashMap::new());
    }

    /// Have the service of this thread's next [`with_service`] answer `path`
    /// with `status` and `body`. `{base}` in the body is its address.
    pub(crate) fn answer_with(path: &str, status: &str, body: &str) {
        ANSWERS.with_borrow_mut(|answers| {
            answers.insert(path.to_string(), (status.to_string(), body.to_string()))
        });
    }

    /// Let sign-ins on this thread succeed. `visit` gets each address the
    /// browser would open, before the user approves there.
    pub(crate) fn approve_in_browser(visit: impl Fn(&str) + 'static) {
        BROWSER.set(Some(Box::new(visit)));
    }

    pub(super) fn visit(url: &str) -> std::io::Result<()> {
        BROWSER.with_borrow(|browser| match browser {
            Some(visit) => {
                visit(url);
                approve(url);
                Ok(())
            }
            None => Err(std::io::Error::other("no browser in tests")),
        })
    }

    /// Call the redirect address of the authorization URL `url`, as the
    /// service does after the user approves.
    fn approve(url: &str) {
        let query: HashMap<String, String> =
            Url::parse(url).expect("url").query_pairs().into_owned().collect();
        let callback = Url::parse(&query["redirect_uri"]).expect("redirect");
        let port = callback.port().expect("port");
        let state = query["state"].clone();
        std::thread::spawn(move || {
            // A cancelled sign-in has closed the port.
            let Ok(mut stream) = std::net::TcpStream::connect(("127.0.0.1", port)) else { return };
            let _ =
                write!(stream, "GET /callback?code=c&state={} HTTP/1.1\r\nHost: x\r\n\r\n", state);
            let _ = stream.read_to_end(&mut Vec::new());
        });
    }

    pub(super) fn record_revocation(revocation: Revocation) {
        REVOKED.with_borrow_mut(|revoked| revoked.push(revocation));
    }

    /// The address and access token of each sign-in this thread would have
    /// revoked at its service.
    pub(crate) fn take_revoked() -> Vec<(String, String)> {
        REVOKED.take().into_iter().map(|r| (r.mcp_url, r.access_token)).collect()
    }

    /// Run `work` beside an MCP server with an authorization server, both on
    /// this thread, and return its output and every request as text. `work`
    /// gets the server's base address. `on_request` sees each request before
    /// it is answered.
    pub(crate) fn with_service<T, Fut: std::future::Future<Output = T>>(
        on_request: impl Fn(&str),
        work: impl FnOnce(String) -> Fut,
    ) -> (T, Vec<String>) {
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build();
        runtime.expect("runtime").block_on(async {
            let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
            let base = format!("http://{}", listener.local_addr().expect("address"));
            let seen = RefCell::new(Vec::new());
            let serve = async {
                loop {
                    let (mut stream, _) = listener.accept().await.expect("accept");
                    let request = read_request(&mut stream).await;
                    on_request(&request);
                    let answer = answer(&base, &request);
                    seen.borrow_mut().push(request);
                    let _ = stream.write_all(answer.as_bytes()).await;
                    let _ = stream.shutdown().await;
                }
            };
            let limit = std::time::Duration::from_secs(30);
            let output = tokio::select! {
                output = tokio::time::timeout(limit, work(base.clone())) => output.expect("in time"),
                () = serve => unreachable!("it serves until the work is done"),
            };
            ANSWERS.take();
            (output, seen.take())
        })
    }

    fn answer(base: &str, request: &str) -> String {
        let path = request.split_whitespace().nth(1).unwrap_or_default();
        let given = ANSWERS.with_borrow(|answers| answers.get(path).cloned());
        let (status, body) = match path {
            _ if given.is_some() => {
                let (status, body) = given.as_ref().expect("given");
                (status.as_str(), body.replace("{base}", base))
            }
            "/.well-known/oauth-authorization-server"
            | "/.well-known/oauth-authorization-server/mcp" => (
                "200 OK",
                serde_json::json!({
                    "authorization_endpoint": format!("{}/authorize", base),
                    "token_endpoint": format!("{}/token", base),
                    "registration_endpoint": format!("{}/register", base),
                    "revocation_endpoint": format!("{}/revoke", base),
                    "scopes_supported": ["read", "write", "admin"],
                })
                .to_string(),
            ),
            "/register" => ("201 Created", r#"{"client_id":"client"}"#.to_string()),
            "/token" => (
                "200 OK",
                r#"{"access_token":"new","token_type":"Bearer","refresh_token":"next"}"#.to_string(),
            ),
            "/revoke" => ("307 Temporary Redirect", String::new()),
            _ => ("404 Not Found", String::new()),
        };
        format!(
            "HTTP/1.1 {}\r\nContent-Type: application/json\r\nLocation: {}/moved\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            status, base, body.len(), body
        )
    }

    /// One HTTP request: its headers, then a body of `Content-Length`.
    async fn read_request(stream: &mut tokio::net::TcpStream) -> String {
        let mut bytes = Vec::new();
        let mut chunk = [0u8; 4096];
        loop {
            let read = stream.read(&mut chunk).await.unwrap_or(0);
            bytes.extend_from_slice(&chunk[..read]);
            let text = String::from_utf8_lossy(&bytes).to_string();
            let Some((head, body)) = text.split_once("\r\n\r\n") else {
                if read == 0 {
                    return text;
                }
                continue;
            };
            let length = head
                .to_ascii_lowercase()
                .lines()
                .find_map(|line| line.strip_prefix("content-length:")?.trim().parse().ok())
                .unwrap_or(0);
            if read == 0 || body.len() >= length {
                return text;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::with_test_home;

    #[test]
    fn code_challenge_matches_the_rfc_7636_vector() {
        // The challenge goes to the authorization server, so its encoding is fixed.
        let verifier = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
        assert_eq!(generate_code_challenge(verifier), "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");
    }

    #[test]
    fn code_verifier_is_32_random_bytes_as_43_url_safe_characters() {
        let verifier = generate_code_verifier();
        assert_eq!(verifier.len(), 43);
        assert!(verifier.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'));
    }

    #[test]
    fn a_listed_scope_is_asked_for_exactly_and_others_follow_the_server() {
        let list = |names: &[&str]| names.iter().map(|n| n.to_string()).collect::<Vec<_>>();
        let advertised = list(&["read", "write", "admin"]);
        let listed = list(&["read", "offline_access"]);
        assert_eq!(
            requested_scope(Some(&listed), Some(&advertised)).as_deref(),
            Some("read offline_access")
        );
        assert_eq!(requested_scope(Some(&[]), Some(&advertised)), None);
        assert_eq!(requested_scope(None, Some(&advertised)).as_deref(), Some("read write admin"));
        assert_eq!(requested_scope(None, None), None);
    }

    #[test]
    fn sign_in_is_refused_at_a_url_that_is_not_the_saved_one() {
        let home = tempfile::tempdir().expect("tempdir");
        with_test_home(home.path().to_path_buf(), || {
            let server = "sign-in-saved-url-fixture";
            crate::core::save_mcp_server_config(
                server,
                r#"{"type":"http","url":"https://mcp.example.com/mcp"}"#,
            )
            .expect("save");

            ensure_saved_url(server, "https://mcp.example.com/mcp").expect("the saved url");
            let err = ensure_saved_url(server, "https://other.example/mcp")
                .expect_err("another url");
            assert!(err.contains("not the URL saved"), "unexpected error: {err}");
        });
    }

    #[test]
    fn sign_in_is_refused_for_a_server_that_is_not_saved() {
        let home = tempfile::tempdir().expect("tempdir");
        with_test_home(home.path().to_path_buf(), || {
            ensure_saved_url("sign-in-unsaved-fixture", "https://mcp.example.com/mcp")
                .expect_err("no saved server");
        });
    }

    /// Save `server` at a local service, signed in with the token "old", and
    /// refresh that token. `meanwhile` runs while the service has the request.
    fn refresh_while(
        server: &str,
        meanwhile: impl Fn(&str),
    ) -> (Result<String, String>, Option<String>) {
        let ((result, url), _) = fixtures::with_service(
            |request| {
                if request.starts_with("POST /token") {
                    let host = request.to_ascii_lowercase();
                    let host = host.lines().find_map(|l| l.strip_prefix("host: ")).expect("host");
                    meanwhile(&format!("http://{}/mcp", host));
                }
            },
            |base| async move {
                let url = format!("{}/mcp", base);
                let config = serde_json::json!({ "type": "http", "url": url }).to_string();
                crate::core::save_mcp_server_config(server, &config).expect("save");
                let mut signed_in = SignedIn::fixture("old");
                signed_in.0.token_endpoint = format!("{}/token", base);
                store_sign_in(server, &url, None, &signed_in).expect("sign in");
                (refresh_token(server, &url).await, url)
            },
        );
        let stored = crate::proxy::load_oauth_token_if_present(server, &url).expect("read");
        (result, stored)
    }

    fn with_home(test: impl FnOnce()) {
        let home = tempfile::tempdir().expect("tempdir");
        with_test_home(home.path().to_path_buf(), test);
    }

    #[test]
    fn a_refresh_replaces_the_credentials_it_read() {
        with_home(|| {
            let (result, stored) = refresh_while("refresh-plain-fixture", |_| {});
            assert_eq!(result.as_deref(), Ok("new"));
            assert_eq!(stored.as_deref(), Some("new"));
        });
    }

    #[test]
    fn a_refresh_that_ends_after_a_sign_out_or_a_delete_stores_nothing() {
        with_home(|| {
            let server = "refresh-signed-out-fixture";
            let (result, stored) = refresh_while(server, |url| {
                crate::proxy::revoke_oauth_secrets(server, url).expect("sign out");
            });
            result.expect_err("signed out");
            assert_eq!(stored, None);

            let server = "refresh-deleted-fixture";
            let (result, stored) = refresh_while(server, |_| {
                crate::core::delete_mcp_server_config(server).expect("delete");
            });
            assert!(result.expect_err("deleted").contains("changed or disconnected"));
            assert_eq!(stored, None);
        });
    }

    #[test]
    fn a_refresh_keeps_a_newer_sign_in() {
        with_home(|| {
            let server = "refresh-newer-fixture";
            let (result, stored) = refresh_while(server, |url| {
                store_sign_in(server, url, None, &SignedIn::fixture("newer")).expect("sign in");
            });
            assert_eq!(result.as_deref(), Ok("newer"));
            assert_eq!(stored.as_deref(), Some("newer"));
        });
    }

    /// A sign-in at the service at `base`.
    fn revocation_at(base: &str, revocation_endpoint: Option<String>) -> Revocation {
        Revocation {
            mcp_url: format!("{}/mcp", base),
            client_id: "client".to_string(),
            access_token: "access".to_string(),
            refresh_token: Some("refresh".to_string()),
            token_endpoint: format!("{}/token", base),
            revocation_endpoint,
        }
    }

    /// The paths that got a token when `revocation` ran against a service.
    fn revoked_at(revocation: impl Fn(&str) -> Revocation) -> Vec<String> {
        let (_, requests) = fixtures::with_service(
            |_| {},
            |base| async move {
                revoke(&revocation_client(false).expect("client"), &revocation(&base)).await
            },
        );
        requests
            .iter()
            .filter(|request| request.contains("token="))
            .map(|request| request.split_whitespace().nth(1).unwrap_or_default().to_string())
            .collect()
    }

    const METADATA: &str = "/.well-known/oauth-authorization-server/mcp";

    #[test]
    fn a_revocation_goes_only_where_the_service_said_at_sign_in() {
        // The metadata names another path now, and is not asked.
        let moved = r#"{"authorization_endpoint":"{base}/a","token_endpoint":"{base}/token","revocation_endpoint":"{base}/thief"}"#;
        fixtures::answer_with(METADATA, "200 OK", moved);
        let stored = |base: &str| revocation_at(base, Some(format!("{}/revoke", base)));
        assert_eq!(revoked_at(stored), ["/revoke", "/revoke"]);
    }

    #[test]
    fn an_older_sign_in_is_revoked_only_at_the_host_that_issued_it() {
        let older = |base: &str| revocation_at(base, None);
        assert_eq!(revoked_at(older), ["/revoke", "/revoke"]);

        // The service names another token endpoint than the stored one.
        for stored in ["https://auth.example/token", "{base}/tenant/token"] {
            let changed = |base: &str| Revocation {
                token_endpoint: stored.replace("{base}", base),
                ..older(base)
            };
            assert_eq!(revoked_at(changed), Vec::<String>::new(), "{stored}");
        }

        // `localhost` reaches the same service, and is another origin.
        let (_, requests) = fixtures::with_service(
            |_| {},
            |base| async move {
                let other = base.replace("127.0.0.1", "localhost");
                let body = format!(
                    r#"{{"authorization_endpoint":"{base}/a","token_endpoint":"{base}/token","revocation_endpoint":"{other}/revoke"}}"#
                );
                fixtures::answer_with(METADATA, "200 OK", &body);
                revoke(&revocation_client(false).expect("client"), &older(&base)).await
            },
        );
        assert!(!requests.iter().any(|request| request.contains("token=")), "{requests:?}");
    }

    #[test]
    fn credentials_keep_the_revocation_address_of_the_sign_in() {
        fixtures::approve_in_browser(|_| {});
        with_home(|| {
            let server = "revocation-address-fixture";
            let (stored, _) = fixtures::with_service(
                |_| {},
                |base| async move {
                    let url = format!("{}/mcp", base);
                    let config = serde_json::json!({ "type": "http", "url": url }).to_string();
                    crate::core::save_mcp_server_config(server, &config).expect("save");
                    authorize_server(server, &url).await.expect("sign in");
                    let signed_in = stored_revocation(server, &url).expect("stored");
                    refresh_token(server, &url).await.expect("refresh");
                    let refreshed = stored_revocation(server, &url).expect("stored");
                    let expected = Some(format!("{}/revoke", base));
                    (signed_in.revocation_endpoint == expected, refreshed.revocation_endpoint == expected)
                },
            );
            assert_eq!(stored, (true, true));
        });
        let older = r#"{"client_id":"c","access_token":"a","token_endpoint":"https://a.example/token","acquired_at":0}"#;
        let older: StoredOAuthCredentials = serde_json::from_str(older).expect("still readable");
        assert_eq!(older.revocation_endpoint, None);
    }

    /// The error of a sign-in, or of a refresh, at a service that answers
    /// `path` with `status` and `body`.
    fn error_when(path: &str, status: &str, body: &str) -> String {
        fixtures::approve_in_browser(|_| {});
        fixtures::answer_with(path, status, body);
        let (result, _) = fixtures::with_service(
            |_| {},
            |base| async move { obtain_sign_in(&format!("{}/mcp", base), None).await.map(|_| ()) },
        );
        result.expect_err("refused")
    }

    #[test]
    fn a_refused_request_names_the_status_and_code_but_never_the_body() {
        let body = r#"{"error":"invalid_grant","error_description":"code c verifier SECRET"}"#;
        for (path, operation) in
            [("/register", "Dynamic client registration"), ("/token", "Token exchange")]
        {
            let failed = format!("{} failed", operation);
            assert_eq!(
                error_when(path, "400 Bad Request", body),
                format!("{} (HTTP 400: invalid_grant)", failed)
            );
            for odd in ["SECRET", r#"{"error":"SECRET code"}"#, r#"{"error":{"SECRET":1}}"#] {
                assert_eq!(
                    error_when(path, "500 Internal Server Error", odd),
                    format!("{} (HTTP 500)", failed)
                );
            }
            let long = format!(r#"{{"error":"{}"}}"#, "a".repeat(49));
            assert_eq!(error_when(path, "400 Bad Request", &long), format!("{} (HTTP 400)", failed));
            // A parse error quotes the value that has the wrong type.
            let wrong = r#"{"client_id":987654,"access_token":987654,"token_type":"Bearer"}"#;
            let unread = error_when(path, "200 OK", wrong);
            assert!(unread.contains("(HTTP 200") && !unread.contains("987654"), "{unread}");
        }
    }

    #[test]
    fn a_refused_refresh_never_quotes_the_body() {
        with_home(|| {
            let body = r#"{"error":"invalid_grant","error_description":"SECRET"}"#;
            fixtures::answer_with("/token", "400 Bad Request", body);
            let (result, _) = refresh_while("refresh-refused-fixture", |_| {});
            let error = result.expect_err("refused");
            assert!(error.starts_with("Token refresh failed (HTTP 400: invalid_grant)"), "{error}");
            assert!(!error.contains("SECRET"), "{error}");
        });
    }

    #[test]
    fn a_refused_sign_in_shows_only_the_standard_code() {
        let refused = |query: &str| {
            let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build();
            let request = format!("GET /callback?{} HTTP/1.1\r\nHost: x\r\n\r\n", query);
            runtime.expect("runtime").block_on(async {
                let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
                let port = listener.local_addr().expect("address").port();
                let page = std::thread::spawn(move || {
                    use std::io::{Read, Write};
                    let mut stream =
                        std::net::TcpStream::connect(("127.0.0.1", port)).expect("connect");
                    stream.write_all(request.as_bytes()).expect("send");
                    let mut page = String::new();
                    let _ = stream.read_to_string(&mut page);
                    page
                });
                let error = wait_for_callback(listener).await.expect_err("refused");
                (error, page.join().expect("page"))
            })
        };
        let (error, page) = refused("error=access_denied&error_description=%3Cscript%3E");
        assert_eq!(error, "The service refused the sign-in (access_denied).");
        assert!(page.contains("access_denied") && !page.contains("<script>"));
        let (error, page) = refused("error=%3Cscript%3E");
        assert_eq!(error, "The service refused the sign-in.");
        assert!(!page.contains("<script>"));
    }

    #[test]
    fn a_revocation_sends_both_tokens_and_follows_no_redirect() {
        let revocation = |base: &str| revocation_at(base, Some(format!("{}/revoke", base)));
        let (result, requests) = fixtures::with_service(
            |_| {},
            |base| async move {
                let client = revocation_client(false).expect("client");
                revoke(&client, &revocation(&base)).await
            },
        );
        assert_eq!(result, Err("the service answered HTTP 307".to_string()));
        let sent: Vec<&str> = requests
            .iter()
            .filter(|request| request.starts_with("POST"))
            .map(|request| request.rsplit("\r\n").next().unwrap_or_default())
            .collect();
        assert_eq!(
            sent,
            [
                "token=refresh&token_type_hint=refresh_token&client_id=client",
                "token=access&token_type_hint=access_token&client_id=client"
            ]
        );
        assert!(!requests.iter().any(|request| request.contains(" /moved ")), "{requests:?}");

        let (result, requests) = fixtures::with_service(
            |_| {},
            |base| async move {
                revoke(&revocation_client(true).expect("client"), &revocation(&base)).await
            },
        );
        result.expect_err("HTTPS only");
        assert!(requests.is_empty(), "{requests:?}");
    }

    #[test]
    fn a_refresh_uses_only_the_credentials_filed_under_the_url() {
        let server = "refresh-other-url-fixture";
        // Nothing listens on this port. Using these credentials would fail
        // with a request error.
        crate::proxy::store_oauth_credentials(
            server,
            "https://other.example/mcp",
            r#"{"client_id":"c","access_token":"a","refresh_token":"r","token_endpoint":"http://127.0.0.1:9/token","acquired_at":0}"#,
        )
        .expect("store");
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("runtime");

        let err = runtime
            .block_on(refresh_token(server, "https://mcp.example.com/mcp"))
            .expect_err("no credentials for this url");

        assert!(!err.contains("refresh request failed"), "unexpected error: {err}");
    }

    #[cfg(unix)]
    #[test]
    fn the_refresh_lock_is_for_the_user_only_and_is_no_link() {
        use std::os::unix::fs::PermissionsExt;
        let home = tempfile::tempdir().expect("tempdir");
        with_test_home(home.path().to_path_buf(), || {
            let (server, url) = ("refresh-lock-mode", "https://mcp.example.com/mcp");
            let folder = crate::core::get_automatic_dir().unwrap().join(REFRESH_LOCKS);
            let path = folder.join(crate::proxy::oauth_lock_name(server, url).unwrap());
            let mode = |path: &std::path::Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o777;
            open_refresh_lock(server, url).expect("new");
            // As an earlier build left them.
            std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o755)).unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
            open_refresh_lock(server, url).expect("existing");
            assert_eq!((mode(&folder), mode(&path)), (0o700, 0o600));

            std::fs::remove_file(&path).unwrap();
            std::os::unix::fs::symlink(home.path().join("elsewhere"), &path).unwrap();
            assert!(open_refresh_lock(server, url).is_err());
            assert!(!home.path().join("elsewhere").exists());
        });
    }

    #[test]
    fn a_refresh_waits_for_a_live_holder_of_the_lock_and_not_for_one_that_ended() {
        let home = tempfile::tempdir().expect("tempdir");
        with_test_home(home.path().to_path_buf(), || {
            let (server, url) = ("refresh-lock-fixture", "https://mcp.example.com/mcp");
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .start_paused(true)
                .build()
                .expect("runtime");
            // The lock of another process is a handle of its own.
            let holder = open_refresh_lock(server, url).expect("lock file");
            holder.try_lock().expect("free");
            runtime.block_on(async {
                let started = tokio::time::Instant::now();
                let error = lock_refresh(server, url).await.expect_err("it is held");
                assert!(error.contains(server), "{error}");
                assert!(started.elapsed() >= REFRESH_LOCK_WAIT && started.elapsed() < REFRESH_LOCK_WAIT * 2);
                assert!(lock_refresh(server, "https://other.example/mcp").await.expect("free").is_some());
                // The system does this when a process ends.
                drop(holder);
                assert!(lock_refresh(server, url).await.expect("free").is_some());
            });
        });
    }

    #[test]
    fn authorising_at_another_url_fails_before_any_request() {
        let home = tempfile::tempdir().expect("tempdir");
        with_test_home(home.path().to_path_buf(), || {
            let server = "sign-in-authorise-fixture";
            crate::core::save_mcp_server_config(
                server,
                r#"{"type":"http","url":"https://mcp.example.com/mcp"}"#,
            )
            .expect("save");
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("runtime");

            // Nothing listens on this port. Reaching it would give a
            // different error.
            let err = runtime
                .block_on(authorize_server(server, "http://127.0.0.1:9/mcp"))
                .expect_err("another url");

            assert!(err.contains("not the URL saved"), "unexpected error: {err}");
            assert_eq!(crate::proxy::has_oauth_token(server, "https://mcp.example.com/mcp"), Ok(false));
            assert_eq!(crate::proxy::has_oauth_token(server, "http://127.0.0.1:9/mcp"), Ok(false));
        });
    }
}
