// ── OAuth Commands ────────────────────────────────────────────────────────────

use serde::Serialize;

use super::integrations::IntegrationsChanged;
use crate::core::{self, McpTransport};

/// How long the detail panel's token check may take. It runs for one server
/// the user opened, so it can wait longer than the list's checks.
const DETAIL_PROBE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(15);

#[derive(Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub struct McpOAuthTokenStatus {
    pub has_token: bool,
    pub valid: bool,
    pub revoked: bool,
    pub message: Option<String>,
}

/// Trigger the full OAuth 2.1 flow for a remote MCP server.
/// Opens the user's browser for authorization and stores the resulting token
/// in the system keychain.  After the token is stored, re-syncs all projects
/// that reference this server so the proxy config is written immediately.
#[tauri::command]
pub async fn authorize_mcp_server(server_name: String, mcp_url: String) -> Result<String, String> {
    // The server may hold an integration's account.
    let _changed = IntegrationsChanged::on_finish();
    let token = crate::oauth::authorize_server(&server_name, &mcp_url).await;
    follow_sign_in(&server_name, token)
}

/// Bring the server's status, and what is written for it, in step with a
/// sign-in that ended with `token`.
pub(super) fn follow_sign_in(
    server_name: &str,
    token: Result<String, String>,
) -> Result<String, String> {
    // A failed sign-in may still have changed what is stored.
    core::invalidate_connection_status(server_name);
    let token = token?;
    // Storing a token flips the rendered config from direct-entry to a
    // local `mcp-proxy` stub, so global assignments must re-emit too.
    crate::commands::mcp_servers::queue_mcp_server_sweep(server_name);
    Ok(token)
}

/// Check whether a stored OAuth token exists for a given MCP server at its
/// saved URL.
///
/// An error means the server's config or the keychain could not be read. The
/// UI offers sign-in when this says no token and revoke when it says there is
/// one, so a failed read must not be reported as either.
#[tauri::command]
pub fn has_mcp_oauth_token(server_name: String) -> Result<bool, String> {
    match crate::core::saved_mcp_server_url(&server_name)? {
        Some(url) => crate::proxy::has_oauth_token(&server_name, &url),
        None => Ok(false),
    }
}

/// Validate whether the stored OAuth token is still accepted by the remote MCP server.
///
/// The token used is the one filed under `mcp_url`, so it is only ever sent
/// to the URL it was issued for. A URL with no token filed under it reports
/// `has_token: false` and sends nothing. A keychain that cannot be read is an
/// error, because the token may be there.
#[tauri::command]
pub async fn get_mcp_oauth_token_status(
    server_name: String,
    mcp_url: String,
) -> Result<McpOAuthTokenStatus, String> {
    let Some(token) = crate::proxy::load_oauth_token_if_present(&server_name, &mcp_url)? else {
        return Ok(McpOAuthTokenStatus {
            has_token: false,
            valid: false,
            revoked: false,
            message: None,
        });
    };

    let headers = core::probe_headers(McpTransport::Http, core::bearer_header(&token)?);
    let outcome = core::probe_mcp_endpoint(&mcp_url, McpTransport::Http, headers, DETAIL_PROBE_TIMEOUT)
        .await
        .map_err(|e| format!("token validation request failed: {}", e))?;
    let status = token_status_of(&outcome);
    if status.revoked {
        // An agent's proxy may have refreshed the token since this process
        // read it, so the next check reads the keychain again.
        crate::proxy::forget_cached_oauth_token_value(&server_name, &mcp_url);
    }
    Ok(status)
}

/// What the detail panel says about a stored token, from a probe that sent
/// it.
fn token_status_of(outcome: &core::ProbeOutcome) -> McpOAuthTokenStatus {
    if (200..300).contains(&outcome.status) {
        return McpOAuthTokenStatus {
            has_token: true,
            valid: true,
            revoked: false,
            message: None,
        };
    }

    let revoked = outcome.status == 401
        || outcome.status == 403
        || core::body_says_token_refused(&outcome.body);
    let body = &outcome.body;
    McpOAuthTokenStatus {
        has_token: true,
        valid: false,
        revoked,
        message: Some(if revoked {
            "Stored token is no longer accepted by the MCP server. Re-authenticate to restore access.".to_string()
        } else if body.trim().is_empty() {
            format!(
                "Automatic could not verify this token right now (HTTP {}).",
                outcome.status
            )
        } else {
            format!(
                "Automatic could not verify this token right now (HTTP {}): {}",
                outcome.status, body
            )
        }),
    }
}

/// Remove the stored OAuth token and refresh credentials for a given MCP
/// server.
///
/// The secrets are the ones filed under the server's saved URL, and any an
/// older version stored under its name alone. The token for the saved URL
/// goes last. The UI offers Revoke only while a token is stored, so a
/// failure must leave that token in place for a retry to be possible.
/// Returns an error when no token is stored, after removing any credentials
/// that were left behind.
#[tauri::command]
pub fn revoke_mcp_oauth_token(server_name: String) -> Result<(), String> {
    let _changed = IntegrationsChanged::on_finish();
    let url = saved_url(&server_name)?;
    let revoked = crate::proxy::revoke_oauth_secrets(&server_name, &url);
    // After the deletes, whether or not they all worked, so a list check that
    // read the token before them cannot keep its "Signed in".
    core::invalidate_connection_status(&server_name);
    revoked
}

/// The saved URL of a server, which its OAuth secrets are filed under.
fn saved_url(server_name: &str) -> Result<String, String> {
    crate::core::saved_mcp_server_url(server_name)?.ok_or_else(|| {
        format!(
            "MCP server '{}' has no saved URL, so it has no OAuth token",
            server_name
        )
    })
}

/// Attempt to refresh an expired OAuth token using stored credentials.
#[tauri::command]
pub async fn refresh_mcp_oauth_token(server_name: String) -> Result<String, String> {
    let _changed = IntegrationsChanged::on_finish();
    let url = saved_url(&server_name)?;
    let token = crate::oauth::refresh_token(&server_name, &url).await;
    core::invalidate_connection_status(&server_name);
    token
}

#[cfg(test)]
mod tests {
    use super::*;

    // Each test uses its own server name. The test secret store and the
    // token presence cache are shared by the whole test process.

    const URL: &str = "https://mcp.example.com/mcp";
    const OTHER_URL: &str = "https://other.example/mcp";

    /// Save an HTTP server at [`URL`] in a home of its own, then run `test`.
    fn with_saved_server(server: &str, test: impl FnOnce()) {
        let home = tempfile::tempdir().expect("tempdir");
        crate::core::with_test_home(home.path().to_path_buf(), || {
            save_server(server, URL);
            test();
        });
    }

    fn save_server(server: &str, url: &str) {
        let config = serde_json::json!({ "type": "http", "url": url }).to_string();
        crate::core::save_mcp_server_config(server, &config).expect("save");
    }

    fn outcome(status: u16, body: &str) -> core::ProbeOutcome {
        core::ProbeOutcome {
            status,
            www_authenticate: false,
            body: body.to_string(),
            session_id: None,
        }
    }

    #[test]
    fn the_token_status_keeps_its_shape() {
        let ok = token_status_of(&outcome(200, ""));
        assert!(ok.has_token && ok.valid && !ok.revoked && ok.message.is_none());

        let refused = token_status_of(&outcome(401, ""));
        assert!(!refused.valid && refused.revoked);

        let bad_grant = token_status_of(&outcome(400, "{\"error\":\"invalid_grant\"}"));
        assert!(bad_grant.revoked);

        let down = token_status_of(&outcome(503, "maintenance"));
        assert!(!down.valid && !down.revoked);
        assert!(down.message.unwrap().contains("HTTP 503): maintenance"));

        let empty = token_status_of(&outcome(500, " "));
        assert_eq!(
            empty.message.as_deref(),
            Some("Automatic could not verify this token right now (HTTP 500).")
        );
    }

    #[test]
    fn a_server_has_a_token_only_at_the_url_it_signed_in_at() {
        let server = "command-has-token-fixture";
        with_saved_server(server, || {
            assert_eq!(has_mcp_oauth_token(server.to_string()), Ok(false));

            crate::proxy::store_oauth_token(server, URL, "access-token").unwrap();
            assert_eq!(has_mcp_oauth_token(server.to_string()), Ok(true));

            // The registry file is changed directly, so nothing tidies the
            // token away. It is still stored, and still not found.
            let dir = crate::core::get_mcp_servers_dir().expect("dir");
            let config = serde_json::json!({ "type": "http", "url": OTHER_URL }).to_string();
            std::fs::write(dir.join(format!("{}.json", server)), config).expect("write");

            assert_eq!(has_mcp_oauth_token(server.to_string()), Ok(false));
            assert!(crate::proxy::load_oauth_token(server, URL).is_ok());
        });
    }

    #[test]
    fn a_server_that_is_not_saved_has_no_token() {
        let home = tempfile::tempdir().expect("tempdir");
        crate::core::with_test_home(home.path().to_path_buf(), || {
            assert_eq!(has_mcp_oauth_token("command-unsaved-fixture".to_string()), Ok(false));
        });
    }

    #[test]
    fn the_token_check_finds_no_token_for_a_url_the_server_did_not_sign_in_at() {
        let server = "status-saved-url-fixture";
        with_saved_server(server, || {
            crate::proxy::store_oauth_token(server, URL, "access-token").unwrap();
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("runtime");

            // Nothing listens on this port. A request to it would come back
            // as an error, not as a status.
            let status = runtime
                .block_on(get_mcp_oauth_token_status(
                    server.to_string(),
                    "http://127.0.0.1:9/mcp".to_string(),
                ))
                .expect("status");

            assert!(!status.has_token);
            assert!(!status.valid);
        });
    }

    #[test]
    fn a_server_config_that_cannot_be_read_is_an_error_not_a_missing_token() {
        let server = "command-broken-config-fixture";
        let home = tempfile::tempdir().expect("tempdir");
        crate::core::with_test_home(home.path().to_path_buf(), || {
            let dir = crate::core::get_mcp_servers_dir().expect("dir");
            std::fs::create_dir_all(&dir).expect("create the registry");
            std::fs::write(dir.join(format!("{}.json", server)), "{ not json").expect("write");

            assert!(has_mcp_oauth_token(server.to_string()).is_err());
        });
    }

    #[test]
    fn a_keychain_that_cannot_be_read_is_an_error_not_a_missing_token() {
        use crate::core::secret_store::{set_test_fault, TestFault};

        let server = "command-unreadable-token-fixture";
        let home = tempfile::tempdir().expect("tempdir");
        crate::core::with_test_home(home.path().to_path_buf(), || {
            let entry = crate::proxy::leave_signed_in_server(server, URL);
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("runtime");

            set_test_fault(&entry, Some(TestFault::Unreadable));
            let presence = has_mcp_oauth_token(server.to_string());
            // The status check fails before it sends anything, so the URL is
            // never contacted.
            let status =
                runtime.block_on(get_mcp_oauth_token_status(server.to_string(), URL.to_string()));
            set_test_fault(&entry, None);

            let err = presence.expect_err("the keychain cannot be read");
            assert!(err.contains(server), "the error names the server: {err}");
            assert!(status.is_err(), "a failed read is not `has_token: false`");

            // Nothing was remembered from the failed read.
            assert_eq!(has_mcp_oauth_token(server.to_string()), Ok(true));
        });
    }

    #[test]
    fn revoke_removes_token_and_refresh_credentials() {
        let server = "revoke-test-token-and-creds-fixture";
        with_saved_server(server, || {
            crate::proxy::store_oauth_token(server, URL, "access-token").unwrap();
            crate::proxy::store_oauth_credentials(server, URL, r#"{"refresh_token":"refresh"}"#)
                .unwrap();
            assert_eq!(crate::proxy::has_oauth_token(server, URL), Ok(true));

            revoke_mcp_oauth_token(server.to_string()).unwrap();

            assert!(crate::proxy::load_oauth_token(server, URL).is_err());
            assert!(crate::proxy::load_oauth_credentials(server, URL).is_err());
            assert_eq!(crate::proxy::has_oauth_token(server, URL), Ok(false));
        });
    }

    #[test]
    fn revoke_drops_the_cached_connection_status_whether_or_not_it_works() {
        let server = "revoke-test-status-fixture";
        with_saved_server(server, || {
            let cached = || core::cached_connection_statuses().contains_key(server);

            crate::proxy::store_oauth_token(server, URL, "access-token").unwrap();
            core::remember_test_connection_status(server);
            revoke_mcp_oauth_token(server.to_string()).unwrap();
            assert!(!cached(), "after a revoke that worked");

            // Nothing is stored now, so this revoke fails after its deletes.
            core::remember_test_connection_status(server);
            assert!(revoke_mcp_oauth_token(server.to_string()).is_err());
            assert!(!cached(), "after a revoke that failed");
        });
    }

    fn block_on<T>(future: impl std::future::Future<Output = T>) -> T {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("runtime")
            .block_on(future)
    }

    #[test]
    fn a_failed_sign_in_drops_the_cached_connection_status() {
        let server = "authorize-test-status-fixture";
        with_saved_server(server, || {
            core::remember_test_connection_status(server);

            // Sign-in is refused before any request for a URL that is not
            // the saved one.
            let result = block_on(authorize_mcp_server(server.to_string(), OTHER_URL.to_string()));

            assert!(result.is_err());
            assert!(!core::cached_connection_statuses().contains_key(server));
        });
    }

    #[test]
    fn a_failed_refresh_drops_the_cached_connection_status() {
        let server = "refresh-test-status-fixture";
        with_saved_server(server, || {
            core::remember_test_connection_status(server);

            // No credentials are stored, so the refresh fails before any
            // request.
            let result = block_on(refresh_mcp_oauth_token(server.to_string()));

            assert!(result.is_err());
            assert!(!core::cached_connection_statuses().contains_key(server));
        });
    }

    #[test]
    fn a_redirect_does_not_validate_the_token() {
        let status = token_status_of(&outcome(302, ""));
        assert!(!status.valid && !status.revoked);
    }

    #[test]
    fn revoke_succeeds_without_refresh_credentials() {
        let server = "revoke-test-token-only-fixture";
        with_saved_server(server, || {
            crate::proxy::store_oauth_token(server, URL, "access-token").unwrap();

            revoke_mcp_oauth_token(server.to_string()).unwrap();

            assert!(crate::proxy::load_oauth_token(server, URL).is_err());
            assert_eq!(crate::proxy::has_oauth_token(server, URL), Ok(false));
        });
    }

    #[test]
    fn revoke_without_token_still_removes_refresh_credentials() {
        let server = "revoke-test-creds-only-fixture";
        with_saved_server(server, || {
            crate::proxy::store_oauth_credentials(server, URL, r#"{"refresh_token":"refresh"}"#)
                .unwrap();

            assert!(revoke_mcp_oauth_token(server.to_string()).is_err());

            assert!(crate::proxy::load_oauth_credentials(server, URL).is_err());
        });
    }

    #[test]
    fn revoke_fails_while_a_token_from_an_older_version_is_still_stored() {
        use crate::core::secret_store::{self, set_test_fault, TestFault};

        let server = "revoke-test-legacy-fixture";
        with_saved_server(server, || {
            crate::proxy::store_oauth_token(server, URL, "access-token").unwrap();
            let legacy_token = format!("mcp_oauth_token_{}", server);
            secret_store::store_secret(&legacy_token, "old-token").unwrap();
            set_test_fault(&legacy_token, Some(TestFault::DeleteRefused));

            let err = revoke_mcp_oauth_token(server.to_string()).expect_err("still stored");

            assert!(err.contains("old OAuth token"), "unexpected error: {err}");
            // The token for the saved URL is left, so Revoke is still offered.
            assert!(crate::proxy::load_oauth_token(server, URL).is_ok());
        });
    }

    #[test]
    fn revoke_fails_for_a_server_with_no_saved_url() {
        let home = tempfile::tempdir().expect("tempdir");
        crate::core::with_test_home(home.path().to_path_buf(), || {
            let err = revoke_mcp_oauth_token("revoke-test-unsaved-fixture".to_string())
                .expect_err("nothing to revoke");
            assert!(err.contains("no saved URL"), "unexpected error: {err}");
        });
    }
}
