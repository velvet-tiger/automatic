//! The transport half of `automatic mcp-proxy`: relay JSON-RPC messages
//! between an agent's stdio and a remote MCP server.
//!
//! [`crate::proxy`] decides whether the proxy may start and gathers the URL,
//! headers and token. This module sends them, and holds the rules that keep
//! them safe:
//!
//! - Redirects are followed only within the server's own origin. reqwest
//!   drops `Authorization` on a redirect to another host, but not a header
//!   such as `X-API-Key`.
//! - A legacy SSE server names the address to post to. It is used only when it
//!   is on the server's own origin, for the same reason.
//! - The library's headers never replace the ones the protocol sets, and an
//!   OAuth token always provides `Authorization`.
//! - Messages about a request never include the URL or a header value.
//!
//! Requests run side by side, and events are passed on as they arrive. The
//! agent once spoke to these servers directly, so a long tool call must not
//! hold up a cancel, a ping or another call. A server may also ask the agent
//! something in the middle of a call and wait for its answer.

use std::io::Write;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use reqwest::header::{HeaderMap, HeaderName, HeaderValue, ACCEPT, AUTHORIZATION, CONTENT_TYPE};
use reqwest::{redirect, Url};
use serde_json::Value;
use tokio::sync::mpsc;
use tokio::task::JoinSet;

use crate::core::describe_request_error;
use crate::proxy::{
    is_token_expired, protocol_version_header_value, track_negotiated_protocol_version,
    track_requested_protocol_version, write_response, MCP_PROTOCOL_VERSION_HEADER, SESSION_HEADER,
};

/// The most redirects to follow within one origin.
const MAX_REDIRECTS: usize = 10;
/// How long a legacy SSE server may take to name its endpoint.
const ENDPOINT_WAIT: Duration = Duration::from_secs(30);
/// How long requests still running may take to finish once the agent closes
/// stdin.
const SHUTDOWN_WAIT: Duration = Duration::from_secs(10);
/// The JSON-RPC code for a request that got no HTTP answer. It is in the
/// range the specification leaves to implementations.
const NOT_ANSWERED: i64 = -32000;

/// How long the relay waits on the network. There is no limit on a whole
/// request: a tool call may run for as long as its server needs.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Limits {
    /// To open a connection.
    pub connect: Duration,
    /// Between two reads, while the server sends nothing at all. TCP
    /// keepalive finds a dead connection well before this.
    pub idle: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Self { connect: Duration::from_secs(30), idle: Duration::from_secs(60 * 60) }
    }
}

/// Which transport the library config names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RemoteTransport {
    /// Each message is a POST, answered in its own response.
    StreamableHttp,
    /// The older HTTP with SSE transport: one GET stream carries every
    /// answer, and its first event names the address to post to.
    LegacySse,
}

/// A remote server and everything needed to talk to it.
pub(crate) struct RemoteServer {
    pub name: String,
    pub url: Url,
    pub transport: RemoteTransport,
    /// The library's headers. See [`without_protocol_headers`].
    pub headers: HeaderMap,
    /// The OAuth token and the URL it is filed under, when the server is
    /// signed in.
    pub oauth: Option<OAuthAccess>,
}

/// An OAuth token that is refreshed when the server refuses it.
pub(crate) struct OAuthAccess {
    pub saved_url: String,
    pub token: tokio::sync::Mutex<String>,
}

/// Where the relay writes the messages for the agent, one per line.
pub(crate) type Output = Arc<Mutex<dyn Write + Send>>;

/// `headers` without the ones the protocol or HTTP itself sets for each
/// request.
pub(crate) fn without_protocol_headers(mut headers: HeaderMap) -> HeaderMap {
    for name in [
        "content-type",
        "accept",
        SESSION_HEADER,
        MCP_PROTOCOL_VERSION_HEADER,
        "last-event-id",
        "content-length",
        "transfer-encoding",
        "connection",
    ] {
        headers.remove(name);
    }
    headers
}

/// Follow redirects that stay on the origin the request was made to, and hand
/// any other back as the response.
fn same_origin_redirects() -> redirect::Policy {
    redirect::Policy::custom(|attempt| {
        let from = attempt.previous().first().map(Url::origin);
        if from == Some(attempt.url().origin()) && attempt.previous().len() <= MAX_REDIRECTS {
            attempt.follow()
        } else {
            attempt.stop()
        }
    })
}

fn http_client(limits: Limits, idle: Option<Duration>) -> Result<reqwest::Client, String> {
    let mut builder = reqwest::Client::builder()
        .connect_timeout(limits.connect)
        .tcp_keepalive(Duration::from_secs(30))
        .redirect(same_origin_redirects());
    if let Some(idle) = idle {
        builder = builder.read_timeout(idle);
    }
    builder.build().map_err(|e| format!("failed to build HTTP client: {}", e))
}

// ── One connection to a server ───────────────────────────────────────────────

/// The state one run of the proxy keeps.
struct Connection {
    server: RemoteServer,
    client: reqwest::Client,
    /// Where messages are posted: the server's URL, or the address a legacy
    /// SSE server named.
    post_to: Url,
    session_id: Mutex<Option<String>>,
    protocol_version: Mutex<Option<String>>,
    /// The requests a legacy SSE server has not answered yet, by id. Always
    /// empty for the other transport.
    awaited: Mutex<Vec<Value>>,
    out: Output,
}

/// The headers of one request to `server`.
fn request_headers(server: &RemoteServer, token: Option<&str>) -> Result<HeaderMap, String> {
    let mut headers = server.headers.clone();
    if let Some(token) = token {
        let mut value =
            HeaderValue::from_str(&format!("Bearer {}", token)).map_err(|_| "the stored OAuth token is not valid")?;
        value.set_sensitive(true);
        headers.insert(AUTHORIZATION, value);
    }
    Ok(headers)
}

/// Send the request `build` makes from the server's headers. When the server
/// refuses an OAuth token, refresh it and send once more. A server with no
/// token gets one attempt: its headers cannot be refreshed.
async fn send_signed_in(
    server: &RemoteServer,
    build: impl Fn(HeaderMap) -> reqwest::RequestBuilder,
) -> Result<reqwest::Response, String> {
    let Some(oauth) = &server.oauth else {
        return build(request_headers(server, None)?).send().await.map_err(describe_request_error);
    };
    let token = oauth.token.lock().await.clone();
    let response = build(request_headers(server, Some(&token))?).send().await.map_err(describe_request_error)?;
    if !is_token_expired(response.status().as_u16()) {
        return Ok(response);
    }
    match refreshed_token(server, oauth, &token).await {
        Ok(token) => build(request_headers(server, Some(&token))?).send().await.map_err(describe_request_error),
        Err(e) => {
            eprintln!("mcp-proxy: the OAuth token of '{}' was refused and not refreshed: {}", server.name, e);
            Ok(response)
        }
    }
}

/// A token newer than `refused`. Requests run side by side, so another may
/// have refreshed it already.
async fn refreshed_token(server: &RemoteServer, oauth: &OAuthAccess, refused: &str) -> Result<String, String> {
    let mut token = oauth.token.lock().await;
    if *token == refused {
        *token = crate::oauth::refresh_token(&server.name, &oauth.saved_url).await?;
    }
    Ok(token.clone())
}

impl Connection {
    /// Post one message to the server.
    async fn post(&self, message: &str) -> Result<reqwest::Response, String> {
        let version = self.protocol_version.lock().unwrap().clone();
        let session = self.session_id.lock().unwrap().clone();
        send_signed_in(&self.server, |mut headers| {
            headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
            headers.insert(ACCEPT, HeaderValue::from_static("application/json, text/event-stream"));
            headers.insert(
                HeaderName::from_static(MCP_PROTOCOL_VERSION_HEADER),
                protocol_version_header_value(version.as_deref()),
            );
            if let Some(session) = session.as_deref().and_then(|id| HeaderValue::from_str(id).ok()) {
                headers.insert(HeaderName::from_static(SESSION_HEADER), session);
            }
            self.client.post(self.post_to.clone()).headers(headers).body(message.to_string())
        })
        .await
    }

    /// Write one message for the agent.
    fn write(&self, message: &str) -> Result<(), String> {
        let mut out = self.out.lock().map_err(|_| "the output is unusable".to_string())?;
        write_response(message, "application/json", &mut *out).map_err(|e| format!("could not write to the agent: {}", e))
    }

    /// Answer each request in `ids` with an error.
    fn write_error(&self, ids: &[Value], code: i64, message: &str) -> Result<(), String> {
        if ids.is_empty() {
            eprintln!("mcp-proxy: '{}': {}", self.server.name, message);
        }
        for id in ids {
            let answer = serde_json::json!({
                "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message }
            });
            self.write(&answer.to_string())?;
        }
        Ok(())
    }

    /// Post `message` and write what the server answers. An error means the
    /// agent can no longer be written to. Anything that goes wrong with the
    /// server is an answer to the agent.
    async fn exchange(&self, request: Value, message: String) -> Result<(), String> {
        let mut unanswered = request_ids(&request);
        let legacy = self.server.transport == RemoteTransport::LegacySse;
        if legacy {
            // Before the POST: the answer can arrive on the stream first.
            self.awaited.lock().unwrap().extend(unanswered.iter().cloned());
        }
        let mut response = match self.post(&message).await {
            Ok(response) => response,
            Err(e) => {
                self.stop_awaiting(&unanswered);
                let text = format!("MCP server '{}' did not answer: {}", self.server.name, e);
                return self.write_error(&unanswered, NOT_ANSWERED, &text);
            }
        };
        if let Some(id) = response.headers().get(SESSION_HEADER).and_then(|id| id.to_str().ok()) {
            *self.session_id.lock().unwrap() = Some(id.to_string());
        }
        let status = response.status();
        if !status.is_success() {
            let text = refusal(&self.server, response).await;
            self.stop_awaiting(&unanswered);
            return self.write_error(&unanswered, -i64::from(status.as_u16()), &text);
        }
        if legacy {
            // The answer arrives on the stream. The POST's body is a receipt.
            return Ok(());
        }

        if is_event_stream(&response) {
            let mut events = SseParser::default();
            let ended = loop {
                match response.chunk().await {
                    Ok(Some(chunk)) => {
                        for event in events.push(&chunk) {
                            self.deliver(&request, &event.data, &mut unanswered)?;
                        }
                    }
                    Ok(None) => break "the server closed the stream before it answered".to_string(),
                    Err(e) => break describe_request_error(e),
                }
            };
            if let Some(event) = events.finish() {
                self.deliver(&request, &event.data, &mut unanswered)?;
            }
            if unanswered.is_empty() {
                return Ok(());
            }
            let text = format!("MCP server '{}' did not answer: {}", self.server.name, ended);
            return self.write_error(&unanswered, NOT_ANSWERED, &text);
        }
        match response.text().await {
            Ok(body) => self.deliver(&request, &body, &mut unanswered),
            Err(e) => {
                let text = format!("MCP server '{}' did not answer: {}", self.server.name, describe_request_error(e));
                self.write_error(&unanswered, NOT_ANSWERED, &text)
            }
        }
    }

    fn stop_awaiting(&self, ids: &[Value]) {
        self.awaited.lock().unwrap().retain(|id| !ids.contains(id));
    }

    /// Write one message from the server, and note the requests it answers.
    fn deliver(&self, request: &Value, message: &str, unanswered: &mut Vec<Value>) -> Result<(), String> {
        track_negotiated_protocol_version(&self.protocol_version, request, message, "application/json");
        if !unanswered.is_empty() {
            let answered = answered_ids(message);
            unanswered.retain(|id| !answered.contains(id));
        }
        self.write(message)
    }
}

fn is_event_stream(response: &reqwest::Response) -> bool {
    response
        .headers()
        .get(CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| value.contains("text/event-stream"))
}

/// What to tell the agent about a response that is not a success. The agent
/// cannot sign in to a server behind the proxy itself, so a server that wants
/// a sign-in gets a pointer to Automatic.
async fn refusal(server: &RemoteServer, response: reqwest::Response) -> String {
    let status = response.status();
    if status.is_redirection() {
        return format!(
            "HTTP {} from remote: the server redirected to another address. Automatic does not follow it, so the \
             server's keys stay with its saved URL. Check the URL in Automatic.",
            status.as_u16()
        );
    }
    // A body that cannot be read leaves the status, which says enough.
    let body = response.text().await.unwrap_or_default();
    let mut text = format!("HTTP {} from remote: {}", status.as_u16(), body);
    if is_token_expired(status.as_u16()) && server.oauth.is_none() {
        text.push_str(&format!(
            " (Check the headers of '{}' in Automatic, or sign in to it there.)",
            server.name
        ));
    }
    text
}

/// Every message in a JSON-RPC payload: the one, or each of a batch.
fn messages(payload: &Value) -> impl Iterator<Item = &Value> {
    match payload {
        Value::Array(batch) => batch.iter(),
        single => std::slice::from_ref(single).iter(),
    }
}

/// The ids of the requests in `payload`. A notification, or an answer to the
/// server, has none.
fn request_ids(payload: &Value) -> Vec<Value> {
    messages(payload)
        .filter(|message| message.get("method").is_some())
        .filter_map(|message| message.get("id").filter(|id| !id.is_null()).cloned())
        .collect()
}

/// The ids of the requests that `message` answers.
fn answered_ids(message: &str) -> Vec<Value> {
    // A message that is not JSON is passed on as it is, and answers nothing.
    let Ok(payload) = serde_json::from_str::<Value>(message.trim()) else {
        return Vec::new();
    };
    messages(&payload)
        .filter(|message| message.get("method").is_none())
        .filter_map(|message| message.get("id").cloned())
        .collect()
}

// ── The relay loop ───────────────────────────────────────────────────────────

/// Relay the agent's messages from `lines` to `server`, and what the server
/// sends to `out`. Ends when `lines` does, after a short wait for requests
/// still running.
///
/// An error means the relay cannot go on: a line that is not JSON, an agent
/// that cannot be written to, or a legacy SSE stream that failed or ended. A
/// request the server fails is answered with an error, and the relay goes on.
pub(crate) async fn relay(
    server: RemoteServer,
    limits: Limits,
    mut lines: mpsc::Receiver<std::io::Result<String>>,
    out: Output,
) -> Result<(), String> {
    let client = http_client(limits, Some(limits.idle))?;
    let (server, post_to, stream) = match server.transport {
        RemoteTransport::StreamableHttp => {
            let url = server.url.clone();
            (server, url, None)
        }
        RemoteTransport::LegacySse => match open_legacy_stream(&server, limits).await? {
            Some((endpoint, stream)) => (server, endpoint, Some(stream)),
            // Some servers saved as SSE only speak the newer transport.
            None => {
                let url = server.url.clone();
                (RemoteServer { transport: RemoteTransport::StreamableHttp, ..server }, url, None)
            }
        },
    };
    let connection = Arc::new(Connection {
        server,
        client,
        post_to,
        session_id: Mutex::new(None),
        protocol_version: Mutex::new(None),
        awaited: Mutex::new(Vec::new()),
        out,
    });

    let mut running: JoinSet<Result<(), String>> = JoinSet::new();
    let mut listening: JoinSet<Result<(), String>> = JoinSet::new();
    if let Some(stream) = stream {
        listening.spawn(read_legacy_stream(connection.clone(), stream));
    }
    loop {
        tokio::select! {
            line = lines.recv() => {
                let Some(line) = line else { break };
                let line = line.map_err(|e| format!("could not read from the agent: {}", e))?;
                accept_line(&connection, line.trim(), &mut running).await?;
            }
            Some(finished) = running.join_next() => finished.map_err(|e| e.to_string())??,
            Some(ended) = listening.join_next() => return ended.map_err(|e| e.to_string())?,
        }
    }
    // A request that outlasts the wait is dropped: the agent has gone.
    let _ = tokio::time::timeout(SHUTDOWN_WAIT, finish(&connection, &mut running)).await;
    Ok(())
}

/// Send one line from the agent. The handshake is waited for, because later
/// requests need the session and version it agrees. Everything else runs on
/// its own in `running`.
async fn accept_line(
    connection: &Arc<Connection>,
    line: &str,
    running: &mut JoinSet<Result<(), String>>,
) -> Result<(), String> {
    if line.is_empty() {
        return Ok(());
    }
    // The line may hold anything the agent sends, so the error leaves it out.
    let request: Value = serde_json::from_str(line).map_err(|e| format!("invalid JSON on stdin: {}", e))?;
    track_requested_protocol_version(&connection.protocol_version, &request);
    let handshake = matches!(
        request.get("method").and_then(Value::as_str),
        Some("initialize" | "notifications/initialized")
    );
    if handshake {
        return connection.exchange(request, line.to_string()).await;
    }
    let (connection, line) = (connection.clone(), line.to_string());
    running.spawn(async move { connection.exchange(request, line).await });
    Ok(())
}

/// Wait until every request is answered.
async fn finish(connection: &Connection, running: &mut JoinSet<Result<(), String>>) {
    while running.join_next().await.is_some() {}
    while !connection.awaited.lock().unwrap().is_empty() {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

// ── The legacy SSE transport ─────────────────────────────────────────────────

/// An open legacy stream, read up to its `endpoint` event.
struct LegacyStream {
    response: reqwest::Response,
    parser: SseParser,
    /// Events that arrived with the `endpoint` event.
    early: Vec<SseEvent>,
}

/// Open the server's event stream and wait for the address to post to.
/// `None` when the server has no such stream, so it speaks the newer
/// transport at this URL.
///
/// The stream has no idle limit: it is silent whenever nothing is asked.
async fn open_legacy_stream(
    server: &RemoteServer,
    limits: Limits,
) -> Result<Option<(Url, LegacyStream)>, String> {
    let failed = |why: String| format!("could not connect to MCP server '{}': {}", server.name, why);
    let client = http_client(limits, None)?;
    let request = send_signed_in(server, |mut headers| {
        headers.insert(ACCEPT, HeaderValue::from_static("text/event-stream"));
        client.get(server.url.clone()).headers(headers)
    });
    let mut response = tokio::time::timeout(ENDPOINT_WAIT, request)
        .await
        .map_err(|_| failed("it did not answer in time".into()))?
        .map_err(failed)?;
    let status = response.status();
    if status.is_client_error() && !is_token_expired(status.as_u16()) {
        return Ok(None);
    }
    if !status.is_success() {
        return Err(failed(refusal(server, response).await));
    }
    if !is_event_stream(&response) {
        return Ok(None);
    }

    let mut parser = SseParser::default();
    let read_endpoint = async {
        loop {
            let chunk = response
                .chunk()
                .await
                .map_err(describe_request_error)?
                .ok_or("it closed the stream before it named an endpoint")?;
            let mut events = parser.push(&chunk).into_iter();
            if let Some(endpoint) = events.by_ref().find(|event| event.name == "endpoint") {
                return Ok::<_, String>((endpoint.data, events.collect()));
            }
        }
    };
    let (endpoint, early) = tokio::time::timeout(ENDPOINT_WAIT, read_endpoint)
        .await
        .map_err(|_| failed("it did not name an endpoint in time".into()))?
        .map_err(failed)?;
    let endpoint = endpoint_on_origin(&server.url, &endpoint).map_err(failed)?;
    Ok(Some((endpoint, LegacyStream { response, parser, early })))
}

/// The address an `endpoint` event names, read against the server's URL. An
/// address on another origin is refused, because the server's keys would be
/// sent there with every message.
fn endpoint_on_origin(server: &Url, endpoint: &str) -> Result<Url, String> {
    let resolved = server.join(endpoint.trim()).map_err(|_| "it named an endpoint that is not a URL".to_string())?;
    if resolved.origin() != server.origin() {
        return Err("it named an endpoint on another address, so its keys were not sent there".into());
    }
    Ok(resolved)
}

/// Pass on every message of a legacy stream. Returns only when the stream
/// ends or the agent cannot be written to, both of which end the relay.
async fn read_legacy_stream(connection: Arc<Connection>, mut stream: LegacyStream) -> Result<(), String> {
    // Only the answer to `initialize` names a version, so any message can be
    // checked as if it were that answer.
    let initialize = serde_json::json!({ "method": "initialize" });
    let mut events = std::mem::take(&mut stream.early);
    loop {
        for event in events.drain(..).filter(|event| event.name.is_empty() || event.name == "message") {
            connection.stop_awaiting(&answered_ids(&event.data));
            connection.deliver(&initialize, &event.data, &mut Vec::new())?;
        }
        let why = match stream.response.chunk().await {
            Ok(Some(chunk)) => {
                events = stream.parser.push(&chunk);
                continue;
            }
            Ok(None) => "it closed the connection".to_string(),
            Err(e) => describe_request_error(e),
        };
        return Err(format!("lost the connection to MCP server '{}': {}", connection.server.name, why));
    }
}

// ── SSE parsing ──────────────────────────────────────────────────────────────

/// One server-sent event. `name` is empty when the event does not name its
/// type.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct SseEvent {
    pub name: String,
    pub data: String,
}

/// Reads server-sent events from a body that arrives in pieces. A piece may
/// end anywhere, inside a character included.
#[derive(Debug, Default)]
pub(crate) struct SseParser {
    /// The bytes of the last line, which has no line end yet.
    partial: Vec<u8>,
    event: SseEvent,
}

impl SseParser {
    /// Read the next piece and return the events it completes.
    pub(crate) fn push(&mut self, bytes: &[u8]) -> Vec<SseEvent> {
        let mut events = Vec::new();
        self.partial.extend_from_slice(bytes);
        let Some(end) = self.partial.iter().rposition(|byte| *byte == b'\n') else {
            return events;
        };
        let rest = self.partial.split_off(end + 1);
        let complete = std::mem::replace(&mut self.partial, rest);
        for line in String::from_utf8_lossy(&complete).lines() {
            events.extend(self.read_line(line));
        }
        events
    }

    /// The event the body ended in the middle of, if it holds any data.
    pub(crate) fn finish(mut self) -> Option<SseEvent> {
        let last = std::mem::take(&mut self.partial);
        self.read_line(&String::from_utf8_lossy(&last)).or_else(|| self.read_line(""))
    }

    fn read_line(&mut self, line: &str) -> Option<SseEvent> {
        if line.is_empty() {
            let event = std::mem::take(&mut self.event);
            return (!event.data.is_empty()).then_some(event);
        }
        let (field, value) = line.split_once(':').unwrap_or((line, ""));
        let value = value.strip_prefix(' ').unwrap_or(value);
        match field {
            "data" => {
                if !self.event.data.is_empty() {
                    self.event.data.push('\n');
                }
                self.event.data.push_str(value);
            }
            "event" => self.event.name = value.to_string(),
            // `id` and `retry` are for resuming a stream, which the relay
            // does not do. A line that starts with a colon is a comment.
            _ => {}
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;
    use std::net::TcpStream;

    const KEY: &str = "sentinel-header-value";

    /// One request a test server received.
    #[derive(Debug, Clone)]
    struct Request {
        line: String,
        headers: String,
        body: String,
    }

    impl Request {
        fn header(&self, wanted: &str) -> Option<String> {
            self.headers.lines().find_map(|line| {
                let (name, value) = line.split_once(':')?;
                name.trim().eq_ignore_ascii_case(wanted).then(|| value.trim().to_string())
            })
        }

        fn id(&self) -> Value {
            serde_json::from_str::<Value>(&self.body).map(|body| body["id"].clone()).unwrap_or(Value::Null)
        }
    }

    /// Read one HTTP request: its headers, then `Content-Length` bytes.
    fn read_request(stream: &mut TcpStream) -> Option<Request> {
        let mut bytes = Vec::new();
        let mut chunk = [0u8; 4096];
        loop {
            let n = stream.read(&mut chunk).ok()?;
            if n == 0 {
                return None;
            }
            bytes.extend_from_slice(&chunk[..n]);
            let Some(end) = bytes.windows(4).position(|window| window == b"\r\n\r\n") else { continue };
            let head = String::from_utf8_lossy(&bytes[..end]).to_string();
            let (line, headers) = head.split_once("\r\n").unwrap_or((&head, ""));
            let mut request = Request { line: line.to_string(), headers: headers.to_string(), body: String::new() };
            let length: usize = request.header("content-length").and_then(|n| n.parse().ok()).unwrap_or(0);
            if bytes.len() >= end + 4 + length {
                request.body = String::from_utf8_lossy(&bytes[end + 4..]).to_string();
                return Some(request);
            }
        }
    }

    struct Server {
        origin: String,
        requests: Arc<Mutex<Vec<Request>>>,
    }

    impl Server {
        fn requests(&self) -> Vec<Request> {
            self.requests.lock().unwrap().clone()
        }
    }

    /// Serve each connection on its own thread. `answer` writes the response.
    fn serve(answer: impl Fn(&Request, &mut TcpStream) + Send + Sync + 'static) -> Server {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let requests = Arc::new(Mutex::new(Vec::new()));
        let (seen, answer) = (requests.clone(), Arc::new(answer));
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { return };
                let (seen, answer) = (seen.clone(), answer.clone());
                std::thread::spawn(move || {
                    if let Some(request) = read_request(&mut stream) {
                        seen.lock().unwrap().push(request.clone());
                        answer(&request, &mut stream);
                    }
                });
            }
        });
        Server { origin, requests }
    }

    fn respond(stream: &mut TcpStream, status: &str, headers: &str, body: &str) {
        // The client may have gone. The test looks at what it received.
        let _ = write!(
            stream,
            "HTTP/1.1 {}\r\nContent-Length: {}\r\nConnection: close\r\n{}\r\n{}",
            status,
            body.len(),
            headers,
            body
        );
    }

    fn respond_result(stream: &mut TcpStream, id: &Value) {
        let body = serde_json::json!({"jsonrpc": "2.0", "id": id, "result": {}}).to_string();
        respond(stream, "200 OK", "Content-Type: application/json\r\n", &body);
    }

    fn open_events(stream: &mut TcpStream) {
        let _ = write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n");
        let _ = stream.flush();
    }

    fn send_event(stream: &mut TcpStream, event: &str) {
        let _ = write!(stream, "{}\n\n", event);
        let _ = stream.flush();
    }

    fn remote(url: &str, transport: RemoteTransport, headers: &[(&'static str, &str)]) -> RemoteServer {
        let headers =
            headers.iter().map(|(name, value)| (HeaderName::from_static(name), value.parse().unwrap())).collect();
        RemoteServer {
            name: "remote".into(),
            url: url.parse().unwrap(),
            transport,
            headers: without_protocol_headers(headers),
            oauth: None,
        }
    }

    fn call(id: u64) -> String {
        serde_json::json!({"jsonrpc": "2.0", "id": id, "method": "tools/call"}).to_string()
    }

    /// Relay `lines` to `server` and return how it ended and what the agent
    /// was sent.
    async fn relay_lines(server: RemoteServer, limits: Limits, lines: &[String]) -> (Result<(), String>, Vec<Value>) {
        let (sender, receiver) = mpsc::channel(16);
        for line in lines {
            sender.send(Ok(line.clone())).await.unwrap();
        }
        drop(sender);
        let written: Arc<Mutex<Vec<u8>>> = Arc::default();
        let ended = relay(server, limits, receiver, written.clone()).await;
        let text = String::from_utf8(written.lock().unwrap().clone()).unwrap();
        (ended, text.lines().map(|line| serde_json::from_str(line).expect(line)).collect())
    }

    #[tokio::test]
    async fn headers_are_sent_without_a_token_and_never_replace_the_protocols() {
        let server = serve(|request, stream| respond_result(stream, &request.id()));
        let target = remote(
            &format!("{}/mcp", server.origin),
            RemoteTransport::StreamableHttp,
            &[
                ("x-api-key", KEY),
                ("authorization", "Basic abc"),
                ("content-type", "text/plain"),
                ("accept", "text/plain"),
                ("mcp-session-id", "forged"),
                ("mcp-protocol-version", "forged"),
            ],
        );
        let (ended, sent) = relay_lines(target, Limits::default(), &[call(1)]).await;
        assert_eq!(ended, Ok(()));
        assert_eq!(sent[0]["id"], 1);
        let request = &server.requests()[0];
        assert_eq!(request.header("x-api-key").as_deref(), Some(KEY));
        assert_eq!(request.header("authorization").as_deref(), Some("Basic abc"));
        assert_eq!(request.header("content-type").as_deref(), Some("application/json"));
        assert_eq!(request.header("accept").as_deref(), Some("application/json, text/event-stream"));
        assert_eq!(request.header("mcp-session-id"), None);
        assert_ne!(request.header("mcp-protocol-version").as_deref(), Some("forged"));
    }

    #[tokio::test]
    async fn an_oauth_token_provides_the_authorization_header() {
        let server = serve(|request, stream| respond_result(stream, &request.id()));
        let mut target = remote(
            &format!("{}/mcp", server.origin),
            RemoteTransport::StreamableHttp,
            &[("x-api-key", KEY), ("authorization", "Basic abc")],
        );
        target.oauth = Some(OAuthAccess { saved_url: server.origin.clone(), token: tokio::sync::Mutex::new("tok".into()) });
        relay_lines(target, Limits::default(), &[call(1)]).await.0.unwrap();
        let request = &server.requests()[0];
        assert_eq!(request.header("authorization").as_deref(), Some("Bearer tok"));
        assert_eq!(request.header("x-api-key").as_deref(), Some(KEY));
    }

    #[tokio::test]
    async fn a_refusal_without_a_token_is_not_retried() {
        let server = serve(|_, stream| respond(stream, "401 Unauthorized", "", "no"));
        let target = remote(&server.origin, RemoteTransport::StreamableHttp, &[("x-api-key", KEY)]);
        let (ended, sent) = relay_lines(target, Limits::default(), &[call(7)]).await;
        assert_eq!(ended, Ok(()), "one refused request does not end the relay");
        assert_eq!((sent[0]["id"].clone(), sent[0]["error"]["code"].clone()), (7.into(), (-401).into()));
        let message = sent[0]["error"]["message"].as_str().unwrap_or_default();
        assert!(message.contains("in Automatic"), "{message}");
        assert!(!message.contains(KEY), "{message}");
        assert_eq!(server.requests().len(), 1);
    }

    #[tokio::test]
    async fn a_redirect_to_another_origin_is_not_followed() {
        let elsewhere = serve(|request, stream| respond_result(stream, &request.id()));
        let location = format!("Location: {}/mcp\r\n", elsewhere.origin);
        for status in ["302 Found", "307 Temporary Redirect", "308 Permanent Redirect"] {
            let location = location.clone();
            let server = serve(move |_, stream| respond(stream, status, &location, ""));
            for transport in [RemoteTransport::StreamableHttp, RemoteTransport::LegacySse] {
                let target = remote(&server.origin, transport, &[("x-api-key", KEY)]);
                let (ended, sent) = relay_lines(target, Limits::default(), &[call(1)]).await;
                let message = match ended {
                    Ok(()) => sent[0]["error"]["message"].to_string(),
                    Err(message) => message,
                };
                assert!(message.contains("redirected to another address"), "{message}");
                assert!(!message.contains(KEY));
            }
        }
        assert!(elsewhere.requests().is_empty(), "nothing reached the other origin");
    }

    #[tokio::test]
    async fn a_redirect_on_the_same_origin_is_followed() {
        let server = serve(|request, stream| {
            if request.line.contains("/old") {
                respond(stream, "307 Temporary Redirect", "Location: /new\r\n", "");
            } else {
                respond_result(stream, &request.id());
            }
        });
        let target =
            remote(&format!("{}/old", server.origin), RemoteTransport::StreamableHttp, &[("x-api-key", KEY)]);
        let (_, sent) = relay_lines(target, Limits::default(), &[call(1)]).await;
        assert_eq!(sent[0]["id"], 1);
        assert_eq!(server.requests()[1].header("x-api-key").as_deref(), Some(KEY));
    }

    #[tokio::test]
    async fn a_long_call_neither_times_out_nor_holds_up_others() {
        let server = serve(|request, stream| {
            if request.id() == 1 {
                open_events(stream);
                for step in 0..8 {
                    std::thread::sleep(Duration::from_millis(100));
                    let progress = r#"{"jsonrpc":"2.0","method":"notifications/progress","params":{"progress":"#;
                    send_event(stream, &format!("data: {}{}}}}}", progress, step));
                }
                send_event(stream, r#"data: {"jsonrpc":"2.0","id":1,"result":{}}"#);
            } else {
                respond_result(stream, &request.id());
            }
        });
        let target = remote(&server.origin, RemoteTransport::StreamableHttp, &[("x-api-key", KEY)]);
        // The call takes longer than the idle limit, and is never idle that long.
        let limits = Limits { connect: Duration::from_secs(5), idle: Duration::from_millis(500) };
        let (ended, sent) = relay_lines(target, limits, &[call(1), call(2)]).await;
        assert_eq!(ended, Ok(()));
        let at = |id: u64| sent.iter().position(|message| message["id"] == id).expect("answered");
        assert!(at(2) < at(1), "the second call did not wait for the first: {sent:?}");
        assert_eq!(sent.iter().filter(|message| message["method"] == "notifications/progress").count(), 8);
        assert!(sent[at(1)].get("error").is_none());
    }

    #[tokio::test]
    async fn a_silent_server_and_a_cut_stream_are_answered_with_an_error() {
        let server = serve(|request, stream| {
            if request.id() == 1 {
                std::thread::sleep(Duration::from_secs(3));
            } else {
                open_events(stream);
                send_event(stream, ": nothing more");
            }
        });
        let target = remote(&server.origin, RemoteTransport::StreamableHttp, &[("x-api-key", KEY)]);
        let limits = Limits { connect: Duration::from_secs(5), idle: Duration::from_millis(300) };
        let (ended, sent) = relay_lines(target, limits, &[call(1), call(2)]).await;
        assert_eq!(ended, Ok(()));
        assert_eq!(sent.len(), 2, "{sent:?}");
        for message in &sent {
            assert_eq!(message["error"]["code"], NOT_ANSWERED);
            let text = message["error"]["message"].as_str().unwrap();
            assert!(!text.contains(KEY) && !text.contains(&server.origin), "{text}");
        }
    }

    #[tokio::test]
    async fn the_agreed_protocol_version_and_session_are_sent_on_every_later_request() {
        // The client asks for 2025-11-25 and the server agrees 2025-03-26.
        // Neither is the constant, and each stage shows which value it sends.
        let server = serve(|request, stream| {
            if request.body.contains("\"initialize\"") {
                let answer = r#"{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":"2025-03-26","capabilities":{}}}"#;
                respond(stream, "200 OK", "Content-Type: application/json\r\nMcp-Session-Id: s-1\r\n", answer);
            } else {
                respond(stream, "202 Accepted", "", "");
            }
        });
        let lines = [
            r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25"}}"#,
            r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
            r#"{"jsonrpc":"2.0","method":"notifications/roots/list_changed"}"#,
        ]
        .map(str::to_string);
        let target = remote(&server.origin, RemoteTransport::StreamableHttp, &[("x-api-key", KEY)]);
        relay_lines(target, Limits::default(), &lines).await.0.unwrap();
        let sent: Vec<_> = server
            .requests()
            .iter()
            .map(|request| (request.header("mcp-protocol-version").unwrap(), request.header("mcp-session-id")))
            .collect();
        let later = ("2025-03-26".to_string(), Some("s-1".to_string()));
        assert_eq!(sent, [("2025-11-25".to_string(), None), later.clone(), later]);
    }

    /// A legacy SSE server: GET opens the stream and names `endpoint`, and
    /// each POST is answered on the stream.
    fn serve_legacy(endpoint: &'static str) -> Server {
        let (answers, waiting) = std::sync::mpsc::channel::<Value>();
        let waiting = Mutex::new(waiting);
        let answers = Mutex::new(answers);
        serve(move |request, stream| {
            if request.line.starts_with("GET") {
                open_events(stream);
                send_event(stream, &format!("event: endpoint\ndata: {}", endpoint));
                while let Ok(id) = waiting.lock().unwrap().recv() {
                    let answer = serde_json::json!({"jsonrpc": "2.0", "id": id, "result": {}});
                    send_event(stream, &format!("event: message\ndata: {}", answer));
                }
            } else {
                let _ = answers.lock().unwrap().send(request.id());
                respond(stream, "202 Accepted", "", "Accepted");
            }
        })
    }

    #[tokio::test]
    async fn a_legacy_sse_server_is_posted_to_at_the_endpoint_it_names() {
        let server = serve_legacy("/messages?session=1");
        let target = remote(&format!("{}/sse", server.origin), RemoteTransport::LegacySse, &[("x-api-key", KEY)]);
        let (ended, sent) = relay_lines(target, Limits::default(), &[call(1), call(2)]).await;
        assert_eq!(ended, Ok(()));
        assert_eq!(sent.len(), 2, "each answer once, and no receipt: {sent:?}");
        let requests = server.requests();
        assert!(requests[0].line.starts_with("GET /sse "), "{}", requests[0].line);
        assert_eq!(requests[0].header("accept").as_deref(), Some("text/event-stream"));
        for request in &requests[1..] {
            assert!(request.line.starts_with("POST /messages?session=1 "), "{}", request.line);
        }
        assert!(requests.iter().all(|request| request.header("x-api-key").as_deref() == Some(KEY)));
    }

    #[tokio::test]
    async fn a_legacy_endpoint_on_another_origin_is_refused() {
        let elsewhere = serve(|_, stream| respond(stream, "202 Accepted", "", ""));
        let endpoint: &'static str = Box::leak(format!("{}/messages", elsewhere.origin).into_boxed_str());
        let server = serve_legacy(endpoint);
        let target = remote(&server.origin, RemoteTransport::LegacySse, &[("x-api-key", KEY)]);
        let (ended, _) = relay_lines(target, Limits::default(), &[call(1)]).await;
        assert!(ended.unwrap_err().contains("endpoint on another address"));
        assert!(elsewhere.requests().is_empty(), "nothing reached the other origin");
    }

    #[tokio::test]
    async fn an_sse_server_with_no_stream_is_spoken_to_over_the_newer_transport() {
        let server = serve(|request, stream| {
            if request.line.starts_with("GET") {
                respond(stream, "405 Method Not Allowed", "", "");
            } else {
                respond_result(stream, &request.id());
            }
        });
        let target = remote(&format!("{}/sse", server.origin), RemoteTransport::LegacySse, &[("x-api-key", KEY)]);
        let (ended, sent) = relay_lines(target, Limits::default(), &[call(1)]).await;
        assert_eq!(ended, Ok(()));
        assert_eq!(sent[0]["id"], 1);
        assert!(server.requests()[1].line.starts_with("POST /sse "));
    }

    #[test]
    fn events_are_read_whatever_pieces_they_arrive_in() {
        let body = ": hello\nevent: endpoint\r\ndata: /a\r\n\r\ndata: {\"é\":\ndata: 1}\n\nid: 4\n\ndata:last";
        let expected = [
            SseEvent { name: "endpoint".into(), data: "/a".into() },
            SseEvent { name: String::new(), data: "{\"é\":\n1}".into() },
            SseEvent { name: String::new(), data: "last".into() },
        ];
        for size in 1..=body.len() {
            let mut parser = SseParser::default();
            let mut events: Vec<SseEvent> =
                body.as_bytes().chunks(size).flat_map(|piece| parser.push(piece)).collect();
            events.extend(parser.finish());
            assert_eq!(events, expected, "pieces of {size}");
        }
    }
}
