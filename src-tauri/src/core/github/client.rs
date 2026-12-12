//! HTTP calls to api.github.com.
//!
//! Every request carries the token in an `Authorization` header and nowhere
//! else. Errors never include the token or a request header: they are built
//! from the status code and GitHub's own `message` field.

use std::time::Duration;

use serde::de::DeserializeOwned;
use serde::Serialize;

use super::graphql::{self, ResponseFailure};
use super::rest::ErrorBody;

/// The only GitHub host Automatic talks to.
pub(crate) const API_BASE: &str = "https://api.github.com";
/// The time limit for one request, connection included.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
/// The largest response body read, in bytes. A larger one is refused.
const MAX_RESPONSE_BYTES: usize = 16 * 1024 * 1024;
/// GitHub asks every client to name itself.
const USER_AGENT: &str = "Automatic";
const ACCEPT: &str = "application/vnd.github+json";
const API_VERSION: &str = "2022-11-28";

/// Why a call failed.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum ApiError {
    /// GitHub did not accept the token (HTTP 401). The caller may try a
    /// fresh token once.
    Unauthorized,
    /// Anything else, as a message for the user.
    Failed(String),
}

impl From<ApiError> for String {
    fn from(error: ApiError) -> String {
        match error {
            ApiError::Unauthorized => UNAUTHORIZED_MESSAGE.to_string(),
            ApiError::Failed(message) => message,
        }
    }
}

pub(crate) const UNAUTHORIZED_MESSAGE: &str =
    "GitHub did not accept the token. Sign in to the GitHub CLI again, or save a new token.";

/// What a failed response tells about the failure. Read from the response
/// before its body.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct FailureInfo {
    pub status: u16,
    /// `x-ratelimit-remaining`.
    pub rate_remaining: Option<String>,
    /// `x-ratelimit-reset`, in seconds since the Unix epoch.
    pub rate_reset: Option<i64>,
    /// `retry-after`, in seconds.
    pub retry_after: Option<u64>,
    /// GitHub's `message`.
    pub message: Option<String>,
}

/// The error for a failed response. Pure, so each status can be tested.
pub(crate) fn failure_error(info: &FailureInfo) -> ApiError {
    let detail = info.message.as_deref().map(str::trim).filter(|m| !m.is_empty());
    let rate_limited = info.status == 429
        || (info.status == 403 && (info.rate_remaining.as_deref() == Some("0") || info.retry_after.is_some()));
    if rate_limited {
        let when = match (info.retry_after, info.rate_reset) {
            (Some(seconds), _) => format!(" Try again in {} seconds.", seconds),
            (None, Some(reset)) => match chrono::DateTime::from_timestamp(reset, 0) {
                Some(at) => format!(
                    " Try again after {}.",
                    at.with_timezone(&chrono::Local).format("%H:%M")
                ),
                None => String::new(),
            },
            (None, None) => " Try again later.".to_string(),
        };
        return ApiError::Failed(format!("GitHub's rate limit is used up.{when}"));
    }
    let with_detail = |text: &str| match detail {
        Some(d) => format!("{text} GitHub said: {d}"),
        None => text.to_string(),
    };
    ApiError::Failed(match info.status {
        401 => return ApiError::Unauthorized,
        403 => with_detail("GitHub refused the request. Your token may lack access to this repository."),
        404 => with_detail("GitHub could not find it, or your token cannot see it."),
        405 => with_detail("GitHub cannot merge this pull request now."),
        409 => with_detail("The pull request changed after you opened it. Refresh and try again."),
        422 => with_detail("GitHub could not accept the request."),
        status if status >= 500 => format!("GitHub had a problem (HTTP {status}). Try again shortly."),
        status => with_detail(&format!("GitHub answered with HTTP {status}.")),
    })
}

/// A client for one token. It holds the token, so it is not `Debug`.
pub(crate) struct Api {
    http: reqwest::Client,
    token: String,
}

impl Api {
    pub(crate) fn new(token: &str) -> Result<Self, String> {
        let http = reqwest::Client::builder()
            .timeout(REQUEST_TIMEOUT)
            .user_agent(USER_AGENT)
            // A redirect to another host would carry the token with it.
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|e| format!("Cannot set up the connection to GitHub: {}", e))?;
        Ok(Self { http, token: token.to_string() })
    }

    fn request(&self, method: reqwest::Method, path: &str) -> reqwest::RequestBuilder {
        self.http
            .request(method, format!("{API_BASE}{path}"))
            .bearer_auth(&self.token)
            .header(reqwest::header::ACCEPT, ACCEPT)
            .header("X-GitHub-Api-Version", API_VERSION)
    }

    /// `GET path`, parsed as `T`.
    pub(crate) async fn get<T: DeserializeOwned>(&self, path: &str) -> Result<T, ApiError> {
        self.send(self.request(reqwest::Method::GET, path)).await
    }

    /// `POST path` with a JSON body, parsed as `T`.
    pub(crate) async fn post<B: Serialize, T: DeserializeOwned>(&self, path: &str, body: &B) -> Result<T, ApiError> {
        self.send(self.request(reqwest::Method::POST, path).json(body)).await
    }

    /// `PUT path` with a JSON body, parsed as `T`.
    pub(crate) async fn put<B: Serialize, T: DeserializeOwned>(&self, path: &str, body: &B) -> Result<T, ApiError> {
        self.send(self.request(reqwest::Method::PUT, path).json(body)).await
    }

    /// Run a GraphQL query and return its data.
    pub(crate) async fn graphql<V: Serialize, T: DeserializeOwned>(
        &self,
        query: &str,
        variables: &V,
    ) -> Result<T, ApiError> {
        #[derive(Serialize)]
        struct Request<'a, V> {
            query: &'a str,
            variables: &'a V,
        }
        let response: graphql::Response<T> = self
            .send(self.request(reqwest::Method::POST, "/graphql").json(&Request { query, variables }))
            .await?;
        graphql::take_data(response).map_err(|failure| match failure {
            ResponseFailure::RateLimited => failure_error(&FailureInfo { status: 429, ..Default::default() }),
            ResponseFailure::Failed(message) => ApiError::Failed(format!("GitHub could not answer: {message}")),
        })
    }

    async fn send<T: DeserializeOwned>(&self, request: reqwest::RequestBuilder) -> Result<T, ApiError> {
        let response = request.send().await.map_err(|e| {
            ApiError::Failed(if e.is_timeout() {
                "GitHub did not answer in time. Check your connection and try again.".to_string()
            } else {
                // `without_url` keeps the address out of the message. It holds
                // no secret, but the message stays short.
                format!("Cannot reach GitHub: {}", e.without_url())
            })
        })?;
        let status = response.status();
        let header = |name: &str| {
            response
                .headers()
                .get(name)
                .and_then(|v| v.to_str().ok())
                .map(str::to_string)
        };
        let mut info = FailureInfo {
            status: status.as_u16(),
            rate_remaining: header("x-ratelimit-remaining"),
            rate_reset: header("x-ratelimit-reset").and_then(|v| v.parse().ok()),
            retry_after: header("retry-after").and_then(|v| v.parse().ok()),
            message: None,
        };
        let body = read_capped(response).await?;
        if !status.is_success() {
            info.message = serde_json::from_slice::<ErrorBody>(&body).unwrap_or_default().message;
            return Err(failure_error(&info));
        }
        serde_json::from_slice(&body)
            .map_err(|e| ApiError::Failed(format!("GitHub sent a reply Automatic cannot read: {}", e)))
    }
}

/// The response body, refused when it is larger than
/// [`MAX_RESPONSE_BYTES`].
async fn read_capped(mut response: reqwest::Response) -> Result<Vec<u8>, ApiError> {
    let too_large = || ApiError::Failed("GitHub's reply was too large to read".to_string());
    if response.content_length().is_some_and(|len| len > MAX_RESPONSE_BYTES as u64) {
        return Err(too_large());
    }
    let mut body = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|e| ApiError::Failed(format!("Reading GitHub's reply failed: {}", e.without_url())))?
    {
        if body.len() + chunk.len() > MAX_RESPONSE_BYTES {
            return Err(too_large());
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info(status: u16) -> FailureInfo {
        FailureInfo { status, ..Default::default() }
    }

    fn message(error: ApiError) -> String {
        match error {
            ApiError::Failed(m) => m,
            ApiError::Unauthorized => panic!("unexpected Unauthorized"),
        }
    }

    #[test]
    fn maps_401_to_unauthorized() {
        assert_eq!(failure_error(&info(401)), ApiError::Unauthorized);
    }

    #[test]
    fn maps_a_used_up_rate_limit() {
        let limited = FailureInfo { status: 403, rate_remaining: Some("0".into()), ..Default::default() };
        assert!(message(failure_error(&limited)).starts_with("GitHub's rate limit is used up."));
        let secondary = FailureInfo { status: 403, retry_after: Some(60), ..Default::default() };
        assert_eq!(
            message(failure_error(&secondary)),
            "GitHub's rate limit is used up. Try again in 60 seconds."
        );
        assert!(message(failure_error(&info(429))).contains("rate limit"));
    }

    #[test]
    fn maps_other_statuses_with_githubs_message() {
        let forbidden = FailureInfo { status: 403, message: Some("Resource not accessible".into()), ..Default::default() };
        assert_eq!(
            message(failure_error(&forbidden)),
            "GitHub refused the request. Your token may lack access to this repository. GitHub said: Resource not accessible"
        );
        assert!(message(failure_error(&info(404))).starts_with("GitHub could not find it"));
        assert!(message(failure_error(&info(409))).contains("changed after you opened it"));
        let invalid = FailureInfo { status: 422, message: Some("Validation Failed".into()), ..Default::default() };
        assert!(message(failure_error(&invalid)).ends_with("GitHub said: Validation Failed"));
        assert!(message(failure_error(&info(502))).contains("HTTP 502"));
    }

    #[test]
    fn the_unauthorized_message_never_names_a_token_value() {
        let text: String = ApiError::Unauthorized.into();
        assert_eq!(text, UNAUTHORIZED_MESSAGE);
    }
}
