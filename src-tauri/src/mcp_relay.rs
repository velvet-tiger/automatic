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
//!
//! A server that restarts forgets the session, and a load balancer closes
//! streams that are quiet for long. The agent cannot see either, so the relay
//! repeats the agent's handshake and goes on. A message is sent again only
//! when the server refused it (404 for a session it does not know, 401 or 403
//! for a token). After a lost connection the server may already have run a
//! tool call, so the call is never sent again. When the lost stream had event
//! ids, the relay asks for the rest of it with a GET. Otherwise the request is
//! answered with an error.

use std::collections::VecDeque;
use std::io::Write;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use reqwest::header::{HeaderMap, HeaderName, HeaderValue, ACCEPT, AUTHORIZATION, CONTENT_TYPE};
use reqwest::{redirect, StatusCode, Url};
use serde_json::Value;
use tokio::sync::{mpsc, watch, Notify};
use tokio::task::JoinSet;

use crate::core::describe_request_error;
use crate::oauth::NewerToken;
use crate::proxy::{
    is_token_expired, protocol_version_header_value, track_negotiated_protocol_version,
    track_requested_protocol_version, write_response, MCP_PROTOCOL_VERSION_HEADER, SESSION_HEADER,
};

/// The header that asks a server to continue a stream after an event.
const LAST_EVENT_HEADER: &str = "last-event-id";
/// The most redirects to follow within one origin.
const MAX_REDIRECTS: usize = 10;
/// How long a server may take to name its legacy SSE endpoint, or to answer a
/// handshake the relay repeats. A request also waits this long for a lost
/// legacy stream to come back.
const HANDSHAKE_WAIT: Duration = Duration::from_secs(30);
/// The first and the longest wait before a stream is opened again.
const FIRST_REOPEN_WAIT: Duration = Duration::from_millis(500);
const LONGEST_REOPEN_WAIT: Duration = Duration::from_secs(60);
/// A stream that stayed open this long worked, so the waits start again. One
/// that ends sooner counts as a failed attempt.
const WORKING_STREAM: Duration = Duration::from_secs(1);
/// How many attempts in a row to resume a call's stream may bring no new
/// event.
const MAX_RESUMES: u32 = 5;
/// How long the relay goes on once the agent closes stdin, so that requests
/// still running can finish.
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
    saved_url: String,
    /// Locked only to copy or replace it, so a refresh holds up no request
    /// whose token is still good.
    token: tokio::sync::Mutex<String>,
    /// Held while a newer token is fetched, so requests share one refresh.
    refreshing: tokio::sync::Mutex<()>,
}

impl OAuthAccess {
    pub(crate) fn new(saved_url: String, token: String) -> Self {
        Self { saved_url, token: tokio::sync::Mutex::new(token), refreshing: tokio::sync::Mutex::new(()) }
    }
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
        LAST_EVENT_HEADER,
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

/// The HTTP client for a server at `url`.
///
/// A proxy named by the environment is used only for an `https` URL, where it
/// cannot read what it carries. The environment comes from the agent's config
/// file, which a repository can commit, so it must not name a machine that
/// reads the server's keys.
fn http_client(url: &Url, limits: Limits, idle: Option<Duration>) -> Result<reqwest::Client, String> {
    let mut builder = reqwest::Client::builder()
        .connect_timeout(limits.connect)
        .tcp_keepalive(Duration::from_secs(30))
        .redirect(same_origin_redirects());
    if url.scheme() != "https" {
        builder = builder.no_proxy();
    }
    if let Some(idle) = idle {
        builder = builder.read_timeout(idle);
    }
    builder.build().map_err(|e| format!("failed to build HTTP client: {}", e))
}

// ── One connection to a server ───────────────────────────────────────────────

/// The state one run of the proxy keeps.
struct Connection {
    server: RemoteServer,
    limits: Limits,
    client: reqwest::Client,
    /// Where messages are posted: the server's URL, or the address a legacy
    /// SSE server named.
    post_to: Mutex<Url>,
    session_id: Mutex<Option<String>>,
    protocol_version: Mutex<Option<String>>,
    /// The agent's handshake, kept to repeat it for a new session.
    handshake: Mutex<Handshake>,
    /// Held while a session is renewed, so requests that find the same dead
    /// session renew it once.
    renewing: tokio::sync::Mutex<()>,
    /// The task that reads the server's own event stream.
    listener: Mutex<Option<tokio::task::AbortHandle>>,
    /// Whether a legacy SSE server's stream is open. It changes only while
    /// `awaited` is locked. Always true for the other transport.
    stream_open: watch::Sender<bool>,
    /// The requests a legacy SSE server has not answered yet, by id. Always
    /// empty for the other transport.
    awaited: Mutex<Vec<Value>>,
    /// Told when a message has to wait for a legacy stream to be opened again.
    stream_wanted: Notify,
    out: Output,
}

/// The two messages of the agent's handshake, as the agent sent them.
#[derive(Debug, Clone, Default)]
struct Handshake {
    initialize: Option<String>,
    initialized: Option<String>,
}

/// The messages of one response, read as they arrive: each event of an event
/// stream, or a whole body of another type.
struct Messages {
    response: reqwest::Response,
    /// `None` for a body that is not an event stream.
    parser: Option<SseParser>,
    body: Vec<u8>,
    ready: VecDeque<SseEvent>,
    ended: bool,
    /// The event this stream was asked to continue from.
    resumed_from: Option<String>,
}

impl Messages {
    fn of(response: reqwest::Response) -> Self {
        let parser = is_event_stream(&response).then(SseParser::default);
        Self { response, parser, body: Vec::new(), ready: VecDeque::new(), ended: false, resumed_from: None }
    }

    fn is_stream(&self) -> bool {
        self.parser.is_some()
    }

    /// The id of the last whole event, if the server gave one it can continue
    /// from.
    fn last_event_id(&self) -> Option<HeaderValue> {
        let id = self.parser.as_ref()?.last_id.as_deref()?;
        HeaderValue::from_str(id).ok()
    }

    /// Whether this response brought an event after the one it was asked to
    /// continue from.
    fn has_new_event(&self) -> bool {
        self.parser.as_ref().is_some_and(|parser| parser.last_id != self.resumed_from)
    }

    /// How long the server asks to be left before a stream is opened again.
    fn retry(&self) -> Option<Duration> {
        self.parser.as_ref()?.retry
    }

    /// This stream as the rest of `lost`. It can be continued from the same
    /// event until it brings a newer one.
    fn continuing(mut self, lost: &Messages) -> Self {
        if let (Some(parser), Some(earlier)) = (&mut self.parser, &lost.parser) {
            parser.last_id = earlier.last_id.clone();
            parser.retry = earlier.retry;
            self.resumed_from = earlier.last_id.clone();
        }
        self
    }

    /// The next message, or `None` after the last one. An error means the
    /// response was cut off.
    async fn next(&mut self) -> Result<Option<SseEvent>, String> {
        loop {
            if let Some(event) = self.ready.pop_front() {
                return Ok(Some(event));
            }
            if self.ended {
                return Ok(None);
            }
            let chunk = self.response.chunk().await.map_err(|e| {
                self.ended = true;
                describe_request_error(e)
            })?;
            match (&mut self.parser, chunk) {
                (Some(parser), Some(chunk)) => self.ready.extend(parser.push(&chunk)),
                (Some(parser), None) => {
                    self.ended = true;
                    // A connection that is cut can look like the end of the
                    // body, so the last event may be half a message.
                    let last = parser.finish();
                    self.ready.extend(last.filter(|event| serde_json::from_str::<Value>(&event.data).is_ok()));
                }
                (None, Some(chunk)) => self.body.extend_from_slice(&chunk),
                (None, None) => {
                    self.ended = true;
                    let data = String::from_utf8_lossy(&std::mem::take(&mut self.body)).into_owned();
                    if !data.trim().is_empty() {
                        self.ready.push_back(SseEvent { name: String::new(), data });
                    }
                }
            }
        }
    }
}

/// The waits between attempts to open a stream. They grow while attempts fail
/// or streams end at once, and start again after a stream that worked.
struct ReopenWait {
    next: Duration,
    /// When the last attempt started.
    attempted: tokio::time::Instant,
}

impl ReopenWait {
    fn new() -> Self {
        Self { next: FIRST_REOPEN_WAIT, attempted: tokio::time::Instant::now() }
    }

    /// Wait before the next attempt. The last stream was open for `lasted`,
    /// which is zero when it did not open.
    ///
    /// A message that starts to wait for the stream ends the pause, and the
    /// waits start again. Attempts still start at least
    /// [`FIRST_REOPEN_WAIT`] apart.
    async fn pause(&mut self, lasted: Duration, wanted: &Notify) {
        if lasted >= WORKING_STREAM {
            self.next = FIRST_REOPEN_WAIT;
        }
        let earliest = self.attempted + FIRST_REOPEN_WAIT;
        let when_wanted = async {
            wanted.notified().await;
            tokio::time::sleep_until(earliest).await;
        };
        tokio::select! {
            () = tokio::time::sleep(self.next) => self.next = (self.next * 2).min(LONGEST_REOPEN_WAIT),
            () = when_wanted => self.next = FIRST_REOPEN_WAIT,
        }
        self.attempted = tokio::time::Instant::now();
    }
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

/// Whether an answer to a message means the token was refused. Some servers
/// answer an expired token with 403.
fn refuses_message(status: StatusCode) -> bool {
    is_token_expired(status.as_u16())
}

/// Whether an answer to the GET of a streamable HTTP server's event stream
/// means the token was refused. The relay opens streams without an agent asking, and a server can
/// answer 403 because it offers none, so a 403 is not worth a refresh.
fn refuses_stream(status: StatusCode) -> bool {
    status == StatusCode::UNAUTHORIZED
}

/// Send the request `build` makes from the server's headers. When the answer
/// is one `refuses_token` accepts, get a newer OAuth token and send again. A
/// server with no token gets one attempt: its headers cannot be refreshed.
///
/// A newer token that someone else stored can be out of date as well, so then
/// the request is sent a third time, with a token refreshed for it.
async fn send_signed_in(
    server: &RemoteServer,
    refuses_token: fn(StatusCode) -> bool,
    build: impl Fn(HeaderMap) -> reqwest::RequestBuilder,
) -> Result<reqwest::Response, String> {
    let Some(oauth) = &server.oauth else {
        return build(request_headers(server, None)?).send().await.map_err(describe_request_error);
    };
    let mut token = oauth.token.lock().await.clone();
    let mut just_refreshed = false;
    loop {
        let response = build(request_headers(server, Some(&token))?).send().await.map_err(describe_request_error)?;
        if just_refreshed || !refuses_token(response.status()) {
            return Ok(response);
        }
        match newer_token(server, oauth, &token).await {
            Ok(newer) => {
                just_refreshed = newer.refreshed;
                token = newer.token;
            }
            Err(e) => {
                eprintln!("mcp-proxy: the OAuth token of '{}' was refused and not refreshed: {}", server.name, e);
                return Ok(response);
            }
        }
    }
}

/// A token newer than `refused`. Requests run side by side, and so do the
/// proxies of other agents, so one of them may have refreshed it already.
async fn newer_token(server: &RemoteServer, oauth: &OAuthAccess, refused: &str) -> Result<NewerToken, String> {
    let _one_at_a_time = oauth.refreshing.lock().await;
    let current = oauth.token.lock().await.clone();
    if current != refused {
        return Ok(NewerToken { token: current, refreshed: false });
    }
    let newer = crate::oauth::newer_token(&server.name, &oauth.saved_url, refused).await?;
    *oauth.token.lock().await = newer.token.clone();
    Ok(newer)
}

/// The session a response starts or belongs to.
fn session_of(response: &reqwest::Response) -> Option<String> {
    response.headers().get(SESSION_HEADER).and_then(|id| id.to_str().ok()).map(str::to_string)
}

impl Connection {
    /// The headers of one request in `session`.
    fn session_headers(&self, mut headers: HeaderMap, session: Option<&str>, version: Option<&str>) -> HeaderMap {
        headers.insert(
            HeaderName::from_static(MCP_PROTOCOL_VERSION_HEADER),
            protocol_version_header_value(version),
        );
        if let Some(session) = session.and_then(|id| HeaderValue::from_str(id).ok()) {
            headers.insert(HeaderName::from_static(SESSION_HEADER), session);
        }
        headers
    }

    /// Post one message to the server in `session`.
    async fn post_in(&self, message: &str, session: Option<&str>) -> Result<reqwest::Response, String> {
        let version = self.protocol_version.lock().unwrap().clone();
        let url = self.post_to.lock().unwrap().clone();
        send_signed_in(&self.server, refuses_message, |headers| {
            let mut headers = self.session_headers(headers, session, version.as_deref());
            headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
            headers.insert(ACCEPT, HeaderValue::from_static("application/json, text/event-stream"));
            self.client.post(url.clone()).headers(headers).body(message.to_string())
        })
        .await
    }

    /// Post one message to the server. A server that does not know the
    /// session any more gets the message again in a new one: it refused the
    /// message, so it has not acted on it.
    async fn post(self: &Arc<Self>, message: &str) -> Result<reqwest::Response, String> {
        let session = self.session_id.lock().unwrap().clone();
        let response = self.post_in(message, session.as_deref()).await?;
        let streamable = self.server.transport == RemoteTransport::StreamableHttp;
        let Some(dead) = session.filter(|_| streamable && response.status() == StatusCode::NOT_FOUND) else {
            return Ok(response);
        };
        self.renew_session(&dead)
            .await
            .map_err(|e| format!("its session ended, and a new one could not be started: {}", e))?;
        let session = self.session_id.lock().unwrap().clone();
        self.post_in(message, session.as_deref()).await
    }

    /// Start a new session in place of `dead`, unless another request already
    /// has.
    async fn renew_session(self: &Arc<Self>, dead: &str) -> Result<(), String> {
        let _one_at_a_time = self.renewing.lock().await;
        if self.session_id.lock().unwrap().as_deref() != Some(dead) {
            return Ok(());
        }
        self.repeat_handshake(None).await?;
        self.listen();
        Ok(())
    }

    /// Send the agent's handshake again. The answer is not passed on, because
    /// the agent already has one. It arrives on `stream` for a legacy SSE
    /// server, and in the response for any other. Does nothing when the agent
    /// has not sent a handshake.
    async fn repeat_handshake(&self, stream: Option<&mut Messages>) -> Result<(), String> {
        let Handshake { initialize, initialized } = self.handshake.lock().unwrap().clone();
        let Some(initialize) = initialize else {
            return Ok(());
        };
        let handshake = async {
            let request: Value = serde_json::from_str(&initialize).map_err(|e| e.to_string())?;
            let response = self.post_in(&initialize, None).await?;
            if !response.status().is_success() {
                return Err(refusal(&self.server, response).await);
            }
            let session = session_of(&response);
            let mut own;
            let messages = match stream {
                Some(stream) => stream,
                None => {
                    own = Messages::of(response);
                    &mut own
                }
            };
            self.read_handshake_answer(&request, messages).await?;
            if let Some(initialized) = initialized {
                let response = self.post_in(&initialized, session.as_deref()).await?;
                if !response.status().is_success() {
                    return Err(refusal(&self.server, response).await);
                }
            }
            *self.session_id.lock().unwrap() = session;
            Ok(())
        };
        tokio::time::timeout(HANDSHAKE_WAIT, handshake).await.map_err(|_| "it did not answer in time".to_string())?
    }

    /// Read `messages` up to the answer to the `initialize` request `request`,
    /// and pass on any other message before it.
    async fn read_handshake_answer(&self, request: &Value, messages: &mut Messages) -> Result<(), String> {
        let wanted = request_ids(request);
        while let Some(event) = messages.next().await? {
            if !event.is_message() {
                continue;
            }
            if !answered_ids(&event.data).iter().any(|id| wanted.contains(id)) {
                self.write(&event.data)?;
                continue;
            }
            if serde_json::from_str::<Value>(&event.data).is_ok_and(|answer| answer.get("error").is_some()) {
                return Err("it refused the handshake".into());
            }
            track_negotiated_protocol_version(&self.protocol_version, request, &event.data, "application/json");
            return Ok(());
        }
        Err("it did not answer the handshake".into())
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

    /// Post `message` and write what the server answers. Returns once every
    /// request in it is answered. An error means the agent can no longer be
    /// written to. Anything that goes wrong with the server is an answer to
    /// the agent.
    async fn exchange(self: &Arc<Self>, request: Value, message: String) -> Result<(), String> {
        let mut unanswered = request_ids(&request);
        let not_answered = |why: String| format!("MCP server '{}' did not answer: {}", self.server.name, why);
        let legacy = self.server.transport == RemoteTransport::LegacySse;
        if legacy {
            // Before the POST: the answer can arrive on the stream first.
            if let Err(e) = self.await_on_stream(&unanswered).await {
                return self.write_error(&unanswered, NOT_ANSWERED, &not_answered(e));
            }
        }
        let response = match self.post(&message).await {
            Ok(response) => response,
            Err(e) => {
                let unanswered = if legacy { self.stop_awaiting(&unanswered) } else { unanswered };
                return self.write_error(&unanswered, NOT_ANSWERED, &not_answered(e));
            }
        };
        let status = response.status();
        if !status.is_success() {
            let text = refusal(&self.server, response).await;
            let unanswered = if legacy { self.stop_awaiting(&unanswered) } else { unanswered };
            return self.write_error(&unanswered, -i64::from(status.as_u16()), &text);
        }
        self.keep_session(&request, &response);
        if legacy {
            // The answer arrives on the stream. The POST's body is a receipt.
            return Ok(());
        }

        let mut messages = Messages::of(response);
        let mut barren = 0;
        let ended = loop {
            if unanswered.is_empty() && messages.is_stream() {
                // A server may keep the stream open for later messages. The
                // agent's next request does not wait for them.
                self.pass_on_in_background(messages);
                return Ok(());
            }
            let ended = match messages.next().await {
                Ok(Some(event)) => {
                    if event.is_message() {
                        self.deliver(&request, &event.data, &mut unanswered)?;
                    }
                    continue;
                }
                Ok(None) => "its response ended without an answer".to_string(),
                Err(e) => e,
            };
            if unanswered.is_empty() {
                break ended;
            }
            match self.resume(&messages, &mut barren).await {
                Some(rest) => messages = rest,
                None => break ended,
            }
        };
        if unanswered.is_empty() {
            return Ok(());
        }
        self.write_error(&unanswered, NOT_ANSWERED, &not_answered(ended))
    }

    /// The rest of a call's event stream, `lost`, that ended before the
    /// answer. `None` when the server cannot continue it.
    ///
    /// A server may close a stream on purpose and expect this. It asks with a
    /// GET that names the last event, so the call itself is not sent again.
    /// `barren` counts the attempts since the last new event, and after
    /// [`MAX_RESUMES`] of them the call is given up.
    ///
    /// A resumed stream that stays open and silent has only the idle limit: a
    /// server that never replays looks the same as a tool that is slow.
    async fn resume(&self, lost: &Messages, barren: &mut u32) -> Option<Messages> {
        let last_event = lost.last_event_id()?;
        if lost.has_new_event() {
            *barren = 0;
        }
        let mut wait = lost.retry().unwrap_or(FIRST_REOPEN_WAIT).clamp(FIRST_REOPEN_WAIT, LONGEST_REOPEN_WAIT);
        while *barren < MAX_RESUMES {
            *barren += 1;
            tokio::time::sleep(wait).await;
            match self.open_event_stream(Some(&last_event)).await {
                Ok(rest) => return rest.map(|rest| rest.continuing(lost)),
                Err(e) => eprintln!("mcp-proxy: a stream of '{}' was not resumed: {}", self.server.name, e),
            }
            wait = (wait * 2).min(LONGEST_REOPEN_WAIT);
        }
        None
    }

    /// Keep the session a response starts. Once there is one, only the answer
    /// to `initialize` may change it: a late answer still names the session
    /// that was replaced.
    fn keep_session(&self, request: &Value, response: &reqwest::Response) {
        let mut session = self.session_id.lock().unwrap();
        if session.is_none() || is_method(request, "initialize") {
            if let Some(id) = session_of(response) {
                *session = Some(id);
            }
        }
    }

    /// Pass on what is left of `messages`, on a task of its own. It ends with
    /// the stream, or when the agent cannot be written to.
    fn pass_on_in_background(self: &Arc<Self>, mut messages: Messages) {
        let connection = self.clone();
        tokio::spawn(async move {
            while let Ok(Some(event)) = messages.next().await {
                if event.is_message() && connection.write(&event.data).is_err() {
                    return;
                }
            }
        });
    }

    /// Note that the answers to `ids` are due on the legacy stream. Waits for
    /// a lost stream to be opened again.
    async fn await_on_stream(&self, ids: &[Value]) -> Result<(), String> {
        let mut open = self.stream_open.subscribe();
        loop {
            if !*open.borrow() {
                self.stream_wanted.notify_one();
            }
            tokio::time::timeout(HANDSHAKE_WAIT, open.wait_for(|open| *open))
                .await
                .map_err(|_| "the connection was lost".to_string())?
                .map_err(|e| e.to_string())?;
            let mut awaited = self.awaited.lock().unwrap();
            // It may have closed again since. The lock keeps it as it is.
            if *self.stream_open.borrow() {
                awaited.extend(ids.iter().cloned());
                return Ok(());
            }
        }
    }

    /// Stop waiting for the answers to `ids`. Returns the ones that were still
    /// awaited, so that no request is answered twice.
    fn stop_awaiting(&self, ids: &[Value]) -> Vec<Value> {
        let mut awaited = self.awaited.lock().unwrap();
        let (stopped, left) = awaited.drain(..).partition(|id| ids.contains(id));
        *awaited = left;
        stopped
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

    // ── The server's own event stream ────────────────────────────────────────

    /// Read the event stream a streamable HTTP server may offer for messages
    /// that belong to no request, on a task of its own. Replaces the task for
    /// an earlier session.
    fn listen(self: &Arc<Self>) {
        let connection = self.clone();
        let task = tokio::spawn(async move { connection.read_event_stream().await });
        let earlier = self.listener.lock().unwrap().replace(task.abort_handle());
        if let Some(earlier) = earlier {
            earlier.abort();
        }
    }

    /// Open the stream, pass on its messages, and open it again when it ends.
    /// Returns when the server does not offer one, or does not know the
    /// session any more. The next request then renews the session, which
    /// starts this again.
    ///
    /// A stream whose events have ids is continued after the last one, once
    /// the time the server asked for is over. A server that refuses that is
    /// asked for a stream from the start.
    async fn read_event_stream(&self) {
        let mut wait = ReopenWait::new();
        let mut earlier: Option<Messages> = None;
        loop {
            let mut lasted = Duration::ZERO;
            let last_event = earlier.as_ref().and_then(Messages::last_event_id);
            match self.open_event_stream(last_event.as_ref()).await {
                Ok(None) if last_event.is_some() => earlier = None,
                Ok(None) => return,
                Ok(Some(mut messages)) => {
                    if let Some(earlier) = &earlier {
                        messages = messages.continuing(earlier);
                    }
                    let opened = Instant::now();
                    while let Ok(Some(event)) = messages.next().await {
                        if event.is_message() && self.write(&event.data).is_err() {
                            return;
                        }
                    }
                    lasted = opened.elapsed();
                    earlier = Some(messages);
                }
                Err(e) => eprintln!("mcp-proxy: the event stream of '{}' is not open: {}", self.server.name, e),
            }
            let asked = earlier.as_ref().and_then(Messages::retry).unwrap_or_default().min(LONGEST_REOPEN_WAIT);
            tokio::join!(wait.pause(lasted, &self.stream_wanted), tokio::time::sleep(asked));
        }
    }

    /// Ask for the server's own event stream, or for the rest of the stream
    /// that `last_event` was on. `None` when the server refuses, as with 405,
    /// or answers with something else. An error is worth another attempt.
    async fn open_event_stream(&self, last_event: Option<&HeaderValue>) -> Result<Option<Messages>, String> {
        let version = self.protocol_version.lock().unwrap().clone();
        let session = self.session_id.lock().unwrap().clone();
        let url = self.server.url.clone();
        let response = send_signed_in(&self.server, refuses_stream, |headers| {
            let mut headers = self.session_headers(headers, session.as_deref(), version.as_deref());
            headers.insert(ACCEPT, HeaderValue::from_static("text/event-stream"));
            if let Some(last_event) = last_event {
                headers.insert(HeaderName::from_static(LAST_EVENT_HEADER), last_event.clone());
            }
            self.client.get(url.clone()).headers(headers)
        })
        .await?;
        let status = response.status();
        if status.is_server_error() && status != StatusCode::NOT_IMPLEMENTED {
            return Err(format!("HTTP {}", status.as_u16()));
        }
        Ok((status.is_success() && is_event_stream(&response)).then(|| Messages::of(response)))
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

fn is_method(message: &Value, method: &str) -> bool {
    message.get("method").and_then(Value::as_str) == Some(method)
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

/// The agent's lines. They are read while other work goes on too, because
/// that is the only way to see that the agent has gone.
struct AgentLines {
    receiver: mpsc::Receiver<std::io::Result<String>>,
    /// Lines that arrived during other work.
    early: VecDeque<std::io::Result<String>>,
    /// When the agent closed stdin.
    closed: Option<tokio::time::Instant>,
}

impl AgentLines {
    fn new(receiver: mpsc::Receiver<std::io::Result<String>>) -> Self {
        Self { receiver, early: VecDeque::new(), closed: None }
    }

    /// The next line, or `None` after the last one. Dropping the future loses
    /// no line.
    async fn next(&mut self) -> Option<std::io::Result<String>> {
        if let Some(line) = self.early.pop_front() {
            return Some(line);
        }
        if self.closed.is_none() {
            let line = self.receiver.recv().await;
            if line.is_some() {
                return line;
            }
            self.closed = Some(tokio::time::Instant::now());
        }
        None
    }

    /// Run `work`, and keep lines that arrive meanwhile for [`Self::next`].
    /// `None` when stdin closed and `work` did not end before
    /// [`Self::last_moment`].
    async fn read_during<T>(&mut self, work: impl std::future::Future<Output = T>) -> Option<T> {
        tokio::pin!(work);
        while self.closed.is_none() {
            tokio::select! {
                biased;
                done = &mut work => return Some(done),
                line = self.receiver.recv() => match line {
                    Some(line) => self.early.push_back(line),
                    None => self.closed = Some(tokio::time::Instant::now()),
                },
            }
        }
        tokio::time::timeout_at(self.last_moment(), work).await.ok()
    }

    /// When the relay must end: [`SHUTDOWN_WAIT`] after stdin closed.
    fn last_moment(&self) -> tokio::time::Instant {
        self.closed.unwrap_or_else(tokio::time::Instant::now) + SHUTDOWN_WAIT
    }
}

/// Relay the agent's messages from `lines` to `server`, and what the server
/// sends to `out`. Ends when `lines` does, after a short wait for requests
/// still running.
///
/// An error means the relay cannot go on: a line that is not JSON, an agent
/// that cannot be written to, or a legacy SSE server that could not be reached
/// at the start. A request the server fails is answered with an error, and the
/// relay goes on.
pub(crate) async fn relay(
    server: RemoteServer,
    limits: Limits,
    lines: mpsc::Receiver<std::io::Result<String>>,
    out: Output,
) -> Result<(), String> {
    let mut lines = AgentLines::new(lines);
    let client = http_client(&server.url, limits, Some(limits.idle))?;
    let legacy = match server.transport {
        RemoteTransport::StreamableHttp => None,
        RemoteTransport::LegacySse => match lines.read_during(open_legacy_stream(&server, limits)).await {
            Some(opened) => opened?,
            // The agent has gone.
            None => return Ok(()),
        },
    };
    let (server, post_to, stream) = match legacy {
        Some((endpoint, stream)) => (server, endpoint, Some(stream)),
        // Some servers saved as SSE only speak the newer transport.
        None => {
            let url = server.url.clone();
            (RemoteServer { transport: RemoteTransport::StreamableHttp, ..server }, url, None)
        }
    };
    let connection = Arc::new(Connection {
        server,
        limits,
        client,
        post_to: Mutex::new(post_to),
        session_id: Mutex::new(None),
        protocol_version: Mutex::new(None),
        handshake: Mutex::default(),
        renewing: tokio::sync::Mutex::new(()),
        listener: Mutex::new(None),
        stream_open: watch::Sender::new(true),
        awaited: Mutex::new(Vec::new()),
        stream_wanted: Notify::new(),
        out,
    });

    let mut running: JoinSet<Result<(), String>> = JoinSet::new();
    let mut listening: JoinSet<Result<(), String>> = JoinSet::new();
    if let Some(stream) = stream {
        listening.spawn(read_legacy_stream(connection.clone(), stream));
    }
    loop {
        tokio::select! {
            line = lines.next() => {
                let Some(line) = line else { break };
                let line = line.map_err(|e| format!("could not read from the agent: {}", e))?;
                let accepted = lines.read_during(accept_line(&connection, line.trim(), &mut running)).await;
                // `None` when the agent has gone and the handshake has no answer.
                let Some(accepted) = accepted else { break };
                accepted?;
            }
            Some(finished) = running.join_next() => finished.map_err(|e| e.to_string())??,
            Some(ended) = listening.join_next() => return ended.map_err(|e| e.to_string())?,
        }
    }
    // A request that outlasts the wait is dropped: the agent has gone.
    let _ = tokio::time::timeout_at(lines.last_moment(), finish(&connection, &mut running)).await;
    if let Some(listener) = connection.listener.lock().unwrap().take() {
        listener.abort();
    }
    Ok(())
}

/// Send one line from the agent. The handshake is waited for until it is
/// answered, because later requests need the session and version it agrees.
/// Everything else runs on its own in `running`.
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
    if is_method(&request, "initialize") {
        // It asks for a new session, so it is not sent in the old one.
        *connection.session_id.lock().unwrap() = None;
        *connection.handshake.lock().unwrap() = Handshake { initialize: Some(line.to_string()), initialized: None };
        return connection.exchange(request, line.to_string()).await;
    }
    if is_method(&request, "notifications/initialized") {
        connection.handshake.lock().unwrap().initialized = Some(line.to_string());
        connection.exchange(request, line.to_string()).await?;
        if connection.server.transport == RemoteTransport::StreamableHttp {
            connection.listen();
        }
        return Ok(());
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

/// Open the server's event stream and wait for the address to post to.
/// `None` when the server has no such stream, so it speaks the newer
/// transport at this URL.
///
/// The stream has no idle limit: it is silent whenever nothing is asked.
async fn open_legacy_stream(
    server: &RemoteServer,
    limits: Limits,
) -> Result<Option<(Url, Messages)>, String> {
    let failed = |why: String| format!("could not connect to MCP server '{}': {}", server.name, why);
    let client = http_client(&server.url, limits, None)?;
    // This stream is the connection itself, so a 403 is worth a refresh.
    let request = send_signed_in(server, refuses_message, |mut headers| {
        headers.insert(ACCEPT, HeaderValue::from_static("text/event-stream"));
        client.get(server.url.clone()).headers(headers)
    });
    let response = tokio::time::timeout(HANDSHAKE_WAIT, request)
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

    let mut stream = Messages::of(response);
    let read_endpoint = async {
        while let Some(event) = stream.next().await? {
            if event.name == "endpoint" {
                return Ok(event.data);
            }
        }
        Err("it closed the stream before it named an endpoint".to_string())
    };
    let endpoint = tokio::time::timeout(HANDSHAKE_WAIT, read_endpoint)
        .await
        .map_err(|_| failed("it did not name an endpoint in time".into()))?
        .map_err(failed)?;
    let endpoint = endpoint_on_origin(&server.url, &endpoint).map_err(failed)?;
    Ok(Some((endpoint, stream)))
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

/// Pass on every message of a legacy stream, and open it again whenever it
/// ends. Returns only when the agent cannot be written to, which ends the
/// relay.
async fn read_legacy_stream(connection: Arc<Connection>, mut stream: Messages) -> Result<(), String> {
    let name = &connection.server.name;
    let mut wait = ReopenWait::new();
    let mut opened = Instant::now();
    loop {
        let why = connection.pass_on_answers(&mut stream).await?;
        let lost = {
            let mut awaited = connection.awaited.lock().unwrap();
            connection.stream_open.send_replace(false);
            std::mem::take(&mut *awaited)
        };
        eprintln!("mcp-proxy: lost the connection to MCP server '{}': {}", name, why);
        if !lost.is_empty() {
            // The server may have acted on these, so they are not sent again.
            let text = format!("MCP server '{}' closed the connection before it answered: {}", name, why);
            connection.write_error(&lost, NOT_ANSWERED, &text)?;
        }
        let mut lasted = opened.elapsed();
        stream = loop {
            wait.pause(lasted, &connection.stream_wanted).await;
            match connection.reopen_legacy_stream().await {
                Ok(stream) => break stream,
                Err(e) => eprintln!("mcp-proxy: {}", e),
            }
            lasted = Duration::ZERO;
        };
        opened = Instant::now();
        let _awaited = connection.awaited.lock().unwrap();
        connection.stream_open.send_replace(true);
    }
}

impl Connection {
    /// Pass on the messages of a legacy stream until it ends, and return why
    /// it did. An error means the agent cannot be written to.
    async fn pass_on_answers(&self, stream: &mut Messages) -> Result<String, String> {
        // Only the answer to `initialize` names a version, so any message can
        // be checked as if it were that answer.
        let initialize = serde_json::json!({ "method": "initialize" });
        loop {
            let event = match stream.next().await {
                Ok(Some(event)) => event,
                Ok(None) => return Ok("it closed the stream".to_string()),
                Err(e) => return Ok(e),
            };
            if event.is_message() {
                self.stop_awaiting(&answered_ids(&event.data));
                self.deliver(&initialize, &event.data, &mut Vec::new())?;
            }
        }
    }

    /// Open a legacy stream again, post to the address it names, and repeat
    /// the agent's handshake on it.
    async fn reopen_legacy_stream(&self) -> Result<Messages, String> {
        let (endpoint, mut stream) = open_legacy_stream(&self.server, self.limits)
            .await?
            .ok_or_else(|| format!("MCP server '{}' no longer offers an event stream", self.server.name))?;
        *self.post_to.lock().unwrap() = endpoint;
        self.repeat_handshake(Some(&mut stream))
            .await
            .map_err(|e| format!("MCP server '{}' did not start a new session: {}", self.server.name, e))?;
        Ok(stream)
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

impl SseEvent {
    /// Whether it carries a JSON-RPC message, and is not one of the server's
    /// own events, such as `endpoint` or a keepalive.
    fn is_message(&self) -> bool {
        self.name.is_empty() || self.name == "message"
    }
}

/// Reads server-sent events from a body that arrives in pieces. A piece may
/// end anywhere, inside a character included.
#[derive(Debug, Default)]
pub(crate) struct SseParser {
    /// The bytes of the last line, which has no line end yet.
    partial: Vec<u8>,
    event: SseEvent,
    /// The id the event being read gives, which counts once the event ends.
    id: Option<String>,
    /// The id of the last whole event that gave one. An empty id clears it.
    last_id: Option<String>,
    /// How long the server asks to be left before a stream is opened again.
    retry: Option<Duration>,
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

    /// The event the body ended in the middle of, if it holds any data. Its id
    /// does not count, because the event is not whole.
    pub(crate) fn finish(&mut self) -> Option<SseEvent> {
        let last = std::mem::take(&mut self.partial);
        // An empty rest is not the blank line that ends an event.
        let ended = if last.is_empty() { None } else { self.read_line(&String::from_utf8_lossy(&last)) };
        self.id = None;
        ended.or_else(|| self.read_line(""))
    }

    fn read_line(&mut self, line: &str) -> Option<SseEvent> {
        if line.is_empty() {
            // An event with an id and no data is not passed on, but its id
            // counts. A server sends one to say where a stream can continue.
            if let Some(id) = self.id.take() {
                self.last_id = (!id.is_empty()).then_some(id);
            }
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
            "id" if !value.contains('\0') => self.id = Some(value.to_string()),
            "retry" => self.retry = value.parse().ok().map(Duration::from_millis).or(self.retry),
            // A line that starts with a colon is a comment.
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
        target.oauth = Some(OAuthAccess::new(server.origin.clone(), "tok".into()));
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
            .filter(|request| request.line.starts_with("POST"))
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

    /// A relay whose agent is still there: it can send more lines, and its
    /// output can be read meanwhile.
    struct Agent {
        lines: mpsc::Sender<std::io::Result<String>>,
        written: Arc<Mutex<Vec<u8>>>,
        relay: tokio::task::JoinHandle<Result<(), String>>,
    }

    impl Agent {
        fn start(server: RemoteServer) -> Self {
            let (lines, receiver) = mpsc::channel(16);
            let written: Arc<Mutex<Vec<u8>>> = Arc::default();
            let relay = tokio::spawn(relay(server, Limits::default(), receiver, written.clone()));
            Self { lines, written, relay }
        }

        async fn send(&self, line: &str) {
            self.lines.send(Ok(line.to_string())).await.unwrap();
        }

        fn received(&self) -> Vec<Value> {
            let text = String::from_utf8(self.written.lock().unwrap().clone()).unwrap();
            text.lines().map(|line| serde_json::from_str(line).expect(line)).collect()
        }

        /// Wait for the first message `wanted` accepts.
        async fn wait_for(&self, what: &str, wanted: impl Fn(&Value) -> bool) -> Value {
            for _ in 0..500 {
                if let Some(found) = self.received().into_iter().find(|message| wanted(message)) {
                    return found;
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            panic!("no {what} in {:?}", self.received());
        }

        /// Close stdin and wait for the relay to end.
        async fn finish(self) -> Result<(), String> {
            drop(self.lines);
            self.relay.await.unwrap()
        }
    }

    const INITIALIZE: &str =
        r#"{"jsonrpc":"2.0","id":"init","method":"initialize","params":{"protocolVersion":"2025-11-25"}}"#;
    const INITIALIZED: &str = r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#;

    fn is_initialize(request: &Request) -> bool {
        request.body.contains("\"initialize\"")
    }

    #[tokio::test]
    async fn a_handshake_stream_held_open_does_not_hold_up_the_next_messages() {
        let server = serve(|request, stream| {
            if is_initialize(request) {
                open_events(stream);
                send_event(stream, r#"data: {"jsonrpc":"2.0","id":"init","result":{"protocolVersion":"2025-03-26"}}"#);
                std::thread::sleep(Duration::from_secs(2));
                send_event(stream, r#"data: {"jsonrpc":"2.0","method":"notifications/late"}"#);
                std::thread::sleep(Duration::from_secs(60));
            } else if request.line.starts_with("GET") {
                respond(stream, "405 Method Not Allowed", "", "");
            } else if request.id().is_null() {
                respond(stream, "202 Accepted", "", "");
            } else {
                respond_result(stream, &request.id());
            }
        });
        let agent = Agent::start(remote(&server.origin, RemoteTransport::StreamableHttp, &[("x-api-key", KEY)]));
        let started = Instant::now();
        for line in [INITIALIZE, INITIALIZED, &call(1)] {
            agent.send(line).await;
        }
        agent.wait_for("answer to the call", |message| message["id"] == 1).await;
        assert!(started.elapsed() < Duration::from_secs(2), "it waited for the stream");
        assert_eq!(server.requests().last().unwrap().header("mcp-protocol-version").as_deref(), Some("2025-03-26"));
        agent.wait_for("late message", |message| message["method"] == "notifications/late").await;
        let closing = Instant::now();
        assert_eq!(agent.finish().await, Ok(()));
        assert!(closing.elapsed() < Duration::from_secs(5), "the open stream held up the end");
    }

    #[tokio::test]
    async fn the_servers_own_event_stream_is_opened_after_the_handshake_and_again_when_it_ends() {
        let opened = Arc::new(Mutex::new(0));
        let count = opened.clone();
        let server = serve(move |request, stream| {
            if request.line.starts_with("GET") {
                let stream_number = {
                    let mut count = count.lock().unwrap();
                    *count += 1;
                    *count
                };
                open_events(stream);
                send_event(stream, "event: keepalive\ndata: not a message");
                send_event(stream, &format!(r#"data: {{"jsonrpc":"2.0","method":"notifications/n{stream_number}"}}"#));
                if stream_number > 1 {
                    std::thread::sleep(Duration::from_secs(60));
                }
            } else if is_initialize(request) {
                let answer = r#"{"jsonrpc":"2.0","id":"init","result":{"protocolVersion":"2025-03-26"}}"#;
                respond(stream, "200 OK", "Content-Type: application/json\r\nMcp-Session-Id: s-1\r\n", answer);
            } else {
                respond(stream, "202 Accepted", "", "");
            }
        });
        let agent = Agent::start(remote(&server.origin, RemoteTransport::StreamableHttp, &[("x-api-key", KEY)]));
        agent.send(INITIALIZE).await;
        agent.wait_for("answer", |message| message["id"] == "init").await;
        assert!(!server.requests().iter().any(|request| request.line.starts_with("GET")), "opened too early");
        agent.send(INITIALIZED).await;
        for method in ["notifications/n1", "notifications/n2"] {
            agent.wait_for(method, |message| message["method"] == method).await;
        }
        for request in server.requests().iter().filter(|request| request.line.starts_with("GET")) {
            assert_eq!(request.header("accept").as_deref(), Some("text/event-stream"));
            assert_eq!(request.header("mcp-session-id").as_deref(), Some("s-1"));
            assert_eq!(request.header("mcp-protocol-version").as_deref(), Some("2025-03-26"));
            assert_eq!(request.header("x-api-key").as_deref(), Some(KEY));
        }
        assert_eq!(agent.finish().await, Ok(()));
    }

    #[tokio::test]
    async fn a_server_without_its_own_event_stream_is_asked_once() {
        let server = serve(|request, stream| {
            if request.line.starts_with("GET") {
                respond(stream, "405 Method Not Allowed", "", "");
            } else if request.id().is_null() {
                respond(stream, "202 Accepted", "", "");
            } else {
                respond_result(stream, &request.id());
            }
        });
        let agent = Agent::start(remote(&server.origin, RemoteTransport::StreamableHttp, &[("x-api-key", KEY)]));
        agent.send(INITIALIZE).await;
        agent.send(INITIALIZED).await;
        tokio::time::sleep(FIRST_REOPEN_WAIT * 3).await;
        assert_eq!(server.requests().iter().filter(|request| request.line.starts_with("GET")).count(), 1);
        assert_eq!(agent.received().len(), 1, "the refusal is not shown to the agent");
        assert_eq!(agent.finish().await, Ok(()));
    }

    /// A server that forgets its sessions when `restart` is set. It answers a
    /// call only in a session it knows.
    fn serve_sessions(restart: Arc<std::sync::atomic::AtomicBool>, ran: Arc<Mutex<Vec<Value>>>) -> Server {
        use std::sync::atomic::Ordering;
        let current = Mutex::new((0, false));
        serve(move |request, stream| {
            let mut session = current.lock().unwrap();
            if restart.swap(false, Ordering::SeqCst) {
                *session = (session.0, false);
            }
            if is_initialize(request) {
                assert_eq!(request.header("mcp-session-id"), None);
                *session = (session.0 + 1, true);
                let answer = r#"{"jsonrpc":"2.0","id":"init","result":{"protocolVersion":"2025-03-26"}}"#;
                let headers = format!("Content-Type: application/json\r\nMcp-Session-Id: s-{}\r\n", session.0);
                return respond(stream, "200 OK", &headers, answer);
            }
            let known = session.1 && request.header("mcp-session-id") == Some(format!("s-{}", session.0));
            drop(session);
            if !known {
                respond(stream, "404 Not Found", "", "no such session");
            } else if request.line.starts_with("GET") {
                respond(stream, "405 Method Not Allowed", "", "");
            } else if request.id().is_null() {
                respond(stream, "202 Accepted", "", "");
            } else {
                ran.lock().unwrap().push(request.id());
                respond_result(stream, &request.id());
            }
        })
    }

    #[tokio::test]
    async fn a_session_the_server_forgot_is_started_again_and_each_call_runs_once() {
        let restart = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let ran: Arc<Mutex<Vec<Value>>> = Arc::default();
        let server = serve_sessions(restart.clone(), ran.clone());
        let agent = Agent::start(remote(&server.origin, RemoteTransport::StreamableHttp, &[("x-api-key", KEY)]));
        for line in [INITIALIZE, INITIALIZED, &call(1)] {
            agent.send(line).await;
        }
        agent.wait_for("first answer", |message| message["id"] == 1).await;

        restart.store(true, std::sync::atomic::Ordering::SeqCst);
        for id in [2, 3, 4] {
            agent.send(&call(id)).await;
        }
        for id in [2, 3, 4] {
            let answer = agent.wait_for("answer after the restart", |message| message["id"] == id).await;
            assert!(answer.get("error").is_none(), "{answer}");
        }
        let mut ran = ran.lock().unwrap().clone();
        ran.sort_by_key(Value::as_u64);
        assert_eq!(ran, [1, 2, 3, 4]);
        assert_eq!(server.requests().iter().filter(|request| is_initialize(request)).count(), 2, "one new session");
        assert_eq!(agent.received().iter().filter(|message| message["id"] == "init").count(), 1);
        assert_eq!(agent.finish().await, Ok(()));
    }

    #[tokio::test]
    async fn a_404_that_a_new_session_does_not_cure_is_answered_once() {
        let server = serve(|request, stream| {
            if is_initialize(request) {
                let answer = r#"{"jsonrpc":"2.0","id":"init","result":{}}"#;
                respond(stream, "200 OK", "Content-Type: application/json\r\nMcp-Session-Id: s\r\n", answer);
            } else {
                respond(stream, "404 Not Found", "", "no");
            }
        });
        let target = remote(&server.origin, RemoteTransport::StreamableHttp, &[("x-api-key", KEY)]);
        let (ended, sent) = relay_lines(target, Limits::default(), &[INITIALIZE.to_string(), call(1)]).await;
        assert_eq!(ended, Ok(()));
        let answers: Vec<_> = sent.iter().filter(|message| message["id"] == 1).collect();
        assert_eq!(answers.len(), 1, "{sent:?}");
        assert_eq!(answers[0]["error"]["code"], -404);
        assert_eq!(server.requests().iter().filter(|request| request.id() == 1).count(), 2, "sent again once");
    }

    #[tokio::test]
    async fn a_call_is_not_sent_again_after_a_lost_connection() {
        // The server reads the call and closes the connection.
        let server = serve(|_, _| {});
        let target = remote(&server.origin, RemoteTransport::StreamableHttp, &[("x-api-key", KEY)]);
        let (_, sent) = relay_lines(target, Limits::default(), &[call(1)]).await;
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0]["error"]["code"], NOT_ANSWERED);
        assert_eq!(server.requests().len(), 1);
    }

    #[tokio::test]
    async fn a_success_that_holds_no_answer_is_answered_with_an_error() {
        let server = serve(|request, stream| match request.id().as_u64() {
            Some(1) => respond(stream, "200 OK", "Content-Type: application/json\r\n", ""),
            Some(2) => respond(stream, "202 Accepted", "", ""),
            _ => respond(stream, "200 OK", "Content-Type: text/event-stream\r\n", ""),
        });
        let target = remote(&server.origin, RemoteTransport::StreamableHttp, &[("x-api-key", KEY)]);
        let (ended, sent) = relay_lines(target, Limits::default(), &[call(1), call(2), call(3)]).await;
        assert_eq!(ended, Ok(()));
        assert_eq!(sent.len(), 3, "{sent:?}");
        for id in [1, 2, 3] {
            let answer = sent.iter().find(|message| message["id"] == id).expect("answered");
            assert_eq!(answer["error"]["code"], NOT_ANSWERED, "{answer}");
        }
    }

    // ── A refused OAuth token ────────────────────────────────────────────────

    /// A server that accepts only `Bearer fresh`, and its token endpoint.
    fn serve_oauth() -> Server {
        serve(|request, stream| {
            if request.line.starts_with("POST /token ") {
                // Long enough for the other refused request to ask as well.
                std::thread::sleep(Duration::from_millis(200));
                let token = r#"{"access_token":"fresh","token_type":"Bearer"}"#;
                respond(stream, "200 OK", "Content-Type: application/json\r\n", token);
            } else if request.header("authorization").as_deref() == Some("Bearer fresh") {
                respond_result(stream, &request.id());
            } else {
                respond(stream, "401 Unauthorized", "", "expired");
            }
        })
    }

    /// `server` signed in with a token it no longer accepts. `name` is one no
    /// other test uses, because all tests share one secret store.
    fn signed_in(server: &Server, name: &str) -> RemoteServer {
        let saved_url = format!("{}/mcp", server.origin);
        let credentials = serde_json::json!({
            "client_id": "client", "access_token": "stale", "refresh_token": "refresh",
            "token_endpoint": format!("{}/token", server.origin), "acquired_at": 0
        });
        // A refreshed token is kept only for a server the library still has.
        let config = serde_json::json!({ "type": "http", "url": saved_url });
        crate::core::save_mcp_server_config(name, &config.to_string()).unwrap();
        crate::proxy::store_oauth_token(name, &saved_url, "stale").unwrap();
        crate::proxy::store_oauth_credentials(name, &saved_url, &credentials.to_string()).unwrap();
        let mut target = remote(&saved_url, RemoteTransport::StreamableHttp, &[]);
        target.name = name.into();
        target.oauth = Some(OAuthAccess::new(saved_url, "stale".into()));
        target
    }

    fn count(server: &Server, start: &str) -> usize {
        server.requests().iter().filter(|request| request.line.starts_with(start)).count()
    }

    #[tokio::test]
    async fn a_refused_token_is_refreshed_and_the_request_sent_again() {
        let _home = crate::core::temp_test_home();
        let server = serve_oauth();
        let target = signed_in(&server, "relay-refresh-fixture");
        let (ended, sent) = relay_lines(target, Limits::default(), &[call(1)]).await;
        assert_eq!(ended, Ok(()));
        assert_eq!(sent.len(), 1);
        assert!(sent[0].get("error").is_none(), "{sent:?}");
        assert_eq!((count(&server, "POST /mcp "), count(&server, "POST /token ")), (2, 1));
    }

    #[tokio::test]
    async fn two_refused_requests_share_one_refresh() {
        let _home = crate::core::temp_test_home();
        let server = serve_oauth();
        let target = signed_in(&server, "relay-shared-refresh-fixture");
        let (ended, sent) = relay_lines(target, Limits::default(), &[call(1), call(2)]).await;
        assert_eq!(ended, Ok(()));
        assert_eq!(sent.len(), 2);
        assert!(sent.iter().all(|message| message.get("error").is_none()), "{sent:?}");
        assert_eq!((count(&server, "POST /mcp "), count(&server, "POST /token ")), (4, 1));
    }

    /// Two agents each run a proxy for the same server, and both see the
    /// expired token. The provider takes each refresh token once.
    #[tokio::test]
    async fn two_proxies_with_the_same_expired_token_refresh_it_once() {
        let _home = crate::core::temp_test_home();
        let server = serve_oauth();
        let name = "relay-two-proxies-fixture";
        let (first, second) = (signed_in(&server, name), signed_in(&server, name));
        let third = signed_in(&server, name);
        let (lines, later) = ([call(1)], [call(1)]);
        let ((_, one), (_, two)) = tokio::join!(
            relay_lines(first, Limits::default(), &lines),
            relay_lines(second, Limits::default(), &lines)
        );
        for sent in [one, two] {
            assert!(sent.len() == 1 && sent[0].get("error").is_none(), "{sent:?}");
        }
        assert_eq!(count(&server, "POST /token "), 1);

        // One that was idle meanwhile still has the old token in memory, and
        // what is stored has expired as well.
        crate::proxy::store_oauth_token(name, &format!("{}/mcp", server.origin), "newer but expired").unwrap();
        let (_, sent) = relay_lines(third, Limits::default(), &later).await;
        assert!(sent[0].get("error").is_none(), "{sent:?}");
        assert_eq!(count(&server, "POST /token "), 2);
    }

    #[tokio::test]
    async fn a_403_on_the_event_stream_does_not_refresh_the_token() {
        let _home = crate::core::temp_test_home();
        let server = serve(|request, stream| {
            if request.line.starts_with("GET") {
                respond(stream, "403 Forbidden", "", "no stream here");
            } else if request.id().is_null() {
                respond(stream, "202 Accepted", "", "");
            } else {
                respond_result(stream, &request.id());
            }
        });
        let agent = Agent::start(signed_in(&server, "relay-get-403-fixture"));
        for line in [INITIALIZE, INITIALIZED, &call(1)] {
            agent.send(line).await;
        }
        agent.wait_for("answer", |message| message["id"] == 1).await;
        tokio::time::sleep(FIRST_REOPEN_WAIT).await;
        assert_eq!((count(&server, "GET "), count(&server, "POST /token ")), (1, 0));
        assert_eq!(agent.finish().await, Ok(()));
    }

    #[tokio::test]
    async fn a_403_on_a_legacy_stream_refreshes_the_token() {
        let _home = crate::core::temp_test_home();
        let server = serve(|request, stream| {
            if request.line.starts_with("POST /token ") {
                respond(stream, "200 OK", "Content-Type: application/json\r\n", r#"{"access_token":"new","token_type":"Bearer"}"#);
            } else if request.header("authorization").as_deref() != Some("Bearer new") {
                respond(stream, "403 Forbidden", "", "expired");
            } else {
                open_events(stream);
                let _ = write!(stream, "event: endpoint\ndata: /messages\n\n");
            }
        });
        let mut remote = signed_in(&server, "relay-legacy-403-fixture");
        remote.transport = RemoteTransport::LegacySse;
        let opened = open_legacy_stream(&remote, Limits::default()).await.expect("opens");
        assert!(opened.is_some_and(|(endpoint, _)| endpoint.path() == "/messages"));
        assert_eq!(count(&server, "POST /token "), 1);
    }

    #[tokio::test]
    async fn a_refresh_that_waits_holds_up_no_request_with_a_good_token() {
        let _home = crate::core::temp_test_home();
        let server = serve(|request, stream| respond_result(stream, &request.id()));
        let remote = signed_in(&server, "relay-slow-refresh-fixture");
        let _refreshing = remote.oauth.as_ref().unwrap().refreshing.lock().await;
        let client = reqwest::Client::new();
        let request = send_signed_in(&remote, refuses_message, |headers| {
            client.post(remote.url.clone()).headers(headers).body(call(1))
        });
        let response = tokio::time::timeout(Duration::from_secs(5), request).await.expect("not held up").expect("answered");
        assert!(response.status().is_success());
    }

    #[tokio::test]
    async fn the_servers_own_stream_continues_after_its_last_event() {
        for refuses_ids in [false, true] {
            let server = serve(move |request, stream| {
                if request.line.starts_with("GET") {
                    if refuses_ids && request.header("last-event-id").is_some() {
                        return respond(stream, "400 Bad Request", "", "");
                    }
                    open_events(stream);
                    send_event(stream, "id: seven\nretry: 900\ndata: {\"jsonrpc\":\"2.0\",\"method\":\"notifications/x\"}");
                } else if request.id().is_null() {
                    respond(stream, "202 Accepted", "", "");
                } else {
                    respond_result(stream, &request.id());
                }
            });
            let agent = Agent::start(remote(&format!("{}/mcp", server.origin), RemoteTransport::StreamableHttp, &[]));
            agent.send(INITIALIZE).await;
            agent.send(INITIALIZED).await;
            let opened = Instant::now();
            let wanted = if refuses_ids { 3 } else { 2 };
            while count(&server, "GET ") < wanted {
                assert!(opened.elapsed() < Duration::from_secs(10), "the stream was not opened again");
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            assert!(opened.elapsed() >= Duration::from_millis(850), "the server asked for 900 ms");
            let ids: Vec<_> = server
                .requests()
                .iter()
                .filter(|request| request.line.starts_with("GET"))
                .take(wanted)
                .map(|request| request.header("last-event-id"))
                .collect();
            let seven = Some("seven".to_string());
            assert_eq!(ids, if refuses_ids { vec![None, seven, None] } else { vec![None, seven] });
            assert_eq!(agent.finish().await, Ok(()));
        }
    }

    // ── A call whose stream ends early ───────────────────────────────────────

    /// A server that closes the stream of the call with id 1 after an event
    /// with an id. `resumed` answers each GET that names an event, which are
    /// counted from 1.
    fn serve_resumable(resumed: impl Fn(usize, &mut TcpStream) + Send + Sync + 'static) -> Server {
        let gets = Mutex::new(0);
        serve(move |request, stream| {
            if request.header("last-event-id").is_some() {
                let number = {
                    let mut gets = gets.lock().unwrap();
                    *gets += 1;
                    *gets
                };
                resumed(number, stream);
            } else if request.line.starts_with("GET") {
                respond(stream, "405 Method Not Allowed", "", "");
            } else {
                open_events(stream);
                send_event(stream, "id: first\nretry: 10\ndata:");
                // Half an event. Its id does not count.
                let _ = write!(stream, "id: half\ndata: {{\"jsonrpc\":");
            }
        })
    }

    fn last_events(server: &Server) -> Vec<String> {
        server.requests().iter().filter_map(|request| request.header("last-event-id")).collect()
    }

    #[tokio::test]
    async fn a_call_whose_stream_ends_early_is_resumed_and_not_sent_again() {
        let server = serve_resumable(|number, stream| match number {
            1 => {
                open_events(stream);
                send_event(stream, "id: second\ndata: {\"jsonrpc\":\"2.0\",\"method\":\"notifications/progress\"}");
            }
            2 => respond(stream, "503 Service Unavailable", "", ""),
            _ => {
                open_events(stream);
                send_event(stream, "id: third\ndata: {\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{}}");
            }
        });
        let target = remote(&format!("{}/mcp", server.origin), RemoteTransport::StreamableHttp, &[("x-api-key", KEY)]);
        let (ended, sent) = relay_lines(target, Limits::default(), &[call(1)]).await;
        assert_eq!(ended, Ok(()));
        assert_eq!(sent.len(), 2, "{sent:?}");
        assert_eq!(sent[0]["method"], "notifications/progress");
        assert!(sent[1]["id"] == 1 && sent[1].get("error").is_none(), "{sent:?}");
        assert_eq!(last_events(&server), ["first", "second", "second"]);
        assert_eq!(count(&server, "POST "), 1, "the call was sent again");
        assert!(server.requests()[1..].iter().all(|request| {
            request.line.starts_with("GET /mcp ") && request.header("x-api-key").as_deref() == Some(KEY)
        }));
    }

    #[tokio::test]
    async fn a_call_that_cannot_be_resumed_is_answered_with_an_error() {
        // A stream that brings nothing new, over and over.
        let empty = serve_resumable(|_, stream| open_events(stream));
        let refused = serve_resumable(|_, stream| respond(stream, "400 Bad Request", "", ""));
        for (server, attempts) in [(empty, MAX_RESUMES as usize), (refused, 1)] {
            let target = remote(&server.origin, RemoteTransport::StreamableHttp, &[]);
            let (_, sent) = relay_lines(target, Limits::default(), &[call(1)]).await;
            assert_eq!(sent.len(), 1, "{sent:?}");
            assert_eq!(sent[0]["error"]["code"], NOT_ANSWERED);
            assert_eq!((last_events(&server).len(), count(&server, "POST ")), (attempts, 1));
        }
    }

    #[tokio::test]
    async fn a_call_is_not_resumed_on_another_origin() {
        let elsewhere = serve(|_, stream| open_events(stream));
        let location = format!("Location: {}/mcp\r\n", elsewhere.origin);
        let server = serve_resumable(move |_, stream| respond(stream, "307 Temporary Redirect", &location, ""));
        let target = remote(&server.origin, RemoteTransport::StreamableHttp, &[("x-api-key", KEY)]);
        let (_, sent) = relay_lines(target, Limits::default(), &[call(1)]).await;
        assert_eq!(sent[0]["error"]["code"], NOT_ANSWERED);
        assert!(elsewhere.requests().is_empty(), "nothing reached the other origin");
    }

    // ── The agent goes away ──────────────────────────────────────────────────

    #[tokio::test]
    async fn the_relay_ends_when_stdin_closes_during_a_handshake_nobody_answers() {
        let server = serve(|_, _| std::thread::sleep(Duration::from_secs(120)));
        let ends = |transport| {
            let agent = Agent::start(remote(&server.origin, transport, &[]));
            async move {
                agent.send(INITIALIZE).await;
                agent.send(&call(1)).await;
                tokio::time::sleep(Duration::from_millis(200)).await;
                let closed = Instant::now();
                assert_eq!(agent.finish().await, Ok(()));
                assert!(closed.elapsed() < SHUTDOWN_WAIT + Duration::from_secs(5), "{transport:?}");
            }
        };
        tokio::join!(ends(RemoteTransport::StreamableHttp), ends(RemoteTransport::LegacySse));
    }

    // ── The waits between streams ────────────────────────────────────────────

    /// How long [`ReopenWait::pause`] takes after a stream open for `lasted`.
    async fn paused(wait: &mut ReopenWait, lasted: Duration, wanted: &Notify) -> Duration {
        let started = tokio::time::Instant::now();
        wait.pause(lasted, wanted).await;
        started.elapsed()
    }

    #[tokio::test(start_paused = true)]
    async fn the_waits_grow_after_failures_and_start_again_after_a_stream_that_worked() {
        let nobody = Notify::new();
        let mut wait = ReopenWait::new();
        let mut expected = FIRST_REOPEN_WAIT;
        // It fails, or closes at once, every time.
        for lasted in [Duration::ZERO, Duration::from_millis(50)].repeat(5) {
            let took = paused(&mut wait, lasted, &nobody).await;
            assert!(took >= expected && took < expected + Duration::from_millis(5), "{took:?} for {expected:?}");
            expected = (expected * 2).min(LONGEST_REOPEN_WAIT);
        }
        assert_eq!(expected, LONGEST_REOPEN_WAIT);
        for _ in 0..5 {
            let took = paused(&mut wait, Duration::from_secs(5), &nobody).await;
            assert!(took < FIRST_REOPEN_WAIT + Duration::from_millis(5), "{took:?}");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_message_that_waits_opens_the_stream_early_and_a_dead_server_still_gets_growing_waits() {
        let wanted = Notify::new();
        let mut wait = ReopenWait::new();
        for _ in 0..8 {
            paused(&mut wait, Duration::ZERO, &wanted).await;
        }
        // The stream was open for a while, so nothing holds up the next one.
        tokio::time::sleep(Duration::from_secs(5)).await;
        wanted.notify_one();
        assert!(paused(&mut wait, Duration::from_secs(5), &wanted).await < Duration::from_millis(5));
        // Attempts that fail while messages keep arriving are spaced.
        for _ in 0..3 {
            wanted.notify_one();
            assert!(paused(&mut wait, Duration::ZERO, &wanted).await >= FIRST_REOPEN_WAIT);
        }
        // The same messages still wait, and no new one arrives.
        for factor in [1, 2, 4, 8] {
            assert!(paused(&mut wait, Duration::ZERO, &wanted).await >= FIRST_REOPEN_WAIT * factor);
        }
    }

    // ── A legacy stream that closes ──────────────────────────────────────────

    /// A load balancer that closes every stream after a while.
    #[tokio::test]
    async fn legacy_streams_that_keep_closing_hold_up_no_call_for_long() {
        let answers: Arc<Mutex<Option<std::sync::mpsc::Sender<Value>>>> = Arc::default();
        let server = serve(move |request, stream| {
            if request.line.starts_with("GET") {
                let (sender, receiver) = std::sync::mpsc::channel();
                *answers.lock().unwrap() = Some(sender);
                open_events(stream);
                send_event(stream, "event: endpoint\ndata: /messages");
                let closes = Instant::now() + WORKING_STREAM + Duration::from_millis(200);
                while let Ok(id) = receiver.recv_timeout(closes.saturating_duration_since(Instant::now())) {
                    send_event(stream, &format!("data: {}", serde_json::json!({"jsonrpc": "2.0", "id": id, "result": {}})));
                }
            } else {
                respond(stream, "202 Accepted", "", "");
                if let Some(answers) = &*answers.lock().unwrap() {
                    let _ = answers.send(request.id());
                }
            }
        });
        let agent = Agent::start(remote(&server.origin, RemoteTransport::LegacySse, &[]));
        for round in 1..=6 {
            // Each stream has closed by now, and the relay has or has not
            // opened the next one.
            tokio::time::sleep(WORKING_STREAM + Duration::from_millis(400)).await;
            let asked = Instant::now();
            agent.send(&call(round)).await;
            agent.wait_for("answer", |message| message["id"] == round).await;
            assert!(asked.elapsed() < Duration::from_secs(2), "call {round} took {:?}", asked.elapsed());
        }
        assert_eq!(agent.finish().await, Ok(()));
    }


    #[tokio::test]
    async fn a_closed_legacy_stream_is_opened_again_with_a_new_handshake() {
        // Each GET is a new session with an endpoint of its own. The first
        // stream closes when it gets the call with id 1.
        let streams: Arc<Mutex<Vec<std::sync::mpsc::Sender<Request>>>> = Arc::default();
        let server = serve(move |request, stream| {
            if request.line.starts_with("GET") {
                let (sender, receiver) = std::sync::mpsc::channel::<Request>();
                let number = {
                    let mut streams = streams.lock().unwrap();
                    streams.push(sender);
                    streams.len()
                };
                open_events(stream);
                send_event(stream, &format!("event: endpoint\ndata: /messages?session={number}"));
                while let Ok(posted) = receiver.recv() {
                    if number == 1 && posted.id() == 1 {
                        return;
                    }
                    if !posted.id().is_null() {
                        let answer = serde_json::json!({"jsonrpc": "2.0", "id": posted.id(), "result": {}});
                        send_event(stream, &format!("event: message\ndata: {}", answer));
                    }
                }
            } else {
                let number: usize = request.line.split(['=', ' ']).nth(2).unwrap().parse().unwrap();
                respond(stream, "202 Accepted", "", "Accepted");
                let _ = streams.lock().unwrap()[number - 1].send(request.clone());
            }
        });
        let agent = Agent::start(remote(&server.origin, RemoteTransport::LegacySse, &[("x-api-key", KEY)]));
        agent.send(INITIALIZE).await;
        agent.wait_for("handshake", |message| message["id"] == "init").await;
        agent.send(INITIALIZED).await;
        agent.send(&call(1)).await;
        let lost = agent.wait_for("answer to the lost call", |message| message["id"] == 1).await;
        assert_eq!(lost["error"]["code"], NOT_ANSWERED, "{lost}");

        // Sent while the stream is closed: it waits for the new one.
        agent.send(&call(2)).await;
        let answer = agent.wait_for("answer on the new stream", |message| message["id"] == 2).await;
        assert!(answer.get("error").is_none(), "{answer}");

        let bodies = |session: &str| -> Vec<String> {
            let posted = format!("POST /messages?session={session} ");
            server.requests().into_iter().filter(|r| r.line.starts_with(&posted)).map(|r| r.body).collect()
        };
        assert_eq!(bodies("2"), [INITIALIZE.to_string(), INITIALIZED.to_string(), call(2)]);
        assert!(!bodies("2").contains(&call(1)), "a call the server may have run was sent again");
        assert_eq!(agent.received().iter().filter(|message| message["id"] == "init").count(), 1);
        assert_eq!(agent.finish().await, Ok(()));
    }

    #[test]
    fn the_id_of_the_last_whole_event_is_kept() {
        for (body, expected) in [
            ("id: 1\ndata: a\n\n", Some("1")),
            ("id: 1\ndata:\n\n", Some("1")),
            ("id: 1\ndata: a\n\ndata: b\n\n", Some("1")),
            ("id: 1\ndata: a\n\nid: 2\ndata: b\n", Some("1")),
            ("id: 1\ndata: a\n\nid: 2\ndata: b\n\n", Some("2")),
            ("id: 1\ndata: a\n\nid\ndata: b\n\n", None),
            ("data: a\n\n", None),
        ] {
            let mut parser = SseParser::default();
            parser.push(body.as_bytes());
            parser.finish();
            assert_eq!(parser.last_id.as_deref(), expected, "{body:?}");
        }
        let mut parser = SseParser::default();
        parser.push(b"retry: 1500\n\nretry: soon\n\n");
        assert_eq!(parser.retry, Some(Duration::from_millis(1500)));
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
