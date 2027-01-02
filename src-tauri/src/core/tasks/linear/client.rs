//! HTTP calls to Linear's API.
//!
//! The key goes to one fixed address over HTTPS, in the `Authorization`
//! header and nowhere else. No redirect is followed. An error is always one
//! of the sentences in this file: Linear's own text is never passed on,
//! because a reply could repeat the request.

use std::sync::Arc;
use std::time::Duration;

use chrono::{DateTime, Utc};
use reqwest::header::{HeaderValue, AUTHORIZATION};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use super::queries::{
    self, KeyOwnerData, ProjectStatusesData, ProjectsData, Request, SetStatusData, StandingData,
    TaskData, TasksData,
};
use super::rate_limit::{wait_until, Waits};
use super::INTEGRATION;
use crate::core::integrations::{load_account_key, ApiKey, KeyOwner, NamedId};
use crate::core::run_blocking;
use crate::core::tasks::types::{
    ReadAt, TaskDetail, TaskError, TaskErrorKind, TaskList, TaskStanding, TeamStatuses,
};

/// The only address a key is sent to.
const API_URL: &str = "https://api.linear.app/graphql";
/// The time limit for one request, connection included.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
/// The largest response body read, in bytes. A larger one is refused.
const MAX_RESPONSE_BYTES: usize = 16 * 1024 * 1024;
const USER_AGENT: &str = "Automatic";
/// The longest project search sent, in characters.
const MAX_SEARCH_CHARS: usize = 200;
/// The oldest read a write may rest on. Linear has no way to change a task
/// only while it is as it was read.
pub(crate) const MAX_READ_AGE: Duration = Duration::from_secs(10);

/// The Linear projects a key can see, for the setup screen.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LinearProjects {
    pub projects: Vec<NamedId>,
    /// Whether there are more. A search finds the others.
    pub more: bool,
}

/// Whether a change that failed can have reached the task.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Reached {
    /// It was not sent, or Linear refused it outright.
    No,
    /// Linear answered with an error that does not say what it did.
    Answered,
    /// No answer that can be read came back.
    Maybe,
}

/// Why a change failed.
#[derive(Debug)]
pub(crate) struct WriteError {
    pub error: TaskError,
    pub reached: Reached,
}

impl WriteError {
    fn not_sent(error: TaskError) -> Self {
        Self { error, reached: Reached::No }
    }
}

/// Reads Linear, and changes the status of a task. It holds no key: each call loads the one of its account.
pub struct LinearClient {
    http: reqwest::Client,
    url: String,
    waits: Arc<Waits>,
}

impl LinearClient {
    pub fn new() -> Result<Self, TaskError> {
        Ok(Self { http: http_client(true, REQUEST_TIMEOUT)?, url: API_URL.to_string(), waits: Waits::shared() })
    }

    /// A client for a server on this machine, which has no HTTPS, with waits
    /// of its own.
    #[cfg(test)]
    pub(crate) fn for_test_server(url: &str, timeout: Duration) -> Self {
        let http = http_client(false, timeout).expect("client");
        Self { http, url: url.to_string(), waits: Arc::default() }
    }

    /// Let the next call for `account` through.
    pub(super) fn forget_wait(&self, account: &str) {
        self.waits.clear(account);
    }

    /// Who `key` belongs to. Linear refuses a key that does not work.
    pub(super) async fn key_owner(&self, key: &ApiKey) -> Result<KeyOwner, TaskError> {
        let data: KeyOwnerData = self.send(key, None, &queries::key_owner()).await?;
        Ok(data.into_owner())
    }

    /// The projects `account` can see, with `search` in their name when given.
    pub async fn list_projects(
        &self,
        account: &str,
        search: Option<&str>,
    ) -> Result<LinearProjects, TaskError> {
        let search: Option<String> = search
            .map(|text| text.trim().chars().take(MAX_SEARCH_CHARS).collect())
            .filter(|text: &String| !text.is_empty());
        let data: ProjectsData = self.read(account, &queries::projects(search.as_deref())).await?;
        let (projects, more) = data.into_parts();
        Ok(LinearProjects { projects, more })
    }

    /// The tasks of the Linear project `project`, in one request.
    pub(crate) async fn list_tasks(&self, account: &str, project: &str) -> Result<TaskList, TaskError> {
        let data: TasksData = self.read(account, &queries::tasks(project)).await?;
        data.into_list(Utc::now()).ok_or_else(|| {
            TaskError::new(
                TaskErrorKind::SourceMissing,
                "Linear no longer has this project, or your key cannot see it.",
            )
        })
    }

    /// The task with the id `id`, with its description and comments.
    pub(crate) async fn read_task(&self, account: &str, id: &str) -> Result<TaskDetail, TaskError> {
        let data: TaskData = self.read(account, &queries::task(id)).await?;
        data.into_detail(Utc::now()).ok_or_else(|| {
            TaskError::new(
                TaskErrorKind::NotFound,
                "Linear no longer has this task, or your key cannot see it.",
            )
        })
    }

    /// The statuses of every team of the Linear project `project`, and
    /// whether it has more teams than these.
    pub(crate) async fn project_statuses(&self, account: &str, project: &str) -> Result<(Vec<TeamStatuses>, bool), TaskError> {
        let data: ProjectStatusesData = self.read(account, &queries::project_statuses(project)).await?;
        data.into_statuses().map_err(|()| too_many_statuses())?.ok_or_else(|| {
            TaskError::new(
                TaskErrorKind::SourceMissing,
                "Linear no longer has this project, or your key cannot see it.",
            )
        })
    }

    /// Where the task `id` stands now, for a write.
    pub(crate) async fn task_standing(&self, account: &str, id: &str) -> Result<TaskStanding, TaskError> {
        let key = self.ready_key(account).await?;
        // Before the request, so the age counts the time it took.
        let read_at = ReadAt::now();
        let data: StandingData = self.send(&key, Some(account), &queries::task_standing(id)).await?;
        data.into_standing(read_at).map_err(|()| too_many_statuses())?.ok_or_else(|| {
            TaskError::new(
                TaskErrorKind::NotFound,
                "Linear no longer has this task, or your key cannot see it.",
            )
        })
    }

    /// Give the task of `standing` the status `status`. Takes the read the
    /// decision was made on, and sends nothing when that is too old. It never
    /// sends twice.
    pub(crate) async fn set_status(&self, account: &str, standing: &TaskStanding, status: &str) -> Result<(), WriteError> {
        let key = self.ready_key(account).await.map_err(WriteError::not_sent)?;
        // After the key: a keychain dialog can stay open for a long time.
        if standing.read_at.is_older_than(MAX_READ_AGE) {
            return Err(WriteError::not_sent(TaskError::new(
                TaskErrorKind::TimedOut,
                "It took too long to check the task, so it was not changed. Try again.",
            )));
        }
        let data: SetStatusData =
            self.exchange(&key, Some(account), &queries::set_status(&standing.task_id, status)).await.map_err(for_a_write)?;
        match data.confirms(status) {
            true => Ok(()),
            false => Err(WriteError { error: no_answer(), reached: Reached::Answered }),
        }
    }

    /// Send `request` with the key of `account`. Sends nothing while the
    /// account has to wait.
    async fn read<T: DeserializeOwned>(
        &self,
        account: &str,
        request: &Request,
    ) -> Result<T, TaskError> {
        let key = self.ready_key(account).await?;
        self.send(&key, Some(account), request).await
    }

    /// The key of `account`, or an error while the account has to wait.
    async fn ready_key(&self, account: &str) -> Result<ApiKey, TaskError> {
        let id = account.to_string();
        // The keychain may show a dialog.
        let key = run_blocking(move || load_account_key(INTEGRATION, &id))
            .await
            .map_err(TaskError::failed)??;
        if let Some(until) = self.waits.of(account, &key, Utc::now()) {
            return Err(rate_limited(until));
        }
        Ok(key)
    }

    async fn send<T: DeserializeOwned>(
        &self,
        key: &ApiKey,
        account: Option<&str>,
        request: &Request,
    ) -> Result<T, TaskError> {
        self.exchange(key, account, request).await.map_err(|failed| failed.error)
    }

    /// [`Self::send`], saying of a failure whether the request can have done
    /// something.
    async fn exchange<T: DeserializeOwned>(
        &self,
        key: &ApiKey,
        account: Option<&str>,
        request: &Request,
    ) -> Result<T, WriteError> {
        let response = self
            .http
            .post(&self.url)
            .header(AUTHORIZATION, authorization(key).map_err(WriteError::not_sent)?)
            .json(request)
            .send()
            .await
            .map_err(|e| WriteError {
                reached: if e.is_connect() { Reached::No } else { Reached::Maybe },
                error: connection_error(&e),
            })?;
        let status = response.status().as_u16();
        let headers = response.headers().clone();
        // The status explains a failure better than an unreadable body does.
        let reply = match read_capped(response).await {
            Ok(body) => serde_json::from_slice::<Reply>(&body).map_err(|_| bad_reply()),
            Err(e) => Err(e),
        };
        let codes = reply.as_ref().map(Reply::codes).unwrap_or_default();
        if status == 429 || codes.contains(&"RATELIMITED") {
            let until = wait_until(&headers, Utc::now());
            if let Some(account) = account {
                self.waits.start(account, key, until);
            }
            return Err(WriteError::not_sent(rate_limited(until)));
        }
        if let Some(error) = refusal(status, &codes) {
            let reached = match (error.kind, status) {
                (TaskErrorKind::KeyRefused | TaskErrorKind::NoAccess, _) => Reached::No,
                (_, 400..=499) => Reached::Answered,
                _ => Reached::Maybe,
            };
            return Err(WriteError { error, reached });
        }
        let reply = reply.map_err(|error| WriteError { error, reached: Reached::Maybe })?;
        // Part of an answer could look like a shorter list, so any error
        // fails the whole read.
        if !reply.errors.is_empty() {
            return Err(WriteError { error: no_answer(), reached: Reached::Answered });
        }
        serde_json::from_value(reply.data)
            .map_err(|_| WriteError { error: bad_reply(), reached: Reached::Maybe })
    }
}

/// A client that never leaves the address it was given. Only a test turns
/// `https_only` off.
fn http_client(https_only: bool, timeout: Duration) -> Result<reqwest::Client, TaskError> {
    reqwest::Client::builder()
        .timeout(timeout)
        .user_agent(USER_AGENT)
        .https_only(https_only)
        // A redirect would take the key to another address.
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|_| TaskError::failed("Automatic cannot set up the connection to Linear."))
}

/// The header for `key`. Linear wants a personal key with no `Bearer`.
fn authorization(key: &ApiKey) -> Result<HeaderValue, TaskError> {
    let mut value = HeaderValue::from_str(key.expose())
        .map_err(|_| TaskError::new(TaskErrorKind::InvalidKey, "This is not a Linear API key."))?;
    // Keeps it out of the `Debug` output of a request.
    value.set_sensitive(true);
    Ok(value)
}

#[derive(Deserialize)]
struct Reply {
    #[serde(default)]
    data: serde_json::Value,
    #[serde(default)]
    errors: Vec<ReplyError>,
}

#[derive(Deserialize)]
struct ReplyError {
    #[serde(default)]
    extensions: Extensions,
}

#[derive(Default, Deserialize)]
struct Extensions {
    code: Option<String>,
}

impl Reply {
    fn codes(&self) -> Vec<&str> {
        self.errors.iter().filter_map(|error| error.extensions.code.as_deref()).collect()
    }
}

/// The error for a status or an error code that says why Linear refused.
fn refusal(status: u16, codes: &[&str]) -> Option<TaskError> {
    if status == 401 || codes.contains(&"AUTHENTICATION_ERROR") {
        return Some(TaskError::new(
            TaskErrorKind::KeyRefused,
            "Linear did not accept the API key. Add a new key.",
        ));
    }
    if status == 403 || codes.contains(&"FORBIDDEN") {
        return Some(TaskError::new(
            TaskErrorKind::NoAccess,
            "The API key may not read this in Linear.",
        ));
    }
    match status {
        200..=299 => None,
        300..=399 => Some(TaskError::failed(
            "Linear sent Automatic to another address, so nothing was read.",
        )),
        500.. => Some(TaskError::failed(format!(
            "Linear had a problem (HTTP {status}). Try again shortly."
        ))),
        _ => Some(TaskError::failed(format!("Linear refused the request (HTTP {status})."))),
    }
}

/// A refused change in its own words: a key can be allowed to read only.
fn for_a_write(failed: WriteError) -> WriteError {
    match failed.error.kind {
        TaskErrorKind::NoAccess => WriteError {
            error: TaskError::new(TaskErrorKind::NoAccess, "The API key may not change this task in Linear."),
            ..failed
        },
        _ => failed,
    }
}

fn rate_limited(until: DateTime<Utc>) -> TaskError {
    let at = until.with_timezone(&chrono::Local).format("%H:%M:%S");
    TaskError {
        kind: TaskErrorKind::RateLimited,
        message: format!("Linear's rate limit is used up. Try again after {at}."),
        retry_at: Some(until),
    }
}

fn no_answer() -> TaskError {
    TaskError::failed("Linear could not answer the request. Try again.")
}

fn too_many_statuses() -> TaskError {
    TaskError::new(TaskErrorKind::BadReply, "A Linear team has more statuses than Automatic can read.")
}

fn bad_reply() -> TaskError {
    TaskError::new(TaskErrorKind::BadReply, "Linear sent a reply that Automatic cannot read.")
}

fn connection_error(error: &reqwest::Error) -> TaskError {
    if error.is_timeout() {
        return TaskError::new(
            TaskErrorKind::TimedOut,
            "Linear did not answer in time. Check your connection and try again.",
        );
    }
    TaskError::new(
        TaskErrorKind::Unreachable,
        "Automatic cannot reach Linear. Check your connection and try again.",
    )
}

/// The response body, refused when it is larger than [`MAX_RESPONSE_BYTES`].
async fn read_capped(mut response: reqwest::Response) -> Result<Vec<u8>, TaskError> {
    if response.content_length().is_some_and(|length| length > MAX_RESPONSE_BYTES as u64) {
        return Err(bad_reply());
    }
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|e| connection_error(&e))? {
        if body.len() + chunk.len() > MAX_RESPONSE_BYTES {
            return Err(bad_reply());
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_real_client_sends_the_bare_key_to_linear_over_https() {
        let client = LinearClient::new().expect("client");
        let key = ApiKey::parse("lin_api_marker").expect("key");
        let request = client
            .http
            .post(&client.url)
            .header(AUTHORIZATION, authorization(&key).expect("header"))
            .build()
            .expect("request");
        assert_eq!(request.url().as_str(), "https://api.linear.app/graphql");
        assert_eq!(request.headers()[AUTHORIZATION], "lin_api_marker");
        assert!(!format!("{:?}", request).contains("lin_api_marker"));
    }

    #[tokio::test]
    async fn the_real_client_refuses_plain_http() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
        listener.set_nonblocking(true).expect("nonblocking");
        let mut client = LinearClient::new().expect("client");
        client.url = format!("http://{}/graphql", listener.local_addr().expect("address"));
        let key = ApiKey::parse("lin_api_marker").expect("key");
        let error = client.key_owner(&key).await.map(|_| ()).expect_err("refused");
        assert_eq!(error.kind, TaskErrorKind::Unreachable);
        assert!(listener.accept().is_err(), "nothing may connect");
    }
}
