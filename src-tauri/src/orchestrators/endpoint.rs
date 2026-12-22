//! The local MCP endpoint that serves orchestrator tools to runs.
//!
//! The same code serves the tools ordinary sessions get
//! ([`crate::agent_sessions::session_requests`]), on a listener, a port and a
//! token list of its own: [`Grants`] and [`Endpoint`] are generic over what a
//! token allows, so a session's token never opens the orchestrator tools.
//!
//! The app process serves it, because `automatic mcp-serve` runs in another
//! process and cannot reach the session registry. It listens on
//! `127.0.0.1` on a random port. Each run gets its own bearer token, tied to
//! one orchestrator; [`Grants`] holds them and drops a run's token when the
//! run ends. Every request must carry a live token and a loopback `Host`
//! header, which blocks DNS rebinding from a web page. Workers never get
//! the URL or a token (plan decision D6).

use std::collections::HashMap;
use std::convert::Infallible;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};

use bytes::Bytes;
use http::{Request, Response, StatusCode};
use http_body_util::combinators::BoxBody;
use http_body_util::{BodyExt, Full};
use hyper::body::Incoming;
use hyper_util::rt::TokioIo;
use rmcp::ServerHandler;
use rmcp::transport::streamable_http_server::session::local::LocalSessionManager;
use rmcp::transport::streamable_http_server::{StreamableHttpServerConfig, StreamableHttpService};
use sha2::{Digest, Sha256};
use tokio_util::sync::CancellationToken;

use super::tools::{OrchestratorMcp, Toolbox};

/// The one path the endpoint serves.
pub const MCP_PATH: &str = "/mcp";

/// What a token allows: acting for one orchestrator, as one run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Grant {
    pub orchestrator_id: String,
    /// The run's session id.
    pub run_id: String,
}

/// The live run tokens. Only a hash of each token is kept, and lookups go by
/// hash, so a token is never compared byte by byte.
pub struct Grants<G = Grant> {
    by_hash: Mutex<HashMap<String, G>>,
}

impl<G> Default for Grants<G> {
    fn default() -> Self {
        Self { by_hash: Mutex::default() }
    }
}

fn token_hash(token: &str) -> String {
    hex::encode(Sha256::digest(token.as_bytes()))
}

impl<G: Clone> Grants<G> {
    /// A new random token for `grant`.
    pub fn issue(&self, grant: G) -> String {
        let token = hex::encode(rand::random::<[u8; 32]>());
        self.by_hash.lock().unwrap().insert(token_hash(&token), grant);
        token
    }

    /// The grant `token` carries, if it is live.
    pub fn lookup(&self, token: &str) -> Option<G> {
        self.by_hash.lock().unwrap().get(&token_hash(token)).cloned()
    }

    /// Drop `token`. One that is not live is fine.
    pub fn revoke(&self, token: &str) {
        self.by_hash.lock().unwrap().remove(&token_hash(token));
    }
}

impl Grants {
    /// Drop the token of run `run_id`. A run that has none is fine.
    pub fn revoke_run(&self, run_id: &str) {
        self.by_hash.lock().unwrap().retain(|_, g| g.run_id != run_id);
    }

    /// Drop every token of orchestrator `orchestrator_id`.
    pub fn revoke_orchestrator(&self, orchestrator_id: &str) {
        self.by_hash.lock().unwrap().retain(|_, g| g.orchestrator_id != orchestrator_id);
    }
}

/// Why a request was turned away.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rejection {
    pub status: StatusCode,
    pub message: &'static str,
}

/// Check one request before it reaches the MCP service: a loopback `Host`
/// for this port, the MCP path, and a live bearer token. Returns the token's
/// grant.
pub fn admit<G: Clone>(
    host: Option<&str>,
    path: &str,
    authorization: Option<&str>,
    port: u16,
    grants: &Grants<G>,
) -> Result<G, Rejection> {
    if !host.is_some_and(|h| is_loopback_host(h, port)) {
        return Err(Rejection { status: StatusCode::FORBIDDEN, message: "Forbidden: the Host header is not this endpoint" });
    }
    if path != MCP_PATH {
        return Err(Rejection { status: StatusCode::NOT_FOUND, message: "Not found" });
    }
    let token = authorization
        .and_then(|value| value.strip_prefix("Bearer "))
        .map(str::trim)
        .filter(|t| !t.is_empty());
    token.and_then(|t| grants.lookup(t)).ok_or(Rejection {
        status: StatusCode::UNAUTHORIZED,
        message: "Unauthorized: a live token is required",
    })
}

/// Whether `host` is this endpoint on the loopback interface. A port, when
/// given, must be this endpoint's.
fn is_loopback_host(host: &str, port: u16) -> bool {
    // The listener is IPv4 only, so an IPv6 literal never names it.
    let (name, given_port) = match host.split_once(':') {
        Some((name, p)) => (name, Some(p)),
        None => (host, None),
    };
    let name_ok = matches!(name, "127.0.0.1" | "localhost");
    let port_ok = given_port.is_none_or(|p| p.parse::<u16>().ok() == Some(port));
    name_ok && port_ok
}

/// The running endpoint. Dropping it stops the listener.
pub struct Endpoint<G = Grant> {
    addr: SocketAddr,
    grants: Arc<Grants<G>>,
    cancel: CancellationToken,
}

impl Endpoint {
    /// Listen on `127.0.0.1` on a random port and serve `toolbox`'s tools.
    /// Must run inside a tokio runtime.
    pub async fn start(toolbox: Arc<Toolbox>, grants: Arc<Grants>) -> Result<Self, String> {
        Self::serving(move || OrchestratorMcp::new(Arc::clone(&toolbox)), grants).await
    }
}

impl<G: Clone + Send + Sync + 'static> Endpoint<G> {
    /// Listen on `127.0.0.1` on a random port and serve the handler
    /// `handler` makes to callers with a token in `grants`. The handler
    /// finds the token's grant in the request's extensions. Must run inside
    /// a tokio runtime.
    pub async fn serving<S: ServerHandler>(
        handler: impl Fn() -> S + Send + Sync + 'static,
        grants: Arc<Grants<G>>,
    ) -> Result<Self, String> {
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
            .await
            .map_err(|e| format!("Could not open the local tools endpoint: {}", e))?;
        let addr = listener.local_addr().map_err(|e| format!("Could not read the endpoint's address: {}", e))?;
        let cancel = CancellationToken::new();
        let config = StreamableHttpServerConfig::default()
            .with_allowed_hosts([format!("127.0.0.1:{}", addr.port()), format!("localhost:{}", addr.port())])
            .with_cancellation_token(cancel.child_token());
        let service =
            StreamableHttpService::new(move || Ok(handler()), Arc::new(LocalSessionManager::default()), config);
        let serving = (Arc::clone(&grants), cancel.clone(), addr.port());
        tokio::spawn(serve(listener, service, serving));
        Ok(Self { addr, grants, cancel })
    }
}

impl<G> Endpoint<G> {
    /// The URL agents are given.
    pub fn url(&self) -> String {
        format!("http://127.0.0.1:{}{}", self.addr.port(), MCP_PATH)
    }

    pub fn grants(&self) -> Arc<Grants<G>> {
        Arc::clone(&self.grants)
    }
}

impl<G> Drop for Endpoint<G> {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}

type Mcp<S> = StreamableHttpService<S, LocalSessionManager>;

async fn serve<S: ServerHandler, G: Clone + Send + Sync + 'static>(
    listener: tokio::net::TcpListener,
    service: Mcp<S>,
    (grants, cancel, port): (Arc<Grants<G>>, CancellationToken, u16),
) {
    loop {
        let accepted = tokio::select! {
            _ = cancel.cancelled() => return,
            accepted = listener.accept() => accepted,
        };
        let stream = match accepted {
            Ok((stream, _)) => stream,
            Err(e) => {
                eprintln!("[automatic] a local tools endpoint could not accept a connection: {}", e);
                continue;
            }
        };
        let service = service.clone();
        let grants = Arc::clone(&grants);
        let cancel = cancel.clone();
        tokio::spawn(async move {
            let handler = hyper::service::service_fn(move |request: Request<Incoming>| {
                let service = service.clone();
                let grants = Arc::clone(&grants);
                async move { Ok::<_, Infallible>(handle(request, &service, &grants, port).await) }
            });
            let connection = hyper::server::conn::http1::Builder::new().serve_connection(TokioIo::new(stream), handler);
            tokio::select! {
                _ = cancel.cancelled() => {}
                result = connection => {
                    if let Err(e) = result {
                        eprintln!("[automatic] a local tools endpoint connection failed: {}", e);
                    }
                }
            }
        });
    }
}

async fn handle<S: ServerHandler, G: Clone + Send + Sync + 'static>(
    mut request: Request<Incoming>,
    service: &Mcp<S>,
    grants: &Grants<G>,
    port: u16,
) -> Response<BoxBody<Bytes, Infallible>> {
    let header = |name: http::header::HeaderName| request.headers().get(name).and_then(|v| v.to_str().ok());
    let admitted = admit(
        header(http::header::HOST),
        request.uri().path(),
        header(http::header::AUTHORIZATION),
        port,
        grants,
    );
    match admitted {
        Ok(grant) => {
            request.extensions_mut().insert(grant);
            service.handle(request).await
        }
        Err(rejection) => Response::builder()
            .status(rejection.status)
            .body(Full::new(Bytes::from_static(rejection.message.as_bytes())).boxed())
            .unwrap_or_else(|_| Response::new(Full::new(Bytes::new()).boxed())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::orchestrators::record::Preset;
    use crate::orchestrators::tools::tests::{fixture_with, FakeControl, ORCH};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    #[test]
    fn token_hash_matches_the_pinned_sha256() {
        assert_eq!(token_hash("token-value"), "e6c02a5742ea9d4de588eb9b9de7bed43dc17011552186bed3e98b2c5958ff4a");
    }

    fn grant() -> Grant {
        Grant { orchestrator_id: ORCH.into(), run_id: "run-1".into() }
    }

    #[test]
    fn admit_checks_host_path_and_token() {
        let grants: Grants = Grants::default();
        let token = grants.issue(grant());
        let bearer = format!("Bearer {}", token);
        let ok = |host: &str| admit(Some(host), "/mcp", Some(&bearer), 4100, &grants);
        assert_eq!(ok("127.0.0.1:4100").unwrap(), grant());
        assert!(ok("localhost:4100").is_ok());
        assert!(ok("127.0.0.1").is_ok());
        assert_eq!(ok("evil.example:4100").unwrap_err().status, StatusCode::FORBIDDEN);
        assert_eq!(ok("127.0.0.1:4101").unwrap_err().status, StatusCode::FORBIDDEN);
        assert_eq!(admit(None, "/mcp", Some(&bearer), 4100, &grants).unwrap_err().status, StatusCode::FORBIDDEN);
        assert_eq!(admit(Some("127.0.0.1:4100"), "/other", Some(&bearer), 4100, &grants).unwrap_err().status, StatusCode::NOT_FOUND);
        let unauthorized = |auth: Option<&str>| admit(Some("127.0.0.1:4100"), "/mcp", auth, 4100, &grants).unwrap_err().status;
        assert_eq!(unauthorized(None), StatusCode::UNAUTHORIZED);
        assert_eq!(unauthorized(Some("Bearer wrong")), StatusCode::UNAUTHORIZED);
        assert_eq!(unauthorized(Some(&token)), StatusCode::UNAUTHORIZED, "the Bearer scheme is required");
    }

    #[test]
    fn a_token_dies_with_its_run() {
        let grants: Grants = Grants::default();
        let token = grants.issue(grant());
        let other = grants.issue(Grant { orchestrator_id: ORCH.into(), run_id: "run-2".into() });
        grants.revoke_run("run-1");
        assert!(grants.lookup(&token).is_none());
        assert!(grants.lookup(&other).is_some());
        grants.revoke_orchestrator(ORCH);
        assert!(grants.lookup(&other).is_none());
    }

    /// Send a raw HTTP/1.1 request, so the test controls the Host header.
    async fn raw(addr: &str, host: &str, auth: Option<&str>, body: &str) -> String {
        raw_in_session(addr, host, auth, None, body).await
    }

    async fn raw_in_session(addr: &str, host: &str, auth: Option<&str>, session: Option<&str>, body: &str) -> String {
        let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
        let auth = auth.map(|t| format!("Authorization: Bearer {}\r\n", t)).unwrap_or_default();
        let session = session.map(|s| format!("Mcp-Session-Id: {}\r\n", s)).unwrap_or_default();
        let request = format!(
            "POST /mcp HTTP/1.1\r\nHost: {}\r\n{}{}Content-Type: application/json\r\nAccept: application/json, text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            host,
            auth,
            session,
            body.len(),
            body
        );
        stream.write_all(request.as_bytes()).await.unwrap();
        let mut response = String::new();
        let _ = tokio::time::timeout(std::time::Duration::from_secs(5), stream.read_to_string(&mut response)).await;
        response
    }

    const INITIALIZE: &str = r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"test","version":"1"}}}"#;

    #[tokio::test]
    async fn the_endpoint_refuses_bad_tokens_and_hosts_and_serves_a_live_token() {
        let f = fixture_with(FakeControl::with_projects(&["p"]), Preset::Triage);
        let grants = Arc::new(Grants::default());
        let endpoint = Endpoint::start(f.toolbox, Arc::clone(&grants)).await.unwrap();
        let addr = endpoint.url().trim_start_matches("http://").trim_end_matches("/mcp").to_string();
        assert!(endpoint.url().starts_with("http://127.0.0.1:"));
        let token = grants.issue(grant());

        let missing = raw(&addr, &addr, None, INITIALIZE).await;
        assert!(missing.starts_with("HTTP/1.1 401"), "{}", missing);
        let wrong = raw(&addr, &addr, Some("not-a-token"), INITIALIZE).await;
        assert!(wrong.starts_with("HTTP/1.1 401"), "{}", wrong);
        let rebound = raw(&addr, "attacker.example", Some(&token), INITIALIZE).await;
        assert!(rebound.starts_with("HTTP/1.1 403"), "{}", rebound);

        let served = raw(&addr, &addr, Some(&token), INITIALIZE).await;
        assert!(served.starts_with("HTTP/1.1 200"), "{}", served);
        assert!(served.contains("automatic-orchestrator"), "{}", served);

        // A tool call reaches the toolbox with the token's grant.
        let session = served
            .lines()
            .find_map(|line| line.to_ascii_lowercase().strip_prefix("mcp-session-id:").map(|_| line[15..].trim().to_string()))
            .expect("a session id");
        let initialized = r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#;
        raw_in_session(&addr, &addr, Some(&token), Some(&session), initialized).await;
        let call = r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"orch_ledger","arguments":{}}}"#;
        let ledger = raw_in_session(&addr, &addr, Some(&token), Some(&session), call).await;
        assert!(ledger.contains("No workers in flight"), "{}", ledger);

        grants.revoke_run("run-1");
        let revoked = raw_in_session(&addr, &addr, Some(&token), Some(&session), call).await;
        assert!(revoked.starts_with("HTTP/1.1 401"), "{}", revoked);
    }
}
